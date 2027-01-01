//! The golden models give the pinned results on this target (native, or wasm32-wasip1 under
//! `cargo xtask golden`).

use serde_json::{Value, json};
use stochcraft_engine::Engine;
use stochcraft_testkit::{GOLDEN, REPLICATIONS, digest, digests, pinned};

const HEADER: &str = "\
# Digests of the golden models' results (stochcraft-testkit), identical on every target.
# Rewrite with STOCHCRAFT_BLESS=1 cargo test -p stochcraft-testkit when a change is meant to
# alter results, and say why in the commit.
";

#[test]
fn golden_models_give_the_pinned_results() {
    let got = digests().unwrap_or_else(|e| format!("error: {e}\n"));
    if std::env::var("STOCHCRAFT_BLESS").is_ok_and(|v| v == "1")
        && cfg!(not(target_family = "wasm"))
    {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/golden/results.txt"
        );
        if let Err(e) = std::fs::write(path, format!("{HEADER}{got}")) {
            eprintln!("cannot write {path}: {e}");
        }
        return;
    }
    assert_eq!(
        got,
        pinned(),
        "results changed on {}. If that is intended, rewrite the digests (STOCHCRAFT_BLESS=1, natively)",
        std::env::consts::ARCH
    );
}

#[test]
fn runs_are_repeatable_within_a_target() {
    assert_eq!(digests(), digests());
}

/// With the experiment's sampling set to `fast`, the golden models that draw from the
/// distributions it changes give exactly the digests pinned before draws by inversion became the
/// default (main at a0218de3), through the engine as the app runs them: the setting reaches
/// every stream a run derives. `time_empty`, a result added since, is left out of the digest: the
/// values pinned then are unchanged.
#[test]
fn fast_sampling_gives_the_results_of_earlier_versions() -> Result<(), String> {
    for (name, before) in [
        (
            "distributions.bpmn",
            "0baa04902ced7f39528f2edb2b412cf6bbc8d7a4e875a5b76e071a6cc163a746",
        ),
        (
            "repair-shop.bpmn",
            "deb4ab648a58804f7f8dc37a4b1af1dece459fe34e7ec5cfb1d8d280c4186998",
        ),
    ] {
        let g = GOLDEN
            .iter()
            .find(|g| g.name == name)
            .ok_or_else(|| format!("{name} is not a golden model"))?;
        let mut engine = Engine::new();
        engine
            .open_bytes_with(g.name, g.bytes, None, &mut |_: &str| Err("no files".into()))
            .map_err(|e| format!("{name}: {e}"))?;
        engine
            .execute("experiment.set", json!({ "sampling": "fast" }))
            .map_err(|e| format!("{name}: {e}"))?;
        let mut results = engine
            .execute("run", json!({ "replications": REPLICATIONS }))
            .map_err(|e| format!("{name}: {e}"))?;
        if let Some(elements) = results.get_mut("elements").and_then(Value::as_array_mut) {
            for e in elements {
                if let Some(m) = e.get_mut("metrics").and_then(Value::as_object_mut) {
                    m.remove("time_empty");
                }
            }
        }
        assert_eq!(digest(&results), before, "{name} under fast sampling");
    }
    Ok(())
}
