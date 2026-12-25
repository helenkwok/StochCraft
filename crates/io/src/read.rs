//! Reading a process model (BPMN 2.0 or XPDL 2.2) with its BPSim scenario into a
//! [`stochcraft_model::Model`].
//!
//! The process is first read into a neutral list of nodes and flows, the same for both formats,
//! and then mapped onto the model with the chosen scenario's parameters.

use std::collections::{BTreeMap, BTreeSet};

use stochcraft_model::{
    AfterJob, BalkJoin, BalkRow, Balking, Bounds, Breakdown, ByResource, ByValue, Calendar, Change,
    Connection, ConveyorShape, DateTime, Demand, DemandPer, Dist, Element as ModelElement,
    ElementId, ElementKind, Estimate, Experiment, Family, HealthCheck, Mobility, Model, Need,
    OnShiftEnd, OnTakeout, Patience, PatienceUntil, PlaceWhileOut, Power, ProcessingBy,
    ProcessingByResource, Property, PropertyType, PropertyValue, QueueLimit, Requirement,
    ResourcePool, Routing, Scrap, Setup, Stop, ThreePoint, TimeInSystem, TimeUnit, Timed, Transfer,
    Upper,
};

use stochcraft_model::dmn::DecisionUse;

use crate::bpsim::{self, NSS, Scenario, Value};
use crate::xml::Element;
use crate::{Format, Note};

pub const BPMN: &str = "http://www.omg.org/spec/BPMN/20100524/MODEL";
pub const XPDL: [&str; 2] = [
    "http://www.wfmc.org/2009/XPDL2.2",
    "http://www.wfmc.org/2008/XPDL2.1",
];

#[derive(Debug, Clone, PartialEq)]
enum NodeKind {
    Start,
    End,
    Task,
    /// An exclusive gateway, with its default flow. Also the start and end events of a
    /// sub-process simulated in line, which pass entities straight through.
    Exclusive(Option<String>),
    Parallel,
    /// Anything StochCraft cannot simulate yet, with a description for the note.
    Unsupported(String),
}

#[derive(Debug, Clone)]
struct Node {
    id: String,
    name: String,
    kind: NodeKind,
    /// The task's resource roles, in file order.
    performers: Vec<Role>,
}

/// A resource role of a task (a BPMN `performer`, `humanPerformer` or `potentialOwner`; an XPDL
/// `Performer`): its id, which its own BPSim parameters (its `selection`) refer to, and the
/// resource it names.
#[derive(Debug, Clone)]
struct Role {
    id: Option<String>,
    resource: Option<String>,
}

#[derive(Debug, Clone)]
struct Flow {
    id: String,
    from: String,
    to: String,
}

impl Process {
    /// Declares a resource; a repeated id keeps its first place and takes the later name.
    fn add_resource(&mut self, id: String, name: String) {
        if self.resources.insert(id.clone(), name).is_none() {
            self.resource_order.push(id);
        }
    }
}

#[derive(Debug, Default)]
struct Process {
    nodes: Vec<Node>,
    flows: Vec<Flow>,
    /// Resource id → name.
    resources: BTreeMap<String, String>,
    /// The resources' ids in the order the file declares them (the model's pool order, which
    /// a need by roles tries pools in).
    resource_order: Vec<String>,
    name: String,
    /// Sub-processes simulated in line: their id → (their start event, their end event). Flows
    /// into a sub-process go to its start event, and flows out of it leave from its end event.
    inline: BTreeMap<String, (String, String)>,
}

impl Process {
    /// Points flows into and out of in-line sub-processes at their start and end events.
    fn rewire(&mut self) {
        for f in &mut self.flows {
            if let Some((start, _)) = self.inline.get(&f.to) {
                f.to = start.clone();
            }
            if let Some((_, end)) = self.inline.get(&f.from) {
                f.from = end.clone();
            }
        }
    }
}

const BPMN_TASKS: [&str; 8] = [
    "task",
    "userTask",
    "manualTask",
    "serviceTask",
    "scriptTask",
    "businessRuleTask",
    "sendTask",
    "receiveTask",
];

fn read_bpmn(root: &Element, notes: &mut Vec<Note>) -> Process {
    let ns = [BPMN];
    let mut p = Process {
        name: root.attr("name").unwrap_or_default(),
        ..Process::default()
    };
    for r in root.children_named(&ns, "resource") {
        if let Some(id) = r.attr("id") {
            p.add_resource(id.clone(), r.attr("name").unwrap_or(id));
        }
    }
    let message_flows = root
        .descendants()
        .into_iter()
        .filter(|e| e.is(BPMN, "messageFlow"))
        .count();
    if message_flows > 0 {
        notes.push(Note::warning(
            None,
            format!(
                "{message_flows} message flows between pools are ignored (they carry no entities)"
            ),
        ));
    }
    for process in root.children_named(&ns, "process") {
        if p.name.is_empty() {
            p.name = process.attr("name").unwrap_or_default();
        }
        read_bpmn_container(process, false, &mut p, notes);
    }
    p.rewire();
    p
}

/// A start event with no trigger, or a message or timer trigger: an arrival.
fn plain_start(e: &Element) -> bool {
    e.elements().all(|c| {
        !c.local().ends_with("EventDefinition")
            || c.local() == "messageEventDefinition"
            || c.local() == "timerEventDefinition"
    })
}

/// Reads the nodes and flows of a BPMN process or sub-process into `p`. Inside a sub-process
/// (`inner`), its start and end events pass entities straight through.
fn read_bpmn_container(container: &Element, inner: bool, p: &mut Process, notes: &mut Vec<Note>) {
    let ns = [BPMN];
    for e in container.elements() {
        let Some(id) = e.attr("id") else { continue };
        let name = e.attr("name").unwrap_or_default();
        if e.ns.as_deref() != Some(BPMN) {
            continue;
        }
        let local = e.local();
        let kind = match local {
            "sequenceFlow" => {
                if let (Some(from), Some(to)) = (e.attr("sourceRef"), e.attr("targetRef")) {
                    p.flows.push(Flow { id, from, to });
                }
                continue;
            }
            "startEvent" if inner && plain_start(e) => NodeKind::Exclusive(None),
            "endEvent" if inner => NodeKind::Exclusive(None),
            "startEvent" if plain_start(e) => NodeKind::Start,
            "endEvent" => NodeKind::End,
            l if BPMN_TASKS.contains(&l) => NodeKind::Task,
            "exclusiveGateway" => NodeKind::Exclusive(e.attr("default")),
            "parallelGateway" => NodeKind::Parallel,
            "inclusiveGateway" | "eventBasedGateway" | "complexGateway" => {
                NodeKind::Unsupported(format!("{local} (not supported yet)"))
            }
            "subProcess" if e.attr("triggeredByEvent").as_deref() != Some("true") => {
                if let Some((start, end)) = inline_ends(e) {
                    notes.push(Note::info(
                        Some(&id),
                        format!(
                            "sub-process simulated in line: its start event `{start}` and end event `{end}` pass entities straight through"
                        ),
                    ));
                    p.inline.insert(id.clone(), (start, end));
                    read_bpmn_container(e, true, p, notes);
                    continue;
                }
                NodeKind::Unsupported(
                    "sub-process without exactly one plain start event and one end event (not supported yet)"
                        .into(),
                )
            }
            "subProcess" => NodeKind::Unsupported("event sub-process (not supported yet)".into()),
            "callActivity" | "transaction" | "adHocSubProcess" => {
                NodeKind::Unsupported(format!("{local} (sub-processes are not supported yet)"))
            }
            "startEvent"
            | "intermediateCatchEvent"
            | "intermediateThrowEvent"
            | "boundaryEvent" => NodeKind::Unsupported(format!(
                "{local} (event triggers other than arrivals are not supported yet)"
            )),
            "laneSet"
            | "dataObject"
            | "dataObjectReference"
            | "dataStoreReference"
            | "textAnnotation"
            | "association"
            | "documentation"
            | "extensionElements"
            | "property"
            | "ioSpecification"
            | "incoming"
            | "outgoing"
            | "multiInstanceLoopCharacteristics"
            | "standardLoopCharacteristics"
            | "dataInputAssociation"
            | "dataOutputAssociation" => continue,
            other => NodeKind::Unsupported(format!("{other} (not supported yet)")),
        };
        let performers = e
            .elements()
            .filter(|r| {
                r.is(BPMN, "performer")
                    || r.is(BPMN, "humanPerformer")
                    || r.is(BPMN, "potentialOwner")
            })
            .map(|r| Role {
                id: r.attr("id"),
                resource: r.child(&ns, "resourceRef").map(Element::text),
            })
            .collect();
        p.nodes.push(Node {
            id,
            name,
            kind,
            performers,
        });
    }
}

/// A sub-process's start and end events, when it has exactly one plain start event and one
/// end event of its own (event sub-processes inside it do not count).
fn inline_ends(sub: &Element) -> Option<(String, String)> {
    let mine = |local: &str| -> Vec<&Element> {
        sub.elements()
            .filter(|e| e.is(BPMN, local) && e.attr("id").is_some())
            .collect()
    };
    let starts = mine("startEvent");
    let ends = mine("endEvent");
    match (starts.as_slice(), ends.as_slice()) {
        ([s], [e]) if plain_start(s) => Some((s.attr("id")?, e.attr("id")?)),
        _ => None,
    }
}

fn read_xpdl(root: &Element, notes: &mut Vec<Note>) -> Process {
    let ns = XPDL;
    let mut p = Process {
        name: root.attr("Name").unwrap_or_default(),
        ..Process::default()
    };
    for part in root
        .descendants()
        .into_iter()
        .filter(|e| e.is_any(&ns, "Participant"))
    {
        let is_resource = part
            .child(&ns, "ParticipantType")
            .and_then(|t| t.attr("Type"))
            .as_deref()
            == Some("RESOURCE");
        if let (true, Some(id)) = (is_resource, part.attr("Id")) {
            p.add_resource(id.clone(), part.attr("Name").unwrap_or(id));
        }
    }
    for wp in root
        .descendants()
        .into_iter()
        .filter(|e| e.is_any(&ns, "WorkflowProcess"))
    {
        let sets: Vec<&Element> = wp
            .child(&ns, "ActivitySets")
            .map(|s| s.children_named(&ns, "ActivitySet").collect())
            .unwrap_or_default();
        read_xpdl_set(wp, &sets, false, &mut p, notes);
    }
    p.rewire();
    p
}

