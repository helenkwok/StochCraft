//! Reading BPSim 2.0 and 1.0 data: scenarios, scenario parameters and element parameters.
//!
//! Reading is lenient (ROADMAP.md): parameter groups and parameters are found by name in any
//! order, the 1.0 and 2.0 namespaces are both accepted, and values in other time units are
//! converted to the scenario's base unit. What StochCraft cannot use yet becomes a [`Note`].

use std::collections::BTreeMap;

use stochcraft_model::{
    Dist, DrawMethod, ElementId, LengthUnit, Observation, Observed, Sequential, SequentialMeasure,
    TimeUnit,
};

use crate::Note;
use crate::duration;
use crate::xml::Element;

pub const NS2: &str = "http://www.bpsim.org/schemas/2.0";
pub const NS1: &str = "http://www.bpsim.org/schemas/1.0";
/// Both versions, for lenient reading.
pub const NSS: [&str; 2] = [NS2, NS1];

/// The namespace of StochCraft's vendor extensions' values.
pub const STOCHCRAFT_NS: &str = "https://helenkwok.github.io/StochCraft/bpsim/1";
/// The prefix StochCraft's vendor extension names start with.
pub const STOCHCRAFT: &str = "stochcraft:";
/// A server's finite buffer: `<bpsim:VendorExtension name="stochcraft:queueCapacity"
/// xmlns:stochcraft="…" stochcraft:value="3"/>` in the task's `ElementParameters`. With
/// `stochcraft:perWorkingServer="true"`, the value is the most waiting per working unit; with
/// a `stochcraft:byShift` child holding BPSim values `validFor` calendars, those are the most
/// waiting while each calendar is active, and the value applies outside them.
pub const QUEUE_CAPACITY: &str = "stochcraft:queueCapacity";

/// A block's starting contents, the entities inside it as every replication starts:
/// `<bpsim:VendorExtension name="stochcraft:startingContents" xmlns:stochcraft="…"
/// stochcraft:value="4"/>` in the block's `ElementParameters` (a task, a delay or a batch).
/// Absent, or 0, the block starts empty.
pub const STARTING_CONTENTS: &str = "stochcraft:startingContents";

/// A shared pool: `stochcraft:pool` with the value `true` on a resource's `ElementParameters`.
/// BPMN with BPSim cannot otherwise tell a pool that one task uses, or none, from a task's own
/// resource; a resource with this marker is always read as a pool. With the value `false`, a
/// resource one task needs a single unit of is that task's own even when its quantity varies by
/// calendar (a task's units by shift); without the marker such a resource is a pool.
pub const POOL: &str = "stochcraft:pool";

/// The vendor extension for a server's breakdowns: a `stochcraft:breakdown` element holding
/// `stochcraft:timeToFailure` and `stochcraft:repairTime`, each a BPSim distribution, in the
/// task's `ElementParameters`. Whether a failure interrupts the job is BPSim's own
/// `PriorityParameters/Interruptible`.
pub const BREAKDOWN: &str = "stochcraft:breakdown";

/// The vendor extension for the time a part takes to reach a server: a
/// `stochcraft:transferTime` element holding one BPSim distribution or constant, in the
/// receiving task's `ElementParameters`; with the attribute `holdsSender="false"`, a sending
/// task's resource is free at once (a minimum time in the buffer).
pub const TRANSFER_TIME: &str = "stochcraft:transferTime";

/// The vendor extension for a server's changeovers: a `stochcraft:changeover` element whose
/// attribute `property` names the property whose value changing makes a unit set up, holding a
/// `stochcraft:time` (a BPSim distribution or constant) and any number of `stochcraft:change`
/// elements, each with attributes `from` and `to` and a distribution, for particular changes. A
/// setup before every job is BPSim's own `TimeParameters/SetUpTime`.
pub const CHANGEOVER: &str = "stochcraft:changeover";

/// The vendor extension for a task's processing time by the value of an entity property (a
/// time by product type): a `stochcraft:processingTimeBy` element whose attribute `property`
/// names the property, holding any number of `stochcraft:time` elements, each with an attribute
/// `value` and a BPSim distribution or constant, in the task's `ElementParameters`. An entity
/// whose value (as text) has a time takes it; any other takes the task's own
/// `TimeParameters/ProcessingTime`. BPSim 2.0 has one processing time per task, for every
/// token.
pub const PROCESSING_TIME_BY: &str = "stochcraft:processingTimeBy";

/// The vendor extension for a task with shared resources' service time by the pool whose units
/// serve the entity (servers that differ in speed): a `stochcraft:processingTimeByResource`
/// element holding any number of `stochcraft:time` elements, each with an attribute `resource`
/// (the pool's id) and a BPSim distribution or constant, in the task's `ElementParameters`. An
/// entity served by units of a pool that has a time takes it, ahead of the time by property and
/// the task's own `TimeParameters/ProcessingTime`; a take that spans pools counts the pool
/// that supplied its first unit. BPSim 2.0 has one processing time per task, for every token and
/// every resource.
pub const PROCESSING_TIME_BY_RESOURCE: &str = "stochcraft:processingTimeByResource";

/// The vendor extension that names the decision table an element uses (ROADMAP M5.5, D30): a
/// `stochcraft:decision` element with attributes `file` (the `.dmn` file, relative to the model's
/// file), `decision` (the decision's id there) and, on a gateway whose table has several
/// outputs, `route` (the output to route by), in the element's `ElementParameters`. As an
/// entity enters, the table is evaluated on its properties and the outputs are written back as
/// properties; see [`crate::dmn`].
pub const DECISION: &str = "stochcraft:decision";

/// An exclusive gateway's routing rule: `stochcraft:routing` with the value `shortestQueue` on
/// the gateway's `ElementParameters` sends each entity to the way with the shortest queue that
/// has room.
pub const ROUTING: &str = "stochcraft:routing";

/// The vendor extension for the power a server's units draw in each state: a
/// `stochcraft:power` element with attributes `processing` and `idle` (needed) and `blocked`,
/// `failed` and `offShift`, each in kilowatts, in the task's `ElementParameters`.
pub const POWER: &str = "stochcraft:power";

/// The vendor extension for a server's planned time to make one item (ISO 22400-2's planned
/// runtime per item), for the OEE results: a `stochcraft:plannedRunTime` element holding one
/// BPSim distribution or constant (its mean is the plan), in the task's `ElementParameters`.
/// It does not change the simulation.
pub const PLANNED_RUN_TIME: &str = "stochcraft:plannedRunTime";

/// The vendor extension for a server's patience: a `stochcraft:patience` element holding one
/// BPSim distribution or constant, the time an entity waits before it gives up, with an
/// attribute `until`: `start` (the default; it gives up if its service has not started) or
/// `done` (if its service is not done), in the task's `ElementParameters`. BPSim 2.0 has no
/// parameter for it: its `QueueTime` and `WaitTime` are times every entity spends (parts of
/// the lag time), and a boundary timer's `InterTriggerTimer` is a repeating interval, not a
/// deadline drawn per entity.
pub const PATIENCE: &str = "stochcraft:patience";

/// The vendor extension for balking at a server: a `stochcraft:balking` element, in the task's
/// `ElementParameters`, with an attribute `rule`: `table` (the default: the chance of joining
/// from each number found on, in `stochcraft:join` children with attributes `waiting` and
/// `probability`, in increasing order of `waiting`) or `reciprocal` (1/(n + 1)), and an
/// optional `countsInService="true"` (n counts those in service as well as those waiting).
/// BPSim 2.0 has no parameter for it.
pub const BALKING: &str = "stochcraft:balking";

