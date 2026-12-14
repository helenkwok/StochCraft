//! The engine through its commands, as the command line, the app and agents use it.

use serde_json::{Value, json};
use stochcraft_engine::{COMMANDS, CommandKind, Engine, ErrorCode, JournalEntry};
use stochcraft_random::{Dist, Rng};

fn ok(e: &mut Engine, command: &str, params: Value) -> Value {
    let r = e.execute(command, params.clone());
    assert!(r.is_ok(), "{command} {params}: {r:?}");
    r.unwrap_or_default()
}

fn err(e: &mut Engine, command: &str, params: Value) -> ErrorCode {
    let r = e.execute(command, params.clone());
    assert!(r.is_err(), "{command} {params} should fail: {r:?}");
    r.err().map_or(ErrorCode::Internal, |e| e.code)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine-tests");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

/// The M/M/1-like help desk most tests start from.
fn help_desk() -> Engine {
    let mut e = Engine::new();
    ok(&mut e, "model.set", COMMANDS[0].example());
    e
}

#[test]
fn catalogue_is_complete_and_its_examples_run_in_order() {
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
    for wanted in [
        "model.new",
        "model.rename",
        "block.add",
        "block.remove",
        "block.set",
        "block.rename",
        "connect",
        "disconnect",
        "experiment.set",
        "run",
        "run.cancel",
        "file.open",
        "file.save",
        "undo",
        "redo",
    ] {
        assert!(names.contains(&wanted), "{wanted} missing");
    }
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "duplicate command names");

    let mut e = Engine::new();
    let mut applied = Vec::new();
    for c in COMMANDS {
        let schema = c.params_schema();
        assert_eq!(schema["type"], "object", "{}: {schema}", c.name);
        assert!(!c.summary.is_empty());
        assert_eq!(c.to_json()["name"], c.name);
        let mut params = c.example();
        if let Some(p) = params.get("path").and_then(Value::as_str) {
            params["path"] = json!(scratch(p).to_string_lossy());
        }
        let r = ok(&mut e, c.name, params);
        applied.push(r["applied"] == true);
    }
    // Queries are not journalled; everything else is, since the last command that started a
    // document (`file.open` and `model.new` start a new journal and are its start record). A
    // sizing or an optimisation that applied its answer is kept as two steps, the analysis and
    // its change (`decisions.set`).
    let mut journalled = 0;
    for (c, applied) in COMMANDS.iter().zip(&applied) {
        if matches!(
            c.name,
            "file.open" | "file.reopen" | "model.new" | "sd.open" | "sd.new" | "agents.open"
        ) {
            journalled = 0;
        } else if c.kind != CommandKind::Query {
            journalled += if *applied { 2 } else { 1 };
        }
    }
    assert_eq!(e.journal().len(), journalled);
}

#[test]
fn schemas_describe_the_parameters() {
    let schema = |name: &str| {
        COMMANDS
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.params_schema())
            .unwrap_or_default()
    };
    let set = schema("block.set");
    assert_eq!(set["required"], json!(["id"]), "{set}");
    assert_eq!(set["additionalProperties"], false);
    assert!(set["properties"]["service"].is_object());
    // The kinds a block can be appear in block.add's schema.
    let add = schema("block.add").to_string();
    for kind in ["source", "server", "delay", "sink"] {
        assert!(add.contains(&format!("\"{kind}\"")), "{kind}: {add}");
    }
}

#[test]
fn every_edit_undoes_exactly_and_redoes_exactly() {
    // Random edits: after each, undo must restore the model before it, and redo the model after.
    let mut rng = Rng::new(2026);
    let kinds = ["source", "server", "delay", "sink"];
    for _ in 0..40 {
        let mut e = help_desk();
        for _ in 0..30 {
            let ids: Vec<String> = e
                .model()
                .elements
                .iter()
                .map(|x| x.id.to_string())
                .collect();
            let flows: Vec<String> = e
                .model()
                .connections
                .iter()
                .map(|x| x.id.to_string())
                .collect();
            let pick = |rng: &mut Rng, v: &[String]| {
                v.get((rng.next_u64() % v.len().max(1) as u64) as usize)
                    .cloned()
                    .unwrap_or_default()
            };
            let names = ["n", "tier", "rush"];
            let (command, params) = match rng.next_u64() % 11 {
                9 => (
                    "property.set",
                    json!({
                        "element": pick(&mut rng, &ids),
                        "name": names[(rng.next_u64() % 3) as usize],
                        "value": {"expression": format!("getProperty('n') + {}", rng.next_u64() % 5)},
                    }),
                ),
                10 => (
                    "property.remove",
                    json!({"element": pick(&mut rng, &ids), "name": names[(rng.next_u64() % 3) as usize]}),
                ),
                0 => (
                    "block.add",
                    json!({"kind": kinds[(rng.next_u64() % 4) as usize], "index": rng.next_u64() % 5}),
                ),
                1 => ("block.remove", json!({"id": pick(&mut rng, &ids)})),
                2 => (
                    "block.rename",
                    json!({"id": pick(&mut rng, &ids), "name": format!("n{}", rng.next_u64() % 100)}),
                ),
                3 => (
                    "connect",
                    json!({"from": pick(&mut rng, &ids), "to": pick(&mut rng, &ids)}),
                ),
                4 => ("disconnect", json!({"id": pick(&mut rng, &flows)})),
                5 => (
                    "experiment.set",
                    json!({"replications": rng.next_u64() % 20, "warmup": (rng.next_u64() % 50) as f64}),
                ),
                6 => (
                    "model.rename",
                    json!({"name": format!("m{}", rng.next_u64() % 9)}),
                ),
                7 => (
                    "block.set",
                    json!({"id": pick(&mut rng, &ids), "capacity": rng.next_u64() % 4}),
                ),
                _ => (
                    "block.set",
                    json!({"id": pick(&mut rng, &ids), "duration": {"type": "constant", "value": 2.5}}),
                ),
            };
            let before = e.model().clone();
            if e.execute(command, params.clone()).is_err() {
                // A refused edit changes nothing.
                assert_eq!(e.model(), &before, "{command} {params}");
                continue;
            }
            let after = e.model().clone();
            ok(&mut e, "undo", json!({}));
            assert_eq!(e.model(), &before, "undo of {command} {params}");
            ok(&mut e, "redo", json!({}));
            assert_eq!(e.model(), &after, "redo of {command} {params}");
        }
        // And all the way back, past the model.set that loaded the help desk.
        while e.execute("undo", json!({})).is_ok() {}
        assert_eq!(e.model(), Engine::new().model());
    }
}

#[test]
fn removing_a_block_and_undoing_restores_its_connections_in_place() {
    let mut e = help_desk();
    let before = e.model().clone();
    ok(&mut e, "block.remove", json!({"id": "desk"}));
    assert!(e.model().connections.is_empty());
    ok(&mut e, "undo", json!({}));
    assert_eq!(e.model(), &before);
}

#[test]
fn a_new_edit_clears_redo_and_history_reports_it() {
    let mut e = help_desk();
    ok(&mut e, "model.rename", json!({"name": "a"}));
    ok(&mut e, "model.rename", json!({"name": "b"}));
    ok(&mut e, "undo", json!({}));
    let h = ok(&mut e, "history", json!({}));
    assert_eq!(h["undo"], json!(["model.set", "model.rename"]));
    assert_eq!(h["redo"], json!(["model.rename"]));
    ok(
        &mut e,
        "block.rename",
        json!({"id": "desk", "name": "Desk"}),
    );
    assert_eq!(err(&mut e, "redo", json!({})), ErrorCode::NothingToRedo);
    let mut fresh = Engine::new();
    assert_eq!(err(&mut fresh, "undo", json!({})), ErrorCode::NothingToUndo);
}

#[test]
fn the_revision_changes_with_the_model_and_only_then() {
    let mut e = help_desk();
    let mut seen = vec![e.revision()];
    let mut changed = |e: &Engine, what: &str| {
        assert!(!seen.contains(&e.revision()), "{what}: {}", e.revision());
        seen.push(e.revision());
    };
    ok(&mut e, "model.rename", json!({"name": "a"}));
    changed(&e, "an edit");
    ok(&mut e, "undo", json!({}));
    changed(&e, "undo");
    ok(&mut e, "redo", json!({}));
    changed(&e, "redo");
    // Undo then a new edit leaves as many steps as before, but another revision.
    ok(&mut e, "undo", json!({}));
    changed(&e, "undo");
    ok(&mut e, "model.rename", json!({"name": "b"}));
    changed(&e, "a new edit");
    ok(&mut e, "model.new", json!({}));
    changed(&e, "a new model");
    let path = scratch("revision.bpmn");
    ok(&mut e, "file.save", json!({"path": path.to_string_lossy()}));
    let before = e.revision();
    ok(&mut e, "file.open", json!({"path": path.to_string_lossy()}));
    assert_ne!(e.revision(), before, "an opened model");

    // Queries and refused commands leave it.
    let before = e.revision();
    ok(&mut e, "model.get", json!({}));
    ok(&mut e, "model.validate", json!({}));
    ok(&mut e, "history", json!({}));
    err(&mut e, "block.remove", json!({"id": "nowhere"}));
    assert_eq!(e.revision(), before);
}

#[test]
fn the_journal_replays_to_the_same_model() {
    let mut e = help_desk();
    ok(&mut e, "block.add", json!({"kind": "delay", "id": "walk"}));
    ok(&mut e, "disconnect", json!({"from": "desk", "to": "exit"}));
    ok(&mut e, "connect", json!({"from": "desk", "to": "walk"}));
    ok(&mut e, "connect", json!({"from": "walk", "to": "exit"}));
    ok(&mut e, "experiment.set", json!({"seed": 7}));
    ok(&mut e, "undo", json!({}));
    ok(
        &mut e,
        "block.set",
        json!({"id": "walk", "duration": {"type": "uniform", "min": 1.0, "max": 3.0}}),
    );
    ok(&mut e, "model.get", json!({})); // a query: not journalled
    // The journal survives a trip through JSON, as a script file would.
    let script: Vec<JournalEntry> =
        serde_json::from_str(&serde_json::to_string(e.journal()).unwrap_or_default())
            .unwrap_or_default();
    assert_eq!(script.len(), 8);
    let mut again = Engine::new();
    let replayed = again.replay(&script);
    assert!(replayed.is_ok(), "{replayed:?}");
    assert_eq!(again.model(), e.model());
    assert_eq!(again.journal(), e.journal());
    // A failing step stops the replay and says which.
    let bad = vec![
        JournalEntry {
            command: "model.rename".into(),
            params: json!({"name": "x"}),
        },
        JournalEntry {
            command: "block.remove".into(),
            params: json!({"id": "nope"}),
        },
    ];
    let r = Engine::new().replay(&bad);
    assert!(
        r.as_ref()
            .is_err_and(|e| e.index == 1 && e.error.code == ErrorCode::NotFound),
        "{r:?}"
    );
}

#[test]
fn bad_commands_are_refused_without_changing_anything() {
    let mut e = help_desk();
    let before = e.model().clone();
    assert_eq!(
        err(&mut e, "block.explode", json!({})),
        ErrorCode::UnknownCommand
    );
    // A misspelt parameter is an error, not silently ignored.
    for params in [
        json!({"kind": "server", "capcity": 2}),
        json!({"kind": "server", "duration": {"type": "constant", "value": 1.0}}),
        json!({"kind": "teleporter"}),
        json!({"kind": "sink", "id": "desk"}),
        json!({"kind": "sink", "id": "9lives"}),
    ] {
        let code = err(&mut e, "block.add", params.clone());
        assert!(
            matches!(code, ErrorCode::InvalidParams | ErrorCode::Conflict),
            "{params}: {code:?}"
        );
    }
    assert_eq!(
        err(&mut e, "block.set", json!({"id": "desk", "srevice": 1})),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "capacity": 2})
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(&mut e, "block.set", json!({"id": "desk"})),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(&mut e, "block.set", json!({"id": "ghost", "capacity": 2})),
        ErrorCode::NotFound
    );
    assert_eq!(
        err(&mut e, "connect", json!({"from": "desk", "to": "ghost"})),
        ErrorCode::NotFound
    );
    assert_eq!(
        err(
            &mut e,
            "connect",
            json!({"from": "desk", "to": "exit", "id": "desk"})
        ),
        ErrorCode::Conflict
    );
    assert_eq!(
        err(&mut e, "disconnect", json!({"from": "desk"})),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(&mut e, "experiment.set", json!({})),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "model.set",
            json!({"model": {"elements": [{"id": "a", "kind": "sink", "colour": 1}]}})
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(e.model(), &before);
    // Each error carries a stable code and a message.
    let r = e.execute("block.remove", json!({"id": "ghost"}));
    assert_eq!(
        r.err().map(|e| e.to_json()),
        Some(json!({"code": "not_found", "message": "no element with id `ghost`"}))
    );
}

#[test]
fn block_set_changes_only_what_is_given() {
    let mut e = help_desk();
    ok(&mut e, "block.set", json!({"id": "arrivals", "limit": 5}));
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "service": {"type": "erlang", "mean": 1.5, "k": 3}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(m["elements"][0]["limit"], 5);
    assert_eq!(
        m["elements"][0]["interarrival"],
        json!({"type": "exponential", "mean": 2.0})
    );
    assert_eq!(m["elements"][1]["capacity"], 1);
    assert_eq!(
        m["elements"][1]["service"],
        json!({"type": "erlang", "mean": 1.5, "k": 3})
    );
    // `null` removes the limit.
    ok(
        &mut e,
        "block.set",
        json!({"id": "arrivals", "limit": null}),
    );
    assert_eq!(
        ok(&mut e, "model.get", json!({}))["elements"][0]["limit"],
        Value::Null
    );
}

#[test]
fn ids_are_generated_when_not_given() {
    let mut e = Engine::new();
    assert_eq!(
        ok(&mut e, "block.add", json!({"kind": "server"}))["id"],
        "server-1"
    );
    assert_eq!(
        ok(&mut e, "block.add", json!({"kind": "server"}))["id"],
        "server-2"
    );
    ok(&mut e, "block.add", json!({"kind": "sink", "id": "out"}));
    assert_eq!(
        ok(&mut e, "connect", json!({"from": "server-1", "to": "out"}))["id"],
        "flow-1"
    );
    // The name defaults to the id.
    assert_eq!(e.model().elements[0].name, "server-1");
}

#[test]
fn validate_reports_problems_with_codes() {
    let mut e = Engine::new();
    ok(
        &mut e,
        "block.add",
        json!({"kind": "server", "id": "m", "capacity": 0}),
    );
    let v = ok(&mut e, "model.validate", json!({}));
    let codes: Vec<&str> = v["diagnostics"]
        .as_array()
        .map(|a| a.iter().filter_map(|d| d["code"].as_str()).collect())
        .unwrap_or_default();
    for c in ["zero_capacity", "no_source", "no_output"] {
        assert!(codes.contains(&c), "{c}: {v}");
    }
    // A model with errors cannot run, and says why.
    let r = e.execute("run", json!({}));
    let r = r.err();
    assert_eq!(r.as_ref().map(|e| e.code), Some(ErrorCode::InvalidModel));
    assert!(
        r.and_then(|e| e.details)
            .is_some_and(|d| d.as_array().is_some_and(|a| !a.is_empty()))
    );
}

fn utilisation(results: &Value) -> Value {
    results["elements"][1]["metrics"]["utilisation"].clone()
}

#[test]
fn runs_give_the_same_results_at_once_on_threads_and_in_slices() {
    let mut e = help_desk();
    let now = ok(&mut e, "run", json!({"replications": 8, "threads": 1}));
    assert_eq!(now["replications"], 8);
    assert_eq!(now["elements"][1]["id"], "desk");
    assert_eq!(utilisation(&now)["n"], 8);
    let threaded = ok(&mut e, "run", json!({"replications": 8, "threads": 3}));
    assert_eq!(now, threaded);

    ok(
        &mut e,
        "run.start",
        json!({"replications": 8, "mode": "slices"}),
    );
    let mut status = json!({});
    let mut polls = 0;
    while status["state"] != "finished" {
        status = ok(&mut e, "run.status", json!({"step": 3}));
        polls += 1;
        assert!(polls < 10, "{status}");
    }
    assert_eq!(polls, 3, "8 replications, 3 at a time");
    assert_eq!(status["result"], now);

    ok(
        &mut e,
        "run.start",
        json!({"replications": 8, "mode": "threads", "threads": 2}),
    );
    let mut status = json!({});
    for _ in 0..10_000 {
        status = ok(&mut e, "run.status", json!({}));
        if status["state"] != "running" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(status["state"], "finished", "{status}");
    assert_eq!(status["result"], now);
}

#[test]
fn background_runs_report_progress_and_can_be_cancelled() {
    let mut e = help_desk();
    assert_eq!(ok(&mut e, "run.status", json!({}))["state"], "idle");
    let started = ok(
        &mut e,
        "run.start",
        json!({"replications": 5, "mode": "slices"}),
    );
    assert_eq!(
        (
            started["state"].clone(),
            started["done"].clone(),
            started["total"].clone()
        ),
        (json!("running"), json!(0), json!(5))
    );
    assert_eq!(ok(&mut e, "run.status", json!({"step": 2}))["done"], 2);
    // One run at a time.
    assert_eq!(err(&mut e, "run.start", json!({})), ErrorCode::Conflict);
    let cancelled = ok(&mut e, "run.cancel", json!({}));
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(cancelled["error"]["code"], "cancelled");

    // Threads: a long run, cancelled almost at once, stops well short of the end.
    ok(&mut e, "experiment.set", json!({"duration": 20_000.0}));
    ok(
        &mut e,
        "run.start",
        json!({"replications": 100_000, "mode": "threads", "threads": 2}),
    );
    let cancelled = ok(&mut e, "run.cancel", json!({}));
    assert_eq!(cancelled["state"], "cancelled", "{cancelled}");
    // A new run can start after a cancelled one, and edits made meanwhile do not affect it.
    ok(
        &mut e,
        "run.start",
        json!({"replications": 2, "mode": "slices"}),
    );
    ok(&mut e, "experiment.set", json!({"duration": 1.0}));
    assert_eq!(
        ok(&mut e, "run.status", json!({"step": 2, "events": u64::MAX}))["result"]["duration"],
        20_000.0
    );
}

/// Runs `f` on a thread of its own and returns what it gives, or `None` after `secs` seconds, so
/// that a run that never ends fails its test instead of hanging the suite.
fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(secs)).ok()
}

/// One entity, arriving at 1, is worked in no time and always sent back by the gateway after
/// it: it goes round for ever while simulated time stays at 1 (#49).
fn zero_time_loop() -> Engine {
    let mut m = stochcraft_blocks::Builder::new();
    let arrivals = m.source("arrivals", Dist::Constant(1.0), Some(1));
    let work = m.server("work", 1, Dist::Constant(0.0));
    let check = m.exclusive("check");
    let done = m.sink("done");
    m.connect(arrivals, work);
    m.connect(work, check);
    m.route(check, work, Some(1.0), None);
    m.route(check, done, Some(0.0), None);
    Engine::with_model(m.build(stochcraft_model::Experiment::default()))
}

/// The error a run of the zero-time loop must stop with: `time_stopped`, at time 1, naming an
/// element of the loop.
fn assert_time_stopped(error: &Value) {
    assert_eq!(error["code"], "time_stopped", "{error}");
    assert_eq!(error["details"]["time"], 1.0, "{error}");
    let at = error["details"]["at"].as_str();
    assert!(matches!(at, Some("work" | "check")), "{error}");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains("stopped moving at 1"), "{error}");
}

#[test]
fn a_run_where_time_stops_moving_ends_with_an_error_at_once() {
    let r = within(300, || {
        let mut e = zero_time_loop();
        e.execute("run", json!({"replications": 4, "threads": 2}))
    });
    assert!(r.is_some(), "the run did not end");
    let error = r.and_then(Result::err).map(|e| e.to_json());
    assert_time_stopped(&error.unwrap_or_default());
}

#[test]
fn a_run_where_time_stops_moving_ends_with_an_error_in_slices() {
    let status = within(300, || {
        let mut e = zero_time_loop();
        ok(
            &mut e,
            "run.start",
            json!({"replications": 3, "mode": "slices"}),
        );
        // The stuck-time limit counts across slices, so the run ends after enough of them.
        let mut status = json!({"state": "running"});
        while status["state"] == "running" {
            status = ok(
                &mut e,
                "run.status",
                json!({"step": 1, "events": 1_000_000}),
            );
        }
        status
    });
    assert!(status.is_some(), "the run did not end");
    let status = status.unwrap_or_default();
    assert_eq!(status["state"], "failed", "{status}");
    assert_time_stopped(&status["error"]);
}

