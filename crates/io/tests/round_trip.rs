//! Writing a model and reading it back gives the same model; opened files save unchanged.

use stochcraft_blocks::{BlockId, Builder, Event, Rule};
use stochcraft_io::{Format, read, write_new};
use stochcraft_model::{
    BalkJoin, BalkRow, Balking, ConveyorShape, DateTime, Dist, ElementKind, Experiment,
    HealthCheck, Model, Need, OnShiftEnd, OnTakeout, Patience, PatienceUntil, PlaceWhileOut,
    Property, PropertyType, PropertyValue, QueueLimit, Routing, TimeUnit,
};

/// A model using every element kind and every distribution.
pub fn showcase() -> Model {
    let mut m = Builder::new();
    let src = m.source(
        "arrivals",
        Dist::Triangular {
            min: 1.0,
            mode: 2.0,
            max: 4.5,
        },
        Some(500),
    );
    let cut = m.buffered_server(
        "cut",
        2,
        Dist::Gamma {
            shape: 2.5,
            scale: 0.4,
        },
        6,
    );
    m.breakdown(
        cut,
        stochcraft_blocks::Breakdown {
            time_to_failure: Dist::Exponential { mean: 120.0 },
            repair: Dist::Triangular {
                min: 1.0,
                mode: 2.0,
                max: 6.0,
            },
            interruptible: true,
            hands_on_while_down: true,
        },
    );
    m.transfer(cut, Dist::Uniform { min: 0.5, max: 1.5 });
    m.setup(
        cut,
        stochcraft_blocks::Setup {
            time: Dist::Constant(5.0),
            on_change_of: Some("issues".into()),
            by_change: vec![stochcraft_blocks::Change {
                from: "0".into(),
                to: "2".into(),
                time: Dist::Uniform { min: 6.0, max: 9.0 },
            }],
        },
    );
    m.power(
        cut,
        stochcraft_blocks::Power {
            processing: 12.5,
            idle: 1.25,
            blocked: None,
            failed: Some(0.0),
            off_shift: Some(0.5),
        },
    );
    let mut previous = cut;
    m.connect(src, cut);
    let delays = [
        Dist::Constant(1.25),
        Dist::Exponential { mean: 0.75 },
        Dist::Uniform { min: 0.5, max: 1.5 },
        Dist::Normal {
            mean: 3.0,
            std_dev: 0.5,
        },
        Dist::LogNormal {
            mean: 2.0,
            std_dev: 0.3,
        },
        Dist::TruncatedNormal {
            mean: 2.0,
            std_dev: 1.0,
            min: 1.0,
            max: 1000.0,
        },
        Dist::beta(2.0, 5.0),
        Dist::Weibull {
            shape: 1.5,
            scale: 2.0,
        },
        Dist::Erlang { mean: 6.0, k: 3 },
        Dist::Poisson { mean: 4.0 },
        Dist::Binomial {
            probability: 0.3,
            trials: 10,
        },
        Dist::User {
            points: vec![(0.2, 1.0), (0.5, 4.0), (0.3, 10.0)],
            discrete: true,
        },
        Dist::User {
            points: vec![(0.0, 0.0), (0.5, 2.0), (0.5, 10.0)],
            discrete: false,
        },
    ];
    for (i, d) in delays.into_iter().enumerate() {
        let step = m.delay(&format!("step-{i}"), d);
        m.connect(previous, step);
        previous = step;
    }
    let out = m.sink("exit");
    m.connect(previous, out);
    // Every kind of property value and every type, in name order (as files are read).
    let props: [(BlockId, &str, Option<PropertyType>, PropertyValue); 9] = [
        (
            src,
            "arrived",
            Some(PropertyType::DateTime),
            PropertyValue::Text("2026-11-04T09:00:00".into()),
        ),
        (
            src,
            "issues",
            Some(PropertyType::Long),
            PropertyValue::Random(Dist::Poisson { mean: 2.0 }),
        ),
        (
            src,
            "label",
            None,
            PropertyValue::Text("Gold & <VIP> \"customer\"".into()),
        ),
        (
            src,
            "patience",
            Some(PropertyType::Duration),
            PropertyValue::Number(1.5),
        ),
        (
            src,
            "rush",
            Some(PropertyType::Boolean),
            PropertyValue::Boolean(false),
        ),
        (
            src,
            "units",
            Some(PropertyType::Long),
            PropertyValue::Number(4.0),
        ),
        (
            cut,
            "issues",
            None,
            PropertyValue::Expression("getProperty('issues') - 1".into()),
        ),
        (
            cut,
            "weight",
            Some(PropertyType::Double),
            PropertyValue::Random(Dist::Uniform { min: 1.0, max: 2.0 }),
        ),
        (
            out,
            "fixed",
            None,
            PropertyValue::Expression(
                "getProperty('issues') <= 0 and getProperty('label') != 'x'".into(),
            ),
        ),
    ];
    for (block, name, ty, value) in props {
        m.property(block, name, ty, value);
    }
    // Calendars: a faster rate on weekday mornings, and no arrivals on Sundays' night shift.
    let at = |d: u32, h: u32| DateTime::new(2016, 1, d, h, 0, 0).unwrap_or(DateTime(0));
    m.calendar(
        "mornings",
        vec![Event {
            start: at(4, 8),
            end: at(4, 12),
            rule: Rule::parse("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR;WKST=SU;COUNT=30").ok(),
        }],
    );
    m.calendar(
        "once",
        vec![Event {
            start: at(5, 22),
            end: at(6, 3),
            rule: None,
        }],
    );
    m.timed_arrivals(
        src,
        vec![
            ("mornings", Dist::Exponential { mean: 0.25 }),
            ("once", Dist::Constant(2.0)),
        ],
        false,
    );
    m.availability(cut, true, &[("once", false)]);
    let mut model = m.build(Experiment {
        time_unit: TimeUnit::Hours,
        length_unit: stochcraft_model::LengthUnit::Metres,
        layout_scale: 1.0,
        warmup: 2.5,
        duration: 40.0,
        replications: 7,
        seed: u64::MAX - 3,
        stop: None,
        start: Some(at(4, 6)),
        result_frequency: Some(1_800.0),
        sequential: None,
        observed: Vec::new(),
        confidence: 0.95,
        headline: None,
        sampling: stochcraft_model::DrawMethod::Fast,
    });
    model.name = "Showcase & <friends>".into();
    model
}

/// The model with every element drawn where a new file places it.
fn laid_out(mut m: Model) -> Model {
    m.layout = m.placed();
    m
}

#[test]
fn written_models_read_back_identically() {
    let model = showcase();
    let bytes = write_new(&model);
    let loaded = read(&bytes);
    assert!(loaded.is_ok(), "{loaded:?}");
    let Ok(loaded) = loaded else { return };
    assert_eq!(loaded.opened.format, Format::Bpmn);
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model.clone()));
    assert!(model.validate().is_empty());
}

#[test]
fn added_ids_never_collide_with_model_ids() {
    let mut m = Builder::new();
    // Names that are also the ids StochCraft adds to the file.
    let src = m.source("definitions", Dist::Constant(1.0), None);
    let srv = m.server("process", 1, Dist::Constant(0.5));
    let out = m.sink("scenario");
    m.connect(src, srv);
    m.connect(srv, out);
    let model = m.build(Experiment::default());
    let text = String::from_utf8(write_new(&model)).unwrap_or_default();
    let mut ids: Vec<&str> = text
        .split(" id=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "duplicate ids in:\n{text}");
    assert_eq!(
        read(text.as_bytes()).map(|l| l.model).ok(),
        Some(laid_out(model))
    );
}

#[test]
fn opened_files_save_unchanged_and_with_edits() {
    let bytes = write_new(&showcase());
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));
    let mut edited = loaded.model.clone();
    edited.experiment.replications += 1;
    edited.experiment.warmup = 0.0;
    if let Some(e) = edited.elements.pop() {
        edited.layout.remove(&e.id);
    }
    edited.connections.pop();
    let saved = loaded.opened.save(&edited);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(edited)));
}

#[test]
fn property_edits_save_into_the_opened_file() {
    let bytes = write_new(&showcase());
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    let mut edited = loaded.model.clone();
    let props = &mut edited.elements[0].properties;
    // Change a value and a type, remove one, add one (kept in name order, as files read).
    if let Some(p) = props.iter_mut().find(|p| p.name == "units") {
        p.value = PropertyValue::Expression("2 * 3".into());
        p.ty = Some(PropertyType::Double);
    }
    props.retain(|p| p.name != "rush");
    props.push(Property {
        name: "zone".into(),
        ty: None,
        value: PropertyValue::Text("Nord".into()),
    });
    // And a property on an element that had none.
    edited.elements[2].properties.push(Property {
        name: "checked".into(),
        ty: Some(PropertyType::Boolean),
        value: PropertyValue::Boolean(true),
    });
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited));
    // Only the changed parameters differ: the other properties' text is untouched.
    let text = String::from_utf8_lossy(&saved);
    assert!(text.contains("name=\"issues\" type=\"long\""), "{text}");
    assert!(!text.contains("name=\"rush\""));
}

/// A model with every kind of routing: a probability split, a fork and join, and conditions
/// with a default.
fn routed() -> Model {
    let mut m = Builder::new();
    let src = m.source("arrivals", Dist::Exponential { mean: 2.0 }, None);
    m.property(
        src,
        "issues",
        Some(PropertyType::Long),
        PropertyValue::Random(Dist::Poisson { mean: 2.0 }),
    );
    let check = m.exclusive("check");
    let scrap = m.sink("scrap");
    let split = m.parallel("split");
    let left = m.delay("left", Dist::Constant(1.0));
    let right = m.delay("right", Dist::Constant(2.0));
    let join = m.parallel("join");
    let triage = m.exclusive("triage");
    let repair = m.delay("repair", Dist::Constant(1.0));
    let out = m.sink("exit");
    m.connect(src, check);
    m.route(check, split, Some(0.9), None);
    m.route(check, scrap, Some(0.1), None);
    m.connect(split, left);
    m.connect(split, right);
    m.connect(left, join);
    m.connect(right, join);
    m.connect(join, triage);
    m.route(triage, repair, None, Some("getProperty('issues') > 0"));
    m.route(triage, out, None, None);
    m.default_route(triage, out);
    m.connect(repair, out);
    m.build(Experiment::default())
}

#[test]
fn gateways_and_routing_write_read_and_save() {
    let model = routed();
    assert!(model.validate().is_empty(), "{:#?}", model.validate());
    let bytes = write_new(&model);
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // Change a probability, a condition and the default; remove a probability.
    let mut edited = loaded.model.clone();
    let at = |m: &Model, from: &str, to: &str| {
        m.connections
            .iter()
            .position(|c| c.from.as_str() == from && c.to.as_str() == to)
    };
    let (Some(to_split), Some(to_scrap), Some(to_repair)) = (
        at(&edited, "check", "split"),
        at(&edited, "check", "scrap"),
        at(&edited, "triage", "repair"),
    ) else {
        unreachable!()
    };
    edited.connections[to_split].probability = Some(0.75);
    edited.connections[to_scrap].probability = None;
    edited.connections[to_repair].condition = Some("getProperty('issues') >= 2".into());
    let repair_flow = edited.connections[to_repair].id.clone();
    if let Some(e) = edited
        .elements
        .iter_mut()
        .find(|e| e.id.as_str() == "triage")
    {
        e.kind = ElementKind::ExclusiveGateway {
            default: Some(repair_flow),
            routing: Routing::Standard,
        };
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited));
}

/// Batches, splits and an assembly's bill of materials are written as StochCraft's vendor
/// extensions on plain BPMN tasks and flows, read back as they were, and saved in place when
/// they change.
#[test]
fn batches_and_assemblies_write_read_and_save() {
    let mut m = Builder::new();
    let parts = m.source("parts", Dist::Constant(1.0), None);
    let frames = m.source("frames", Dist::Constant(2.0), None);
    let assemble = m.parallel("assemble");
    let pack = m.batch("pack", 4);
    let ship = m.delay("ship", Dist::Constant(3.0));
    let unpack = m.unbatch("unpack");
    let out = m.sink("out");
    m.connect(parts, assemble);
    m.connect(frames, assemble);
    m.quantity(parts, assemble, 2);
    m.connect(assemble, pack);
    m.connect(pack, ship);
    m.connect(ship, unpack);
    m.connect(unpack, out);
    let model = m.build(Experiment::default());
    assert!(model.validate().is_empty(), "{:#?}", model.validate());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("stochcraft:batchSize") && text.contains("stochcraft:quantity"));
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // A bigger batch, the split becomes a delay, the delay a batch, and the quantity goes.
    let mut edited = loaded.model.clone();
    for e in &mut edited.elements {
        match e.id.as_str() {
            "pack" => e.kind = ElementKind::Batch { size: 6 },
            "unpack" => {
                e.kind = ElementKind::Delay {
                    processing_by: None,
                    duration: Dist::Constant(1.0),
                }
            }
            "ship" => e.kind = ElementKind::Batch { size: 2 },
            _ => {}
        }
    }
    for c in &mut edited.connections {
        c.quantity = None;
    }
    let saved = loaded.opened.save(&edited);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(edited)));
}