/// The vendor extension for a server's health check: a `stochcraft:healthCheck` element with
/// attributes `limit` (the most entities waiting per working unit that passes; `INF` for no
/// limit), optional `keep` (the fewest units left working), optional `onTakeout` (`retry`,
/// the default, or `resume`) and optional `placeWhileOut` (`reserved`, the default: with a
/// finite buffer, a unit out keeps a place of it, as a failed unit does; or `open`: it holds
/// none), holding `stochcraft:interval` and `stochcraft:restart`, each a BPSim distribution, in
/// the task's `ElementParameters`. BPSim 2.0 has nothing for it.
pub const HEALTH_CHECK: &str = "stochcraft:healthCheck";

/// What happens to a job under way on a unit of a task's own resource that goes off shift:
/// `stochcraft:onShiftEnd` with the value `finish` (the default: the unit finishes it first),
/// `retry` (back to the head of the queue at once, its work wasted) or `resume` (it waits on
/// the unit and resumes when the unit is on shift again), on the task's `ElementParameters`.
pub const ON_SHIFT_END: &str = "stochcraft:onShiftEnd";

/// A batch: `stochcraft:batchSize` on a task's `ElementParameters`, the number of entities it
/// collects before sending them on together (a whole number of at least 1).
pub const BATCH_SIZE: &str = "stochcraft:batchSize";

/// A split: `stochcraft:unbatch` with the value `true` on a task's `ElementParameters` sends
/// each batch's entities on one by one.
pub const UNBATCH: &str = "stochcraft:unbatch";

/// A conveyor: a `stochcraft:conveyor` element on a task's `ElementParameters` with attributes
/// `length`, `speed` (in the scenario's length unit per its base time unit), `accumulating`
/// (`true` or `false`), `itemLength` and `gap`, plus optional `shape` (`straight`, `curve` with
/// `radius` and `angle`, or `spiral` with `radius`, `rise` and `turns`). A task carrying it reads
/// as a conveyor; other tools see a plain task.
pub const CONVEYOR: &str = "stochcraft:conveyor";

/// A conveyor's track (ROADMAP.md, M5.5, D23 and D24): a `stochcraft:path` element on the
/// conveyor's `ElementParameters` with a start frame (`x`, `y`, `z`, `heading`), the belt's
/// `width` and `line`, `arc` and `helix` segments ([`crate::layout`]). The conveyor's length is
/// its path's; a `length` that differs is an override.
pub const PATH: &str = "stochcraft:path";

/// A block's place on the floor: a `stochcraft:place` element on its `ElementParameters`, with a
/// frame (`x`, `y`, `z`, `heading`) or a conveyor (`path`) and a distance along it (`s`).
pub const PLACE: &str = "stochcraft:place";

/// A junction between two conveyors (ROADMAP.md, M5.5): a `stochcraft:junction` element on the
/// `ElementParameters` of the sequence flow that joins them, with the attributes `kind`
/// (`inline`, `side` or `turntable`; `inline` when left out) and `transfer` (the time across
/// it, in the scenario's base time unit; 0 when left out).
pub const JUNCTION: &str = "stochcraft:junction";

/// Look-only scenery: a `stochcraft:scene` element, a child of the scenario, holding `object`
/// elements, each with an `id`, a `kind`, a frame and a size. The run never reads it.
pub const SCENE: &str = "stochcraft:scene";

/// A transport: a `stochcraft:transport` element on a task's `ElementParameters` with the
/// attribute `pool` (the id of a mobile resource) and the children `load` and `unload`, each
/// holding a BPSim distribution. A task carrying it reads as a transport; other tools see a
/// plain task.
pub const TRANSPORT: &str = "stochcraft:transport";

/// A mobile pool: a `stochcraft:mobility` element on a resource's `ElementParameters` with the
/// attributes `speedEmpty` and `speedLoaded` (in the scenario's length unit per its base time
/// unit), `home` (the id of an element) and `afterJob` (`stay` or `goHome`).
pub const MOBILITY: &str = "stochcraft:mobility";

/// Length units per drawing unit of the diagram (1 without it): `stochcraft:layoutScale` on the
/// scenario's `ScenarioParameters`, a number.
pub const LAYOUT_SCALE: &str = "stochcraft:layoutScale";

/// The confidence level of the results' intervals (`0.9`, `0.95` or `0.99`; 0.95 without
/// it): `stochcraft:confidence` on the scenario.
pub const CONFIDENCE: &str = "stochcraft:confidence";

/// The unit lengths are in (`mm`, `cm`, `m`, `km`, `in` or `ft`; metres without it):
/// `stochcraft:lengthUnit` on the scenario's `ScenarioParameters`.
pub const LENGTH_UNIT: &str = "stochcraft:lengthUnit";

/// How the gamma, beta, truncated normal, Poisson and binomial are drawn: `stochcraft:sampling`
/// on the scenario, `inverse` (by inversion, one uniform each; the default, left out unless it
/// overrides an inherited scenario's) or
/// `fast` (by rejection, as StochCraft drew them before 29 November 2026).
pub const SAMPLING: &str = "stochcraft:sampling";

/// Sequential replications: a `stochcraft:sequential` element on the scenario's
/// `ScenarioParameters` with the attributes `relative` (the half-width as a share of the mean,
/// 0.05 without it), `points` (the half-width of a share in percentage points, 1 without it)
/// and `max` (the most replications, 200 without it), and, to watch one result rather than
/// every key measure, `element` and `metric` (its name in the results) with an optional
/// `halfWidth` in the metric's own unit. The scenario's `replication` is the number run first.
/// The value `off` (`stochcraft:value="off"`) turns off what an inherited scenario sets.
pub const SEQUENTIAL: &str = "stochcraft:sequential";

/// Real measurements the results are checked against (black-box validation): a
/// `stochcraft:observed` vendor extension on the scenario holding a `stochcraft:observed`
/// element with one `stochcraft:observation` child for each result: `element` (a block or pool
/// id) and `metric` (its name in the results), and one of `value` (the observed value, with an
/// optional `halfWidth`, that of its own 95% interval, and an optional `tolerance` above 0, the
/// difference that still counts as agreeing), `atMost` and `atLeast`, in the metric's
/// own unit (a share as a fraction). Only elements in StochCraft's own namespace count. A
/// scenario that inherits another has its own list or none: the value `off`
/// (`stochcraft:value="off"`) clears what an inherited scenario sets.
pub const OBSERVED: &str = "stochcraft:observed";

/// The one result the model's question asks for: a `stochcraft:headline` vendor extension on the
/// scenario holding a `stochcraft:headline` element with a `name` (what it is, in the model's own
/// words) and one `stochcraft:term` child for each result it adds up: `element` (a block id) and
/// `metric` (its name in the results). The sum is taken in each replication and summarised
/// across them. A scenario that inherits another inherits it, or replaces it with its own: the
/// value `off` (`stochcraft:value="off"`) removes what an inherited scenario sets.
pub const HEADLINE: &str = "stochcraft:headline";

/// An agent-based model (decision D16): a `stochcraft:agents` vendor extension on the scenario,
/// holding a `stochcraft:agents` element with its agent types (each naming its SCXML state
/// chart), populations (with a network and a grid), the environment, statistics and the stepped
/// mode. The file has no process; the scenario gives the run's length, replications, seed and
/// time unit. See `crate::agents`.
pub const AGENTS: &str = "stochcraft:agents";

/// A Monte Carlo model (decision D15): a `stochcraft:monteCarlo` vendor extension on the
/// scenario, holding a `stochcraft:monteCarlo` element with an optional `sampling` (`random`,
/// the default, `latinHypercube`, `antithetic` or `sobol`; a reader that does not know the last
/// two warns and uses random) and the children `input` (`name`, `unit`: an input's unit;
/// the inputs themselves are the scenario's `ScenarioParameters/PropertyParameters`), `output`
/// (`name`, `expression`, optional `unit`, one of `atMost` and `atLeast`, `role` (`key` or
/// `working`) and `summary` (`rms`)), `correlation`
/// (`a`, `b` and `rank`, a rank correlation strictly between -1 and 1) and `stop` (`relative`
/// and `max`: more trials until every output's mean is within that share of itself). The file
/// has no process; the scenario's `replication` is the number of trials. See `crate::mc`.
pub const MONTE_CARLO: &str = "stochcraft:monteCarlo";

