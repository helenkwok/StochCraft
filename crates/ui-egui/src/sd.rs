//! System dynamics models in the window (ROADMAP M4.2): a fourth kind of document beside process
//! models, Monte Carlo models and the empty start page. An XMILE file (opened with File ▸ Open, a
//! drop, or an agent's `file.open` and `sd.open`) is held by the engine as its own document, with
//! an empty process model beside it, so the window shows these screens and none of a process
//! model's views.
//!
//! It shows three tabs. **Model** reads the model as `sd.get` describes it: its settings, the
//! checks' warnings, and a table of its variables (kind, equation, units, a stock's flows).
//! **Diagram** (`sd_canvas.rs`) draws the model's layout and edits it. The tabs read the model
//! again whenever the engine's revision changes, so a change by commands (an agent through the
//! MCP server, the command line) shows too. Save, Save As and the guards on closing work as for a
//! process model, through the engine, which writes the model as XMILE. **Results** runs the model
//! (`sd.run`) and answers first, in words: where each stock ends up, with, for a model that has a
//! random function, the median and the 5th to 95th percentiles it ends between. Under it, a chart
//! for each variable picked (stocks first, then flows, then auxiliaries) over time: the value
//! itself for one run, or the median with the band from the 5th to the 95th percentile and the
//! mean dashed for runs in replications; or the same values as a table, with a CSV export of the
//! variables shown. Results are marked out of date once the model is changed after the run.
//!
//! A run is made a few replications a frame, as a Monte Carlo run is (`stochcraft_engine::sd::SdJob`,
//! stepped by `App::sd_poll` for about the Monte Carlo frame budget): the page shows "n of N runs
//! finished" with a Cancel (or Esc) that drops the partial run, and the results replace the last
//! when the last replication is in. Changing the model while it runs (an agent's `sd.*` command)
//! cancels the run, as does opening another model; its results would be of a model that is no
//! longer the open one. One replication is not interrupted, so a model run once, or one whose
//! single replication is very long, is made in one step; the window has no size limit of its own
//! beyond the engine's.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::rc::Rc;

use egui::{Align2, Color32, FontId, Rect, Stroke, pos2, vec2};
use serde_json::{Value, json};
use stochcraft_engine::round::{magnitude, round_to};
use stochcraft_engine::sd::SdJob;

use crate::chart_palette::series_color;
use crate::charts::nice_step;
use crate::editor::section;
use crate::i18n::{t, tf, tn};
use crate::montecarlo::FRAME_BUDGET;
use crate::results::{fixed, grouped, round_sig};
use crate::{App, Running, commands, theme};

/// The most replications the Runs field takes (the engine's own limit).
const MOST_RUNS: f64 = 100_000.0;

/// The height of a table row, and the width of its columns.
const ROW_HEIGHT: f32 = 20.0;
const COLUMN_WIDTH: f32 = 140.0;

/// The plots drawn so far, by variable name.
type Plots = HashMap<String, Option<Rc<Plot>>>;

/// What the system dynamics screens keep between frames.
pub(crate) struct Sd {
    /// `sd.get`'s description of the model, with the engine's revision it was read at.
    info: Option<(u64, Rc<Value>)>,
    /// `sd.run`'s results on show.
    results: Option<Rc<Value>>,
    /// The series of the results on show that have been drawn, parsed from their JSON once for
    /// the run and not again on every repaint (`None`: the variable has none to draw). Emptied
    /// whenever the results change.
    plots: Rc<RefCell<Plots>>,
    /// The runs and the seed of the next run, for a model with a random function.
    runs: f64,
    seed: f64,
    /// The run in progress, made a few replications a frame by `sd_poll`.
    job: Option<SdJob>,
    /// The first frame of the run has been painted, so the next may step it: Run pressed in a
    /// frame is drawn as "Running…" before a long replication holds the page up.
    painted: bool,
    /// The variables shown, by name; `None` until the user picks (then the stocks).
    chosen: Option<BTreeSet<String>>,
    /// The Results tab shows the table in place of the charts.
    table: bool,
    /// What is typed in the Model tab's stop condition and not committed yet, with the engine's
    /// revision it was typed at (a change by commands in between drops it).
    stop_draft: Option<(u64, String)>,
    /// Why the stop condition typed was refused, shown under the field.
    stop_refused: Option<String>,
}

impl Default for Sd {
    fn default() -> Self {
        Self {
            info: None,
            results: None,
            plots: Rc::default(),
            runs: 100.0,
            seed: 1.0,
            job: None,
            painted: false,
            chosen: None,
            table: false,
            stop_draft: None,
            stop_refused: None,
        }
    }
}

/// A stop condition as the Model tab writes it, `u10 > 1000`, from `sd.get`'s `stop_when`; empty
/// for none.
fn stop_text(w: &Value) -> String {
    let Some(name) = w["variable"].as_str() else {
        return String::new();
    };
    match (w["above"].as_f64(), w["below"].as_f64()) {
        (Some(v), _) => format!("{name} > {v}"),
        (None, Some(v)) => format!("{name} < {v}"),
        (None, None) => String::new(),
    }
}

/// `sd.specs.set`'s `stop_when` for what is typed: `null` for nothing, or the variable, `>` or
/// `<`, and a number. `None` if it is not of that form. The operator is the last `>` or `<`, since
/// a variable's name may hold one and the number cannot.
fn stop_param(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.is_empty() {
        return Some(Value::Null);
    }
    let at = text.rfind(['>', '<'])?;
    let above = text.get(at..)?.starts_with('>');
    let variable = text.get(..at)?.trim();
    let value: f64 = text.get(at + 1..)?.trim().parse().ok()?;
    if variable.is_empty() || !value.is_finite() {
        return None;
    }
    let side = if above { "above" } else { "below" };
    let mut o = json!({ "variable": variable });
    o[side] = json!(value);
    Some(o)
}

/// The decimal places for the times in a sentence about where a run ended: six significant
/// figures of the largest, and more where two different times would otherwise read the same (a
/// crossing just before the step the run stopped at, late in a long run).
fn time_places(times: &[f64]) -> i32 {
    let times: Vec<f64> = times.iter().copied().filter(|v| v.is_finite()).collect();
    let largest = times.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let mut places = if largest > 0.0 {
        (5 - magnitude(largest)).clamp(0, 12)
    } else {
        0
    };
    let alike = |places: i32| {
        times.iter().any(|&a| {
            times
                .iter()
                .any(|&b| a != b && round_to(a, places) == round_to(b, places))
        })
    };
    while places < 12 && alike(places) {
        places += 1;
    }
    places
}

/// A time in that sentence, at up to `places` decimals, without the trailing zeros.
fn time_text(v: f64, places: i32) -> String {
    if !v.is_finite() {
        return "–".to_owned();
    }
    let mut p = places;
    while p > 0 && round_to(v, p - 1) == round_to(v, places) {
        p -= 1;
    }
    fixed(v, p)
}

