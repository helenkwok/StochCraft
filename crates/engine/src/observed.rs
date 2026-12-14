//! Observed data: a run's results checked against real measurements (black-box validation).
//!
//! An experiment carries [`Observation`]s ([`stochcraft_model::Experiment::observed`]), each
//! naming a result the run reports (a block's or pool's metric, by the names the results use)
//! and either an observed value or a bound. The rules are
//! [`stochcraft_stats::observed::judge`]'s, with the simulated intervals at the run's confidence
//! level (the observed value's own half-width is that of its 95% interval): an observed value
//! differs when the interval of (simulated mean − observed) excludes 0 and otherwise detects no
//! difference (not agreement), or, with a tolerance, agrees when that interval is wholly inside
//! it; a bound passes or fails only when the whole simulated interval does, and is otherwise
//! inconclusive.
//!
//! The results carry the checks as `observed` (left out when there are none): an array with one
//! entry for each observation, those that differ or fail first, then those inconclusive or with
//! no difference detected, then those that agree or pass, each group in the order kept. An entry has the `element` (id) and its `name`, the `metric`, the `check` (`value`,
//! `at_most` or `at_least`), the `observed` value and its own `half_width` (`null` when not
//! given) or the `bound`, the `simulated` result (`mean`, `half_width` at the run's level, `n`;
//! `null` when the run has no such result), for an observed value the `difference` (simulated
//! minus observed) with its `difference_half_width`, and the `verdict`: `agrees`, `differs`, `passes`,
//! `fails`, `no_difference_detected` (an observed value with no tolerance whose difference
//! interval holds 0: not agreement), `inconclusive` (no interval yet, a bound the interval
//! straddles, or a difference interval neither inside nor outside the tolerance) or `no_result`
//! (the run reports no such result: the block is gone, or does not report that metric).
//! An observed value from a known number of independent data sets (`sets`) is checked by
//! Welch's interval (Law, *Simulation Modeling and Analysis*, 5th ed., section 5.6.2;
//! [`stochcraft_stats::observed::judge_welch`]), with the simulated side at the run's confidence
//! level; without it, by the root of the sum of the squared half-widths. Each check says which:
//! `method` is `welch` (with its `df`) or `combined_half_widths`.
//! An observed value may carry a `tolerance`: with it the check is `agrees` when the whole
//! interval of the difference is inside it, `differs` when wholly outside, else `inconclusive`.

use serde_json::{Value, json};
use stochcraft_blocks::{ExperimentSummary, Metric};
use stochcraft_model::{ElementId, Model, Observation, Observed};
use stochcraft_stats::observed::{Check, judge_welch};

use crate::wire::ObservationSpec;
use crate::{CommandError, ErrorCode};

/// What `o` is checked against, for [`judge`].
fn check_of(o: &Observation) -> Check {
    match o.target {
        Observed::Value {
            value,
            half_width,
            tolerance,
            ..
        } => Check::Value {
            value,
            half_width,
            tolerance,
        },
        Observed::AtMost(bound) => Check::AtMost(bound),
        Observed::AtLeast(bound) => Check::AtLeast(bound),
    }
}

/// How an observation is named in the results' `check`.
fn kind_name(o: &Observation) -> &'static str {
    match o.target {
        Observed::Value { .. } => "value",
        Observed::AtMost(_) => "at_most",
        Observed::AtLeast(_) => "at_least",
    }
}