/// Reads the activities and transitions of an XPDL process or activity set into `p`. Inside an
/// activity set simulated in line (`inner`), its start and end events pass entities straight
/// through.
fn read_xpdl_set(
    holder: &Element,
    sets: &[&Element],
    inner: bool,
    p: &mut Process,
    notes: &mut Vec<Note>,
) {
    let ns = XPDL;
    let event_of = |a: &Element, which: &str| {
        a.child(&ns, "Event")
            .is_some_and(|ev| ev.child(&ns, which).is_some())
    };
    for a in holder
        .child(&ns, "Activities")
        .into_iter()
        .flat_map(|acts| acts.children_named(&ns, "Activity"))
    {
        let Some(id) = a.attr("Id") else { continue };
        let name = a.attr("Name").unwrap_or_default();
        let kind = if a.child(&ns, "Event").is_some() {
            if event_of(a, "StartEvent") {
                if inner {
                    NodeKind::Exclusive(None)
                } else {
                    NodeKind::Start
                }
            } else if event_of(a, "EndEvent") {
                if inner {
                    NodeKind::Exclusive(None)
                } else {
                    NodeKind::End
                }
            } else {
                NodeKind::Unsupported("intermediate event (not supported yet)".into())
            }
        } else if let Some(r) = a.child(&ns, "Route") {
            let g = r.attr("GatewayType").unwrap_or_else(|| "Exclusive".into());
            match g.as_str() {
                "Exclusive" | "XOR" => NodeKind::Exclusive(None),
                "Parallel" | "AND" => NodeKind::Parallel,
                _ => NodeKind::Unsupported(format!("{g} gateway (not supported yet)")),
            }
        } else if let Some(b) = a.child(&ns, "BlockActivity") {
            let set = b
                .attr("ActivitySetId")
                .and_then(|sid| sets.iter().find(|s| s.attr("Id").as_deref() == Some(&sid)));
            match set {
                Some(s) if s.attr("TriggeredByEvent").as_deref() == Some("true") => {
                    NodeKind::Unsupported("event sub-process (not supported yet)".into())
                }
                Some(s) => {
                    let mine = |which: &str| -> Vec<String> {
                        s.child(&ns, "Activities")
                            .into_iter()
                            .flat_map(|acts| acts.children_named(&ns, "Activity"))
                            .filter(|x| event_of(x, which))
                            .filter_map(|x| x.attr("Id"))
                            .collect()
                    };
                    match (mine("StartEvent").as_slice(), mine("EndEvent").as_slice()) {
                        ([start], [end]) => {
                            notes.push(Note::info(
                                Some(&id),
                                format!(
                                    "sub-process simulated in line: its start event `{start}` and end event `{end}` pass entities straight through"
                                ),
                            ));
                            p.inline.insert(id.clone(), (start.clone(), end.clone()));
                            read_xpdl_set(s, sets, true, p, notes);
                            continue;
                        }
                        _ => NodeKind::Unsupported(
                            "sub-process without exactly one start event and one end event (not supported yet)"
                                .into(),
                        ),
                    }
                }
                None => NodeKind::Unsupported(
                    "sub-process with no activity set (not supported yet)".into(),
                ),
            }
        } else if a.child(&ns, "SubFlow").is_some() {
            NodeKind::Unsupported("sub-process (not supported yet)".into())
        } else {
            NodeKind::Task
        };
        let performers = a
            .child(&ns, "Performers")
            .map(|ps| {
                ps.children_named(&ns, "Performer")
                    .map(|r| Role {
                        id: None,
                        resource: Some(r.text()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        p.nodes.push(Node {
            id,
            name,
            kind,
            performers,
        });
    }
    for t in holder
        .child(&ns, "Transitions")
        .into_iter()
        .flat_map(|ts| ts.children_named(&ns, "Transition"))
    {
        if let (Some(id), Some(from), Some(to)) = (t.attr("Id"), t.attr("From"), t.attr("To")) {
            // XPDL marks a gateway's default transition with an OTHERWISE condition.
            let otherwise = t
                .child(&ns, "Condition")
                .and_then(|c| c.attr("Type"))
                .as_deref()
                == Some("OTHERWISE");
            if otherwise
                && let Some(n) = p.nodes.iter_mut().find(|n| n.id == from)
                && let NodeKind::Exclusive(d) = &mut n.kind
            {
                *d = Some(id.clone());
            }
            p.flows.push(Flow { id, from, to });
        }
    }
}

/// The other time parameters StochCraft does not simulate yet.
const OTHER_TIMES: [&str; 5] = [
    "TransferTime",
    "QueueTime",
    "WaitTime",
    "ValidationTime",
    "ReworkTime",
];

fn dist_of(v: Option<Value>, what: &str, at: &str, notes: &mut Vec<Note>) -> Option<Dist> {
    match v {
        Some(Value::Number(n)) => Some(Dist::Constant(n)),
        Some(Value::Dist(d)) => Some(d),
        Some(Value::Expression(e)) => {
            notes.push(Note::error(
                Some(at),
                format!(
                    "{what} is an expression (`{e}`); only token properties take expressions so far"
                ),
            ));
            None
        }
        Some(other) => {
            notes.push(Note::error(
                Some(at),
                format!("{what} must be a time or a distribution, not {other:?}"),
            ));
            None
        }
        None => None,
    }
}

/// A property's `type` attribute. The schema's types are read as they are; common spellings
/// outside it (the guide's example models write `int`) are read as the nearest BPSim type with
/// a warning.
fn property_type(raw: &str, name: &str, at: &str, notes: &mut Vec<Note>) -> Option<PropertyType> {
    if let Some(t) = PropertyType::from_bpsim_name(raw) {
        return Some(t);
    }
    let near = match raw {
        "int" | "integer" | "short" | "byte" => Some(PropertyType::Long),
        "float" | "decimal" | "number" => Some(PropertyType::Double),
        "date" | "time" => Some(PropertyType::DateTime),
        "bool" => Some(PropertyType::Boolean),
        _ => None,
    };
    match near {
        Some(t) => notes.push(Note::warning(
            Some(at),
            format!(
                "property `{name}` has type `{raw}`, which BPSim does not define; read as {}",
                t.bpsim_name()
            ),
        )),
        None => notes.push(Note::warning(
            Some(at),
            format!(
                "property `{name}` has the unknown type `{raw}`; its type is taken from its values"
            ),
        )),
    }
    near
}

/// The properties an element sets in the scenario (`PropertyParameters`), by name.
fn properties(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Vec<Property> {
    let Some(params) = scenario.and_then(|s| s.params.get(id)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, p) in params {
        let Some(name) = key.strip_prefix("PropertyParameters/Property/") else {
            continue;
        };
        let ty = p
            .attr("type")
            .and_then(|t| property_type(t.trim(), name, id, notes));
        let value = match bpsim::value(p, unit, notes, Some(id)) {
            Some(Value::Number(n)) | Some(Value::Dist(Dist::Constant(n))) => {
                PropertyValue::Number(n)
            }
            Some(Value::Bool(b)) => PropertyValue::Boolean(b),
            Some(Value::Text(t)) => PropertyValue::Text(t),
            Some(Value::Dist(d)) => PropertyValue::Random(d),
            Some(Value::Choice(c)) => PropertyValue::Choice(c),
            Some(Value::Expression(e)) => PropertyValue::Expression(e),
            // Only result requests: nothing is assigned.
            None => continue,
        };
        out.push(Property {
            name: name.to_owned(),
            ty,
            value,
        });
    }
    out
}

/// Which resources each task uses, and the tasks using each resource.
#[derive(Debug, Default)]
pub(crate) struct Resources {
    /// Tasks with a resource of their own, one unit at a time (servers): task → resource.
    pub of_task: BTreeMap<String, String>,
    /// Tasks that share pools, or need roles, several units, alternatives or several pools at
    /// once: task → needs.
    pub shared: BTreeMap<String, Vec<Requirement>>,
    /// Each task's resource roles' ids, in file order (`None` for a role without one).
    pub role_ids: BTreeMap<String, Vec<Option<String>>>,
    /// The resource roles of each task that have a selection of their own, which gave the
    /// task's requirements (one for each role).
    pub selected_roles: BTreeMap<String, Vec<String>>,
    /// The tasks that can use each resource.
    pub users: BTreeMap<String, Vec<String>>,
    /// Each resource's roles (BPSim `role`), in file order.
    pub roles: BTreeMap<String, Vec<String>>,
}

fn assign_resources(p: &Process, scenario: Option<&Scenario>, notes: &mut Vec<Note>) -> Resources {
    let unit = scenario.map_or(TimeUnit::Minutes, |s| s.settings.base_time_unit);
    let val = |id: &str, key: &str, notes: &mut Vec<Note>| {
        scenario
            .and_then(|s| s.param(id, key))
            .and_then(|p| bpsim::value(p, unit, notes, Some(id)))
    };
    let mut roles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in p.resources.keys() {
        let mut list = Vec::new();
        let params: Vec<&Element> = scenario
            .map(|s| {
                s.params_with_prefix(r, "ResourceParameters/Role/")
                    .collect()
            })
            .unwrap_or_default();
        for p in params {
            match bpsim::value(p, unit, notes, Some(r)) {
                Some(Value::Text(t)) if !list.contains(&t) => list.push(t),
                Some(Value::Text(_)) | None => {}
                Some(other) => notes.push(Note::warning(
                    Some(r),
                    format!("a role must be text, not {other:?}; it is ignored"),
                )),
            }
        }
        roles.insert(r.clone(), list);
    }
    let mut users: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut needs_of: Vec<(String, Vec<Requirement>)> = Vec::new();
    let mut role_ids: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
    let mut selected_roles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let one = |r: &str| {
        Requirement::new(vec![Need::Resource {
            id: ElementId::unchecked(r),
            quantity: 1,
        }])
    };
    'tasks: for n in p.nodes.iter().filter(|n| n.kind == NodeKind::Task) {
        role_ids.insert(
            n.id.clone(),
            n.performers.iter().map(|r| r.id.clone()).collect(),
        );
        let v = val(&n.id, "ResourceParameters/Selection", notes);
        let Ok(own) = selection_needs(v, &n.id, notes) else {
            continue;
        };
        // BPSim applies `selection` to a task's resource roles: each role with one of its own
        // is one requirement, and the task needs them all together.
        let mut by_role = Vec::new();
        for r in &n.performers {
            let v =
                r.id.as_deref()
                    .and_then(|id| val(id, "ResourceParameters/Selection", notes));
            match selection_needs(v, r.id.as_deref().unwrap_or(&n.id), notes) {
                Ok(x) => by_role.push(x),
                Err(()) => continue 'tasks,
            }
        }
        let needs: Vec<Requirement> = if by_role.iter().any(Option::is_some) {
            if own.is_some() {
                notes.push(Note::warning(
                    Some(&n.id),
                    "the task's own resource selection is ignored: its performers have selections of their own, each one requirement, all met together",
                ));
            }
            selected_roles.insert(
                n.id.clone(),
                n.performers
                    .iter()
                    .zip(&by_role)
                    .filter(|(_, x)| x.is_some())
                    .filter_map(|(r, _)| r.id.clone())
                    .collect(),
            );
            let mut out = Vec::new();
            for (r, x) in n.performers.iter().zip(by_role) {
                match (x, &r.resource) {
                    (Some(alternatives), _) => out.push(Requirement::new(alternatives)),
                    (None, Some(res)) => out.push(one(res.as_str())),
                    (None, None) => notes.push(Note::warning(
                        Some(&n.id),
                        "a performer that names no resource and has no selection of its own is ignored",
                    )),
                }
            }
            out
        } else if let Some(alternatives) = own {
            // The task's own selection: one requirement (the performers only name its pools).
            vec![Requirement::new(alternatives)]
        } else {
            // No selection: each performer needs one unit of its resource, all together.
            let out: Vec<Requirement> = n
                .performers
                .iter()
                .filter_map(|r| r.resource.as_deref())
                .map(one)
                .collect();
            if out.is_empty() {
                continue;
            }
            out
        };
        for need in needs.iter().flat_map(|r| &r.alternatives) {
            let pools: Vec<&String> = match need {
                Need::Resource { id, .. } => p
                    .resources
                    .get_key_value(id.as_str())
                    .map(|(k, _)| k)
                    .into_iter()
                    .collect(),
                Need::Roles { roles: want, .. } => roles
                    .iter()
                    .filter(|(_, have)| want.iter().all(|w| have.contains(w)))
                    .map(|(r, _)| r)
                    .collect(),
            };
            for r in pools {
                let u = users.entry(r.clone()).or_default();
                if !u.contains(&n.id) {
                    u.push(n.id.clone());
                }
            }
        }
        needs_of.push((n.id.clone(), needs));
    }
    let mut of_task = BTreeMap::new();
    let mut shared = BTreeMap::new();
    // A resource whose number of units follows a calendar is a pool, even for one task, unless
    // StochCraft marked it as no pool (a task's own units by shift). One that is only available
    // or not by calendar can be a task's own (a server's units follow its availability).
    let timed = |r: &str| quantity_by_calendar(scenario, r);
    // A resource StochCraft marked as a pool is one. In a file without the marker, a resource
    // with a role, or used by a task with a priority, is a pool too: StochCraft never writes
    // either for a task's own resource.
    let pool = |r: &str, task: &str| {
        is_marked_pool(scenario, r)
            || roles.get(r).is_some_and(|l| !l.is_empty())
            || scenario.is_some_and(|s| s.param(task, "PriorityParameters/Priority").is_some())
    };
    for (task, needs) in needs_of {
        let only = match needs.as_slice() {
            [r] => r.alternatives.as_slice(),
            _ => &[],
        };
        let own = match only {
            [Need::Resource { id, quantity: 1 }]
                if users.get(id.as_str()).is_none_or(|u| u.len() <= 1)
                    && (!timed(id.as_str()) || is_marked_own(scenario, id.as_str()))
                    && !pool(id.as_str(), &task) =>
            {
                Some(id.to_string())
            }
            _ => None,
        };
        match own {
            Some(r) => {
                of_task.insert(task, r);
            }
            None => {
                shared.insert(task, needs);
            }
        }
    }
    Resources {
        of_task,
        shared,
        role_ids,
        selected_roles,
        users,
        roles,
    }
}

/// The alternatives a BPSim `selection` value gives (an expression, or a resource's id), at
/// element `at`: `Ok(None)` without one, `Err` (noted) when the expression cannot be read.
fn selection_needs(
    v: Option<Value>,
    at: &str,
    notes: &mut Vec<Note>,
) -> Result<Option<Vec<Need>>, ()> {
    match v {
        Some(Value::Expression(e)) => match crate::selection::parse(&e) {
            Ok(needs) => Ok(Some(needs)),
            Err(why) => {
                notes.push(Note::error(
                    Some(at),
                    format!("resource selection `{e}`: {why}"),
                ));
                Err(())
            }
        },
        Some(Value::Text(r)) => Ok(Some(vec![Need::Resource {
            id: ElementId::unchecked(&r),
            quantity: 1,
        }])),
        _ => Ok(None),
    }
}

/// Whether resource `r`'s quantity has values `validFor` a calendar (units by shift).
fn quantity_by_calendar(scenario: Option<&Scenario>, r: &str) -> bool {
    scenario.is_some_and(|s| {
        s.param(r, "ResourceParameters/Quantity")
            .is_some_and(|q| q.elements().any(|v| v.attr("validFor").is_some()))
    })
}

/// Whether `r` carries StochCraft's pool marker ([`bpsim::POOL`]).
fn is_marked_pool(scenario: Option<&Scenario>, r: &str) -> bool {
    pool_marker(scenario, r).as_deref() == Some("true")
}

/// Whether StochCraft marked `r` as no pool ([`bpsim::POOL`] `false`): a task's own resource,
/// even with a quantity by calendar.
fn is_marked_own(scenario: Option<&Scenario>, r: &str) -> bool {
    pool_marker(scenario, r).as_deref() == Some("false")
}

/// The value of `r`'s pool marker, trimmed.
fn pool_marker(scenario: Option<&Scenario>, r: &str) -> Option<String> {
    scenario
        .and_then(|s| s.param(r, &format!("VendorExtension/{}", bpsim::POOL)))
        .and_then(bpsim::vendor_value)
        .map(|v| v.trim().to_owned())
}

/// Looks up a parameter's default value: (element, key, notes).
type ParamValue<'a> = dyn Fn(&str, &str, &mut Vec<Note>) -> Option<Value> + 'a;

/// A resource's units (BPSim `quantity`, default 1), for a task's own resource.
fn quantity_of(r: &str, val: &ParamValue<'_>, notes: &mut Vec<Note>) -> u32 {
    match val(r, "ResourceParameters/Quantity", notes) {
        Some(Value::Number(q)) if q >= 1.0 && q.fract() == 0.0 && q <= f64::from(u32::MAX) => {
            q as u32
        }
        Some(other) => {
            notes.push(Note::error(
                Some(r),
                format!("resource quantity must be a whole number of at least 1, not {other:?}"),
            ));
            1
        }
        None => 1,
    }
}

/// A whole number of units, at least 0.
fn units(v: &Value) -> Option<u32> {
    match v {
        Value::Number(q) if *q >= 0.0 && q.fract() == 0.0 && *q <= f64::from(u32::MAX) => {
            Some(*q as u32)
        }
        _ => None,
    }
}

/// A shared pool: its quantity outside its shifts (BPSim `quantity`, default 1), each shift's
/// (values `validFor` a calendar), and its availability (BPSim `availability`, default true).
fn pool_of(
    r: &str,
    name: &str,
    roles: Vec<String>,
    scenario: Option<&Scenario>,
    notes: &mut Vec<Note>,
) -> ResourcePool {
    let mut pool = ResourcePool::new(ElementId::unchecked(r), name, 1, roles);
    (pool.quantity, pool.shifts) = units_by_shift(r, scenario, notes);
    (pool.available, pool.availability) = availability_of(r, scenario, notes);
    pool.mobility = mobility_of(scenario, r, notes);
    pool
}

/// The mobility StochCraft's vendor extension ([`bpsim::MOBILITY`]) gives pool `id`, if any.
/// Both speeds and the home are needed; one that is missing or not valid is an error note and
/// the pool is then read as one whose units stay where they are. Whether the numbers make a
/// usable pool is for the model's validation.
fn mobility_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Option<Mobility> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::MOBILITY))?;
    let body = ext.elements().find(|e| e.local() == "mobility");
    let mut bad = Vec::new();
    let mut number = |name: &'static str| {
        let x = body
            .and_then(|b| b.attr(name))
            .and_then(|raw| raw.trim().parse::<f64>().ok());
        if x.is_none() {
            bad.push(name);
        }
        x
    };
    let (speed_empty, speed_loaded) = (number("speedEmpty"), number("speedLoaded"));
    let home = body
        .and_then(|b| b.attr("home"))
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty());
    if home.is_none() {
        bad.push("home");
    }
    let after_job = match body
        .and_then(|b| b.attr("afterJob"))
        .as_deref()
        .map(str::trim)
    {
        None => Some(AfterJob::Stay),
        Some(raw) => AfterJob::from_name(raw),
    };
    if after_job.is_none() {
        bad.push("afterJob");
    }
    match (speed_empty, speed_loaded, home, after_job) {
        (Some(speed_empty), Some(speed_loaded), Some(home), Some(after_job)) => Some(Mobility {
            speed_empty,
            speed_loaded,
            home: ElementId::unchecked(&home),
            after_job,
        }),
        _ => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "the mobility (`{}`) needs `speedEmpty`, `speedLoaded`, `home` and (stay or goHome) `afterJob`; {} missing or not valid, so the units stay where they are",
                    bpsim::MOBILITY,
                    bad.join(", ")
                ),
            ));
            None
        }
    }
}