/// Why the run ended before its stop time, in a sentence (or two), from `sd.run`'s `stopped`.
fn stopped_text(results: &Value) -> Vec<String> {
    let s = &results["stopped"];
    let unit = results["time_unit"].as_str().unwrap_or("");
    let time = |key: &str| s[key].as_f64().unwrap_or(f64::NAN);
    let places = time_places(&[time("time"), time("crossing"), time("failed_at")]);
    let at = |key: &str| with_unit(time_text(time(key), places), unit);
    let mut out = Vec::new();
    match s["reason"].as_str() {
        Some("condition") => {
            let w = &results["stop_when"];
            let value = w["above"].as_f64().or_else(|| w["below"].as_f64());
            // No crossing when the condition already held at the start, with no step before.
            let crossed = s["crossing"].is_number();
            match (w["variable"].as_str(), value) {
                (Some(name), Some(v)) if crossed => out.push(tf(
                    "Stopped at t = {time} when {variable} passed {value} (it crossed at t = {crossing}, between the last two steps).",
                    &[
                        ("time", &at("time")),
                        ("variable", name),
                        ("value", &value_text(v)),
                        ("crossing", &at("crossing")),
                    ],
                )),
                _ => out.push(tf(
                    "Stopped at t = {time}, when the stop condition held.",
                    &[("time", &at("time"))],
                )),
            }
        }
        Some("not_finite") => {
            let names: Vec<&str> = s["variables"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            out.push(tf(
                "Stopped at t = {time}, the last step where every stock and flow was a finite number: {variables} became infinite or not a number at t = {at}.",
                &[
                    ("time", &at("time")),
                    ("variables", &names.join(", ")),
                    ("at", &at("failed_at")),
                ],
            ));
        }
        _ => return out,
    }
    let runs = s["runs"].as_u64().unwrap_or(1);
    if runs > 1 {
        out.push(tf(
            "Runs that ended early: {n} of {total}. This is the first of them.",
            &[
                ("n", &grouped(runs as f64)),
                (
                    "total",
                    &grouped(results["replications"].as_f64().unwrap_or(0.0)),
                ),
            ],
        ));
    }
    out
}

/// A variable over time as the chart draws it.
struct Plot {
    times: Vec<f64>,
    /// The line: the median across runs, or the value itself for one run.
    line: Vec<f64>,
    /// The mean across runs (the same as `line` for one run).
    mean: Vec<f64>,
    /// The 5th and 95th percentiles across runs, for a model run in replications.
    band: Option<(Vec<f64>, Vec<f64>)>,
}

/// A column of numbers from results JSON; a value that is not a number (the engine writes `null`
/// for one that is not finite) is NaN, so the columns stay aligned with the times.
fn column(v: &Value) -> Vec<f64> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|x| x.as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// Variable `name` of `results` as it is plotted.
fn plot_of(results: &Value, name: &str) -> Option<Plot> {
    let var = results["variables"]
        .as_array()?
        .iter()
        .find(|v| v["name"] == name)?;
    let times = column(&results["times"]);
    let mean = column(&var["mean"]);
    let many = results["replications"].as_u64().unwrap_or(1) > 1;
    let (line, band) = if many {
        (
            column(&var["median"]),
            Some((column(&var["p5"]), column(&var["p95"]))),
        )
    } else {
        (mean.clone(), None)
    };
    let n = times.len();
    let aligned = mean.len() == n
        && line.len() == n
        && band
            .as_ref()
            .is_none_or(|(lo, hi)| lo.len() == n && hi.len() == n);
    (n > 0 && aligned).then_some(Plot {
        times,
        line,
        mean,
        band,
    })
}

/// A value for a sentence, a tick or a cell: four significant figures, in the user's region.
fn value_text(v: f64) -> String {
    if v.is_finite() {
        grouped(round_sig(v, 4))
    } else {
        "–".to_owned()
    }
}

/// A number with its unit after it, when it has one.
fn with_unit(text: String, unit: &str) -> String {
    if unit.is_empty() {
        text
    } else {
        format!("{text} {unit}")
    }
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "stock" => 0,
        "flow" => 1,
        _ => 2,
    }
}

pub(crate) fn kind_label(kind: &str) -> &'static str {
    match kind {
        "stock" => t("Stock"),
        "flow" => t("Flow"),
        _ => t("Auxiliary"),
    }
}

/// The variables of `results` with their kinds: stocks first, then flows, then auxiliaries, each
/// in the order of the file.
fn ordered(results: &Value) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = results["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            (
                x["name"].as_str().unwrap_or("").to_owned(),
                x["kind"].as_str().unwrap_or("aux").to_owned(),
            )
        })
        .collect();
    v.sort_by_key(|(_, kind)| kind_rank(kind));
    v
}

/// The variables to show: the user's pick, or the stocks (or, in a model without any, the first
/// few variables).
fn shown_names(chosen: Option<&BTreeSet<String>>, results: &Value) -> BTreeSet<String> {
    if let Some(c) = chosen {
        return c.clone();
    }
    let all = ordered(results);
    let stocks: BTreeSet<String> = all
        .iter()
        .filter(|(_, kind)| kind == "stock")
        .map(|(name, _)| name.clone())
        .collect();
    if stocks.is_empty() {
        all.into_iter().take(6).map(|(name, _)| name).collect()
    } else {
        stocks
    }
}

/// The last number of a column of results JSON.
fn last(v: &Value) -> Option<f64> {
    v.as_array()?.last()?.as_f64()
}

