//! Saving edits into opened files: each edit must read back as the edited model, keep the rest of
//! the file as it was, and change only the lines it needs to.

#![allow(clippy::panic)] // A test file that cannot be read stops the test.

use std::collections::BTreeMap;

use stochcraft_io::{SaveError, read_scenario};
use stochcraft_model::{
    Connection, Dist, Element, ElementId, ElementKind, Model, OnShiftEnd, TimeUnit, Transfer,
};

fn file(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/models/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn id(s: &str) -> ElementId {
    ElementId::unchecked(s)
}

fn element<'a>(m: &'a mut Model, i: &str) -> &'a mut Element {
    m.elements
        .iter_mut()
        .find(|e| e.id.as_str() == i)
        .unwrap_or_else(|| panic!("no element {i}"))
}

/// Lines in one text and not the other (as multisets): how much of the file an edit touched.
fn changed_lines(a: &[u8], b: &[u8]) -> usize {
    let count = |t: &[u8]| {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for l in String::from_utf8_lossy(t).lines() {
            *m.entry(l.to_owned()).or_default() += 1;
        }
        m
    };
    let (ca, cb) = (count(a), count(b));
    let mut keys: Vec<&String> = ca.keys().chain(cb.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.iter()
        .map(|k| {
            (ca.get(*k).copied().unwrap_or(0) - cb.get(*k).copied().unwrap_or(0)).unsigned_abs()
                as usize
        })
        .sum()
}

/// Opens `name` (with `scenario`), applies `edit`, saves, and checks the result. Returns the
/// saved bytes and the number of changed lines.
fn edit_and_save(
    name: &str,
    scenario: Option<&str>,
    edit: impl Fn(&mut Model),
) -> (Vec<u8>, usize) {
    let original = file(name);
    let saved = edit_bytes(name, &original, scenario, edit);
    let n = changed_lines(&original, &saved);
    (saved, n)
}

/// Like [`edit_and_save`], for file contents `original` (called `name` in messages).
fn edit_bytes(
    name: &str,
    original: &[u8],
    scenario: Option<&str>,
    edit: impl Fn(&mut Model),
) -> Vec<u8> {
    let loaded = read_scenario(original, scenario).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut model = loaded.model.clone();
    edit(&mut model);
    let saved = loaded
        .opened
        .save(&model)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let back = read_scenario(&saved, scenario).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(back.model, model, "{name}");
    // The other scenarios are all still there.
    assert_eq!(back.opened.scenarios, loaded.opened.scenarios, "{name}");
    // A second save of the reopened, unchanged model gives the same bytes.
    assert_eq!(
        back.opened.save(&back.model).ok().as_deref(),
        Some(&saved[..])
    );
    saved
}

fn delay_kind() -> ElementKind {
    ElementKind::Delay {
        processing_by: None,
        duration: Dist::Constant(1.0),
    }
}

fn server_kind() -> ElementKind {
    ElementKind::Server {
        processing_by: None,
        capacity: 1,
        service: Dist::Constant(1.0),
        queue_capacity: None,
        breakdown: None,
        transfer: None,
        available: true,
        availability: Vec::new(),
        power: None,
        setup: None,
        planned_run_time: None,
        patience: None,
        balking: None,
        health_check: None,
        shifts: Vec::new(),
        on_shift_end: OnShiftEnd::Finish,
        queue_limit: stochcraft_model::QueueLimit::Fixed,
    }
}

/// The lines only in `a` (-) or only in `b` (+).
fn diff(a: &[u8], b: &[u8]) -> String {
    let (ta, tb) = (text(a), text(b));
    let (la, lb): (Vec<&str>, Vec<&str>) = (ta.lines().collect(), tb.lines().collect());
    let mut out = String::new();
    for l in &la {
        if !lb.contains(l) {
            out.push_str(&format!("- {l}\n"));
        }
    }
    for l in &lb {
        if !la.contains(l) {
            out.push_str(&format!("+ {l}\n"));
        }
    }
    out
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn parameter_edits_change_only_their_own_lines() {
    for (name, edit, at_most) in [
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| {
                if let ElementKind::Server { service, .. } = &mut element(m, "serve").kind {
                    *service = Dist::Triangular {
                        min: 0.5,
                        mode: 1.0,
                        max: 2.0,
                    };
                }
            }) as Box<dyn Fn(&mut Model)>,
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| {
                if let ElementKind::Server { capacity, .. } = &mut element(m, "serve").kind {
                    *capacity = 3;
                }
            }),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| {
                if let ElementKind::Source { interarrival, .. } = &mut element(m, "arrive").kind {
                    *interarrival = Dist::Exponential { mean: 2.0 };
                }
            }),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| element(m, "serve").name = "Serve & smile".into()),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| m.name = "Counter".into()),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| m.experiment.replications = 4),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| m.experiment.seed = u64::MAX),
            2,
        ),
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| m.experiment.duration = 500.0),
            2,
        ),
        // The warm-up is part of BPSim's duration, so both change.
        (
            "mm1.bpmn",
            Box::new(|m: &mut Model| m.experiment.warmup = 30.0),
            4,
        ),
        (
            "tandem.xpdl",
            Box::new(|m: &mut Model| {
                if let ElementKind::Source { limit, .. } = &mut element(m, "in").kind {
                    *limit = None;
                }
            }),
            1,
        ),
        (
            "tandem.xpdl",
            Box::new(|m: &mut Model| {
                if let ElementKind::Delay { duration, .. } = &mut element(m, "cool").kind {
                    *duration = Dist::Constant(0.5);
                }
            }),
            2,
        ),
        (
            "tandem.xpdl",
            Box::new(|m: &mut Model| {
                if let ElementKind::Server { capacity, .. } = &mut element(m, "weld").kind {
                    *capacity = 1;
                }
            }),
            2,
        ),
        (
            "tandem.xpdl",
            Box::new(|m: &mut Model| element(m, "weld").name = "Weld seams".into()),
            2,
        ),
        // A new Warmup parameter takes three lines, and the duration changes.
        (
            "tandem.xpdl",
            Box::new(|m: &mut Model| m.experiment.warmup = 2.0),
            5,
        ),
    ] {
        let (saved, n) = edit_and_save(name, None, edit);
        assert!(
            n <= at_most,
            "{name}: {n} lines changed:\n{}",
            diff(&file(name), &saved)
        );
    }
}

#[test]
fn an_inherited_scenario_gets_its_own_value() {
    // "two-clerks" inherits everything but the clerk quantity from "base".
    let (saved, _) = edit_and_save("mm1.bpmn", Some("two-clerks"), |m| {
        if let ElementKind::Server { service, .. } = &mut element(m, "serve").kind {
            *service = Dist::Constant(0.9);
        }
        m.experiment.replications = 5;
    });
    // The base scenario is unchanged.
    let base = read_scenario(&saved, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    let original = read_scenario(&file("mm1.bpmn"), Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(base.model, original.model);
}

#[test]
fn unknown_content_survives_edits() {
    let (saved, _) = edit_and_save("mm1.bpmn", None, |m| m.experiment.replications = 3);
    let t = text(&saved);
    for kept in [
        "<!-- M/M/1, written by hand",
        r##"<other:colour value="#ffcc00"/>"##,
        "<bpsim:ResultRequest>mean</bpsim:ResultRequest>",
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>"#,
        r#"<bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#,
    ] {
        assert!(t.contains(kept), "{kept} lost:\n{t}");
    }
}

fn add_delay_between(m: &mut Model, new: &str, from: &str, to: &str) {
    let i = m
        .elements
        .iter()
        .position(|e| e.id.as_str() == from)
        .unwrap_or(0)
        + 1;
    m.elements.insert(
        i,
        Element::new(
            id(new),
            "Walk to the exit",
            ElementKind::Delay {
                processing_by: None,
                duration: Dist::Uniform { min: 0.5, max: 1.5 },
            },
        ),
    );
    let c = m
        .connections
        .iter()
        .position(|c| c.from.as_str() == from && c.to.as_str() == to)
        .unwrap_or(0);
    m.connections.remove(c);
    m.connections.insert(
        c,
        Connection::new(id(&format!("{new}-in")), id(from), id(new)),
    );
    m.connections.insert(
        c + 1,
        Connection::new(id(&format!("{new}-out")), id(new), id(to)),
    );
}

#[test]
fn blocks_and_connections_can_be_added_and_removed() {
    for (name, from, to) in [
        ("mm1.bpmn", "serve", "leave"),
        ("tandem.xpdl", "cool", "out"),
    ] {
        let (saved, _) = edit_and_save(name, None, |m| add_delay_between(m, "walk", from, to));
        let t = text(&saved);
        assert!(t.contains("walk-in") && t.contains("walk-out"), "{t}");
        // Added elements are indented like their neighbours.
        assert!(
            !t.contains("><semantic:task") && !t.contains("></Activity><Activity"),
            "{t}"
        );

        // Removing a block takes its connections, shapes and parameters with it.
        let (saved, _) = edit_and_save(name, None, |m| {
            m.elements.retain(|e| e.id.as_str() != from);
            m.connections
                .retain(|c| c.from.as_str() != from && c.to.as_str() != from);
        });
        let t = text(&saved);
        assert!(!t.contains(&format!("elementRef=\"{from}\"")), "{t}");
    }
    // A server added as a new block gets a resource of its own.
    let (saved, _) = edit_and_save("mm1.bpmn", None, |m| {
        add_delay_between(m, "pay", "serve", "leave");
        element(m, "pay").kind = ElementKind::Server {
            processing_by: None,
            capacity: 2,
            service: Dist::Exponential { mean: 0.5 },
            queue_capacity: None,
            breakdown: None,
            transfer: None,
            available: true,
            availability: Vec::new(),
            power: None,
            setup: None,
            planned_run_time: None,
            patience: None,
            balking: None,
            health_check: None,
            shifts: Vec::new(),
            on_shift_end: OnShiftEnd::Finish,
            queue_limit: stochcraft_model::QueueLimit::Fixed,
        };
    });
    assert!(text(&saved).contains("pay_resource"));
    // Kinds change: a server becomes a delay and back, a sink becomes a source's target.
    edit_and_save("mm1.bpmn", None, |m| {
        element(m, "serve").kind = ElementKind::Delay {
            processing_by: None,
            duration: Dist::Constant(1.0),
        };
    });
    edit_and_save("tandem.xpdl", None, |m| {
        element(m, "cool").kind = ElementKind::Server {
            processing_by: None,
            capacity: 2,
            service: Dist::Constant(0.75),
            queue_capacity: None,
            breakdown: None,
            transfer: None,
            available: true,
            availability: Vec::new(),
            power: None,
            setup: None,
            planned_run_time: None,
            patience: None,
            balking: None,
            health_check: None,
            shifts: Vec::new(),
            on_shift_end: OnShiftEnd::Finish,
            queue_limit: stochcraft_model::QueueLimit::Fixed,
        };
    });
    edit_and_save("tandem.xpdl", None, |m| {
        element(m, "weld").kind = ElementKind::Delay {
            processing_by: None,
            duration: Dist::Constant(0.2),
        };
    });
}

#[test]
fn new_names_in_a_latin_1_file_are_character_references() {
    let original = text(&file("mm1.bpmn")).replace("encoding=\"UTF-8\"", "encoding=\"ISO-8859-1\"");
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    element(&mut m, "serve").name = "Café".into();
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(text(&saved).contains("Caf&#233;") && !text(&saved).contains("Café"));
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);

    // A changeover's property and values too.
    let mut m = back.model.clone();
    if let ElementKind::Server { setup, .. } = &mut element(&mut m, "serve").kind {
        *setup = Some(stochcraft_model::Setup {
            time: Dist::Constant(1.0),
            on_change_of: Some("thé".into()),
            by_change: vec![stochcraft_model::Change {
                from: "vert".into(),
                to: "青".into(),
                time: Dist::Constant(2.0),
            }],
        });
    }
    let saved = back.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    assert!(
        t.contains("th&#233;") && t.contains("&#38738;") && !t.contains('青'),
        "{t}"
    );
    let again = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.model, m);

    // And processing times by property value.
    let mut m = again.model.clone();
    if let Some(by) = element(&mut m, "serve").kind.processing_by_mut() {
        *by = Some(stochcraft_model::ProcessingBy {
            property: "café".into(),
            by_value: vec![stochcraft_model::ByValue {
                value: "黒".into(),
                time: Dist::Constant(2.0),
            }],
        });
    }
    let saved = again.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    assert!(
        t.contains("caf&#233;") && t.contains("&#40658;") && !t.contains('黒'),
        "{t}"
    );
    let last = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(last.model, m);
}