/// The transport StochCraft's vendor extension ([`bpsim::TRANSPORT`]) makes task `id`, if any.
/// The pool and the load and unload times are all needed; one that is missing or not valid is
/// an error note, and the task is then read as the plain task it is to other tools.
fn transport_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<ElementKind> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::TRANSPORT))?;
    let body = ext.elements().find(|e| e.local() == "transport");
    let pool = body
        .and_then(|b| b.attr("pool"))
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let part = |local: &str, notes: &mut Vec<Note>| {
        let p = body?.elements().find(|e| e.local() == local)?;
        dist_of(
            bpsim::default_value(p, unit, notes, Some(id)),
            &format!("the transport's {local}"),
            id,
            notes,
        )
    };
    match (pool, part("load", notes), part("unload", notes)) {
        (Some(pool), Some(load), Some(unload)) => Some(ElementKind::Transport {
            pool: ElementId::unchecked(&pool),
            load,
            unload,
        }),
        _ => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "the transport (`{}`) needs a `pool` and `load` and `unload` distributions; one is missing or not valid, so it is ignored",
                    bpsim::TRANSPORT
                ),
            ));
            None
        }
    }
}

/// Resource `r`'s units outside its shifts (BPSim `quantity`, default 1; 0 when it has only
/// values `validFor` a calendar) and each shift's: a pool's, or a task's own by shift.
fn units_by_shift(
    r: &str,
    scenario: Option<&Scenario>,
    notes: &mut Vec<Note>,
) -> (u32, Vec<Timed<u32>>) {
    let unit = scenario.map_or(TimeUnit::Minutes, |s| s.settings.base_time_unit);
    let mut quantity = 1;
    let mut by_shift = Vec::new();
    if let Some(p) = scenario.and_then(|s| s.param(r, "ResourceParameters/Quantity")) {
        let shifts = bpsim::timed_values(p, unit, notes, Some(r));
        match bpsim::default_value(p, unit, notes, Some(r)) {
            Some(v) => match units(&v) {
                Some(q) => quantity = q,
                None => notes.push(Note::error(
                    Some(r),
                    format!("resource quantity must be a whole number, not {v:?}; 1 is used"),
                )),
            },
            // Only shift values: no units outside them.
            None if !shifts.is_empty() => quantity = 0,
            None => {}
        }
        for (c, v) in shifts {
            match units(&v) {
                Some(q) => by_shift.push(Timed {
                    calendar: ElementId::unchecked(&c),
                    value: q,
                }),
                None => notes.push(Note::error(
                    Some(r),
                    format!("resource quantity for calendar `{c}` must be a whole number, not {v:?}; it is ignored"),
                )),
            }
        }
    }
    (quantity, by_shift)
}

/// Resource `r`'s availability (BPSim `availability`, default true) and its values while
/// calendars are active.
fn availability_of(
    r: &str,
    scenario: Option<&Scenario>,
    notes: &mut Vec<Note>,
) -> (bool, Vec<Timed<bool>>) {
    let unit = scenario.map_or(TimeUnit::Minutes, |s| s.settings.base_time_unit);
    let mut available = true;
    let mut availability = Vec::new();
    if let Some(p) = scenario.and_then(|s| s.param(r, "ResourceParameters/Availability")) {
        let timed = bpsim::timed_values(p, unit, notes, Some(r));
        match bpsim::default_value(p, unit, notes, Some(r)) {
            Some(Value::Bool(b)) => available = b,
            // Only calendar values: unavailable outside them.
            None if !timed.is_empty() => available = false,
            None => {}
            Some(other) => notes.push(Note::error(
                Some(r),
                format!("availability must be true or false, not {other:?}; it is ignored"),
            )),
        }
        for (c, v) in timed {
            match v {
                Value::Bool(b) => availability.push(Timed {
                    calendar: ElementId::unchecked(&c),
                    value: b,
                }),
                other => notes.push(Note::error(
                    Some(r),
                    format!("availability for calendar `{c}` must be true or false, not {other:?}; it is ignored"),
                )),
            }
        }
    }
    (available, availability)
}