/// A bill of materials: `stochcraft:quantity` on the `ElementParameters` of a sequence flow
/// into a parallel gateway, the number of entities from it in each one the join sends on.
pub const QUANTITY: &str = "stochcraft:quantity";

/// Rework: `stochcraft:rework` with the value `true` on a sequence flow's `ElementParameters`:
/// entities taking it failed their quality requirements and go back to be worked on again,
/// counted against the last server they finished at (ISO 22400-2's rework quantity).
pub const REWORK: &str = "stochcraft:rework";

/// The way for entities that give up: `stochcraft:abandoned` with the value `true` on the
/// `ElementParameters` of a sequence flow out of a task with a patience, besides its ordinary
/// way out.
pub const ABANDONED: &str = "stochcraft:abandoned";

/// The way for entities turned away: `stochcraft:turnedAway` with the value `true` on the
/// `ElementParameters` of a sequence flow out of a task with a finite waiting room, besides
/// its ordinary way out. Entities finding no room take it at once.
pub const TURNED_AWAY: &str = "stochcraft:turnedAway";

/// The way for entities that balk: `stochcraft:balked` with the value `true` on the
/// `ElementParameters` of a sequence flow out of a task with balking, besides its ordinary way
/// out. Entities not joining take it at once.
pub const BALKED: &str = "stochcraft:balked";

/// Scrap: a `stochcraft:scrap` element on an end event's `ElementParameters`: what reaches it
/// is scrap (ISO 22400-2's scrap quantity), counted against the task its attribute `chargedTo`
/// names, or else the last task with a resource of its own each entity finished at.
pub const SCRAP: &str = "stochcraft:scrap";

/// Customer demand: a `stochcraft:demand` element on an end event's `ElementParameters`, with
/// attributes `quantity` (parts, above 0), `per` (`run`, `day`, `week` or `shift`) and an
/// optional `calendar` whose active time is the time available (needed for `shift`), for takt.
pub const DEMAND: &str = "stochcraft:demand";

/// Time in system by percentile: a `stochcraft:timeInSystem` element on an end event's
/// `ElementParameters`, with an optional `stochcraft:within` holding a BPSim value (the target
/// time, for the share done within it) and an optional attribute `calendar` whose active time
/// alone counts (working time).
pub const TIME_IN_SYSTEM: &str = "stochcraft:timeInSystem";

/// A terminating experiment's stop on a target count: `stochcraft:stopCount` on an element's
/// `ElementParameters`, the run ending once that many entities have left the element.
pub const STOP_COUNT: &str = "stochcraft:stopCount";

/// A terminating experiment's stop when a task empties: `stochcraft:stopWhenEmpty` with the
/// value `true` on the task's `ElementParameters`.
pub const STOP_WHEN_EMPTY: &str = "stochcraft:stopWhenEmpty";

/// A three-point estimate that an element's time distribution was fitted from: a
/// `stochcraft:estimate` element with attributes `family`, `min`, `mode`, `max` or `p95`, and
/// `source`, in the element's `ElementParameters`.
pub const ESTIMATE: &str = "stochcraft:estimate";

/// A vendor extension's value: its attribute named `value` in another namespace (any prefix),
/// else its text.
pub fn vendor_value(e: &Element) -> Option<String> {
    e.attrs
        .iter()
        .find(|(n, _)| {
            n.split_once(':')
                .is_some_and(|(p, l)| p != "xmlns" && l == "value")
        })
        .map(|(_, v)| crate::xml::unescape(v))
        .or_else(|| {
            let t = e.text();
            (!t.trim().is_empty()).then_some(t)
        })
}

/// The parameter groups of `ElementParameters`, in schema order.
pub const GROUPS: [&str; 6] = [
    "TimeParameters",
    "ControlParameters",
    "ResourceParameters",
    "PriorityParameters",
    "CostParameters",
    "PropertyParameters",
];

/// A scenario's settings, in its base time unit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScenarioSettings {
    pub id: String,
    pub name: Option<String>,
    pub replication: Option<u32>,
    pub seed: Option<u64>,
    pub base_time_unit: TimeUnit,
    /// BPSim's duration, which includes the warm-up.
    pub duration: Option<f64>,
    pub warmup: Option<f64>,
    /// The scenario's start (BPSim `Start`), as written: an XML Schema date-time.
    pub start: Option<String>,
    /// `baseResultFrequency`, an `xs:duration`, in seconds.
    pub result_frequency: Option<f64>,
    /// The unit lengths are in ([`LENGTH_UNIT`]); metres unless given.
    pub length_unit: LengthUnit,
    /// Length units per drawing unit ([`LAYOUT_SCALE`]); 1 unless given.
    pub layout_scale: Option<f64>,
    /// The confidence level of the results ([`CONFIDENCE`]); 0.95 unless given.
    pub confidence: Option<f64>,
    /// How distributions are drawn ([`SAMPLING`]); by inversion unless given.
    pub sampling: DrawMethod,
    /// Sequential replications ([`SEQUENTIAL`]); `None` without them or where turned off.
    pub sequential: Option<Sequential>,
    /// The observed data ([`OBSERVED`]); empty without any or where turned off.
    pub observed: Vec<Observation>,
    /// The headline result ([`HEADLINE`]); `None` without one.
    pub headline: Option<stochcraft_model::Headline>,
    /// Look-only scenery ([`SCENE`]), in id order; empty without any.
    pub scene: Vec<stochcraft_model::Scenery>,
}

/// A BPSim `Calendar` as the file has it: id, name and iCalendar text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CalendarText {
    pub id: String,
    pub name: Option<String>,
    pub text: String,
}

/// One scenario with `inherits` resolved: for each referenced element, its parameters by
/// `Group/Name` (and `PropertyParameters/Property/<name>` for properties), the last definition
/// winning as the specification requires.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scenario {
    pub settings: ScenarioSettings,
    pub params: BTreeMap<String, BTreeMap<String, Element>>,
    /// Whether the data used the BPSim 1.0 namespace.
    pub version_1: bool,
    /// The calendars of the scenario and those it inherits, in file order (a scenario's own
    /// replacing an inherited one with the same id).
    pub calendars: Vec<CalendarText>,
}

impl Scenario {
    pub fn param(&self, element: &str, key: &str) -> Option<&Element> {
        self.params.get(element)?.get(key)
    }

    /// Every parameter of `element` whose key starts with `prefix` (a list such as
    /// `ResourceParameters/Role/`), in key order.
    pub fn params_with_prefix<'a>(
        &'a self,
        element: &str,
        prefix: &'a str,
    ) -> impl Iterator<Item = &'a Element> + 'a {
        self.params
            .get(element)
            .into_iter()
            .flat_map(move |m| {
                m.range(prefix.to_owned()..)
                    .take_while(move |(k, _)| k.starts_with(prefix))
            })
            .map(|(_, v)| v)
    }
}

fn parse_unit(s: &str, notes: &mut Vec<Note>, at: Option<&str>) -> Option<TimeUnit> {
    let u = TimeUnit::from_bpsim_name(s.trim());
    if u.is_none() {
        notes.push(Note::warning(
            at,
            format!("unknown time unit `{s}`; the scenario's base unit is used"),
        ));
    }
    u
}

/// Finds the `BPSimData` element anywhere under `root` (inside a BPMN relationship's extension
/// elements, directly in an XPDL package, or as the root of a standalone file).
pub fn find_data(root: &Element) -> Option<&Element> {
    if root.is_any(&NSS, "BPSimData") {
        return Some(root);
    }
    // BPSim 2.0 data wins over 1.0 data when a file carries both.
    let all = root.descendants();
    let pick = |ns: &str| all.iter().copied().find(|e| e.is(ns, "BPSimData"));
    pick(NS2).or_else(|| pick(NS1))
}