/// Where each stock ends up, in words: its value at the stop time, and for a model run in
/// replications its median there with the 5th and 95th percentiles of the runs' values.
fn findings(results: &Value) -> Vec<String> {
    let many = results["replications"].as_u64().unwrap_or(1) > 1;
    results["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["kind"] == "stock")
        .filter_map(|v| {
            let name = v["name"].as_str()?;
            let unit = v["units"].as_str().unwrap_or("");
            let shown = |x: f64| with_unit(value_text(x), unit);
            Some(if many {
                tf(
                    "{name} ends near {median} (median); its 5th to 95th percentiles at the end are {low} and {high}.",
                    &[
                        ("name", name),
                        ("median", &shown(last(&v["median"])?)),
                        ("low", &shown(last(&v["p5"])?)),
                        ("high", &shown(last(&v["p95"])?)),
                    ],
                )
            } else {
                tf(
                    "{name} ends at {value}.",
                    &[("name", name), ("value", &shown(last(&v["mean"])?))],
                )
            })
        })
        .collect()
}

/// The indices of `values` (the line drawn) to draw in a plot `most` points wide: all of them
/// when they fit, else the lowest and the highest of each of about `most / 2` stretches of
/// samples, in time order, with the first and the last. A narrow peak (one sample of a `PULSE`)
/// is therefore kept, as thinning to every few samples would lose it. Samples that are not finite
/// are not picked as an extreme; [`segments`] still breaks the path where one was skipped. The
/// band and the mean of replicated runs are drawn at the same indices, so they stay aligned with
/// the line.
fn picks(values: &[f64], most: usize) -> Vec<usize> {
    let n = values.len();
    let most = most.max(2);
    if n <= most {
        return (0..n).collect();
    }
    let buckets = (most / 2).max(1);
    let mut v = vec![0];
    for b in 0..buckets {
        // In u64: `(b + 1) * n` can pass usize::MAX on a 32-bit target (the web).
        let bound = |k: usize| (k as u64 * n as u64 / buckets as u64) as usize;
        let (start, end) = (bound(b), bound(b + 1));
        let (mut lo, mut hi): (Option<usize>, Option<usize>) = (None, None);
        for (k, x) in values.iter().enumerate().take(end).skip(start) {
            if !x.is_finite() {
                continue;
            }
            if lo.is_none_or(|j| *x < values[j]) {
                lo = Some(k);
            }
            if hi.is_none_or(|j| *x > values[j]) {
                hi = Some(k);
            }
        }
        if let (Some(a), Some(z)) = (lo, hi) {
            v.push(a.min(z));
            v.push(a.max(z));
        }
    }
    v.push(n - 1);
    v.dedup();
    v
}

/// The parts of a line to draw as paths of their own: the picked indices `at`, in runs that are
/// joined. A sample is defined when it is finite in every one of `columns` (the times and the
/// values drawn); a run ends at a pick that is not defined, and also where picks skipped a sample
/// that is not defined (the line must not bridge a gap that thinning hid). Picks that are not
/// defined are in no run. A run of one point is kept, to be drawn as a dot.
fn segments(at: &[usize], columns: &[&[f64]]) -> Vec<Vec<usize>> {
    let defined = |k: usize| {
        columns
            .iter()
            .all(|c| c.get(k).is_some_and(|v| v.is_finite()))
    };
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut previous: Option<usize> = None;
    for &i in at {
        if !defined(i) {
            if !current.is_empty() {
                runs.push(std::mem::take(&mut current));
            }
            previous = None;
            continue;
        }
        if let Some(p) = previous
            && !current.is_empty()
            && !((p + 1)..i).all(defined)
        {
            runs.push(std::mem::take(&mut current));
        }
        current.push(i);
        previous = Some(i);
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

/// A number field for a whole number from `range`, named `label` for screen readers.
fn count_field(
    ui: &mut egui::Ui,
    numbers: &craft_ui::localized::LocaleNumbers,
    salt: &str,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
) {
    let r = ui.add(
        craft_ui::localized::NumberField::new(value, numbers)
            .id_salt(salt)
            .decimals(0..=0)
            .range(range)
            .desired_width(90.0),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
}

/// One variable's chart: the line (the median for runs in replications) with the band from the
/// 5th to the 95th percentile and the mean dashed, scaled to its own values, with gridlines and
/// a tooltip at the time nearest the pointer. It is labelled for screen readers.
fn draw_chart(
    ui: &mut egui::Ui,
    plot: &Plot,
    name: &str,
    label: &str,
    colour: Color32,
    time_unit: &str,
    width: f32,
) {
    let p = theme::palette(ui.ctx());
    let axis_w = 60.0;
    let axis_h = 18.0;
    let height = 150.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, height + axis_h), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label));
    let area = Rect::from_min_max(
        pos2(rect.left() + axis_w, rect.top() + 4.0),
        pos2(rect.right() - 8.0, rect.bottom() - axis_h),
    );
    if area.width() < 20.0 {
        return;
    }
    // The values' range, from the zero baseline when they start near it.
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let band_values = plot
        .band
        .iter()
        .flat_map(|(low, high)| low.iter().chain(high.iter()));
    for v in plot.line.iter().chain(plot.mean.iter()).chain(band_values) {
        if v.is_finite() {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
    }
    let finite_times: Vec<f64> = plot
        .times
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect();
    let (Some(first), Some(end)) = (finite_times.first().copied(), finite_times.last().copied())
    else {
        return;
    };
    if !(lo.is_finite() && hi.is_finite()) {
        return;
    }
    if (0.0..0.5 * hi).contains(&lo) {
        lo = 0.0;
    }
    if hi <= lo {
        hi = lo + lo.abs().max(1.0) * 0.1;
    }
    let step = nice_step(hi - lo, 4.0);
    let y_lo = (lo / step).floor() * step;
    let mut y_hi = (hi / step).ceil() * step;
    if y_hi <= y_lo {
        y_hi = y_lo + step;
    }
    let t_end = if end > first { end } else { first + 1.0 };
    let x_step = nice_step(t_end - first, 4.0);
    let x = |v: f64| {
        area.left() + (((v - first) / (t_end - first)).clamp(0.0, 1.0) as f32) * area.width()
    };
    let y = |v: f64| {
        area.bottom() - (((v - y_lo) / (y_hi - y_lo)).clamp(0.0, 1.0) as f32) * area.height()
    };
    let painter = ui.painter_at(rect.expand(2.0));

    // A recessive grid with its values.
    let grid = Stroke::new(1.0, p.border);
    for k in 0..=20_i32 {
        let v = y_lo + f64::from(k) * step;
        if v > y_hi + step * 0.01 {
            break;
        }
        painter.line_segment([pos2(area.left(), y(v)), pos2(area.right(), y(v))], grid);
        painter.text(
            pos2(area.left() - 6.0, y(v)),
            Align2::RIGHT_CENTER,
            value_text(v),
            FontId::proportional(11.0),
            p.text_weak,
        );
    }
    let first_tick = (first / x_step).ceil() * x_step;
    for k in 0..=20_i32 {
        let v = first_tick + f64::from(k) * x_step;
        if v > t_end + x_step * 0.01 {
            break;
        }
        painter.text(
            pos2(x(v), area.bottom() + 3.0),
            Align2::CENTER_TOP,
            value_text(v),
            FontId::proportional(11.0),
            p.text_weak,
        );
    }
    if !time_unit.is_empty() {
        painter.text(
            pos2(area.right(), area.bottom() + 3.0),
            Align2::RIGHT_TOP,
            time_unit,
            FontId::proportional(11.0),
            p.text_weak,
        );
    }

    // The line decides which samples are drawn (its peaks), for the band and the mean too.
    let at = picks(&plot.line, area.width() as usize);
    // The band, as quads between the times drawn, where both ends and every sample between
    // them are defined (a value the model leaves undefined breaks it).
    if let Some((low, high)) = &plot.band {
        let shade = colour.linear_multiply(0.22);
        for run in segments(
            &at,
            &[plot.times.as_slice(), low.as_slice(), high.as_slice()],
        ) {
            for pair in run.windows(2) {
                let (i, j) = (pair[0], pair[1]);
                let points = vec![
                    pos2(x(plot.times[i]), y(high[i])),
                    pos2(x(plot.times[j]), y(high[j])),
                    pos2(x(plot.times[j]), y(low[j])),
                    pos2(x(plot.times[i]), y(low[i])),
                ];
                painter.add(egui::Shape::convex_polygon(points, shade, Stroke::NONE));
            }
        }
    }
    // Each stretch of defined values is a path of its own, so a value the model leaves undefined
    // (a division by zero at one time) shows as a gap and not as a line across it.
    let paths = |values: &[f64]| -> Vec<Vec<egui::Pos2>> {
        segments(&at, &[plot.times.as_slice(), values])
            .into_iter()
            .map(|run| {
                run.into_iter()
                    .map(|i| pos2(x(plot.times[i]), y(values[i])))
                    .collect()
            })
            .collect()
    };
    let mean = Stroke::new(1.5, p.text);
    let line = Stroke::new(2.0, colour);
    if plot.band.is_some() {
        for run in paths(&plot.mean) {
            if run.len() > 1 {
                painter.extend(egui::Shape::dashed_line(&run, mean, 6.0, 4.0));
            } else if let Some(&point) = run.first() {
                painter.circle_filled(point, 1.5, mean.color);
            }
        }
    }
    for run in paths(&plot.line) {
        if run.len() > 1 {
            painter.add(egui::Shape::line(run, line));
        } else if let Some(&point) = run.first() {
            painter.circle_filled(point, 2.0, line.color);
        }
    }

    // A crosshair at the time nearest the pointer, with the numbers there.
    let Some(pointer) = response
        .hover_pos()
        .filter(|pt| area.x_range().contains(pt.x))
    else {
        return;
    };
    let wanted = first + f64::from((pointer.x - area.left()) / area.width()) * (t_end - first);
    let i = plot
        .times
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .min_by(|a, b| (a.1 - wanted).abs().total_cmp(&(b.1 - wanted).abs()))
        .map_or(0, |(i, _)| i);
    let cx = x(plot.times[i]);
    painter.line_segment(
        [pos2(cx, area.top()), pos2(cx, area.bottom())],
        Stroke::new(1.0, p.text_weak),
    );
    if plot.line[i].is_finite() {
        painter.circle(
            pos2(cx, y(plot.line[i])),
            4.0,
            colour,
            Stroke::new(2.0, p.raised),
        );
    }
    let time = value_text(plot.times[i]);
    let tip = match &plot.band {
        Some((low, high)) => tf(
            "{name} at {time}: median {median}, mean {mean}, 5th to 95th percentiles {low} and {high}",
            &[
                ("name", name),
                ("time", &time),
                ("median", &value_text(plot.line[i])),
                ("mean", &value_text(plot.mean[i])),
                ("low", &value_text(low[i])),
                ("high", &value_text(high[i])),
            ],
        ),
        None => tf(
            "{name} at {time}: {value}",
            &[
                ("name", name),
                ("time", &time),
                ("value", &value_text(plot.line[i])),
            ],
        ),
    };
    egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        egui::Id::unique("sd-chart-tip"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        ui.label(tip);
    });
}

/// The columns of the table of `names`: the times, then for each variable its value, or for runs
/// in replications its mean, median and 5th and 95th percentiles. Each is a header and the
/// results' array of numbers.
fn table_columns<'a>(
    results: &'a Value,
    names: &BTreeSet<String>,
    time_unit: &str,
) -> Vec<(String, &'a Value)> {
    let many = results["replications"].as_u64().unwrap_or(1) > 1;
    let time = if time_unit.is_empty() {
        t("Time").to_owned()
    } else {
        tf("Time ({unit})", &[("unit", time_unit)])
    };
    let mut columns = vec![(time, &results["times"])];
    for (name, _) in ordered(results) {
        if !names.contains(&name) {
            continue;
        }
        let Some(var) = results["variables"]
            .as_array()
            .and_then(|vs| vs.iter().find(|v| v["name"] == name.as_str()))
        else {
            continue;
        };
        if many {
            let n = name.as_str();
            columns.push((tf("{name} mean", &[("name", n)]), &var["mean"]));
            columns.push((tf("{name} median", &[("name", n)]), &var["median"]));
            columns.push((tf("{name} 5th percentile", &[("name", n)]), &var["p5"]));
            columns.push((tf("{name} 95th percentile", &[("name", n)]), &var["p95"]));
        } else {
            columns.push((name.clone(), &var["mean"]));
        }
    }
    columns
}