/// The check of one observation against the run's results.
fn one(model: &Model, summary: &ExperimentSummary, o: &Observation, level: f64) -> Value {
    let found = summary.elements.iter().find(|e| e.id == o.element);
    let simulated = Metric::from_name(&o.metric)
        .and_then(|m| found.and_then(|e| e.metric(m)))
        .copied();
    let name = found.map_or_else(|| model.display_name(&o.element), |e| e.name.clone());
    let mut v = json!({
        "element": o.element.as_str(),
        "name": name,
        "metric": o.metric,
        "check": kind_name(o),
        "simulated": simulated.map(|s| json!({
            "mean": s.mean,
            "half_width": s.half_width,
            "n": s.n,
        })),
    });
    match o.target {
        Observed::Value {
            value,
            half_width,
            tolerance,
            sets,
        } => {
            v["observed"] =
                json!({ "value": value, "half_width": half_width, "tolerance": tolerance });
            if let Some(m) = sets {
                v["observed"]["sets"] = json!(m);
            }
        }
        Observed::AtMost(bound) | Observed::AtLeast(bound) => v["bound"] = json!(bound),
    }
    let Some(s) = simulated else {
        v["verdict"] = json!("no_result");
        return v;
    };
    let sets = match o.target {
        Observed::Value { sets, .. } => sets.map(u64::from),
        _ => None,
    };
    let (verdict, df) = judge_welch(check_of(o), s.mean, s.half_width, s.n, level, sets);
    v["verdict"] = json!(verdict.outcome.name());
    if matches!(o.target, Observed::Value { .. }) {
        v["difference"] = json!(verdict.difference);
        v["difference_half_width"] = json!(verdict.half_width);
        v["method"] = json!(if df.is_some() {
            "welch"
        } else {
            "combined_half_widths"
        });
        if let Some(df) = df {
            v["df"] = json!(df);
        }
    }
    v
}

/// The checks of every observation of `model`'s experiment against `summary`: see the module's
/// description. `None` when the experiment has no observed data.
pub fn check(model: &Model, summary: &ExperimentSummary) -> Option<Value> {
    let list = &model.experiment.observed;
    if list.is_empty() {
        return None;
    }
    let level = model.experiment.confidence;
    let checks: Vec<Value> = list.iter().map(|o| one(model, summary, o, level)).collect();
    // Those that differ or fail first, then those not decided or with no difference detected
    // (and results the run lacks), then those that agree or pass; each group as kept.
    let rank = |c: &Value| match c["verdict"].as_str() {
        Some("differs" | "fails") => 0,
        Some("agrees" | "passes") => 2,
        _ => 1,
    };
    let mut checks = checks;
    checks.sort_by_key(rank);
    Some(Value::Array(checks))
}

/// The observation a command's `spec` gives, checked against `model`: the block or pool exists,
/// the metric has a name the results use, and the numbers are finite (a half-width not below 0,
/// a tolerance above 0).
pub fn from_spec(model: &Model, spec: ObservationSpec) -> Result<Observation, CommandError> {
    let bad = |what: String| CommandError::new(ErrorCode::InvalidParams, what);
    let id = ElementId::unchecked(spec.element());
    if model.element(&id).is_none() && !model.resources.iter().any(|r| r.id == id) {
        return Err(CommandError::new(
            ErrorCode::NotFound,
            format!("no element or pool with id `{id}`"),
        ));
    }
    if Metric::from_name(spec.metric()).is_none() {
        return Err(bad(format!(
            "no metric named `{}`: use a name the results use, such as `mean_wait`",
            spec.metric()
        )));
    }
    check_numbers(&spec).map_err(bad)?;
    Ok(spec.into())
}

/// The numbers of `spec` checked: finite, a half-width not below 0, a tolerance above 0, and a
/// count of data sets of 2 or more that comes with a half-width. Used by [`from_spec`] and by
/// `model.set`, so an observation one path refuses cannot reach the model by the other.
pub fn check_numbers(spec: &ObservationSpec) -> Result<(), String> {
    let number = |name: &str, v: f64| {
        if v.is_finite() {
            Ok(())
        } else {
            Err(format!("`{name}` must be a number, not {v}"))
        }
    };
    match spec {
        ObservationSpec::Value {
            value,
            half_width,
            tolerance,
            sets,
            ..
        } => {
            number("value", *value)?;
            if let Some(m) = sets {
                if *m < 2 {
                    return Err(format!("`sets` must be 2 or more, not {m}"));
                }
                if half_width.is_none() {
                    return Err(
                        "`sets` needs `half_width`: the count says how many data sets it comes from"
                            .to_owned(),
                    );
                }
            }
            if let Some(t) = tolerance
                && !(t.is_finite() && *t > 0.0)
            {
                return Err(format!("`tolerance` must be above 0, not {t}"));
            }
            if let Some(h) = half_width
                && !(h.is_finite() && *h >= 0.0)
            {
                return Err(format!("`half_width` must be 0 or more, not {h}"));
            }
        }
        ObservationSpec::AtMost { bound, .. } | ObservationSpec::AtLeast { bound, .. } => {
            number("bound", *bound)?;
        }
    }
    Ok(())
}