/// The ids and names of the input scenarios (result scenarios, which carry a `result`
/// attribute, are outputs and left out).
pub fn scenario_list(data: &Element) -> Vec<(String, Option<String>)> {
    data.children_named(&NSS, "Scenario")
        .filter(|s| s.attr("result").is_none())
        .filter_map(|s| Some((s.attr("id")?, s.attr("name"))))
        .collect()
}

/// An input scenario as a file lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioInfo {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    /// The scenario it inherits its values from (BPSim `inherits`), if any.
    pub inherits: Option<String>,
}

/// The input scenarios of [`scenario_list`] with their descriptions and what each inherits from.
pub fn scenario_details(data: &Element) -> Vec<ScenarioInfo> {
    data.children_named(&NSS, "Scenario")
        .filter(|s| s.attr("result").is_none())
        .filter_map(|s| {
            Some(ScenarioInfo {
                id: s.attr("id")?,
                name: s.attr("name"),
                description: s.attr("description"),
                inherits: s.attr("inherits"),
            })
        })
        .collect()
}

/// Reads scenario `id` (or the first input scenario), resolving `inherits`.
pub fn read_scenario(data: &Element, id: Option<&str>, notes: &mut Vec<Note>) -> Option<Scenario> {
    let scenarios: Vec<&Element> = data.children_named(&NSS, "Scenario").collect();
    let by_id = |want: &str| {
        scenarios
            .iter()
            .copied()
            .find(|s| s.attr("id").as_deref() == Some(want))
    };
    let chosen = match id {
        Some(want) => by_id(want)?,
        None => scenarios
            .iter()
            .copied()
            .find(|s| s.attr("result").is_none())?,
    };
    // The inheritance chain, root first; a cycle stops at the first repeat.
    let mut chain = vec![chosen];
    while let Some(parent) = chain.last().and_then(|s| s.attr("inherits")) {
        match by_id(&parent) {
            Some(p) if !chain.contains(&p) => chain.push(p),
            Some(_) => {
                notes.push(Note::warning(
                    None,
                    format!("scenario inheritance loops at `{parent}`"),
                ));
                break;
            }
            None => {
                notes.push(Note::warning(
                    None,
                    format!("inherited scenario `{parent}` does not exist"),
                ));
                break;
            }
        }
    }
    chain.reverse();
    let mut sc = Scenario {
        version_1: data.ns.as_deref() == Some(NS1),
        ..Scenario::default()
    };
    sc.settings.id = chosen.attr("id").unwrap_or_default();
    sc.settings.name = chosen.attr("name");
    for s in &chain {
        if let Some(p) = s.child(&NSS, "ScenarioParameters") {
            read_settings(p, &mut sc.settings, notes);
        }
        let exts: Vec<&Element> = s
            .child(&NSS, "ScenarioParameters")
            .into_iter()
            .flat_map(|p| p.children_named(&NSS, "VendorExtension"))
            .chain(s.children_named(&NSS, "VendorExtension"))
            .collect();
        read_extensions(&exts, &mut sc.settings, notes);
        for ep in s.children_named(&NSS, "ElementParameters") {
            let Some(r) = ep.attr("elementRef") else {
                continue;
            };
            let target = sc.params.entry(r).or_default();
            for group in ep.elements() {
                let g = group.local().to_owned();
                if group.local() == "VendorExtension" {
                    let name = group.attr("name").unwrap_or_default();
                    target.insert(format!("VendorExtension/{name}"), group.clone());
                    continue;
                }
                for p in group.elements() {
                    let key = match (p.local(), p.attr("name")) {
                        ("Property", Some(n)) => format!("{g}/Property/{n}"),
                        // Several roles are allowed; keep each.
                        ("Role", _) => format!("{g}/Role/{}", target.len()),
                        (l, _) => format!("{g}/{}", normalise_param(l)),
                    };
                    // An inheriting scenario overrides only the values it provides: a parameter
                    // that only adds result requests keeps the inherited value.
                    let has_value = p.elements().any(|v| v.local() != "ResultRequest");
                    if has_value || !target.contains_key(&key) {
                        target.insert(key, p.clone());
                    }
                }
            }
        }
        for c in s.children_named(&NSS, "Calendar") {
            let Some(id) = c.attr("id") else {
                notes.push(Note::warning(None, "a calendar without an id is ignored"));
                continue;
            };
            let cal = CalendarText {
                id,
                name: c.attr("name"),
                text: c.text(),
            };
            match sc.calendars.iter_mut().find(|x| x.id == cal.id) {
                Some(old) => *old = cal,
                None => sc.calendars.push(cal),
            }
        }
    }
    Some(sc)
}

/// Accepts common spellings: the schema's `SetUpTime` and the specification's `setupTime`.
fn normalise_param(local: &str) -> &str {
    match local {
        "SetupTime" => "SetUpTime",
        other => other,
    }
}

/// The sequential replications a [`SEQUENTIAL`] vendor extension sets: `None` for `off`. A value
/// that cannot be read is noted and its default used.
fn read_sequential(ext: &Element, notes: &mut Vec<Note>) -> Option<Sequential> {
    if vendor_value(ext).is_some_and(|v| matches!(v.trim(), "off" | "false" | "0")) {
        return None;
    }
    let mut x = Sequential::default();
    let Some(body) = ext.elements().find(|e| e.local() == "sequential") else {
        return Some(x);
    };
    let mut bad = |name: &str, raw: &str, what: &str| {
        notes.push(Note::warning(
            None,
            format!("sequential `{name}` `{raw}` is not {what} and is ignored"),
        ));
    };
    for (name, slot) in [("relative", &mut x.relative), ("points", &mut x.points)] {
        if let Some(raw) = body.attr(name) {
            match raw.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => *slot = v,
                _ => bad(name, &raw, "a number above 0"),
            }
        }
    }
    if let Some(raw) = body.attr("max") {
        match raw.trim().parse::<u32>() {
            Ok(v) if v > 0 => x.max = v,
            _ => bad("max", &raw, "a whole number above 0"),
        }
    }
    let element = body.attr("element").map(|e| e.trim().to_owned());
    let metric = body.attr("metric").map(|m| m.trim().to_owned());
    if let (Some(element), Some(metric)) = (&element, &metric)
        && !element.is_empty()
        && !metric.is_empty()
    {
        let half_width = body
            .attr("halfWidth")
            .and_then(|raw| match raw.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => Some(v),
                _ => {
                    bad("halfWidth", &raw, "a number above 0");
                    None
                }
            });
        x.measure = Some(SequentialMeasure {
            element: ElementId::unchecked(element),
            metric: metric.clone(),
            half_width,
        });
    } else if element.is_some() || metric.is_some() {
        notes.push(Note::warning(
            None,
            "a sequential result needs both `element` and `metric`; every key measure is watched instead",
        ));
    }
    Some(x)
}

/// A number attribute of an observation: `None` where it is absent, or why it is no number.
fn observation_number(o: &Element, name: &str) -> Result<Option<f64>, String> {
    match o.attr(name) {
        None => Ok(None),
        Some(raw) => match raw.trim().parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(Some(v)),
            _ => Err(format!("has a `{name}` `{raw}` that is not a number")),
        },
    }
}