/// The scenario's calendars, read from their iCalendar text.
fn calendars(scenario: Option<&Scenario>, notes: &mut Vec<Note>) -> Vec<Calendar> {
    let Some(s) = scenario else {
        return Vec::new();
    };
    s.calendars
        .iter()
        .map(|c| {
            let parsed = stochcraft_model::calendar::parse(&c.text);
            for why in parsed.errors {
                notes.push(Note::error(
                    Some(&c.id),
                    format!("{why}; this event is left out of the calendar"),
                ));
            }
            for what in parsed.ignored {
                notes.push(Note::warning(
                    Some(&c.id),
                    format!("{what} in the calendar is not simulated and is ignored"),
                ));
            }
            Calendar {
                id: ElementId::unchecked(&c.id),
                name: c.name.clone().unwrap_or_default(),
                events: parsed.events,
            }
        })
        .collect()
}

/// The resources of the tasks in the model in `root`, as [`read_model`] assigns them.
pub(crate) fn resources(root: &Element, scenario_id: Option<&str>) -> Resources {
    let mut notes = Vec::new();
    let process = if root.is(BPMN, "definitions") {
        read_bpmn(root, &mut notes)
    } else {
        read_xpdl(root, &mut notes)
    };
    let scenario =
        bpsim::find_data(root).and_then(|d| bpsim::read_scenario(d, scenario_id, &mut notes));
    assign_resources(&process, scenario.as_ref(), &mut notes)
}

/// Maps a process and scenario onto a model.
fn to_model(p: Process, scenario: Option<&Scenario>, notes: &mut Vec<Note>) -> Model {
    let unit = scenario.map_or(TimeUnit::Minutes, |s| s.settings.base_time_unit);
    let param = |id: &str, key: &str| scenario.and_then(|s| s.param(id, key));
    let val = |id: &str, key: &str, notes: &mut Vec<Note>| {
        param(id, key).and_then(|p| bpsim::value(p, unit, notes, Some(id)))
    };

    let Resources {
        of_task: task_resource,
        shared,
        users,
        roles,
        ..
    } = assign_resources(&p, scenario, notes);
    // The pools the shared tasks draw on, and those no task uses that are marked as pools or
    // have a role, in the order the file declares them. Other unused resources are left out: a
    // bare BPMN resource, or a server's own one that an in-place save left behind when the
    // server became a delay (its quantity is still there).
    let resources: Vec<ResourcePool> = p
        .resource_order
        .iter()
        .filter_map(|r| p.resources.get_key_value(r))
        .filter(|(r, _)| match users.get(*r) {
            Some(u) if !u.is_empty() => u.iter().any(|t| shared.contains_key(t)),
            _ => is_marked_pool(scenario, r) || roles.get(*r).is_some_and(|l| !l.is_empty()),
        })
        .map(|(r, name)| {
            pool_of(
                r,
                name,
                roles.get(r).cloned().unwrap_or_default(),
                scenario,
                notes,
            )
        })
        .collect();

    let mut elements = Vec::new();
    let mut kept = BTreeSet::new();
    for n in &p.nodes {
        let id = n.id.as_str();
        let queue = queue_capacity(scenario, id, notes);
        let kind = match &n.kind {
            NodeKind::Start => {
                let timer = param(id, "ControlParameters/InterTriggerTimer");
                let default = timer.and_then(|p| bpsim::default_value(p, unit, notes, Some(id)));
                let mut timed = Vec::new();
                for (c, v) in
                    timer.map_or_else(Vec::new, |p| bpsim::timed_values(p, unit, notes, Some(id)))
                {
                    let what = format!("the inter-trigger timer for calendar `{c}`");
                    if let Some(d) = dist_of(Some(v), &what, id, notes) {
                        timed.push(Timed {
                            calendar: ElementId::unchecked(&c),
                            value: d,
                        });
                    }
                }
                let idle_outside = default.is_none() && !timed.is_empty();
                // With no default, the first calendar's value stands in (unused outside them).
                let interarrival = if idle_outside {
                    timed.first().map(|t| t.value.clone())
                } else {
                    dist_of(default, "the inter-trigger timer", id, notes)
                };
                let count = match val(id, "ControlParameters/TriggerCount", notes) {
                    Some(Value::Number(c)) if c >= 0.0 && c.fract() == 0.0 => Some(c as u64),
                    Some(other) => {
                        notes.push(Note::error(
                            Some(id),
                            format!("trigger count must be a whole number, not {other:?}"),
                        ));
                        None
                    }
                    None => None,
                };
                match interarrival {
                    Some(d) => ElementKind::Source {
                        interarrival: d,
                        limit: count,
                        timed,
                        idle_outside,
                    },
                    None => {
                        notes.push(Note::info(Some(id), "no inter-trigger timer, so this start event never fires (BPSim's default)"));
                        ElementKind::Source {
                            interarrival: Dist::Constant(0.0),
                            limit: Some(0),
                            idle_outside: false,
                            timed: Vec::new(),
                        }
                    }
                }
            }
            NodeKind::End => ElementKind::Sink {
                scrap: scrap_of(scenario, id),
                demand: demand_of(scenario, id, notes),
                time_in_system: time_in_system_of(scenario, id, unit, notes),
            },
            NodeKind::Task => {
                for t in OTHER_TIMES {
                    if val(id, &format!("TimeParameters/{t}"), notes).is_some() {
                        notes.push(Note::warning(
                            Some(id),
                            format!("{t} is not simulated yet and is ignored"),
                        ));
                    }
                }
                let first = notes.len();
                let time = dist_of(
                    val(id, "TimeParameters/ProcessingTime", notes),
                    "the processing time",
                    id,
                    notes,
                )
                .unwrap_or(Dist::Constant(0.0));
                Note::pin(&mut notes[first..], id, "processing_time");
                let processing_by = processing_by_of(scenario, id, unit, notes);
                let processing_by_resource = processing_by_resource_of(scenario, id, unit, notes);
                let priority = match val(id, "PriorityParameters/Priority", notes) {
                    Some(Value::Number(x)) => Some(x),
                    Some(other) => {
                        notes.push(Note::error(
                            Some(id),
                            format!("priority must be a number, not {other:?}"),
                        ));
                        None
                    }
                    None => None,
                };
                let batching = batching_of(scenario, id, notes)
                    .or_else(|| conveyor_of(scenario, id, notes))
                    .or_else(|| transport_of(scenario, id, unit, notes));
                match (batching, shared.get(id), task_resource.get(id)) {
                    (Some(kind), shared, own) => {
                        let mut ignored = Vec::new();
                        if val(id, "TimeParameters/ProcessingTime", notes).is_some() {
                            ignored.push("its processing time");
                        }
                        if processing_by.is_some() {
                            ignored.push("its processing time by property");
                        }
                        if processing_by_resource.is_some() {
                            ignored.push("its processing time by resource");
                        }
                        if shared.is_some() || own.is_some() {
                            ignored.push("its resource");
                        }
                        if !ignored.is_empty() {
                            notes.push(Note::warning(
                                Some(id),
                                format!(
                                    "a batch, a split, a conveyor or a transport takes no time and no resource of its own; {} is ignored",
                                    ignored.join(" and ")
                                ),
                            ));
                        }
                        kind
                    }
                    (None, Some(needs), _) => ElementKind::SharedTask {
                        service: time,
                        processing_by,
                        processing_by_resource,
                        needs: needs.clone(),
                        priority: priority.unwrap_or(0.0),
                    },
                    (None, None, Some(r)) => {
                        if processing_by_resource.is_some() {
                            notes.push(Note::warning(
                                Some(id),
                                "a processing time by resource (stochcraft:processingTimeByResource) applies to a task with shared resources; this task has its own resource, so it is ignored",
                            ));
                        }
                        if priority.is_some_and(|x| x != 0.0) {
                            notes.push(Note::info(Some(id), "a priority matters only among tasks that share a resource; this task has its own"));
                        }
                        let (available, availability) = availability_of(r, scenario, notes);
                        // Units by shift (only on a resource marked as the task's own), else
                        // one quantity.
                        let (capacity, shifts) = if quantity_by_calendar(scenario, r) {
                            units_by_shift(r, scenario, notes)
                        } else {
                            (quantity_of(r, &val, notes), Vec::new())
                        };
                        ElementKind::Server {
                            capacity,
                            shifts,
                            on_shift_end: on_shift_end_of(scenario, id, notes),
                            service: time,
                            processing_by,
                            queue_capacity: queue,
                            queue_limit: queue_limit_of(scenario, id, notes),
                            breakdown: breakdown_of(scenario, id, unit, notes),
                            transfer: transfer_of(scenario, id, unit, notes),
                            available,
                            availability,
                            power: power_of(scenario, id, notes),
                            setup: setup_of(scenario, id, unit, notes),
                            planned_run_time: planned_of(scenario, id, unit, notes),
                            patience: patience_of(scenario, id, unit, notes),
                            balking: balking_of(scenario, id, notes),
                            health_check: health_check_of(scenario, id, unit, notes),
                        }
                    }
                    (None, None, None) => {
                        if processing_by_resource.is_some() {
                            notes.push(Note::warning(
                                Some(id),
                                "a processing time by resource (stochcraft:processingTimeByResource) applies to a task with shared resources; this task has none, so it is ignored",
                            ));
                        }
                        ElementKind::Delay {
                            duration: time,
                            processing_by,
                        }
                    }
                }
            }
            NodeKind::Exclusive(default) => ElementKind::ExclusiveGateway {
                default: default
                    .as_ref()
                    .filter(|d| p.flows.iter().any(|f| &f.id == *d && f.from == n.id))
                    .map(|d| ElementId::unchecked(d)),
                routing: routing_of(scenario, id, notes),
            },
            NodeKind::Parallel => ElementKind::ParallelGateway,
            NodeKind::Unsupported(what) => {
                notes.push(Note::error(
                    Some(id),
                    format!("{what}; this element is left out"),
                ));
                continue;
            }
        };
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::BREAKDOWN)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "breakdowns (stochcraft:breakdown) apply only to a task with a resource of its own; they are ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario.is_some_and(|s| {
                s.param(id, "TimeParameters/SetUpTime").is_some()
                    || s.param(id, &format!("VendorExtension/{}", bpsim::CHANGEOVER))
                        .is_some()
            })
        {
            notes.push(Note::warning(
                Some(id),
                "a setup (SetUpTime or stochcraft:changeover) is simulated only for a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::TRANSFER_TIME)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a transfer time (stochcraft:transferTime) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::PLANNED_RUN_TIME)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a planned run time (stochcraft:plannedRunTime) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::PATIENCE)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a patience (stochcraft:patience) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::BALKING)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "balking (stochcraft:balking) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::HEALTH_CHECK)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a health check (stochcraft:healthCheck) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::ON_SHIFT_END)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "what happens to a job at a shift's end (stochcraft:onShiftEnd) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Sink { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::DEMAND)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a demand (stochcraft:demand) applies only to an end event; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Sink { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::TIME_IN_SYSTEM)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "time in system by percentile (stochcraft:timeInSystem) applies only to an end event; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Sink { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::SCRAP)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "scrap (stochcraft:scrap) applies only to an end event; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::ExclusiveGateway { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::ROUTING)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a routing rule (stochcraft:routing) applies only to an exclusive gateway; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Server { .. })
            && scenario
                .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::POWER)))
                .is_some()
        {
            notes.push(Note::warning(
                Some(id),
                "a power (stochcraft:power) applies only to a task with a resource of its own; it is ignored here",
            ));
        }
        if !matches!(kind, ElementKind::Batch { .. } | ElementKind::Unbatch)
            && !matches!(n.kind, NodeKind::Task)
            && [bpsim::BATCH_SIZE, bpsim::UNBATCH].iter().any(|x| {
                scenario
                    .and_then(|s| s.param(id, &format!("VendorExtension/{x}")))
                    .is_some()
            })
        {
            notes.push(Note::warning(
                Some(id),
                "only a task can make or split batches (stochcraft:batchSize, stochcraft:unbatch); this is ignored",
            ));
        }
        if queue.is_some() && !matches!(kind, ElementKind::Server { .. }) {
            notes.push(Note::warning(
                Some(id),
                "a queue capacity (stochcraft:queueCapacity) applies only to a task with a resource; it is ignored here",
            ));
        }
        kept.insert(n.id.clone());
        elements.push(ModelElement {
            id: ElementId::unchecked(&n.id),
            name: n.name.clone(),
            kind,
            properties: properties(scenario, id, unit, notes),
        });
    }
    let mut connections = Vec::new();
    for f in &p.flows {
        if !(kept.contains(&f.from) && kept.contains(&f.to)) {
            continue;
        }
        let id = f.id.as_str();
        let probability = match val(id, "ControlParameters/Probability", notes) {
            Some(Value::Number(x)) => Some(x),
            Some(other) => {
                notes.push(Note::error(
                    Some(id),
                    format!("a probability must be a number, not {other:?}; it is ignored"),
                ));
                None
            }
            None => None,
        };
        let condition = match val(id, "ControlParameters/Condition", notes) {
            Some(Value::Expression(x)) => Some(x),
            Some(Value::Bool(b)) => Some(if b { "true()" } else { "false()" }.to_owned()),
            Some(other) => {
                notes.push(Note::error(
                    Some(id),
                    format!("a condition must be an expression or true/false, not {other:?}; it is ignored"),
                ));
                None
            }
            None => None,
        };
        connections.push(Connection {
            id: ElementId::unchecked(&f.id),
            from: ElementId::unchecked(&f.from),
            to: ElementId::unchecked(&f.to),
            probability,
            condition,
            quantity: vendor_count(scenario, id, bpsim::QUANTITY, "a quantity", notes),
            rework: vendor_flag(scenario, id, bpsim::REWORK, notes),
            abandoned: vendor_flag(scenario, id, bpsim::ABANDONED, notes),
            turned_away: vendor_flag(scenario, id, bpsim::TURNED_AWAY, notes),
            balked: vendor_flag(scenario, id, bpsim::BALKED, notes),
        });
    }
    // A default flow to a block that was not kept is no connection, so it is no default either:
    // the model never names a connection it does not have.
    for e in &mut elements {
        if let ElementKind::ExclusiveGateway { default, .. } = &mut e.kind
            && default
                .as_ref()
                .is_some_and(|d| !connections.iter().any(|c| &c.id == d))
        {
            *default = None;
        }
    }
    let mut experiment = experiment(scenario, notes);
    experiment.stop = stop_of(scenario, &elements, notes);
    let estimates = estimates_of(scenario, &elements, notes);
    let starting = starting_of(scenario, &elements, notes);
    let decisions = decisions_of(scenario, &elements, notes);
    let site = crate::layout::site_of(scenario, &elements, &connections, notes);
    crate::layout::lengths_from_paths(&site, &mut elements, experiment.length_unit);
    Model {
        name: p.name,
        elements,
        connections,
        resources,
        calendars: calendars(scenario, notes),
        experiment,
        layout: BTreeMap::new(),
        estimates,
        starting,
        monte_carlo: None,
        site,
        agents: None,
        decisions,
        // The tables are read from their own files, beside the model's (by the engine).
        dmn: BTreeMap::new(),
    }
}