/// Cancelling reaches into a replication that is running: one that would take far too long
/// stops soon after.
#[test]
fn cancel_stops_a_replication_while_it_runs() {
    let status = within(60, || {
        let mut e = help_desk();
        ok(&mut e, "experiment.set", json!({"duration": 1e11}));
        ok(
            &mut e,
            "run.start",
            json!({"replications": 2, "mode": "threads", "threads": 2}),
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
        ok(&mut e, "run.cancel", json!({}))
    });
    assert!(status.is_some(), "cancel did not return");
    let status = status.unwrap_or_default();
    assert_eq!(status["state"], "cancelled", "{status}");
}

#[test]
fn saving_replaces_the_file_instead_of_overwriting_it() {
    // A second name (hard link) for the same file shows whether saving wrote into the file in
    // place (it would see the new content) or wrote a new file and renamed it over the old name,
    // so a crash or a full disk can never leave the user's file half written.
    let dir = scratch("atomic");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("model.bpmn");
    let other_name = dir.join("other-name.bpmn");
    let mut e = help_desk();
    ok(&mut e, "file.save", json!({"path": path.to_string_lossy()}));
    let first = std::fs::read(&path).unwrap_or_default();
    if std::fs::hard_link(&path, &other_name).is_err() {
        // A file system without hard links cannot tell; nothing to check here.
        return;
    }
    ok(&mut e, "model.rename", json!({"name": "Renamed"}));
    ok(&mut e, "file.save", json!({}));
    let second = std::fs::read(&path).unwrap_or_default();
    assert!(second != first, "the save changed nothing");
    assert!(
        std::fs::read(&other_name).unwrap_or_default() == first,
        "the file was written in place"
    );
    // Nothing is left beside the file.
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["model.bpmn", "other-name.bpmn"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_open_save_and_track_changes() {
    let path = scratch("files.bpmn");
    let path_s = path.to_string_lossy().to_string();
    let mut e = help_desk();
    assert!(e.is_dirty());
    assert_eq!(
        err(&mut e, "file.save", json!({})),
        ErrorCode::InvalidParams
    );
    let saved = ok(&mut e, "file.save", json!({"path": path_s}));
    assert_eq!(saved["format"], "bpmn");
    assert!(!e.is_dirty());
    let written = std::fs::read(&path).unwrap_or_default();

    let mut f = Engine::new();
    ok(&mut f, "model.rename", json!({"name": "to be replaced"}));
    let opened = ok(&mut f, "file.open", json!({"path": path_s}));
    assert_eq!(opened["format"], "bpmn");
    assert_eq!(opened["diagnostics"], json!([]));
    assert_eq!(f.model(), e.model(), "what was saved is what opens");
    // Opening a file starts a new history.
    assert_eq!(err(&mut f, "undo", json!({})), ErrorCode::NothingToUndo);
    assert_eq!(f.path(), Some(path_s.as_str()));
    // Saved unchanged: the same bytes.
    ok(&mut f, "file.save", json!({}));
    assert_eq!(std::fs::read(&path).unwrap_or_default(), written);
    // Edited: the changes are written into the opened file.
    ok(&mut f, "block.set", json!({"id": "desk", "capacity": 3}));
    ok(&mut f, "block.add", json!({"kind": "delay", "id": "walk"}));
    ok(&mut f, "disconnect", json!({"from": "desk", "to": "exit"}));
    ok(&mut f, "connect", json!({"from": "desk", "to": "walk"}));
    ok(&mut f, "connect", json!({"from": "walk", "to": "exit"}));
    assert!(f.is_dirty());
    ok(&mut f, "file.save", json!({}));
    assert!(!f.is_dirty());
    let mut g = Engine::new();
    ok(&mut g, "file.open", json!({"path": path_s}));
    assert_eq!(g.model(), f.model());
    // An edit that cannot go into the file is refused with the reason; `as_new` still saves.
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let copy = scratch("mm1-copy.bpmn");
    let _ = std::fs::copy(&mm1, &copy);
    // A new time unit saves into the file: values with their own unit are rescaled.
    let mut h = Engine::new();
    ok(&mut h, "file.open", json!({"path": copy.to_string_lossy()}));
    ok(&mut h, "experiment.set", json!({"time_unit": "hour"}));
    ok(&mut h, "file.save", json!({}));
    let mut g2 = Engine::new();
    ok(
        &mut g2,
        "file.open",
        json!({"path": copy.to_string_lossy()}),
    );
    assert_eq!(g2.model(), h.model());
    // But not in a scenario that takes those values from another one.
    let _ = std::fs::copy(&mm1, &copy);
    let mut h = Engine::new();
    ok(
        &mut h,
        "file.open",
        json!({"path": copy.to_string_lossy(), "scenario": "two-clerks"}),
    );
    ok(&mut h, "experiment.set", json!({"time_unit": "hour"}));
    let refused = h.execute("file.save", json!({}));
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.code == ErrorCode::Unsupported && e.message.contains("as_new")),
        "{refused:?}"
    );
    // The command's `as_new` hint is the command line's: an app gives the reason alone.
    let reason = h.save_bytes(false).err();
    assert!(
        reason
            .as_ref()
            .is_some_and(|e| e.code == ErrorCode::Unsupported
                && e.message.contains("time unit cannot change")
                && !e.message.contains("as_new")),
        "{reason:?}"
    );
    assert_eq!(h.format(), Some("bpmn"));
    ok(
        &mut h,
        "file.save",
        json!({"as_new": true, "allow_loss": true}),
    );
    // Undoing back to the saved model is clean again.
    ok(&mut f, "undo", json!({}));
    assert!(f.is_dirty());
    ok(&mut f, "redo", json!({}));
    assert!(!f.is_dirty());

    assert_eq!(
        err(
            &mut g,
            "file.open",
            json!({"path": scratch("missing.bpmn").to_string_lossy()})
        ),
        ErrorCode::Io
    );
    let junk = scratch("junk.bpmn");
    let _ = std::fs::write(&junk, b"not xml");
    assert_eq!(
        err(&mut g, "file.open", json!({"path": junk.to_string_lossy()})),
        ErrorCode::BadFile
    );
}

/// A scenario that inherits from another comes with that one's model, which edits leave as the
/// file has it; one that inherits from none has none, nor has a new model.
#[test]
fn an_inheriting_scenario_comes_with_the_model_it_inherits_from() {
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let path = json!(mm1.to_string_lossy());
    let capacity = |m: Option<&stochcraft_model::Model>| {
        m.map(stochcraft_engine::wire::model).and_then(|w| {
            w["elements"]
                .as_array()?
                .iter()
                .find(|e| e["id"] == "serve")
                .map(|e| e["capacity"].clone())
        })
    };
    let mut e = Engine::new();
    ok(
        &mut e,
        "file.open",
        json!({"path": path, "scenario": "two-clerks"}),
    );
    assert_eq!(capacity(Some(e.model())), Some(json!(2)));
    assert_eq!(capacity(e.inherited_model()), Some(json!(1)));
    ok(&mut e, "block.set", json!({"id": "serve", "capacity": 3}));
    assert_eq!(capacity(Some(e.model())), Some(json!(3)));
    assert_eq!(capacity(e.inherited_model()), Some(json!(1)));

    // Put back to the inherited value (the window's reset) and saved, it reads back so.
    let copy = scratch("mm1-reset-to-inherited.bpmn");
    let _ = std::fs::copy(&mm1, &copy);
    let saved = json!(copy.to_string_lossy());
    let mut r = Engine::new();
    ok(
        &mut r,
        "file.open",
        json!({"path": saved, "scenario": "two-clerks"}),
    );
    ok(&mut r, "block.set", json!({"id": "serve", "capacity": 1}));
    ok(&mut r, "file.save", json!({}));
    let mut again = Engine::new();
    ok(
        &mut again,
        "file.open",
        json!({"path": saved, "scenario": "two-clerks"}),
    );
    assert_eq!(capacity(Some(again.model())), Some(json!(1)));
    assert_eq!(capacity(again.inherited_model()), Some(json!(1)));

    let mut b = Engine::new();
    ok(
        &mut b,
        "file.open",
        json!({"path": path, "scenario": "base"}),
    );
    assert!(b.inherited_model().is_none());
    ok(&mut b, "model.new", json!({}));
    assert!(b.inherited_model().is_none());
}

#[test]
fn saving_again_writes_into_the_opened_scenario() {
    // mm1.bpmn has "base" and "two-clerks", which inherits from it.
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let copy = scratch("mm1-two-saves.bpmn");
    let _ = std::fs::copy(&mm1, &copy);
    let path = json!(copy.to_string_lossy());
    let reps = |scenario: &str| {
        let mut r = Engine::new();
        ok(
            &mut r,
            "file.open",
            json!({"path": path, "scenario": scenario}),
        );
        r.model().experiment.replications
    };
    let base = reps("base");

    let mut e = Engine::new();
    ok(
        &mut e,
        "file.open",
        json!({"path": path, "scenario": "two-clerks"}),
    );
    ok(&mut e, "experiment.set", json!({"replications": base + 5}));
    ok(&mut e, "file.save", json!({}));
    ok(&mut e, "experiment.set", json!({"replications": base + 7}));
    ok(&mut e, "file.save", json!({}));
    assert_eq!(reps("two-clerks"), base + 7);
    assert_eq!(reps("base"), base, "the other scenario is untouched");
    // Saved again unchanged: the same bytes.
    let written = std::fs::read(&copy).unwrap_or_default();
    ok(&mut e, "file.save", json!({}));
    assert_eq!(std::fs::read(&copy).unwrap_or_default(), written);
}

#[test]
fn new_ids_avoid_the_ids_an_opened_file_uses() {
    // mm1.bpmn with an element StochCraft keeps but does not model, under the id the engine
    // would give the next delay.
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let text = std::fs::read_to_string(&mm1).unwrap_or_default().replace(
        r#"<semantic:resource id="clerk" name="Clerk"/>"#,
        r#"<semantic:resource id="clerk" name="Clerk"/>
  <semantic:dataStore id="delay-1" name="Records"/>"#,
    );
    let copy = scratch("mm1-ids.bpmn");
    let _ = std::fs::write(&copy, text);
    let mut e = Engine::new();
    ok(&mut e, "file.open", json!({"path": copy.to_string_lossy()}));
    let delay = json!({"kind": "delay", "duration": {"type": "constant", "value": 1.0}});
    // Ids given that the file already uses (a resource of one task, a scenario, the process)
    // are refused.
    for taken in ["clerk", "two-clerks", "p1", "delay-1"] {
        let mut p = delay.clone();
        p["id"] = json!(taken);
        assert_eq!(err(&mut e, "block.add", p), ErrorCode::Conflict, "{taken}");
    }
    assert_eq!(
        err(
            &mut e,
            "resource.add",
            json!({"id": "clerk", "quantity": 1})
        ),
        ErrorCode::Conflict
    );
    // A generated id skips them, and the model saves.
    let added = ok(&mut e, "block.add", delay);
    assert_eq!(added["id"], json!("delay-2"), "{added}");
    ok(&mut e, "file.save", json!({}));
}

#[test]
fn the_committed_test_models_open_and_run() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models");
    for name in ["mm1.bpmn", "tandem.xpdl", "case-a.bpmn"] {
        let mut e = Engine::new();
        let opened = ok(
            &mut e,
            "file.open",
            json!({"path": root.join(name).to_string_lossy()}),
        );
        assert!(
            opened["scenarios"]
                .as_array()
                .is_some_and(|s| !s.is_empty()),
            "{opened}"
        );
        let r = ok(&mut e, "run", json!({"replications": 3}));
        assert_eq!(r["replications"], 3, "{name}");
    }
}

#[test]
fn results_carry_a_run_record() {
    let mut e = help_desk();
    let r = ok(&mut e, "run", json!({"replications": 3, "seed": 9}));
    let rec = &r["record"];
    assert_eq!(rec["seed"], 9);
    assert_eq!(rec["replications"], 3);
    assert_eq!(rec["warmup"], 60.0);
    assert_eq!(rec["file"], Value::Null);
    assert!(
        rec["uncertainty"]
            .as_str()
            .is_some_and(|u| u.contains("95%"))
    );
    let digest = rec["model_digest"].as_str().unwrap_or_default().to_owned();
    assert!(
        digest.starts_with("sha256:") && digest.len() == 7 + 64,
        "{digest}"
    );
    // The digest follows the model, not the run.
    let again = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(again["record"]["model_digest"], json!(digest));
    ok(&mut e, "block.set", json!({"id": "desk", "capacity": 2}));
    let changed = ok(&mut e, "run", json!({"replications": 2}));
    assert_ne!(changed["record"]["model_digest"], json!(digest));
    // From a file: its name, scenario and what was noted when reading it.
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let mut f = Engine::new();
    let opened = ok(&mut f, "file.open", json!({"path": mm1.to_string_lossy()}));
    let r = ok(&mut f, "run", json!({"replications": 2}));
    assert_eq!(r["record"]["scenario"], "base");
    assert_eq!(r["record"]["format"], "bpmn");
    assert_eq!(r["record"]["unsaved_changes"], false);
    assert!(r["record"]["file_notes"].is_array(), "{r}");
    assert_eq!(r["record"]["file_notes"], opened["notes"]);
}

#[test]
fn properties_are_set_listed_run_saved_and_undone() {
    let mut e = help_desk();
    let plain = e.model().clone();
    ok(
        &mut e,
        "property.set",
        json!({"element": "arrivals", "name": "issues", "type": "long", "value": {"number": 3}}),
    );
    ok(
        &mut e,
        "property.set",
        json!({"element": "desk", "name": "issues", "value": {"expression": "getProperty('issues') - 1"}}),
    );
    ok(
        &mut e,
        "property.set",
        json!({"element": "exit", "name": "done", "value": {"expression": "getProperty('issues') = 2"}}),
    );
    // Replacing a value keeps the declared type unless a new one (or null) is given.
    ok(
        &mut e,
        "property.set",
        json!({"element": "arrivals", "name": "issues", "value": {"number": 3}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(
        m["elements"][0]["properties"],
        json!([{"name": "issues", "type": "long", "value": {"number": 3.0}}])
    );
    assert_eq!(
        ok(&mut e, "property.list", json!({})),
        json!({"properties": [
            {"name": "done", "type": "boolean", "set_by": ["exit"]},
            {"name": "issues", "type": "long", "set_by": ["arrivals", "desk"]},
        ]})
    );

    // Results carry the mean value each element assigned.
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let element = |id: &str| {
        r["elements"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["id"] == id))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(element("arrivals")["properties"]["issues"]["mean"], 3.0);
    assert_eq!(element("desk")["properties"]["issues"]["mean"], 2.0);
    assert_eq!(element("exit")["properties"]["done"]["mean"], 1.0);

    // Saved and opened again, the model is the same.
    let path = scratch("properties.bpmn");
    let path = path.to_string_lossy();
    ok(&mut e, "file.save", json!({"path": path}));
    let saved = e.model().clone();
    let mut again = Engine::new();
    ok(&mut again, "file.open", json!({"path": path}));
    assert_eq!(again.model(), &saved);

    // A bad expression stops the run with its position.
    ok(
        &mut e,
        "property.set",
        json!({"element": "desk", "name": "issues", "value": {"expression": "getProperty('issues') -"}}),
    );
    let failed = e.execute("run", json!({}));
    let details = failed.err().and_then(|f| f.details).unwrap_or_default();
    assert_eq!(details[0]["code"], "bad_expression", "{details}");
    assert_eq!(
        err(
            &mut e,
            "property.remove",
            json!({"element": "desk", "name": "nothing"})
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        err(
            &mut e,
            "property.set",
            json!({"element": "desk", "name": "x", "value": {"number": 1}, "colour": "red"})
        ),
        ErrorCode::InvalidParams
    );

    // Every change undoes exactly.
    ok(
        &mut e,
        "property.remove",
        json!({"element": "exit", "name": "done"}),
    );
    for _ in 0..6 {
        ok(&mut e, "undo", json!({}));
    }
    // Saving gave the shapes their places in the file; that is not an edit to undo.
    let mut plain = plain.clone();
    plain.layout = e.model().layout.clone();
    assert_eq!(e.model(), &plain);
    assert!(
        ok(&mut e, "model.get", json!({}))["elements"][0]
            .get("properties")
            .is_none(),
        "no properties, no key: models without properties read as before"
    );
}

#[test]
fn gateways_route_by_probability_and_condition_and_undo() {
    let mut e = help_desk();
    let before = ok(&mut e, "model.get", json!({}));
    // A gateway after the desk: most leave, some go back for a second look.
    ok(
        &mut e,
        "disconnect",
        json!({ "from": "desk", "to": "exit" }),
    );
    let g = ok(
        &mut e,
        "block.add",
        json!({ "kind": "exclusive_gateway", "id": "check" }),
    );
    assert_eq!(g["id"], "check");
    ok(&mut e, "connect", json!({ "from": "desk", "to": "check" }));
    let back = ok(
        &mut e,
        "connect",
        json!({ "from": "check", "to": "desk", "id": "again", "probability": 0.2 }),
    );
    assert_eq!(back["id"], "again");
    ok(
        &mut e,
        "connect",
        json!({ "from": "check", "to": "exit", "id": "done" }),
    );
    let diagnostics = ok(&mut e, "model.validate", json!({}));
    assert_eq!(diagnostics["diagnostics"], json!([]), "{diagnostics}");

    // flow.set: one parameter at a time, `null` clears, and each is one undo step.
    ok(
        &mut e,
        "flow.set",
        json!({ "id": "done", "probability": 0.8 }),
    );
    ok(
        &mut e,
        "flow.set",
        json!({ "id": "again", "condition": "getProperty('x') > 1", "probability": null }),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let flow = |id: &str| {
        m["connections"]
            .as_array()
            .and_then(|cs| cs.iter().find(|c| c["id"] == id).cloned())
            .unwrap_or_default()
    };
    assert_eq!(
        flow("again"),
        json!({ "id": "again", "from": "check", "to": "desk", "condition": "getProperty('x') > 1" })
    );
    assert_eq!(flow("done")["probability"], 0.8);
    let codes: Vec<Value> = ok(&mut e, "model.validate", json!({}))["diagnostics"]
        .as_array()
        .map(|d| d.iter().map(|x| x["code"].clone()).collect())
        .unwrap_or_default();
    // Routing by condition now: the probability is ignored, the property is unknown, and there
    // is no default.
    for want in ["unknown_property", "routing_ignored", "no_default"] {
        assert!(codes.contains(&json!(want)), "{want} in {codes:?}");
    }
    ok(
        &mut e,
        "block.set",
        json!({ "id": "check", "default": "done" }),
    );
    assert_eq!(
        ok(&mut e, "model.get", json!({}))["elements"][3],
        json!({ "id": "check", "name": "check", "kind": "exclusive_gateway", "default": "done" })
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({ "id": "desk", "default": "done" })
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "flow.set",
            json!({ "id": "nope", "probability": 0.5 })
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        err(&mut e, "flow.set", json!({ "id": "done" })),
        ErrorCode::InvalidParams
    );

    let label = |e: &mut Engine| ok(e, "undo", json!({}))["undone"].clone();
    assert_eq!(label(&mut e), "block.set");
    assert_eq!(label(&mut e), "flow.set");
    // Undoing restored the probability and removed the condition.
    let again = ok(&mut e, "model.get", json!({}))["connections"]
        .as_array()
        .and_then(|cs| cs.iter().find(|c| c["id"] == "again").cloned())
        .unwrap_or_default();
    assert_eq!(
        again,
        json!({ "id": "again", "from": "check", "to": "desk", "probability": 0.2 })
    );
    for _ in 0..6 {
        ok(&mut e, "undo", json!({}));
    }
    assert_eq!(ok(&mut e, "model.get", json!({})), before);

    // A parallel gateway runs: every entity is copied to both sinks.
    let mut e = help_desk();
    ok(
        &mut e,
        "disconnect",
        json!({ "from": "desk", "to": "exit" }),
    );
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "parallel_gateway", "id": "copy" }),
    );
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "sink", "id": "archive" }),
    );
    ok(&mut e, "connect", json!({ "from": "desk", "to": "copy" }));
    ok(&mut e, "connect", json!({ "from": "copy", "to": "exit" }));
    ok(
        &mut e,
        "connect",
        json!({ "from": "copy", "to": "archive" }),
    );
    let r = ok(&mut e, "run", json!({ "replications": 2 }));
    let count = |id: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .map(|x| x["metrics"]["entered"]["mean"].clone())
            .unwrap_or_default()
    };
    assert_eq!(count("exit"), count("archive"));
    assert_eq!(
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "copy"))
            .map(|x| x["kind"].clone()),
        Some(json!("parallel_gateway"))
    );
}