/// The table: a row for each saved time, scrolling on its own and drawing only the rows in view.
fn draw_table(ui: &mut egui::Ui, columns: &[(String, &Value)]) {
    let rows = columns
        .first()
        .and_then(|(_, times)| times.as_array())
        .map_or(0, Vec::len);
    egui::ScrollArea::horizontal()
        .id_salt("sd/table-x")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (header, _) in columns {
                    ui.add_sized(
                        [COLUMN_WIDTH, ROW_HEIGHT],
                        egui::Label::new(theme::strong(header.clone())).truncate(),
                    )
                    .on_hover_text(header.clone());
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("sd/table-y")
                .max_height(380.0)
                .auto_shrink([false, true])
                .show_rows(ui, ROW_HEIGHT, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for (_, values) in columns {
                                let text = values
                                    .get(row)
                                    .and_then(Value::as_f64)
                                    .map_or_else(|| "–".to_owned(), |v| grouped(round_sig(v, 6)));
                                ui.add_sized([COLUMN_WIDTH, ROW_HEIGHT], egui::Label::new(text));
                            }
                        });
                    }
                });
        });
}

impl App {
    /// The document is a system dynamics model.
    pub(crate) fn is_sd(&self) -> bool {
        self.engine.has_system_dynamics()
    }

    /// The document is a system dynamics model (an XMILE file), which the window shows, runs and
    /// saves as XMILE, and edits on its diagram.
    pub fn is_system_dynamics(&self) -> bool {
        self.is_sd()
    }

    /// The results of the last run of the system dynamics model, as `sd.run` gives them.
    pub fn sd_results(&self) -> Option<&Value> {
        self.sd.results.as_deref()
    }

    /// What the chart of variable `name` draws: each saved time and the value plotted there (the
    /// median across runs for a model run in replications, the value itself for one run). `None`
    /// before a run, or for a name the model does not have.
    pub fn sd_plotted(&self, name: &str) -> Option<Vec<(f64, f64)>> {
        let plot = plot_of(self.sd.results.as_deref()?, name)?;
        Some(plot.times.into_iter().zip(plot.line).collect())
    }

    /// The band the chart of variable `name` shades: each saved time with the 5th and 95th
    /// percentiles there. `None` for a model run once, which has no spread, and before a run.
    pub fn sd_plotted_band(&self, name: &str) -> Option<Vec<(f64, f64)>> {
        let plot = plot_of(self.sd.results.as_deref()?, name)?;
        let (low, high) = plot.band?;
        Some(low.into_iter().zip(high).collect())
    }