/// The decision tables StochCraft's vendor extension names for blocks ([`bpsim::DECISION`]).
fn decisions_of(
    scenario: Option<&Scenario>,
    elements: &[ModelElement],
    notes: &mut Vec<Note>,
) -> BTreeMap<ElementId, DecisionUse> {
    let mut out = BTreeMap::new();
    let Some(s) = scenario else {
        return out;
    };
    for e in elements {
        let id = e.id.as_str();
        let Some(ext) = s.param(id, &format!("VendorExtension/{}", bpsim::DECISION)) else {
            continue;
        };
        let Some(body) = ext
            .elements()
            .find(|x| x.is(bpsim::STOCHCRAFT_NS, "decision"))
        else {
            notes.push(Note::error(
                Some(id),
                format!(
                    "`{}` holds no stochcraft:decision element; it is ignored",
                    bpsim::DECISION
                ),
            ));
            continue;
        };
        // A blank attribute is none; any other is kept exactly as written, as the writer wrote
        // it (a file's name may start or end with a space).
        let attr = |name: &str| body.attr(name).filter(|v| !v.trim().is_empty());
        match (attr("file"), attr("decision")) {
            (Some(file), Some(decision)) => {
                out.insert(
                    e.id.clone(),
                    DecisionUse {
                        file,
                        decision,
                        route: attr("route"),
                    },
                );
            }
            _ => notes.push(Note::error(
                Some(id),
                format!(
                    "`{}` needs a file and a decision; it is ignored",
                    bpsim::DECISION
                ),
            )),
        }
    }
    out
}

/// The starting contents StochCraft's vendor extension gives blocks ([`bpsim::STARTING_CONTENTS`]):
/// how many entities are inside each as a replication starts. 0 is the same as none.
fn starting_of(
    scenario: Option<&Scenario>,
    elements: &[ModelElement],
    notes: &mut Vec<Note>,
) -> BTreeMap<ElementId, u32> {
    let mut out = BTreeMap::new();
    let Some(s) = scenario else {
        return out;
    };
    for e in elements {
        let id = e.id.as_str();
        let Some(ext) = s.param(id, &format!("VendorExtension/{}", bpsim::STARTING_CONTENTS))
        else {
            continue;
        };
        let raw = bpsim::vendor_value(ext).unwrap_or_default();
        match raw.trim().parse::<u32>() {
            Ok(0) => {}
            Ok(_) if !e.kind.holds_at_start() => notes.push(Note::error(
                Some(id),
                format!(
                    "starting contents (`{}`) apply only to a task, a delay or a batch; they are ignored here",
                    bpsim::STARTING_CONTENTS
                ),
            )),
            Ok(n) => {
                out.insert(e.id.clone(), n);
            }
            Err(_) => notes.push(Note::error(
                Some(id),
                format!(
                    "starting contents (`{}`) must be a whole number of at least 0, not `{raw}`; the block starts empty",
                    bpsim::STARTING_CONTENTS
                ),
            )),
        }
    }
    out
}

/// The stop condition StochCraft's vendor extensions give the experiment, on the element they
/// watch; the first, in model order, if there are several.
fn stop_of(
    scenario: Option<&Scenario>,
    elements: &[ModelElement],
    notes: &mut Vec<Note>,
) -> Option<Stop> {
    let s = scenario?;
    let mut found: Vec<Stop> = Vec::new();
    for e in elements {
        let id = e.id.as_str();
        let element = e.id.clone();
        if let Some(n) = vendor_count(scenario, id, bpsim::STOP_COUNT, "a stop count", notes) {
            found.push(Stop::Count {
                element: element.clone(),
                count: u64::from(n),
            });
        }
        if let Some(x) = s.param(id, &format!("VendorExtension/{}", bpsim::STOP_WHEN_EMPTY)) {
            match bpsim::vendor_value(x).unwrap_or_default().trim() {
                "true" | "1" => found.push(Stop::Empty { element }),
                "false" | "0" => {}
                other => notes.push(Note::error(
                    Some(id),
                    format!(
                        "`{}` must be true or false, not `{other}`; it is ignored",
                        bpsim::STOP_WHEN_EMPTY
                    ),
                )),
            }
        }
    }
    if found.len() > 1 {
        notes.push(Note::error(
            Some(found[0].element().as_str()),
            "the scenario has several stop conditions; the run stops on this one only",
        ));
    }
    found.into_iter().next()
}

/// The three-point estimates StochCraft's vendor extensions record for elements.
fn estimates_of(
    scenario: Option<&Scenario>,
    elements: &[ModelElement],
    notes: &mut Vec<Note>,
) -> BTreeMap<ElementId, Estimate> {
    let mut out = BTreeMap::new();
    let Some(s) = scenario else {
        return out;
    };
    for e in elements {
        let id = e.id.as_str();
        let Some(ext) = s.param(id, &format!("VendorExtension/{}", bpsim::ESTIMATE)) else {
            continue;
        };
        let body = ext.elements().find(|x| x.local() == "estimate");
        let number = |name: &str| body.and_then(|b| b.attr(name)?.trim().parse::<f64>().ok());
        let family = body
            .and_then(|b| b.attr("family"))
            .and_then(|f| Family::from_name(f.trim()));
        let upper = match (number("max"), number("p95")) {
            (Some(x), None) => Some((x, Upper::Max)),
            (None, Some(x)) => Some((x, Upper::P95)),
            _ => None,
        };
        match (family, number("min"), number("mode"), upper) {
            (Some(family), Some(min), Some(mode), Some((upper, upper_is))) => {
                // The share below a percentile: 0.95 when not given. A maximum has none, so a `q`
                // beside one is left at 0.95 too, as the writer leaves it out; otherwise the
                // estimate would not read back as written.
                let q = match (upper_is, body.and_then(|b| b.attr("q"))) {
                    (Upper::P95, Some(raw)) => match raw.trim().parse::<f64>() {
                        Ok(q) if q > 0.0 && q < 1.0 => q,
                        _ => {
                            notes.push(Note::warning(
                                Some(id),
                                format!(
                                    "the three-point estimate's `q` `{raw}` must be a share between 0 and 1; 0.95 is used"
                                ),
                            ));
                            stochcraft_model::DEFAULT_Q
                        }
                    },
                    _ => stochcraft_model::DEFAULT_Q,
                };
                out.insert(
                    e.id.clone(),
                    Estimate {
                        three_point: ThreePoint {
                            family,
                            min,
                            mode,
                            upper,
                            upper_is,
                            q,
                        },
                        source: body.and_then(|b| b.attr("source")).unwrap_or_default(),
                    },
                );
            }
            _ => notes.push(Note::error(
                Some(id),
                format!(
                    "a three-point estimate (`{}`) needs a family (triangular, pert, lognormal or weibull), a min, a mode and one of max or p95; it is ignored",
                    bpsim::ESTIMATE
                ),
            )),
        }
    }
    out
}