#[test]
fn finite_buffers_are_set_undone_and_reported() {
    let mut e = help_desk();
    let before = ok(&mut e, "model.get", json!({}));
    // A model without buffers has no `queue_capacity` key: model JSON is as before.
    assert!(
        before["elements"][1].get("queue_capacity").is_none(),
        "{before}"
    );
    let plain = ok(&mut e, "run", json!({"replications": 2, "threads": 1}));
    assert!(
        plain["elements"][1]["metrics"]
            .get("loss_probability")
            .is_none()
    );

    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": 0}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(m["elements"][1]["queue_capacity"], 0);
    assert_eq!(m["elements"][1]["capacity"], 1);
    let r = ok(&mut e, "run", json!({"replications": 2, "threads": 1}));
    let metrics = &r["elements"][1]["metrics"];
    // With no waiting room the desk is an Erlang loss system: B(1, 0.75) = 0.75 / 1.75.
    let loss = metrics["loss_probability"]["mean"].as_f64().unwrap_or(-1.0);
    assert!((loss - 0.75 / 1.75).abs() < 0.03, "{metrics}");
    assert!(
        metrics["lost"]["mean"].as_f64().unwrap_or(0.0) > 0.0,
        "{metrics}"
    );
    assert!(
        r["metrics"]
            .as_array()
            .is_some_and(|m| m.contains(&json!("blocking_probability")))
    );

    // Undo restores the model exactly; redo brings the buffer back; null removes it.
    ok(&mut e, "undo", json!({}));
    assert_eq!(ok(&mut e, "model.get", json!({})), before);
    ok(&mut e, "redo", json!({}));
    assert_eq!(ok(&mut e, "model.get", json!({})), m);
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": null}),
    );
    assert_eq!(ok(&mut e, "model.get", json!({})), before);

    // Only servers have a buffer; a negative capacity is refused.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "exit", "queue_capacity": 2})
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "queue_capacity": -1})
        ),
        ErrorCode::InvalidParams
    );
    // block.add and model.set take it with the other server parameters.
    ok(
        &mut e,
        "block.add",
        json!({"kind": "server", "id": "second", "queue_capacity": 3}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let second = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|el| el["id"] == "second"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(second["queue_capacity"], 3, "{m}");
    assert_eq!(
        err(
            &mut e,
            "block.add",
            json!({"kind": "delay", "id": "walk", "queue_capacity": 3}),
        ),
        ErrorCode::InvalidParams
    );
    ok(&mut e, "model.set", json!({ "model": m }));
    assert_eq!(ok(&mut e, "model.get", json!({})), m);
}

/// Two desks share a pool of agents: added through commands, run, reported as a pool, and
/// guarded against losing a pool still in use; each edit undoes exactly.
#[test]
fn shared_pools_are_added_used_reported_and_guarded() {
    let mut e = help_desk();
    let before = ok(&mut e, "model.get", json!({}));
    let added = ok(
        &mut e,
        "resource.add",
        json!({"id": "agents", "quantity": 2, "roles": ["agent"]}),
    );
    assert_eq!(added["id"], "agents");
    ok(&mut e, "block.remove", json!({"id": "desk"}));
    ok(
        &mut e,
        "block.add",
        json!({"kind": "shared_task", "id": "phone", "service": {"type": "exponential", "mean": 1.5},
               "needs": [{"resource": "agents"}], "priority": 1.0}),
    );
    ok(
        &mut e,
        "block.add",
        json!({"kind": "shared_task", "id": "chat",
               "needs": [{"roles": ["agent"], "quantity": 1}]}),
    );
    ok(
        &mut e,
        "connect",
        json!({"from": "arrivals", "to": "phone"}),
    );
    ok(&mut e, "connect", json!({"from": "phone", "to": "exit"}));
    ok(&mut e, "block.set", json!({"id": "chat", "priority": 2.5}));
    assert_eq!(
        err(&mut e, "block.set", json!({"id": "chat", "capacity": 2})),
        ErrorCode::InvalidParams
    );
    // `chat` has no input or output yet: an error, so connect it to run.
    let src = ok(
        &mut e,
        "block.add",
        json!({"kind": "source", "id": "chats", "interarrival": {"type": "exponential", "mean": 4.0}}),
    );
    ok(&mut e, "connect", json!({"from": src["id"], "to": "chat"}));
    ok(&mut e, "connect", json!({"from": "chat", "to": "exit"}));

    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(
        m["resources"],
        json!([{"id": "agents", "name": "agents", "quantity": 2, "roles": ["agent"]}])
    );
    let chat = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "chat"))
        .cloned();
    assert_eq!(chat.map(|c| c["priority"].clone()), Some(json!(2.5)));

    let r = ok(&mut e, "run", json!({"replications": 3}));
    let agents = r["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "agents"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(agents["kind"], "resource", "{r}");
    let u = agents["metrics"]["utilisation"]["mean"]
        .as_f64()
        .unwrap_or(-1.0);
    assert!(u > 0.0 && u < 1.0, "{agents}");

    // A pool a task names cannot be removed; once nothing names it, it can.
    assert_eq!(
        err(&mut e, "resource.remove", json!({"id": "agents"})),
        ErrorCode::Conflict
    );
    ok(
        &mut e,
        "resource.set",
        json!({"id": "agents", "quantity": 5}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(m["resources"][0]["quantity"], 5);
    ok(&mut e, "undo", json!({}));
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(m["resources"][0]["quantity"], 2);
    // Undoing the other ten edits of this test gives back the model it started from.
    for _ in 0..10 {
        ok(&mut e, "undo", json!({}));
    }
    assert_eq!(ok(&mut e, "model.get", json!({})), before);
}

/// Shapes move in one undoable step; a block added to a laid-out model goes to the right of the
/// one before it, or where it is asked to go.
#[test]
fn shapes_move_and_new_blocks_are_placed() {
    let mut e = help_desk();
    assert!(e.model().layout.is_empty());
    // Placing every shape where it is drawn now, then moving one.
    let placed = e.model().placed();
    let shapes: Vec<Value> = placed
        .keys()
        .map(|id| json!({ "id": id.as_str() }))
        .collect();
    ok(&mut e, "layout.set", json!({ "shapes": shapes }));
    assert_eq!(e.model().layout, placed);
    ok(
        &mut e,
        "layout.set",
        json!({ "shapes": [{ "id": "desk", "x": 300, "y": 20 }] }),
    );
    let desk = ok(&mut e, "model.get", json!({}))["elements"][1]["bounds"].clone();
    assert_eq!(
        desk,
        json!({ "x": 300.0, "y": 20.0, "width": 100.0, "height": 80.0 })
    );
    ok(&mut e, "undo", json!({}));
    assert_eq!(e.model().layout, placed);

    // After the last element (the exit, 36 across), centred on it.
    let added = ok(
        &mut e,
        "block.add",
        json!({ "kind": "delay", "duration": { "type": "constant", "value": 1.0 } }),
    );
    let id = stochcraft_model::ElementId::unchecked(added["id"].as_str().unwrap_or(""));
    let exit = placed
        .get(&stochcraft_model::ElementId::unchecked("exit"))
        .copied();
    let new = e.model().layout.get(&id).copied();
    assert!(
        matches!((exit, new), (Some(x), Some(n)) if n.x == x.x + x.width + 50.0
            && n.y + n.height / 2.0 == x.y + x.height / 2.0),
        "{exit:?} {new:?}"
    );
    ok(&mut e, "undo", json!({}));
    assert!(!e.model().layout.contains_key(&id));
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "sink", "id": "out2", "x": 10, "y": 400 }),
    );
    let out2 = ok(&mut e, "model.get", json!({}))["elements"][3]["bounds"].clone();
    assert_eq!(out2["x"], 10.0);
    assert_eq!(out2["y"], 400.0);

    for bad in [
        json!({ "shapes": [{ "id": "nowhere", "x": 1 }] }),
        json!({ "shapes": [{ "id": "desk", "width": 0 }] }),
    ] {
        assert_ne!(err(&mut e, "layout.set", bad), ErrorCode::Internal);
    }
}

/// A batch is one step: undone and redone whole, and if a step fails nothing changes.
#[test]
fn a_batch_is_one_step_and_all_or_nothing() {
    let mut e = help_desk();
    let before = e.model().clone();
    let r = ok(
        &mut e,
        "batch",
        json!({
            "label": "paste",
            "commands": [
                { "command": "block.add", "params": { "id": "desk2", "kind": "server", "capacity": 2,
                    "service": { "type": "exponential", "mean": 1.0 } } },
                { "command": "connect", "params": { "from": "desk2", "to": "exit" } },
                { "command": "block.rename", "params": { "id": "desk2", "name": "Second desk" } },
            ]
        }),
    );
    assert_eq!(r["results"][0]["id"], "desk2");
    let after = e.model().clone();
    assert_eq!(after.elements.len(), 4);
    let history = ok(&mut e, "history", json!({}));
    assert_eq!(
        history["undo"].as_array().map(Vec::len),
        Some(2),
        "{history}"
    );
    assert_eq!(history["undo"][1], "paste");
    ok(&mut e, "undo", json!({}));
    assert_eq!(e.model(), &before);
    ok(&mut e, "redo", json!({}));
    assert_eq!(e.model(), &after);

    // The third step fails: the first two are taken back and the redo history is kept.
    ok(&mut e, "undo", json!({}));
    let failed = e.execute(
        "batch",
        json!({ "commands": [
            { "command": "block.remove", "params": { "id": "desk" } },
            { "command": "block.rename", "params": { "id": "exit", "name": "Out" } },
            { "command": "block.remove", "params": { "id": "desk" } },
        ]}),
    );
    assert!(
        failed
            .as_ref()
            .is_err_and(|f| f.code == ErrorCode::NotFound && f.message.starts_with("step 3")),
        "{failed:?}"
    );
    assert_eq!(e.model(), &before);
    ok(&mut e, "redo", json!({}));
    assert_eq!(e.model(), &after);

    for bad in [
        json!({ "commands": [{ "command": "run.start", "params": {} }] }),
        json!({ "commands": [{ "command": "no.such" }] }),
        json!({ "commands": [], "label": "anything" }),
    ] {
        err(&mut e, "batch", bad);
    }
    assert_eq!(e.model(), &after);
}

/// Calendars through commands: one added, arrivals and a pool's units made to follow it, the
/// experiment's start set, bad dates and rules refused, and a calendar in use guarded.
#[test]
fn calendars_are_added_followed_and_guarded() {
    let mut e = help_desk();
    let added = ok(
        &mut e,
        "calendar.add",
        json!({"id": "peak", "events": [{"start": "2016-01-01T08:00:00", "end": "2016-01-01T12:00:00", "repeat": "FREQ=DAILY"}]}),
    );
    assert_eq!(added["id"], "peak");
    assert_eq!(
        err(
            &mut e,
            "calendar.add",
            json!({"events": [{"start": "2016-02-30T08:00:00", "end": "2016-01-01T12:00:00"}]}),
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "calendar.add",
            json!({"events": [{"start": "2016-01-01T08:00:00", "end": "2016-01-01T12:00:00", "repeat": "FREQ=MONTHLY"}]}),
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "arrivals", "timed": [{"calendar": "peak", "value": {"type": "exponential", "mean": 0.5}}]}),
    );
    ok(
        &mut e,
        "resource.add",
        json!({"id": "staff", "quantity": 1}),
    );
    ok(
        &mut e,
        "resource.set",
        json!({"id": "staff", "shifts": [{"calendar": "peak", "quantity": 3}]}),
    );
    ok(
        &mut e,
        "experiment.set",
        json!({"start": "2016-01-01T00:00:00"}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(
        m["calendars"][0]["events"][0]["repeat"], "FREQ=DAILY",
        "{m}"
    );
    assert_eq!(m["experiment"]["start"], "2016-01-01T00:00:00", "{m}");
    assert_eq!(m["resources"][0]["shifts"][0]["quantity"], 3, "{m}");
    let arrivals = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "arrivals"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(arrivals["timed"][0]["calendar"], "peak", "{m}");
    assert_eq!(
        err(&mut e, "calendar.remove", json!({"id": "peak"})),
        ErrorCode::Conflict
    );
    // The model as JSON reads back the same.
    ok(&mut e, "model.set", json!({ "model": m }));
    assert_eq!(ok(&mut e, "model.get", json!({})), m);
    // Each edit undoes on its own.
    ok(&mut e, "undo", json!({}));
    ok(&mut e, "undo", json!({}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(m["experiment"].get("start").is_none(), "{m}");
}

/// A server's breakdowns through `block.set`: set, shown in the model, run with an
/// availability, and removed with `null`.
#[test]
fn breakdowns_are_set_reported_and_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "breakdown": {"time_to_failure": {"type": "exponential", "mean": 50.0},
               "repair": {"type": "constant", "value": 5.0}, "interruptible": true}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let serve = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(serve["breakdown"]["interruptible"], true, "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let a = r["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .map(|x| x["metrics"]["availability"]["mean"].clone())
        .unwrap_or_default();
    assert!(a.as_f64().is_some_and(|a| a > 0.5 && a < 1.0), "{r}");
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "breakdown": null})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "breakdown": null}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("breakdown"), "{m}");
}

/// A server's power through `block.set`: set, shown in the model, run with energy, state
/// shares and energy per part at the sink, refused on a source, a negative value an error, and
/// removed with `null`.
#[test]
fn powers_give_energy_results() {
    let mut e = help_desk();
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "power": {"processing": 10.0, "idle": 2.0, "failed": 0.5}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["power"]["processing"], 10.0, "{m}");
    assert!(desk["power"].get("blocked").is_none(), "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let metric = |id: &str, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    assert!(metric("desk", "energy").is_some_and(|x| x > 0.0), "{r}");
    let shares: f64 = [
        "time_processing",
        "time_starved",
        "time_blocked",
        "time_failed",
        "time_off_shift",
    ]
    .iter()
    .filter_map(|n| metric("desk", n))
    .sum();
    assert!((shares - 1.0).abs() < 1e-9, "{shares}: {r}");
    assert!(
        metric("exit", "specific_energy").is_some_and(|x| x > 0.0),
        "{r}"
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "power": {"processing": 1.0, "idle": 1.0}})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "power": {"processing": -1.0, "idle": 2.0}}),
    );
    let v = ok(&mut e, "model.validate", json!({}));
    assert!(v.to_string().contains("bad_power"), "{v}");
    ok(&mut e, "block.set", json!({"id": "desk", "power": null}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("power"), "{m}");
    ok(
        &mut e,
        "block.add",
        json!({"kind": "server", "id": "oven", "power": {"processing": 30.0, "idle": 5.0}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(m.to_string().contains("\"processing\":30.0"), "{m}");
}

/// A server's transfer time through `block.set` and `block.add`: set, shown in the model, run,
/// refused where it does not apply, and removed with `null`.
#[test]
fn transfer_times_are_set_and_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "transfer": {"type": "constant", "value": 0.5}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["transfer"]["value"], 0.5, "{m}");
    ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "transfer": {"type": "constant", "value": 1.0}})
        ),
        ErrorCode::InvalidParams
    );
    ok(&mut e, "block.set", json!({"id": "desk", "transfer": null}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("transfer"), "{m}");
    let added = ok(
        &mut e,
        "block.add",
        json!({"kind": "server", "id": "second", "transfer": {"type": "exponential", "mean": 2.0}}),
    );
    assert_eq!(added["id"], "second");
}

/// A transfer that does not hold the sender, and a gateway routing to the shortest queue,
/// through `block.set` and `block.add`: set, shown in the model (and left out when the
/// default), kept when the transfer time changes, refused without a transfer, and run.
#[test]
fn minimum_stays_and_shortest_queue_routing_through_commands() {
    let mut e = help_desk();
    let desk = |m: &serde_json::Value| {
        m["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "transfer_holds_sender": false})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "transfer": {"type": "constant", "value": 0.5}, "transfer_holds_sender": false}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(desk(&m)["transfer_holds_sender"], false, "{m}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "transfer": {"type": "constant", "value": 0.75}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(desk(&m)["transfer_holds_sender"], false, "{m}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "transfer_holds_sender": true}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("transfer_holds_sender"), "{m}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "breakdown": {"time_to_failure": {"type": "exponential", "mean": 100.0}, "repair": {"type": "constant", "value": 5.0}, "hands_on_while_down": false}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert_eq!(desk(&m)["breakdown"]["hands_on_while_down"], false, "{m}");
    ok(&mut e, "run", json!({"replications": 2}));
    // Without a transfer, the setting would be lost: refused when adding too.
    assert_eq!(
        err(
            &mut e,
            "block.add",
            json!({"kind": "server", "id": "oven", "transfer_holds_sender": false})
        ),
        ErrorCode::InvalidParams
    );

    ok(
        &mut e,
        "block.add",
        json!({"kind": "exclusive_gateway", "id": "pick", "routing": "shortest_queue"}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(
        m.to_string().contains("\"routing\":\"shortest_queue\""),
        "{m}"
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "pick", "routing": "standard"}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("routing"), "{m}");
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "routing": "shortest_queue"})
        ),
        ErrorCode::InvalidParams
    );
}

/// Batches, splits and bills of materials through commands: added, changed, undone, and
/// refused where they do not apply.
#[test]
fn batches_and_bills_of_materials_through_commands() {
    let mut e = help_desk();
    let added = ok(
        &mut e,
        "block.add",
        json!({ "kind": "batch", "id": "pack", "size": 5 }),
    );
    assert_eq!(added["id"], "pack");
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "unbatch", "id": "unpack" }),
    );
    ok(&mut e, "block.set", json!({ "id": "pack", "size": 8 }));
    let m = ok(&mut e, "model.get", json!({}));
    let pack = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "pack"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(pack["kind"], "batch", "{m}");
    assert_eq!(pack["size"], 8, "{m}");
    assert_eq!(
        err(&mut e, "block.set", json!({ "id": "pack", "capacity": 2 })),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "block.add",
            json!({ "kind": "batch", "size": 2, "capacity": 1 })
        ),
        ErrorCode::InvalidParams
    );

    // A join with a bill of materials; flow.set changes and removes the quantity.
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "parallel_gateway", "id": "join" }),
    );
    let c = ok(
        &mut e,
        "connect",
        json!({ "from": "pack", "to": "join", "quantity": 3 }),
    );
    let flow = c["id"].as_str().unwrap_or("").to_owned();
    let quantity = |e: &mut Engine| {
        ok(e, "model.get", json!({}))["connections"]
            .as_array()
            .and_then(|cs| cs.iter().find(|x| x["id"] == flow.as_str()))
            .map(|x| x["quantity"].clone())
            .unwrap_or_default()
    };
    assert_eq!(quantity(&mut e), json!(3));
    ok(&mut e, "flow.set", json!({ "id": flow, "quantity": 4 }));
    assert_eq!(quantity(&mut e), json!(4));
    ok(&mut e, "flow.set", json!({ "id": flow, "quantity": null }));
    assert_eq!(quantity(&mut e), Value::Null);
    ok(&mut e, "undo", json!({}));
    assert_eq!(quantity(&mut e), json!(4));
    ok(&mut e, "undo", json!({}));
    assert_eq!(quantity(&mut e), json!(3));
}

/// A live run is replication 1 of the experiment, step by step: run to its end it reports what
/// that replication of `run.start` reports.
#[test]
fn a_live_run_is_the_first_replication() {
    let e = help_desk();
    let live = e.live_run(0);
    assert!(live.is_ok(), "{:?}", live.as_ref().err());
    let Ok(mut live) = live else { return };
    let end = live.end();
    assert!(live.advance_to(end / 2.0).is_ok());
    assert!(!live.is_done());
    assert!(live.advance_to(end).is_ok());
    assert!(live.is_done());
    let x = &e.model().experiment;
    let rng = stochcraft_experiment::Experiment::new(u64::from(x.replications), x.seed).stream(0);
    let compiled = stochcraft_blocks::compile(e.model());
    assert!(compiled.is_ok());
    let Ok(compiled) = compiled else { return };
    assert_eq!(Ok(live.report()), compiled.run(rng));

    let mut broken = Engine::new();
    ok(
        &mut broken,
        "block.add",
        json!({ "kind": "source", "interarrival": { "type": "constant", "value": 1.0 } }),
    );
    assert!(!broken.model().is_runnable());
    assert!(
        broken
            .live_run(0)
            .is_err_and(|e| e.code == ErrorCode::InvalidModel)
    );
}

/// A project of three parallel activities (exponential, mean 10) from one start: the run ends
/// when it completes, at the maximum of the three.
fn project() -> Engine {
    let mut e = Engine::new();
    ok(
        &mut e,
        "model.set",
        json!({ "model": {
            "name": "Project",
            "elements": [
                {"id": "start", "kind": "source", "interarrival": {"type": "constant", "value": 0.0}, "limit": 1},
                {"id": "fork", "kind": "parallel_gateway"},
                {"id": "a", "kind": "delay", "duration": {"type": "exponential", "mean": 10.0}},
                {"id": "b", "kind": "delay", "duration": {"type": "exponential", "mean": 10.0}},
                {"id": "c", "kind": "delay", "duration": {"type": "exponential", "mean": 10.0}},
                {"id": "join", "kind": "parallel_gateway"},
                {"id": "done", "kind": "sink"}
            ],
            "connections": [
                {"id": "f1", "from": "start", "to": "fork"},
                {"id": "f2", "from": "fork", "to": "a"},
                {"id": "f3", "from": "fork", "to": "b"},
                {"id": "f4", "from": "fork", "to": "c"},
                {"id": "f5", "from": "a", "to": "join"},
                {"id": "f6", "from": "b", "to": "join"},
                {"id": "f7", "from": "c", "to": "join"},
                {"id": "f8", "from": "join", "to": "done"}
            ],
            "experiment": {"time_unit": "min", "warmup": 0.0, "duration": 1000.0, "replications": 4000, "seed": 5}
        } }),
    );
    ok(
        &mut e,
        "experiment.set",
        json!({ "stop": { "when": "count", "element": "done", "count": 1 } }),
    );
    e
}