    /// Whether a run is being made.
    pub(crate) fn sd_running(&self) -> bool {
        self.sd.job.is_some()
    }

    /// Whether the model was changed after the run whose results are on show: the Results tab
    /// marks them out of date (what `sd.get` gives as `results_stale`).
    pub(crate) fn sd_results_stale(&self) -> bool {
        self.sd.results.is_some() && self.engine.system_dynamics_results_stale()
    }

    /// `sd.get`'s description of the model, read again only when the engine's revision changed.
    pub(crate) fn sd_info(&mut self) -> Rc<Value> {
        let revision = self.engine.revision();
        if let Some((read_at, info)) = &self.sd.info
            && *read_at == revision
        {
            return Rc::clone(info);
        }
        let info = Rc::new(
            self.engine
                .execute("sd.get", json!({}))
                .unwrap_or(Value::Null),
        );
        self.sd.info = Some((revision, Rc::clone(&info)));
        info
    }

    /// Model ▸ Run on a system dynamics model: starts the run, made a few replications a frame
    /// by [`App::sd_poll`], with the Runs and Seed fields' values for a model with a random
    /// function. The first frame only paints it as running.
    pub(crate) fn sd_run(&mut self) {
        if self.running.is_some() {
            return;
        }
        let info = self.sd_info();
        let random = info["random"].as_bool().unwrap_or(false);
        let params = if random {
            let runs = self.sd.runs.round().clamp(1.0, MOST_RUNS);
            json!({ "replications": runs as u64, "seed": self.sd.seed.round().max(0.0) as u64 })
        } else {
            json!({})
        };
        match self.engine.sd_start(params) {
            Ok(job) => {
                let (done, total) = job.progress();
                self.sd.job = Some(job);
                self.sd.painted = false;
                self.show_results = true;
                self.running = Some(Running {
                    done,
                    partial: 0.0,
                    total,
                    on_workers: false,
                });
                self.info(t("Running…"));
            }
            Err(e) => self.report_error(e.message),
        }
    }

    /// Makes replications for about a frame's time; true while the run goes on. A run stops,
    /// with its partial results dropped, when the model it runs is changed.
    pub(crate) fn sd_poll(&mut self) -> bool {
        let Some(job) = self.sd.job.as_mut() else {
            return false;
        };
        if job.revision() != self.engine.revision() {
            self.sd_cancel();
            return false;
        }
        // The frame that shows the run's start is painted before the first replication, which
        // may take long, is made.
        if !self.sd.painted {
            self.sd.painted = true;
            return true;
        }
        let start = web_time::Instant::now();
        let outcome = loop {
            let step = job.step(1);
            if !matches!(step, Ok(false)) || start.elapsed() >= FRAME_BUDGET {
                break step;
            }
        };
        let (done, total) = job.progress();
        match outcome {
            Ok(false) => {
                if let Some(r) = &mut self.running {
                    r.done = done;
                    r.total = total;
                }
                true
            }
            Ok(true) => {
                let results = self.sd.job.take().map(|job| self.engine.sd_results(job));
                self.running = None;
                match results {
                    Some(Ok(results)) => self.sd_ran(results),
                    Some(Err(e)) => self.report_error(e.message),
                    None => {}
                }
                false
            }
            Err(e) => {
                self.sd.job = None;
                self.running = None;
                self.report_error(e.message);
                false
            }
        }
    }

    /// Drops the run in progress, and what it has made.
    pub(crate) fn sd_cancel(&mut self) {
        if self.sd.job.take().is_some() {
            self.running = None;
            self.info(t("Run cancelled"));
        }
    }

    /// Puts `results` on show in place of the last: their series are parsed afresh when drawn.
    fn sd_show(&mut self, results: Value) {
        self.sd.results = Some(Rc::new(results));
        self.sd.plots.borrow_mut().clear();
    }

    /// An agent's `sd.run` ran: its results are the ones on show.
    pub(crate) fn sd_ran(&mut self, results: Value) {
        let n = results["replications"].as_u64().unwrap_or(1);
        self.sd_show(results);
        self.info(tn(n, "Finished {n} run", "Finished {n} runs"));
    }

    /// The table on show as CSV (the variables picked, as `stochcraft-cli run --format csv`
    /// writes them), for the Export table button, and whether it is of a run the model has changed
    /// since: the table then carries the label of a prior run on every row (see
    /// [`stochcraft_engine::wire::label_prior_run`]).
    pub(crate) fn sd_table_csv(&self) -> Option<(String, bool)> {
        let mut results = Value::clone(self.sd.results.as_deref()?);
        let names = shown_names(self.sd.chosen.as_ref(), &results);
        if let Some(vars) = results["variables"].as_array_mut() {
            vars.retain(|v| v["name"].as_str().is_some_and(|n| names.contains(n)));
        }
        let text = stochcraft_engine::sd::results_csv(&results);
        // Labelled while a run is on its way too: they stay the last run's until `sd_show` puts
        // the new results on show.
        let stale = self.sd_results_stale();
        Some(if stale {
            (
                stochcraft_engine::wire::label_prior_run(&text, &results),
                true,
            )
        } else {
            (text, false)
        })
    }