/// The finite buffer StochCraft's vendor extension gives element `id`, if any; and a note for
/// each StochCraft extension this version does not know (kept in the file all the same).
fn queue_capacity(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Option<u32> {
    let params = scenario.and_then(|s| s.params.get(id))?;
    let mut queue = None;
    for (key, e) in params {
        let Some(name) = key.strip_prefix("VendorExtension/") else {
            continue;
        };
        if name == bpsim::QUEUE_CAPACITY {
            let raw = bpsim::vendor_value(e).unwrap_or_default();
            match raw.trim().parse::<u32>() {
                Ok(q) => queue = Some(q),
                Err(_) => notes.push(Note::error(
                    Some(id),
                    format!(
                        "queue capacity `{raw}` must be a whole number of at least 0; there is no limit"
                    ),
                )),
            }
        } else if [
            bpsim::BREAKDOWN,
            bpsim::TRANSFER_TIME,
            bpsim::CHANGEOVER,
            bpsim::PROCESSING_TIME_BY,
            bpsim::PROCESSING_TIME_BY_RESOURCE,
            bpsim::ROUTING,
            bpsim::POWER,
            bpsim::PLANNED_RUN_TIME,
            bpsim::PATIENCE,
            bpsim::BALKING,
            bpsim::HEALTH_CHECK,
            bpsim::ON_SHIFT_END,
            bpsim::ABANDONED,
            bpsim::TURNED_AWAY,
            bpsim::BALKED,
            bpsim::SCRAP,
            bpsim::DEMAND,
            bpsim::TIME_IN_SYSTEM,
            bpsim::REWORK,
            bpsim::BATCH_SIZE,
            bpsim::UNBATCH,
            bpsim::CONVEYOR,
            bpsim::TRANSPORT,
            bpsim::QUANTITY,
            bpsim::STOP_COUNT,
            bpsim::STOP_WHEN_EMPTY,
            bpsim::ESTIMATE,
            bpsim::STARTING_CONTENTS,
            bpsim::DECISION,
            bpsim::PATH,
            bpsim::PLACE,
            bpsim::JUNCTION,
        ]
        .contains(&name)
        {
            // Read by `breakdown_of`, `transfer_of`, `routing_of`, `batching_of`,
            // `vendor_count`, `stop_of`, `estimates_of`, `starting_of` and `layout::site_of`.
        } else if name.starts_with(bpsim::STOCHCRAFT) {
            notes.push(Note::warning(
                Some(id),
                format!("the StochCraft extension `{name}` is not known to this version; it is kept in the file but not used"),
            ));
        }
    }
    queue
}

/// How StochCraft's vendor extension sets the size of element `id`'s waiting room
/// ([`bpsim::QUEUE_CAPACITY`]): per working server with `perWorkingServer="true"`, by timetable
/// with values `validFor` calendars in a `byShift` child, else fixed. Both: per working server,
/// with a note.
fn queue_limit_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> QueueLimit {
    let Some(ext) =
        scenario.and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::QUEUE_CAPACITY)))
    else {
        return QueueLimit::Fixed;
    };
    let unit = scenario.map_or(TimeUnit::Minutes, |s| s.settings.base_time_unit);
    let per = ext
        .attrs
        .iter()
        .find(|(n, _)| {
            n.split_once(':')
                .is_some_and(|(_, l)| l == "perWorkingServer")
        })
        .map(|(_, v)| crate::xml::unescape(v));
    let per = match per.as_deref().map(str::trim) {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(other) => {
            notes.push(Note::error(
                Some(id),
                format!("perWorkingServer on a queue capacity must be true or false, not `{other}`; the waiting room is fixed"),
            ));
            false
        }
    };
    let mut by_shift = Vec::new();
    if let Some(timed) = ext.elements().find(|e| e.local() == "byShift") {
        for (c, v) in bpsim::timed_values(timed, unit, notes, Some(id)) {
            match units(&v) {
                Some(q) => by_shift.push(Timed {
                    calendar: ElementId::unchecked(&c),
                    value: q,
                }),
                None => notes.push(Note::error(
                    Some(id),
                    format!("a queue capacity by calendar must be a whole number of at least 0, not {v:?}; it is ignored"),
                )),
            }
        }
    }
    if per {
        if !by_shift.is_empty() {
            notes.push(Note::warning(
                Some(id),
                "a queue capacity is either per working server or by calendar; it is per working server, and the values by calendar are ignored",
            ));
        }
        QueueLimit::PerWorkingServer
    } else if by_shift.is_empty() {
        QueueLimit::Fixed
    } else {
        QueueLimit::ByShift(by_shift)
    }
}

/// A whole number of at least 1 that StochCraft's vendor extension `name` gives element `id`,
/// if it has one; an error note (and none) for anything else.
fn vendor_count(
    scenario: Option<&Scenario>,
    id: &str,
    name: &str,
    what: &str,
    notes: &mut Vec<Note>,
) -> Option<u32> {
    let e = scenario.and_then(|s| s.param(id, &format!("VendorExtension/{name}")))?;
    let raw = bpsim::vendor_value(e).unwrap_or_default();
    match raw.trim().parse::<u32>() {
        Ok(n) if n >= 1 => Some(n),
        _ => {
            notes.push(Note::error(
                Some(id),
                format!("{what} (`{name}`) must be a whole number of at least 1, not `{raw}`; it is ignored"),
            ));
            None
        }
    }
}

/// A true-or-false vendor extension `name` on `id` (false when absent).
fn vendor_flag(scenario: Option<&Scenario>, id: &str, name: &str, notes: &mut Vec<Note>) -> bool {
    let Some(e) = scenario.and_then(|s| s.param(id, &format!("VendorExtension/{name}"))) else {
        return false;
    };
    let raw = bpsim::vendor_value(e).unwrap_or_default();
    match raw.trim() {
        "true" | "1" => true,
        "false" | "0" => false,
        other => {
            notes.push(Note::error(
                Some(id),
                format!("`{name}` must be true or false, not `{other}`; it is ignored"),
            ));
            false
        }
    }
}

/// Whether StochCraft's vendor extension makes end event `id` take scrap, and against which
/// task, if it names one.
fn scrap_of(scenario: Option<&Scenario>, id: &str) -> Option<Scrap> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::SCRAP))?;
    let charged_to = ext
        .elements()
        .find(|e| e.local() == "scrap")
        .and_then(|b| b.attr("chargedTo"))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .map(|c| ElementId::unchecked(&c));
    Some(Scrap { charged_to })
}

/// The customer demand StochCraft's vendor extension gives end event `id`, if any.
fn demand_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Option<Demand> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::DEMAND))?;
    let body = ext.elements().find(|e| e.local() == "demand");
    let quantity = body
        .and_then(|b| b.attr("quantity"))
        .and_then(|q| q.trim().parse::<f64>().ok());
    let per = body
        .and_then(|b| b.attr("per"))
        .and_then(|p| DemandPer::from_name(p.trim()));
    let calendar = body
        .and_then(|b| b.attr("calendar"))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .map(|c| ElementId::unchecked(&c));
    match (quantity, per) {
        (Some(quantity), Some(per)) => Some(Demand {
            quantity,
            per,
            calendar,
        }),
        _ => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "a demand (`{}`) needs a quantity and `per` (run, day, week or shift); it is ignored",
                    bpsim::DEMAND
                ),
            ));
            None
        }
    }
}

/// The time in system by percentile StochCraft's vendor extension asks end event `id` to
/// report, if any: a target time (a constant above 0, in `unit`) and a calendar whose active
/// time alone counts, each optional.
fn time_in_system_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<TimeInSystem> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::TIME_IN_SYSTEM))?;
    let Some(body) = ext.elements().find(|e| e.local() == "timeInSystem") else {
        notes.push(Note::error(
            Some(id),
            format!(
                "time in system by percentile (`{}`) needs a stochcraft:timeInSystem element; it is ignored",
                bpsim::TIME_IN_SYSTEM
            ),
        ));
        return None;
    };
    let calendar = body
        .attr("calendar")
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .map(|c| ElementId::unchecked(&c));
    let within = match body.elements().find(|e| e.local() == "within") {
        None => None,
        Some(w) => {
            let value = bpsim::default_value(w, unit, notes, Some(id));
            match dist_of(value, "the target time in system", id, notes) {
                Some(Dist::Constant(x)) if x.is_finite() && x > 0.0 => Some(x),
                _ => {
                    notes.push(Note::error(
                        Some(id),
                        "the target time in system must be a time above 0; the share within it is not reported",
                    ));
                    None
                }
            }
        }
    };
    Some(TimeInSystem { within, calendar })
}

/// The batch or split StochCraft's vendor extensions make task `id`, if any.
fn batching_of(
    scenario: Option<&Scenario>,
    id: &str,
    notes: &mut Vec<Note>,
) -> Option<ElementKind> {
    let batch = vendor_count(scenario, id, bpsim::BATCH_SIZE, "a batch size", notes)
        .map(|size| ElementKind::Batch { size });
    let unbatch = scenario
        .and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::UNBATCH)))
        .and_then(|e| {
            let raw = bpsim::vendor_value(e).unwrap_or_default();
            match raw.trim() {
                "true" | "1" => Some(ElementKind::Unbatch),
                "false" | "0" => None,
                other => {
                    notes.push(Note::error(
                        Some(id),
                        format!(
                            "`{}` must be true or false, not `{other}`; it is ignored",
                            bpsim::UNBATCH
                        ),
                    ));
                    None
                }
            }
        });
    match (batch, unbatch) {
        (Some(b), Some(_)) => {
            notes.push(Note::error(
                Some(id),
                "a task cannot both make batches and split them; it makes them",
            ));
            Some(b)
        }
        (b, u) => b.or(u),
    }
}

/// The conveyor StochCraft's vendor extension ([`bpsim::CONVEYOR`]) makes task `id`, if any.
/// Every number is needed; one that is missing or not a number is an error note, and the task
/// is then read as the plain task it is to other tools. Whether the numbers make a usable
/// conveyor is for the model's validation.
fn conveyor_of(
    scenario: Option<&Scenario>,
    id: &str,
    notes: &mut Vec<Note>,
) -> Option<ElementKind> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::CONVEYOR))?;
    let body = ext.elements().find(|e| e.local() == "conveyor");
    let mut bad = Vec::new();
    let mut number = |name: &'static str| {
        let x = body
            .and_then(|b| b.attr(name))
            .and_then(|raw| raw.trim().parse::<f64>().ok());
        if x.is_none() {
            bad.push(name);
        }
        x
    };
    let (length, speed, item_length, gap) = (
        number("length"),
        number("speed"),
        number("itemLength"),
        number("gap"),
    );
    let accumulating = body
        .and_then(|b| b.attr("accumulating"))
        .and_then(|raw| match raw.trim() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        });
    let raw_shape = body.and_then(|b| b.attr("shape"));
    let mut bad_shape_kind = false;
    let shape = match raw_shape.as_deref().map(str::trim) {
        None | Some("straight") => Some(ConveyorShape::Straight),
        Some("curve") => match (number("radius"), number("angle")) {
            (Some(radius), Some(angle)) => Some(ConveyorShape::Curve { radius, angle }),
            _ => None,
        },
        Some("spiral") => match (number("radius"), number("rise"), number("turns")) {
            (Some(radius), Some(rise), Some(turns)) => Some(ConveyorShape::Spiral {
                radius,
                rise,
                turns,
            }),
            _ => None,
        },
        Some(_) => {
            bad_shape_kind = true;
            None
        }
    };
    if accumulating.is_none() {
        bad.push("accumulating");
    }
    if bad_shape_kind {
        bad.push("shape");
    }
    match (length, speed, item_length, gap, accumulating, shape) {
        (
            Some(length),
            Some(speed),
            Some(item_length),
            Some(gap),
            Some(accumulating),
            Some(shape),
        ) => Some(ElementKind::Conveyor {
            length,
            speed,
            accumulating,
            item_length,
            gap,
            shape,
        }),
        _ => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "the conveyor (`{}`) needs `length`, `speed`, `accumulating`, `itemLength` and `gap` (plus `radius` and `angle` for `shape=\"curve\"`, or `radius`, `rise` and `turns` for `shape=\"spiral\"`); {} missing or not valid, so it is ignored",
                    bpsim::CONVEYOR,
                    bad.join(", ")
                ),
            ));
            None
        }
    }
}