#[test]
fn a_terminating_run_reports_its_time_to_the_event() {
    let mut e = project();
    assert_eq!(
        err(
            &mut e,
            "experiment.set",
            json!({ "stop": { "when": "empty", "element": "nowhere" } })
        ),
        ErrorCode::NotFound
    );
    let r = ok(&mut e, "run", json!({}));
    let stop = &r["stop"];
    assert_eq!(stop["when"], "count");
    assert_eq!(stop["met"], 4000);
    // E[max of three exponentials of mean 10] = 10 (1 + 1/2 + 1/3).
    let (mean, hw) = (
        stop["time"]["mean"].as_f64().unwrap_or(0.0),
        stop["time"]["half_width"].as_f64().unwrap_or(0.0),
    );
    assert!((mean - 18.333_333).abs() <= hw, "{mean} ± {hw}");
    assert_eq!(stop["times"].as_array().map(Vec::len), Some(4000));
    // Its distribution: the median of the maximum solves (1 − e^(−t/10))³ = 1/2.
    let d = ok(
        &mut e,
        "results.distribution",
        json!({ "metric": "stop_time", "at_most": 30.0 }),
    );
    let median = d["percentiles"]["50"].as_f64().unwrap_or(0.0);
    let exact =
        -10.0 * stochcraft_random::math::ln(1.0 - stochcraft_random::math::powf(0.5, 1.0 / 3.0));
    let band = d["band"].as_f64().unwrap_or(0.0);
    assert!((median - exact).abs() < 1.0, "{median} vs {exact}");
    // √(ln 40 / 8000).
    assert!((band - 0.02147).abs() < 1e-4, "{band}");
    // P(T ≤ 30) = (1 − e^−3)³ = 0.8579, within Wilson's interval.
    let (lo, hi) = (
        d["target"]["interval"][0].as_f64().unwrap_or(1.0),
        d["target"]["interval"][1].as_f64().unwrap_or(0.0),
    );
    let q = 1.0 - stochcraft_random::math::exp(-3.0);
    let p = q * q * q;
    assert!(lo <= p && p <= hi, "{p} not in [{lo}, {hi}]");
    // The times as a distribution for a coarser model: a user distribution through them.
    assert_eq!(d["as_distribution"]["type"], "user");
    let dist = &d["as_distribution"];
    ok(&mut e, "model.new", json!({ "name": "Coarse" }));
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "delay", "id": "project", "duration": dist }),
    );
    // Removing the element a stop watches removes the stop, and undo brings both back.
    let mut e = project();
    ok(&mut e, "block.remove", json!({ "id": "done" }));
    assert!(e.model().experiment.stop.is_none());
    ok(&mut e, "undo", json!({}));
    assert!(e.model().experiment.stop.is_some());
    ok(&mut e, "experiment.set", json!({ "stop": null }));
    let r = ok(&mut e, "run", json!({ "replications": 2 }));
    assert!(r.get("stop").is_none());
}

#[test]
fn distributions_of_results_need_a_run_and_a_metric() {
    let mut e = help_desk();
    assert_eq!(
        err(
            &mut e,
            "results.distribution",
            json!({ "element": "desk", "metric": "utilisation" })
        ),
        ErrorCode::NotFound
    );
    ok(&mut e, "run", json!({ "replications": 20 }));
    let d = ok(
        &mut e,
        "results.distribution",
        json!({ "element": "desk", "metric": "utilisation", "at_least": 0.7, "percentiles": [50] }),
    );
    assert_eq!(d["n"], 20);
    assert!(
        d["percentiles"]["50"]
            .as_f64()
            .is_some_and(|m| m > 0.6 && m < 0.9),
        "{d}"
    );
    assert_eq!(d["target"]["of"], 20);
    assert_eq!(
        err(
            &mut e,
            "results.distribution",
            json!({ "element": "desk", "metric": "mean_time_in_system" })
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        err(
            &mut e,
            "results.distribution",
            json!({ "metric": "stop_time" })
        ),
        ErrorCode::InvalidParams
    );
    // The results carry each replication's values; the means are what they were.
    let r = ok(&mut e, "run", json!({ "replications": 3 }));
    assert_eq!(
        r["values"]["desk"]["utilisation"].as_array().map(Vec::len),
        Some(3)
    );
}

#[test]
fn three_point_estimates_fit_distributions_and_are_kept() {
    let mut e = help_desk();
    let r = ok(
        &mut e,
        "estimate.set",
        json!({ "id": "desk", "family": "triangular", "min": 0.5, "mode": 1.0, "max": 3.0, "source": "staff" }),
    );
    assert_eq!(
        r["distribution"],
        json!({ "type": "triangular", "min": 0.5, "mode": 1.0, "max": 3.0 })
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|v| v.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["service"]["type"], "triangular");
    assert_eq!(
        desk["estimate"],
        json!({ "family": "triangular", "min": 0.5, "mode": 1.0, "max": 3.0, "source": "staff" })
    );
    // One step to undo: the distribution and the estimate together.
    ok(&mut e, "undo", json!({}));
    assert!(e.model().estimates.is_empty());
    let m = ok(&mut e, "model.get", json!({}));
    assert!(m["elements"].as_array().is_some_and(|v| {
        v.iter()
            .any(|x| x["id"] == "desk" && x["service"]["type"] == "exponential")
    }));
    // PERT from a 95th percentile; then a changed distribution no longer matches it.
    let r = ok(
        &mut e,
        "estimate.set",
        json!({ "id": "arrivals", "family": "pert", "min": 1.0, "mode": 1.5, "p95": 4.0 }),
    );
    assert_eq!(r["distribution"]["type"], "user");
    ok(
        &mut e,
        "block.set",
        json!({ "id": "arrivals", "interarrival": { "type": "exponential", "mean": 2.0 } }),
    );
    let v = ok(&mut e, "model.validate", json!({}));
    assert!(
        v["diagnostics"]
            .as_array()
            .is_some_and(|d| d.iter().any(|x| x["code"] == "estimate_mismatch")),
        "{v}"
    );
    ok(&mut e, "estimate.remove", json!({ "id": "arrivals" }));
    assert_eq!(
        err(&mut e, "estimate.remove", json!({ "id": "arrivals" })),
        ErrorCode::NotFound
    );
    // What cannot be fitted or has nothing to fit.
    for bad in [
        json!({ "id": "desk", "family": "lognormal", "min": 0.0, "mode": 1.0, "max": 3.0 }),
        json!({ "id": "desk", "family": "pert", "min": 2.0, "mode": 1.0, "max": 3.0 }),
        json!({ "id": "desk", "family": "pert", "min": 0.0, "mode": 1.0, "max": 3.0, "p95": 2.5 }),
        json!({ "id": "exit", "family": "pert", "min": 0.0, "mode": 1.0, "max": 3.0 }),
    ] {
        assert_eq!(err(&mut e, "estimate.set", bad), ErrorCode::InvalidParams);
    }
    // Saved into a new file and opened again, the estimate is kept.
    ok(
        &mut e,
        "estimate.set",
        json!({ "id": "desk", "family": "weibull", "min": 0.2, "mode": 1.0, "p95": 2.5 }),
    );
    let path = scratch("estimated.bpmn");
    ok(
        &mut e,
        "file.save",
        json!({ "path": path.to_string_lossy() }),
    );
    let mut f = Engine::new();
    ok(
        &mut f,
        "file.open",
        json!({ "path": path.to_string_lossy() }),
    );
    assert_eq!(f.model().estimates, e.model().estimates);
    let v = ok(&mut f, "model.validate", json!({}));
    assert_eq!(v["diagnostics"], json!([]), "{v}");
}

/// The acceptance model (tests/models/plant.json): two products sharing mixers and ovens that
/// work weekdays 8 to 4, with times from three-point estimates, and 120 orders to make in a week.
fn plant() -> Engine {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/models/plant.json");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let script: Vec<JournalEntry> = serde_json::from_str(&text).unwrap_or_default();
    assert!(!script.is_empty(), "{path}");
    let mut e = Engine::new();
    let replayed = e.replay(&script);
    assert!(replayed.is_ok(), "{replayed:?}");
    e
}

#[test]
fn the_plant_is_sized_to_its_weekly_target() {
    let mut e = plant();
    let v = ok(&mut e, "model.validate", json!({}));
    assert_eq!(v["diagnostics"], json!([]), "{v}");
    // At least 110 orders packed in the week, in 70% of weeks.
    let target = json!({ "element": "packed", "metric": "entered", "at_least": 110 });
    let r = ok(
        &mut e,
        "experiment.size",
        json!({ "target": target, "target_share": 0.7, "apply": true }),
    );
    let units = |x: &Value| (x["units"]["mixers"].as_f64(), x["units"]["ovens"].as_f64());
    let (sto, det) = (&r["stochastic"], &r["deterministic"]);
    assert_eq!(sto["reached"], true, "{r}");
    assert!(sto["probability"].as_f64().is_some_and(|p| p >= 0.7));
    assert_eq!(units(sto), (Some(3.0), Some(7.0)), "{r}");
    // With every time at its mean, two ovens fewer look enough; they are not.
    assert_eq!(units(det), (Some(3.0), Some(5.0)), "{r}");
    let at_det = sto["steps"]
        .as_array()
        .and_then(|s| s.iter().find(|s| units(s) == (Some(3.0), Some(5.0))))
        .and_then(|s| s["probability"].as_f64());
    assert!(at_det.is_some_and(|p| p < 0.7), "{at_det:?}");
    // Each step added a unit at the busiest resource, busy over 80% of the time.
    assert!(
        sto["steps"]
            .as_array()
            .is_some_and(|s| s
                .iter()
                .rev()
                .skip(1)
                .all(|s| s["bottleneck"]["utilisation"]
                    .as_f64()
                    .is_some_and(|u| u > 0.8)))
    );
    // Applied: the model has the units, in one step to undo.
    let pool = |e: &Engine, id: &str| {
        e.model()
            .resources
            .iter()
            .find(|p| p.id.as_str() == id)
            .map(|p| p.most_units())
    };
    assert_eq!((pool(&e, "mixers"), pool(&e, "ovens")), (Some(3), Some(7)));
    ok(&mut e, "undo", json!({}));
    assert_eq!((pool(&e, "mixers"), pool(&e, "ovens")), (Some(1), Some(1)));
    assert_eq!(
        err(
            &mut e,
            "experiment.size",
            json!({ "target": { "element": "packed", "metric": "entered" }, "target_share": 0.7 })
        ),
        ErrorCode::InvalidParams
    );
}

/// Sizing stops at a target share of replications (not a statistical confidence); scripts that
/// still say `confidence` get the same answer, and the answer carries both names.
#[test]
fn sizing_takes_a_target_share_and_still_reads_confidence() {
    let target = json!({ "element": "desk", "metric": "mean_wait", "at_most": 1.0 });
    let size = |key: &str| {
        let mut e = help_desk();
        ok(
            &mut e,
            "experiment.size",
            json!({ "target": target, key: 0.7, "replications": 4 }),
        )
    };
    let new = size("target_share");
    let old = size("confidence");
    assert_eq!(new["stochastic"], old["stochastic"]);
    assert_eq!(new["target_share"], json!(0.7), "{new}");
    assert_eq!(new["confidence"], json!(0.7), "{new}");
    assert!(
        new["method"]
            .as_str()
            .is_some_and(|m| m.contains("target share") && !m.contains("reaches the confidence")),
        "{new}"
    );
    let mut e = help_desk();
    assert_eq!(
        err(
            &mut e,
            "experiment.size",
            json!({ "target": target, "target_share": 1.5 })
        ),
        ErrorCode::InvalidParams
    );
}

/// A target not reached by the most units allowed: the answer is the last step's model and
/// share.
#[test]
fn sizing_that_runs_out_of_units_answers_with_the_last_step() {
    let mut e = help_desk();
    let target = json!({ "element": "desk", "metric": "mean_wait", "at_most": 0.0 });
    let r = ok(
        &mut e,
        "experiment.size",
        json!({ "target": target, "target_share": 0.9, "replications": 4, "max_added": 2 }),
    );
    let sto = &r["stochastic"];
    assert_eq!(sto["reached"], false, "{r}");
    let steps = sto["steps"].as_array().cloned().unwrap_or_default();
    assert_eq!(steps.len(), 3, "{r}");
    let last = &steps[2];
    assert_eq!(sto["units"], last["units"], "{r}");
    assert_eq!(sto["units"]["desk"], json!(3.0), "{r}");
    assert_eq!(sto["probability"], last["probability"], "{r}");
    assert_eq!(sto["interval"], last["interval"], "{r}");
}

/// The help desk (M/M/1, λ = 0.5, mean service 1.5) run long enough to compare with theory.
fn long_help_desk() -> Engine {
    let mut e = help_desk();
    ok(
        &mut e,
        "experiment.set",
        json!({ "warmup": 1000.0, "duration": 40000.0, "replications": 10 }),
    );
    e
}

#[test]
fn a_sweep_of_servers_follows_erlang_c() {
    let mut e = long_help_desk();
    let r = ok(
        &mut e,
        "experiment.sweep",
        json!({
            "parameter": { "id": "desk", "field": "capacity" },
            "values": [1, 2, 3],
            "results": [{ "element": "desk", "metric": "mean_wait" }]
        }),
    );
    // M/M/c waits in queue from the Erlang C formula: 4.5, 0.2455, 0.0294.
    for (point, theory) in r["points"]
        .as_array()
        .into_iter()
        .flatten()
        .zip([4.5, 0.245_45, 0.029_41])
    {
        let (m, hw) = (
            point["results"][0]["mean"].as_f64().unwrap_or(0.0),
            point["results"][0]["half_width"].as_f64().unwrap_or(0.0),
        );
        assert!(
            (m - theory).abs() <= 2.0 * hw,
            "{} servers: {m} ± {hw} vs {theory}",
            point["value"]
        );
    }
    assert_eq!(r["effects"][0]["significant"], true);
    assert_eq!(
        err(
            &mut e,
            "experiment.sweep",
            json!({
                "parameter": { "id": "desk", "field": "capacity" }, "values": [1.5],
                "results": [{ "element": "desk", "metric": "mean_wait" }]
            })
        ),
        ErrorCode::InvalidParams
    );
    // The model itself is unchanged, and the sweep is in the next run's record.
    assert_eq!(
        e.model()
            .elements
            .iter()
            .find(|x| x.id.as_str() == "desk")
            .map(|x| x.kind.clone()),
        help_desk()
            .model()
            .elements
            .iter()
            .find(|x| x.id.as_str() == "desk")
            .map(|x| x.kind.clone())
    );
    let run = ok(&mut e, "run", json!({ "replications": 2 }));
    assert_eq!(run["record"]["sensitivity"][0]["kind"], "sweep");
}

/// A new model starts with no sweeps in its record and no run in the background, but keeps the
/// last results so they can still be compared with the new model's.
#[test]
fn a_new_model_forgets_the_old_ones_sweeps_and_background_run() {
    let mut e = help_desk();
    ok(
        &mut e,
        "experiment.sweep",
        json!({
            "parameter": { "id": "desk", "field": "capacity" },
            "values": [1, 2],
            "results": [{ "element": "desk", "metric": "mean_wait" }]
        }),
    );
    ok(&mut e, "run", json!({ "replications": 2 }));
    ok(
        &mut e,
        "run.start",
        json!({"replications": 5, "mode": "slices"}),
    );
    ok(&mut e, "model.new", json!({ "name": "Fresh" }));
    assert_eq!(ok(&mut e, "run.status", json!({}))["state"], "idle");
    ok(&mut e, "model.set", COMMANDS[0].example());
    let run = ok(&mut e, "run", json!({ "replications": 2 }));
    assert_eq!(run["record"]["sensitivity"], json!([]));
    ok(&mut e, "results.compare", json!({}));
}

#[test]
fn sensitivity_ranks_what_drives_the_time_in_system() {
    let mut e = long_help_desk();
    let r = ok(
        &mut e,
        "experiment.sensitivity",
        json!({
            "parameters": [{ "id": "arrivals", "field": "mean" }, { "id": "desk", "field": "mean" }],
            "results": [{ "element": "exit", "metric": "mean_time_in_system" }]
        }),
    );
    // W = s / (1 − s/a): ±10% on the service time s gives an elasticity of 4.40, on the time
    // between arrivals a of −3.57 (central differences).
    let effects = r["effects"].as_array().cloned().unwrap_or_default();
    assert_eq!(effects[0]["parameter"]["id"], "desk");
    let el = |i: usize| effects[i]["elasticity"].as_f64().unwrap_or(0.0);
    assert!((el(0) - 4.40).abs() < 0.6, "{}", el(0));
    assert!((el(1) + 3.57).abs() < 0.6, "{}", el(1));
    assert!(effects.iter().all(|x| x["significant"] == true));
}

/// Every run an experiment design makes is checked as a single run is: each point (value,
/// step, run moved) comes with the warnings a run of it gives. With one replication, each
/// warns of that, as `run` does.
#[test]
fn experiment_designs_give_each_run_s_warnings() {
    let mut e = help_desk();
    let codes = |w: &Value| -> Vec<String> {
        w.as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["code"].as_str().map(String::from))
            .collect()
    };
    let wait = json!([{ "element": "desk", "metric": "mean_wait" }]);
    let sweep = ok(
        &mut e,
        "experiment.sweep",
        json!({
            "parameter": { "id": "desk", "field": "capacity" }, "values": [1, 2],
            "results": wait, "replications": 1
        }),
    );
    let design = ok(
        &mut e,
        "experiment.design",
        json!({
            "factors": [{ "id": "desk", "field": "mean", "levels": [0.8, 1.2] }],
            "results": wait, "replications": 1
        }),
    );
    let sensitivity = ok(
        &mut e,
        "experiment.sensitivity",
        json!({
            "parameters": [{ "id": "desk", "field": "mean" }],
            "results": wait, "replications": 1
        }),
    );
    let mut points: Vec<Value> = Vec::new();
    for r in [&sweep, &design] {
        points.extend(r["points"].as_array().into_iter().flatten().cloned());
    }
    // The model as it is, then the service time down and up.
    let runs = sensitivity["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(runs.len(), 3, "{sensitivity}");
    assert_eq!(runs[0]["parameter"], Value::Null);
    assert_eq!(runs[1]["parameter"]["id"], "desk");
    points.extend(runs);
    assert_eq!(points.len(), 7);
    for p in &points {
        assert!(
            codes(&p["warnings"]).contains(&"one_replication".to_owned()),
            "{p}"
        );
    }
    // As a single run of the model warns.
    let single = ok(&mut e, "run", json!({ "replications": 1 }));
    assert_eq!(
        codes(&single["warnings"]),
        codes(&sensitivity["warnings"][0]["warnings"])
    );
}

/// The `mm1` template of the command line (arrivals 0.75 a minute, one server with mean service
/// 1 minute), run short as in issue #66: warm-up 200, duration 3000, 10 replications, seed 2026.
fn short_mm1() -> Engine {
    let mut e = Engine::new();
    let exp = |mean: f64| json!({ "type": "exponential", "mean": mean });
    for (command, params) in [
        ("model.rename", json!({ "name": "M/M/1" })),
        (
            "block.add",
            json!({ "kind": "source", "id": "arrivals", "interarrival": exp(1.0 / 0.75) }),
        ),
        (
            "block.add",
            json!({ "kind": "server", "id": "server", "capacity": 1, "service": exp(1.0) }),
        ),
        ("block.add", json!({ "kind": "sink", "id": "exit" })),
        ("connect", json!({ "from": "arrivals", "to": "server" })),
        ("connect", json!({ "from": "server", "to": "exit" })),
        (
            "experiment.set",
            json!({ "warmup": 200.0, "duration": 3000.0, "replications": 10, "seed": 2026 }),
        ),
    ] {
        ok(&mut e, command, params);
    }
    e
}

#[test]
fn a_sweep_judges_a_small_change_by_its_paired_differences() {
    // Issue #66: the replications share their random numbers, so the paired differences are far
    // tighter than the ends' own 95% intervals (2.87 ± 0.19 against 3.51 ± 0.25).
    let mut e = short_mm1();
    let r = ok(
        &mut e,
        "experiment.sweep",
        json!({
            "parameter": { "id": "server", "field": "mean" },
            "values": [1.0, 1.04],
            "results": [
                { "element": "server", "metric": "mean_wait" },
                { "element": "exit", "metric": "mean_time_in_system" }
            ]
        }),
    );
    let at = |i: usize, j: usize, k: &str| r["points"][i]["results"][j][k].as_f64().unwrap_or(0.0);
    assert!((at(0, 0, "mean") - 2.872).abs() < 0.001 && (at(1, 0, "mean") - 3.506).abs() < 0.001);
    // The paired differences give +0.634 ± 0.067 and +0.674 ± 0.067, a third of either end's
    // half-width.
    let effects = r["effects"].as_array().cloned().unwrap_or_default();
    assert_eq!(effects.len(), 2);
    for (effect, want) in effects.iter().zip([0.634, 0.674]) {
        let (d, hw) = (
            effect["change"].as_f64().unwrap_or(0.0),
            effect["half_width"].as_f64().unwrap_or(0.0),
        );
        assert!((d - want).abs() < 0.001, "{effect}");
        assert!((hw - 0.067).abs() < 0.001, "{effect}");
        assert!(hw < at(0, 0, "half_width") / 2.0, "{effect}");
        assert_eq!(effect["n"], 10, "{effect}");
        assert_eq!(effect["significant"], true, "{effect}");
    }
    assert!(r["method"].as_str().is_some_and(|m| m.contains("paired-t")));
}

#[test]
fn a_sweep_of_a_parameter_that_changes_nothing_finds_no_difference() {
    // A second server after the first: its service time cannot change the first one's waits,
    // which draw on their own random streams.
    let mut e = short_mm1();
    ok(
        &mut e,
        "disconnect",
        json!({ "from": "server", "to": "exit" }),
    );
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "server", "id": "pack", "capacity": 1,
                "service": { "type": "exponential", "mean": 0.5 } }),
    );
    ok(&mut e, "connect", json!({ "from": "server", "to": "pack" }));
    ok(&mut e, "connect", json!({ "from": "pack", "to": "exit" }));
    let sweep = |e: &mut Engine, reps: u32| {
        ok(
            e,
            "experiment.sweep",
            json!({
                "parameter": { "id": "pack", "field": "mean" },
                "values": [0.5, 0.6],
                "results": [{ "element": "server", "metric": "mean_wait" }],
                "replications": reps
            }),
        )
    };
    let r = sweep(&mut e, 10);
    let effect = &r["effects"][0];
    assert_eq!(effect["change"].as_f64(), Some(0.0), "{effect}");
    assert_eq!(effect["half_width"].as_f64(), Some(0.0), "{effect}");
    assert_eq!(effect["significant"], false, "{effect}");
    // One replication gives a difference but no interval.
    let r = sweep(&mut e, 1);
    let effect = &r["effects"][0];
    assert_eq!(effect["n"], 1, "{effect}");
    assert_eq!(effect["change"].as_f64(), Some(0.0), "{effect}");
    assert!(
        effect["half_width"].is_null() && effect["significant"].is_null(),
        "{effect}"
    );
    // A result nothing reported: no pairs, no difference.
    let r = ok(
        &mut e,
        "experiment.sensitivity",
        json!({
            "parameters": [{ "id": "pack", "field": "mean" }],
            "results": [{ "element": "nowhere", "metric": "mean_wait" }],
            "replications": 3
        }),
    );
    let effect = &r["effects"][0];
    assert_eq!(effect["n"], 0, "{effect}");
    assert!(
        effect["difference"].is_null() && effect["significant"].is_null(),
        "{effect}"
    );
    assert_eq!(r["tests"], 1);
}