/// Two presses behind a shortest-queue gateway, each with a minimum time in its buffer:
/// written, read and saved back unchanged; switching the gateway to standard routing and the
/// transfers to ones that hold the sender, in place, drops their extensions and reads back;
/// switching back reads back as the first model.
#[test]
fn shortest_queue_routing_and_minimum_stays_write_read_and_save() {
    let mut m = Builder::new();
    let src = m.source("arrive", Dist::Exponential { mean: 60.0 }, None);
    let handle = m.server("handle", 1, Dist::Constant(25.0));
    let pick = m.shortest_queue("pick");
    let p1 = m.buffered_server("press1", 1, Dist::Constant(175.0), 3);
    let p2 = m.buffered_server("press2", 1, Dist::Constant(176.0), 3);
    let out = m.sink("done");
    m.min_stay(p1, Dist::Constant(32.0));
    m.min_stay(p2, Dist::Constant(32.0));
    m.breakdown(
        p1,
        stochcraft_blocks::Breakdown {
            time_to_failure: Dist::Exponential { mean: 525.0 },
            repair: Dist::Exponential { mean: 73.0 },
            interruptible: true,
            hands_on_while_down: false,
        },
    );
    m.connect(src, handle);
    m.connect(handle, pick);
    m.connect(pick, p1);
    m.connect(pick, p2);
    m.connect(p1, out);
    m.connect(p2, out);
    let model = m.build(Experiment::default());
    assert!(model.validate().is_empty(), "{:#?}", model.validate());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(
        text.contains(r#"stochcraft:value="shortestQueue""#),
        "{text}"
    );
    assert_eq!(text.matches(r#"holdsSender="false""#).count(), 2, "{text}");
    assert!(text.contains(r#"handsOnWhileDown="false""#), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    let mut edited = loaded.model.clone();
    for e in &mut edited.elements {
        match &mut e.kind {
            ElementKind::ExclusiveGateway { routing, .. } => *routing = Routing::Standard,
            ElementKind::Server {
                transfer: Some(t), ..
            } => t.holds_sender = true,
            _ => {}
        }
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let after = String::from_utf8_lossy(&saved).into_owned();
    assert!(!after.contains("shortestQueue"), "{after}");
    assert!(!after.contains("holdsSender"), "{after}");
    let Ok(back) = read(&saved) else {
        unreachable!()
    };
    assert_eq!(back.model, edited);
    // Back again: the same model (an extension rewritten in place is written on one line).
    let again = back.opened.save(&loaded.model);
    let back = again.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(loaded.model)));
}

/// A model whose pools BPMN with BPSim alone could not tell apart from tasks' own resources:
/// one pool no task uses, and one that a single task with priority 0 needs one unit of.
fn lone_pools() -> Model {
    let mut m = Builder::new();
    let src = m.source("arrivals", Dist::Exponential { mean: 2.0 }, None);
    m.pool("agents", 2, &[]);
    m.pool("spare", 3, &[]);
    let phone = m.shared_task(
        "phone",
        Dist::Exponential { mean: 1.5 },
        vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked("agents"),
            quantity: 1,
        }],
        0.0,
    );
    let out = m.sink("exit");
    m.connect(src, phone);
    m.connect(phone, out);
    m.build(Experiment::default())
}

#[test]
fn pools_one_task_or_none_uses_read_back_as_pools() {
    let model = lone_pools();
    let bytes = write_new(&model);
    let loaded = read(&bytes);
    assert!(loaded.is_ok(), "{loaded:?}");
    let Ok(loaded) = loaded else { return };
    assert_eq!(loaded.model, laid_out(model));
}

#[test]
fn files_without_the_pool_marker_keep_pools_with_a_role_or_a_priority() {
    let mut m = Builder::new();
    let src = m.source("arrivals", Dist::Exponential { mean: 2.0 }, None);
    m.pool("agents", 2, &["agent"]);
    m.pool("clerks", 1, &[]);
    m.pool("spare", 3, &["spare"]);
    let phone = m.shared_task(
        "phone",
        Dist::Exponential { mean: 1.5 },
        vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked("agents"),
            quantity: 1,
        }],
        0.0,
    );
    let desk = m.shared_task(
        "desk",
        Dist::Exponential { mean: 1.0 },
        vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked("clerks"),
            quantity: 1,
        }],
        2.0,
    );
    let out = m.sink("exit");
    m.connect(src, phone);
    m.connect(phone, desk);
    m.connect(desk, out);
    let model = m.build(Experiment::default());
    let written = String::from_utf8(write_new(&model)).unwrap_or_default();
    // The file as an older StochCraft wrote it: no pool markers.
    let old = without_extension(&written, "stochcraft:pool");
    assert!(!old.contains("stochcraft:pool"));
    let loaded = read(old.as_bytes());
    assert!(loaded.is_ok(), "{loaded:?}");
    let Ok(loaded) = loaded else { return };
    assert_eq!(loaded.model, laid_out(model));
}

/// `xml` without the `<bpsim:VendorExtension …/>` elements whose name is `name`.
fn without_extension(xml: &str, name: &str) -> String {
    let needle = format!("name=\"{name}\"");
    let mut out = String::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&needle) {
        let start = rest[..at].rfind('<').unwrap_or(at);
        let end = rest[at..].find("/>").map_or(rest.len(), |e| at + e + 2);
        out.push_str(&rest[..start]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A need by roles tries pools in model order, so the pools must read back in the order they
/// were written, not in id order.
#[test]
fn pools_read_back_in_model_order() {
    let mut m = Builder::new();
    let src = m.source("arrivals", Dist::Exponential { mean: 2.0 }, None);
    m.pool("zeta", 1, &["agent"]);
    m.pool("alpha", 2, &["agent"]);
    let phone = m.shared_task(
        "phone",
        Dist::Exponential { mean: 1.5 },
        vec![Need::Roles {
            roles: vec!["agent".into()],
            quantity: 1,
        }],
        0.0,
    );
    let out = m.sink("exit");
    m.connect(src, phone);
    m.connect(phone, out);
    let model = m.build(Experiment::default());
    let loaded = read(&write_new(&model));
    assert!(loaded.is_ok(), "{loaded:?}");
    let Ok(loaded) = loaded else { return };
    let ids = |m: &Model| {
        m.resources
            .iter()
            .map(|r| r.id.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&loaded.model), ["zeta", "alpha"]);
    assert_eq!(loaded.model, laid_out(model));
}

/// An XPDL file's resource participants read as pools in the order it declares them.
#[test]
fn xpdl_pools_read_in_declaration_order() {
    let xpdl = r#"<?xml version="1.0" encoding="UTF-8"?>
<Package xmlns="http://www.wfmc.org/2009/XPDL2.2" xmlns:b1="http://www.bpsim.org/schemas/1.0" Id="pkg" Name="Pools">
  <Participants>
    <Participant Id="zeta" Name="Zeta"><ParticipantType Type="RESOURCE"/></Participant>
    <Participant Id="alpha" Name="Alpha"><ParticipantType Type="RESOURCE"/></Participant>
  </Participants>
  <WorkflowProcesses>
    <WorkflowProcess Id="wp">
      <Activities>
        <Activity Id="in"><Event><StartEvent Trigger="None"/></Event></Activity>
        <Activity Id="out"><Event><EndEvent Result="None"/></Event></Activity>
      </Activities>
      <Transitions><Transition Id="t1" From="in" To="out"/></Transitions>
    </WorkflowProcess>
  </WorkflowProcesses>
  <b1:BPSimData>
    <b1:Scenario id="s">
      <b1:ElementParameters elementRef="zeta">
        <b1:ResourceParameters><b1:Role><b1:StringParameter value="agent"/></b1:Role></b1:ResourceParameters>
      </b1:ElementParameters>
      <b1:ElementParameters elementRef="alpha">
        <b1:ResourceParameters><b1:Role><b1:StringParameter value="agent"/></b1:Role></b1:ResourceParameters>
      </b1:ElementParameters>
    </b1:Scenario>
  </b1:BPSimData>
</Package>"#;
    let loaded = read(xpdl.as_bytes());
    assert!(loaded.is_ok(), "{loaded:?}");
    let Ok(loaded) = loaded else { return };
    assert_eq!(loaded.opened.format, Format::Xpdl);
    let ids: Vec<String> = loaded
        .model
        .resources
        .iter()
        .map(|r| r.id.to_string())
        .collect();
    assert_eq!(ids, ["zeta", "alpha"]);
}

#[test]
fn a_mix_is_written_as_text_data_points_and_read_back() {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 1.0 }, None);
    m.property(
        src,
        "type",
        Some(PropertyType::String),
        PropertyValue::Choice(vec![
            (0.5, "A".into()),
            (0.3, "B".into()),
            (0.2, "C".into()),
        ]),
    );
    let out = m.sink("out");
    m.connect(src, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    // BPSim's own form: a discrete user distribution of string parameters (BPSim 2.0, 6.3.5.13).
    let squeezed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        squeezed.contains(r#"<bpsim:UserDistributionDataPoint probability="0.3"> <bpsim:StringParameter value="B"/>"#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // Changed in the opened file, it saves in place and reads back.
    let mut edited = loaded.model.clone();
    edited.elements[0].properties[0].value =
        PropertyValue::Choice(vec![(1.0, "A".into()), (1.0, "D".into())]);
    let saved = loaded.opened.save(&edited);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(edited)));
}