/// The breakdowns StochCraft's vendor extension gives server `id`, if any; whether a failure
/// interrupts the job is BPSim's `Interruptible` (default false).
fn breakdown_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<Breakdown> {
    let s = scenario?;
    let ext = s.param(id, &format!("VendorExtension/{}", bpsim::BREAKDOWN))?;
    let body = ext.elements().find(|e| e.local() == "breakdown");
    let part = |local: &str, notes: &mut Vec<Note>| {
        let p = body?.elements().find(|e| e.local() == local)?;
        dist_of(
            bpsim::default_value(p, unit, notes, Some(id)),
            &format!("the breakdown's {local}"),
            id,
            notes,
        )
    };
    let (Some(time_to_failure), Some(repair)) =
        (part("timeToFailure", notes), part("repairTime", notes))
    else {
        notes.push(Note::error(
            Some(id),
            "a breakdown needs a timeToFailure and a repairTime distribution; the units never fail",
        ));
        return None;
    };
    let interruptible = match s
        .param(id, "PriorityParameters/Interruptible")
        .and_then(|p| bpsim::value(p, unit, notes, Some(id)))
    {
        Some(Value::Bool(b)) => b,
        None => false,
        Some(other) => {
            notes.push(Note::error(
                Some(id),
                format!("interruptible must be true or false, not {other:?}; false is used"),
            ));
            false
        }
    };
    let hands_on_while_down = match body
        .and_then(|b| b.attr("handsOnWhileDown"))
        .as_deref()
        .map(str::trim)
    {
        None | Some("true" | "1") => true,
        Some("false" | "0") => false,
        Some(other) => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "handsOnWhileDown on a breakdown must be true or false, not `{other}`; a unit under repair hands on its finished part"
                ),
            ));
            true
        }
    };
    Some(Breakdown {
        time_to_failure,
        repair,
        interruptible,
        hands_on_while_down,
    })
}

/// The transfer time StochCraft's vendor extension gives server `id`, if any, and whether it
/// holds the sender (attribute `holdsSender`, default true).
/// Server `id`'s setup: a changeover (StochCraft's vendor extension) if the file has one, else
/// BPSim's `SetUpTime` before every job.
fn setup_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<Setup> {
    // A setup of 0 is none: BPSim's default for an unspecified time.
    let every_job = scenario
        .and_then(|s| s.param(id, "TimeParameters/SetUpTime"))
        .and_then(|p| bpsim::value(p, unit, notes, Some(id)))
        .and_then(|v| dist_of(Some(v), "the setup time", id, notes))
        .filter(|d| *d != Dist::Constant(0.0));
    let Some(ext) =
        scenario.and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::CHANGEOVER)))
    else {
        return every_job.map(Setup::every_job);
    };
    if every_job.is_some() {
        notes.push(Note::warning(
            Some(id),
            "a task has both a SetUpTime and a changeover (stochcraft:changeover); only the changeover is simulated",
        ));
    }
    let body = ext.elements().find(|e| e.local() == "changeover");
    let property = body
        .and_then(|b| b.attr("property"))
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let time = body
        .and_then(|b| b.elements().find(|e| e.local() == "time"))
        .and_then(|t| bpsim::default_value(t, unit, notes, Some(id)))
        .and_then(|v| dist_of(Some(v), "the changeover time", id, notes));
    let (Some(property), Some(time)) = (property, time) else {
        notes.push(Note::error(
            Some(id),
            "a changeover needs a property and a time; the task has no setups",
        ));
        return None;
    };
    let mut by_change = Vec::new();
    for c in body
        .into_iter()
        .flat_map(|b| b.elements())
        .filter(|e| e.local() == "change")
    {
        let (Some(from), Some(to)) = (c.attr("from"), c.attr("to")) else {
            notes.push(Note::error(
                Some(id),
                "a changeover's change needs `from` and `to`; it is left out",
            ));
            continue;
        };
        let d = bpsim::default_value(c, unit, notes, Some(id))
            .and_then(|v| dist_of(Some(v), "a change's time", id, notes));
        match d {
            Some(time) => by_change.push(Change { from, to, time }),
            None => notes.push(Note::error(
                Some(id),
                format!("the change from `{from}` to `{to}` needs a time; it is left out"),
            )),
        }
    }
    Some(Setup {
        time,
        on_change_of: Some(property),
        by_change,
    })
}

/// Task `id`'s processing times by property value (StochCraft's vendor extension), if the
/// file gives them.
fn processing_by_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<ProcessingBy> {
    let ext = scenario.and_then(|s| {
        s.param(
            id,
            &format!("VendorExtension/{}", bpsim::PROCESSING_TIME_BY),
        )
    })?;
    let body = ext.elements().find(|e| e.local() == "processingTimeBy");
    // An empty property is kept (a table being filled in); the model's check reports times
    // without one.
    let Some(property) = body
        .and_then(|b| b.attr("property"))
        .map(|p| p.trim().to_owned())
    else {
        notes.push(Note::error(
            Some(id),
            "a processing time by property (stochcraft:processingTimeBy) needs a `property`; the task's own processing time applies to every entity",
        ));
        return None;
    };
    let mut by_value: Vec<ByValue> = Vec::new();
    for t in body
        .into_iter()
        .flat_map(|b| b.elements())
        .filter(|e| e.local() == "time")
    {
        let Some(value) = t.attr("value") else {
            notes.push(Note::error(
                Some(id),
                "a processing time by property needs a `value` for each time; that time is left out",
            ));
            continue;
        };
        if by_value.iter().any(|b| b.value == value) {
            notes.push(Note::error(
                Some(id),
                format!(
                    "a processing time by property gives the value `{value}` more than once; only the first is used"
                ),
            ));
            continue;
        }
        let d = bpsim::default_value(t, unit, notes, Some(id))
            .and_then(|v| dist_of(Some(v), "a processing time by property", id, notes));
        match d {
            Some(time) => by_value.push(ByValue { value, time }),
            None => notes.push(Note::error(
                Some(id),
                format!("the processing time for the value `{value}` needs a time; it is left out"),
            )),
        }
    }
    Some(ProcessingBy { property, by_value })
}

/// Task `id`'s service times by the pool that serves (StochCraft's vendor extension), if the
/// file gives them. An entry naming a pool the model lacks, or one the task does not need, is
/// kept for the model's check to report.
fn processing_by_resource_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<ProcessingByResource> {
    let ext = scenario.and_then(|s| {
        s.param(
            id,
            &format!("VendorExtension/{}", bpsim::PROCESSING_TIME_BY_RESOURCE),
        )
    })?;
    let body = ext
        .elements()
        .find(|e| e.local() == "processingTimeByResource");
    let mut by_resource: Vec<ByResource> = Vec::new();
    for t in body
        .into_iter()
        .flat_map(|b| b.elements())
        .filter(|e| e.local() == "time")
    {
        let Some(resource) = t.attr("resource") else {
            notes.push(Note::error(
                Some(id),
                "a processing time by resource needs a `resource` for each time; that time is left out",
            ));
            continue;
        };
        let resource = resource.trim().to_owned();
        if by_resource.iter().any(|b| b.resource.as_str() == resource) {
            notes.push(Note::error(
                Some(id),
                format!(
                    "a processing time by resource gives the resource `{resource}` more than once; only the first is used"
                ),
            ));
            continue;
        }
        let d = bpsim::default_value(t, unit, notes, Some(id))
            .and_then(|v| dist_of(Some(v), "a processing time by resource", id, notes));
        match d {
            Some(time) => by_resource.push(ByResource {
                resource: ElementId::unchecked(&resource),
                time,
            }),
            None => notes.push(Note::error(
                Some(id),
                format!(
                    "the processing time for the resource `{resource}` needs a time; it is left out"
                ),
            )),
        }
    }
    Some(ProcessingByResource { by_resource })
}

fn transfer_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<Transfer> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::TRANSFER_TIME))?;
    let element = ext.elements().find(|e| e.local() == "transferTime");
    let body = element.and_then(|b| bpsim::default_value(b, unit, notes, Some(id)));
    if body.is_none() {
        notes.push(Note::error(
            Some(id),
            "a transfer time needs a distribution or a constant; parts arrive at once",
        ));
        return None;
    }
    let holds = element.and_then(|e| e.attr("holdsSender"));
    let holds_sender = match holds.as_deref().map(str::trim) {
        None | Some("true" | "1") => true,
        Some("false" | "0") => false,
        Some(other) => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "holdsSender on a transfer time must be true or false, not `{other}`; the transfer holds the sender"
                ),
            ));
            true
        }
    };
    Some(Transfer {
        time: dist_of(body, "the transfer time", id, notes)?,
        holds_sender,
    })
}

/// The planned time to make one item StochCraft's vendor extension gives server `id`, if any.
fn planned_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<Dist> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::PLANNED_RUN_TIME))?;
    let body = ext
        .elements()
        .find(|e| e.local() == "plannedRunTime")
        .and_then(|b| bpsim::default_value(b, unit, notes, Some(id)));
    if body.is_none() {
        notes.push(Note::error(
            Some(id),
            "a planned run time needs a distribution or a constant; effectiveness and OEE are not reported",
        ));
        return None;
    }
    dist_of(body, "the planned run time", id, notes)
}

/// The patience StochCraft's vendor extension gives server `id`, if any.
fn patience_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<Patience> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::PATIENCE))?;
    let element = ext.elements().find(|e| e.local() == "patience");
    let body = element.and_then(|b| bpsim::default_value(b, unit, notes, Some(id)));
    if body.is_none() {
        notes.push(Note::error(
            Some(id),
            "a patience needs a distribution or a constant; entities wait for as long as it takes",
        ));
        return None;
    }
    let until = element.and_then(|e| e.attr("until"));
    let until = match until.as_deref().map(str::trim) {
        None => PatienceUntil::Start,
        Some(s) => PatienceUntil::from_name(s).unwrap_or_else(|| {
            notes.push(Note::error(
                Some(id),
                format!(
                    "until on a patience must be start or done, not `{s}`; entities give up only before their service starts"
                ),
            ));
            PatienceUntil::Start
        }),
    };
    Some(Patience {
        time: dist_of(body, "the patience", id, notes)?,
        until,
    })
}

/// The balking StochCraft's vendor extension gives server `id`, if any. A row that cannot be
/// read is left out, with an error note.
fn balking_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Option<Balking> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::BALKING))?;
    let Some(body) = ext.elements().find(|e| e.local() == "balking") else {
        notes.push(Note::error(
            Some(id),
            "balking needs a stochcraft:balking element; every entity joins",
        ));
        return None;
    };
    let counts_in_service = match body.attr("countsInService").as_deref().map(str::trim) {
        None | Some("false") => false,
        Some("true") => true,
        Some(other) => {
            notes.push(Note::error(
                Some(id),
                format!("countsInService on balking must be true or false, not `{other}`; it counts those waiting"),
            ));
            false
        }
    };
    let join = match body.attr("rule").as_deref().map(str::trim) {
        Some("reciprocal") => BalkJoin::Reciprocal,
        rule => {
            if let Some(other) = rule.filter(|r| *r != "table") {
                notes.push(Note::error(
                    Some(id),
                    format!("the rule of balking must be table or reciprocal, not `{other}`; it is read as a table"),
                ));
            }
            let rows = body
                .elements()
                .filter(|e| e.local() == "join")
                .filter_map(|row| {
                    let waiting = row.attr("waiting").and_then(|w| w.trim().parse::<u32>().ok());
                    let probability = row
                        .attr("probability")
                        .and_then(|p| p.trim().parse::<f64>().ok())
                        .filter(|p| p.is_finite());
                    match (waiting, probability) {
                        (Some(waiting), Some(probability)) => Some(BalkRow {
                            waiting,
                            probability,
                        }),
                        _ => {
                            notes.push(Note::error(
                                Some(id),
                                "a row of a balking table needs a whole number `waiting` of at least 0 and a number `probability`; it is left out",
                            ));
                            None
                        }
                    }
                })
                .collect();
            BalkJoin::Table(rows)
        }
    };
    Some(Balking {
        join,
        counts_in_service,
    })
}