/// Field `k` (`mean`, `half_width`) of the first result at point `i` of a design answer.
fn at_point(r: &Value, i: usize, k: &str) -> f64 {
    r["points"][i]["results"][0][k].as_f64().unwrap_or(f64::NAN)
}

/// The main effect of factor `id` on the design's first result.
fn main_effect<'a>(r: &'a Value, id: &str) -> &'a Value {
    r["main_effects"]
        .as_array()
        .and_then(|m| m.iter().find(|x| x["id"] == id))
        .unwrap_or(&Value::Null)
}

#[test]
fn a_two_by_two_design_matches_mm1_theory() {
    // The help desk at four corners: time between arrivals a in {2, 3}, mean service s in
    // {0.8, 1.2}. M/M/1 waits in queue Wq = s² / (a − s): 0.5333, 1.8, 0.2909, 0.8.
    let mut e = long_help_desk();
    let r = ok(
        &mut e,
        "experiment.design",
        json!({
            "factors": [
                { "id": "arrivals", "field": "mean", "levels": [2.0, 3.0] },
                { "id": "desk", "field": "mean", "levels": [0.8, 1.2] }
            ],
            "results": [{ "element": "desk", "metric": "mean_wait" }]
        }),
    );
    assert_eq!(r["design"], "full_factorial");
    assert_eq!(r["runs"], 40);
    let wq = |a: f64, s: f64| s * s / (a - s);
    let corners = [(2.0, 0.8), (2.0, 1.2), (3.0, 0.8), (3.0, 1.2)];
    for (i, (a, s)) in corners.into_iter().enumerate() {
        // The last factor changes fastest, as in itertools.product.
        assert_eq!(r["points"][i]["values"], json!([a, s]), "{r}");
        let (m, hw) = (at_point(&r, i, "mean"), at_point(&r, i, "half_width"));
        assert!(
            (m - wq(a, s)).abs() <= 2.0 * hw,
            "a = {a}, s = {s}: {m} ± {hw} vs {}",
            wq(a, s)
        );
        assert_eq!(r["points"][i]["results"][0]["n"], 10);
    }
    // Main effects: the mean over the high level minus the mean over the low, which is the
    // difference of the points' own means, with the sign theory gives (−0.621 and +0.888).
    let theory = |hi: [usize; 2], lo: [usize; 2]| {
        let w = |i: usize| wq(corners[i].0, corners[i].1);
        (w(hi[0]) + w(hi[1]) - w(lo[0]) - w(lo[1])) / 2.0
    };
    for (id, hi, lo, sign) in [
        ("arrivals", [2, 3], [0, 1], -1.0),
        ("desk", [1, 3], [0, 2], 1.0),
    ] {
        let m = main_effect(&r, id);
        let effect = m["effect"].as_f64().unwrap_or(0.0);
        let hw = m["half_width"].as_f64().unwrap_or(f64::INFINITY);
        let marginal = (at_point(&r, hi[0], "mean") + at_point(&r, hi[1], "mean")
            - at_point(&r, lo[0], "mean")
            - at_point(&r, lo[1], "mean"))
            / 2.0;
        assert!((effect - marginal).abs() < 1e-9, "{m} vs {marginal}");
        assert!(effect * sign > 0.0, "{m}");
        assert!((effect - theory(hi, lo)).abs() <= 2.0 * hw, "{m}");
        assert_eq!(m["significant"], true, "{m}");
        assert_eq!(m["n"], 10, "{m}");
    }
    // The interaction, (Wq(2, 0.8) + Wq(3, 1.2) − Wq(2, 1.2) − Wq(3, 0.8)) / 2 = −0.379: a
    // longer service hurts more when arrivals come faster.
    let i = &r["interactions"][0];
    assert_eq!(i["factors"][0]["id"], "arrivals");
    assert_eq!(i["factors"][1]["id"], "desk");
    let effect = i["effect"].as_f64().unwrap_or(0.0);
    let hw = i["half_width"].as_f64().unwrap_or(f64::INFINITY);
    assert!(
        (effect - (wq(2.0, 0.8) + wq(3.0, 1.2) - wq(2.0, 1.2) - wq(3.0, 0.8)) / 2.0).abs()
            <= 2.0 * hw,
        "{i}"
    );
    assert_eq!(i["significant"], true, "{i}");
    assert_eq!(r["tests"], 3);
    assert!(r["method"].as_str().is_some_and(|m| m.contains("2^k")));
    // The model is unchanged, and the design is in the next run's record.
    assert_eq!(e.model(), long_help_desk().model());
    let run = ok(&mut e, "run", json!({ "replications": 2 }));
    assert_eq!(run["record"]["sensitivity"][0]["kind"], "design");
}

#[test]
fn a_factor_that_cannot_affect_a_result_has_no_significant_effect() {
    // As in the sweep: a second server after the first cannot change the first one's waits.
    let mut e = short_mm1();
    ok(
        &mut e,
        "disconnect",
        json!({ "from": "server", "to": "exit" }),
    );
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "server", "id": "pack", "capacity": 1,
                "service": { "type": "exponential", "mean": 0.5 } }),
    );
    ok(&mut e, "connect", json!({ "from": "server", "to": "pack" }));
    ok(&mut e, "connect", json!({ "from": "pack", "to": "exit" }));
    let r = ok(
        &mut e,
        "experiment.design",
        json!({
            "factors": [
                { "id": "server", "field": "mean", "min": 1.0, "max": 1.04 },
                { "id": "pack", "field": "mean", "levels": [0.5, 0.6] }
            ],
            "results": [{ "element": "server", "metric": "mean_wait" }]
        }),
    );
    // A range in a full factorial is its two ends.
    assert_eq!(r["factors"][0]["levels"], json!([1.0, 1.04]));
    let pack = main_effect(&r, "pack");
    assert_eq!(pack["effect"].as_f64(), Some(0.0), "{pack}");
    assert_eq!(pack["significant"], false, "{pack}");
    let interaction = &r["interactions"][0];
    assert_eq!(interaction["effect"].as_f64(), Some(0.0), "{interaction}");
    assert_eq!(interaction["significant"], false, "{interaction}");
    // The server's own service time does, as in the sweep of issue #66 (+0.634).
    let server = main_effect(&r, "server");
    assert!(
        (server["effect"].as_f64().unwrap_or(0.0) - 0.634).abs() < 0.001,
        "{server}"
    );
    assert_eq!(server["significant"], true, "{server}");
}

#[test]
fn common_random_numbers_narrow_a_designs_intervals() {
    // Issue #66 for a design: small changes to both times of the M/M/1. Paired over the
    // replications, the main effects' intervals are far narrower than those of independent runs
    // at each point would be: for a contrast (y3 + y4 − y1 − y2) / 2 of independent means, the
    // half-width is the root of the sum of (hw_i / 2)².
    let mut e = short_mm1();
    let r = ok(
        &mut e,
        "experiment.design",
        json!({
            "factors": [
                { "id": "arrivals", "field": "mean", "levels": [1.3333, 1.38] },
                { "id": "server", "field": "mean", "levels": [1.0, 1.04] }
            ],
            "results": [{ "element": "server", "metric": "mean_wait" }]
        }),
    );
    let unpaired = (0..4)
        .map(|i| {
            let h = at_point(&r, i, "half_width") / 2.0;
            h * h
        })
        .sum::<f64>()
        .sqrt();
    for id in ["arrivals", "server"] {
        let m = main_effect(&r, id);
        let hw = m["half_width"].as_f64().unwrap_or(f64::INFINITY);
        assert!(hw < unpaired / 2.0, "{id}: {hw} against {unpaired}: {m}");
        assert_eq!(m["significant"], true, "{m}");
    }
}

/// Factor `k`'s values across a design's points.
fn column(r: &Value, k: usize) -> Vec<f64> {
    r["points"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| p["values"][k].as_f64().unwrap_or(f64::NAN))
        .collect()
}

#[test]
fn a_latin_hypercube_takes_each_stratum_once_and_follows_the_seed() {
    let mut e = short_mm1();
    let design = |e: &mut Engine, seed: u64, with_units: bool, points: u32| {
        let mut factors = vec![
            json!({ "id": "arrivals", "field": "mean", "min": 1.5, "max": 3.0 }),
            json!({ "id": "server", "field": "mean", "min": 0.5, "max": 1.0 }),
        ];
        if with_units {
            factors.push(json!({ "id": "server", "field": "capacity", "min": 1, "max": 4 }));
        }
        ok(
            e,
            "experiment.design",
            json!({
                "design": "latin_hypercube",
                "points": points,
                "factors": factors,
                "results": [{ "element": "server", "metric": "mean_wait" }],
                "replications": 2,
                "seed": seed
            }),
        )
    };
    let r = design(&mut e, 5, true, 8);
    assert_eq!(r["design"], "latin_hypercube");
    assert_eq!(r["runs"], 16);
    // One point in each eighth of each range.
    for (k, (lo, hi)) in [(1.5, 3.0), (0.5, 1.0)].into_iter().enumerate() {
        let mut strata: Vec<usize> = column(&r, k)
            .iter()
            .map(|x| ((x - lo) / (hi - lo) * 8.0) as usize)
            .collect();
        strata.sort_unstable();
        assert_eq!(strata, (0..8).collect::<Vec<_>>(), "{}", r["points"]);
    }
    // A count's range is its whole numbers, each taken by two of the eight points.
    let mut units = column(&r, 2);
    units.sort_by(f64::total_cmp);
    assert_eq!(units, [1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0]);
    // The same seed gives the same design and results; another seed another design; a factor
    // added leaves the others' values as they were.
    assert_eq!(design(&mut e, 5, true, 8)["points"], r["points"]);
    assert_ne!(column(&design(&mut e, 6, true, 8), 0), column(&r, 0));
    let fewer = design(&mut e, 5, false, 8);
    assert_eq!(column(&fewer, 0), column(&r, 0));
    assert_eq!(column(&fewer, 1), column(&r, 1));
    // More units wait less (−0.98), and without them a slower server waits longer (+0.79).
    let rho = |r: &Value, field: &str, id: &str| {
        let c = r["correlations"]
            .as_array()
            .and_then(|c| c.iter().find(|c| c["id"] == id && c["field"] == field))
            .cloned()
            .unwrap_or_default();
        assert_eq!(c["n"], r["points"].as_array().map_or(0, Vec::len), "{c}");
        c["spearman"].as_f64().unwrap_or(0.0)
    };
    assert!(rho(&r, "capacity", "server") < -0.5);
    assert!(rho(&fewer, "mean", "server") > 0.5);
    // With 8 points the time between arrivals shows none (0.0): the columns, matched at
    // random, hide its effect behind the server's. With 64 both show, with their signs
    // (−0.56 and +0.83).
    assert!(rho(&fewer, "mean", "arrivals").abs() < 0.1);
    let more = design(&mut e, 5, false, 64);
    assert!(rho(&more, "mean", "arrivals") < -0.4);
    assert!(rho(&more, "mean", "server") > 0.6);
    let run = ok(&mut e, "run", json!({ "replications": 2 }));
    let record = &run["record"]["sensitivity"][0];
    assert_eq!(record["kind"], "design", "{record}");
    assert_eq!(record["points"], 8, "{record}");
    assert_eq!(record["seed"], 5, "{record}");
    assert!(record.get("main_effects").is_none(), "{record}");
    assert!(r.get("main_effects").is_none());
}

#[test]
fn a_sobol_design_is_shifted_batches_that_stay_in_range_and_follow_the_seed() {
    let mut e = short_mm1();
    let design = |e: &mut Engine, seed: u64, with_units: bool, points: u32, batches: u32| {
        let mut factors = vec![
            json!({ "id": "arrivals", "field": "mean", "min": 1.5, "max": 3.0 }),
            json!({ "id": "server", "field": "mean", "min": 0.5, "max": 1.0 }),
        ];
        if with_units {
            factors.push(json!({ "id": "server", "field": "capacity", "min": 1, "max": 4 }));
        }
        ok(
            e,
            "experiment.design",
            json!({
                "design": "sobol",
                "points": points,
                "batches": batches,
                "factors": factors,
                "results": [{ "element": "server", "metric": "mean_wait" }],
                "replications": 2,
                "seed": seed
            }),
        )
    };
    let r = design(&mut e, 5, true, 16, 4);
    assert_eq!(r["design"], "sobol");
    assert_eq!(r["batches"], 4);
    assert_eq!(r["points_per_batch"], 16);
    assert_eq!(r["runs"], 16 * 4 * 2);
    let points = r["points"].as_array().cloned().unwrap_or_default();
    assert_eq!(points.len(), 64);
    // Every point is inside the ranges, and each is in its batch.
    for (i, p) in points.iter().enumerate() {
        assert_eq!(p["batch"], i / 16, "{p}");
        for (k, (lo, hi)) in [(1.5, 3.0), (0.5, 1.0)].into_iter().enumerate() {
            let x = p["values"][k].as_f64().unwrap_or(f64::NAN);
            assert!(x > lo && x < hi, "{x} outside {lo}..{hi}");
        }
        let units = p["values"][2].as_f64().unwrap_or(f64::NAN);
        assert!([1.0, 2.0, 3.0, 4.0].contains(&units), "{units}");
    }
    // Within a batch the 16 points have one in each sixteenth of each range (the first 2^m
    // Sobol points are a (0, m, s)-net in the first two dimensions' margins).
    for b in 0..4 {
        for (k, (lo, hi)) in [(1.5, 3.0), (0.5, 1.0)].into_iter().enumerate() {
            let mut strata: Vec<usize> = points[b * 16..(b + 1) * 16]
                .iter()
                .map(|p| {
                    ((p["values"][k].as_f64().unwrap_or(0.0) - lo) / (hi - lo) * 16.0) as usize
                })
                .collect();
            strata.sort_unstable();
            assert_eq!(strata, (0..16).collect::<Vec<_>>(), "batch {b} factor {k}");
        }
    }
    // A count's range is its whole numbers, each taken by four of a batch's sixteen points.
    for b in 0..4 {
        let mut units: Vec<f64> = points[b * 16..(b + 1) * 16]
            .iter()
            .map(|p| p["values"][2].as_f64().unwrap_or(0.0))
            .collect();
        units.sort_by(f64::total_cmp);
        assert_eq!(units.iter().filter(|&&u| u == 1.0).count(), 4, "{units:?}");
        assert_eq!(units.iter().filter(|&&u| u == 4.0).count(), 4, "{units:?}");
    }
    // The batches are shifted differently, so their points differ.
    assert_ne!(points[0]["values"], points[16]["values"]);
    assert_ne!(points[16]["values"], points[32]["values"]);
    // The same seed gives the same design and results; another seed another design; a factor
    // added last leaves the others' values as they were; more batches keep the first ones.
    assert_eq!(design(&mut e, 5, true, 16, 4)["points"], r["points"]);
    assert_ne!(column(&design(&mut e, 6, true, 16, 4), 0), column(&r, 0));
    let fewer = design(&mut e, 5, false, 16, 4);
    assert_eq!(column(&fewer, 0), column(&r, 0));
    assert_eq!(column(&fewer, 1), column(&r, 1));
    let more = design(&mut e, 5, false, 16, 5);
    assert_eq!(column(&more, 0)[..64], column(&r, 0)[..]);
    // Slower service waits longer, a longer time between arrivals less, more units less.
    let rho = |r: &Value, field: &str, id: &str| {
        let c = r["correlations"]
            .as_array()
            .and_then(|c| c.iter().find(|c| c["id"] == id && c["field"] == field))
            .cloned()
            .unwrap_or_default();
        assert_eq!(c["n"], 64, "{c}");
        assert_eq!(c["batch_spearman"].as_array().map_or(0, Vec::len), 4, "{c}");
        c["spearman"].as_f64().unwrap_or(0.0)
    };
    assert!(rho(&fewer, "mean", "server") > 0.4);
    assert!(rho(&fewer, "mean", "arrivals") < -0.2);
    assert!(rho(&r, "capacity", "server") < -0.5);
    // Each result's mean over the ranges: one per batch, and an interval across them.
    let means = &r["result_means"][0];
    assert_eq!(
        means["batch_means"].as_array().map_or(0, Vec::len),
        4,
        "{means}"
    );
    assert!(means["mean"].as_f64().is_some_and(|m| m > 0.0), "{means}");
    assert!(
        means["half_width"].as_f64().is_some_and(|h| h > 0.0),
        "{means}"
    );
    let run = ok(&mut e, "run", json!({ "replications": 2 }));
    let record = &run["record"]["sensitivity"][0];
    assert_eq!(record["kind"], "design", "{record}");
    assert_eq!(record["points"], 64, "{record}");
    assert_eq!(record["batches"], 4, "{record}");
    assert_eq!(record["seed"], 5, "{record}");
    assert!(record.get("main_effects").is_none(), "{record}");
}

#[test]
fn a_sobol_design_needs_a_power_of_two_of_points_and_two_batches() {
    let mut e = short_mm1();
    let factor = json!({ "id": "server", "field": "mean", "min": 0.5, "max": 1.0 });
    let result = json!([{ "element": "server", "metric": "mean_wait" }]);
    let message = |e: &mut Engine, p: Value| {
        e.execute("experiment.design", p)
            .err()
            .map(|e| e.message)
            .unwrap_or_default()
    };
    let m = message(
        &mut e,
        json!({ "factors": [factor], "results": result, "design": "sobol", "points": 6 }),
    );
    assert!(m.contains("power of two") && m.contains("4 or 8"), "{m}");
    for bad in [
        // No points, one point, one batch.
        json!({ "factors": [factor], "results": result, "design": "sobol" }),
        json!({ "factors": [factor], "results": result, "design": "sobol", "points": 1 }),
        json!({ "factors": [factor], "results": result, "design": "sobol", "points": 8, "batches": 1 }),
        // `batches` for other designs.
        json!({ "factors": [factor], "results": result, "design": "latin_hypercube", "points": 8, "batches": 2 }),
        json!({ "factors": [factor], "results": result, "batches": 2 }),
        // Levels instead of a range with a count that is not whole is refused as for a Latin
        // hypercube, and a design too large.
        json!({ "factors": [{ "id": "server", "field": "capacity", "min": 1, "max": 2.5 }], "results": result, "design": "sobol", "points": 8 }),
        json!({ "factors": [factor], "results": result, "design": "sobol", "points": 2048, "batches": 4, "replications": 2 }),
    ] {
        assert_eq!(
            err(&mut e, "experiment.design", bad.clone()),
            ErrorCode::InvalidParams,
            "{bad}"
        );
    }
}

#[test]
fn a_design_too_large_or_malformed_is_refused() {
    let mut e = short_mm1();
    let levels: Vec<f64> = (0..101).map(|i| 1.0 + f64::from(i) * 0.01).collect();
    let r = e.execute(
        "experiment.design",
        json!({
            "factors": [{ "id": "server", "field": "mean", "levels": levels }],
            "results": [{ "element": "server", "metric": "mean_wait" }],
            "replications": 100
        }),
    );
    let message = r.err().map(|e| e.message).unwrap_or_default();
    assert!(
        message.contains("10100 runs") && message.contains("10000"),
        "{message}"
    );
    let factor = json!({ "id": "server", "field": "mean", "levels": [1.0, 1.1] });
    let result = json!([{ "element": "server", "metric": "mean_wait" }]);
    for bad in [
        // A factor twice.
        json!({ "factors": [factor, factor], "results": result }),
        // `points` without a Latin hypercube, and a Latin hypercube without them.
        json!({ "factors": [factor], "results": result, "points": 4 }),
        json!({ "factors": [factor], "results": result, "design": "latin_hypercube" }),
        // A level given twice, and levels with a range.
        json!({ "factors": [{ "id": "server", "field": "mean", "levels": [1.0, 1.0] }], "results": result }),
        json!({ "factors": [{ "id": "server", "field": "mean", "levels": [1.0], "min": 1.0, "max": 2.0 }], "results": result }),
        // A count that is not whole, and an unknown metric.
        json!({ "factors": [{ "id": "server", "field": "capacity", "levels": [1, 1.5] }], "results": result }),
        json!({ "factors": [factor], "results": [{ "element": "server", "metric": "speed" }] }),
        // A Latin hypercube too large.
        json!({ "factors": [factor], "results": result, "design": "latin_hypercube", "points": 5001, "replications": 2 }),
    ] {
        assert_eq!(
            err(&mut e, "experiment.design", bad.clone()),
            ErrorCode::InvalidParams,
            "{bad}"
        );
    }
    assert_eq!(
        err(
            &mut e,
            "experiment.design",
            json!({ "factors": [{ "id": "nowhere", "field": "mean", "levels": [1.0] }], "results": result })
        ),
        ErrorCode::InvalidParams
    );
}