    /// The left rail of a system dynamics model: its name, and its variables with their kinds.
    pub(crate) fn sd_outline(&mut self, ui: &mut egui::Ui, p: &theme::Palette) {
        let info = self.sd_info();
        let name = self.sd_name(&info);
        if ui
            .add(
                egui::Button::selectable(!self.show_results, theme::strong(&name).size(17.0))
                    .frame_when_inactive(false),
            )
            .on_hover_text(t("The model: its settings and variables"))
            .clicked()
        {
            if self.sd_canvas.on {
                self.sd_flush_drafts();
            }
            self.show_results = false;
            self.sd_canvas.on = false;
        }
        ui.label(theme::weak(ui, t("System dynamics model")));
        ui.add_space(12.0);
        ui.label(theme::strong(t("Variables")).size(12.0).color(p.text_weak));
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt("sd/outline")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for v in info["variables"].as_array().into_iter().flatten() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(v["name"].as_str().unwrap_or(""));
                        ui.label(theme::weak(
                            ui,
                            kind_label(v["kind"].as_str().unwrap_or("")),
                        ));
                    });
                }
            });
    }

    /// The model's name: from the file, else the file's name.
    fn sd_name(&self, info: &Value) -> String {
        info["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .map_or_else(|| self.document_name(), str::to_owned)
    }

    /// The Model tab of a system dynamics model: its settings, problems and variables (edited on
    /// the Diagram tab).
    pub(crate) fn sd_model_view(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui.ctx());
        let info = self.sd_info();
        let name = self.sd_name(&info);
        let mut stop_commit = None;
        egui::ScrollArea::vertical()
            .id_salt("sd/model")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(900.0));
                ui.heading(t("System dynamics model"));
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(theme::weak(
                        ui,
                        t("You can change this model on the Diagram tab, or with commands, from an agent through the MCP server or from the command line."),
                    ))
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.label(theme::strong(&name).size(17.0));
                let unit = info["time_unit"].as_str().unwrap_or("");
                let method = match info["method"].as_str() {
                    Some("rk4") => "RK4",
                    Some("euler") => "Euler",
                    Some(other) => other,
                    None => "",
                };
                let number =
                    |key: &str| with_unit(value_text(info[key].as_f64().unwrap_or(f64::NAN)), unit);
                ui.add(
                    egui::Label::new(tf(
                        "From {start} to {stop}, in steps of {dt}, by the {method} method.",
                        &[
                            ("start", &number("start")),
                            ("stop", &number("stop")),
                            ("dt", &number("dt")),
                            ("method", method),
                        ],
                    ))
                    .wrap(),
                );
                stop_commit = self.sd_stop_field(ui, &stop_text(&info["stop_when"]));

                section(ui, t("Problems"));
                let warnings: Vec<&str> = info["diagnostics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d["message"].as_str())
                    .map(|m| m.strip_prefix("warning: ").unwrap_or(m))
                    .collect();
                if warnings.is_empty() {
                    ui.label(theme::weak(ui, t("None found. The model is ready to run.")));
                }
                for w in warnings {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::strong(t("Warning")).color(p.warning));
                        ui.label(w);
                    });
                }
                let notes: Vec<&str> = info["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                if !notes.is_empty() {
                    section(ui, t("Notes from the file"));
                    for n in notes {
                        ui.add(egui::Label::new(theme::weak(ui, n)).wrap());
                    }
                }

                section(ui, t("Variables"));
                // A grid sizes a column from what its cells took, so a wrapping label left to
                // itself takes the narrowest width and breaks an equation into a letter column;
                // the equations get a fixed share of the width instead.
                let equation_width = (ui.available_width() * 0.4).clamp(220.0, 560.0);
                crate::decide::grid(ui, "sd/variables", 5, |ui| {
                    for header in [
                        t("Name"),
                        t("Kind"),
                        t("Equation"),
                        t("Unit"),
                        t("Inflows and outflows"),
                    ] {
                        ui.label(theme::strong(header));
                    }
                    ui.end_row();
                    for v in info["variables"].as_array().into_iter().flatten() {
                        let kind = v["kind"].as_str().unwrap_or("");
                        ui.label(v["name"].as_str().unwrap_or(""));
                        ui.label(kind_label(kind));
                        let equation = v["equation"].as_str().unwrap_or("");
                        let equation = if kind == "stock" {
                            tf("starts at {value}", &[("value", equation)])
                        } else if equation.is_empty() {
                            "–".to_owned()
                        } else {
                            equation.to_owned()
                        };
                        ui.scope(|ui| {
                            ui.set_min_width(equation_width);
                            ui.set_max_width(equation_width);
                            ui.add(egui::Label::new(equation).wrap());
                        });
                        ui.label(v["units"].as_str().unwrap_or(""));
                        let names = |key: &str| -> String {
                            v[key]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let mut flows = Vec::new();
                        if kind == "stock" {
                            let (into, out) = (names("inflows"), names("outflows"));
                            if !into.is_empty() {
                                flows.push(tf("In: {flows}", &[("flows", &into)]));
                            }
                            if !out.is_empty() {
                                flows.push(tf("Out: {flows}", &[("flows", &out)]));
                            }
                        }
                        ui.label(flows.join("\n"));
                        ui.end_row();
                    }
                });
            });
        if let Some(text) = stop_commit {
            self.sd_set_stop(&text);
        }
    }

    /// The stop condition's field on the Model tab: a variable, `>` or `<`, and a number, or
    /// nothing. Enter or leaving the field commits it (what it gives back); Escape gives it up.
    fn sd_stop_field(&mut self, ui: &mut egui::Ui, current: &str) -> Option<String> {
        let p = theme::palette(ui.ctx());
        let revision = self.engine.revision();
        let label = t("Stop when");
        section(ui, label);
        ui.add(
            egui::Label::new(theme::weak(
                ui,
                t("The run ends at the first step where the condition holds, such as u10 > 1000 (a variable, > or <, and a number), and the results say when it crossed. Leave it empty to run to the stop time."),
            ))
            .wrap(),
        );
        // A draft (and its refusal) typed against another revision of the model, as after an
        // undo, is given up: the field shows the model's condition again.
        if self
            .sd
            .stop_draft
            .as_ref()
            .is_some_and(|(r, _)| *r != revision)
        {
            self.sd.stop_draft = None;
            self.sd.stop_refused = None;
        }
        let mut text = match &self.sd.stop_draft {
            Some((_, s)) => s.clone(),
            None => current.to_owned(),
        };
        let r = ui.add(
            egui::TextEdit::singleline(&mut text)
                .id_salt("sd-stop-when")
                .hint_text("u10 > 1000")
                .desired_width(320.0),
        );
        crate::form::field_outline(ui, &r);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        let mut out = None;
        // Escape can take the focus away before the field is drawn, so it shows as the focus
        // lost: either way it gives the draft up rather than committing it.
        if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.sd.stop_draft = None;
            self.sd.stop_refused = None;
            r.surrender_focus();
        } else if r.lost_focus() {
            if text.trim() != current {
                out = Some(text.trim().to_owned());
            }
            self.sd.stop_draft = None;
        } else if r.changed() {
            self.sd.stop_refused = None;
            self.sd.stop_draft = Some((revision, text));
        }
        if let Some(message) = &self.sd.stop_refused {
            ui.add(egui::Label::new(egui::RichText::new(message).color(p.error)).wrap());
        }
        out
    }

    /// Sets the stop condition to what was typed (nothing takes it away); a refusal keeps the
    /// text in the field and says why under it.
    fn sd_set_stop(&mut self, text: &str) {
        let Some(param) = stop_param(text) else {
            self.sd.stop_refused = Some(
                t("Write the condition as a variable, > or <, and a number, such as u10 > 1000.")
                    .to_owned(),
            );
            self.sd.stop_draft = Some((self.engine.revision(), text.to_owned()));
            return;
        };
        match self
            .engine
            .execute("sd.specs.set", json!({ "stop_when": param }))
        {
            Ok(_) => {
                self.sd.stop_refused = None;
                self.sd.stop_draft = None;
                self.info(t("Changed the stop condition"));
            }
            Err(e) => {
                self.sd.stop_refused = Some(e.message);
                self.sd.stop_draft = Some((self.engine.revision(), text.to_owned()));
            }
        }
    }

    /// Commits the stop condition being typed, as leaving its field does, for a tab clicked
    /// while the field has the focus: the Model tab is then not drawn again to see the focus go.
    /// Whether the view may change: not when the condition typed is refused, so the refusal
    /// shows under the field. A draft refused before, whose refusal is already on show, is kept
    /// for when the tab comes back and does not hold the view.
    pub(crate) fn sd_flush_stop(&mut self) -> bool {
        let Some((revision, text)) = self.sd.stop_draft.clone() else {
            return true;
        };
        if revision != self.engine.revision() || self.sd.stop_refused.is_some() {
            return true;
        }
        let current = stop_text(&self.sd_info()["stop_when"]);
        if text.trim() == current {
            self.sd.stop_draft = None;
            return true;
        }
        self.sd_set_stop(text.trim());
        self.sd.stop_refused.is_none()
    }

    /// The Results tab of a system dynamics model: Run, where each stock ends up in words, then
    /// the charts or the table of the variables picked.
    pub(crate) fn sd_results_view(&mut self, ui: &mut egui::Ui) {
        // A run in progress shows its progress, not the results it will replace.
        if let Some(r) = &self.running {
            let (done, partial, total) = (r.done, r.partial, r.total);
            let size = vec2(ui.available_width().min(640.0), ui.available_height());
            ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
                self.running_view(ui, done, partial, total);
            });
            return;
        }
        let info = self.sd_info();
        let random = info["random"].as_bool().unwrap_or(false);
        let results = self.sd.results.clone();
        let plots = Rc::clone(&self.sd.plots);
        // Not while a run is on its way, which will replace them.
        let stale = self.sd_results_stale();
        let mut runs = self.sd.runs;
        let mut seed = self.sd.seed;
        let mut table = self.sd.table;
        let mut pick: Option<BTreeSet<String>> = None;
        let (mut run, mut export) = (false, false);
        let key = self.shortcut(commands::RUN, ui.ctx()).unwrap_or_default();
        let numbers = &self.numbers;
        let file_system = self.platform.file_system;
        let chosen = self.sd.chosen.clone();
        egui::ScrollArea::vertical()
            .id_salt("sd/results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(900.0));
                ui.horizontal(|ui| {
                    ui.heading(t("Results"));
                    if table && results.is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if file_system {
                                t("Export table (CSV)")
                            } else {
                                t("Download table (CSV)")
                            };
                            export = ui.add(theme::secondary(ui, label)).clicked();
                        });
                    }
                });
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(theme::weak(
                        ui,
                        if random {
                            t("This model has a random function, so every run differs: make several to see how far they spread.")
                        } else {
                            t("This model has no random function, so one run gives its answer.")
                        },
                    ))
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if random {
                        ui.label(t("Runs"));
                        count_field(ui, numbers, "sd/runs", t("Runs"), &mut runs, 1.0..=MOST_RUNS);
                        ui.label(t("Seed"));
                        count_field(ui, numbers, "sd/seed", t("Seed"), &mut seed, 0.0..=9_007_199_254_740_991.0);
                    }
                    let label = if results.is_some() { t("Run again") } else { t("Run") };
                    run = ui.add(theme::primary(ui, label)).clicked();
                    ui.label(theme::weak(ui, key));
                });
                let Some(results) = &results else {
                    ui.add_space(16.0);
                    ui.heading(t("No results yet"));
                    return;
                };
                ui.add_space(8.0);
                if stale {
                    run |= self.out_of_date_line(ui);
                    ui.add_space(6.0);
                }
                let n = results["replications"].as_u64().unwrap_or(1);
                ui.label(theme::weak(
                    ui,
                    if n > 1 {
                        tf(
                            "Runs: {n} · seed {seed}",
                            &[("n", &grouped(n as f64)), ("seed", &results["seed"].to_string())],
                        )
                    } else {
                        t("One run").to_owned()
                    },
                ));
                ui.add_space(6.0);
                for sentence in stopped_text(results) {
                    ui.add(egui::Label::new(theme::strong(sentence)).wrap());
                    ui.add_space(2.0);
                }
                for sentence in findings(results) {
                    ui.add(egui::Label::new(sentence).wrap());
                    ui.add_space(2.0);
                }
                for w in results["warnings"].as_array().into_iter().flatten() {
                    if let Some(w) = w.as_str() {
                        ui.add(egui::Label::new(theme::weak(ui, w)).wrap());
                    }
                }

                // Which variables, and charts or a table.
                ui.add_space(10.0);
                ui.label(theme::strong(t("Show on the chart")));
                let mut shown = shown_names(chosen.as_ref(), results);
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    for (name, _) in ordered(results) {
                        let mut on = shown.contains(&name);
                        if ui.checkbox(&mut on, name.clone()).changed() {
                            if on {
                                shown.insert(name);
                            } else {
                                shown.remove(&name);
                            }
                            changed = true;
                        }
                    }
                });
                if changed {
                    pick = Some(shown.clone());
                }
                ui.horizontal(|ui| {
                    if ui.selectable_label(!table, t("Chart")).clicked() {
                        table = false;
                    }
                    if ui.selectable_label(table, t("Table")).clicked() {
                        table = true;
                    }
                });
                ui.add_space(6.0);
                let time_unit = results["time_unit"].as_str().unwrap_or("");
                if table {
                    draw_table(ui, &table_columns(results, &shown, time_unit));
                    return;
                }
                if n > 1 {
                    ui.add(
                        egui::Label::new(theme::weak(
                            ui,
                            t("Solid line: median. Dashed line: mean. Shaded band: 5th to 95th percentile, at each saved time."),
                        ))
                        .wrap(),
                    );
                    ui.add_space(6.0);
                }
                if shown.is_empty() {
                    ui.label(theme::weak(ui, t("Pick a variable to see it over time.")));
                }
                let width = ui.available_width();
                for (i, (name, kind)) in ordered(results).into_iter().enumerate() {
                    if !shown.contains(&name) {
                        continue;
                    }
                    // Parsed from the results' JSON once for the run, not on every repaint.
                    let plot = plots
                        .borrow_mut()
                        .entry(name.clone())
                        .or_insert_with(|| plot_of(results, &name).map(Rc::new))
                        .clone();
                    let Some(plot) = plot else {
                        continue;
                    };
                    let units = results["variables"]
                        .as_array()
                        .and_then(|vs| vs.iter().find(|v| v["name"] == name.as_str()))
                        .and_then(|v| v["units"].as_str())
                        .unwrap_or("");
                    ui.horizontal(|ui| {
                        ui.label(theme::strong(&name).size(13.0));
                        ui.label(theme::weak(ui, kind_label(&kind)));
                        if !units.is_empty() {
                            ui.label(theme::weak(ui, units));
                        }
                    });
                    let label = tf("{name} over time", &[("name", &name)]);
                    draw_chart(ui, &plot, &name, &label, series_color(ui.ctx(), i), time_unit, width);
                    ui.add_space(10.0);
                }
            });
        self.sd.runs = runs;
        self.sd.seed = seed;
        self.sd.table = table;
        if pick.is_some() {
            self.sd.chosen = pick;
        }
        if run {
            self.run();
        }
        if export {
            self.export_csv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{picks, segments};

    const NAN: f64 = f64::NAN;

    #[test]
    fn a_line_is_one_path_when_every_value_is_defined() {
        let times = [0.0, 1.0, 2.0, 3.0];
        let values = [5.0, 6.0, 7.0, 8.0];
        let at: Vec<usize> = (0..4).collect();
        assert_eq!(segments(&at, &[&times, &values]), vec![vec![0, 1, 2, 3]]);
        assert!(segments(&[], &[&times, &values]).is_empty());
    }

    #[test]
    fn an_undefined_value_breaks_the_line() {
        // 1 / (TIME - 1) at TIME 1 is undefined: the engine writes null there.
        let times = [0.0, 1.0, 2.0, 3.0, 4.0];
        let values = [-1.0, NAN, 1.0, 0.5, 0.33];
        let at: Vec<usize> = (0..5).collect();
        assert_eq!(
            segments(&at, &[&times, &values]),
            vec![vec![0], vec![2, 3, 4]]
        );
        // A gap at the start or the end, and a time that is not defined either.
        let values = [NAN, 1.0, 2.0, 3.0, NAN];
        assert_eq!(segments(&at, &[&times, &values]), vec![vec![1, 2, 3]]);
        let times = [0.0, NAN, 2.0, 3.0, 4.0];
        let values = [1.0; 5];
        assert_eq!(
            segments(&at, &[&times, &values]),
            vec![vec![0], vec![2, 3, 4]]
        );
        // Nothing defined: nothing to draw.
        assert!(segments(&at, &[&[NAN; 5], &[NAN; 5]]).is_empty());
    }

    #[test]
    fn thinning_does_not_bridge_a_gap_it_skipped() {
        // Every other sample is drawn; the undefined one at 3 falls between picks 2 and 4.
        let times = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let values = [1.0, 1.0, 1.0, NAN, 1.0, 1.0, 1.0];
        let at = [0, 2, 4, 6];
        assert_eq!(
            segments(&at, &[&times, &values]),
            vec![vec![0, 2], vec![4, 6]]
        );
        // With no gap in what was skipped, the picks stay joined.
        let values = [1.0; 7];
        assert_eq!(segments(&at, &[&times, &values]), vec![vec![0, 2, 4, 6]]);
    }

    #[test]
    fn several_columns_must_all_be_defined() {
        // The band's ends: either end undefined breaks it.
        let times = [0.0, 1.0, 2.0, 3.0];
        let low = [0.0, 0.0, NAN, 0.0];
        let high = [1.0, 1.0, 1.0, 1.0];
        let at: Vec<usize> = (0..4).collect();
        assert_eq!(
            segments(&at, &[&times, &low, &high]),
            vec![vec![0, 1], vec![3]]
        );
    }

    #[test]
    fn picks_keep_the_first_and_the_last() {
        assert_eq!(picks(&[1.0; 5], 10), vec![0, 1, 2, 3, 4]);
        let values: Vec<f64> = (0..1000).map(f64::from).collect();
        let p = picks(&values, 100);
        assert_eq!(p.first(), Some(&0));
        assert_eq!(p.last(), Some(&999));
        assert!(p.len() <= 102);
        assert!(p.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_one_sample_spike_survives_thinning() {
        let mut values = vec![0.0; 1001];
        values[500] = 100.0;
        let p = picks(&values, 400);
        assert!(p.contains(&500), "the spike was thinned away: {p:?}");
        assert_eq!(p.first(), Some(&0));
        assert_eq!(p.last(), Some(&1000));
        assert!(p.len() <= 402);
        assert!(p.windows(2).all(|w| w[0] < w[1]));
        // A dip is kept as well.
        let mut values = vec![5.0; 1001];
        values[731] = -3.0;
        assert!(picks(&values, 400).contains(&731));
    }

    #[test]
    fn an_undefined_sample_still_breaks_a_thinned_line() {
        let times: Vec<f64> = (0..1001).map(f64::from).collect();
        let mut values = vec![1.0; 1001];
        values[500] = NAN;
        let at = picks(&values, 100);
        assert!(!at.contains(&500));
        let runs = segments(&at, &[&times, &values]);
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!(runs.iter().flatten().all(|&i| i != 500));
    }

    #[test]
    fn the_stop_condition_is_read_from_the_last_comparison() {
        use super::stop_param;
        use serde_json::json;
        assert_eq!(
            stop_param("u10 > 1000"),
            Some(json!({ "variable": "u10", "above": 1000.0 }))
        );
        assert_eq!(
            stop_param(" level<2.5 "),
            Some(json!({ "variable": "level", "below": 2.5 }))
        );
        // A name may hold a comparison; the number cannot.
        assert_eq!(
            stop_param("A<B > 3"),
            Some(json!({ "variable": "A<B", "above": 3.0 }))
        );
        assert_eq!(stop_param(""), Some(serde_json::Value::Null));
        for refused in ["u10 >= 5", "u10 > ", "> 5", "u10 5", "u10 > inf", "u10 > x"] {
            assert_eq!(stop_param(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_condition_that_held_at_the_start_has_no_crossing_to_tell() {
        use super::stopped_text;
        use serde_json::json;
        let at_start = json!({
            "stopped": { "reason": "condition", "time": 0.0, "crossing": null, "runs": 1 },
            "stop_when": { "variable": "u", "below": 30.0 },
            "time_unit": "",
        });
        let text = stopped_text(&at_start).join(" ");
        assert!(text.contains("when the stop condition held"), "{text}");
        assert!(!text.contains("crossed"), "{text}");
        let crossed = json!({
            "stopped": { "reason": "condition", "time": 2.0, "crossing": 1.5, "runs": 1 },
            "stop_when": { "variable": "u", "above": 30.0 },
            "time_unit": "",
        });
        let text = stopped_text(&crossed).join(" ");
        assert!(text.contains("crossed at t = 1.5"), "{text}");
        assert!(text.contains("Stopped at t = 2 when"), "{text}");
    }

    #[test]
    fn a_crossing_just_before_the_stop_reads_as_a_different_time() {
        use super::stopped_text;
        use serde_json::json;
        // Six significant figures would write both as 1000.00.
        let late = json!({
            "stopped": { "reason": "condition", "time": 1000.001, "crossing": 1000.0005, "runs": 1 },
            "stop_when": { "variable": "a", "above": 1000.0005 },
            "time_unit": "",
        });
        let text = stopped_text(&late).join(" ");
        assert!(text.contains("Stopped at t = 1000.001 when"), "{text}");
        assert!(text.contains("crossed at t = 1000.0005,"), "{text}");
    }
}