#[test]
fn values_tied_to_calendars_survive_edits() {
    // A processing time and a property, each with a value for the "lunch" calendar besides the
    // default one. StochCraft uses calendar values only for arrivals and pool units, so the
    // read-back check cannot see these: saving must keep them by itself.
    let original = text(&file("mm1.bpmn"))
        .replace(
            r#"<bpsim:NegativeExponentialDistribution mean="1"/>"#,
            r#"<bpsim:NegativeExponentialDistribution mean="1"/>
                <bpsim:NegativeExponentialDistribution mean="3" validFor="lunch"/>"#,
        )
        .replace(
            r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
            r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:PropertyParameters>
              <bpsim:Property name="size"><bpsim:NumericParameter value="9" validFor="lunch"/><bpsim:NumericParameter value="1"/></bpsim:Property>
            </bpsim:PropertyParameters>"#,
        );
    assert!(original.contains(r#"mean="3" validFor="lunch""#) && original.contains("\"size\""));
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    let serve = element(&mut m, "serve");
    if let ElementKind::Server { service, .. } = &mut serve.kind {
        *service = Dist::Exponential { mean: 2.0 };
    }
    serve.properties[0].value = stochcraft_model::PropertyValue::Number(4.0);
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    for kept in [
        r#"<bpsim:NegativeExponentialDistribution mean="3" validFor="lunch"/>"#,
        r#"<bpsim:NumericParameter value="9" validFor="lunch"/>"#,
    ] {
        assert!(t.contains(kept), "{kept} lost:\n{t}");
    }
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);
}

#[test]
fn edited_saves_keep_the_byte_order_mark_and_doctype() {
    let original = format!(
        "\u{feff}{}",
        text(&file("mm1.bpmn")).replace(
            "<semantic:definitions ",
            "<!DOCTYPE semantic:definitions [\n  <!ENTITY tool \"StochCraft\">\n]>\n<semantic:definitions ",
        )
    );
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.replications = 3;
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    assert!(t.starts_with("\u{feff}<?xml "), "{t}");
    assert!(
        t.contains("<!DOCTYPE semantic:definitions [\n  <!ENTITY tool \"StochCraft\">\n]>\n<semantic:definitions "),
        "{t}"
    );
    assert_eq!(changed_lines(original.as_bytes(), &saved), 2, "{t}");
}

#[test]
fn removing_a_block_leaves_no_references_to_it() {
    // A lane listing the task, a note attached to it and a timer on its boundary.
    let original = text(&file("mm1.bpmn"))
        .replace(
            r#"<semantic:process id="p1" name="Counter" isExecutable="false">"#,
            r#"<semantic:process id="p1" name="Counter" isExecutable="false">
    <semantic:laneSet id="ls1">
      <semantic:lane id="desk" name="Desk">
        <semantic:flowNodeRef>arrive</semantic:flowNodeRef>
        <semantic:flowNodeRef>serve</semantic:flowNodeRef>
        <semantic:flowNodeRef>leave</semantic:flowNodeRef>
      </semantic:lane>
    </semantic:laneSet>"#,
        )
        .replace(
            r#"<semantic:sequenceFlow id="f2" sourceRef="serve" targetRef="leave"/>"#,
            r#"<semantic:sequenceFlow id="f2" sourceRef="serve" targetRef="leave"/>
    <semantic:boundaryEvent id="late" attachedToRef="serve">
      <semantic:outgoing>f3</semantic:outgoing>
      <semantic:timerEventDefinition id="late-timer"/>
    </semantic:boundaryEvent>
    <semantic:sequenceFlow id="f3" sourceRef="late" targetRef="leave"/>
    <semantic:textAnnotation id="note"><semantic:text>Busy at noon</semantic:text></semantic:textAnnotation>
    <semantic:association id="a1" sourceRef="note" targetRef="serve"/>
    <semantic:association id="a2" sourceRef="note" targetRef="f2"/>"#,
        )
        .replace(
            "<semantic:incoming>f2</semantic:incoming>",
            "<semantic:incoming>f2</semantic:incoming>\n      <semantic:incoming>f3</semantic:incoming>",
        );
    assert!(original.contains("attachedToRef") && original.contains("flowNodeRef"));
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.elements.retain(|e| e.id.as_str() != "serve");
    m.connections.clear();
    m.connections
        .push(Connection::new(id("f0"), id("arrive"), id("leave")));
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    for gone in [
        "<semantic:flowNodeRef>serve</semantic:flowNodeRef>",
        r#"attachedToRef="serve""#,
        r#"targetRef="serve""#,
        r#"id="f3""#,
        "<semantic:incoming>f3</semantic:incoming>",
        r#"targetRef="f2""#,
    ] {
        assert!(!t.contains(gone), "{gone} left behind:\n{t}");
    }
    // What does not refer to the task stays.
    for kept in [
        "<semantic:flowNodeRef>arrive</semantic:flowNodeRef>",
        r#"<semantic:textAnnotation id="note">"#,
    ] {
        assert!(t.contains(kept), "{kept} lost:\n{t}");
    }
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);

    // A task written again as another kind (an end event) keeps its place in the lane and its
    // note: it is still there.
    let mut m = loaded.model.clone();
    element(&mut m, "serve").kind = ElementKind::Sink {
        scrap: None,
        demand: None,
        time_in_system: None,
    };
    m.connections.retain(|c| c.id.as_str() != "f2");
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    for kept in [
        "<semantic:flowNodeRef>serve</semantic:flowNodeRef>",
        r#"targetRef="serve""#,
    ] {
        assert!(t.contains(kept), "{kept} lost:\n{t}");
    }
}