/// The comparison of `element`'s `metric` in a `results.compare` answer.
fn comparison<'a>(r: &'a Value, element: &str, metric: &str) -> &'a Value {
    r["comparisons"]
        .as_array()
        .and_then(|c| {
            c.iter()
                .find(|c| c["element"] == element && c["metric"] == metric)
        })
        .unwrap_or(&Value::Null)
}

#[test]
fn compare_pairs_runs_with_the_same_seed_and_not_others() {
    let mut e = short_mm1();
    assert_eq!(
        err(&mut e, "results.compare", json!({})),
        ErrorCode::NotFound
    );
    ok(&mut e, "run", json!({}));
    assert_eq!(
        err(&mut e, "results.compare", json!({})),
        ErrorCode::NotFound
    );
    ok(
        &mut e,
        "block.set",
        json!({ "id": "server", "service": { "type": "exponential", "mean": 1.04 } }),
    );
    ok(&mut e, "run", json!({}));
    // Same seed and replications: paired, as in the sweep of issue #66.
    let r = ok(&mut e, "results.compare", json!({}));
    assert_eq!(r["paired"], true, "{r}");
    assert_eq!(
        (&r["class"], &r["basis"], &r["paired_replications"]),
        (&json!("paired"), &json!("same_seed"), &json!(10)),
        "{r}"
    );
    let c = comparison(&r, "server", "mean_wait");
    assert!(
        (c["a"]["mean"].as_f64().unwrap_or(0.0) - 2.872).abs() < 0.001,
        "{c}"
    );
    assert!(
        (c["b"]["mean"].as_f64().unwrap_or(0.0) - 3.506).abs() < 0.001,
        "{c}"
    );
    assert!(
        (c["difference"].as_f64().unwrap_or(0.0) - 0.634).abs() < 0.001,
        "{c}"
    );
    assert!(
        (c["half_width"].as_f64().unwrap_or(0.0) - 0.067).abs() < 0.001,
        "{c}"
    );
    assert_eq!((&c["pairs"], &c["df"]), (&json!(10), &json!(9)), "{c}");
    assert_eq!(
        (&c["interval"], &c["significant"]),
        (&json!("paired_t"), &json!(true))
    );
    // Every element and metric both runs report is compared by default.
    let tis = comparison(&r, "exit", "mean_time_in_system");
    assert!(
        (tis["difference"].as_f64().unwrap_or(0.0) - 0.674).abs() < 0.001,
        "{tis}"
    );
    assert_eq!(r["notes"], json!([]));
    // Comparing a run with itself: exactly no difference.
    let last = ok(&mut e, "run", json!({}));
    let same = ok(
        &mut e,
        "results.compare",
        json!({ "a": last, "results": [{ "element": "server", "metric": "mean_wait" }] }),
    );
    let c = comparison(&same, "server", "mean_wait");
    assert_eq!(
        (c["difference"].as_f64(), &c["significant"]),
        (Some(0.0), &json!(false))
    );
    assert_eq!(same["comparisons"].as_array().map(Vec::len), Some(1));

    // Another seed: independent runs, compared by Welch's interval.
    ok(&mut e, "run", json!({ "seed": 7 }));
    let r = ok(&mut e, "results.compare", json!({}));
    assert_eq!(r["paired"], false, "{r}");
    assert_eq!(
        (&r["class"], &r["basis"]),
        (&json!("independent"), &json!("different_seeds")),
        "{r}"
    );
    assert!(r.get("paired_replications").is_none(), "{r}");
    let c = comparison(&r, "server", "mean_wait");
    assert_eq!(c["interval"], "welch_t", "{c}");
    assert!(c.get("pairs").is_none(), "{c}");
    let (d, hw) = (
        c["difference"].as_f64().unwrap_or(f64::NAN),
        c["half_width"].as_f64().unwrap_or(f64::NAN),
    );
    let (ma, mb) = (
        c["a"]["mean"].as_f64().unwrap_or(0.0),
        c["b"]["mean"].as_f64().unwrap_or(0.0),
    );
    assert!((d - (mb - ma)).abs() < 1e-12 && hw > 0.0, "{c}");
    assert!(
        c["df"].as_u64().is_some_and(|df| (1..=18).contains(&df)),
        "{c}"
    );
    assert!(r["method"].as_str().is_some_and(|m| m.contains("Welch")));
}

#[test]
fn compare_copes_with_missing_values_and_too_few_replications() {
    let mut e = Engine::new();
    let run = |seed: u64, waits: Value, lost: Value| {
        json!({ "seed": seed, "replications": 4, "time_unit": "minute",
                "values": { "desk": { "mean_wait": waits, "lost": lost } } })
    };
    // Paired: only replications where both have a value count; one pair gives no interval.
    let a = run(
        1,
        json!([1.0, null, 2.0, null]),
        json!([1.0, 2.0, 3.0, 4.0]),
    );
    let b = run(
        1,
        json!([null, 3.0, 2.5, null]),
        json!([2.0, 3.0, 5.0, 6.0]),
    );
    let r = ok(&mut e, "results.compare", json!({ "a": a, "b": b }));
    let w = comparison(&r, "desk", "mean_wait");
    assert_eq!(
        (&w["pairs"], &w["a"]["n"], &w["b"]["n"]),
        (&json!(1), &json!(2), &json!(2))
    );
    assert_eq!(w["difference"].as_f64(), Some(0.5), "{w}");
    assert!(w["half_width"].is_null() && w["significant"].is_null() && w["df"].is_null());
    // Differences 1, 1, 2, 2 on the other metric: an interval with 3 degrees of freedom.
    let l = comparison(&r, "desk", "lost");
    assert_eq!(
        (&l["pairs"], &l["df"], &l["significant"]),
        (&json!(4), &json!(3), &json!(true))
    );
    // No pair at all.
    let none = ok(
        &mut e,
        "results.compare",
        json!({ "a": run(1, json!([1.0, null, null, null]), json!([])),
                "b": run(1, json!([null, 2.0, null, null]), json!([])),
                "results": [{ "element": "desk", "metric": "mean_wait" },
                            { "element": "nowhere", "metric": "mean_wait" }] }),
    );
    for c in none["comparisons"].as_array().into_iter().flatten() {
        assert_eq!(c["pairs"], 0, "{c}");
        assert!(
            c["difference"].is_null() && c["significant"].is_null(),
            "{c}"
        );
    }
    // Unpaired with one value on a side: a difference but no interval.
    let r = ok(
        &mut e,
        "results.compare",
        json!({ "a": run(1, json!([1.0, null, null, null]), json!([])),
                "b": run(2, json!([2.0, 3.0, null, null]), json!([])),
                "results": [{ "element": "desk", "metric": "mean_wait" }] }),
    );
    let w = comparison(&r, "desk", "mean_wait");
    assert_eq!(
        (&r["paired"], w["difference"].as_f64()),
        (&json!(false), Some(1.5))
    );
    assert!(
        w["half_width"].is_null() && w["significant"].is_null(),
        "{w}"
    );
    // Runs in different time units are noted.
    let four = || json!([1.0, 2.0, 3.0, 4.0]);
    let mut hours = run(1, four(), four());
    hours["time_unit"] = json!("hour");
    let r = ok(
        &mut e,
        "results.compare",
        json!({ "a": run(1, four(), four()), "b": hours }),
    );
    assert!(
        r["notes"][0]
            .as_str()
            .is_some_and(|n| n.contains("time_unit")),
        "{r}"
    );
    // Not results, or an unknown metric: refused.
    for bad in [
        json!({ "a": { "seed": 1 }, "b": run(1, json!([]), json!([])) }),
        json!({ "a": run(1, json!([]), json!([])), "b": run(1, json!([]), json!([])),
                "results": [{ "element": "desk", "metric": "speed" }] }),
        json!({ "a": run(1, json!([]), json!([])), "b": run(1, json!([]), json!([])), "c": 1 }),
    ] {
        assert_eq!(
            err(&mut e, "results.compare", bad),
            ErrorCode::InvalidParams
        );
    }
}

/// A task's units cannot go below one: at one, sensitivity compares from its own value up.
#[test]
fn sensitivity_to_a_single_unit_looks_only_upwards() {
    let mut e = help_desk();
    let r = ok(
        &mut e,
        "experiment.sensitivity",
        json!({
            "parameters": [{ "id": "desk", "field": "capacity" }],
            "results": [{ "element": "desk", "metric": "mean_wait" }],
            "replications": 3,
        }),
    );
    let effect = &r["effects"][0];
    assert_eq!(effect["down"], json!(1.0), "{effect}");
    assert_eq!(effect["up"], json!(2.0));
    assert_eq!(effect["at_down"], effect["result"]);
    assert!(
        effect["elasticity"].as_f64().is_some_and(|x| x < 0.0),
        "{effect}"
    );
}

/// A server's calendar through `block.set`: units off shift outside a calendar, shown in the
/// model and run with an off-shift share; the calendar cannot be removed while the server uses
/// it.
#[test]
fn a_server_follows_its_calendar() {
    let mut e = help_desk();
    ok(
        &mut e,
        "calendar.add",
        json!({"id": "day", "events": [{"start": "2016-01-01T00:00:00", "end": "2016-01-01T04:00:00", "repeat": "FREQ=DAILY"}]}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "available": false, "availability": [{"calendar": "day", "available": true}]}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["available"], false, "{m}");
    assert_eq!(desk["availability"][0]["calendar"], "day", "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let off = r["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .map(|x| x["metrics"]["time_off_shift"]["mean"].clone())
        .unwrap_or_default();
    assert!(off.as_f64().is_some_and(|o| o > 0.0 && o < 1.0), "{r}");
    assert_eq!(
        err(&mut e, "calendar.remove", json!({"id": "day"})),
        ErrorCode::Conflict
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "available": false})
        ),
        ErrorCode::InvalidParams
    );
}

#[test]
fn a_setup_is_set_run_and_removed() {
    let mut e = help_desk();
    // A changeover on a property no element sets is the model's problem, not a refusal.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "setup": {
            "time": {"type": "constant", "value": 0.25},
            "on_change_of": "tier",
            "by_change": [{"from": "a", "to": "b", "time": {"type": "constant", "value": 1.0}}],
        }}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["setup"]["on_change_of"], "tier", "{m}");
    // Before every job instead, with a power: the states, setup among them, cover the time.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "setup": {"time": {"type": "constant", "value": 0.25}},
               "power": {"processing": 10.0, "idle": 1.0}}),
    );
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let metric = |name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    assert!(metric("time_setup").is_some_and(|x| x > 0.0), "{r}");
    let shares: f64 = [
        "time_processing",
        "time_setup",
        "time_starved",
        "time_blocked",
        "time_failed",
        "time_off_shift",
    ]
    .iter()
    .filter_map(|n| metric(n))
    .sum();
    assert!((shares - 1.0).abs() < 1e-9, "{shares}: {r}");
    ok(&mut e, "block.set", json!({"id": "desk", "setup": null}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("\"setup\""), "{m}");
}

/// A planned run time per item gives a server its OEE effectiveness; without it the results
/// have availability only, and removing it removes it from the model.
#[test]
fn a_planned_run_time_gives_effectiveness_and_is_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "oee_availability").is_some(), "{r}");
    assert_eq!(metric(&r, "oee_effectiveness"), None, "{r}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "planned_run_time": {"type": "constant", "value": 0.1}}),
    );
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(
        metric(&r, "oee_effectiveness").is_some_and(|x| x > 0.0),
        "{r}"
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "planned_run_time": null}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("planned_run_time"), "{m}");
}

/// A patience and a way for those who give up are set by command, show in the model, give the
/// server its abandonment rows, and are removed again.
#[test]
fn a_patience_and_an_abandoned_way_are_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "abandoned"), None, "{r}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "patience": {"time": {"type": "exponential", "mean": 1.0}, "until": "done"}}),
    );
    ok(&mut e, "block.add", json!({"kind": "delay", "id": "retry"}));
    let way = ok(&mut e, "connect", json!({"from": "desk", "to": "retry"}));
    let way = way["id"].as_str().unwrap_or_default().to_owned();
    ok(&mut e, "flow.set", json!({"id": way, "abandoned": true}));
    ok(&mut e, "connect", json!({"from": "retry", "to": "desk"}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(m.contains("\"abandoned\":true"), "{m}");
    assert!(m.contains("\"until\":\"done\""), "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "abandoned").is_some_and(|x| x > 0.0), "{r}");
    assert!(metric(&r, "wasted").is_some(), "{r}");
    // `start` is the default, left out of the model.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "patience": {"time": {"type": "constant", "value": 2.0}}}),
    );
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(
        m.contains("\"patience\"") && !m.contains("\"until\""),
        "{m}"
    );
    ok(&mut e, "flow.set", json!({"id": way, "abandoned": false}));
    ok(&mut e, "block.set", json!({"id": "desk", "patience": null}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(!m.contains("abandoned") && !m.contains("patience"), "{m}");
    // Patience is a server's only.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "retry", "patience": {"time": {"type": "constant", "value": 1.0}}})
        ),
        ErrorCode::InvalidParams
    );
}

/// A waiting room per working server or by calendar, and a way for those turned away, are set
/// by command, show in the model, run, and are removed again; a calendar in use by one is
/// guarded, and both ways at once are refused.
#[test]
fn waiting_rooms_that_change_and_a_turned_away_way_are_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, id: &str, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": 0, "queue_per_working_server": true}),
    );
    ok(
        &mut e,
        "block.add",
        json!({"kind": "sink", "id": "elsewhere"}),
    );
    let way = ok(
        &mut e,
        "connect",
        json!({"from": "desk", "to": "elsewhere"}),
    );
    let way = way["id"].as_str().unwrap_or_default().to_owned();
    ok(&mut e, "flow.set", json!({"id": way, "turned_away": true}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(m.contains("\"turned_away\":true"), "{m}");
    assert!(m.contains("\"queue_per_working_server\":true"), "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "desk", "lost").is_some_and(|x| x > 0.0), "{r}");
    // The results say its losses go on by a way of their own (turned away, not lost).
    let flag = |id: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .map(|x| x["turns_away"].clone())
    };
    assert_eq!(flag("desk"), Some(json!(true)), "{r}");
    assert_eq!(flag("elsewhere"), Some(Value::Null), "{r}");
    assert!(
        metric(&r, "elsewhere", "left").is_some_and(|x| x > 0.0),
        "{r}"
    );
    // By calendar instead: per working server goes.
    ok(
        &mut e,
        "calendar.add",
        json!({"id": "rush", "events": [{"start": "2016-01-01T08:00:00", "end": "2016-01-01T12:00:00", "repeat": "FREQ=DAILY"}]}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_shifts": [{"calendar": "rush", "places": 4}]}),
    );
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(
        m.contains("\"queue_shifts\":[{\"calendar\":\"rush\",\"places\":4}]")
            && !m.contains("queue_per_working_server"),
        "{m}"
    );
    assert_eq!(
        err(&mut e, "calendar.remove", json!({"id": "rush"})),
        ErrorCode::Conflict
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "queue_per_working_server": true, "queue_shifts": []}),
        ),
        ErrorCode::InvalidParams
    );
    ok(&mut e, "run", json!({"replications": 2}));
    // An unlimited room drops how its size was set.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": null}),
    );
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(!m.contains("queue_shifts"), "{m}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": 3, "queue_shifts": [{"calendar": "rush", "places": 4}]}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_shifts": []}),
    );
    ok(&mut e, "flow.set", json!({"id": way, "turned_away": false}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(
        !m.contains("turned_away") && !m.contains("queue_shifts"),
        "{m}"
    );
    // A waiting room's settings are a server's only.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "arrivals", "queue_per_working_server": true}),
        ),
        ErrorCode::InvalidParams
    );
}

/// A health check is set by command, shows in the model, runs with a finite buffer, gives the
/// server its rows, and is removed again; it is a server's only.
#[test]
fn a_health_check_is_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "taken_out"), None, "{r}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "health_check": {
            "interval": {"type": "exponential", "mean": 1.0},
            "limit": 0.0,
            "restart": {"type": "constant", "value": 0.5},
            "keep": 1,
            "on_takeout": "resume",
            "place_while_out": "open",
        }}),
    );
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(m.contains("\"on_takeout\":\"resume\""), "{m}");
    assert!(m.contains("\"place_while_out\":\"open\""), "{m}");
    // A finite buffer is allowed with it.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "queue_capacity": 5}),
    );
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "taken_out").is_some(), "{r}");
    assert!(metric(&r, "mean_in_service").is_some(), "{r}");
    assert!(metric(&r, "time_restarting").is_some(), "{r}");
    // Resuming wastes nothing, and reports no waste.
    assert_eq!(metric(&r, "wasted"), None, "{r}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "health_check": null}),
    );
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(!m.contains("health_check"), "{m}");
    ok(&mut e, "block.add", json!({"kind": "delay", "id": "pause"}));
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "pause", "health_check": {
                "interval": {"type": "constant", "value": 1.0},
                "restart": {"type": "constant", "value": 1.0},
            }})
        ),
        ErrorCode::InvalidParams
    );
}

/// A sink made a scrap sink and a connection made rework give the quality rows; unmarking them
/// takes the rows away again.
#[test]
fn scrap_and_rework_are_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "quality_ratio"), None, "{r}");
    // Everything that reaches the exit is scrap, counted against the desk.
    ok(&mut e, "block.set", json!({"id": "exit", "scrap": {}}));
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "scrap_ratio"), Some(1.0), "{r}");
    assert_eq!(metric(&r, "quality_ratio"), Some(0.0), "{r}");
    ok(&mut e, "block.set", json!({"id": "exit", "scrap": null}));
    // The way out marked rework instead.
    ok(&mut e, "flow.set", json!({"id": "flow-2", "rework": true}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(m.to_string().contains("\"rework\":true"), "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "rework_ratio"), Some(1.0), "{r}");
    ok(&mut e, "flow.set", json!({"id": "flow-2", "rework": false}));
    let m = ok(&mut e, "model.get", json!({}));
    assert!(
        !m.to_string().contains("rework") && !m.to_string().contains("scrap"),
        "{m}"
    );
}

/// A customer demand on the exit gives it takt and the desk a cycle time; a demand per shift
/// with no calendar is the model's problem; removing the demand removes them.
#[test]
fn a_demand_gives_takt_and_is_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, id: &str, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "demand": {"quantity": 30.0, "per": "run"}}),
    );
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "exit", "takt").is_some_and(|t| t > 0.0), "{r}");
    assert!(metric(&r, "desk", "cycle_time").is_some(), "{r}");
    ok(&mut e, "block.set", json!({"id": "exit", "demand": null}));
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "exit", "takt"), None, "{r}");
    assert_eq!(metric(&r, "desk", "cycle_time"), None, "{r}");
}

/// A calendar a demand counts its shifts by cannot be removed while the demand names it.
#[test]
fn a_calendar_a_demand_uses_is_not_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "calendar.add",
        json!({"id": "shifts", "events": [{"start": "2016-01-01T08:00:00", "end": "2016-01-01T16:00:00", "repeat": "FREQ=DAILY"}]}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "demand": {"quantity": 30.0, "per": "shift", "calendar": "shifts"}}),
    );
    assert_eq!(
        err(&mut e, "calendar.remove", json!({"id": "shifts"})),
        ErrorCode::Conflict
    );
    ok(&mut e, "block.set", json!({"id": "exit", "demand": null}));
    ok(&mut e, "calendar.remove", json!({"id": "shifts"}));
}

/// Time in system by percentile on the exit: set with a target, reported, read back in the
/// model, refused on a block that is not a sink, and removed with null.
#[test]
fn time_in_system_is_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "exit"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "time_in_system_p50"), None, "{r}");
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "time_in_system": {"within": 5.0}}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let exit = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "exit"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(exit["time_in_system"], json!({"within": 5.0}), "{exit}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let (p50, p95) = (
        metric(&r, "time_in_system_p50"),
        metric(&r, "time_in_system_p95"),
    );
    assert!(p50.zip(p95).is_some_and(|(a, b)| 0.0 <= a && a <= b), "{r}");
    assert!(
        metric(&r, "within_target_share").is_some_and(|s| (0.0..=1.0).contains(&s)),
        "{r}"
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "time_in_system": {"within": 5.0}})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "time_in_system": null}),
    );
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "time_in_system_p50"), None, "{r}");
    assert_eq!(metric(&r, "within_target_share"), None, "{r}");
}

/// A calendar a time in system counts working time on cannot be removed while it names it.
#[test]
fn a_calendar_a_time_in_system_uses_is_not_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "calendar.add",
        json!({"id": "weekdays", "events": [{"start": "2016-01-04T00:00:00", "end": "2016-01-09T00:00:00", "repeat": "FREQ=WEEKLY"}]}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "time_in_system": {"calendar": "weekdays"}}),
    );
    assert_eq!(
        err(&mut e, "calendar.remove", json!({"id": "weekdays"})),
        ErrorCode::Conflict
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "exit", "time_in_system": null}),
    );
    ok(&mut e, "calendar.remove", json!({"id": "weekdays"}));
}