#[test]
fn a_setup_before_every_job_is_bpsims_setuptime() {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let machine = m.server("machine", 1, Dist::Constant(3.0));
    m.setup(
        machine,
        stochcraft_blocks::Setup::every_job(Dist::Uniform { min: 1.0, max: 2.0 }),
    );
    let out = m.sink("out");
    m.connect(src, machine);
    m.connect(machine, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<bpsim:SetUpTime>"), "{text}");
    assert!(!text.contains("stochcraft:changeover"), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // Made a changeover in the opened file: SetUpTime goes, the extension comes.
    let mut edited = loaded.model.clone();
    if let ElementKind::Server { setup, .. } = &mut edited.elements[1].kind {
        *setup = Some(stochcraft_blocks::Setup {
            time: Dist::Constant(4.0),
            on_change_of: Some("type".into()),
            by_change: Vec::new(),
        });
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let text = String::from_utf8_lossy(&saved);
    assert!(!text.contains("SetUpTime"), "{text}");
    assert!(
        text.contains(r#"<stochcraft:changeover property="type">"#),
        "{text}"
    );
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited));
}

/// A planned run time per item is StochCraft's vendor extension: written, read back, changed
/// and removed in place.
#[test]
fn a_planned_run_time_is_written_saved_and_removed() {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let machine = m.server("machine", 1, Dist::Constant(3.0));
    m.planned_run_time(machine, Dist::Constant(2.5));
    let out = m.sink("out");
    m.connect(src, machine);
    m.connect(machine, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<stochcraft:plannedRunTime>"), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    let mut edited = loaded.model.clone();
    if let ElementKind::Server {
        planned_run_time, ..
    } = &mut edited.elements[1].kind
    {
        *planned_run_time = Some(Dist::Constant(2.0));
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    if let ElementKind::Server {
        planned_run_time, ..
    } = &mut edited.elements[1].kind
    {
        *planned_run_time = None;
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let removed = again.opened.save(&edited);
    let Ok(removed) = removed else { unreachable!() };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("plannedRunTime"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// A patience, until the service starts or is done, and the way for entities that give up are
/// StochCraft's vendor extensions: written, read back, changed and removed in place.
#[test]
fn a_patience_and_an_abandoned_way_are_written_saved_and_removed() {
    let mut m = Builder::new();
    let src = m.source("calls", Dist::Exponential { mean: 5.0 }, None);
    let desk = m.server("desk", 1, Dist::Exponential { mean: 4.0 });
    m.patience(
        desk,
        Patience {
            time: Dist::Exponential { mean: 10.0 },
            until: PatienceUntil::Start,
        },
    );
    let retry = m.delay("retry", Dist::Constant(30.0));
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    m.abandoned(desk, retry);
    m.connect(retry, desk);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<stochcraft:patience>"), "{text}");
    assert!(text.contains(r#"name="stochcraft:abandoned""#), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // Until done, a different time, and the retry no longer the way for those who give up.
    let mut edited = loaded.model.clone();
    if let ElementKind::Server { patience, .. } = &mut edited.elements[1].kind {
        *patience = Some(Patience {
            time: Dist::Constant(5.0),
            until: PatienceUntil::Done,
        });
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert!(String::from_utf8_lossy(&saved).contains(r#"until="done""#));
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    if let ElementKind::Server { patience, .. } = &mut edited.elements[1].kind {
        *patience = None;
    }
    for c in &mut edited.connections {
        c.abandoned = false;
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let removed = again.opened.save(&edited);
    let Ok(removed) = removed else { unreachable!() };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:patience"), "{text}");
    assert!(!text.contains("stochcraft:abandoned"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// Balking and the way for entities that balk are StochCraft's vendor extensions: written, read
/// back, changed and removed in place, removal giving back the original bytes.
#[test]
fn balking_and_a_balked_way_are_written_saved_and_removed() {
    let mut m = Builder::new();
    let src = m.source("calls", Dist::Exponential { mean: 5.0 }, None);
    let desk = m.server("desk", 1, Dist::Exponential { mean: 4.0 });
    let elsewhere = m.delay("elsewhere", Dist::Constant(30.0));
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    m.connect(elsewhere, out);
    let plain = m.build(Experiment::default());
    let original = write_new(&plain);
    let Ok(loaded) = read(&original) else {
        unreachable!()
    };

    // A table, and a new connection to the delay marked balked.
    let mut edited = loaded.model.clone();
    if let ElementKind::Server { balking, .. } = &mut edited.elements[1].kind {
        *balking = Some(Balking {
            join: BalkJoin::Table(vec![
                BalkRow {
                    waiting: 0,
                    probability: 1.0,
                },
                BalkRow {
                    waiting: 3,
                    probability: 0.25,
                },
            ]),
            counts_in_service: false,
        });
    }
    let mut way = edited.connections[0].clone();
    way.id = stochcraft_model::ElementId::unchecked("balked-way");
    way.from = edited.elements[1].id.clone();
    way.to = edited.elements[2].id.clone();
    way.balked = true;
    edited.connections.push(way);
    let saved = loaded.opened.save(&edited);
    let Ok(saved) = saved else { unreachable!() };
    let text = String::from_utf8_lossy(&saved);
    assert!(text.contains("<stochcraft:balking>"), "{text}");
    assert!(
        text.contains(r#"<stochcraft:join waiting="3" probability="0.25"/>"#),
        "{text}"
    );
    assert!(text.contains(r#"name="stochcraft:balked""#), "{text}");
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    assert_eq!(again.model, edited);

    // Changed to 1/(n + 1) counting those in service: only its attributes change.
    let mut reciprocal = edited.clone();
    if let ElementKind::Server { balking, .. } = &mut reciprocal.elements[1].kind {
        *balking = Some(Balking {
            join: BalkJoin::Reciprocal,
            counts_in_service: true,
        });
    }
    let Ok(changed) = again.opened.save(&reciprocal) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&changed);
    assert!(text.contains(r#"countsInService="true""#), "{text}");
    assert!(text.contains(r#"rule="reciprocal""#), "{text}");
    assert!(!text.contains("stochcraft:join"), "{text}");
    let Ok(third) = read(&changed) else {
        unreachable!()
    };
    assert_eq!(third.model, reciprocal);

    // Removed again (balking, the mark and the new connection): the original bytes.
    let Ok(removed) = third.opened.save(&loaded.model) else {
        unreachable!()
    };
    assert_eq!(
        String::from_utf8_lossy(&removed),
        String::from_utf8_lossy(&original)
    );
}

/// Balking with bad rows, an unknown rule, or on a task with no resource, is read with notes.
#[test]
fn bad_or_misplaced_balking_is_noted() {
    let mut m = Builder::new();
    let src = m.source("calls", Dist::Exponential { mean: 5.0 }, None);
    let desk = m.server("desk", 1, Dist::Exponential { mean: 4.0 });
    m.balking(
        desk,
        Balking {
            join: BalkJoin::Table(vec![
                BalkRow {
                    waiting: 1,
                    probability: 0.5,
                },
                BalkRow {
                    waiting: 4,
                    probability: 0.0,
                },
            ]),
            counts_in_service: false,
        },
    );
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    let text = String::from_utf8_lossy(&write_new(&m.build(Experiment::default())))
        .replace(r#"waiting="4""#, r#"waiting="many""#);
    let Ok(loaded) = read(text.as_bytes()) else {
        unreachable!()
    };
    assert!(
        loaded.notes.iter().any(|n| n.message.contains("left out")),
        "{:?}",
        loaded.notes
    );
    assert!(matches!(
        &loaded.model.elements[1].kind,
        ElementKind::Server {
            balking: Some(Balking {
                join: BalkJoin::Table(rows),
                ..
            }),
            ..
        } if rows.len() == 1
    ));
    let text = text.replace(
        "<stochcraft:balking>",
        r#"<stochcraft:balking rule="sometimes">"#,
    );
    let Ok(loaded) = read(text.as_bytes()) else {
        unreachable!()
    };
    assert!(
        loaded
            .notes
            .iter()
            .any(|n| n.message.contains("table or reciprocal")),
        "{:?}",
        loaded.notes
    );
    // On the end event, which has no resource.
    let moved = text.replace(r#"elementRef="desk""#, r#"elementRef="out""#);
    let Ok(loaded) = read(moved.as_bytes()) else {
        unreachable!()
    };
    assert!(
        loaded.notes.iter().any(|n| n
            .message
            .contains("balking (stochcraft:balking) applies only")),
        "{:?}",
        loaded.notes
    );
}

/// A patience with an unknown `until`, or on a task with no resource, is read with a note.
#[test]
fn a_misplaced_or_unknown_patience_is_noted() {
    let mut m = Builder::new();
    let src = m.source("calls", Dist::Exponential { mean: 5.0 }, None);
    let desk = m.server("desk", 1, Dist::Exponential { mean: 4.0 });
    m.patience(
        desk,
        Patience {
            time: Dist::Constant(3.0),
            until: PatienceUntil::Done,
        },
    );
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    let text = String::from_utf8_lossy(&write_new(&m.build(Experiment::default())))
        .replace(r#"until="done""#, r#"until="later""#);
    let Ok(loaded) = read(text.as_bytes()) else {
        unreachable!()
    };
    assert!(
        loaded
            .notes
            .iter()
            .any(|n| n.message.contains("start or done")),
        "{:?}",
        loaded.notes
    );
    assert!(matches!(
        &loaded.model.elements[1].kind,
        ElementKind::Server {
            patience: Some(Patience {
                until: PatienceUntil::Start,
                ..
            }),
            ..
        }
    ));
}

/// A health check is StochCraft's vendor extension: written, read back, changed (resuming, a
/// floor, no limit) and removed in place.
#[test]
fn a_health_check_is_written_saved_and_removed() {
    let mut m = Builder::new();
    let src = m.source("requests", Dist::Exponential { mean: 1.0 }, None);
    let pool = m.server("pool", 10, Dist::Exponential { mean: 8.0 });
    let out = m.sink("out");
    m.connect(src, pool);
    m.connect(pool, out);
    m.health_check(
        pool,
        HealthCheck {
            interval: Dist::Exponential { mean: 5.0 },
            limit: 2.0,
            restart: Dist::Constant(60.0),
            keep: None,
            on_takeout: OnTakeout::Retry,
            place_while_out: PlaceWhileOut::Reserved,
        },
    );
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<stochcraft:healthCheck limit="2">"#),
        "{text}"
    );
    assert!(text.contains("<stochcraft:restart>"), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    let mut edited = loaded.model.clone();
    if let ElementKind::Server { health_check, .. } = &mut edited.elements[1].kind {
        *health_check = Some(HealthCheck {
            interval: Dist::Constant(10.0),
            limit: f64::INFINITY,
            restart: Dist::Exponential { mean: 30.0 },
            keep: Some(7),
            on_takeout: OnTakeout::Resume,
            place_while_out: PlaceWhileOut::Open,
        });
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"limit="INF""#)
            && text.contains(r#"keep="7""#)
            && text.contains(r#"onTakeout="resume""#)
            && text.contains(r#"placeWhileOut="open""#),
        "{text}"
    );
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // Only the place of a unit out changes, back to the default: saved in place, and left out.
    if let ElementKind::Server {
        health_check: Some(h),
        ..
    } = &mut edited.elements[1].kind
    {
        h.place_while_out = PlaceWhileOut::Reserved;
    }
    let Ok(reloaded) = read(&saved) else {
        unreachable!()
    };
    let Ok(reserved) = reloaded.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&reserved);
    assert!(!text.contains("placeWhileOut"), "{text}");
    assert!(text.contains(r#"onTakeout="resume""#), "{text}");
    assert_eq!(read(&reserved).map(|l| l.model).ok(), Some(edited.clone()));

    if let ElementKind::Server { health_check, .. } = &mut edited.elements[1].kind {
        *health_check = None;
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let removed = again.opened.save(&edited);
    let Ok(removed) = removed else { unreachable!() };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:healthCheck"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// A health check with an unknown onTakeout or placeWhileOut or a bad limit, or on a task with no
/// resource, is read with a note.
#[test]
fn a_misplaced_or_bad_health_check_is_noted() {
    let mut m = Builder::new();
    let src = m.source("requests", Dist::Exponential { mean: 1.0 }, None);
    let pool = m.server("pool", 2, Dist::Exponential { mean: 1.5 });
    let out = m.sink("out");
    m.connect(src, pool);
    m.connect(pool, out);
    m.health_check(
        pool,
        HealthCheck {
            interval: Dist::Constant(3.0),
            limit: 1.0,
            restart: Dist::Constant(9.0),
            keep: None,
            on_takeout: OnTakeout::Resume,
            place_while_out: PlaceWhileOut::Open,
        },
    );
    let text = String::from_utf8_lossy(&write_new(&m.build(Experiment::default()))).into_owned();
    let notes = |text: &str| {
        read(text.as_bytes())
            .map(|l| (l.notes, l.model))
            .unwrap_or_else(|_| unreachable!())
    };
    let (n, model) = notes(&text.replace(r#"onTakeout="resume""#, r#"onTakeout="later""#));
    assert!(
        n.iter().any(|n| n.message.contains("retry or resume")),
        "{n:?}"
    );
    assert!(matches!(
        &model.elements[1].kind,
        ElementKind::Server {
            health_check: Some(HealthCheck {
                on_takeout: OnTakeout::Retry,
                ..
            }),
            ..
        }
    ));
    let (n, model) = notes(&text.replace(r#"placeWhileOut="open""#, r#"placeWhileOut="shut""#));
    assert!(
        n.iter().any(|n| n.message.contains("reserved or open")),
        "{n:?}"
    );
    assert!(matches!(
        &model.elements[1].kind,
        ElementKind::Server {
            health_check: Some(HealthCheck {
                place_while_out: PlaceWhileOut::Reserved,
                ..
            }),
            ..
        }
    ));
    let (n, model) = notes(&text.replace(r#"limit="1""#, r#"limit="-1""#));
    assert!(
        n.iter().any(|n| n.message.contains("limit of 0 or more")),
        "{n:?}"
    );
    assert!(matches!(
        &model.elements[1].kind,
        ElementKind::Server {
            health_check: None,
            ..
        }
    ));
    // On the end event, which has no resource.
    let moved = text.replace(r#"elementRef="pool""#, r#"elementRef="out""#);
    let (n, _) = notes(&moved);
    assert!(
        n.iter().any(|n| n
            .message
            .contains("health check (stochcraft:healthCheck) applies only")),
        "{n:?}"
    );
}

/// A scrap sink, with the server it counts against, and a rework connection are StochCraft's
/// vendor extensions: written, read back, changed and removed in place.
#[test]
fn scrap_and_rework_are_written_saved_and_removed() {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let machine = m.server("machine", 1, Dist::Constant(3.0));
    let check = m.exclusive("check");
    let good = m.sink("good");
    let scrap = m.sink("scrap");
    m.connect(src, machine);
    m.connect(machine, check);
    m.route(check, good, Some(0.8), None);
    m.route(check, scrap, Some(0.1), None);
    m.route(check, machine, Some(0.1), None);
    m.scrap(scrap, Some(machine));
    m.rework(check, machine);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<stochcraft:scrap chargedTo="machine"/>"#),
        "{text}"
    );
    assert!(text.contains(r#"name="stochcraft:rework""#), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // No longer charged to the machine, and the loop no longer rework.
    let mut edited = loaded.model.clone();
    for e in &mut edited.elements {
        if let ElementKind::Sink { scrap: Some(s), .. } = &mut e.kind {
            s.charged_to = None;
        }
    }
    for c in &mut edited.connections {
        c.rework = false;
    }
    let saved = loaded.opened.save(&edited);
    let Ok(saved) = saved else { unreachable!() };
    let text = String::from_utf8_lossy(&saved);
    assert!(!text.contains("chargedTo"), "{text}");
    assert!(!text.contains("stochcraft:rework"), "{text}");
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // Not scrap any more.
    for e in &mut edited.elements {
        if let ElementKind::Sink { scrap, .. } = &mut e.kind {
            *scrap = None;
        }
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:scrap"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// Beta(3, 5) on [1, 4].
fn ranged_beta() -> Dist {
    Dist::Beta {
        shape: 3.0,
        scale: 5.0,
        min: 1.0,
        max: 4.0,
    }
}

/// A beta on a range is StochCraft's `stochcraft:BetaDistribution` wherever a BPSim value goes
/// (a time between arrivals, a service, a delay, a repair time inside a vendor extension, a
/// property's random value), and BPSim's own on [0, 1] is written as before; both read back,
/// and a saved edit turns one into the other in place.
#[test]
fn a_beta_on_a_range_is_written_read_back_and_saved() {
    let mut m = Builder::new();
    let src = m.source("arrivals", ranged_beta(), Some(100));
    let desk = m.server("desk", 2, ranged_beta());
    m.breakdown(
        desk,
        stochcraft_blocks::Breakdown {
            time_to_failure: Dist::Exponential { mean: 120.0 },
            repair: ranged_beta(),
            interruptible: true,
            hands_on_while_down: true,
        },
    );
    m.property(
        src,
        "score",
        Some(PropertyType::Double),
        PropertyValue::Random(Dist::Beta {
            shape: 2.0,
            scale: 2.0,
            min: -1.0,
            max: 2.0,
        }),
    );
    let wait = m.delay("wait", Dist::beta(2.0, 5.0));
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, wait);
    m.connect(wait, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    let ranged = r#"shape="3" scale="5" min="1" max="4"/>"#;
    assert_eq!(
        text.matches(&format!("<stochcraft:BetaDistribution xmlns:stochcraft=\"https://helenkwok.github.io/StochCraft/bpsim/1\" {ranged}")).count(),
        3,
        "{text}"
    );
    assert!(
        text.contains(r#"shape="2" scale="2" min="-1" max="2"/>"#),
        "{text}"
    );
    assert!(
        text.contains(r#"<bpsim:BetaDistribution shape="2" scale="5"/>"#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    // The delay's beta on [0, 1] becomes one on [1, 4], and back.
    let mut edited = loaded.model.clone();
    let set_wait = |m: &mut Model, d: Dist| {
        for e in &mut m.elements {
            if let ElementKind::Delay { duration, .. } = &mut e.kind
                && e.id.as_str() == "wait"
            {
                *duration = d.clone();
            }
        }
    };
    set_wait(&mut edited, ranged_beta());
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    set_wait(&mut edited, Dist::beta(2.0, 5.0));
    let Ok(back) = again.opened.save(&edited) else {
        unreachable!()
    };
    assert_eq!(read(&back).map(|l| l.model).ok(), Some(edited));
}

/// A customer demand per shift of a calendar is StochCraft's vendor extension: written, read
/// back, changed and removed in place.
#[test]
fn a_demand_is_written_saved_and_removed() {
    let mut m = Builder::new();
    m.calendar(
        "day-shift",
        vec![stochcraft_blocks::Event {
            start: stochcraft_model::DateTime::new(2016, 1, 1, 8, 0, 0)
                .unwrap_or(stochcraft_model::DateTime(0)),
            end: stochcraft_model::DateTime::new(2016, 1, 1, 16, 0, 0)
                .unwrap_or(stochcraft_model::DateTime(0)),
            rule: stochcraft_blocks::Rule::parse("FREQ=DAILY").ok(),
        }],
    );
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let out = m.sink("out");
    m.demand(
        out,
        stochcraft_blocks::Demand {
            quantity: 48.0,
            per: stochcraft_blocks::DemandPer::Shift,
            calendar: Some(stochcraft_model::ElementId::unchecked("day-shift")),
        },
    );
    m.connect(src, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<stochcraft:demand quantity="48" per="shift" calendar="day-shift"/>"#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    let mut edited = loaded.model.clone();
    for e in &mut edited.elements {
        if let ElementKind::Sink {
            demand: Some(d), ..
        } = &mut e.kind
        {
            d.per = stochcraft_blocks::DemandPer::Week;
            d.calendar = None;
        }
    }
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    for e in &mut edited.elements {
        if let ElementKind::Sink { demand, .. } = &mut e.kind {
            *demand = None;
        }
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:demand"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// Time in system by percentile is StochCraft's vendor extension: a target time and a calendar
/// of working time, written, read back, changed and removed in place. A target written as a
/// BPSim duration reads in the scenario's time unit; one that is not above 0 is left out with
/// a note.
#[test]
fn a_time_in_system_is_written_saved_and_removed() {
    let mut m = Builder::new();
    m.calendar(
        "weekdays",
        vec![stochcraft_blocks::Event {
            start: stochcraft_model::DateTime::new(2016, 1, 4, 0, 0, 0)
                .unwrap_or(stochcraft_model::DateTime(0)),
            end: stochcraft_model::DateTime::new(2016, 1, 9, 0, 0, 0)
                .unwrap_or(stochcraft_model::DateTime(0)),
            rule: stochcraft_blocks::Rule::parse("FREQ=WEEKLY").ok(),
        }],
    );
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let out = m.sink("out");
    m.time_in_system(
        out,
        stochcraft_blocks::TimeInSystem {
            within: Some(60.0),
            calendar: Some(stochcraft_model::ElementId::unchecked("weekdays")),
        },
    );
    m.connect(src, out);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    let target = r#"<bpsim:FloatingParameter value="60"/>"#;
    assert!(
        text.contains(r#"<stochcraft:timeInSystem calendar="weekdays">"#)
            && text.contains("<stochcraft:within>")
            && text.matches(target).count() == 1,
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model.clone()));

    // An hour as a BPSim duration is 60 minutes; a target of 0 is refused.
    let hour = text.replace(target, r#"<bpsim:DurationParameter value="PT1H"/>"#);
    assert_eq!(
        read(hour.as_bytes()).map(|l| l.model).ok(),
        Some(laid_out(model.clone()))
    );
    let zero = text.replace(target, r#"<bpsim:FloatingParameter value="0"/>"#);
    let Ok(bad) = read(zero.as_bytes()) else {
        unreachable!()
    };
    assert!(
        bad.notes
            .iter()
            .any(|n| n.message.contains("target time in system")),
        "{:#?}",
        bad.notes
    );
    assert!(bad.model.elements.iter().any(|e| matches!(
        &e.kind,
        ElementKind::Sink {
            time_in_system: Some(x),
            ..
        } if x.within.is_none()
    )));

    let mut edited = loaded.model.clone();
    for e in &mut edited.elements {
        if let ElementKind::Sink {
            time_in_system: Some(x),
            ..
        } = &mut e.kind
        {
            x.within = Some(90.0);
            x.calendar = None;
        }
    }
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    for e in &mut edited.elements {
        if let ElementKind::Sink { time_in_system, .. } = &mut e.kind {
            *time_in_system = None;
        }
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:timeInSystem"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// A rework way with no probability, condition or quantity is still written in a new file.
#[test]
fn a_plain_rework_way_is_written_in_a_new_file() {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    let first = m.server("first", 1, Dist::Constant(3.0));
    let again = m.server("again", 1, Dist::Constant(2.0));
    let out = m.sink("out");
    m.connect(src, first);
    m.connect(first, again);
    m.connect(again, out);
    m.rework(first, again);
    let model = m.build(Experiment::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(r#"name="stochcraft:rework""#), "{text}");
    assert_eq!(read(&bytes).map(|l| l.model).ok(), Some(laid_out(model)));
}

/// A task's own units by shift: its resource's quantity by calendar, marked as no pool so it
/// reads back as the task's own, and what happens to a job at a shift's end. Written, read back,
/// changed and removed in place; without the marker (a file from elsewhere) the resource is a
/// pool, as before.
#[test]
fn a_servers_units_by_shift_are_written_saved_and_removed() {
    let at = |h: u32| DateTime::new(2016, 1, 1, h, 0, 0).unwrap_or(DateTime(0));
    let mut m = Builder::new();
    m.calendar(
        "night",
        vec![Event {
            start: at(0),
            end: at(8),
            rule: Rule::parse("FREQ=DAILY").ok(),
        }],
    );
    let src = m.source("requests", Dist::Exponential { mean: 1.0 }, None);
    let desk = m.server("desk", 10, Dist::Exponential { mean: 8.0 });
    m.server_shifts(desk, 10, &[("night", 4)], OnShiftEnd::Retry);
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    let model = m.build(Experiment {
        start: Some(at(0)),
        ..Experiment::default()
    });
    assert_eq!(model.validate(), vec![]);
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let marker = r#"<bpsim:VendorExtension name="stochcraft:pool" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="false"/>"#;
    assert!(text.contains(marker), "{text}");
    assert!(
        text.contains(r#"<bpsim:NumericParameter value="4" validFor="night"/>"#),
        "{text}"
    );
    assert!(
        text.contains(r#"name="stochcraft:onShiftEnd""#)
            && text.contains(r#"stochcraft:value="retry""#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    // More units, another count by night, and resuming: saved in place.
    let mut edited = loaded.model.clone();
    if let ElementKind::Server {
        capacity,
        shifts,
        on_shift_end,
        ..
    } = &mut edited.elements[1].kind
    {
        *capacity = 12;
        shifts[0].value = 6;
        *on_shift_end = OnShiftEnd::Resume;
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"value="6" validFor="night""#) && text.contains(r#"value="resume""#),
        "{text}"
    );
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // No shifts and finishing (the defaults): the marker, the shift values and the rule go.
    if let ElementKind::Server {
        shifts,
        on_shift_end,
        ..
    } = &mut edited.elements[1].kind
    {
        shifts.clear();
        *on_shift_end = OnShiftEnd::Finish;
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let removed = again.opened.save(&edited);
    assert!(removed.is_ok(), "{removed:?}");
    let Ok(removed) = removed else { return };
    let text = String::from_utf8_lossy(&removed);
    assert!(
        !text.contains("stochcraft:pool")
            && !text.contains("stochcraft:onShiftEnd")
            && !text.contains(r#"validFor="night""#),
        "{text}"
    );
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited.clone()));

    // A server that gets shifts in place, from none.
    if let ElementKind::Server { shifts, .. } = &mut edited.elements[1].kind {
        shifts.push(stochcraft_model::Timed {
            calendar: stochcraft_model::ElementId::unchecked("night"),
            value: 2,
        });
    }
    let Ok(third) = read(&removed) else {
        unreachable!()
    };
    let added = third.opened.save(&edited);
    assert!(added.is_ok(), "{added:?}");
    let Ok(added) = added else { return };
    assert_eq!(read(&added).map(|l| l.model).ok(), Some(edited));
}

/// Without StochCraft's marker, a resource whose quantity varies by calendar is a pool even when
/// one task uses it, as before: a file from elsewhere reads as it always has. An unknown rule
/// for a job at a shift's end is noted, and the job finishes.
#[test]
fn a_quantity_by_calendar_without_the_marker_is_a_pool() {
    let at = |h: u32| DateTime::new(2016, 1, 1, h, 0, 0).unwrap_or(DateTime(0));
    let mut m = Builder::new();
    m.calendar(
        "night",
        vec![Event {
            start: at(0),
            end: at(8),
            rule: None,
        }],
    );
    let src = m.source("requests", Dist::Exponential { mean: 1.0 }, None);
    let desk = m.server("desk", 3, Dist::Exponential { mean: 2.0 });
    m.server_shifts(desk, 3, &[("night", 1)], OnShiftEnd::Resume);
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    let text = String::from_utf8_lossy(&write_new(&m.build(Experiment::default()))).into_owned();
    let marker = r#"<bpsim:VendorExtension name="stochcraft:pool" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="false"/>"#;
    let foreign = text.replace(marker, "");
    let Ok(l) = read(foreign.as_bytes()) else {
        unreachable!()
    };
    assert!(
        matches!(l.model.elements[1].kind, ElementKind::SharedTask { .. }),
        "{:?}",
        l.model.elements[1]
    );
    assert_eq!(l.model.resources.len(), 1);
    assert_eq!(l.model.resources[0].quantity, 3);
    assert_eq!(l.model.resources[0].shifts.len(), 1);
    // The rule was on a task that is now a shared task: noted.
    assert!(
        l.notes
            .iter()
            .any(|n| n.message.contains("stochcraft:onShiftEnd) applies only")),
        "{:?}",
        l.notes
    );

    let Ok(l) = read(
        text.replace(r#"value="resume""#, r#"value="later""#)
            .as_bytes(),
    ) else {
        unreachable!()
    };
    assert!(
        l.notes
            .iter()
            .any(|n| n.message.contains("must be finish, retry or resume")),
        "{:?}",
        l.notes
    );
    assert!(matches!(
        l.model.elements[1].kind,
        ElementKind::Server {
            on_shift_end: OnShiftEnd::Finish,
            queue_limit: stochcraft_model::QueueLimit::Fixed,
            ..
        }
    ));
}

/// A task with processing times by property value: a server, a task with a shared pool and a
/// delay, each with a time for some kinds.
fn by_kind() -> Model {
    let mut m = Builder::new();
    let src = m.source("parts", Dist::Exponential { mean: 5.0 }, None);
    m.property(
        src,
        "kind",
        Some(PropertyType::String),
        PropertyValue::Choice(vec![(0.7, "A".into()), (0.3, "B".into())]),
    );
    let machine = m.server("machine", 1, Dist::Constant(3.0));
    m.processing_by(
        machine,
        "kind",
        vec![
            ("A", Dist::Exponential { mean: 0.6 }),
            ("B", Dist::Uniform { min: 1.0, max: 3.0 }),
        ],
    );
    m.pool("crew", 2, &[]);
    let fit = m.shared_task(
        "fit",
        Dist::Constant(2.0),
        vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked("crew"),
            quantity: 1,
        }],
        0.0,
    );
    m.processing_by(fit, "kind", vec![("B", Dist::Constant(4.0))]);
    let cool = m.delay("cool", Dist::Constant(1.0));
    m.processing_by(cool, "kind", vec![("A", Dist::Constant(0.5))]);
    let out = m.sink("out");
    m.connect(src, machine);
    m.connect(machine, fit);
    m.connect(fit, cool);
    m.connect(cool, out);
    m.build(Experiment::default())
}

/// Processing times by property value are StochCraft's vendor extension on every kind of task:
/// written, read back, changed and removed in place.
#[test]
fn processing_times_by_property_are_written_saved_and_removed() {
    let model = by_kind();
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<bpsim:VendorExtension name="stochcraft:processingTimeBy""#)
            && text.contains(r#"<stochcraft:processingTimeBy property="kind">"#)
            && text.contains(r#"<stochcraft:time value="B">"#),
        "{text}"
    );
    assert_eq!(text.matches("<stochcraft:processingTimeBy ").count(), 3);
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    // Changed in the opened file: a new time for the server, the delay's removed.
    let mut edited = loaded.model.clone();
    if let Some(Some(by)) = edited.elements[1].kind.processing_by_mut() {
        by.by_value.push(stochcraft_model::ByValue {
            value: "C".into(),
            time: Dist::Constant(9.0),
        });
    }
    if let Some(by) = edited.elements[3].kind.processing_by_mut() {
        *by = None;
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let text = String::from_utf8_lossy(&saved);
    assert_eq!(
        text.matches("<stochcraft:processingTimeBy ").count(),
        2,
        "{text}"
    );
    assert!(text.contains(r#"<stochcraft:time value="C">"#), "{text}");
    let back = read(&saved);
    assert!(
        back.as_ref().is_ok_and(|l| l.notes.is_empty()),
        "{:?}",
        back.as_ref().map(|l| &l.notes)
    );
    assert_eq!(back.map(|l| l.model).ok(), Some(edited.clone()));

    // A server that becomes a batch drops its times.
    let mut batch = edited.clone();
    batch.elements[1].kind = ElementKind::Batch { size: 2 };
    let saved = loaded.opened.save(&batch);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert_eq!(
        String::from_utf8_lossy(&saved)
            .matches("<stochcraft:processingTimeBy ")
            .count(),
        1
    );
}

/// Bad input is noted: no property (the task's own time then applies to all), a time without
/// a value, a value twice.
#[test]
fn bad_processing_times_by_property_are_noted() {
    let bytes = write_new(&by_kind());
    let read_with = |from: &str, to: &str| {
        let text = String::from_utf8_lossy(&bytes).replacen(from, to, 1);
        let Ok(loaded) = read(text.as_bytes()) else {
            unreachable!()
        };
        loaded
    };
    let noted = |l: &stochcraft_io::Loaded, what: &str| {
        assert!(
            l.notes.iter().any(|n| n.message.contains(what)),
            "{what}: {:?}",
            l.notes
        );
    };
    let l = read_with(
        r#"<stochcraft:processingTimeBy property="kind">"#,
        "<stochcraft:processingTimeBy>",
    );
    noted(&l, "needs a `property`");
    assert_eq!(l.model.elements[1].kind.processing_by(), None);
    // An empty one is kept, for the model's check to report.
    let l = read_with(
        r#"<stochcraft:processingTimeBy property="kind">"#,
        r#"<stochcraft:processingTimeBy property="">"#,
    );
    assert!(l.notes.is_empty(), "{:?}", l.notes);
    assert!(
        l.model
            .validate()
            .iter()
            .any(|d| d.problem == stochcraft_model::Problem::TimesByValueWithoutProperty),
        "{:?}",
        l.model.validate()
    );
    let l = read_with(r#"<stochcraft:time value="A">"#, "<stochcraft:time>");
    noted(&l, "needs a `value`");
    let l = read_with(
        r#"<stochcraft:time value="A">"#,
        r#"<stochcraft:time value="B">"#,
    );
    noted(&l, "more than once");
    assert_eq!(
        l.model.elements[1]
            .kind
            .processing_by()
            .map(|b| b.by_value.len()),
        Some(1)
    );
}

/// Two servers who differ in speed behind one queue: a task needing either of two pools, with a
/// service time for each.
fn able_and_baker() -> Model {
    let mut m = Builder::new();
    m.pool("able", 1, &[]);
    m.pool("baker", 1, &[]);
    let src = m.source("arrivals", Dist::Exponential { mean: 2.25 }, None);
    let serve = m.shared_task(
        "serve",
        Dist::Constant(4.0),
        ["able", "baker"]
            .map(|id| Need::Resource {
                id: stochcraft_model::ElementId::unchecked(id),
                quantity: 1,
            })
            .to_vec(),
        0.0,
    );
    m.processing_by_resource(
        serve,
        vec![
            ("able", Dist::Constant(3.0)),
            ("baker", Dist::Uniform { min: 3.0, max: 6.0 }),
        ],
    );
    let out = m.sink("out");
    m.connect(src, serve);
    m.connect(serve, out);
    m.build(Experiment::default())
}

/// A shared task's service times by serving pool are StochCraft's vendor extension: written next
/// to the task's own, read back, changed and removed in place; a task whose resource is its own,
/// or that has none, ignores them with a note.
#[test]
fn service_times_by_resource_are_written_saved_and_removed() {
    let model = able_and_baker();
    assert_eq!(model.validate(), vec![]);
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<bpsim:VendorExtension name="stochcraft:processingTimeByResource""#)
            && text.contains("<stochcraft:processingTimeByResource>")
            && text.contains(r#"<stochcraft:time resource="baker">"#),
        "{text}"
    );
    assert_eq!(text.matches("<stochcraft:time resource=").count(), 2);
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    // Changed in the opened file: a new time for Able.
    let mut edited = loaded.model.clone();
    if let Some(Some(by)) = edited.elements[1].kind.processing_by_resource_mut() {
        by.by_resource[0].time = Dist::Constant(2.5);
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let back = read(&saved);
    assert!(
        back.as_ref().is_ok_and(|l| l.notes.is_empty()),
        "{:?}",
        back.as_ref().map(|l| &l.notes)
    );
    assert_eq!(back.map(|l| l.model).ok(), Some(edited.clone()));

    // Removed: the extension goes from the file.
    let mut removed = edited.clone();
    if let Some(by) = removed.elements[1].kind.processing_by_resource_mut() {
        *by = None;
    }
    let saved = loaded.opened.save(&removed);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    assert!(
        !String::from_utf8_lossy(&saved).contains("processingTimeByResource"),
        "{}",
        String::from_utf8_lossy(&saved)
    );

    // An old file, without them, reads exactly as before.
    let Ok(old) = read(&write_new(&removed)) else {
        unreachable!()
    };
    assert!(old.notes.is_empty(), "{:#?}", old.notes);
    assert_eq!(old.model.elements[1].kind.processing_by_resource(), None);
}

/// Bad input is noted: a time without a resource, a resource twice; one for a pool the task does
/// not need is read as it is and left for the model's check.
#[test]
fn bad_service_times_by_resource_are_noted() {
    let bytes = write_new(&able_and_baker());
    let read_with = |from: &str, to: &str| {
        let text = String::from_utf8_lossy(&bytes).replacen(from, to, 1);
        let Ok(loaded) = read(text.as_bytes()) else {
            unreachable!()
        };
        loaded
    };
    let noted = |l: &stochcraft_io::Loaded, what: &str| {
        assert!(
            l.notes.iter().any(|n| n.message.contains(what)),
            "{what}: {:?}",
            l.notes
        );
    };
    let l = read_with(r#"<stochcraft:time resource="able">"#, "<stochcraft:time>");
    noted(&l, "needs a `resource`");
    let l = read_with(
        r#"<stochcraft:time resource="baker">"#,
        r#"<stochcraft:time resource="able">"#,
    );
    noted(&l, "more than once");
    assert_eq!(
        l.model.elements[1]
            .kind
            .processing_by_resource()
            .map(|b| b.by_resource.len()),
        Some(1)
    );
    let l = read_with(
        r#"<stochcraft:time resource="baker">"#,
        r#"<stochcraft:time resource="nobody">"#,
    );
    assert!(l.notes.is_empty(), "{:?}", l.notes);
    assert!(
        l.model.validate().iter().any(|d| d.problem
            == stochcraft_model::Problem::TimeForUnknownPool {
                id: stochcraft_model::ElementId::unchecked("nobody")
            }),
        "{:?}",
        l.model.validate()
    );
}

/// A waiting room by timetable or per working server, and the way for entities turned away, are
/// StochCraft's vendor extensions: written, read back, changed and removed in place.
#[test]
fn waiting_rooms_by_timetable_or_per_working_server_and_turned_away_ways_round_trip() {
    let at = |h: u32| DateTime::new(2016, 1, 1, h, 0, 0).unwrap_or(DateTime(0));
    let mut m = Builder::new();
    m.calendar(
        "rush",
        vec![Event {
            start: at(8),
            end: at(10),
            rule: Rule::parse("FREQ=DAILY").ok(),
        }],
    );
    let src = m.source("calls", Dist::Exponential { mean: 1.0 }, None);
    let desk = m.server("desk", 3, Dist::Exponential { mean: 2.0 });
    m.queue_by_shift(desk, 1, &[("rush", 6)]);
    let retry = m.delay("retry", Dist::Constant(30.0));
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    m.turned_away(desk, retry);
    m.connect(retry, desk);
    let model = m.build(Experiment {
        start: Some(at(0)),
        ..Experiment::default()
    });
    assert_eq!(model.validate(), vec![]);
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(
        text.contains("<stochcraft:byShift>")
            && text.contains(r#"<bpsim:NumericParameter value="6" validFor="rush"/>"#),
        "{text}"
    );
    assert!(text.contains(r#"name="stochcraft:turnedAway""#), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));

    // Per working server instead: saved in place.
    let mut edited = loaded.model.clone();
    if let ElementKind::Server {
        queue_capacity,
        queue_limit,
        ..
    } = &mut edited.elements[1].kind
    {
        *queue_capacity = Some(2);
        *queue_limit = QueueLimit::PerWorkingServer;
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"stochcraft:perWorkingServer="true""#) && !text.contains("byShift"),
        "{text}"
    );
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // A fixed room again, and no way for those turned away: the extensions go.
    if let ElementKind::Server { queue_limit, .. } = &mut edited.elements[1].kind {
        *queue_limit = QueueLimit::Fixed;
    }
    for c in &mut edited.connections {
        c.turned_away = false;
    }
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let removed = again.opened.save(&edited);
    let Ok(removed) = removed else { unreachable!() };
    let text = String::from_utf8_lossy(&removed);
    assert!(
        !text.contains("perWorkingServer") && !text.contains("stochcraft:turnedAway"),
        "{text}"
    );
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// A bad perWorkingServer flag, or a way for those turned away out of a task with no finite
/// waiting room, is noted.
#[test]
fn a_bad_waiting_room_setting_is_noted() {
    let mut m = Builder::new();
    let src = m.source("calls", Dist::Exponential { mean: 1.0 }, None);
    let desk = m.buffered_server("desk", 1, Dist::Exponential { mean: 0.5 }, 3);
    let out = m.sink("out");
    m.connect(src, desk);
    m.connect(desk, out);
    let text = String::from_utf8_lossy(&write_new(&m.build(Experiment::default()))).replace(
        r#"stochcraft:value="3""#,
        r#"stochcraft:value="3" stochcraft:perWorkingServer="maybe""#,
    );
    let Ok(loaded) = read(text.as_bytes()) else {
        unreachable!()
    };
    assert!(
        loaded
            .notes
            .iter()
            .any(|n| n.message.contains("perWorkingServer")),
        "{:?}",
        loaded.notes
    );
    assert!(matches!(
        &loaded.model.elements[1].kind,
        ElementKind::Server {
            queue_capacity: Some(3),
            queue_limit: QueueLimit::Fixed,
            ..
        }
    ));
}

/// `tests/models/mm1.bpmn` with a fixed waiting room of 3 on `serve` in the base scenario
/// (a StochCraft vendor extension, as written by hand), and, with `delay`, `serve` made a delay
/// (no resource) that keeps it, as a file from elsewhere may.
fn mm1_with_room(delay: bool) -> String {
    let path = format!("{}/../../tests/models/mm1.bpmn", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{path}: {e}"));
    let text = text.replace(
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>"#,
        r#"<bpsim:SetupTime><bpsim:FloatingParameter value="0"/></bpsim:SetupTime>
            </bpsim:TimeParameters>
            <bpsim:VendorExtension name="stochcraft:queueCapacity" xmlns:stochcraft="https://helenkwok.github.io/StochCraft/bpsim/1" stochcraft:value="3"/>"#,
    );
    assert!(text.contains("stochcraft:queueCapacity"));
    if !delay {
        return text;
    }
    let text = text
        .replace(
            "<semantic:performer><semantic:resourceRef>clerk</semantic:resourceRef></semantic:performer>",
            "",
        )
        .replace(
            r#"<bpsim:ResourceParameters>
              <bpsim:Selection><bpsim:ExpressionParameter value="bpsim:getResource('clerk', 1)"/></bpsim:Selection>
            </bpsim:ResourceParameters>"#,
            "",
        );
    assert!(!text.contains("getResource"));
    text
}

fn serve(m: &mut Model) -> &mut ElementKind {
    &mut m
        .elements
        .iter_mut()
        .find(|e| e.id.as_str() == "serve")
        .unwrap_or_else(|| unreachable!("no serve"))
        .kind
}

/// A delay keeping a waiting room's extension from elsewhere, made a server with a room per
/// working server, is saved with the extension written afresh, not just its value changed.
#[test]
fn a_delay_made_a_server_per_working_server_replaces_the_extension_it_kept() {
    let original = mm1_with_room(true);
    let Ok(loaded) = stochcraft_io::read_scenario(original.as_bytes(), None) else {
        unreachable!()
    };
    let mut m = loaded.model.clone();
    assert!(
        matches!(serve(&mut m), ElementKind::Delay { .. }),
        "read as a delay"
    );
    *serve(&mut m) = ElementKind::Server {
        processing_by: None,
        capacity: 1,
        service: Dist::Exponential { mean: 1.0 },
        queue_capacity: Some(2),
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
        queue_limit: QueueLimit::PerWorkingServer,
    };
    let saved = loaded.opened.save(&m);
    let Ok(saved) = saved else {
        unreachable!("{saved:?}")
    };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"stochcraft:perWorkingServer="true""#),
        "{text}"
    );
    let Ok(mut back) = read(&saved).map(|l| l.model) else {
        unreachable!()
    };
    assert_eq!(serve(&mut back), serve(&mut m));
}

/// A waiting room an inherited scenario sets, set another way in the scenario opened, is saved
/// there (the inherited one is overridden, not removed); the parent keeps its own.
#[test]
fn an_inherited_waiting_room_set_another_way_is_saved() {
    let original = mm1_with_room(false);
    let Ok(child) = stochcraft_io::read_scenario(original.as_bytes(), Some("two-clerks")) else {
        unreachable!()
    };
    let mut m = child.model.clone();
    let ElementKind::Server {
        queue_capacity,
        queue_limit,
        ..
    } = serve(&mut m)
    else {
        unreachable!()
    };
    assert_eq!(*queue_capacity, Some(3), "the inherited room is read");
    *queue_limit = QueueLimit::PerWorkingServer;
    let saved = child.opened.save(&m);
    let Ok(saved) = saved else {
        unreachable!("{saved:?}")
    };
    let read_as = |id| {
        let Ok(l) = stochcraft_io::read_scenario(&saved, Some(id)) else {
            unreachable!()
        };
        l.model
    };
    assert_eq!(read_as("two-clerks"), m);
    let Ok(mut base) = stochcraft_io::read_scenario(original.as_bytes(), Some("base")) else {
        unreachable!()
    };
    let mut saved_base = read_as("base");
    assert_eq!(serve(&mut saved_base), serve(&mut base.model));
}

/// A source, a conveyor and a sink, with lengths in feet.
fn belt_model() -> Model {
    use stochcraft_model::{Connection, Element, ElementId, LengthUnit};
    let id = |s: &str| ElementId::unchecked(s);
    Model {
        name: "Belt".into(),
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
            Element::new(
                id("belt"),
                "belt",
                ElementKind::Conveyor {
                    length: 12.5,
                    speed: 4.0,
                    accumulating: true,
                    item_length: 1.5,
                    gap: 0.5,
                    shape: ConveyorShape::Straight,
                },
            ),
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
        connections: vec![
            Connection::new(id("f1"), id("in"), id("belt")),
            Connection::new(id("f2"), id("belt"), id("out")),
        ],
        experiment: Experiment {
            length_unit: LengthUnit::Feet,
            ..Experiment::default()
        },
        ..Model::default()
    }
}

/// A conveyor and the scenario's length unit are written as StochCraft's vendor extensions on a
/// plain task and the scenario, read back as they were, and saved in place when they change:
/// the extension goes when the element stops being a conveyor.
#[test]
fn a_conveyor_and_the_length_unit_write_read_and_save() {
    use stochcraft_model::{LengthUnit, Severity};
    let model = belt_model();
    assert!(
        model
            .validate()
            .iter()
            .all(|d| d.severity != Severity::Error),
        "{:#?}",
        model.validate()
    );
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("stochcraft:conveyor") && text.contains("stochcraft:lengthUnit"));
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // Another speed, a belt that does not accumulate, a curve, a spiral, and metres.
    let set_belt = |model: &mut Model, new_speed: f64, new_acc: bool, new_shape: ConveyorShape| {
        for e in &mut model.elements {
            if let ElementKind::Conveyor {
                speed,
                accumulating,
                shape,
                ..
            } = &mut e.kind
            {
                *speed = new_speed;
                *accumulating = new_acc;
                *shape = new_shape;
            }
        }
    };
    let mut curved = loaded.model.clone();
    curved.experiment.length_unit = LengthUnit::Metres;
    set_belt(
        &mut curved,
        0.25,
        false,
        ConveyorShape::Curve {
            radius: 2.0,
            angle: 90.0,
        },
    );
    let saved = loaded.opened.save(&curved);
    assert_eq!(
        saved.as_deref().map(String::from_utf8_lossy).map(|t| {
            t.contains("shape=\"curve\"")
                && t.contains("radius=\"2\"")
                && t.contains("angle=\"90\"")
        }),
        Ok(true)
    );
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(curved.clone())));

    // Save in place again as a spiral, then write fresh curve & spiral models and read back.
    let Ok(saved) = saved else { return };
    let Ok(middle) = read(&saved) else {
        unreachable!()
    };
    let mut spiraled = curved.clone();
    set_belt(
        &mut spiraled,
        0.25,
        false,
        ConveyorShape::Spiral {
            radius: 1.2,
            rise: 1.5,
            turns: 2.0,
        },
    );
    let saved = middle.opened.save(&spiraled);
    assert_eq!(
        saved.as_deref().map(String::from_utf8_lossy).map(|t| {
            t.contains("shape=\"spiral\"")
                && t.contains("radius=\"1.2\"")
                && t.contains("rise=\"1.5\"")
                && t.contains("turns=\"2\"")
        }),
        Ok(true)
    );
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(spiraled.clone())));

    for shape in [
        ConveyorShape::Curve {
            radius: 2.0,
            angle: -45.0,
        },
        ConveyorShape::Spiral {
            radius: 1.2,
            rise: 1.5,
            turns: 2.0,
        },
    ] {
        let mut fresh_model = belt_model();
        set_belt(&mut fresh_model, 4.0, true, shape);
        let fresh_bytes = write_new(&fresh_model);
        let Ok(fresh_loaded) = read(&fresh_bytes) else {
            unreachable!()
        };
        assert!(fresh_loaded.notes.is_empty(), "{:#?}", fresh_loaded.notes);
        assert_eq!(fresh_loaded.model, laid_out(fresh_model));
    }

    // It stops being a conveyor: the extension is gone from the file.
    let Ok(saved) = saved else { return };
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let mut delay = spiraled;
    delay.elements[1].kind = ElementKind::Delay {
        processing_by: None,
        duration: Dist::Constant(3.0),
    };
    let saved = again.opened.save(&delay);
    let text = saved
        .as_deref()
        .map(String::from_utf8_lossy)
        .map(|t| t.contains("stochcraft:conveyor"));
    assert_eq!(text, Ok(false));
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(delay)));
}

/// A source, a transport and a sink, one walking operator, the scale 0.5 and lengths in feet.
fn carry_model() -> Model {
    use stochcraft_model::{
        AfterJob, Connection, Element, ElementId, LengthUnit, Mobility, ResourcePool,
    };
    let id = |s: &str| ElementId::unchecked(s);
    let mut pool = ResourcePool::new(id("walkers"), "Walkers", 2, Vec::new());
    pool.mobility = Some(Mobility {
        speed_empty: 1.5,
        speed_loaded: 1.0,
        home: id("in"),
        after_job: AfterJob::GoHome,
    });
    Model {
        name: "Carry".into(),
        elements: vec![
            Element::new(
                id("in"),
                "in",
                ElementKind::Source {
                    interarrival: Dist::Constant(10.0),
                    limit: None,
                    timed: Vec::new(),
                    idle_outside: false,
                },
            ),
            Element::new(
                id("carry"),
                "carry",
                ElementKind::Transport {
                    pool: id("walkers"),
                    load: Dist::Constant(1.0),
                    unload: Dist::Exponential { mean: 2.0 },
                },
            ),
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
        connections: vec![
            Connection::new(id("f1"), id("in"), id("carry")),
            Connection::new(id("f2"), id("carry"), id("out")),
        ],
        resources: vec![pool],
        experiment: Experiment {
            length_unit: LengthUnit::Feet,
            layout_scale: 0.5,
            ..Experiment::default()
        },
        ..Model::default()
    }
}

/// A transport, its pool's mobility and the scenario's layout scale are written as StochCraft's
/// vendor extensions, read back as they were, and saved in place when they change: the
/// extension goes when the element stops being a transport and when the pool stops moving.
#[test]
fn a_transport_a_mobile_pool_and_the_layout_scale_write_read_and_save() {
    use stochcraft_model::{AfterJob, Severity};
    let model = laid_out(carry_model());
    assert!(
        model
            .validate()
            .iter()
            .all(|d| d.severity != Severity::Error),
        "{:#?}",
        model.validate()
    );
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("stochcraft:transport")
            && text.contains("stochcraft:mobility")
            && text.contains("stochcraft:layoutScale")
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, model);
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // Another load time, a pool that stays, and another scale.
    let mut edited = loaded.model.clone();
    edited.experiment.layout_scale = 2.0;
    if let Some(m) = edited.resources[0].mobility.as_mut() {
        m.after_job = AfterJob::Stay;
        m.speed_loaded = 3.0;
    }
    if let ElementKind::Transport { load, .. } = &mut edited.elements[1].kind {
        *load = Dist::Constant(4.0);
    }
    let saved = loaded.opened.save(&edited);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(edited.clone())));

    // The pool stops moving and the element stops being a transport: both extensions are gone.
    let Ok(saved) = saved else { return };
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let mut plain = edited;
    plain.resources[0].mobility = None;
    plain.elements[1].kind = ElementKind::Delay {
        processing_by: None,
        duration: Dist::Constant(3.0),
    };
    let saved = again.opened.save(&plain);
    let text = saved.as_deref().map(String::from_utf8_lossy).map(|t| {
        (
            t.contains("stochcraft:transport"),
            t.contains("stochcraft:mobility"),
        )
    });
    assert_eq!(text, Ok((false, false)));
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(plain)));
}

/// Sequential replications (`stochcraft:sequential` on the scenario) are written in a new file,
/// saved into an opened one when they change, and removed, each reading back exactly.
#[test]
fn sequential_replications_are_written_saved_and_removed() {
    let mut model = showcase();
    model.experiment.sequential = Some(stochcraft_model::Sequential {
        measure: None,
        relative: 0.025,
        points: 0.5,
        max: 120,
    });
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(r#"<stochcraft:sequential relative="0.025" points="0.5" max="120"/>"#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // One result with an absolute half-width, saved into the opened file.
    let mut edited = loaded.model.clone();
    edited.experiment.sequential = Some(stochcraft_model::Sequential {
        measure: Some(stochcraft_model::SequentialMeasure {
            element: stochcraft_model::ElementId::unchecked("cut"),
            metric: "mean_wait".into(),
            half_width: Some(0.125),
        }),
        relative: 0.05,
        points: 1.0,
        max: 300,
    });
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"element="cut" metric="mean_wait" halfWidth="0.125""#),
        "{text}"
    );
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // Removed: nothing is left in the file, and it reads back as a fixed run.
    edited.experiment.sequential = None;
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:sequential"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// The confidence level (`stochcraft:confidence` on the scenario) is left out at 95%, written
/// for 90% or 99%, saved into an opened file when it changes (written even when set back to 95%,
/// so it overrides an inherited scenario), and a level that is not offered is ignored with a note.
#[test]
fn the_confidence_level_is_written_saved_and_checked() {
    let model = showcase();
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    assert!(!text.contains("stochcraft:confidence"), "{text}");

    let mut at99 = model.clone();
    at99.experiment.confidence = 0.99;
    let bytes = write_new(&at99);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(
        text.contains(r#"name="stochcraft:confidence""#)
            && text.contains(r#"stochcraft:value="0.99""#),
        "{text}"
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(at99.clone()));

    for level in [0.9, 0.95] {
        let mut edited = loaded.model.clone();
        edited.experiment.confidence = level;
        let saved = loaded.opened.save(&edited);
        let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
        assert_eq!(back, Ok(Ok(edited)), "{level}");
    }

    let odd = text.replacen(r#"stochcraft:value="0.99""#, r#"stochcraft:value="0.8""#, 1);
    let Ok(read_odd) = read(odd.as_bytes()) else {
        unreachable!()
    };
    assert_eq!(read_odd.model.experiment.confidence, 0.95);
    assert!(
        read_odd
            .notes
            .iter()
            .any(|n| n.message.contains("confidence level `0.8`")),
        "{:#?}",
        read_odd.notes
    );
}

/// Observed data for the showcase model: an observed value with and without its own interval,
/// and both kinds of bound.
fn observed() -> Vec<stochcraft_model::Observation> {
    use stochcraft_model::{ElementId, Observation, Observed};
    let of = |metric: &str, target| Observation {
        element: ElementId::unchecked("cut"),
        metric: metric.to_owned(),
        target,
    };
    vec![
        of(
            "mean_wait",
            Observed::Value {
                value: 3.2,
                half_width: Some(0.4),
                tolerance: None,
                sets: Some(12),
            },
        ),
        of(
            "mean_queue_length",
            Observed::Value {
                value: 2.0,
                half_width: None,
                tolerance: None,
                sets: None,
            },
        ),
        of("utilisation", Observed::AtMost(0.85)),
        of("left", Observed::AtLeast(400.0)),
    ]
}

/// Observed data (`stochcraft:observed` on the scenario) are written in a new file, saved into an
/// opened one when they change, and removed, each reading back exactly; a file without any writes
/// nothing.
#[test]
fn observed_data_are_written_saved_and_removed() {
    let mut model = showcase();
    assert!(!String::from_utf8_lossy(&write_new(&model)).contains("stochcraft:observ"));
    model.experiment.observed = observed();
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    for expected in [
        r#"name="stochcraft:observed""#,
        r#"<stochcraft:observation element="cut" metric="mean_wait" value="3.2" halfWidth="0.4" n="12"/>"#,
        r#"<stochcraft:observation element="cut" metric="mean_queue_length" value="2"/>"#,
        r#"<stochcraft:observation element="cut" metric="utilisation" atMost="0.85"/>"#,
        r#"<stochcraft:observation element="cut" metric="left" atLeast="400"/>"#,
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // One changed, one removed and one added, saved into the opened file.
    let mut edited = loaded.model.clone();
    edited.experiment.observed.remove(1);
    edited.experiment.observed[0].target = stochcraft_model::Observed::Value {
        value: 3.25,
        half_width: None,
        tolerance: None,
        sets: None,
    };
    edited
        .experiment
        .observed
        .push(stochcraft_model::Observation {
            element: stochcraft_model::ElementId::unchecked("cut"),
            metric: "time_failed".into(),
            target: stochcraft_model::Observed::AtMost(0.05),
        });
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&saved);
    assert!(
        text.contains(r#"metric="mean_wait" value="3.25"/>"#),
        "{text}"
    );
    assert!(!text.contains("mean_queue_length"), "{text}");
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // Removed: nothing is left in the file, and it reads back without any.
    edited.experiment.observed.clear();
    let Ok(again) = read(&saved) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:observ"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// A headline result (`stochcraft:headline` on the scenario) is written in a new file, read back
/// exactly, saved into an opened file when it changes, kept through an unrelated edit, and
/// removed.
#[test]
fn a_headline_result_is_written_saved_and_removed() {
    use stochcraft_model::{ElementId, Headline, HeadlineTerm};
    let mut model = showcase();
    assert!(!String::from_utf8_lossy(&write_new(&model)).contains("stochcraft:headline"));
    let term = |element: &str, metric: &str| HeadlineTerm {
        element: ElementId::unchecked(element),
        metric: metric.to_owned(),
    };
    model.experiment.headline = Some(Headline {
        label: "Parts waiting & in work".into(),
        terms: vec![
            term("cut", "mean_queue_length"),
            term("cut", "mean_in_service"),
        ],
    });
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    for expected in [
        r#"name="stochcraft:headline""#,
        r#"<stochcraft:headline name="Parts waiting &amp; in work">"#,
        r#"<stochcraft:term element="cut" metric="mean_queue_length"/>"#,
        r#"<stochcraft:term element="cut" metric="mean_in_service"/>"#,
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));

    // An unrelated edit keeps it.
    let mut edited = loaded.model.clone();
    edited.experiment.replications += 1;
    let Ok(saved) = loaded.opened.save(&edited) else {
        unreachable!()
    };
    assert_eq!(read(&saved).map(|l| l.model).ok(), Some(edited.clone()));

    // Changed: one term fewer and a new label.
    let Ok(opened) = read(&saved) else {
        unreachable!()
    };
    if let Some(h) = &mut edited.experiment.headline {
        h.label = "Parts waiting".into();
        h.terms.truncate(1);
    }
    let Ok(changed) = opened.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&changed);
    assert!(!text.contains("mean_in_service"), "{text}");
    assert_eq!(read(&changed).map(|l| l.model).ok(), Some(edited.clone()));

    // Removed: nothing is left in the file.
    edited.experiment.headline = None;
    let Ok(again) = read(&changed) else {
        unreachable!()
    };
    let Ok(removed) = again.opened.save(&edited) else {
        unreachable!()
    };
    let text = String::from_utf8_lossy(&removed);
    assert!(!text.contains("stochcraft:headline"), "{text}");
    assert_eq!(read(&removed).map(|l| l.model).ok(), Some(edited));
}

/// Only elements in StochCraft's own namespace are observed data: the same names in another
/// namespace are left alone, and the file still reads.
#[test]
fn observed_data_in_another_namespace_is_ignored() {
    let mut model = showcase();
    model.experiment.observed = observed();
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    let other = r#"xmlns:other="https://example.com/other""#;
    // The observations in another namespace inside our extension.
    let foreign = text.replace(
        "<stochcraft:observation ",
        &format!("<other:observation {other} "),
    );
    assert_ne!(foreign, text, "the observations were found");
    let Ok(loaded) = read(foreign.as_bytes()) else {
        unreachable!()
    };
    assert!(loaded.model.experiment.observed.is_empty());
    // The wrapper in another namespace, holding ours.
    let wrapped = text
        .replace(
            "<stochcraft:observed>",
            &format!("<other:observed {other}>"),
        )
        .replace("</stochcraft:observed>", "</other:observed>");
    assert_ne!(wrapped, text, "the wrapper was found");
    let Ok(loaded) = read(wrapped.as_bytes()) else {
        unreachable!()
    };
    assert!(loaded.model.experiment.observed.is_empty());
}

/// An observation that cannot be read is noted and left out; the others stay; `off` clears them.
#[test]
fn bad_observations_are_noted() {
    let mut model = showcase();
    model.experiment.observed = observed();
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    let bad = text
        .replace(r#"value="3.2" halfWidth="0.4""#, r#"value="x""#)
        .replace(
            r#"metric="mean_queue_length" value="2""#,
            r#"metric="mean_queue_length" value="2" atMost="3""#,
        )
        .replace(
            r#"metric="utilisation" atMost="0.85""#,
            r#"metric="utilisation" atMost="0.85" halfWidth="-1""#,
        )
        .replace(
            r#"element="cut" metric="left""#,
            r#"element="" metric="left""#,
        );
    assert_ne!(bad, text, "the observations were found");
    let Ok(loaded) = read(bad.as_bytes()) else {
        unreachable!()
    };
    assert!(loaded.model.experiment.observed.is_empty());
    let notes: Vec<&str> = loaded.notes.iter().map(|n| n.message.as_str()).collect();
    for expected in [
        "`value` `x` that is not a number",
        "exactly one of `value`, `atMost` and `atLeast`",
        "`halfWidth` below 0",
        "needs both `element` and `metric`",
    ] {
        assert!(
            notes.iter().any(|n| n.contains(expected)),
            "{expected}: {notes:?}"
        );
    }
    // A repeat of a result is noted, and the first stays.
    let twice = text.replace(
        r#"<stochcraft:observation element="cut" metric="left" atLeast="400"/>"#,
        r#"<stochcraft:observation element="cut" metric="left" atLeast="400"/><stochcraft:observation element="cut" metric="left" atMost="9"/>"#,
    );
    let Ok(loaded) = read(twice.as_bytes()) else {
        unreachable!()
    };
    assert_eq!(loaded.model.experiment.observed, observed());
    assert!(
        loaded
            .notes
            .iter()
            .any(|n| n.message.contains("repeats the result left of `cut`")),
        "{:?}",
        loaded.notes
    );
    // `off` clears them.
    let off = text.replace(
        r#"name="stochcraft:observed""#,
        r#"name="stochcraft:observed" stochcraft:value="off""#,
    );
    let Ok(loaded) = read(off.as_bytes()) else {
        unreachable!()
    };
    assert!(loaded.model.experiment.observed.is_empty());
}

/// An observed value's tolerance is written and read back; one that is not above 0 or not a
/// number, or on a bound, is noted and the observation left out.
#[test]
fn an_observed_values_tolerance_round_trips_and_a_bad_one_is_noted() {
    use stochcraft_model::{ElementId, Observation, Observed};
    let mut model = showcase();
    model.experiment.observed = vec![Observation {
        element: ElementId::unchecked("cut"),
        metric: "mean_wait".to_owned(),
        target: Observed::Value {
            value: 3.2,
            half_width: Some(0.4),
            tolerance: Some(0.5),
            sets: None,
        },
    }];
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let written = r#"value="3.2" halfWidth="0.4" tolerance="0.5"/>"#;
    assert!(text.contains(written), "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(loaded.model, laid_out(model));
    for (bad, expected) in [
        (r#"tolerance="0""#, "`tolerance` that is not above 0"),
        (r#"tolerance="-1""#, "`tolerance` that is not above 0"),
        (r#"tolerance="x""#, "`tolerance` `x` that is not a number"),
    ] {
        let changed = text.replace(r#"tolerance="0.5""#, bad);
        let Ok(loaded) = read(changed.as_bytes()) else {
            unreachable!()
        };
        assert!(loaded.model.experiment.observed.is_empty(), "{bad}");
        assert!(
            loaded.notes.iter().any(|n| n.message.contains(expected)),
            "{bad}: {:?}",
            loaded.notes
        );
    }
    let on_a_bound = text.replace(
        r#"value="3.2" halfWidth="0.4" tolerance="0.5""#,
        r#"atMost="3.2" tolerance="0.5""#,
    );
    let Ok(loaded) = read(on_a_bound.as_bytes()) else {
        unreachable!()
    };
    assert!(loaded.model.experiment.observed.is_empty());
    assert!(
        loaded
            .notes
            .iter()
            .any(|n| n.message.contains("`tolerance` without a `value`")),
        "{:?}",
        loaded.notes
    );
}

/// Settings that cannot be read are noted and their defaults used; `off` turns them off.
#[test]
fn bad_sequential_settings_are_noted() {
    let mut model = showcase();
    model.experiment.sequential = Some(stochcraft_model::Sequential::default());
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    let bad = text.replace(
        r#"relative="0.05" points="1" max="200""#,
        r#"relative="-1" points="x" max="0" element="cut""#,
    );
    assert_ne!(bad, text, "the settings were found");
    let Ok(loaded) = read(bad.as_bytes()) else {
        unreachable!()
    };
    assert_eq!(
        loaded.model.experiment.sequential,
        Some(stochcraft_model::Sequential::default())
    );
    let notes: Vec<&str> = loaded.notes.iter().map(|n| n.message.as_str()).collect();
    for expected in [
        "sequential `relative` `-1`",
        "sequential `points` `x`",
        "sequential `max` `0`",
        "a sequential result needs both `element` and `metric`",
    ] {
        assert!(
            notes.iter().any(|n| n.contains(expected)),
            "{expected}: {notes:?}"
        );
    }
    let off = text.replace(
        r#"<stochcraft:sequential relative="0.05" points="1" max="200"/>"#,
        "",
    );
    let off = off.replace(
        r#"name="stochcraft:sequential""#,
        r#"name="stochcraft:sequential" stochcraft:value="off""#,
    );
    let Ok(loaded) = read(off.as_bytes()) else {
        unreachable!()
    };
    assert_eq!(loaded.model.experiment.sequential, None);
}

/// BPSim allows a scenario's vendor extensions only as children of the scenario, after its
/// calendars. Ours are written there, and a file that has them inside `ScenarioParameters`, as
/// older versions wrote them, still reads the same.
#[test]
fn scenario_extensions_are_read_from_the_scenario_and_from_its_parameters() {
    use stochcraft_model::{LengthUnit, Sequential};
    let mut model = showcase();
    model.experiment.length_unit = LengthUnit::Feet;
    model.experiment.layout_scale = 2.5;
    model.experiment.sequential = Some(Sequential::default());
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let Some(first) = text.find(r#"<bpsim:VendorExtension name="stochcraft:lengthUnit""#) else {
        unreachable!("the length unit is not written: {text}")
    };
    // Written after the parameters, as the scenario's own children.
    let Some(params_end) = text.find("</bpsim:ScenarioParameters>") else {
        unreachable!("{text}")
    };
    assert!(first > params_end, "{text}");
    let Ok(new) = read(&bytes) else {
        unreachable!()
    };
    assert_eq!(new.model.experiment.length_unit, LengthUnit::Feet);
    assert_eq!(new.model.experiment.layout_scale, 2.5);
    assert_eq!(new.model.experiment.sequential, Some(Sequential::default()));
    // The showcase draws by the fast samplers, which is written too.
    assert_eq!(
        new.model.experiment.sampling,
        stochcraft_model::DrawMethod::Fast
    );

    // The same four, moved inside the parameters as older files have them.
    let Some(last) = text[first..].find("</bpsim:Scenario>") else {
        unreachable!("{text}")
    };
    let block = &text[first..first + last];
    assert_eq!(
        block.matches("<bpsim:VendorExtension").count(),
        4,
        "{block}"
    );
    let mut old = text.replace(block, "");
    old = old.replacen(
        "</bpsim:ScenarioParameters>",
        &format!("{block}</bpsim:ScenarioParameters>"),
        1,
    );
    let Ok(old) = read(old.as_bytes()) else {
        unreachable!()
    };
    assert_eq!(old.model, new.model);
}

/// The physical layout (D24): a conveyor's track, blocks' places and scenery are written as
/// StochCraft's vendor extensions, read back as they were, and saved in place when they change.
/// A typed length that agrees with the track is the track's; one that differs stays, as an
/// override (D23).
#[test]
fn a_layout_writes_reads_and_saves() {
    use stochcraft_model::{ElementId, Frame, LengthUnit, Path, Place, Scenery, Segment, Track};
    let id = |s: &str| ElementId::unchecked(s);
    let mut model = belt_model();
    model.experiment.length_unit = LengthUnit::Metres;
    // 10 m straight, then a quarter circle of radius 10/π (5 m): 15 m in all.
    let track = Track {
        path: Path::new(
            Frame::new(1.0, 2.0, 0.0, 90.0),
            vec![
                Segment::Line {
                    length: 10.0,
                    rise: 0.0,
                },
                Segment::Arc {
                    radius: 10.0 / std::f64::consts::PI,
                    angle_deg: -90.0,
                    rise: 0.0,
                },
            ],
        ),
        width: 0.8,
    };
    model.site.paths.insert(id("belt"), track.clone());
    model
        .site
        .places
        .insert(id("in"), Place::At(Frame::new(1.0, 1.0, 0.0, 90.0)));
    model.site.places.insert(
        id("out"),
        Place::Along {
            path: id("belt"),
            s: 15.0,
        },
    );
    model.site.scene.push(Scenery {
        id: "floor".to_owned(),
        kind: "floor".to_owned(),
        at: Frame::new(5.0, 8.0, 0.0, 0.0),
        size: [12.0, 16.0, 0.0],
    });
    // A typed 15 m is the track's length: written, it reads back as exactly 15.
    if let ElementKind::Conveyor { length, .. } = &mut model.elements[1].kind {
        *length = 15.0;
    }
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("stochcraft:path")
            && text.contains("stochcraft:place")
            && text.contains("stochcraft:scene")
    );
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model.clone()));
    assert!(loaded.model.validate().iter().all(|d| !matches!(
        d.problem,
        stochcraft_model::Problem::ConveyorLengthMismatch { .. }
    )));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // Moved, widened and the floor gone: saved in place, read back as saved.
    let mut moved = loaded.model.clone();
    if let Some(t) = moved.site.paths.get_mut(&id("belt")) {
        t.path.start.x = 3.0;
        t.width = 1.0;
    }
    moved
        .site
        .places
        .insert(id("in"), Place::At(Frame::new(3.0, 1.0, 0.0, 90.0)));
    moved.site.scene.clear();
    let saved = loaded.opened.save(&moved);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(moved.clone())));
    let Ok(saved) = saved else { return };
    assert!(!String::from_utf8_lossy(&saved).contains("stochcraft:scene"));

    // A typed 16 m overrides the 15 m track: it is kept, and flagged.
    let Ok(middle) = read(&saved) else {
        unreachable!()
    };
    let mut longer = middle.model.clone();
    if let ElementKind::Conveyor { length, .. } = &mut longer.elements[1].kind {
        *length = 16.0;
    }
    let saved = middle.opened.save(&longer);
    let back = saved.as_deref().map(|b| read(b).map(|l| l.model));
    assert_eq!(back, Ok(Ok(longer.clone())));
    assert_eq!(
        longer
            .validate()
            .iter()
            .filter(|d| matches!(
                d.problem,
                stochcraft_model::Problem::ConveyorLengthMismatch { .. }
            ))
            .count(),
        1
    );
}

/// Points and junctions (L5): a divert placed along the belt that sends into it, and a junction
/// on the flow from that belt to a second one, are written, read back as they were, and saved
/// in place when they change. A junction on a flow that does not join two conveyors is noted
/// and left out on reading.
#[test]
fn points_and_junctions_write_read_and_save() {
    use stochcraft_model::{
        Connection, Element, ElementId, Frame, Junction, JunctionKind, LengthUnit, Path, Place,
        Routing, Segment, Track,
    };
    let id = |s: &str| ElementId::unchecked(s);
    let line = |length: f64| {
        Track::new(
            Path::new(Frame::default(), vec![Segment::Line { length, rise: 0.0 }]),
            LengthUnit::Metres,
        )
    };
    let mut model = belt_model();
    model.experiment.length_unit = LengthUnit::Metres;
    // in → belt → divert (lane: out; default: next) and next → out.
    model.connections.retain(|c| c.id.as_str() != "f2");
    model.elements.push(Element::new(
        id("divert"),
        "divert",
        ElementKind::ExclusiveGateway {
            default: Some(id("f4")),
            routing: Routing::Divert,
        },
    ));
    model.elements.push(Element::new(
        id("next"),
        "next",
        ElementKind::Conveyor {
            length: 4.0,
            speed: 1.0,
            accumulating: false,
            item_length: 1.5,
            gap: 0.5,
            shape: ConveyorShape::Straight,
        },
    ));
    for (c, from, to) in [
        ("f2", "belt", "divert"),
        ("f3", "divert", "out"),
        ("f4", "divert", "next"),
        ("f5", "next", "out"),
    ] {
        model
            .connections
            .push(Connection::new(id(c), id(from), id(to)));
    }
    model.site.paths.insert(id("belt"), line(12.5));
    model.site.paths.insert(id("next"), line(4.0));
    model.site.places.insert(
        id("divert"),
        Place::Along {
            path: id("belt"),
            s: 5.0,
        },
    );
    let bytes = write_new(&model);
    assert!(String::from_utf8_lossy(&bytes).contains("stochcraft:place path=\"belt\" s=\"5\""));
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model.clone()));

    // A junction between the belt and the next one: the divert's default flow joins them
    // through the gateway, so it goes on a flow straight from one conveyor to the other.
    let mut joined = loaded.model.clone();
    joined.connections.retain(|c| c.id.as_str() != "f2");
    joined
        .connections
        .push(Connection::new(id("f2"), id("belt"), id("next")));
    joined.site.places.clear();
    joined.site.junctions.insert(
        id("f2"),
        Junction {
            kind: JunctionKind::Turntable,
            transfer: 2.5,
        },
    );
    let bytes = write_new(&joined);
    assert!(String::from_utf8_lossy(&bytes).contains("stochcraft:junction"));
    let Ok(again) = read(&bytes) else {
        unreachable!()
    };
    assert!(again.notes.is_empty(), "{:#?}", again.notes);
    assert_eq!(again.model.site.junctions, joined.site.junctions);
    // Changed in place: a side transfer of 1.
    let mut side = again.model.clone();
    side.site.junctions.insert(
        id("f2"),
        Junction {
            kind: JunctionKind::Side,
            transfer: 1.0,
        },
    );
    let saved = again.opened.save(&side);
    let back = saved
        .as_deref()
        .map(|b| read(b).map(|l| l.model.site.junctions));
    assert_eq!(back, Ok(Ok(side.site.junctions.clone())));
    // The same flow re-pointed to another conveyor, its junction kept: written again.
    let mut repointed = again.model.clone();
    repointed.elements.push(Element::new(
        id("spare"),
        "spare",
        ElementKind::Conveyor {
            length: 4.0,
            speed: 1.0,
            accumulating: false,
            item_length: 1.5,
            gap: 0.5,
            shape: ConveyorShape::Straight,
        },
    ));
    repointed
        .connections
        .push(Connection::new(id("f6"), id("spare"), id("out")));
    if let Some(c) = repointed
        .connections
        .iter_mut()
        .find(|c| c.id.as_str() == "f2")
    {
        c.to = id("spare");
    }
    let saved = again.opened.save(&repointed);
    let back = saved
        .as_deref()
        .map(|b| read(b).map(|l| l.model.site.junctions));
    assert_eq!(back, Ok(Ok(repointed.site.junctions.clone())));
    // A junction on the flow into the sink joins no two conveyors: noted and left out.
    let text = String::from_utf8_lossy(&bytes).replace("elementRef=\"f2\"", "elementRef=\"f5\"");
    let Ok(stray) = read(text.as_bytes()) else {
        unreachable!()
    };
    assert!(stray.model.site.junctions.is_empty());
    assert!(
        stray.notes.iter().any(|n| n.message.contains("junction")),
        "{:#?}",
        stray.notes
    );
}

/// An edit that strands part of the layout (a conveyor with a track made a delay, so a block
/// placed along it has no path) saves: what the model can no longer hold goes from the file.
#[test]
fn a_layout_left_stranded_by_an_edit_goes_from_the_file() {
    use stochcraft_model::{ElementId, Frame, LengthUnit, Path, Place, Segment, Track};
    let id = |s: &str| ElementId::unchecked(s);
    let mut model = belt_model();
    model.experiment.length_unit = LengthUnit::Metres;
    if let ElementKind::Conveyor { length, .. } = &mut model.elements[1].kind {
        *length = 12.0;
    }
    model.site.paths.insert(
        id("belt"),
        Track::new(
            Path::new(
                Frame::default(),
                vec![Segment::Line {
                    length: 12.0,
                    rise: 0.0,
                }],
            ),
            LengthUnit::Metres,
        ),
    );
    model.site.places.insert(
        id("out"),
        Place::Along {
            path: id("belt"),
            s: 12.0,
        },
    );
    model
        .site
        .places
        .insert(id("in"), Place::At(Frame::new(-1.0, 0.0, 0.0, 0.0)));
    let Ok(loaded) = read(&write_new(&model)) else {
        unreachable!()
    };
    let mut delay = loaded.model.clone();
    delay.elements[1].kind = ElementKind::Delay {
        processing_by: None,
        duration: Dist::Constant(3.0),
    };
    let saved = loaded.opened.save(&delay);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { unreachable!() };
    let text = String::from_utf8_lossy(&saved);
    assert!(!text.contains("stochcraft:path") && !text.contains("path=\"belt\""));
    let Ok(back) = read(&saved) else {
        unreachable!()
    };
    assert_eq!(back.model.site, delay.site.kept(&delay));
    assert_eq!(back.model.site.places.len(), 1);
}

/// A scenario that inherits scenery, saved with its own scenery cleared, says so with an empty
/// scene: reading it back gives none, and the scenario it inherits from keeps its own.
#[test]
fn an_inherited_scene_cleared_is_saved_as_an_empty_scene() {
    use stochcraft_model::{Frame, Scenery};
    let mut model = belt_model();
    model.site.scene.push(Scenery {
        id: "floor".to_owned(),
        kind: "floor".to_owned(),
        at: Frame::default(),
        size: [10.0, 10.0, 0.0],
    });
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    let start = text.find("<bpsim:Scenario id=\"").map(|i| i + 20);
    let parent = start
        .and_then(|i| text[i..].find('"').map(|j| text[i..i + j].to_owned()))
        .unwrap_or_default();
    assert!(!parent.is_empty());
    let text = text.replace(
        "</bpsim:BPSimData>",
        &format!(
            "<bpsim:Scenario id=\"child\" name=\"Child\" inherits=\"{parent}\"><bpsim:ScenarioParameters/></bpsim:Scenario></bpsim:BPSimData>"
        ),
    );
    let Ok(child) = stochcraft_io::read_scenario(text.as_bytes(), Some("child")) else {
        unreachable!()
    };
    assert_eq!(child.model.site.scene.len(), 1, "inherited");
    let mut cleared = child.model.clone();
    cleared.site.scene.clear();
    let saved = child.opened.save(&cleared);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { unreachable!() };
    let back = stochcraft_io::read_scenario(&saved, Some("child")).map(|l| l.model);
    assert_eq!(back.map(|m| m.site.scene.len()), Ok(0));
    let base = stochcraft_io::read_scenario(&saved, Some(parent.as_str())).map(|l| l.model);
    assert_eq!(base.map(|m| m.site.scene.len()), Ok(1));
}

/// A scenario that inherits the fast samplers, saved drawing by inversion again, says so: the
/// default is written there, so reading it back does not inherit the fast samplers again, and the
/// scenario it inherits from keeps its own.
#[test]
fn an_inherited_sampling_set_back_to_inversion_is_saved() {
    use stochcraft_model::DrawMethod;
    let model = showcase();
    assert_eq!(model.experiment.sampling, DrawMethod::Fast);
    let text = String::from_utf8_lossy(&write_new(&model)).into_owned();
    let start = text.find("<bpsim:Scenario id=\"").map(|i| i + 20);
    let parent = start
        .and_then(|i| text[i..].find('"').map(|j| text[i..i + j].to_owned()))
        .unwrap_or_default();
    assert!(!parent.is_empty());
    let text = text.replace(
        "</bpsim:BPSimData>",
        &format!(
            "<bpsim:Scenario id=\"child\" name=\"Child\" inherits=\"{parent}\"><bpsim:ScenarioParameters/></bpsim:Scenario></bpsim:BPSimData>"
        ),
    );
    let Ok(child) = stochcraft_io::read_scenario(text.as_bytes(), Some("child")) else {
        unreachable!()
    };
    assert_eq!(
        child.model.experiment.sampling,
        DrawMethod::Fast,
        "inherited"
    );
    let mut inverse = child.model.clone();
    inverse.experiment.sampling = DrawMethod::Inverse;
    let saved = child.opened.save(&inverse);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { unreachable!() };
    let back = stochcraft_io::read_scenario(&saved, Some("child")).map(|l| l.model);
    assert_eq!(back.map(|m| m.experiment.sampling), Ok(DrawMethod::Inverse));
    let base = stochcraft_io::read_scenario(&saved, Some(parent.as_str())).map(|l| l.model);
    assert_eq!(base.map(|m| m.experiment.sampling), Ok(DrawMethod::Fast));
}

/// A layout in millimetres: the step a typed length may differ by is 0.1 mm there too, and
/// lengths agreeing with the path to within it are the path's.
#[test]
fn a_layout_in_millimetres_takes_lengths_to_a_tenth_of_a_millimetre() {
    use stochcraft_model::{ElementId, Frame, LengthUnit, Path, Segment, Track};
    for (unit, length, typed) in [
        (LengthUnit::Millimetres, 12_000.0, 12_000.04),
        (LengthUnit::Centimetres, 1_200.0, 1_200.004),
    ] {
        let mut model = belt_model();
        model.experiment.length_unit = unit;
        if let ElementKind::Conveyor {
            length: l,
            item_length,
            gap,
            ..
        } = &mut model.elements[1].kind
        {
            *l = typed;
            *item_length = 400.0;
            *gap = 100.0;
        }
        let line = Path::new(Frame::default(), vec![Segment::Line { length, rise: 0.0 }]);
        model
            .site
            .paths
            .insert(ElementId::unchecked("belt"), Track::new(line, unit));
        let Ok(back) = read(&write_new(&model)) else {
            unreachable!()
        };
        let got = match &back.model.elements[1].kind {
            ElementKind::Conveyor { length, .. } => *length,
            _ => f64::NAN,
        };
        assert_eq!(got, length, "{unit:?}: the typed length is the path's");
        let width = back.model.site.paths[&ElementId::unchecked("belt")].width;
        assert!((width - stochcraft_model::site::default_width(unit)).abs() < 1e-9);
    }
}

/// In a file that declares an encoding other than UTF-8, scenery whose id and kind are not ASCII
/// is written as character references, and reads back as it was.
#[test]
fn scenery_in_a_file_that_is_not_utf8_is_written_as_character_references() {
    use stochcraft_model::{Frame, Scenery};
    let text = String::from_utf8_lossy(&write_new(&belt_model()))
        .replace("encoding=\"UTF-8\"", "encoding=\"ISO-8859-1\"");
    let Ok(loaded) = read(text.as_bytes()) else {
        unreachable!()
    };
    let mut model = loaded.model.clone();
    model.site.scene.push(Scenery {
        id: "sol-ø".to_owned(),
        kind: "café".to_owned(),
        at: Frame::default(),
        size: [1.0, 1.0, 0.0],
    });
    let saved = loaded.opened.save(&model);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { unreachable!() };
    assert!(saved.is_ascii(), "the file stays ASCII");
    let back = read(&saved).map(|l| l.model.site.scene);
    assert_eq!(back, Ok(model.site.scene.clone()));
}

/// A job shop's job needs a machine and a worker at once: a shared task with two requirements.
fn job_shop() -> Model {
    let mut m = Builder::new();
    m.pool("machines", 2, &[]);
    m.pool("worker", 2, &[]);
    let src = m.source("jobs", Dist::Exponential { mean: 1.0 }, None);
    let one = |id: &str| {
        stochcraft_model::Requirement::new(vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked(id),
            quantity: 1,
        }])
    };
    let job = m.shared_task_all(
        "job",
        Dist::Exponential { mean: 0.75 },
        vec![one("machines"), one("worker")],
        0.0,
    );
    let out = m.sink("out");
    m.connect(src, job);
    m.connect(job, out);
    m.build(Experiment::default())
}

fn needs_of(m: &Model, id: &str) -> Vec<stochcraft_model::Requirement> {
    m.elements
        .iter()
        .find(|e| e.id.as_str() == id)
        .and_then(|e| match &e.kind {
            ElementKind::SharedTask { needs, .. } => Some(needs.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Each requirement is a resource role of the task (a performer with an id) with its own BPSim
/// selection, and the task has none of its own: written, read back, saved unchanged, edited in
/// place, and back to one requirement in place.
#[test]
fn a_task_needing_several_pools_has_a_performer_for_each() {
    let model = job_shop();
    assert_eq!(model.validate(), vec![]);
    let bytes = write_new(&model);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    for (role, pool) in [("job_need1", "machines"), ("job_need2", "worker")] {
        assert!(
            text.contains(&format!(
                "<bpmn:performer id=\"{role}\">\n        <bpmn:resourceRef>{pool}</bpmn:resourceRef>"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!("<bpsim:ElementParameters elementRef=\"{role}\">")),
            "{text}"
        );
        assert!(
            text.contains(&format!("getResource('{pool}', 1)")),
            "{text}"
        );
    }
    // Only the roles have a selection.
    assert_eq!(text.matches("<bpsim:Selection>").count(), 2, "{text}");
    let Ok(loaded) = read(&bytes) else {
        unreachable!()
    };
    assert!(loaded.notes.is_empty(), "{:#?}", loaded.notes);
    assert_eq!(loaded.model, laid_out(model));
    assert_eq!(loaded.opened.save(&loaded.model), Ok(bytes.clone()));

    // In place: the job now needs both workers.
    let mut edited = loaded.model.clone();
    if let ElementKind::SharedTask { needs, .. } = &mut edited.elements[1].kind
        && let Some(Need::Resource { quantity, .. }) = needs[1].alternatives.first_mut()
    {
        *quantity = 2;
    }
    let saved = loaded.opened.save(&edited);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let saved_text = String::from_utf8_lossy(&saved).into_owned();
    assert!(
        saved_text.contains("getResource('worker', 2)"),
        "{saved_text}"
    );
    let back = read(&saved);
    assert!(
        back.as_ref().is_ok_and(|l| l.notes.is_empty()),
        "{:?}",
        back.as_ref().map(|l| &l.notes)
    );
    assert_eq!(back.map(|l| l.model).ok(), Some(edited.clone()));

    // Back to one requirement in place: the task's own selection, and no role's.
    let mut single = edited.clone();
    if let ElementKind::SharedTask { needs, .. } = &mut single.elements[1].kind {
        needs.truncate(1);
    }
    let saved = loaded.opened.save(&single);
    assert!(saved.is_ok(), "{saved:?}");
    let Ok(saved) = saved else { return };
    let back = read(&saved);
    assert!(back.is_ok(), "{back:?}");
    let Ok(back) = back else { return };
    assert_eq!(needs_of(&back.model, "job"), needs_of(&single, "job"));
}

/// A task with two performers and no selection needs both resources at once: each performer is
/// a requirement of one unit. (Only the first was read before, so the second was dropped.)
#[test]
fn a_task_with_two_performers_and_no_selection_needs_both() {
    let file = r#"<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" id="d" targetNamespace="x">
  <bpmn:resource id="machine" name="Machine"/>
  <bpmn:resource id="worker" name="Worker"/>
  <bpmn:process id="p" isExecutable="false">
    <bpmn:startEvent id="in"><bpmn:outgoing>f1</bpmn:outgoing></bpmn:startEvent>
    <bpmn:task id="job" name="Job">
      <bpmn:incoming>f1</bpmn:incoming>
      <bpmn:outgoing>f2</bpmn:outgoing>
      <bpmn:performer><bpmn:resourceRef>machine</bpmn:resourceRef></bpmn:performer>
      <bpmn:humanPerformer><bpmn:resourceRef>worker</bpmn:resourceRef></bpmn:humanPerformer>
    </bpmn:task>
    <bpmn:endEvent id="out"><bpmn:incoming>f2</bpmn:incoming></bpmn:endEvent>
    <bpmn:sequenceFlow id="f1" sourceRef="in" targetRef="job"/>
    <bpmn:sequenceFlow id="f2" sourceRef="job" targetRef="out"/>
  </bpmn:process>
</bpmn:definitions>"#;
    let Ok(l) = read(file.as_bytes()) else {
        unreachable!()
    };
    let one = |id: &str| {
        stochcraft_model::Requirement::new(vec![Need::Resource {
            id: stochcraft_model::ElementId::unchecked(id),
            quantity: 1,
        }])
    };
    assert_eq!(
        needs_of(&l.model, "job"),
        vec![one("machine"), one("worker")]
    );
    let pools: Vec<&str> = l.model.resources.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(pools, ["machine", "worker"]);
    // Written anew, both are kept.
    let Ok(again) = read(&write_new(&l.model)) else {
        unreachable!()
    };
    assert_eq!(needs_of(&again.model, "job"), needs_of(&l.model, "job"));
}

/// A task with its own selection keeps reading it as one requirement, whatever its performers
/// (StochCraft writes a performer for each pool an alternative names), and a selection of a
/// resource role is read for that role.
#[test]
fn a_task_selection_is_one_requirement_and_a_role_selection_is_its_role_s() {
    let model = able_and_baker();
    let Ok(l) = read(&write_new(&model)) else {
        unreachable!()
    };
    let needs = needs_of(&l.model, "serve");
    assert_eq!(needs.len(), 1);
    assert_eq!(needs[0].alternatives.len(), 2);

    let file = r#"<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:bpsim="http://www.bpsim.org/schemas/2.0" id="d" targetNamespace="x">
  <bpmn:resource id="lathe" name="Lathe"/>
  <bpmn:resource id="mill" name="Mill"/>
  <bpmn:resource id="worker" name="Worker"/>
  <bpmn:process id="p" isExecutable="false">
    <bpmn:startEvent id="in"><bpmn:outgoing>f1</bpmn:outgoing></bpmn:startEvent>
    <bpmn:task id="job" name="Job">
      <bpmn:incoming>f1</bpmn:incoming>
      <bpmn:outgoing>f2</bpmn:outgoing>
      <bpmn:performer id="machine_role"/>
      <bpmn:performer id="worker_role"><bpmn:resourceRef>worker</bpmn:resourceRef></bpmn:performer>
    </bpmn:task>
    <bpmn:endEvent id="out"><bpmn:incoming>f2</bpmn:incoming></bpmn:endEvent>
    <bpmn:sequenceFlow id="f1" sourceRef="in" targetRef="job"/>
    <bpmn:sequenceFlow id="f2" sourceRef="job" targetRef="out"/>
  </bpmn:process>
  <bpmn:relationship type="BPSimData">
    <bpmn:extensionElements>
      <bpsim:BPSimData>
        <bpsim:Scenario id="s">
          <bpsim:ElementParameters elementRef="machine_role">
            <bpsim:ResourceParameters>
              <bpsim:Selection>
                <bpsim:ExpressionParameter value="orResource(getResource('lathe', 1), getResource('mill', 1))"/>
              </bpsim:Selection>
            </bpsim:ResourceParameters>
          </bpsim:ElementParameters>
        </bpsim:Scenario>
      </bpsim:BPSimData>
    </bpmn:extensionElements>
    <bpmn:source>d</bpmn:source>
    <bpmn:target>d</bpmn:target>
  </bpmn:relationship>
</bpmn:definitions>"#;
    let Ok(l) = read(file.as_bytes()) else {
        unreachable!()
    };
    let needs = needs_of(&l.model, "job");
    let ids = |r: &stochcraft_model::Requirement| -> Vec<String> {
        r.alternatives
            .iter()
            .map(|n| match n {
                Need::Resource { id, .. } => id.to_string(),
                Need::Roles { .. } => String::new(),
            })
            .collect()
    };
    assert_eq!(
        needs.iter().map(ids).collect::<Vec<_>>(),
        [
            vec!["lathe".to_owned(), "mill".to_owned()],
            vec!["worker".to_owned()]
        ]
    );
}