/// What an observation is checked against: exactly one of `value` (with an optional `halfWidth`
/// of at least 0 and an optional `tolerance` above 0), `atMost` and `atLeast`; or why it cannot
/// be read.
fn read_observed_target(o: &Element) -> Result<Observed, String> {
    let value = observation_number(o, "value")?;
    let at_most = observation_number(o, "atMost")?;
    let at_least = observation_number(o, "atLeast")?;
    let half_width = observation_number(o, "halfWidth")?;
    let tolerance = observation_number(o, "tolerance")?;
    let sets = match o.attr("n") {
        None => None,
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(m) if m >= 2 => Some(m),
            _ => {
                return Err(format!(
                    "has an `n` `{raw}` that is not a whole number of 2 or more"
                ));
            }
        },
    };
    if sets.is_some() && half_width.is_none() {
        return Err("has an `n` without a `halfWidth`".to_owned());
    }
    if half_width.is_some_and(|h| h < 0.0) {
        return Err("has a `halfWidth` below 0".to_owned());
    }
    if tolerance.is_some_and(|t| t <= 0.0) {
        return Err("has a `tolerance` that is not above 0".to_owned());
    }
    match (value, at_most, at_least) {
        (Some(value), None, None) => Ok(Observed::Value {
            value,
            half_width,
            tolerance,
            sets,
        }),
        (None, Some(_) | None, Some(_) | None) if tolerance.is_some() => {
            Err("has a `tolerance` without a `value`".to_owned())
        }
        (None, Some(x), None) => Ok(Observed::AtMost(x)),
        (None, None, Some(x)) => Ok(Observed::AtLeast(x)),
        _ => Err("needs exactly one of `value`, `atMost` and `atLeast`".to_owned()),
    }
}

/// The observed data an [`OBSERVED`] vendor extension sets: empty for `off`. An observation that
/// cannot be read is noted and left out; of two for one result the first stays. Only elements in
/// StochCraft's namespace count.
fn read_observed(ext: &Element, notes: &mut Vec<Note>) -> Vec<Observation> {
    let mut out: Vec<Observation> = Vec::new();
    if vendor_value(ext).is_some_and(|v| matches!(v.trim(), "off" | "false" | "0")) {
        return out;
    }
    let mut skip = |why: String| {
        notes.push(Note::warning(
            None,
            format!("an observation {why} and is ignored"),
        ));
    };
    for body in ext.elements().filter(|e| e.is(STOCHCRAFT_NS, "observed")) {
        for o in body
            .elements()
            .filter(|e| e.is(STOCHCRAFT_NS, "observation"))
        {
            let named = |name: &str| o.attr(name).map(|v| v.trim().to_owned());
            let (Some(element), Some(metric)) = (named("element"), named("metric")) else {
                skip("needs both `element` and `metric`".to_owned());
                continue;
            };
            if element.is_empty() || metric.is_empty() {
                skip("needs both `element` and `metric`".to_owned());
                continue;
            }
            let target = match read_observed_target(o) {
                Ok(target) => target,
                Err(why) => {
                    skip(why);
                    continue;
                }
            };
            let element = ElementId::unchecked(&element);
            if out
                .iter()
                .any(|x| x.element == element && x.metric == metric)
            {
                skip(format!("repeats the result {metric} of `{element}`"));
                continue;
            }
            out.push(Observation {
                element,
                metric,
                target,
            });
        }
    }
    out
}

/// The headline result a [`HEADLINE`] vendor extension sets: `None` for `off`, and, with a note,
/// where it has no name or no complete term (each needs both `element` and `metric`).
fn read_headline(ext: &Element, notes: &mut Vec<Note>) -> Option<stochcraft_model::Headline> {
    if vendor_value(ext).is_some_and(|v| matches!(v.trim(), "off" | "false" | "0")) {
        return None;
    }
    let body = ext.elements().find(|e| e.is(STOCHCRAFT_NS, "headline"))?;
    let label = body
        .attr("name")
        .map(|v| v.trim().to_owned())
        .unwrap_or_default();
    let mut terms = Vec::new();
    for t in body.elements().filter(|e| e.is(STOCHCRAFT_NS, "term")) {
        let named = |name: &str| t.attr(name).map(|v| v.trim().to_owned());
        match (named("element"), named("metric")) {
            (Some(element), Some(metric)) if !element.is_empty() && !metric.is_empty() => {
                terms.push(stochcraft_model::HeadlineTerm {
                    element: ElementId::unchecked(&element),
                    metric,
                });
            }
            _ => {
                notes.push(Note::warning(
                    None,
                    "a headline term needs both `element` and `metric`; the headline is ignored",
                ));
                return None;
            }
        }
    }
    if label.is_empty() || terms.is_empty() {
        notes.push(Note::warning(
            None,
            "a headline needs a `name` and at least one term; it is ignored",
        ));
        return None;
    }
    Some(stochcraft_model::Headline { label, terms })
}

/// StochCraft's scenario-level vendor extensions in `exts` (the length unit, layout scale and
/// sequential replications): the scenario's own children, where BPSim has them, and those in its
/// parameters, where older files of ours have them.
fn read_extensions(exts: &[&Element], s: &mut ScenarioSettings, notes: &mut Vec<Note>) {
    for ext in exts {
        let raw = || vendor_value(ext).unwrap_or_default();
        match ext.attr("name").as_deref() {
            Some(LENGTH_UNIT) => {
                let raw = raw();
                match LengthUnit::from_name(raw.trim()) {
                    Some(u) => s.length_unit = u,
                    None => notes.push(Note::warning(
                        None,
                        format!(
                            "length unit `{raw}` is not mm, cm, m, km, in or ft and is ignored"
                        ),
                    )),
                }
            }
            Some(LAYOUT_SCALE) => {
                let raw = raw();
                match raw.trim().parse::<f64>() {
                    Ok(x) => s.layout_scale = Some(x),
                    Err(_) => notes.push(Note::warning(
                        None,
                        format!("layout scale `{raw}` is not a number and is ignored"),
                    )),
                }
            }
            Some(CONFIDENCE) => {
                let raw = raw();
                match raw.trim().parse::<f64>() {
                    Ok(x) if [0.9, 0.95, 0.99].contains(&x) => s.confidence = Some(x),
                    _ => notes.push(Note::warning(
                        None,
                        format!("confidence level `{raw}` is not 0.9, 0.95 or 0.99 and is ignored"),
                    )),
                }
            }
            Some(SAMPLING) => {
                let raw = raw();
                match DrawMethod::from_name(raw.trim()) {
                    Some(m) => s.sampling = m,
                    None => notes.push(Note::warning(
                        None,
                        format!("sampling `{raw}` is not inverse or fast and is ignored"),
                    )),
                }
            }
            Some(SEQUENTIAL) => s.sequential = read_sequential(ext, notes),
            Some(OBSERVED) => s.observed = read_observed(ext, notes),
            Some(HEADLINE) => s.headline = read_headline(ext, notes),
            Some(SCENE) => s.scene = crate::layout::read_scene(ext, notes),
            _ => {}
        }
    }
}

fn read_settings(p: &Element, s: &mut ScenarioSettings, notes: &mut Vec<Note>) {
    if let Some(r) = p.attr("replication") {
        match r.trim().parse() {
            Ok(n) => s.replication = Some(n),
            Err(_) => notes.push(Note::warning(
                None,
                format!("replication `{r}` is not a whole number"),
            )),
        }
    }
    if let Some(v) = p.attr("seed") {
        // `xs:long`: a negative seed is kept as the same 64 bits.
        match v.trim().parse::<i64>() {
            Ok(n) => s.seed = Some(n as u64),
            Err(_) => notes.push(Note::warning(
                None,
                format!("seed `{v}` is not a whole number"),
            )),
        }
    }
    if let Some(f) = p.attr("baseResultFrequency") {
        match crate::duration::seconds(&f) {
            Some(secs) if secs > 0.0 => s.result_frequency = Some(secs),
            _ => notes.push(Note::warning(
                None,
                format!("baseResultFrequency `{f}` is not a positive duration and is ignored"),
            )),
        }
    }
    if let Some(u) = p
        .attr("baseTimeUnit")
        .and_then(|u| parse_unit(&u, notes, None))
    {
        s.base_time_unit = u;
    }
    let unit = s.base_time_unit;
    for (name, slot) in [("Duration", &mut s.duration), ("Warmup", &mut s.warmup)] {
        if let Some(param) = p.child(&NSS, name) {
            match value(param, unit, notes, None) {
                Some(Value::Number(v)) => *slot = Some(v),
                Some(Value::Dist(Dist::Constant(v))) => *slot = Some(v),
                _ => notes.push(Note::warning(
                    None,
                    format!("scenario {name} is not a fixed time and is ignored"),
                )),
            }
        }
    }
    if let Some(param) = p.child(&NSS, "Start") {
        match value(param, unit, notes, None) {
            Some(Value::Text(t)) => s.start = Some(t),
            _ => notes.push(Note::warning(
                None,
                "the scenario start is not a date and time (DateTimeParameter) and is ignored",
            )),
        }
    }
}