/// The health check StochCraft's vendor extension gives server `id`, if any.
fn health_check_of(
    scenario: Option<&Scenario>,
    id: &str,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
) -> Option<HealthCheck> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::HEALTH_CHECK))?;
    let body = ext.elements().find(|e| e.local() == "healthCheck");
    let part = |local: &str, notes: &mut Vec<Note>| {
        let p = body?.elements().find(|e| e.local() == local)?;
        dist_of(
            bpsim::default_value(p, unit, notes, Some(id)),
            &format!("the health check's {local}"),
            id,
            notes,
        )
    };
    let (Some(interval), Some(restart)) = (part("interval", notes), part("restart", notes)) else {
        notes.push(Note::error(
            Some(id),
            "a health check needs an interval and a restart distribution; the units are never taken out",
        ));
        return None;
    };
    let raw = body.and_then(|b| b.attr("limit"));
    let limit = match raw.as_deref().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("INF") => Some(f64::INFINITY),
        Some(s) => s.parse::<f64>().ok().filter(|x| *x >= 0.0),
        None => None,
    };
    let Some(limit) = limit else {
        notes.push(Note::error(
            Some(id),
            format!(
                "a health check needs a limit of 0 or more, not `{}`; the units are never taken out",
                raw.unwrap_or_default()
            ),
        ));
        return None;
    };
    let keep = match body.and_then(|b| b.attr("keep")) {
        None => None,
        Some(k) => match k.trim().parse::<u32>() {
            Ok(k) => Some(k),
            Err(_) => {
                notes.push(Note::error(
                    Some(id),
                    format!(
                        "keep on a health check must be a whole number of at least 0, not `{k}`; no units are kept"
                    ),
                ));
                None
            }
        },
    };
    let on_takeout = match body.and_then(|b| b.attr("onTakeout")).as_deref().map(str::trim) {
        None => OnTakeout::Retry,
        Some(s) => OnTakeout::from_name(s).unwrap_or_else(|| {
            notes.push(Note::error(
                Some(id),
                format!(
                    "onTakeout on a health check must be retry or resume, not `{s}`; a job under way is retried"
                ),
            ));
            OnTakeout::Retry
        }),
    };
    let place_while_out = match body
        .and_then(|b| b.attr("placeWhileOut"))
        .as_deref()
        .map(str::trim)
    {
        None => PlaceWhileOut::Reserved,
        Some(s) => PlaceWhileOut::from_name(s).unwrap_or_else(|| {
            notes.push(Note::error(
                Some(id),
                format!(
                    "placeWhileOut on a health check must be reserved or open, not `{s}`; a unit out keeps its place"
                ),
            ));
            PlaceWhileOut::Reserved
        }),
    };
    Some(HealthCheck {
        interval,
        limit,
        restart,
        keep,
        on_takeout,
        place_while_out,
    })
}

/// What StochCraft's vendor extension says happens to a job under way on a unit of server
/// `id` that goes off shift ([`OnShiftEnd::Finish`] when none).
fn on_shift_end_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> OnShiftEnd {
    let Some(ext) =
        scenario.and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::ON_SHIFT_END)))
    else {
        return OnShiftEnd::Finish;
    };
    let raw = bpsim::vendor_value(ext).unwrap_or_default();
    OnShiftEnd::from_name(raw.trim()).unwrap_or_else(|| {
        notes.push(Note::error(
            Some(id),
            format!(
                "what happens to a job at a shift's end (`{}`) must be finish, retry or resume, not `{}`; the job finishes",
                bpsim::ON_SHIFT_END,
                raw.trim()
            ),
        ));
        OnShiftEnd::Finish
    })
}

/// The routing rule StochCraft's vendor extension gives exclusive gateway `id` (BPMN's own
/// when none).
fn routing_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Routing {
    let Some(ext) =
        scenario.and_then(|s| s.param(id, &format!("VendorExtension/{}", bpsim::ROUTING)))
    else {
        return Routing::Standard;
    };
    let raw = bpsim::vendor_value(ext).unwrap_or_default();
    match raw.trim() {
        "shortestQueue" => Routing::ShortestQueue,
        "divert" => Routing::Divert,
        "standard" => Routing::Standard,
        other => {
            notes.push(Note::error(
                Some(id),
                format!(
                    "the routing rule (`{}`) must be shortestQueue, divert or standard, not `{other}`; the gateway routes by its conditions or probabilities",
                    bpsim::ROUTING
                ),
            ));
            Routing::Standard
        }
    }
}

/// The power per state StochCraft's vendor extension gives server `id`, if any: kilowatts in
/// attributes `processing` and `idle` (both needed), and `blocked`, `failed` and `offShift`.
fn power_of(scenario: Option<&Scenario>, id: &str, notes: &mut Vec<Note>) -> Option<Power> {
    let ext = scenario?.param(id, &format!("VendorExtension/{}", bpsim::POWER))?;
    let body = ext.elements().find(|e| e.local() == "power");
    let mut bad = Vec::new();
    let mut number = |name: &'static str| {
        let raw = body.and_then(|b| b.attr(name))?;
        let x = raw.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        if x.is_none() {
            bad.push(name);
        }
        x
    };
    let power = match (number("processing"), number("idle")) {
        (Some(processing), Some(idle)) => Some(Power {
            processing,
            idle,
            blocked: number("blocked"),
            failed: number("failed"),
            off_shift: number("offShift"),
        }),
        _ => None,
    };
    if !bad.is_empty() {
        notes.push(Note::error(
            Some(id),
            format!(
                "the power (`{}`) while {} must be a number of kilowatts; it is ignored",
                bpsim::POWER,
                bad.join(", ")
            ),
        ));
        return None;
    }
    if power.is_none() {
        notes.push(Note::error(
            Some(id),
            format!(
                "the power (`{}`) needs `processing` and `idle` in kilowatts; it is ignored",
                bpsim::POWER
            ),
        ));
    }
    power
}

fn experiment(scenario: Option<&Scenario>, notes: &mut Vec<Note>) -> Experiment {
    let Some(s) = scenario.map(|s| &s.settings) else {
        return Experiment::default();
    };
    let unit = s.base_time_unit;
    let warmup = s.warmup.unwrap_or(0.0);
    // BPSim's duration includes the warm-up; StochCraft's excludes it.
    let duration = match s.duration {
        Some(d) if d > warmup => d - warmup,
        Some(d) => {
            notes.push(Note::error(
                None,
                format!("the scenario duration ({d}) must be longer than its warm-up ({warmup})"),
            ));
            d
        }
        None => {
            let default = unit.convert(8.0, TimeUnit::Hours);
            notes.push(Note::warning(
                None,
                format!(
                    "the scenario has no duration; {default} {} (8 hours) is used",
                    unit.bpsim_name()
                ),
            ));
            default
        }
    };
    let seed = s.seed.unwrap_or_else(|| {
        notes.push(Note::info(
            None,
            "the scenario has no seed; seed 1 is used so results can be reproduced",
        ));
        1
    });
    let start = s.start.as_deref().and_then(|t| {
        let d = DateTime::parse_iso(t);
        if d.is_none() {
            notes.push(Note::warning(
                None,
                format!("the scenario start `{t}` is not a date and time and is ignored"),
            ));
        }
        d
    });
    Experiment {
        time_unit: unit,
        length_unit: s.length_unit,
        layout_scale: s.layout_scale.unwrap_or(1.0),
        warmup,
        duration,
        replications: s.replication.unwrap_or(1),
        seed,
        start,
        stop: None,
        result_frequency: s.result_frequency,
        sequential: s.sequential.clone(),
        observed: s.observed.clone(),
        confidence: s.confidence.unwrap_or(0.95),
        headline: s.headline.clone(),
        sampling: s.sampling,
    }
}

/// Reads the model in `root` (a BPMN `definitions` or XPDL `Package`) with scenario `id` (or the
/// first input scenario). Returns the format, the scenario actually used and the model.
pub fn read_model(
    root: &Element,
    scenario_id: Option<&str>,
    notes: &mut Vec<Note>,
) -> Result<(Format, Option<Scenario>, Model), String> {
    let (format, process) = if root.is(BPMN, "definitions") {
        (Format::Bpmn, read_bpmn(root, notes))
    } else if root.is_any(&XPDL, "Package") {
        (Format::Xpdl, read_xpdl(root, notes))
    } else {
        return Err(format!(
            "`{}` is neither a BPMN 2.0 definitions nor an XPDL 2.2 package",
            root.name
        ));
    };
    let scenario = match bpsim::find_data(root) {
        Some(data) => match bpsim::read_scenario(data, scenario_id, notes) {
            Some(s) => {
                if s.version_1 {
                    notes.push(Note::info(None, "BPSim 1.0 data, read as BPSim 2.0"));
                }
                Some(s)
            }
            None if scenario_id.is_some() => {
                return Err(format!("no scenario `{}`", scenario_id.unwrap_or_default()));
            }
            None => {
                notes.push(Note::warning(
                    None,
                    "the file's BPSim data has no input scenario; defaults are used",
                ));
                None
            }
        },
        None => {
            notes.push(Note::warning(
                None,
                "the file has no BPSim simulation data; defaults are used",
            ));
            None
        }
    };
    let _ = NSS;
    let mut model = to_model(process, scenario.as_ref(), notes);
    if let (Some(data), Some(s)) = (bpsim::find_data(root), scenario.as_ref()) {
        model.monte_carlo = crate::mc::read(data, &s.settings.id, s.settings.base_time_unit, notes);
        model.agents = crate::agents::read(data, &s.settings.id, notes);
    }
    model.layout = layout(root, format, &model);
    Ok((format, scenario, model))
}

const BPMNDI: &str = "http://www.omg.org/spec/BPMN/20100524/DI";
const DC: &str = "http://www.omg.org/spec/DD/20100524/DC";

/// The shapes the file's diagram gives the model's elements (the first, if it has several):
/// BPMN DI's `BPMNShape` bounds, or XPDL's `NodeGraphicsInfo`.
pub(crate) fn layout(root: &Element, format: Format, model: &Model) -> BTreeMap<ElementId, Bounds> {
    let mut out = BTreeMap::new();
    for e in &model.elements {
        if let Some(b) = shape_bounds(root, format, e.id.as_str()) {
            out.insert(e.id.clone(), b);
        }
    }
    out
}

/// The bounds of the shape drawn for node `id`, if the file has one.
pub(crate) fn shape_bounds(root: &Element, format: Format, id: &str) -> Option<Bounds> {
    let f = |e: &Element, a: &str| e.attr(a).and_then(|v| v.trim().parse::<f64>().ok());
    let finite = |b: Bounds| {
        (b.x.is_finite() && b.y.is_finite() && b.width >= 0.0 && b.height >= 0.0).then_some(b)
    };
    match format {
        Format::Bpmn => {
            let shape = root.descendants().into_iter().find(|e| {
                e.is(BPMNDI, "BPMNShape") && e.attr("bpmnElement").as_deref() == Some(id)
            })?;
            let b = shape.child(&[DC], "Bounds")?;
            finite(Bounds {
                x: f(b, "x")?,
                y: f(b, "y")?,
                width: f(b, "width")?,
                height: f(b, "height")?,
            })
        }
        Format::Xpdl => {
            let act = root
                .descendants()
                .into_iter()
                .find(|e| e.is_any(&XPDL, "Activity") && e.attr("Id").as_deref() == Some(id))?;
            let info = act
                .child(&XPDL, "NodeGraphicsInfos")?
                .child(&XPDL, "NodeGraphicsInfo")?;
            let c = info.child(&XPDL, "Coordinates")?;
            finite(Bounds {
                x: f(c, "XCoordinate")?,
                y: f(c, "YCoordinate")?,
                width: f(info, "Width")?,
                height: f(info, "Height")?,
            })
        }
    }
}