/// Processing times by property value: set on a server, read back, run, refused where they do
/// not apply, and removed.
#[test]
fn processing_times_by_property_are_set_run_and_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "property.set",
        json!({"element": "arrivals", "name": "tier",
               "value": {"mix": [{"value": "gold", "share": 1.0}]}}),
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "processing_by": {
            "property": "tier",
            "by_value": [{"value": "gold", "time": {"type": "constant", "value": 0.125}}],
        }}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["processing_by"]["property"], "tier", "{m}");
    assert_eq!(desk["processing_by"]["by_value"][0]["value"], "gold", "{m}");
    // Every entity is gold, served in 0.125 rather than the desk's own 1.5 on average: with an
    // arrival every 2 on average, the desk is busy about 0.0625 of the time, not 0.75.
    let r = ok(&mut e, "run", json!({"replications": 2}));
    let busy = r["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
        .and_then(|x| x["metrics"]["utilisation"]["mean"].as_f64());
    assert!(busy.is_some_and(|b| (0.04..0.09).contains(&b)), "{r}");
    // A sink takes none.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "exit", "processing_by": {"property": "tier"}})
        ),
        ErrorCode::InvalidParams
    );
    // Misspelt fields are refused.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "processing_by": {"propery": "tier"}})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "processing_by": null}),
    );
    let m = ok(&mut e, "model.get", json!({}));
    assert!(!m.to_string().contains("processing_by"), "{m}");
}

/// A shared task's service times by serving pool: set by command, read back, checked (a pool the
/// model lacks, one the task does not need, one twice), refused where they do not apply, undone
/// and removed.
#[test]
fn service_times_by_resource_are_set_checked_and_removed() {
    let mut e = help_desk();
    for pool in ["able", "baker", "cook"] {
        ok(&mut e, "resource.add", json!({"id": pool}));
    }
    ok(
        &mut e,
        "block.add",
        json!({"kind": "shared_task", "id": "fit",
               "needs": [{"resource": "able"}, {"resource": "baker"}]}),
    );
    let before = ok(&mut e, "model.get", json!({})).to_string();
    let fit = |e: &mut Engine| {
        ok(e, "model.get", json!({}))["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "fit"))
            .cloned()
            .unwrap_or_default()
    };
    ok(
        &mut e,
        "block.set",
        json!({"id": "fit", "processing_by_resource": {"by_resource": [
            {"resource": "able", "time": {"type": "constant", "value": 2.0}},
            {"resource": "baker", "time": {"type": "constant", "value": 3.0}},
        ]}}),
    );
    let t = fit(&mut e);
    assert_eq!(
        t["processing_by_resource"]["by_resource"][1]["resource"],
        "baker"
    );
    assert_eq!(
        t["processing_by_resource"]["by_resource"][0]["time"]["value"],
        2.0
    );
    let v = ok(&mut e, "model.validate", json!({})).to_string();
    assert!(!v.contains("time_for_"), "{v}");
    // Undo takes the whole change back.
    ok(&mut e, "undo", json!({}));
    assert_eq!(ok(&mut e, "model.get", json!({})).to_string(), before);
    // A pool the model lacks, one the task does not need, and one twice are errors.
    for (entries, code) in [
        (
            json!([{"resource": "nobody", "time": {"type": "constant", "value": 1.0}}]),
            "time_for_unknown_pool",
        ),
        (
            json!([{"resource": "cook", "time": {"type": "constant", "value": 1.0}}]),
            "time_for_pool_not_needed",
        ),
        (
            json!([
                {"resource": "able", "time": {"type": "constant", "value": 1.0}},
                {"resource": "able", "time": {"type": "constant", "value": 2.0}},
            ]),
            "duplicate_time_by_pool",
        ),
    ] {
        ok(
            &mut e,
            "block.set",
            json!({"id": "fit", "processing_by_resource": {"by_resource": entries}}),
        );
        let v = ok(&mut e, "model.validate", json!({})).to_string();
        assert!(v.contains(code), "{code}: {v}");
    }
    // A server or a sink has no pools to key by; misspelt fields are refused.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "desk", "processing_by_resource": {"by_resource": []}})
        ),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "fit", "processing_by_resource": {"by_pool": []}})
        ),
        ErrorCode::InvalidParams
    );
    ok(
        &mut e,
        "block.set",
        json!({"id": "fit", "processing_by_resource": null}),
    );
    assert!(fit(&mut e).get("processing_by_resource").is_none());
}

/// Balking and a way for those that balk are set by command, show in the model, give the server
/// its balking rows, undo exactly, and are removed again; a bad table is reported.
#[test]
fn balking_and_a_balked_way_are_set_run_and_removed() {
    let mut e = help_desk();
    let metric = |r: &serde_json::Value, id: &str, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == id))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(metric(&r, "desk", "balked"), None, "{r}");
    let before = ok(&mut e, "model.get", json!({})).to_string();
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "balking": {"type": "table", "join": [{"waiting": 1, "probability": 0.5}]}}),
    );
    ok(&mut e, "undo", json!({}));
    assert_eq!(ok(&mut e, "model.get", json!({})).to_string(), before);
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "balking": {"type": "reciprocal", "counts_in_service": true}}),
    );
    ok(
        &mut e,
        "block.add",
        json!({"kind": "sink", "id": "elsewhere"}),
    );
    let way = ok(
        &mut e,
        "connect",
        json!({"from": "desk", "to": "elsewhere"}),
    );
    let way = way["id"].as_str().unwrap_or_default().to_owned();
    ok(&mut e, "flow.set", json!({"id": way, "balked": true}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(m.contains("\"balked\":true"), "{m}");
    assert!(m.contains("\"type\":\"reciprocal\""), "{m}");
    let r = ok(&mut e, "run", json!({"replications": 2}));
    assert!(metric(&r, "desk", "balked").is_some_and(|x| x > 0.0), "{r}");
    assert!(
        metric(&r, "desk", "balked_share").is_some_and(|x| x > 0.0 && x < 1.0),
        "{r}"
    );
    assert!(
        metric(&r, "elsewhere", "left").is_some_and(|x| x > 0.0),
        "{r}"
    );
    // A table whose rows go backwards, or whose chance is above 1, is an error.
    ok(
        &mut e,
        "block.set",
        json!({"id": "desk", "balking": {"type": "table", "join": [{"waiting": 3, "probability": 0.5}, {"waiting": 1, "probability": 1.5}]}}),
    );
    let v = ok(&mut e, "model.validate", json!({})).to_string();
    assert!(
        v.contains("balking_rows_order") && v.contains("balking_probability"),
        "{v}"
    );
    ok(&mut e, "flow.set", json!({"id": way, "balked": false}));
    ok(&mut e, "block.set", json!({"id": "desk", "balking": null}));
    let m = ok(&mut e, "model.get", json!({})).to_string();
    assert!(!m.contains("balk"), "{m}");
    // A way for those that balk out of a server without balking is an error.
    ok(&mut e, "flow.set", json!({"id": way, "balked": true}));
    let v = ok(&mut e, "model.validate", json!({})).to_string();
    assert!(v.contains("balked_without_balking"), "{v}");
    // Balking is a server's only.
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({"id": "elsewhere", "balking": {"type": "reciprocal"}})
        ),
        ErrorCode::InvalidParams
    );
}