#[test]
fn removing_a_block_from_an_xpdl_file_removes_its_associations() {
    // Notes linked to the cooling step, to the flow into it and to the welding step.
    let original = text(&file("tandem.xpdl")).replace(
        "  <WorkflowProcesses>",
        r#"  <Artifacts>
    <Artifact Id="note" ArtifactType="Annotation" TextAnnotation="Cools overnight"/>
    <Artifact Id="memo" ArtifactType="Annotation" TextAnnotation="Two welders"/>
  </Artifacts>
  <Associations>
    <Association Id="a1" Source="note" Target="cool" AssociationDirection="None"/>
    <Association Id="a2" Source="note" Target="t2" AssociationDirection="None"/>
  </Associations>
  <WorkflowProcesses>"#,
    );
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.elements.retain(|e| e.id.as_str() != "cool");
    m.connections
        .retain(|c| c.id.as_str() != "t2" && c.id.as_str() != "t3");
    m.connections
        .push(Connection::new(id("t4"), id("weld"), id("out")));
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    for gone in [r#"Target="cool""#, r#"Target="t2""#, "<Associations>"] {
        assert!(
            !t.contains(gone),
            "{gone} left behind:
{t}"
        );
    }
    assert!(
        t.contains(r#"<Artifact Id="note""#),
        "the note was lost:
{t}"
    );
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);

    // An association to what stays is kept, and so is its list.
    let kept = original.replace(
        "  </Associations>",
        r#"    <Association Id="a3" Source="memo" Target="weld" AssociationDirection="None"/>
  </Associations>"#,
    );
    let loaded = read_scenario(kept.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let t = text(&saved);
    assert!(!t.contains(r#"Target="cool""#), "{t}");
    assert!(t.contains(r#"<Association Id="a3""#), "{t}");
    assert!(t.contains("<Associations>"), "{t}");
}

#[test]
fn new_ids_never_clash_with_the_files_other_ids() {
    let loaded = read_scenario(&file("mm1.bpmn"), None).unwrap_or_else(|e| panic!("{e}"));
    // Ids the file uses for what StochCraft keeps but does not model: the task's own resource,
    // the process, a scenario.
    for taken in ["clerk", "p1", "two-clerks", "defs"] {
        assert!(loaded.opened.id_in_use(taken), "{taken}");
        let mut m = loaded.model.clone();
        add_delay_between(&mut m, taken, "serve", "leave");
        let r = loaded.opened.save(&m);
        assert!(
            matches!(r, Err(SaveError::Unsupported(_))),
            "{taken}: {r:?}"
        );
    }
    // The model's own ids are its to reuse.
    assert!(!loaded.opened.id_in_use("serve") && !loaded.opened.id_in_use("f1"));
    // Ids StochCraft makes up for the file (a new server's resource) avoid the model's new ids.
    let (saved, _) = edit_and_save("mm1.bpmn", None, |m| {
        add_delay_between(m, "pay", "serve", "leave");
        add_delay_between(m, "pay_resource", "pay", "leave");
        element(m, "pay").kind = ElementKind::Server {
            processing_by: None,
            capacity: 1,
            service: Dist::Constant(1.0),
            queue_capacity: None,
            breakdown: None,
            transfer: None,
            available: true,
            availability: Vec::new(),
            power: None,
            setup: None,
            planned_run_time: None,
            patience: None,
            balking: None,
            health_check: None,
            shifts: Vec::new(),
            on_shift_end: OnShiftEnd::Finish,
            queue_limit: stochcraft_model::QueueLimit::Fixed,
        };
    });
    let t = text(&saved);
    assert_eq!(t.matches(r#"id="pay_resource""#).count(), 1, "{t}");
}

#[test]
fn edits_that_cannot_be_saved_say_why() {
    // "two-clerks" takes its values with their own units from "base": changing its time unit
    // would mean rewriting them in "base", which would change that scenario too.
    let loaded =
        read_scenario(&file("mm1.bpmn"), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.time_unit = TimeUnit::Hours;
    let r = loaded.opened.save(&m);
    assert!(
        matches!(&r, Err(SaveError::Unsupported(why)) if why.contains("`base`")),
        "{r:?}"
    );
    // Reordering elements would change the model's random streams.
    let mut m = loaded.model.clone();
    m.elements.reverse();
    assert!(loaded.opened.save(&m).is_err());
}

/// Opens `bytes`, changes only the time unit, saves, and checks that the file reads back as the
/// relabelled model.
fn relabel(bytes: &[u8], unit: TimeUnit) -> Vec<u8> {
    let loaded = read_scenario(bytes, None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.time_unit = unit;
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_within_noise(&back.model, &m);
    saved
}

/// Asserts that two models are equal but for numbers within 1e-12 of each other, which a
/// rescaled value may differ by.
fn assert_within_noise(got: &Model, want: &Model) {
    if got == want {
        return;
    }
    let (g, w) = (format!("{got:?}"), format!("{want:?}"));
    let split = |s: &str| -> Vec<String> {
        s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
            .map(str::to_owned)
            .collect()
    };
    let same = |a: &String, b: &String| match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() <= 1e-12 * x.abs().max(y.abs()),
        _ => a == b,
    };
    let (sg, sw) = (split(&g), split(&w));
    // The text between the numbers must match exactly.
    let words = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_ascii_digit() && *c != '.')
            .collect()
    };
    assert!(
        words(&g) == words(&w)
            && sg.len() == sw.len()
            && sg.iter().zip(&sw).all(|(a, b)| same(a, b)),
        "{got:?}\n!=\n{want:?}"
    );
}

/// Changing the time unit relabels the model's times (their numbers stay). Values in the file
/// that name their own unit are rescaled in that unit so they still read as the model says.
#[test]
fn changing_the_time_unit_rescales_values_with_their_own_unit() {
    // mm1: base unit min, arrivals every 80 s, a warm-up of PT1000M, a duration of 21000 (min).
    let (hours, n) = edit_and_save("mm1.bpmn", None, |m| {
        m.experiment.time_unit = TimeUnit::Hours;
    });
    let t = text(&hours);
    for want in [
        r#"baseTimeUnit="hour""#,
        // 80 s became 80 s × 60: 1.333… hours written in seconds.
        r#"<bpsim:NegativeExponentialDistribution mean="4800" timeUnit="s"/>"#,
        // 1000 min became 1000 hours, written in minutes.
        r#"<bpsim:Warmup><bpsim:DurationParameter value="PT60000M"/></bpsim:Warmup>"#,
        // Values in the base unit are relabelled as they are.
        r#"<bpsim:Duration><bpsim:FloatingParameter value="21000"/></bpsim:Duration>"#,
        r#"<bpsim:NegativeExponentialDistribution mean="1"/>"#,
    ] {
        assert!(t.contains(want), "{want} missing:\n{t}");
    }
    // Three lines in "base"; "two-clerks", which inherits from it, gets `baseTimeUnit="min"`
    // and the two rescaled values as they were: eight new lines, four of them the lines "base"
    // had before (which a count of changed lines does not see); "near-full-load", which sets
    // its own warm-up and arrivals, gets `baseTimeUnit="min"` on its parameters, as does
    // "workstation": two more each.
    assert_eq!(n, 14, "{}", diff(&file("mm1.bpmn"), &hours));
    // And back: the original numbers again.
    let t = text(&relabel(&hours, TimeUnit::Minutes));
    for want in [
        r#"<bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#,
        r#"<bpsim:Warmup><bpsim:DurationParameter value="PT1000M"/></bpsim:Warmup>"#,
    ] {
        assert_eq!(t.matches(want).count(), 2, "{want}:\n{t}");
    }
}

/// A scenario that inherits from the opened one means what it meant before the opened one's
/// time unit changed: it keeps the old unit and the values that were rescaled.
#[test]
fn inheriting_scenarios_keep_their_meaning_when_the_time_unit_changes() {
    let original = file("mm1.bpmn");
    let before = read_scenario(&original, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    for unit in [TimeUnit::Hours, TimeUnit::Seconds, TimeUnit::Days] {
        let saved = relabel(&original, unit);
        let after = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(after.model, before.model, "{unit:?}:\n{}", text(&saved));
        // Saving it again changes nothing more.
        let again = relabel(&saved, TimeUnit::Minutes);
        let after = read_scenario(&again, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(after.model, before.model, "{unit:?}:\n{}", text(&again));
    }
    // A scenario that runs for the default 8 hours keeps them.
    let no_duration = text(&original).replace(
        r#"
            <bpsim:Duration><bpsim:FloatingParameter value="21000"/></bpsim:Duration>"#,
        "",
    );
    let no_duration = no_duration.replace("PT1000M", "PT100M");
    let before =
        read_scenario(no_duration.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    let saved = relabel(no_duration.as_bytes(), TimeUnit::Hours);
    let after = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(after.model, before.model, "{}", text(&saved));
}

/// A scenario two levels down, with a base time unit of its own and no duration of its own,
/// means what it meant before the opened scenario's time unit changed (#82).
#[test]
fn a_nested_scenario_with_its_own_unit_keeps_its_meaning_when_the_time_unit_changes() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:NumericParameter value="2"/></bpsim:Quantity></bpsim:ResourceParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>"#,
        r#"<bpsim:NumericParameter value="2"/></bpsim:Quantity></bpsim:ResourceParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>
        <bpsim:Scenario id="rush" name="Rush hour" inherits="two-clerks">
          <bpsim:ScenarioParameters baseTimeUnit="s"/>
          <bpsim:ElementParameters elementRef="arrive">
            <bpsim:ControlParameters>
              <bpsim:InterTriggerTimer><bpsim:NegativeExponentialDistribution mean="40"/></bpsim:InterTriggerTimer>
            </bpsim:ControlParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>"#,
    );
    assert!(original.contains(r#"id="rush""#));
    let before = read_scenario(original.as_bytes(), Some("rush")).unwrap_or_else(|e| panic!("{e}"));
    for unit in [TimeUnit::Hours, TimeUnit::Seconds, TimeUnit::Days] {
        let saved = relabel(original.as_bytes(), unit);
        let after = read_scenario(&saved, Some("rush")).unwrap_or_else(|e| panic!("{e}"));
        assert_within_noise(&after.model, &before.model);
        let again = relabel(&saved, TimeUnit::Minutes);
        let after = read_scenario(&again, Some("rush")).unwrap_or_else(|e| panic!("{e}"));
        assert_within_noise(&after.model, &before.model);
    }
}

/// A rescaled value that cannot be written as a decimal reading back as exactly the same float
/// still saves: it reads back within 1e-12 of itself.
#[test]
fn rescaled_values_may_differ_by_float_noise() {
    // 2.7 days under minutes is 3888 min; under hours 3888 h, which is 162 days, but
    // 3888 × (86400 / 3600) does not give back 3888 exactly once read as days.
    let original = text(&file("mm1.bpmn"))
        .replace(r#"mean="80" timeUnit="s""#, r#"mean="2.7" timeUnit="day""#);
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.time_unit = TimeUnit::Hours;
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    let mean = |m: &Model| match &m
        .elements
        .iter()
        .find(|e| e.id.as_str() == "arrive")
        .map(|e| &e.kind)
    {
        Some(ElementKind::Source {
            interarrival: Dist::Exponential { mean },
            ..
        }) => *mean,
        other => panic!("{other:?}"),
    };
    let (got, want) = (mean(&back.model), mean(&m));
    assert_ne!(got, want, "this case was meant to be inexact");
    assert!((got - want).abs() <= 1e-12 * want.abs(), "{got} {want}");
}

/// Without a change of time unit, values with their own units are left exactly as written.
#[test]
fn other_edits_leave_values_with_their_own_unit_alone() {
    let (saved, _) = edit_and_save("mm1.bpmn", None, |m| {
        m.experiment.replications = 3;
        m.experiment.duration = 100.0;
        if let ElementKind::Server { service, .. } = &mut element(m, "serve").kind {
            *service = Dist::Exponential { mean: 2.0 };
        }
    });
    let t = text(&saved);
    for kept in [
        r#"<bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#,
        r#"<bpsim:DurationParameter value="PT1000M"/>"#,
        r#"baseTimeUnit="min""#,
    ] {
        assert!(t.contains(kept), "{kept} changed:\n{t}");
    }
}

/// Every kind of value with its own unit: the distributions' time parameters (not their
/// shapes), a user distribution's points, durations of several components, a count
/// distribution, calendar values, and the BPSim 1.0 data of an XPDL file.
#[test]
fn every_value_with_its_own_unit_is_rescaled() {
    let original = text(&file("mm1.bpmn"))
        .replace(
            r#"<bpsim:NegativeExponentialDistribution mean="1"/>"#,
            r#"<bpsim:TriangularDistribution min="30" mode="45" max="90" timeUnit="s"/>
                <bpsim:TriangularDistribution min="1" mode="2" max="3" timeUnit="s" validFor="lunch"/>"#,
        )
        .replace("PT1000M", "PT16H40M")
        .replace(
            r#"<bpsim:Quantity><bpsim:NumericParameter value="1"/></bpsim:Quantity></bpsim:ResourceParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>"#,
            r#"<bpsim:Quantity><bpsim:NumericParameter value="1"/></bpsim:Quantity></bpsim:ResourceParameters>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="leave">
            <bpsim:PropertyParameters>
              <bpsim:Property name="due"><bpsim:FloatingParameter value="2" timeUnit="day"/></bpsim:Property>
              <bpsim:Property name="wait"><bpsim:GammaDistribution shape="2" scale="6" timeUnit="hour"/></bpsim:Property>
              <bpsim:Property name="pick"><bpsim:UserDistribution timeUnit="s"><bpsim:UserDistributionDataPoint probability="0.5"><bpsim:FloatingParameter value="30"/></bpsim:UserDistributionDataPoint><bpsim:UserDistributionDataPoint probability="0.5"><bpsim:DurationParameter value="PT1M"/></bpsim:UserDistributionDataPoint></bpsim:UserDistribution></bpsim:Property>
              <bpsim:Property name="batch"><bpsim:PoissonDistribution mean="4" timeUnit="min"/></bpsim:Property>
            </bpsim:PropertyParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>"#,
        );
    let hours = relabel(original.as_bytes(), TimeUnit::Hours);
    let t = text(&hours);
    for want in [
        r#"<bpsim:TriangularDistribution min="1800" mode="2700" max="5400" timeUnit="s"/>"#,
        r#"<bpsim:TriangularDistribution min="60" mode="120" max="180" timeUnit="s" validFor="lunch"/>"#,
        r#"<bpsim:FloatingParameter value="1800"/>"#,
        r#"<bpsim:DurationParameter value="PT60M"/>"#,
        // Hours stay hours: the gamma's scale grows with the change, its shape does not.
        r#"<bpsim:GammaDistribution shape="2" scale="360" timeUnit="hour"/>"#,
        // Several components become one, in the smallest unit among them.
        r#"<bpsim:DurationParameter value="PT60000M"/>"#,
        r#"<bpsim:FloatingParameter value="120" timeUnit="day"/>"#,
        // A count does not scale: its unit label follows the base unit.
        r#"<bpsim:PoissonDistribution mean="4" timeUnit="hour"/>"#,
    ] {
        assert!(t.contains(want), "{want} missing:\n{t}");
    }
    // Back to minutes: the same numbers as before, the durations each in one unit.
    let t = text(&relabel(&hours, TimeUnit::Minutes));
    for want in [
        r#"<bpsim:TriangularDistribution min="30" mode="45" max="90" timeUnit="s"/>"#,
        r#"<bpsim:DurationParameter value="PT1000M"/>"#,
        r#"<bpsim:FloatingParameter value="2" timeUnit="day"/>"#,
        r#"<bpsim:PoissonDistribution mean="4" timeUnit="min"/>"#,
    ] {
        assert!(
            t.contains(want),
            "{want} missing:
{t}"
        );
    }

    // tandem.xpdl (BPSim 1.0, base unit hour): arrivals uniform 10 to 20 min, welding PT45M,
    // a duration of P1D.
    let minutes = relabel(&file("tandem.xpdl"), TimeUnit::Minutes);
    let t = text(&minutes);
    for want in [
        r#"baseTimeUnit="min""#,
        r#"<b1:UniformDistribution min="0.16666666666666666" max="0.3333333333333333" timeUnit="min"/>"#,
        r#"<b1:DurationParameter value="PT0.75M"/>"#,
        r#"<b1:DurationParameter value="P0.016666666666666666D"/>"#,
    ] {
        assert!(t.contains(want), "{want} missing:\n{t}");
    }
    assert_eq!(
        text(&relabel(&minutes, TimeUnit::Hours)),
        text(&file("tandem.xpdl"))
    );
}

/// A scenario without a duration runs for 8 hours; changing its time unit writes the duration
/// down, since 8 hours would be another number in the new unit.
#[test]
fn a_default_duration_is_written_when_the_time_unit_changes() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"
            <bpsim:Warmup><bpsim:DurationParameter value="PT1000M"/></bpsim:Warmup>
            <bpsim:Duration><bpsim:FloatingParameter value="21000"/></bpsim:Duration>"#,
        "",
    );
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.model.experiment.duration, 480.0);
    let t = text(&relabel(original.as_bytes(), TimeUnit::Seconds));
    assert!(
        t.contains(r#"<bpsim:FloatingParameter value="480"/>"#),
        "{t}"
    );
}

fn set_queue(m: &mut Model, at: &str, q: Option<u32>) {
    if let ElementKind::Server { queue_capacity, .. } = &mut element(m, at).kind {
        *queue_capacity = q;
    }
}

/// A finite buffer is a StochCraft vendor extension in the task's element parameters: adding
/// one adds one line, changing it changes that line, and removing it gives back the file as it
/// was, in BPMN with BPSim 2.0 and in XPDL with BPSim 1.0.
#[test]
fn finite_buffers_save_as_a_vendor_extension() {
    for (name, task, ns) in [
        ("mm1.bpmn", "serve", "bpsim"),
        ("tandem.xpdl", "weld", "b1"),
    ] {
        let original = file(name);
        let (three, n) = edit_and_save(name, None, |m| set_queue(m, task, Some(3)));
        assert_eq!(n, 1, "{name}:\n{}", diff(&original, &three));
        let t = text(&three);
        let ext = format!(
            r#"<{ns}:VendorExtension name="stochcraft:queueCapacity" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="3"/>"#
        );
        assert!(t.contains(&ext), "{name}:\n{t}");
        let loaded = read_scenario(&three, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut model = loaded.model.clone();
        set_queue(&mut model, task, Some(0));
        let zero = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(changed_lines(&three, &zero), 2, "{}", diff(&three, &zero));
        assert!(text(&zero).contains(r#"stochcraft:value="0""#));
        set_queue(&mut model, task, None);
        let none = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text(&none), text(&original), "{name}");
    }
}

fn set_transfer(m: &mut Model, at: &str, d: Option<Dist>) {
    if let ElementKind::Server { transfer, .. } = &mut element(m, at).kind {
        *transfer = d.map(Transfer::holding);
    }
}

/// A transfer time is a StochCraft vendor extension in the receiving task's element
/// parameters: adding one adds it, changing it changes only its value, and removing it gives
/// back the file as it was, in BPMN with BPSim 2.0 and in XPDL with BPSim 1.0. A server made a
/// delay leaves it behind.
#[test]
fn transfer_times_save_as_a_vendor_extension() {
    for (name, task, ns) in [
        ("mm1.bpmn", "serve", "bpsim"),
        ("tandem.xpdl", "weld", "b1"),
    ] {
        let original = file(name);
        let (ten, _) = edit_and_save(name, None, |m| {
            set_transfer(m, task, Some(Dist::Constant(10.0)));
        });
        let t = text(&ten);
        assert!(
            t.contains(&format!(
                r#"<{ns}:VendorExtension name="stochcraft:transferTime" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1">"#
            )),
            "{name}:\n{t}"
        );
        let loaded = read_scenario(&ten, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            loaded.notes.is_empty() || !loaded.notes.iter().any(|n| n.message.contains("transfer")),
            "{:?}",
            loaded.notes
        );
        let mut model = loaded.model.clone();
        set_transfer(&mut model, task, Some(Dist::Exponential { mean: 4.0 }));
        let changed = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(changed_lines(&ten, &changed), 2, "{}", diff(&ten, &changed));
        let back = read_scenario(&changed, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(back.model, model, "{name}");
        set_transfer(&mut model, task, None);
        let none = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text(&none), text(&original), "{name}");
        // Made a delay, the task leaves its transfer behind.
        let mut model = loaded.model.clone();
        element(&mut model, task).kind = ElementKind::Delay {
            processing_by: None,
            duration: Dist::Constant(1.0),
        };
        let delay = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!text(&delay).contains("transferTime"), "{}", text(&delay));
    }
}

/// What the reader makes of transfers it cannot use: one with no time, and one on a task
/// without a resource.
#[test]
fn transfers_that_cannot_be_used_are_reported() {
    let original = text(&file("mm1.bpmn"));
    let empty = r#"<bpsim:VendorExtension name="stochcraft:transferTime" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1"><stochcraft:transferTime/></bpsim:VendorExtension>
          </bpsim:ElementParameters>"#;
    let bytes = original.replacen("</bpsim:ElementParameters>", empty, 1);
    let l = read_scenario(bytes.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.notes
            .iter()
            .any(|n| n.message.contains("a transfer time needs")),
        "{:?}",
        l.notes
    );
    assert!(l.model.elements.iter().all(|e| !matches!(
        e.kind,
        ElementKind::Server {
            transfer: Some(_),
            ..
        }
    )));
    // On a start event: ignored, with a warning.
    let on_source = original.replacen(
        r#"elementRef="arrive">"#,
        r#"elementRef="arrive"><bpsim:VendorExtension name="stochcraft:transferTime" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1"><stochcraft:transferTime><bpsim:FloatingParameter value="2"/></stochcraft:transferTime></bpsim:VendorExtension>"#,
        1,
    );
    let l = read_scenario(on_source.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.notes.iter().any(|n| n.at.as_deref() == Some("arrive")
            && n.message.contains("applies only to a task with a resource")),
        "{:?}",
        l.notes
    );
}

/// Whether a transfer holds the sender is an attribute of the transfer time, changed in place
/// on one line and read back; a value that is not true or false is reported and the transfer
/// holds the sender. A routing rule on a task is ignored with a warning.
#[test]
fn minimum_stays_save_and_bad_values_are_reported() {
    let (ten, _) = edit_and_save("mm1.bpmn", None, |m| {
        set_transfer(m, "serve", Some(Dist::Constant(10.0)));
    });
    let loaded = read_scenario(&ten, None).unwrap_or_else(|e| panic!("{e}"));
    let mut model = loaded.model.clone();
    if let ElementKind::Server {
        transfer: Some(t), ..
    } = &mut element(&mut model, "serve").kind
    {
        t.holds_sender = false;
    }
    let free = loaded.opened.save(&model).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text(&free).contains(r#"holdsSender="false""#),
        "{}",
        text(&free)
    );
    let back = read_scenario(&free, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, model);

    let maybe = text(&free).replace(r#"holdsSender="false""#, r#"holdsSender="maybe""#);
    let l = read_scenario(maybe.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.notes.iter().any(|n| n.message.contains("holdsSender")),
        "{:?}",
        l.notes
    );
    assert!(l.model.elements.iter().any(|e| matches!(
        &e.kind,
        ElementKind::Server { transfer: Some(t), .. } if t.holds_sender
    )));

    let original = text(&file("mm1.bpmn"));
    let routing = r#"<bpsim:VendorExtension name="stochcraft:routing" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="shortestQueue"/>
          </bpsim:ElementParameters>"#;
    let on_task = original.replacen("</bpsim:ElementParameters>", routing, 1);
    let l = read_scenario(on_task.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.notes
            .iter()
            .any(|n| n.message.contains("applies only to an exclusive gateway")),
        "{:?}",
        l.notes
    );
}

fn set_power(m: &mut Model, at: &str, p: Option<stochcraft_model::Power>) {
    if let ElementKind::Server { power, .. } = &mut element(m, at).kind {
        *power = p;
    }
}

/// A server's power per state is a StochCraft vendor extension in the task's element
/// parameters: added, changed in place, read back, and removed to give back the file as it
/// was, in BPMN and XPDL; a server made a delay leaves it behind; a bad value is reported.
#[test]
fn powers_save_as_a_vendor_extension() {
    let p = |idle: f64| stochcraft_model::Power {
        processing: 12.5,
        idle,
        blocked: None,
        failed: Some(0.5),
        off_shift: None,
    };
    for (name, task, ns) in [
        ("mm1.bpmn", "serve", "bpsim"),
        ("tandem.xpdl", "weld", "b1"),
    ] {
        let original = file(name);
        let (with, _) = edit_and_save(name, None, |m| set_power(m, task, Some(p(2.0))));
        let t = text(&with);
        assert!(
            t.contains(&format!(r#"<{ns}:VendorExtension name="stochcraft:power""#))
                && t.contains(r#"processing="12.5" idle="2" failed="0.5""#),
            "{name}:\n{t}"
        );
        let loaded = read_scenario(&with, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut model = loaded.model.clone();
        set_power(&mut model, task, Some(p(1.5)));
        let changed = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            changed_lines(&with, &changed),
            2,
            "{}",
            diff(&with, &changed)
        );
        let back = read_scenario(&changed, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(back.model, model, "{name}");
        set_power(&mut model, task, None);
        let none = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text(&none), text(&original), "{name}");
        let mut model = loaded.model.clone();
        element(&mut model, task).kind = ElementKind::Delay {
            processing_by: None,
            duration: Dist::Constant(1.0),
        };
        let delay = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            !text(&delay).contains("stochcraft:power"),
            "{}",
            text(&delay)
        );
    }
    // Without idle, or with a value that is not a number: an error, and no power.
    let original = text(&file("mm1.bpmn"));
    for body in [
        r#"<stochcraft:power processing="3"/>"#,
        r#"<stochcraft:power processing="3" idle="1" failed="lots"/>"#,
    ] {
        let ext = format!(
            r#"<bpsim:VendorExtension name="stochcraft:power" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1">{body}</bpsim:VendorExtension>
          </bpsim:ElementParameters>"#
        );
        let bytes = original.replacen("</bpsim:ElementParameters>", &ext, 1);
        let l = read_scenario(bytes.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            l.notes
                .iter()
                .any(|n| n.at.as_deref() == Some("serve") && n.message.contains("power")),
            "{body}: {:?}",
            l.notes
        );
        assert!(
            l.model
                .elements
                .iter()
                .all(|e| !matches!(e.kind, ElementKind::Server { power: Some(_), .. }))
        );
    }
}

fn set_availability(m: &mut Model, at: &str, open: bool, timed: &[(&str, bool)]) {
    if let ElementKind::Server {
        available,
        availability,
        ..
    } = &mut element(m, at).kind
    {
        *available = open;
        *availability = timed
            .iter()
            .map(|(c, v)| stochcraft_model::Timed {
                calendar: id(c),
                value: *v,
            })
            .collect();
    }
}

/// A server's calendar is BPSim's own `Availability` on the task's resource: set, it is written
/// there (with a calendar added to the file for it), read back as the server's, and removed
/// again it gives back the file as it was, in BPMN and in XPDL.
#[test]
fn a_servers_availability_saves_on_its_resource() {
    for (name, task) in [("mm1.bpmn", "serve"), ("tandem.xpdl", "weld")] {
        let original = file(name);
        let (off, _) = edit_and_save(name, None, |m| set_availability(m, task, false, &[]));
        assert!(
            text(&off).contains("Availability"),
            "{name}:\n{}",
            text(&off)
        );
        let loaded = read_scenario(&off, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            matches!(
                loaded.model.element(&id(task)).map(|e| &e.kind),
                Some(ElementKind::Server {
                    available: false,
                    ..
                })
            ),
            "{name}: {:?}",
            loaded.model.element(&id(task))
        );
        let mut model = loaded.model.clone();
        set_availability(&mut model, task, true, &[]);
        let back = loaded
            .opened
            .save(&model)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text(&back), text(&original), "{name}");
        // With a calendar: the units are off for its events.
        edit_and_save(name, None, |m| {
            m.calendars.push(stochcraft_model::calendar::Calendar {
                id: id("lunch"),
                name: "Lunch".into(),
                events: vec![stochcraft_model::calendar::Event {
                    start: stochcraft_model::DateTime::new(2016, 1, 4, 12, 0, 0)
                        .unwrap_or(stochcraft_model::DateTime(0)),
                    end: stochcraft_model::DateTime::new(2016, 1, 4, 13, 0, 0)
                        .unwrap_or(stochcraft_model::DateTime(0)),
                    rule: None,
                }],
            });
            set_availability(m, task, true, &[("lunch", false)]);
        });
    }
}

/// A server added to a file, or a delay made a server, takes its buffer along; one made a delay
/// leaves it behind.
#[test]
fn new_and_changed_servers_carry_their_buffer() {
    let (saved, _) = edit_and_save("tandem.xpdl", None, |m| {
        element(m, "cool").kind = ElementKind::Server {
            processing_by: None,
            capacity: 2,
            service: Dist::Constant(1.0),
            queue_capacity: Some(4),
            breakdown: None,
            transfer: None,
            available: true,
            availability: Vec::new(),
            power: None,
            setup: None,
            planned_run_time: None,
            patience: None,
            balking: None,
            health_check: None,
            shifts: Vec::new(),
            on_shift_end: OnShiftEnd::Finish,
            queue_limit: stochcraft_model::QueueLimit::Fixed,
        };
        set_queue(m, "weld", Some(1));
    });
    let t = text(&saved);
    assert!(t.contains(r#"stochcraft:value="4""#), "{t}");
    let (back, _) = edit_and_save("tandem.xpdl", None, |m| {
        set_queue(m, "weld", Some(2));
    });
    let loaded = read_scenario(&back, None).unwrap_or_else(|e| panic!("{e}"));
    let mut model = loaded.model.clone();
    element(&mut model, "weld").kind = ElementKind::Delay {
        processing_by: None,
        duration: Dist::Constant(1.0),
    };
    let delay = loaded.opened.save(&model).unwrap_or_else(|e| panic!("{e}"));
    assert!(!text(&delay).contains("queueCapacity"), "{}", text(&delay));
}

/// What the reader makes of buffers it cannot use: a bad value, a buffer on a task without a
/// resource, and StochCraft extensions this version does not know (kept all the same).
#[test]
fn buffers_that_cannot_be_used_are_reported() {
    let original = text(&file("mm1.bpmn"));
    let ext = |name: &str, value: &str| {
        format!(
            r#"<bpsim:VendorExtension name="{name}" xmlns:sc="https://helenkwok.github.io/StochCraft/bpsim/1" sc:value="{value}"/>
          </bpsim:ElementParameters>"#
        )
    };
    let with = |name: &str, value: &str| {
        original.replacen("</bpsim:ElementParameters>", &ext(name, value), 1)
    };
    // Any prefix is read; the value is whole and at least 0.
    let first = original
        .split("elementRef=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or_default()
        .to_owned();
    for (name, value, want) in [
        ("stochcraft:queueCapacity", "-1", "must be a whole number"),
        ("stochcraft:queueCapacity", "two", "must be a whole number"),
        ("stochcraft:breakdowns", "1", "not known to this version"),
    ] {
        let bytes = with(name, value);
        let l = read_scenario(bytes.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            l.notes.iter().any(|n| n.message.contains(want)),
            "{name}={value} on {first}: {:?}",
            l.notes
        );
        assert!(l.model.elements.iter().all(|e| !matches!(
            e.kind,
            ElementKind::Server {
                queue_capacity: Some(_),
                ..
            }
        )));
    }
}

#[test]
fn a_buffer_on_a_task_without_a_resource_is_ignored() {
    let original = text(&file("tandem.xpdl"));
    let bytes = original.replacen(
        r#"<b1:ElementParameters elementRef="cool">"#,
        r#"<b1:ElementParameters elementRef="cool"><b1:VendorExtension name="stochcraft:queueCapacity" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="2"/>"#,
        1,
    );
    let l = read_scenario(bytes.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.notes.iter().any(|n| n.at.as_deref() == Some("cool")
            && n.message.contains("only to a task with a resource")),
        "{:?}",
        l.notes
    );
    assert!(matches!(
        l.model
            .elements
            .iter()
            .find(|e| e.id.as_str() == "cool")
            .map(|e| &e.kind),
        Some(ElementKind::Delay { .. })
    ));
}

/// Moving a shape changes its bounds and the edges to and from it, nothing else; a file with no
/// diagram gets one (BPMN DI, or XPDL graphics) once its shapes are placed.
#[test]
fn moved_and_placed_shapes_save_into_the_diagram() {
    let (saved, n) = edit_and_save("distributions.bpmn", None, |m| {
        let id = m.elements[1].id.clone();
        if let Some(b) = m.layout.get_mut(&id) {
            b.x += 25.0;
            b.y -= 10.0;
        }
    });
    // One Bounds line, and the waypoints of the edges in and out (two each).
    assert!(
        (2..=10).contains(&n),
        "{n} lines:\n{}",
        diff(&file("distributions.bpmn"), &saved)
    );

    for name in ["mm1.bpmn", "tandem.xpdl"] {
        let original = file(name);
        let loaded = read_scenario(&original, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(loaded.model.layout.is_empty(), "{name} has no diagram");
        let (saved, _) = edit_and_save(name, None, |m| m.layout = m.placed());
        let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(back.model.layout.len(), back.model.elements.len(), "{name}");
    }
}

/// A parameter the opened scenario inherits comes back on reading whatever the opened scenario
/// does without it, so removing it there is refused, as for calendars (#117); in the scenario
/// that sets it, it goes.
#[test]
fn removing_what_an_inherited_scenario_sets_is_refused() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:breakdown" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1">
              <stochcraft:breakdown>
                <stochcraft:timeToFailure><bpsim:FloatingParameter value="100"/></stochcraft:timeToFailure>
                <stochcraft:repairTime><bpsim:FloatingParameter value="5"/></stochcraft:repairTime>
              </stochcraft:breakdown>
            </bpsim:VendorExtension>"#,
    );
    let remove = |m: &mut Model| {
        if let ElementKind::Server { breakdown, .. } = &mut element(m, "serve").kind {
            assert!(breakdown.is_some(), "the breakdown is read");
            *breakdown = None;
        }
    };
    // In the scenario that inherits it: refused, with the reason.
    let child =
        read_scenario(original.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = child.model.clone();
    remove(&mut m);
    let refused = child.opened.save(&m);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.to_string().contains("comes from an inherited scenario")),
        "{refused:?}"
    );
    // In the scenario that sets it: removed.
    let base = read_scenario(original.as_bytes(), Some("base")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = base.model.clone();
    remove(&mut m);
    let saved = base.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(!text(&saved).contains("stochcraft:breakdown"));
    let back = read_scenario(&saved, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);

    // Made not interruptible where an inherited scenario says it is: an explicit `false`.
    let interrupting = original.replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:PriorityParameters><bpsim:Interruptible><bpsim:BooleanParameter value="true"/></bpsim:Interruptible></bpsim:PriorityParameters>"#,
    );
    let child = read_scenario(interrupting.as_bytes(), Some("two-clerks"))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut m = child.model.clone();
    if let ElementKind::Server {
        breakdown: Some(b), ..
    } = &mut element(&mut m, "serve").kind
    {
        assert!(b.interruptible, "inherited");
        b.interruptible = false;
    }
    let saved = child.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let back = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);
}

/// A way out marked rework in a scenario the opened one inherits is unmarked with an explicit
/// `false`, since leaving it out would read the inherited `true` back; the parent keeps its own.
#[test]
fn unmarking_inherited_rework_writes_false() {
    // Only in "base": "two-clerks" has its own clerk parameters too.
    let original = text(&file("mm1.bpmn")).replacen(
        r#"          <bpsim:ElementParameters elementRef="clerk">
            <bpsim:ResourceParameters>"#,
        r#"          <bpsim:ElementParameters elementRef="f2">
            <bpsim:VendorExtension name="stochcraft:rework" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="true"/>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="clerk">
            <bpsim:ResourceParameters>"#,
        1,
    );
    assert_ne!(original, text(&file("mm1.bpmn")), "the rework is added");
    let child =
        read_scenario(original.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = child.model.clone();
    for c in &mut m.connections {
        if c.id.as_str() == "f2" {
            assert!(c.rework, "the inherited rework is read");
            c.rework = false;
        }
    }
    let saved = child.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text(&saved).contains(r#"stochcraft:value="false""#),
        "{}",
        text(&saved)
    );
    let back = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);
    let base = read_scenario(&saved, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        base.model
            .connections
            .iter()
            .any(|c| c.id.as_str() == "f2" && c.rework)
    );
}

/// A way for entities that give up, marked in a scenario the opened one inherits, is unmarked
/// with an explicit `false`, since leaving it out would read the inherited `true` back; the
/// parent keeps its own.
#[test]
fn unmarking_an_inherited_abandoned_way_writes_false() {
    // Only in "base": "two-clerks" has its own clerk parameters too.
    let original = text(&file("mm1.bpmn")).replacen(
        r#"          <bpsim:ElementParameters elementRef="clerk">
            <bpsim:ResourceParameters>"#,
        r#"          <bpsim:ElementParameters elementRef="f2">
            <bpsim:VendorExtension name="stochcraft:abandoned" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="true"/>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="clerk">
            <bpsim:ResourceParameters>"#,
        1,
    );
    assert_ne!(original, text(&file("mm1.bpmn")), "the way is added");
    let child =
        read_scenario(original.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = child.model.clone();
    for c in &mut m.connections {
        if c.id.as_str() == "f2" {
            assert!(c.abandoned, "the inherited way is read");
            c.abandoned = false;
        }
    }
    let saved = child.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text(&saved).contains(r#"stochcraft:value="false""#),
        "{}",
        text(&saved)
    );
    let back = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);
    let base = read_scenario(&saved, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        base.model
            .connections
            .iter()
            .any(|c| c.id.as_str() == "f2" && c.abandoned)
    );
}

/// A server made a delay takes its resource along: its definition, its parameters in every
/// scenario and the references to it (BPMN and XPDL).
#[test]
fn a_server_made_a_delay_takes_its_resource_along() {
    let (saved, _) = edit_and_save("mm1.bpmn", None, |m| {
        element(m, "serve").kind = delay_kind();
    });
    let t = text(&saved);
    for gone in [
        r#"id="clerk""#,
        r#"elementRef="clerk""#,
        "getResource('clerk'",
        ">clerk<",
    ] {
        assert!(!t.contains(gone), "{gone} left behind:\n{t}");
    }
    let (saved, _) = edit_and_save("tandem.xpdl", None, |m| {
        element(m, "weld").kind = delay_kind();
    });
    let t = text(&saved);
    assert!(!t.contains("welder"), "{t}");
    // The other participant, which no server uses, stays.
    assert!(t.contains(r#"<Participant Id="team""#), "{t}");
}

/// A resource that a task in another scenario still uses stays, with that use.
#[test]
fn a_resource_another_scenario_uses_stays() {
    let original = text(&file("mm1.bpmn"))
        .replace(
            "</semantic:process>",
            "  <semantic:userTask id=\"pay\" name=\"Pay\"/>\n  </semantic:process>",
        )
        .replace(
            "</bpsim:BPSimData>",
            r#"<bpsim:Scenario id="pay-by-clerk" name="Pay by clerk">
          <bpsim:ElementParameters elementRef="pay">
            <bpsim:ResourceParameters>
              <bpsim:Selection><bpsim:ExpressionParameter value="bpsim:getResource('clerk', 1)"/></bpsim:Selection>
            </bpsim:ResourceParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>
      </bpsim:BPSimData>"#,
        );
    let saved = edit_bytes("mm1.bpmn", original.as_bytes(), None, |m| {
        element(m, "serve").kind = delay_kind();
    });
    let t = text(&saved);
    assert!(t.contains(r#"id="clerk""#), "{t}");
    assert!(t.contains("getResource('clerk', 1)"), "{t}");
}

/// A resource that another scenario marks as a pool stays, with its marker.
#[test]
fn a_pool_another_scenario_marks_stays() {
    let original = text(&file("mm1.bpmn")).replace(
        "</bpsim:BPSimData>",
        r#"<bpsim:Scenario id="pooled" name="Pooled">
          <bpsim:ElementParameters elementRef="clerk">
            <bpsim:VendorExtension name="stochcraft:pool" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="true"/>
          </bpsim:ElementParameters>
        </bpsim:Scenario>
      </bpsim:BPSimData>"#,
    );
    let saved = edit_bytes("mm1.bpmn", original.as_bytes(), None, |m| {
        element(m, "serve").kind = delay_kind();
    });
    let t = text(&saved);
    assert!(t.contains(r#"id="clerk""#), "{t}");
    assert!(t.contains(r#"name="stochcraft:pool""#), "{t}");
}

/// A delay made a server again, after its server's resource was saved away, gets one resource:
/// the file does not keep the old one beside the new one (BPMN and XPDL).
#[test]
fn a_delay_made_a_server_again_leaves_one_resource() {
    for (name, task, resource) in [
        ("mm1.bpmn", "serve", "<semantic:resource "),
        ("tandem.xpdl", "weld", r#"Type="RESOURCE""#),
    ] {
        let delayed = edit_and_save(name, None, |m| {
            element(m, task).kind = delay_kind();
        })
        .0;
        let saved = edit_bytes(name, &delayed, None, |m| {
            element(m, task).kind = server_kind();
        });
        let t = text(&saved);
        assert_eq!(t.matches(resource).count(), 1, "{name}:\n{t}");
    }
}

/// Distributions inside StochCraft's vendor extensions (a breakdown, a transfer time) that name
/// their own unit are rescaled too when the time unit changes, so they still read as the model
/// says, and the scenario that inherits them keeps their meaning.
#[test]
fn values_with_their_own_unit_in_vendor_extensions_are_rescaled() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"              <bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"              <bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:breakdown" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1"><stochcraft:breakdown><stochcraft:timeToFailure><bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/></stochcraft:timeToFailure><stochcraft:repairTime><bpsim:TriangularDistribution min="1" mode="2" max="4"/></stochcraft:repairTime></stochcraft:breakdown></bpsim:VendorExtension>
            <bpsim:VendorExtension name="stochcraft:transferTime" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1"><stochcraft:transferTime><bpsim:UniformDistribution min="30" max="90" timeUnit="s"/></stochcraft:transferTime></bpsim:VendorExtension>"#,
    );
    assert!(original.contains("stochcraft:breakdown"));
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let before =
        read_scenario(original.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    match &loaded
        .model
        .elements
        .iter()
        .find(|e| e.id.as_str() == "serve")
        .map(|e| &e.kind)
    {
        Some(ElementKind::Server {
            breakdown: Some(b),
            transfer: Some(t),
            ..
        }) => {
            assert_eq!(b.time_to_failure.mean(), Some(80.0 / 60.0));
            assert_eq!(t.time.mean(), Some(1.0));
        }
        other => panic!("{other:?}"),
    }
    let hours = relabel(original.as_bytes(), TimeUnit::Hours);
    let t = text(&hours);
    for want in [
        // 80 s became 80 s × 60: 1.333… hours written in seconds.
        r#"<bpsim:NegativeExponentialDistribution mean="4800" timeUnit="s"/>"#,
        r#"<bpsim:UniformDistribution min="1800" max="5400" timeUnit="s"/>"#,
        // In the base unit: relabelled as it is.
        r#"<bpsim:TriangularDistribution min="1" mode="2" max="4"/>"#,
    ] {
        assert!(t.contains(want), "{want} missing:\n{t}");
    }
    let after = read_scenario(&hours, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(after.model, before.model, "{t}");
    // And back: the original numbers again.
    let t = text(&relabel(&hours, TimeUnit::Minutes));
    assert!(
        t.contains(r#"<stochcraft:timeToFailure><bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#),
        "{t}"
    );
    // Unchanged, the file saves byte for byte.
    assert_eq!(
        loaded.opened.save(&loaded.model).ok().as_deref(),
        Some(original.as_bytes())
    );
    // A value that cannot be rescaled exactly (2.7 days under minutes, relabelled to hours)
    // still saves, within 1e-12 of itself.
    let inexact = original.replace(
        r#"<stochcraft:timeToFailure><bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#,
        r#"<stochcraft:timeToFailure><bpsim:NegativeExponentialDistribution mean="2.7" timeUnit="day"/>"#,
    );
    assert_ne!(inexact, original);
    let failure = |m: &Model| match m
        .elements
        .iter()
        .find(|e| e.id.as_str() == "serve")
        .map(|e| &e.kind)
    {
        Some(ElementKind::Server {
            breakdown: Some(b), ..
        }) => b.time_to_failure.mean(),
        _ => None,
    };
    let loaded = read_scenario(inexact.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.time_unit = TimeUnit::Hours;
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    let (got, want) = (failure(&back.model), failure(&m));
    assert_ne!(got, want, "this case was meant to be inexact");
    assert!(
        matches!((got, want), (Some(g), Some(w)) if (g - w).abs() <= 1e-12 * w),
        "{got:?} {want:?}"
    );
}

/// StochCraft's beta on a range, here a repair time of Beta(3, 5) on [60, 240] s, has its range
/// in its own time unit: a change of the model's time unit rescales it like any other time,
/// while BPSim's beta on [0, 1] beside it is relabelled as it is.
#[test]
fn a_beta_on_a_range_with_its_own_unit_is_rescaled() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"              <bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"              <bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:breakdown" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1"><stochcraft:breakdown><stochcraft:timeToFailure><bpsim:BetaDistribution shape="2" scale="2"/></stochcraft:timeToFailure><stochcraft:repairTime><stochcraft:BetaDistribution shape="3" scale="5" min="60" max="240" timeUnit="s"/></stochcraft:repairTime></stochcraft:breakdown></bpsim:VendorExtension>"#,
    );
    assert!(original.contains("stochcraft:BetaDistribution"));
    let breakdown = |m: &Model| match m
        .elements
        .iter()
        .find(|e| e.id.as_str() == "serve")
        .map(|e| &e.kind)
    {
        Some(ElementKind::Server {
            breakdown: Some(b), ..
        }) => Some((b.time_to_failure.clone(), b.repair.clone())),
        _ => None,
    };
    let loaded = read_scenario(original.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    // Under minutes: 1 to 4 minutes, mean 1 + 3 · 3/8 = 2.125.
    assert_eq!(
        breakdown(&loaded.model),
        Some((
            Dist::beta(2.0, 2.0),
            Dist::Beta {
                shape: 3.0,
                scale: 5.0,
                min: 1.0,
                max: 4.0,
            }
        ))
    );
    let hours = relabel(original.as_bytes(), TimeUnit::Hours);
    let t = text(&hours);
    for want in [
        // 1 to 4 minutes became 1 to 4 hours, written in seconds.
        r#"<stochcraft:BetaDistribution shape="3" scale="5" min="3600" max="14400" timeUnit="s"/>"#,
        r#"<bpsim:BetaDistribution shape="2" scale="2"/>"#,
    ] {
        assert!(t.contains(want), "{want} missing:\n{t}");
    }
    // And back: the original numbers again.
    let t = text(&relabel(&hours, TimeUnit::Minutes));
    assert!(
        t.contains(
            r#"<stochcraft:BetaDistribution shape="3" scale="5" min="60" max="240" timeUnit="s"/>"#
        ),
        "{t}"
    );
    // Unchanged, the file saves byte for byte.
    assert_eq!(
        loaded.opened.save(&loaded.model).ok().as_deref(),
        Some(original.as_bytes())
    );
}

/// A file nested as deep as the reader allows opens and saves (its unknown content kept); one
/// nested deeper is refused as not well-formed.
#[test]
fn deeply_nested_content_is_kept_up_to_the_limit() {
    let original = text(&file("mm1.bpmn"));
    let depth = |n: usize| {
        original.replacen(
            "<bpsim:BPSimData>",
            &format!(
                "{}{}<bpsim:BPSimData>",
                "<x:deep xmlns:x=\"urn:x\">".repeat(n),
                "</x:deep>".repeat(n)
            ),
            1,
        )
    };
    // The deepest element is already a few levels down.
    let ok = depth(stochcraft_io::xml::MAX_DEPTH - 10);
    let loaded = read_scenario(ok.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.experiment.replications = 3;
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(text(&saved).contains(&"<x:deep xmlns:x=\"urn:x\">".repeat(50)));
    let r = read_scenario(depth(stochcraft_io::xml::MAX_DEPTH).as_bytes(), None);
    assert!(
        r.as_ref().is_err_and(|e| e.to_string().contains("nested")),
        "{:?}",
        r.err()
    );
}

/// Sequential replications set in a scenario reach the scenarios that inherit it, and turning
/// them off in one of those writes `off` there, leaving the inherited scenario as it was.
#[test]
fn sequential_replications_are_inherited_and_turned_off() {
    let on = stochcraft_model::Sequential {
        max: 64,
        ..stochcraft_model::Sequential::default()
    };
    let (saved, n) = edit_and_save("mm1.bpmn", Some("base"), |m| {
        m.experiment.sequential = Some(on.clone());
    });
    assert!(
        n <= 6,
        "{n} lines changed:\n{}",
        diff(&file("mm1.bpmn"), &saved)
    );
    let child = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(child.model.experiment.sequential, Some(on.clone()));
    let off = edit_bytes("mm1.bpmn", &saved, Some("two-clerks"), |m| {
        m.experiment.sequential = None;
    });
    let text = String::from_utf8_lossy(&off);
    assert!(text.contains(r#"stochcraft:value="off""#), "{text}");
    let base = read_scenario(&off, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(base.model.experiment.sequential, Some(on));
    // In a scenario that inherits nothing, turning them off leaves nothing behind.
    let removed = edit_bytes("mm1.bpmn", &saved, Some("base"), |m| {
        m.experiment.sequential = None;
    });
    assert!(!String::from_utf8_lossy(&removed).contains("stochcraft:sequential"));
}

/// Observed data set in a scenario reach the scenarios that inherit it, and clearing them in one
/// of those writes `off` there, leaving the inherited scenario as it was.
#[test]
fn observed_data_are_inherited_and_cleared() {
    let on = vec![stochcraft_model::Observation {
        element: id("serve"),
        metric: "mean_wait".into(),
        target: stochcraft_model::Observed::Value {
            value: 3.0,
            half_width: Some(0.5),
            tolerance: None,
            sets: None,
        },
    }];
    let (saved, n) = edit_and_save("mm1.bpmn", Some("base"), |m| {
        m.experiment.observed = on.clone();
    });
    assert!(
        n <= 8,
        "{n} lines changed:\n{}",
        diff(&file("mm1.bpmn"), &saved)
    );
    let child = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(child.model.experiment.observed, on);
    let off = edit_bytes("mm1.bpmn", &saved, Some("two-clerks"), |m| {
        m.experiment.observed.clear();
    });
    let text = String::from_utf8_lossy(&off);
    assert!(text.contains(r#"stochcraft:value="off""#), "{text}");
    let base = read_scenario(&off, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(base.model.experiment.observed, on);
    let child = read_scenario(&off, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert!(child.model.experiment.observed.is_empty());
    // In a scenario that inherits nothing, clearing them leaves nothing behind.
    let removed = edit_bytes("mm1.bpmn", &saved, Some("base"), |m| {
        m.experiment.observed.clear();
    });
    assert!(!String::from_utf8_lossy(&removed).contains("stochcraft:observed"));
}

/// A headline result set in a scenario reaches the scenarios that inherit it, and removing it in
/// one of those writes `off` there, leaving the inherited scenario as it was. Beside
/// `a_headline_result_is_written_saved_and_removed` in `round_trip.rs`, which removes one that
/// the scenario sets itself.
#[test]
fn a_headline_is_inherited_and_removed() {
    let on = Some(stochcraft_model::Headline {
        label: "Waiting and in service".into(),
        terms: vec![
            stochcraft_model::HeadlineTerm {
                element: id("serve"),
                metric: "mean_queue_length".into(),
            },
            stochcraft_model::HeadlineTerm {
                element: id("serve"),
                metric: "mean_in_service".into(),
            },
        ],
    });
    let (saved, _) = edit_and_save("mm1.bpmn", Some("base"), |m| {
        m.experiment.headline = on.clone();
    });
    let child = read_scenario(&saved, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(child.model.experiment.headline, on);
    let off = edit_bytes("mm1.bpmn", &saved, Some("two-clerks"), |m| {
        m.experiment.headline = None;
    });
    let text = String::from_utf8_lossy(&off);
    assert!(text.contains(r#"stochcraft:value="off""#), "{text}");
    let base = read_scenario(&off, Some("base")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(base.model.experiment.headline, on);
    let child = read_scenario(&off, Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(child.model.experiment.headline, None);
    // In a scenario that inherits nothing, removing it leaves nothing behind.
    let removed = edit_bytes("mm1.bpmn", &saved, Some("base"), |m| {
        m.experiment.headline = None;
    });
    assert!(!String::from_utf8_lossy(&removed).contains("stochcraft:headline"));
}

/// Values for a calendar, a setup time and a transport's times that name their own unit are
/// rescaled with the rest when the time unit changes, and read back within float noise: the
/// save must not refuse them for it. 2.7 days cannot be written as a decimal in hours that reads
/// back as exactly the same float.
#[test]
fn calendar_values_setups_and_transports_with_their_own_unit_save_under_a_new_time_unit() {
    const NS: &str = "https://helenkwok.github.io/StochCraft/bpsim/1";
    // Arrivals by calendar.
    let timed = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:NegativeExponentialDistribution mean="80" timeUnit="s"/>"#,
        r#"<bpsim:NegativeExponentialDistribution mean="2.7" timeUnit="day"/>
                <bpsim:NegativeExponentialDistribution mean="2.7" timeUnit="day" validFor="lunch"/>"#,
    );
    assert!(timed.contains(r#"validFor="lunch""#));
    let loaded = read_scenario(timed.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        loaded.model.elements.iter().any(|e| matches!(
            &e.kind,
            ElementKind::Source { timed, .. } if !timed.is_empty()
        )),
        "the source has no values for a calendar"
    );
    let saved = relabel(timed.as_bytes(), TimeUnit::Hours);
    assert!(text(&saved).contains(r#"validFor="lunch""#));

    // A setup before every job.
    let setup = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="2.7" timeUnit="day"/></bpsim:SetupTime>"#,
    );
    assert!(setup.contains(r#"value="2.7" timeUnit="day""#));
    relabel(setup.as_bytes(), TimeUnit::Hours);

    // A transport's load and unload times.
    let transport = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        &format!(
            r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:transport" xmlns:stochcraft="{NS}"><stochcraft:transport pool="clerk"><stochcraft:load><bpsim:NegativeExponentialDistribution mean="2.7" timeUnit="day"/></stochcraft:load><stochcraft:unload><bpsim:FloatingParameter value="2.7" timeUnit="day"/></stochcraft:unload></stochcraft:transport></bpsim:VendorExtension>"#
        ),
    );
    assert!(transport.contains("stochcraft:transport"));
    let loaded = read_scenario(transport.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        loaded
            .model
            .elements
            .iter()
            .any(|e| matches!(e.kind, ElementKind::Transport { .. })),
        "the task is not read as a transport"
    );
    relabel(transport.as_bytes(), TimeUnit::Hours);
}

/// The decision table a block uses is written exactly: as character references in a file in
/// another encoding than UTF-8; refused where an inherited scenario names it, since removing it
/// here would not remove it; and refused if it would not read back as it is.
#[test]
fn a_decision_use_is_saved_exactly() {
    use stochcraft_model::dmn::DecisionUse;
    let latin = text(&file("mm1.bpmn")).replace("encoding=\"UTF-8\"", "encoding=\"ISO-8859-1\"");
    let loaded = read_scenario(latin.as_bytes(), None).unwrap_or_else(|e| panic!("{e}"));
    let mut m = loaded.model.clone();
    m.decisions.insert(
        id("serve"),
        DecisionUse {
            file: "trié.dmn".into(),
            decision: "chute".into(),
            route: None,
        },
    );
    let saved = loaded.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text(&saved).contains("tri&#233;.dmn") && !text(&saved).contains("trié"),
        "{}",
        text(&saved)
    );
    let back = read_scenario(&saved, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);

    // A route that is blank reads back as none, so the model with it is not what is saved.
    let mut blank = m.clone();
    if let Some(u) = blank.decisions.get_mut(&id("serve")) {
        u.route = Some(String::new());
    }
    let refused = back.opened.save(&blank);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.to_string().contains("would not read back")),
        "{refused:?}"
    );

    // Named in the scenario "two-clerks" inherits from.
    let original = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:decision" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1">
              <stochcraft:decision file="sorting.dmn" decision="chute"/>
            </bpsim:VendorExtension>"#,
    );
    let child =
        read_scenario(original.as_bytes(), Some("two-clerks")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        child.model.decisions.contains_key(&id("serve")),
        "inherited"
    );
    let mut m = child.model.clone();
    m.decisions.clear();
    let refused = child.opened.save(&m);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.to_string().contains("comes from an inherited scenario")),
        "{refused:?}"
    );
    // In the scenario that names it, it goes.
    let base = read_scenario(original.as_bytes(), Some("base")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = base.model.clone();
    m.decisions.clear();
    let saved = base.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(!text(&saved).contains("stochcraft:decision"));
}

/// The bank with a second scenario ("six-cashiers", inheriting "scenario") that sets its own
/// probabilities on the ways out of "Cashier too?", and its own arrivals, a property and a
/// probability on the way out of the customers' start.
fn bank_with_own_values() -> String {
    let original = text(&file("bank.bpmn"));
    let opening = r#"<bpsim:Scenario id="six-cashiers" name="Six cashiers" inherits="scenario">"#;
    assert!(original.contains(opening));
    let own = r#"
          <bpsim:ElementParameters elementRef="customers">
            <bpsim:ControlParameters>
              <bpsim:InterTriggerTimer>
                <bpsim:NegativeExponentialDistribution mean="9"/>
              </bpsim:InterTriggerTimer>
            </bpsim:ControlParameters>
            <bpsim:PropertyParameters>
              <bpsim:Property name="segment">
                <bpsim:StringParameter value="retail"/>
              </bpsim:Property>
            </bpsim:PropertyParameters>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="flow-1">
            <bpsim:ControlParameters>
              <bpsim:Probability>
                <bpsim:FloatingParameter value="1"/>
              </bpsim:Probability>
            </bpsim:ControlParameters>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="flow-5">
            <bpsim:ControlParameters>
              <bpsim:Probability>
                <bpsim:FloatingParameter value="0.4"/>
              </bpsim:Probability>
            </bpsim:ControlParameters>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="flow-6">
            <bpsim:ControlParameters>
              <bpsim:Probability>
                <bpsim:FloatingParameter value="0.6"/>
              </bpsim:Probability>
            </bpsim:ControlParameters>
          </bpsim:ElementParameters>"#;
    original.replace(opening, &format!("{opening}{own}"))
}

fn connection<'a>(m: &'a Model, i: &str) -> &'a Connection {
    m.connections
        .iter()
        .find(|c| c.id.as_str() == i)
        .unwrap_or_else(|| panic!("no connection {i}"))
}

/// The flow's target and probability in scenario `scenario` of `bytes`.
fn way(bytes: &[u8], scenario: &str, flow: &str) -> (String, Option<f64>) {
    let m = read_scenario(bytes, Some(scenario))
        .unwrap_or_else(|e| panic!("{e}"))
        .model;
    let c = connection(&m, flow);
    (c.to.to_string(), c.probability)
}

/// A flow re-pointed to another target keeps its id, so each scenario keeps its own parameters
/// on it, whichever scenario is open when it is saved (#311).
#[test]
fn a_re_pointed_flow_keeps_every_scenarios_parameters() {
    let original = bank_with_own_values();
    let bytes = original.as_bytes();
    assert_eq!(
        way(bytes, "scenario", "flow-5"),
        ("cashiers".into(), Some(0.3))
    );
    assert_eq!(
        way(bytes, "six-cashiers", "flow-5"),
        ("cashiers".into(), Some(0.4))
    );
    // "Cashier too?" sends its customers back to the ATM instead.
    let repoint = |m: &mut Model| {
        if let Some(c) = m.connections.iter_mut().find(|c| c.id.as_str() == "flow-5") {
            c.to = id("atm");
        }
    };
    for opened in ["scenario", "six-cashiers"] {
        let saved = edit_bytes("bank.bpmn", bytes, Some(opened), repoint);
        assert_eq!(way(&saved, "scenario", "flow-5"), ("atm".into(), Some(0.3)));
        assert_eq!(
            way(&saved, "six-cashiers", "flow-5"),
            ("atm".into(), Some(0.4))
        );
        assert_eq!(way(&saved, "scenario", "flow-6").1, Some(0.7));
        assert_eq!(way(&saved, "six-cashiers", "flow-6").1, Some(0.6));
        // Only the flow's ends and its drawing changed.
        let d = diff(bytes, &saved);
        assert!(
            !d.contains("Probability") && !d.contains("value=\"0."),
            "{d}"
        );
    }
    // Re-pointed with a new probability in the open scenario: the other keeps its own.
    let saved = edit_bytes("bank.bpmn", bytes, Some("scenario"), |m| {
        repoint(m);
        for (c, p) in [("flow-5", 0.2), ("flow-6", 0.8)] {
            if let Some(c) = m.connections.iter_mut().find(|x| x.id.as_str() == c) {
                c.probability = Some(p);
            }
        }
    });
    assert_eq!(way(&saved, "scenario", "flow-5"), ("atm".into(), Some(0.2)));
    assert_eq!(
        way(&saved, "six-cashiers", "flow-5"),
        ("atm".into(), Some(0.4))
    );
    assert_eq!(way(&saved, "six-cashiers", "flow-6").1, Some(0.6));
}

/// A junction between two conveyors stays in every scenario when its flow is re-pointed to
/// another conveyor (#311).
#[test]
fn a_re_pointed_flow_keeps_every_scenarios_junction() {
    use stochcraft_model::{ConveyorShape, Junction, JunctionKind};
    let conveyor = || ElementKind::Conveyor {
        length: 4.0,
        speed: 1.0,
        accumulating: false,
        item_length: 1.5,
        gap: 0.5,
        shape: ConveyorShape::Straight,
    };
    let mut model = Model {
        name: "Belts".into(),
        elements: vec![
            Element::new(
                id("in"),
                "in",
                ElementKind::Source {
                    interarrival: Dist::Constant(1.0),
                    limit: None,
                    timed: Vec::new(),
                    idle_outside: false,
                },
            ),
            Element::new(id("a"), "a", conveyor()),
            Element::new(id("b"), "b", conveyor()),
            Element::new(id("c"), "c", conveyor()),
            Element::new(
                id("out"),
                "out",
                ElementKind::Sink {
                    scrap: None,
                    demand: None,
                    time_in_system: None,
                },
            ),
        ],
        connections: [
            ("f1", "in", "a"),
            ("f2", "a", "b"),
            ("f3", "b", "out"),
            ("f4", "c", "out"),
        ]
        .into_iter()
        .map(|(c, from, to)| Connection::new(id(c), id(from), id(to)))
        .collect(),
        ..Model::default()
    };
    model.site.junctions.insert(
        id("f2"),
        Junction {
            kind: JunctionKind::Turntable,
            transfer: 2.5,
        },
    );
    let written = text(&stochcraft_io::write_new(&model));
    // A second scenario with a junction of its own on the same flow.
    let start = written
        .find(r#"<bpsim:ElementParameters elementRef="f2">"#)
        .unwrap_or_else(|| panic!("no junction written:\n{written}"));
    let end = start
        + written[start..]
            .find("</bpsim:ElementParameters>")
            .unwrap_or_else(|| panic!("{written}"))
        + "</bpsim:ElementParameters>".len();
    let base = &written[start..end];
    let side = base
        .replace(r#"kind="turntable""#, r#"kind="side""#)
        .replace(r#"transfer="2.5""#, r#"transfer="1""#);
    assert_ne!(side, base);
    let original = written.replace(
        "</bpsim:BPSimData>",
        &format!(
            r#"<bpsim:Scenario id="side" name="Side" inherits="scenario">{side}</bpsim:Scenario>
</bpsim:BPSimData>"#
        ),
    );
    let junction = |bytes: &[u8], scenario: &str| {
        let m = read_scenario(bytes, Some(scenario))
            .unwrap_or_else(|e| panic!("{e}"))
            .model;
        (
            connection(&m, "f2").to.to_string(),
            m.site.junctions.get(&id("f2")).copied(),
        )
    };
    let turntable = Junction {
        kind: JunctionKind::Turntable,
        transfer: 2.5,
    };
    let sideways = Junction {
        kind: JunctionKind::Side,
        transfer: 1.0,
    };
    assert_eq!(
        junction(original.as_bytes(), "side"),
        ("b".into(), Some(sideways))
    );
    for opened in ["scenario", "side"] {
        let saved = edit_bytes("belts", original.as_bytes(), Some(opened), |m| {
            if let Some(c) = m.connections.iter_mut().find(|c| c.id.as_str() == "f2") {
                c.to = id("c");
            }
        });
        assert_eq!(junction(&saved, "scenario"), ("c".into(), Some(turntable)));
        assert_eq!(junction(&saved, "side"), ("c".into(), Some(sideways)));
    }
}

/// An element made another kind of BPMN element keeps its id: the open scenario's parameters
/// for it are written afresh, and every other scenario keeps what applies to any element (its
/// properties) but not what only the old kind had (a start's arrivals); its flows keep theirs.
/// An element removed outright takes its parameters, and those of its flows, from every
/// scenario (#311).
#[test]
fn a_replaced_element_keeps_what_still_applies_and_a_removed_one_nothing() {
    let original = bank_with_own_values();
    let bytes = original.as_bytes();
    let customers_in = |bytes: &[u8], scenario: &str| {
        read_scenario(bytes, Some(scenario))
            .unwrap_or_else(|e| panic!("{e}"))
            .model
            .element(&id("customers"))
            .cloned()
            .unwrap_or_else(|| panic!("no customers"))
    };
    assert!(
        customers_in(bytes, "six-cashiers")
            .property("segment")
            .is_some()
    );
    assert_eq!(way(bytes, "six-cashiers", "flow-1").1, Some(1.0));
    // The start of the process made a task, with either scenario open.
    for opened in ["scenario", "six-cashiers"] {
        let saved = edit_bytes("bank.bpmn", bytes, Some(opened), |m| {
            element(m, "customers").kind = delay_kind();
        });
        let t = text(&saved);
        // Neither scenario's arrivals stay.
        assert!(
            !t.contains(r#"mean="9""#) && !t.contains("1.3333333333333333"),
            "{opened}: the old start's arrivals stay:\n{t}"
        );
        for scenario in ["scenario", "six-cashiers"] {
            let customers = customers_in(&saved, scenario);
            assert!(
                matches!(customers.kind, ElementKind::Delay { .. }),
                "{scenario}"
            );
        }
        assert!(
            customers_in(&saved, "six-cashiers")
                .property("segment")
                .is_some(),
            "{opened}: the property is lost:\n{t}"
        );
        assert_eq!(
            way(&saved, "six-cashiers", "flow-1").1,
            Some(1.0),
            "{opened}"
        );
    }

    // Removed: nothing of it, or of its flow, is left in any scenario.
    let saved = edit_bytes("bank.bpmn", bytes, Some("scenario"), |m| {
        m.elements.retain(|e| e.id.as_str() != "customers");
        m.layout.remove(&id("customers"));
        m.connections.retain(|c| c.id.as_str() != "flow-1");
    });
    let t = text(&saved);
    for gone in ["customers", "flow-1"] {
        assert!(
            !t.contains(&format!(r#"elementRef="{gone}""#)),
            "{gone}:\n{t}"
        );
    }
}

/// A task made an exclusive gateway can still use a decision table, so another scenario that
/// names one for it keeps it; the scenario opened writes its own afresh.
#[test]
fn a_replaced_element_keeps_another_scenario_s_decision_table_if_it_can_use_one() {
    let original = text(&file("mm1.bpmn")).replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:decision" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1">
              <stochcraft:decision file="sorting.dmn" decision="chute"/>
            </bpsim:VendorExtension>"#,
    );
    assert!(
        original.contains("stochcraft:decision"),
        "the fixture changed"
    );
    let saved = edit_bytes("mm1.bpmn", original.as_bytes(), Some("two-clerks"), |m| {
        element(m, "serve").kind = ElementKind::ExclusiveGateway {
            default: None,
            routing: stochcraft_model::Routing::Standard,
        };
    });
    for scenario in ["base", "two-clerks"] {
        let back = read_scenario(&saved, Some(scenario)).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            matches!(
                back.model.element(&id("serve")).map(|e| &e.kind),
                Some(ElementKind::ExclusiveGateway { .. })
            ),
            "{scenario}"
        );
        assert!(
            back.model.decisions.contains_key(&id("serve")),
            "{scenario}: the table is lost:\n{}",
            text(&saved)
        );
    }
}

/// A task whose performers have selections of their own in the opened scenario, and to which a
/// scenario it inherits from gives a selection of its own (read past, as the performers' come
/// first), saves a changed quantity: the inherited selection, which removing here would not
/// remove, stays where it is.
#[test]
fn a_task_selection_an_inherited_scenario_sets_stays_when_a_role_s_quantity_changes() {
    let task_selection = "orResource(getResource('machine1', 1), getResource('machine2', 1))";
    let original = text(&file("job-shop.bpmn"))
        .replacen(
            r#"<bpsim:NegativeExponentialDistribution mean="0.75"/>
              </bpsim:ProcessingTime>
            </bpsim:TimeParameters>"#,
            &format!(
                r#"<bpsim:NegativeExponentialDistribution mean="0.75"/>
              </bpsim:ProcessingTime>
            </bpsim:TimeParameters>
            <bpsim:ResourceParameters>
              <bpsim:Selection>
                <bpsim:ExpressionParameter value="{task_selection}"/>
              </bpsim:Selection>
            </bpsim:ResourceParameters>"#
            ),
            1,
        )
        .replace(
            r#"<bpsim:Scenario id="busier" name="Worker 90% busy" inherits="scenario">"#,
            r#"<bpsim:Scenario id="busier" name="Worker 90% busy" inherits="scenario">
          <bpsim:ElementParameters elementRef="job1_need1">
            <bpsim:ResourceParameters>
              <bpsim:Selection>
                <bpsim:ExpressionParameter value="getResource('machine1', 1)"/>
              </bpsim:Selection>
            </bpsim:ResourceParameters>
          </bpsim:ElementParameters>
          <bpsim:ElementParameters elementRef="job1_need2">
            <bpsim:ResourceParameters>
              <bpsim:Selection>
                <bpsim:ExpressionParameter value="getResource('worker', 1)"/>
              </bpsim:Selection>
            </bpsim:ResourceParameters>
          </bpsim:ElementParameters>"#,
        );
    assert_eq!(
        original.matches(task_selection).count(),
        1,
        "the parent sets it"
    );
    assert_eq!(original.matches("elementRef=\"job1_need2\"").count(), 2);
    let child =
        read_scenario(original.as_bytes(), Some("busier")).unwrap_or_else(|e| panic!("{e}"));
    let mut m = child.model.clone();
    let ElementKind::SharedTask { needs, .. } = &mut element(&mut m, "job1").kind else {
        panic!("job1 is a task with shared resources");
    };
    assert_eq!(needs.len(), 2, "the performers' selections are read");
    let Some(stochcraft_model::Need::Resource { quantity, .. }) =
        needs.get_mut(1).and_then(|r| r.alternatives.first_mut())
    else {
        panic!("job1's second requirement is a worker");
    };
    *quantity = 2;
    let saved = child.opened.save(&m).unwrap_or_else(|e| panic!("{e}"));
    assert!(text(&saved).contains("getResource('worker', 2)"));
    assert_eq!(text(&saved).matches(task_selection).count(), 1, "kept");
    let back = read_scenario(&saved, Some("busier")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.model, m);
    // The scenario it inherits from is as it was.
    let parent = |b: &[u8]| {
        read_scenario(b, Some("scenario"))
            .unwrap_or_else(|e| panic!("{e}"))
            .model
    };
    assert_eq!(parent(&saved), parent(original.as_bytes()));
}