/// A parameter's input value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A fixed number; times are in the scenario's base unit.
    Number(f64),
    Bool(bool),
    Text(String),
    Dist(Dist),
    /// Text drawn by shares: a `UserDistribution` whose data points are `StringParameter`s.
    Choice(Vec<(f64, String)>),
    /// A BPSim expression (XPath; see `stochcraft_model::expr`).
    Expression(String),
}

fn input_values(param: &Element) -> Vec<&Element> {
    param
        .elements()
        .filter(|v| {
            (v.ns.as_deref().is_some_and(|n| NSS.contains(&n)) && v.local() != "ResultRequest")
                || is_scaled_beta(v)
        })
        .filter(|v| v.attr("result").is_none())
        .collect()
}

/// A beta on a range of StochCraft's: `<stochcraft:BetaDistribution shape="3" scale="5" min="1"
/// max="4"/>`, a value in BPSim's `ParameterValue` substitution group (its own `BetaDistribution`
/// lies on [0, 1] and takes no other attributes). `min` and `max` are times in its `timeUnit`.
pub const SCALED_BETA: &str = "stochcraft:BetaDistribution";

/// Whether `v` is StochCraft's beta on a range ([`SCALED_BETA`]).
pub fn is_scaled_beta(v: &Element) -> bool {
    v.ns.as_deref() == Some(STOCHCRAFT_NS) && v.local() == "BetaDistribution"
}

/// The default value of a parameter element (the first value without `validFor`), in `unit`.
/// Result values are skipped, and so are values tied to calendars, with a note: only the
/// parameters that read them with [`timed_values`] use them.
pub fn value(
    param: &Element,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
    at: Option<&str>,
) -> Option<Value> {
    let values = input_values(param);
    if values.iter().any(|v| v.attr("validFor").is_some()) {
        notes.push(Note::warning(
            at,
            format!(
                "{}: values valid for a calendar are used only for arrivals and resource quantity and availability; they are ignored here",
                param.local()
            ),
        ));
    }
    default_value(param, unit, notes, at)
}

/// The default value of a parameter element, without a note about values tied to calendars.
pub fn default_value(
    param: &Element,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
    at: Option<&str>,
) -> Option<Value> {
    let v = input_values(param)
        .into_iter()
        .find(|v| v.attr("validFor").is_none())?;
    parse_value(v, unit, notes, at)
}

/// The values of a parameter element valid for a calendar (`validFor`), in file order: the
/// calendar's id and the value, in `unit`.
pub fn timed_values(
    param: &Element,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
    at: Option<&str>,
) -> Vec<(String, Value)> {
    input_values(param)
        .into_iter()
        .filter_map(|v| {
            let c = v.attr("validFor")?;
            Some((c, parse_value(v, unit, notes, at)?))
        })
        .collect()
}

fn num(e: &Element, name: &str) -> Option<f64> {
    e.attr(name)?.trim().parse::<f64>().ok()
}

/// Seconds-per-unit factor from `from` to `to`.
pub(crate) fn factor(from: TimeUnit, to: TimeUnit) -> f64 {
    to.convert(1.0, from)
}

fn parse_value(
    v: &Element,
    unit: TimeUnit,
    notes: &mut Vec<Note>,
    at: Option<&str>,
) -> Option<Value> {
    let own_unit = v
        .attr("timeUnit")
        .and_then(|u| parse_unit(&u, notes, at))
        .unwrap_or(unit);
    let c = factor(own_unit, unit);
    let bad = |notes: &mut Vec<Note>, what: &str| {
        notes.push(Note::error(at, format!("{}: {what}", v.local())));
        None
    };
    let n = |name: &str| num(v, name);
    let dist = match v.local() {
        "FloatingParameter" | "NumericParameter" => {
            return match n("value") {
                Some(x) => Some(Value::Number(x * c)),
                None => bad(notes, "`value` is missing or not a number"),
            };
        }
        "DurationParameter" => {
            let raw = v.attr("value").unwrap_or_default();
            return match duration::seconds(&raw) {
                Some(secs) => Some(Value::Number(secs / unit.seconds())),
                None => bad(notes, &format!("`{raw}` is not an ISO 8601 duration")),
            };
        }
        "BooleanParameter" => {
            return match v.attr("value").as_deref().map(str::trim) {
                Some("true" | "1") => Some(Value::Bool(true)),
                Some("false" | "0") => Some(Value::Bool(false)),
                _ => bad(notes, "`value` is not true or false"),
            };
        }
        "StringParameter" => return Some(Value::Text(v.attr("value").unwrap_or_default())),
        "ExpressionParameter" => {
            return Some(Value::Expression(v.attr("value").unwrap_or_default()));
        }
        "NegativeExponentialDistribution" => n("mean").map(|mean| Dist::Exponential { mean }),
        "UniformDistribution" => n("min")
            .zip(n("max"))
            .map(|(min, max)| Dist::Uniform { min, max }),
        "TriangularDistribution" => match (n("min"), n("mode"), n("max")) {
            (Some(min), Some(mode), Some(max)) => Some(Dist::Triangular { min, mode, max }),
            _ => None,
        },
        "NormalDistribution" => n("mean")
            .zip(n("standardDeviation"))
            .map(|(mean, std_dev)| Dist::Normal { mean, std_dev }),
        "LogNormalDistribution" => n("mean")
            .zip(n("standardDeviation"))
            .map(|(mean, std_dev)| Dist::LogNormal { mean, std_dev }),
        "TruncatedNormalDistribution" => {
            match (n("mean"), n("standardDeviation"), n("min"), n("max")) {
                (Some(mean), Some(std_dev), Some(min), Some(max)) => Some(Dist::TruncatedNormal {
                    mean,
                    std_dev,
                    min,
                    max,
                }),
                _ => None,
            }
        }
        "GammaDistribution" => n("shape")
            .zip(n("scale"))
            .map(|(shape, scale)| Dist::Gamma { shape, scale }),
        "BetaDistribution" => {
            // BPSim's beta lies on [0, 1], which no time unit changes; StochCraft's has a range,
            // in its own time unit.
            let ours = is_scaled_beta(v);
            if !ours && c != 1.0 {
                return bad(
                    notes,
                    "this distribution cannot be converted to another time unit",
                );
            }
            // A bound left out takes its default; one given must be a number.
            let bound = |name: &str, default: f64| match v.attr(name) {
                Some(_) if ours => n(name),
                _ => Some(default),
            };
            match (n("shape"), n("scale"), bound("min", 0.0), bound("max", 1.0)) {
                (Some(shape), Some(scale), Some(min), Some(max)) => Some(Dist::Beta {
                    shape,
                    scale,
                    min,
                    max,
                }),
                _ => None,
            }
        }
        "WeibullDistribution" => n("shape")
            .zip(n("scale"))
            .map(|(shape, scale)| Dist::Weibull { shape, scale }),
        "ErlangDistribution" => n("mean").zip(n("k")).and_then(|(mean, k)| {
            // The schema types `k` as a double; it must be a whole number of at least 1.
            (k.fract() == 0.0 && k >= 1.0 && k <= u64::MAX as f64)
                .then_some(Dist::Erlang { mean, k: k as u64 })
        }),
        "PoissonDistribution" => n("mean").map(|mean| Dist::Poisson { mean }),
        "BinomialDistribution" => n("probability")
            .zip(n("trials"))
            .and_then(|(probability, t)| {
                (t.fract() == 0.0 && t >= 0.0 && t <= u64::MAX as f64).then_some(Dist::Binomial {
                    probability,
                    trials: t as u64,
                })
            }),
        "UserDistribution" => {
            let discrete = v
                .attr("discrete")
                .is_some_and(|d| d.trim() == "true" || d.trim() == "1");
            let mut points = Vec::new();
            let mut texts = Vec::new();
            for p in v.children_named(&NSS, "UserDistributionDataPoint") {
                let prob = num(p, "probability");
                let val = p
                    .elements()
                    .find_map(|x| match parse_value(x, own_unit, notes, at) {
                        Some(Value::Number(n)) => Some(Value::Number(n)),
                        Some(Value::Dist(Dist::Constant(n))) => Some(Value::Number(n)),
                        Some(Value::Text(t)) => Some(Value::Text(t)),
                        _ => None,
                    });
                match (prob, val) {
                    (Some(pr), Some(Value::Number(n))) => points.push((pr, n)),
                    (Some(pr), Some(Value::Text(t))) => texts.push((pr, t)),
                    _ => {
                        return bad(notes, "a data point needs a probability and a fixed value");
                    }
                }
            }
            // Text values: a mix drawn by shares (a product mix), for properties.
            match (points.is_empty(), texts.is_empty()) {
                (true, false) => return Some(Value::Choice(texts)),
                (false, false) => {
                    return bad(notes, "data points are either all numbers or all text");
                }
                _ => {}
            }
            Some(Dist::User { points, discrete })
        }
        "EnumParameter" => {
            notes.push(Note::warning(
                at,
                "EnumParameter (historical values) is not supported yet; parameter ignored",
            ));
            return None;
        }
        "DateTimeParameter" => return Some(Value::Text(v.attr("value").unwrap_or_default())),
        other => {
            notes.push(Note::warning(
                at,
                format!("unknown parameter value `{other}` ignored"),
            ));
            return None;
        }
    };
    let Some(d) = dist else {
        return bad(notes, "a required attribute is missing or not a number");
    };
    match scale(&d, c) {
        Some(scaled) => Some(Value::Dist(scaled)),
        None => bad(
            notes,
            "this distribution cannot be converted to another time unit",
        ),
    }
}