#[test]
fn measured_data_are_fitted_ranked_and_applied_with_block_set() {
    let mut e = help_desk();
    let before = e.model().clone();
    // 400 service times from a log-normal (StochCraft's own sampler, fixed seed).
    let truth = Dist::LogNormal {
        mean: 1.5,
        std_dev: 1.2,
    };
    let mut rng = Rng::new(31);
    let data: Vec<f64> = (0..400).map(|_| truth.sample(&mut rng)).collect();
    let r = ok(&mut e, "estimate.fit", json!({ "data": data }));
    assert_eq!(r["count"], 400);
    assert_eq!(r["ranked_by"], "anderson_darling");
    let candidates = r["candidates"].as_array().cloned().unwrap_or_default();
    assert_eq!(candidates.len(), 8, "{r}");
    assert_eq!(candidates[0]["family"], "log_normal", "{r}");
    assert_eq!(r["best"], candidates[0]["distribution"]);
    assert_eq!(r["best"]["type"], "log_normal");
    let a2: Vec<f64> = candidates
        .iter()
        .map(|c| c["anderson_darling"].as_f64().unwrap_or(f64::NAN))
        .collect();
    assert!(a2.windows(2).all(|w| w[0] <= w[1]), "{a2:?}");
    for c in &candidates {
        for k in ["mean", "std_dev", "log_likelihood", "kolmogorov_smirnov"] {
            assert!(c[k].is_number(), "{k}: {c}");
        }
    }
    // A query: nothing changed, nothing journalled.
    assert_eq!(e.model(), &before);
    assert!(e.journal().len() <= 1);

    // The fit goes straight into block.set.
    ok(
        &mut e,
        "block.set",
        json!({ "id": "desk", "service": r["best"].clone() }),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|es| es.iter().find(|el| el["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(desk["service"], r["best"], "{desk}");

    // Families asked for by name, and the ones needing positive values skipped for a zero.
    let mut with_zero = data.clone();
    with_zero[0] = 0.0;
    let r = ok(
        &mut e,
        "estimate.fit",
        json!({ "data": with_zero, "families": ["lognormal", "normal", "gamma"] }),
    );
    assert_eq!(r["candidates"].as_array().map(Vec::len), Some(1), "{r}");
    assert_eq!(r["candidates"][0]["family"], "normal");
    assert_eq!(
        r["skipped"],
        json!([
            {"family": "log_normal", "reason": "needs every value above 0"},
            {"family": "gamma", "reason": "needs every value above 0"}
        ])
    );
    // With a zero the uniform and triangular bounds may go below 0; each fit still applies.
    let r = ok(&mut e, "estimate.fit", json!({ "data": with_zero }));
    for c in r["candidates"].as_array().cloned().unwrap_or_default() {
        ok(
            &mut e,
            "block.set",
            json!({ "id": "desk", "service": c["distribution"].clone() }),
        );
    }

    // Refusals: too few values, no usable family, an unknown family, no families.
    for bad in [
        json!({ "data": data[..19].to_vec() }),
        json!({ "data": data[..4].to_vec(), "min_count": 2 }),
        json!({ "data": with_zero, "families": ["weibull"] }),
        json!({ "data": vec![2.0; 30] }),
        json!({ "data": data, "families": ["beta"] }),
        json!({ "data": data, "families": [] }),
        json!({ "values": data }),
    ] {
        assert_eq!(err(&mut e, "estimate.fit", bad), ErrorCode::InvalidParams);
    }
    let few = e.execute("estimate.fit", json!({ "data": data[..19].to_vec() }));
    let message = few.err().map(|e| e.message).unwrap_or_default();
    assert!(message.contains("at least 20"), "{message}");
    // A smaller minimum is honoured.
    ok(
        &mut e,
        "estimate.fit",
        json!({ "data": data[..10].to_vec(), "min_count": 10 }),
    );
}

#[test]
fn the_capacity_table_is_a_query() {
    let mm1 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/mm1.bpmn");
    let mut e = Engine::new();
    ok(&mut e, "file.open", json!({"path": mm1.to_string_lossy()}));
    let t = ok(&mut e, "model.capacity", json!({}));
    assert_eq!(t["target"], 0.85);
    assert_eq!(t["time_unit"], "min");
    let row = &t["stations"][0];
    assert_eq!(row["kind"], "server");
    assert_eq!(
        row["arrival_rate"],
        json!({"value": 0.75, "bound": "exact"})
    );
    assert_eq!(row["formula"]["name"], "M/M/1");
    assert_eq!(row["no_formula"], Value::Null);
    assert_eq!(t["bottleneck"], row["id"]);
    // A query: nothing to undo.
    assert_eq!(err(&mut e, "undo", json!({})), ErrorCode::NothingToUndo);
    for bad in [
        json!({"target": 1.0}),
        json!({"target": 0}),
        json!({"tagret": 0.8}),
    ] {
        assert_eq!(err(&mut e, "model.capacity", bad), ErrorCode::InvalidParams);
    }
}

#[test]
fn line_balance_is_a_query_matching_groover_and_refusing_loops() {
    let groover = json!([
        {"id": "1", "time": 0.2},
        {"id": "2", "time": 0.4},
        {"id": "3", "time": 0.7, "after": ["1"]},
        {"id": "4", "time": 0.1, "after": ["1", "2"]},
        {"id": "5", "time": 0.3, "after": ["2"]},
        {"id": "6", "time": 0.11, "after": ["3"]},
        {"id": "7", "time": 0.32, "after": ["3"]},
        {"id": "8", "time": 0.6, "after": ["3", "4"]},
        {"id": "9", "time": 0.27, "after": ["6", "7", "8"]},
        {"id": "10", "time": 0.38, "after": ["5", "8"]},
        {"id": "11", "time": 0.5, "after": ["9", "10"]},
        {"id": "12", "time": 0.12, "after": ["11"]}
    ]);
    // Works with no model open.
    let mut e = Engine::new();
    let r = ok(
        &mut e,
        "line.balance",
        json!({"elements": groover, "cycle": 1.0}),
    );
    assert_eq!(r["cycle"], 1.0);
    assert!((r["work_content"].as_f64().unwrap_or(0.0) - 4.0).abs() < 1e-9);
    assert_eq!(r["theoretical_min"], 4);
    let balances = r["balances"].as_array().map_or(&[][..], Vec::as_slice);
    assert_eq!(balances.len(), 3);
    assert_eq!(balances[0]["heuristic"], "largest_candidate");
    let times: Vec<f64> = balances[0]["stations"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| s["time"].as_f64().unwrap_or(f64::NAN))
        .collect();
    let want = [1.0, 0.81, 0.98, 0.59, 0.62];
    assert_eq!(times.len(), want.len(), "{r}");
    for (got, expected) in times.iter().zip(want) {
        assert!((got - expected).abs() < 1e-9, "{times:?} vs {want:?}");
    }
    assert!((balances[0]["efficiency"].as_f64().unwrap_or(0.0) - 0.8).abs() < 1e-9);
    // Asking for one heuristic returns only that one.
    let single = ok(
        &mut e,
        "line.balance",
        json!({"elements": groover, "cycle": 1.0, "heuristic": "largest_candidate"}),
    );
    assert_eq!(single["balances"].as_array().map(Vec::len), Some(1));
    assert_eq!(single["balances"][0], balances[0]);
    // A query: nothing is journalled or undoable.
    assert!(e.journal().is_empty());
    assert_eq!(err(&mut e, "undo", json!({})), ErrorCode::NothingToUndo);

    // A loop in `after` is refused with a message naming the element.
    let loop_err = e
        .execute(
            "line.balance",
            json!({
                "elements": [
                    {"id": "A", "time": 1.0, "after": ["B"]},
                    {"id": "B", "time": 1.0, "after": ["A"]}
                ],
                "cycle": 2.0
            }),
        )
        .err();
    assert_eq!(
        loop_err.as_ref().map(|x| x.code),
        Some(ErrorCode::InvalidParams)
    );
    assert!(
        loop_err.as_ref().is_some_and(|x| x.message.contains('A')),
        "{loop_err:?}"
    );
    for bad in [
        json!({"elements": [], "cycle": 1.0}),
        json!({"elements": [{"id": "A", "time": 1.0}], "cycle": 0.0}),
        json!({"elements": [{"id": "A", "time": 2.0}], "cycle": 1.0}),
        json!({"elements": [{"id": "A", "time": 1.0, "after": ["Q"]}], "cycle": 2.0}),
        json!({"elements": [{"id": "A", "time": 1.0}], "cycle": 1.0, "extra": true}),
    ] {
        assert_eq!(err(&mut e, "line.balance", bad), ErrorCode::InvalidParams);
    }
}

#[test]
fn conveyor_shape_defaults_to_straight_and_sets_via_block_set() {
    let mut e = Engine::new();
    ok(&mut e, "block.add", json!({ "kind": "source", "id": "in" }));
    ok(
        &mut e,
        "block.add",
        json!({ "kind": "conveyor", "id": "belt", "length": 10.0 }),
    );
    ok(&mut e, "block.add", json!({ "kind": "sink", "id": "out" }));
    ok(&mut e, "connect", json!({ "from": "in", "to": "belt" }));
    ok(&mut e, "connect", json!({ "from": "belt", "to": "out" }));

    let belt_of = |engine: &mut Engine| {
        ok(engine, "model.get", json!({}))["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "belt"))
            .cloned()
            .unwrap_or_default()
    };
    // Straight is the default and left out of the wire JSON.
    assert!(belt_of(&mut e).get("shape").is_none());

    ok(
        &mut e,
        "block.set",
        json!({ "id": "belt", "shape": { "type": "curve", "radius": 2.0, "angle": 90.0 } }),
    );
    assert_eq!(
        belt_of(&mut e)["shape"],
        json!({ "type": "curve", "radius": 2.0, "angle": 90.0 })
    );

    ok(
        &mut e,
        "block.set",
        json!({
            "id": "belt",
            "shape": { "type": "spiral", "radius": 1.2, "rise": 1.5, "turns": 2.0 },
        }),
    );
    assert_eq!(
        belt_of(&mut e)["shape"],
        json!({ "type": "spiral", "radius": 1.2, "rise": 1.5, "turns": 2.0 })
    );

    ok(
        &mut e,
        "block.set",
        json!({ "id": "belt", "shape": { "type": "straight" } }),
    );
    assert!(belt_of(&mut e).get("shape").is_none());
}

/// Starting contents are set with block.set, shown by model.get, run (counted as started and
/// entered, with no behaviour warning), undone with other parameters in one step, refused
/// where they cannot be, and go with a removed block.
#[test]
fn starting_contents_are_set_run_undone_and_removed() {
    let mut e = help_desk();
    let desk = |e: &mut Engine| -> Value {
        let m = ok(e, "model.get", json!({}));
        m["elements"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["id"] == "desk"))
            .cloned()
            .unwrap_or_default()
    };
    let metric = |r: &Value, name: &str| {
        r["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|x| x["id"] == "desk"))
            .and_then(|x| x["metrics"][name]["mean"].as_f64())
    };
    assert!(desk(&mut e).get("starting").is_none());

    // With other parameters: one step to undo.
    ok(
        &mut e,
        "block.set",
        json!({ "id": "desk", "capacity": 2, "starting": 5 }),
    );
    let d = desk(&mut e);
    assert_eq!(
        (d["capacity"].clone(), d["starting"].clone()),
        (json!(2), json!(5))
    );
    ok(&mut e, "undo", json!({}));
    let d = desk(&mut e);
    assert_eq!(d["capacity"], json!(1));
    assert!(d.get("starting").is_none(), "{d}");
    assert!(e.model().starting.is_empty());
    ok(&mut e, "redo", json!({}));
    assert_eq!(desk(&mut e)["starting"], json!(5));

    // Run without a warm-up: the five count as started and entered at the desk.
    ok(&mut e, "experiment.set", json!({ "warmup": 0.0 }));
    let r = ok(&mut e, "run", json!({ "replications": 2 }));
    assert_eq!(metric(&r, "started"), Some(5.0), "{r}");
    assert!(metric(&r, "entered").is_some_and(|n| n >= 5.0), "{r}");
    let warnings = r["warnings"].to_string();
    assert!(
        !warnings.contains("unbalanced") && !warnings.contains("unaccounted"),
        "{warnings}"
    );
    // With a warm-up they are inside at its end like any others, and none are started after it.
    ok(&mut e, "experiment.set", json!({ "warmup": 60.0 }));
    let r = ok(&mut e, "run", json!({ "replications": 2 }));
    assert_eq!(metric(&r, "started"), None, "{r}");

    // `null` and 0 both clear them, alone one step to undo.
    ok(
        &mut e,
        "block.set",
        json!({ "id": "desk", "starting": null }),
    );
    assert!(desk(&mut e).get("starting").is_none());
    ok(&mut e, "undo", json!({}));
    assert_eq!(desk(&mut e)["starting"], json!(5));
    ok(&mut e, "block.set", json!({ "id": "desk", "starting": 0 }));
    assert!(e.model().starting.is_empty());

    // Not where they cannot be.
    assert_eq!(
        err(&mut e, "block.set", json!({ "id": "exit", "starting": 2 })),
        ErrorCode::InvalidParams
    );
    assert_eq!(
        err(
            &mut e,
            "block.set",
            json!({ "id": "arrivals", "starting": 2 })
        ),
        ErrorCode::InvalidParams
    );

    // More than a finite waiting room holds is an error of the model: the desk's 2 units and 2
    // places waiting hold 4.
    assert_eq!(desk(&mut e)["capacity"], json!(2));
    ok(
        &mut e,
        "block.set",
        json!({ "id": "desk", "queue_capacity": 2, "starting": 5 }),
    );
    let v = ok(&mut e, "model.validate", json!({}));
    assert!(v.to_string().contains("bad_starting"), "{v}");
    ok(&mut e, "block.set", json!({ "id": "desk", "starting": 4 }));
    let v = ok(&mut e, "model.validate", json!({}));
    assert!(!v.to_string().contains("bad_starting"), "{v}");

    // Removing the block takes its starting contents with it, and undo brings them back.
    ok(&mut e, "block.remove", json!({ "id": "desk" }));
    assert!(e.model().starting.is_empty());
    ok(&mut e, "undo", json!({}));
    assert_eq!(desk(&mut e)["starting"], json!(4));
}

/// What `model.get` returns, with a drawn shape and a three-point estimate, goes back in through
/// `model.set` and comes out the same: the two keys are accepted and applied, not dropped.
#[test]
fn model_get_with_bounds_and_estimate_round_trips_through_model_set() {
    let mut e = help_desk();
    ok(
        &mut e,
        "layout.set",
        json!({ "shapes": [{ "id": "desk", "x": 300, "y": 20 }] }),
    );
    ok(
        &mut e,
        "estimate.set",
        json!({ "id": "desk", "family": "triangular", "min": 0.5, "mode": 1.0, "max": 3.0 }),
    );
    let m = ok(&mut e, "model.get", json!({}));
    let desk = m["elements"]
        .as_array()
        .and_then(|v| v.iter().find(|x| x["id"] == "desk"))
        .cloned()
        .unwrap_or_default();
    assert!(
        desk.get("bounds").is_some() && desk.get("estimate").is_some(),
        "{desk}"
    );

    let mut other = Engine::new();
    ok(&mut other, "model.set", json!({ "model": m }));
    assert_eq!(ok(&mut other, "model.get", json!({})), m);
    assert!(!other.model().layout.is_empty());
    assert!(!other.model().estimates.is_empty());

    // An estimate the model could not keep (both `max` and `p95`) is refused, not dropped.
    let mut both = m.clone();
    if let Some(d) = both["elements"]
        .as_array_mut()
        .and_then(|v| v.iter_mut().find(|x| x["id"] == "desk"))
    {
        d["estimate"]["p95"] = json!(2.5);
    }
    let mut third = Engine::new();
    assert_eq!(
        err(&mut third, "model.set", json!({ "model": both })),
        ErrorCode::InvalidParams
    );
    assert!(third.model().elements.is_empty());
}

/// Removing the flow an exclusive gateway names as its default (by `disconnect` or by removing
/// the block at its other end) clears the default, so the file still saves in place; undo gives
/// the default back.
#[test]
fn removing_a_gateways_default_flow_clears_it_and_undo_restores_it() {
    let gateway_default = |e: &mut Engine| {
        let m = ok(e, "model.get", json!({}));
        m["elements"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["id"] == "check"))
            .map(|x| x["default"].clone())
            .unwrap_or_default()
    };
    let build = |e: &mut Engine| {
        ok(
            e,
            "block.add",
            json!({ "kind": "exclusive_gateway", "id": "check" }),
        );
        ok(e, "block.add", json!({ "kind": "delay", "id": "walk" }));
        ok(e, "connect", json!({ "from": "desk", "to": "check" }));
        ok(
            e,
            "connect",
            json!({ "from": "check", "to": "exit", "id": "done" }),
        );
        ok(
            e,
            "connect",
            json!({ "from": "check", "to": "walk", "id": "other" }),
        );
        ok(e, "connect", json!({ "from": "walk", "to": "exit" }));
        ok(e, "block.set", json!({ "id": "check", "default": "done" }));
    };
    let dir = scratch("dangling-default");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);

    // disconnect, then save in place, then undo.
    let mut e = help_desk();
    ok(
        &mut e,
        "disconnect",
        json!({ "from": "desk", "to": "exit" }),
    );
    build(&mut e);
    let path = dir.join("a.bpmn");
    ok(
        &mut e,
        "file.save",
        json!({ "path": path.to_string_lossy() }),
    );
    let mut f = Engine::new();
    ok(
        &mut f,
        "file.open",
        json!({ "path": path.to_string_lossy() }),
    );
    assert_eq!(gateway_default(&mut f), json!("done"));
    ok(&mut f, "disconnect", json!({ "id": "done" }));
    assert_eq!(gateway_default(&mut f), Value::Null);
    ok(&mut f, "file.save", json!({}));
    ok(&mut f, "undo", json!({}));
    assert_eq!(gateway_default(&mut f), json!("done"));
    ok(&mut f, "redo", json!({}));
    assert_eq!(gateway_default(&mut f), Value::Null);

    // block.remove of the block the default flow leads to.
    let mut g = help_desk();
    ok(
        &mut g,
        "disconnect",
        json!({ "from": "desk", "to": "exit" }),
    );
    build(&mut g);
    let path = dir.join("b.bpmn");
    ok(
        &mut g,
        "file.save",
        json!({ "path": path.to_string_lossy() }),
    );
    let mut h = Engine::new();
    ok(
        &mut h,
        "file.open",
        json!({ "path": path.to_string_lossy() }),
    );
    ok(&mut h, "block.remove", json!({ "id": "exit" }));
    assert_eq!(gateway_default(&mut h), Value::Null);
    ok(&mut h, "file.save", json!({}));
    ok(&mut h, "undo", json!({}));
    assert_eq!(gateway_default(&mut h), json!("done"));
}

/// A pool a transport carries with cannot be removed, as one a task needs cannot.
#[test]
fn a_pool_a_transport_uses_cannot_be_removed() {
    let mut e = help_desk();
    ok(
        &mut e,
        "resource.add",
        json!({"id": "carriers", "quantity": 1}),
    );
    let constant = json!({"type": "constant", "value": 1.0});
    ok(
        &mut e,
        "block.add",
        json!({"kind": "transport", "id": "carry", "pool": "carriers",
               "load": constant, "unload": constant}),
    );
    assert_eq!(
        err(&mut e, "resource.remove", json!({"id": "carriers"})),
        ErrorCode::Conflict
    );
    ok(&mut e, "block.remove", json!({"id": "carry"}));
    ok(&mut e, "resource.remove", json!({"id": "carriers"}));
}

/// A run an experiment makes fails as a run does: the stuck-time error says when and where,
/// not just that it happened.
#[test]
fn a_sweep_run_where_time_stops_moving_reports_when_and_where() {
    let r = within(300, || {
        let mut e = zero_time_loop();
        e.execute(
            "experiment.sweep",
            json!({
                "parameter": { "id": "work", "field": "capacity" },
                "values": [1, 2],
                "results": [{ "element": "work", "metric": "mean_wait" }]
            }),
        )
    });
    assert!(r.is_some(), "the sweep did not end");
    let error = r.and_then(Result::err).map(|e| e.to_json());
    assert_time_stopped(&error.unwrap_or_default());
}

/// A background run that finished before `run.cancel` reached it is reported finished and its
/// results are kept, as if it had been polled: here the second set of results `results.compare`
/// needs.
#[test]
fn cancelling_a_run_that_already_finished_keeps_its_results() {
    let mut e = help_desk();
    ok(&mut e, "experiment.set", json!({"duration": 1.0}));
    ok(&mut e, "run", json!({"replications": 2}));
    assert_eq!(
        err(&mut e, "results.compare", json!({})),
        ErrorCode::NotFound,
        "one set of results cannot be compared"
    );
    ok(
        &mut e,
        "run.start",
        json!({"replications": 2, "mode": "threads", "threads": 1}),
    );
    // Long enough for a run this small to end, with nobody polling.
    std::thread::sleep(std::time::Duration::from_millis(1_500));
    let cancelled = ok(&mut e, "run.cancel", json!({}));
    assert_eq!(cancelled["state"], "finished", "{cancelled}");
    ok(&mut e, "results.compare", json!({}));
}

/// Several comparisons that must hold together (Bonferroni): Law, 5th ed., Table 10.6 (p. 567),
/// four inventory policies each against the first (data of Table 10.5), at 90% together, so
/// 97.5% each. Paired here, as the runs share their seed and replications; the paired-t
/// intervals reproduce the book's to two decimals. Without the option each is at 90% alone.
#[test]
fn compare_holds_several_comparisons_together_by_bonferroni() {
    let mut e = Engine::new();
    let policies = [
        [126.97, 124.31, 126.68, 122.66, 127.23],
        [118.21, 120.22, 122.45, 122.68, 119.40],
        [120.77, 129.32, 120.61, 123.65, 127.34],
        [131.64, 137.07, 129.91, 129.97, 131.08],
        [141.09, 143.86, 144.30, 141.72, 142.61],
    ];
    let run = |pick: &dyn Fn(usize) -> usize| {
        let values: serde_json::Map<String, Value> = (1..5)
            .map(|i| {
                (
                    format!("p{}", i + 1),
                    json!({ "mean_wait": policies[pick(i)] }),
                )
            })
            .collect();
        json!({ "seed": 1, "replications": 5, "time_unit": "minute", "values": values })
    };
    let (a, b) = (run(&|_| 0), run(&|i| i));
    let together = ok(
        &mut e,
        "results.compare",
        json!({ "a": a, "b": b, "confidence": 0.9, "bonferroni": true }),
    );
    assert_eq!(together["paired"], true);
    assert_eq!(together["bonferroni"], true);
    assert!(
        together["each_confidence"]
            .as_f64()
            .is_some_and(|c| (c - 0.975).abs() < 1e-12),
        "{together}"
    );
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let ends = |r: &Value, id: &str| {
        let c = comparison(r, id, "mean_wait");
        let (d, h) = (
            c["difference"].as_f64().unwrap_or(f64::NAN),
            c["half_width"].as_f64().unwrap_or(f64::NAN),
        );
        (r2(d - h), r2(d + h))
    };
    for (id, want) in [
        ("p2", (-10.44, 0.48)),
        ("p3", (-8.80, 6.34)),
        ("p4", (0.27, 12.46)),
        ("p5", (13.48, 20.81)),
    ] {
        assert_eq!(ends(&together, id), want, "{id}");
    }
    assert!(
        together["method"]
            .as_str()
            .is_some_and(|m| m.contains("hold together (Bonferroni)")),
        "{together}"
    );
    // Each on its own at 90%: narrower, so the second policy now differs from the first.
    let alone = ok(
        &mut e,
        "results.compare",
        json!({ "a": a, "b": b, "confidence": 0.9 }),
    );
    assert_eq!(alone["each_confidence"], 0.9);
    let c = comparison(&alone, "p2", "mean_wait");
    assert_eq!(c["significant"], true, "{c}");
    assert_eq!(
        comparison(&together, "p2", "mean_wait")["significant"],
        false
    );
    // The default is 95% on its own, as before.
    let default = ok(&mut e, "results.compare", json!({ "a": a, "b": b }));
    assert_eq!(
        (&default["confidence"], &default["bonferroni"]),
        (&json!(0.95), &json!(false))
    );
    assert!(
        default["method"]
            .as_str()
            .is_some_and(|m| m.contains("its 95% paired-t half-width"))
    );
    assert_eq!(
        err(
            &mut e,
            "results.compare",
            json!({ "a": a, "b": b, "confidence": 0.8 })
        ),
        ErrorCode::InvalidParams
    );
}

/// Law, 5th ed., Table 6.7 (p. 326): 219 interarrival times at a drive-up bank.
fn drive_up_bank() -> Vec<f64> {
    let rows = [
        "0.01 0.01 0.01 0.01 0.01 0.01 0.01 0.01 0.02 0.02 0.03 0.03 0.03 0.04 0.04 0.04 0.04 0.04 0.04 0.05 0.05 0.05 0.05 0.05 0.05 0.05 0.05 0.05 0.05 0.06 0.06 0.06",
        "0.06 0.07 0.07 0.07 0.07 0.07 0.07 0.07 0.07 0.07 0.07 0.08 0.08 0.08 0.08 0.09 0.09 0.10 0.10 0.10 0.10 0.10 0.10 0.10 0.10 0.10 0.11 0.11 0.11 0.11 0.11 0.12",
        "0.12 0.12 0.12 0.13 0.13 0.14 0.14 0.14 0.14 0.15 0.15 0.15 0.15 0.15 0.15 0.17 0.18 0.19 0.19 0.19 0.20 0.21 0.21 0.21 0.21 0.21 0.22 0.22 0.22 0.23 0.23 0.23",
        "0.23 0.23 0.24 0.25 0.25 0.25 0.25 0.25 0.26 0.26 0.26 0.26 0.26 0.27 0.28 0.28 0.29 0.29 0.30 0.31 0.31 0.32 0.35 0.35 0.35 0.36 0.36 0.36 0.37 0.37 0.38 0.38",
        "0.38 0.38 0.38 0.39 0.40 0.40 0.41 0.41 0.43 0.43 0.43 0.44 0.45 0.45 0.46 0.47 0.47 0.47 0.48 0.49 0.49 0.49 0.49 0.50 0.50 0.50 0.51 0.51 0.51 0.52 0.52 0.53",
        "0.53 0.53 0.54 0.54 0.55 0.55 0.56 0.57 0.57 0.60 0.61 0.61 0.63 0.63 0.64 0.65 0.65 0.65 0.69 0.69 0.70 0.72 0.72 0.72 0.74 0.75 0.76 0.77 0.79 0.84 0.86 0.87",
        "0.88 0.88 0.90 0.93 0.93 0.95 0.97 1.03 1.05 1.05 1.06 1.09 1.10 1.11 1.12 1.17 1.18 1.24 1.24 1.28 1.33 1.38 1.44 1.51 1.72 1.83 1.96",
    ];
    rows.iter()
        .flat_map(|r| r.split(' '))
        .filter_map(|v| v.parse().ok())
        .collect()
}

/// Each fit has a verdict at 5% from both tests. Law, 5th ed., Examples 6.18 and 6.19
/// (pp. 355–357): the exponential fitted to the drive-up bank's 219 interarrival times has
/// D = 0.047 and A² = 0.558 (with the book's rounded mean 0.399; 0.0473 and 0.5579 with the
/// exact one), modified 0.70 and 0.56, under Stephens's 1.094 and 1.321: not rejected. A normal
/// fitted to the same skewed data is rejected; a gamma, with no case of its own, is judged
/// against the all-known points (2.492 and 1.358), a conservative test.
#[test]
fn every_fit_has_a_verdict_at_five_percent() {
    let mut e = Engine::new();
    let data = drive_up_bank();
    assert_eq!(data.len(), 219);
    let r = ok(
        &mut e,
        "estimate.fit",
        json!({ "data": data, "families": ["exponential", "normal", "gamma"] }),
    );
    assert!(
        r["tests_note"]
            .as_str()
            .is_some_and(|n| n.contains("reject almost any"))
    );
    let of = |family: &str| {
        r["candidates"]
            .as_array()
            .and_then(|c| c.iter().find(|c| c["family"] == family))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let expo = &of("exponential")["tests"];
    assert_eq!(expo["case"], "exponential", "{expo}");
    let ad = &expo["anderson_darling"];
    let ks = &expo["kolmogorov_smirnov"];
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    assert!((f(&ad["statistic"]) - 0.558).abs() < 1e-3, "{ad}");
    assert!((f(&ad["modified"]) - 0.5594).abs() < 1e-3, "{ad}");
    assert_eq!(
        (f(&ad["critical"]), &ad["verdict"]),
        (1.321, &json!("not_rejected"))
    );
    assert!((f(&ks["statistic"]) - 0.0473).abs() < 1e-3, "{ks}");
    assert!((f(&ks["modified"]) - 0.699).abs() < 2e-3, "{ks}");
    assert_eq!(
        (f(&ks["critical"]), &ks["verdict"]),
        (1.094, &json!("not_rejected"))
    );

    let normal = &of("normal")["tests"];
    assert_eq!(normal["case"], "normal");
    assert_eq!(
        normal["anderson_darling"]["verdict"], "rejected",
        "{normal}"
    );
    assert_eq!(
        normal["kolmogorov_smirnov"]["verdict"], "rejected",
        "{normal}"
    );

    let gamma = &of("gamma")["tests"];
    assert_eq!(gamma["case"], "all_parameters_known");
    assert!(
        (f(&gamma["anderson_darling"]["critical"]) - 2.492).abs() < 5e-4,
        "{gamma}"
    );
    assert!(
        (f(&gamma["kolmogorov_smirnov"]["critical"]) - 1.358).abs() < 5e-4,
        "{gamma}"
    );
    assert!(
        ["rejected", "not_rejected_conservative"]
            .contains(&gamma["anderson_darling"]["verdict"].as_str().unwrap_or("")),
        "{gamma}"
    );
}

/// The verdicts reject a true model about as often as they should: data drawn from the family
/// fitted, 400 samples of 50, rejected by each test in about 5% of samples (Stephens's points
/// for estimated parameters are asymptotic, so a few points either way).
#[test]
fn a_true_model_is_rejected_about_one_time_in_twenty() {
    let mut e = Engine::new();
    let mut rng = Rng::new(2027);
    for (family, truth) in [
        ("exponential", Dist::Exponential { mean: 2.0 }),
        (
            "normal",
            Dist::Normal {
                mean: 10.0,
                std_dev: 2.0,
            },
        ),
        (
            "weibull",
            Dist::Weibull {
                shape: 1.7,
                scale: 3.0,
            },
        ),
    ] {
        let (mut ad, mut ks) = (0u32, 0u32);
        let samples = 400u32;
        for _ in 0..samples {
            let data: Vec<f64> = (0..50).map(|_| truth.sample(&mut rng)).collect();
            let r = ok(
                &mut e,
                "estimate.fit",
                json!({ "data": data, "families": [family] }),
            );
            let t = &r["candidates"][0]["tests"];
            ad += u32::from(t["anderson_darling"]["verdict"] == "rejected");
            ks += u32::from(t["kolmogorov_smirnov"]["verdict"] == "rejected");
        }
        for (test, k) in [("A-D", ad), ("K-S", ks)] {
            let share = f64::from(k) / f64::from(samples);
            // 5% of 400 is 20, with a standard deviation of 4.4; the Weibull's K-S point is the
            // infinite-sample one, so it rejects somewhat less.
            assert!((0.015..=0.09).contains(&share), "{family} {test}: {share}");
        }
    }
}

/// Each percentile has an interval between two order statistics: with 40 runs the median's
/// 95% interval is [X(14), X(27)] (from the binomial with n = 40 and p = 1/2), and the 95th
/// percentile has none, as 40 runs are too few to bound it from above at 95%.
#[test]
fn percentiles_have_intervals_between_order_statistics() {
    let mut e = short_mm1();
    ok(&mut e, "run", json!({ "replications": 40 }));
    let r = ok(
        &mut e,
        "results.distribution",
        json!({ "element": "server", "metric": "mean_wait", "percentiles": [50, 95] }),
    );
    let i = &r["percentile_intervals"]["50"];
    let (lo, hi) = (
        i[0].as_f64().unwrap_or(f64::NAN),
        i[1].as_f64().unwrap_or(f64::NAN),
    );
    let median = r["percentiles"]["50"].as_f64().unwrap_or(f64::NAN);
    assert!(lo <= median && median <= hi, "{r}");
    assert_eq!(
        stochcraft_stats::spread::order_statistic_interval(40, 0.5, 0.95).map(|(r, s, _)| (r, s)),
        Some((14, 27))
    );
    assert_eq!(r["percentile_intervals"]["95"], Value::Null, "{r}");
}

/// The bank example's file holds two scenarios: five cashiers, and six, which inherits the rest.
#[test]
fn a_files_scenarios_are_listed_and_another_one_reopens() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/models/bank.bpmn");
    let path = path.to_string_lossy().into_owned();
    let cashiers = |m: &stochcraft_model::Model| {
        stochcraft_engine::wire::model(m)["elements"]
            .as_array()
            .and_then(|es| es.iter().find(|e| e["id"] == "cashiers"))
            .map(|e| e["capacity"].clone())
            .unwrap_or_default()
    };
    let mut e = Engine::new();
    // A new model has no file, so no scenarios, and none to reopen.
    assert_eq!(
        ok(&mut e, "file.scenarios", json!({})),
        json!({ "open": null, "scenarios": [] })
    );
    assert_eq!(
        err(&mut e, "file.reopen", json!({ "scenario": "scenario" })),
        ErrorCode::InvalidParams
    );

    ok(&mut e, "file.open", json!({ "path": path }));
    assert_eq!(
        ok(&mut e, "file.scenarios", json!({})),
        json!({
            "open": "scenario",
            "scenarios": [
                { "id": "scenario", "name": "Five cashiers", "description": null, "inherits": null, "open": true },
                { "id": "six-cashiers", "name": "Six cashiers", "description": null, "inherits": "scenario", "open": false },
            ],
        })
    );
    assert_eq!(cashiers(e.model()), json!(5));
    assert!(e.inherited_model().is_none());

    // A scenario the file does not have, and unsaved changes, are refused.
    assert_eq!(
        err(
            &mut e,
            "file.reopen",
            json!({ "scenario": "seven-cashiers" })
        ),
        ErrorCode::InvalidParams
    );
    ok(&mut e, "experiment.set", json!({ "replications": 3 }));
    assert_eq!(
        err(&mut e, "file.reopen", json!({ "scenario": "six-cashiers" })),
        ErrorCode::Conflict
    );
    assert_eq!(e.model().experiment.replications, 3);

    let opened = ok(
        &mut e,
        "file.reopen",
        json!({ "scenario": "six-cashiers", "discard_changes": true }),
    );
    assert_eq!(opened["scenario"], "six-cashiers");
    assert_eq!(opened["path"], json!(path));
    assert_eq!(e.path(), Some(path.as_str()));
    assert!(!e.is_dirty());
    assert_eq!(e.model().experiment.replications, 10);
    assert_eq!(cashiers(e.model()), json!(6));
    // The values it changes are measured against the scenario it inherits from.
    assert_eq!(e.inherited_model().map(cashiers), Some(json!(5)));
    let listed = ok(&mut e, "file.scenarios", json!({}));
    assert_eq!(listed["open"], "six-cashiers");
    assert_eq!(listed["scenarios"][1]["open"], true);
    // A new document: no undo history, and a journal that starts from this scenario.
    assert_eq!(ok(&mut e, "history", json!({}))["undo"], json!([]));
    assert_eq!(e.journal_start().scenario.as_deref(), Some("six-cashiers"));

    // And back to the first.
    ok(&mut e, "file.reopen", json!({ "scenario": "scenario" }));
    assert_eq!(cashiers(e.model()), json!(5));
}