/// `d` with every value multiplied by `c` (`c` > 0), for a change of time unit. `None` for
/// count distributions. A beta keeps its shape, and its range is scaled.
pub fn scale(d: &Dist, c: f64) -> Option<Dist> {
    if c == 1.0 {
        return Some(d.clone());
    }
    Some(match d.clone() {
        Dist::Constant(v) => Dist::Constant(v * c),
        Dist::Exponential { mean } => Dist::Exponential { mean: mean * c },
        Dist::Uniform { min, max } => Dist::Uniform {
            min: min * c,
            max: max * c,
        },
        Dist::Triangular { min, mode, max } => Dist::Triangular {
            min: min * c,
            mode: mode * c,
            max: max * c,
        },
        Dist::Normal { mean, std_dev } => Dist::Normal {
            mean: mean * c,
            std_dev: std_dev * c,
        },
        Dist::LogNormal { mean, std_dev } => Dist::LogNormal {
            mean: mean * c,
            std_dev: std_dev * c,
        },
        Dist::TruncatedNormal {
            mean,
            std_dev,
            min,
            max,
        } => Dist::TruncatedNormal {
            mean: mean * c,
            std_dev: std_dev * c,
            min: min * c,
            max: max * c,
        },
        Dist::Gamma { shape, scale } => Dist::Gamma {
            shape,
            scale: scale * c,
        },
        Dist::Weibull { shape, scale } => Dist::Weibull {
            shape,
            scale: scale * c,
        },
        Dist::Erlang { mean, k } => Dist::Erlang { mean: mean * c, k },
        Dist::User { points, discrete } => Dist::User {
            points: points.into_iter().map(|(p, v)| (p, v * c)).collect(),
            discrete,
        },
        Dist::Beta {
            shape,
            scale,
            min,
            max,
        } => Dist::Beta {
            shape,
            scale,
            min: min * c,
            max: max * c,
        },
        Dist::Poisson { .. } | Dist::Binomial { .. } => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::parse;

    fn data(xml: &str) -> Element {
        parse(xml.as_bytes())
            .map(|d| d.root)
            .unwrap_or_else(|e| unreachable!("{e}"))
    }

    const TWO_SCENARIOS: &str = r#"<b:BPSimData xmlns:b="http://www.bpsim.org/schemas/2.0">
      <b:Scenario id="S1" name="base">
        <b:ScenarioParameters replication="5" seed="-1" baseTimeUnit="hour" baseResultFrequency="PT15M">
          <b:Warmup><b:DurationParameter value="PT30M"/></b:Warmup>
          <b:Duration><b:DurationParameter value="PT10H"/></b:Duration>
        </b:ScenarioParameters>
        <b:ElementParameters elementRef="task">
          <b:ControlParameters><b:TriggerCount><b:NumericParameter value="3"/></b:TriggerCount></b:ControlParameters>
          <b:TimeParameters><b:ProcessingTime><b:ResultRequest>mean</b:ResultRequest>
            <b:TriangularDistribution min="6" mode="12" max="30" timeUnit="min"/></b:ProcessingTime></b:TimeParameters>
        </b:ElementParameters>
      </b:Scenario>
      <b:Scenario id="S2" inherits="S1">
        <b:ElementParameters elementRef="task">
          <b:TimeParameters><b:ProcessingTime><b:FloatingParameter value="0.5"/></b:ProcessingTime></b:TimeParameters>
        </b:ElementParameters>
      </b:Scenario>
      <b:Scenario id="S3" inherits="S2">
        <b:ElementParameters elementRef="task">
          <b:TimeParameters><b:ProcessingTime><b:ResultRequest>sum</b:ResultRequest></b:ProcessingTime></b:TimeParameters>
        </b:ElementParameters>
      </b:Scenario>
      <b:Scenario id="S2_results" result="S2"/>
    </b:BPSimData>"#;

    #[test]
    fn scenarios_settings_and_units() {
        let d = data(TWO_SCENARIOS);
        assert_eq!(
            scenario_list(&d),
            vec![
                ("S1".into(), Some("base".into())),
                ("S2".into(), None),
                ("S3".into(), None)
            ]
        );
        let mut notes = vec![];
        let s1 = read_scenario(&d, None, &mut notes).unwrap_or_default();
        assert_eq!(s1.settings.replication, Some(5));
        assert_eq!(s1.settings.seed, Some(u64::MAX));
        assert_eq!(s1.settings.base_time_unit, TimeUnit::Hours);
        // An `xs:duration`, kept in seconds whatever the base unit.
        assert_eq!(s1.settings.result_frequency, Some(900.0));
        assert_eq!(
            (s1.settings.warmup, s1.settings.duration),
            (Some(0.5), Some(10.0))
        );
        // Parameter groups in any order; a distribution in minutes becomes hours.
        let pt = s1.param("task", "TimeParameters/ProcessingTime");
        let v = pt.and_then(|p| value(p, TimeUnit::Hours, &mut notes, None));
        assert_eq!(
            v,
            Some(Value::Dist(Dist::Triangular {
                min: 0.1,
                mode: 0.2,
                max: 0.5
            }))
        );
        assert_eq!(
            s1.param("task", "ControlParameters/TriggerCount")
                .and_then(|p| value(p, TimeUnit::Hours, &mut notes, None)),
            Some(Value::Number(3.0))
        );
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn inheritance_overrides_only_what_it_redefines() {
        let d = data(TWO_SCENARIOS);
        let mut notes = vec![];
        let s2 = read_scenario(&d, Some("S2"), &mut notes).unwrap_or_default();
        assert_eq!(s2.settings.id, "S2");
        assert_eq!(s2.settings.replication, Some(5), "inherited");
        assert_eq!(s2.settings.result_frequency, Some(900.0), "inherited");
        let pt = s2
            .param("task", "TimeParameters/ProcessingTime")
            .and_then(|p| value(p, TimeUnit::Hours, &mut notes, None));
        assert_eq!(pt, Some(Value::Number(0.5)), "overridden");
        assert!(
            s2.param("task", "ControlParameters/TriggerCount").is_some(),
            "inherited"
        );
        assert!(read_scenario(&d, Some("nope"), &mut notes).is_none());
        // Adding only a result request keeps the inherited value (as the technical support
        // reference model's resource scenario does).
        let s3 = read_scenario(&d, Some("S3"), &mut notes).unwrap_or_default();
        let pt = s3
            .param("task", "TimeParameters/ProcessingTime")
            .and_then(|p| value(p, TimeUnit::Hours, &mut notes, None));
        assert_eq!(pt, Some(Value::Number(0.5)));
    }

    #[test]
    fn bpsim_1_and_odd_spellings() {
        let d = data(
            r#"<BPSimData xmlns="http://www.bpsim.org/schemas/1.0"><Scenario id="a">
            <ElementParameters elementRef="t"><TimeParameters><SetupTime><FloatingParameter value="2"/></SetupTime></TimeParameters></ElementParameters>
            </Scenario></BPSimData>"#,
        );
        let mut notes = vec![];
        let s = read_scenario(&d, None, &mut notes).unwrap_or_default();
        assert!(s.version_1);
        assert_eq!(
            s.settings.base_time_unit,
            TimeUnit::Minutes,
            "BPSim's default"
        );
        assert!(s.param("t", "TimeParameters/SetUpTime").is_some());
    }

    #[test]
    fn every_distribution_reads_and_scales() {
        let cases = [
            (
                r#"<b:NegativeExponentialDistribution mean="2" timeUnit="hour"/>"#,
                Some(Dist::Exponential { mean: 120.0 }),
            ),
            (
                r#"<b:UniformDistribution min="1" max="3"/>"#,
                Some(Dist::Uniform { min: 1.0, max: 3.0 }),
            ),
            (
                r#"<b:NormalDistribution mean="5" standardDeviation="1"/>"#,
                Some(Dist::Normal {
                    mean: 5.0,
                    std_dev: 1.0,
                }),
            ),
            (
                r#"<b:LogNormalDistribution mean="5" standardDeviation="1"/>"#,
                Some(Dist::LogNormal {
                    mean: 5.0,
                    std_dev: 1.0,
                }),
            ),
            (
                r#"<b:TruncatedNormalDistribution max="1000" mean="2" min="1" standardDeviation="1"/>"#,
                Some(Dist::TruncatedNormal {
                    mean: 2.0,
                    std_dev: 1.0,
                    min: 1.0,
                    max: 1000.0,
                }),
            ),
            (
                r#"<b:GammaDistribution shape="2" scale="3" timeUnit="s"/>"#,
                Some(Dist::Gamma {
                    shape: 2.0,
                    scale: 0.05,
                }),
            ),
            (
                r#"<b:BetaDistribution shape="2" scale="3"/>"#,
                Some(Dist::beta(2.0, 3.0)),
            ),
            // BPSim's beta lies on [0, 1] whatever its time unit says, so it cannot be converted.
            (
                r#"<b:BetaDistribution shape="2" scale="3" timeUnit="hour"/>"#,
                None,
            ),
            // StochCraft's has a range in its time unit, converted as any other time.
            (
                r#"<s:BetaDistribution xmlns:s="https://helenkwok.github.io/StochCraft/bpsim/1" shape="3" scale="5" min="1" max="4" timeUnit="hour"/>"#,
                Some(Dist::Beta {
                    shape: 3.0,
                    scale: 5.0,
                    min: 60.0,
                    max: 240.0,
                }),
            ),
            (
                r#"<s:BetaDistribution xmlns:s="https://helenkwok.github.io/StochCraft/bpsim/1" shape="3" scale="5" max="4"/>"#,
                Some(Dist::Beta {
                    shape: 3.0,
                    scale: 5.0,
                    min: 0.0,
                    max: 4.0,
                }),
            ),
            (
                r#"<s:BetaDistribution xmlns:s="https://helenkwok.github.io/StochCraft/bpsim/1" shape="3" scale="5" min="one" max="4"/>"#,
                None,
            ),
            (
                r#"<b:WeibullDistribution shape="1.5" scale="4"/>"#,
                Some(Dist::Weibull {
                    shape: 1.5,
                    scale: 4.0,
                }),
            ),
            (
                r#"<b:ErlangDistribution mean="6" k="3"/>"#,
                Some(Dist::Erlang { mean: 6.0, k: 3 }),
            ),
            (r#"<b:ErlangDistribution mean="6" k="2.5"/>"#, None),
            (
                r#"<b:PoissonDistribution mean="4"/>"#,
                Some(Dist::Poisson { mean: 4.0 }),
            ),
            (r#"<b:PoissonDistribution mean="4" timeUnit="hour"/>"#, None),
            (
                r#"<b:BinomialDistribution probability="0.3" trials="10"/>"#,
                Some(Dist::Binomial {
                    probability: 0.3,
                    trials: 10,
                }),
            ),
            (
                r#"<b:UserDistribution discrete="true"><b:UserDistributionDataPoint probability="0.25"><b:FloatingParameter value="1"/></b:UserDistributionDataPoint><b:UserDistributionDataPoint probability="0.75"><b:NumericParameter value="4"/></b:UserDistributionDataPoint></b:UserDistribution>"#,
                Some(Dist::User {
                    points: vec![(0.25, 1.0), (0.75, 4.0)],
                    discrete: true,
                }),
            ),
            (r#"<b:TriangularDistribution min="1" max="3"/>"#, None),
        ];
        for (xml, want) in cases {
            let p = data(&format!(r#"<b:P xmlns:b="{NS2}">{xml}</b:P>"#));
            let mut notes = vec![];
            let got = value(&p, TimeUnit::Minutes, &mut notes, Some("x"));
            match want {
                Some(d) => assert_eq!(got, Some(Value::Dist(d)), "{xml}"),
                None => assert!(
                    got.is_none() && notes.iter().any(|n| n.severity == crate::Severity::Error),
                    "{xml}: {got:?} {notes:?}"
                ),
            }
        }
    }

    #[test]
    fn result_and_calendar_values_are_skipped() {
        let p = data(&format!(
            r#"<b:P xmlns:b="{NS2}"><b:NumericParameter value="9" result="count"/><b:FloatingParameter value="2" validFor="C1"/><b:FloatingParameter value="1"/></b:P>"#
        ));
        let mut notes = vec![];
        assert_eq!(
            value(&p, TimeUnit::Minutes, &mut notes, None),
            Some(Value::Number(1.0))
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        let mut notes = vec![];
        assert_eq!(
            default_value(&p, TimeUnit::Minutes, &mut notes, None),
            Some(Value::Number(1.0))
        );
        assert_eq!(
            timed_values(&p, TimeUnit::Minutes, &mut notes, None),
            [("C1".to_owned(), Value::Number(2.0))]
        );
        assert!(notes.is_empty(), "{notes:?}");
    }
}
