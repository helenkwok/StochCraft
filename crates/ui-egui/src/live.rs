//! Watching a run (M3.5): one replication of the experiment, stepped at a chosen speed, with each
//! block's state drawn on the canvas as it runs (entities waiting, units busy, how many came and
//! went) and the selected block's queue over time in the inspector. Play, pause, step one event,
//! or pause at a time. It is replication 1 of the experiment: the same events, and at its end the
//! same statistics, as replication 1 of Run.
//!
//! Watching only reads the model. Changing anything a run depends on stops it; moving shapes
//! does not.

use std::collections::BTreeMap;
use std::sync::Arc;

use std::time::Duration;

use egui::{Align2, Color32, FontId, Galley, Pos2, Rect, Stroke, Vec2};
use stochcraft_engine::{Live, LiveState, RunError};
use stochcraft_model::{ElementKind, Model};

use crate::chart_palette::series_color;
use crate::i18n::{t, tf};
use crate::results::{grouped, round_sig};
use crate::{App, theme};

/// How often, in real time, the Dashboard's utilisation of the run so far is worked out again
/// while the run plays. It comes from the run's report up to now, which sorts every time in
/// system at the sinks: once a frame would slow a long run down for no visible gain.
const USES_EVERY: Duration = Duration::from_millis(250);

/// Simulated time units per second of real time to choose from.
const SPEEDS: [f64; 16] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0,
    10_000.0,
];
/// The most samples the queue-over-time charts keep; past it every other one is dropped.
const MAX_SAMPLES: usize = 4_000;
/// The real time a frame may spend running events (#76). Watching runs on the page's own thread,
/// so a frame that ran every event up to its target could freeze the page: a jump far ahead on a
/// busy model, a high speed, or a loop at one time (up to the stuck-time limit's 10 million
/// events). Half of a 60-per-second frame is left for drawing; what doesn't fit carries on in
/// the next frame, with the same events in the same order.
const FRAME_BUDGET: Duration = Duration::from_millis(8);
/// Events run between looks at the clock: about 0.2 to 0.5 ms on the desktop.
const CHUNK_EVENTS: u64 = 1_000;

/// Runs `run` towards `until` for at most about `budget` of real time (at least one chunk of
/// events); returns whether it got there.
fn advance_for(run: &mut Live<'static>, until: f64, budget: Duration) -> Result<bool, RunError> {
    let start = web_time::Instant::now();
    loop {
        if run.advance_toward(until, CHUNK_EVENTS)? {
            return Ok(true);
        }
        if start.elapsed() >= budget {
            return Ok(false);
        }
    }
}

/// A run being watched.
pub(crate) struct Watching {
    run: Live<'static>,
    pub(crate) playing: bool,
    /// Simulated time units per second.
    speed: f64,
    /// Run as fast as the frame's budget allows, whatever the speed says.
    fast: bool,
    /// The model as it was when watching started.
    model: Model,
    /// Over time: each element's entities waiting and units busy (or entities inside).
    trace: Vec<(f64, Vec<(f64, f64)>)>,
    /// The state now, by element id.
    states: BTreeMap<String, LiveState>,
    /// Text typed into the "Pause at" field.
    pause_text: String,
    /// The field's text wasn't a time when Pause at was last pressed; cleared by typing.
    pause_invalid: bool,
    /// A time to pause at: the run plays on, at its speed, until the clock gets there.
    pause_at: Option<f64>,
    /// A time a step is going to, over as many frames as it takes, and whether to say so when
    /// it gets to the end.
    heading: Option<(f64, bool)>,
    /// How each resource has spent its time so far, for the Dashboard, and the simulated and
    /// real time it was worked out at ([`USES_EVERY`]).
    uses: Vec<LiveUse>,
    uses_for: Option<f64>,
    uses_at: Option<web_time::Instant>,
}

/// How one resource has spent its time in the run so far, as shares of its time: the same
/// states, in the same order, as the Dashboard's bars after a run, and its busy share.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveUse {
    pub name: String,
    /// Processing, setting up, blocked, starved, failed and off shift.
    pub shares: [f64; 6],
    pub busy: f64,
}

/// The counts the status bar shows while a run is watched. Counts are since the warm-up ended
/// (since the start while it lasts), as the blocks' badges say them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Counts {
    pub now: f64,
    pub end: f64,
    /// Items the sources have created.
    pub entered: f64,
    /// Items that have left through the sinks.
    pub left: f64,
    /// Items lost on the way (turned away by a full buffer, or given up waiting).
    pub lost: f64,
    /// Items in the stations now: waiting or being served at a task, inside a delay or on a
    /// conveyor.
    pub inside: f64,
    /// The time measured so far: since the warm-up ended, or since the start while it lasts.
    pub measured: f64,
}

/// What a block's badge says while a run is watched, by the kind of block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shows {
    /// A source: the items it has created.
    Created,
    /// A sink: the items that have left through it.
    Done,
    /// A task with a waiting room: the items waiting, and the units busy.
    Queue,
    /// A delay or a conveyor: the items inside.
    Inside,
}

/// What a block's badge shows, if it has one while a run is watched.
pub(crate) fn shows(kind: &ElementKind) -> Option<Shows> {
    match kind {
        ElementKind::Source { .. } => Some(Shows::Created),
        ElementKind::Sink { .. } => Some(Shows::Done),
        ElementKind::Server { .. } | ElementKind::SharedTask { .. } => Some(Shows::Queue),
        ElementKind::Delay { .. } | ElementKind::Conveyor { .. } => Some(Shows::Inside),
        _ => None,
    }
}

/// The state a badge is coloured by, so a glance finds where items pile up: amber where items
/// wait, the accent where a block is working, neutral where it is idle or only counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Idle,
    Active,
    Waiting,
}

/// A count as a badge says it: whole, grouped.
fn count(v: f64) -> String {
    grouped(v.round())
}

/// The tone of a task's waiting room, and of its units.
fn queue_tones(s: &LiveState) -> (Tone, Tone) {
    let waiting = if s.waiting.round() >= 1.0 {
        Tone::Waiting
    } else {
        Tone::Idle
    };
    let busy = if s.busy.round() >= 1.0 {
        Tone::Active
    } else {
        Tone::Idle
    };
    (waiting, busy)
}

/// One badge's text and tone for a block in the 3D view, where a block has a single badge: a
/// task's waiting room and units together ("2 waiting · 1 busy"), amber while anything waits.
pub(crate) fn live_tag(shows: Shows, s: &LiveState) -> (String, Tone) {
    match shows {
        Shows::Created => (
            tf("{n} created", &[("n", &count(s.entered as f64))]),
            Tone::Idle,
        ),
        Shows::Done => (tf("{n} done", &[("n", &count(s.left as f64))]), Tone::Idle),
        Shows::Queue => {
            let (waiting, busy) = queue_tones(s);
            let text = format!(
                "{} · {}",
                tf("{n} waiting", &[("n", &count(s.waiting))]),
                tf("{busy} busy", &[("busy", &count(s.busy))]),
            );
            let tone = if waiting == Tone::Waiting {
                Tone::Waiting
            } else {
                busy
            };
            (text, tone)
        }
        Shows::Inside => (
            tf("{n} inside", &[("n", &count(s.busy))]),
            if s.busy.round() >= 1.0 {
                Tone::Active
            } else {
                Tone::Idle
            },
        ),
    }
}

/// A badge's fill, text and outline colours for `tone`. The text is whichever of the theme's
/// text and surface colours stands out most from the fill, so it reads on the amber and accent
/// fills: at least 4.5:1 (WCAG 1.4.3) in every built-in theme, light and dark, and as well as
/// the theme's own colours allow in a custom one.
pub(crate) fn tone_colours(tone: Tone, p: &theme::Palette) -> (Color32, Color32, Color32) {
    let fill = match tone {
        Tone::Idle => p.raised,
        Tone::Active => p.accent,
        Tone::Waiting => p.warning,
    };
    let ink = [p.text, p.on_accent, p.canvas, p.raised]
        .into_iter()
        .max_by(|a, b| theme::contrast(*a, fill).total_cmp(&theme::contrast(*b, fill)))
        .unwrap_or(p.text);
    let edge = match tone {
        Tone::Idle => p.control_border,
        Tone::Active | Tone::Waiting => fill,
    };
    (fill, ink, edge)
}

/// A badge laid out, to be placed (and checked against the others) before it is painted.
pub(crate) struct Pill {
    galley: Arc<Galley>,
    tone: Tone,
}

impl Pill {
    pub(crate) fn new(
        painter: &egui::Painter,
        text: String,
        font: FontId,
        tone: Tone,
        p: &theme::Palette,
    ) -> Self {
        let (_, ink, _) = tone_colours(tone, p);
        Self {
            galley: painter.layout_no_wrap(text, font, ink),
            tone,
        }
    }

    /// The badge's size, with its padding.
    pub(crate) fn size(&self) -> Vec2 {
        self.galley.size() + Vec2::new(10.0, 4.0)
    }

    /// Paints the badge in `rect` (of [`Pill::size`]): a filled, outlined lozenge behind its text.
    pub(crate) fn paint(self, painter: &egui::Painter, rect: Rect, p: &theme::Palette) {
        let (fill, ink, edge) = tone_colours(self.tone, p);
        let round = rect.height() / 2.0;
        painter.rect_filled(rect, round, fill);
        painter.rect_stroke(
            rect,
            round,
            Stroke::new(1.0, edge),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.min + Vec2::new(5.0, 2.0), self.galley, ink);
    }
}

/// Paints a badge with `text` at `at`, placed by `anchor`.
fn paint_pill(
    painter: &egui::Painter,
    text: String,
    font: &FontId,
    at: Pos2,
    anchor: Align2,
    tone: Tone,
    p: &theme::Palette,
) {
    let pill = Pill::new(painter, text, font.clone(), tone, p);
    let rect = anchor.anchor_size(at, pill.size());
    pill.paint(painter, rect, p);
}

/// How each resource has spent its time in the run so far, from its statistics up to now: the
/// elements and pools that report a utilisation or the time in a state, as after a run.
fn uses_of(run: &Live<'static>) -> Vec<LiveUse> {
    let share = |v: Option<f64>| v.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0));
    run.report()
        .elements
        .iter()
        .filter_map(|e| {
            let states = [
                e.time_processing,
                e.time_setup,
                e.time_blocked,
                e.time_starved,
                e.time_failed,
                e.time_off_shift,
            ]
            .map(share);
            let utilisation = share(e.utilisation);
            if utilisation.is_none() && states.iter().all(Option::is_none) {
                return None;
            }
            let mut shares = states.map(|s| s.unwrap_or(0.0));
            // A resource pool reports only its utilisation: its busy time is all processing.
            if states.iter().all(Option::is_none) {
                shares[0] = utilisation.unwrap_or(0.0);
            }
            let name = if e.name.is_empty() {
                e.id.as_str().to_owned()
            } else {
                e.name.clone()
            };
            Some(LiveUse {
                name,
                shares,
                busy: utilisation.unwrap_or(shares[0] + shares[1]),
            })
        })
        .collect()
}

/// The slowest and fastest speeds halving and doubling reach, in time units per second.
const SPEED_RANGE: (f64, f64) = (0.01, 1_000_000.0);

/// A speed as the bar shows it: "×10", with at most three decimals.
fn speed_text(speed: f64) -> String {
    format!("×{}", grouped((speed * 1_000.0).round() / 1_000.0))
}

/// Whether `b` would run exactly as `a`: everything but the names and the diagram.
fn same_run(a: &Model, b: &Model) -> bool {
    a.elements.len() == b.elements.len()
        && a.elements
            .iter()
            .zip(&b.elements)
            .all(|(x, y)| x.id == y.id && x.kind == y.kind && x.properties == y.properties)
        && a.connections == b.connections
        && a.resources == b.resources
        && a.experiment == b.experiment
        && a.calendars == b.calendars
}

/// A speed for watching a run of length `end` in about a minute.
fn default_speed(end: f64) -> f64 {
    let want = end / 60.0;
    SPEEDS
        .iter()
        .copied()
        .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
        .unwrap_or(1.0)
}

impl Watching {
    fn new(run: Live<'static>, model: Model) -> Self {
        let speed = default_speed(run.end());
        let mut w = Self {
            run,
            playing: true,
            speed,
            fast: false,
            model,
            trace: Vec::new(),
            states: BTreeMap::new(),
            pause_text: String::new(),
            pause_invalid: false,
            pause_at: None,
            heading: None,
            uses: Vec::new(),
            uses_for: None,
            uses_at: None,
        };
        w.sample();
        w
    }

    /// Works out how each resource has spent its time so far again, unless it is already for
    /// the time now; while the run plays, at most every [`USES_EVERY`] unless `now` says to.
    pub(crate) fn refresh_uses(&mut self, now: bool) {
        let at = self.run.now();
        if self.uses_for == Some(at) {
            return;
        }
        let due = now
            || !self.playing
            || self.run.is_done()
            || self.uses_at.is_none_or(|last| last.elapsed() >= USES_EVERY);
        if due {
            self.uses = uses_of(&self.run);
            self.uses_for = Some(at);
            self.uses_at = Some(web_time::Instant::now());
        }
    }

    /// How each resource has spent its time in the run so far (as of at most [`USES_EVERY`]
    /// ago while it plays).
    pub(crate) fn uses(&self) -> &[LiveUse] {
        &self.uses
    }

    /// The counts the status bar shows: what came in, went out and is inside, so far.
    pub(crate) fn counts(&self) -> Counts {
        let now = self.run.now();
        let warmup = self.model.experiment.warmup;
        let (mut entered, mut left, mut lost, mut inside) = (0.0, 0.0, 0.0, 0.0);
        for e in &self.model.elements {
            let Some(s) = self.states.get(e.id.as_str()) else {
                continue;
            };
            // Gone from the model without reaching a sink: arrivals turned away (counted at
            // their source) and entities with no way out of a decision. A buffer's own count is
            // not added: it counts the same arrivals again, or, with a way out for those turned
            // away, each time one is sent round (a sorter's loop), which is not a loss.
            if matches!(
                e.kind,
                ElementKind::Source { .. } | ElementKind::ExclusiveGateway { .. }
            ) {
                lost += s.lost as f64;
            }
            match shows(&e.kind) {
                Some(Shows::Created) => entered += s.entered as f64,
                Some(Shows::Done) => left += s.left as f64,
                Some(Shows::Queue) => inside += s.waiting + s.busy,
                Some(Shows::Inside) => inside += s.busy,
                None => {}
            }
        }
        Counts {
            now,
            end: self.run.end(),
            entered,
            left,
            lost,
            inside,
            measured: if now > warmup { now - warmup } else { now },
        }
    }

    /// Records the state now.
    fn sample(&mut self) {
        let states = self.run.states();
        let now = self.run.now();
        let values: Vec<(f64, f64)> = states.iter().map(|s| (s.waiting, s.busy)).collect();
        if self.trace.last().is_some_and(|(t, _)| *t == now) {
            self.trace.pop();
        }
        self.trace.push((now, values));
        if self.trace.len() > MAX_SAMPLES {
            let mut i = 0;
            self.trace.retain(|_| {
                i += 1;
                i % 2 == 1
            });
        }
        self.states = states
            .into_iter()
            .map(|s| (s.id.as_str().to_owned(), s))
            .collect();
    }

    pub(crate) fn state(&self, id: &str) -> Option<&LiveState> {
        self.states.get(id)
    }

    /// The items on conveyor `id` now: how far along (0 to 1), entity, product key.
    pub(crate) fn conveyor_items(&self, id: &str) -> Vec<(f32, u64, u32)> {
        self.run.conveyor_items(id)
    }
    /// What the Dashboard shows of the run so far.
    pub(crate) fn glimpse(&self) -> Glimpse {
        let now = self.run.now();
        let warmup = self.model.experiment.warmup;
        let mut left = 0.0;
        let mut conveyors = false;
        // Per element index: how the trace's (waiting, busy) pair counts items inside, and
        // whether it is a conveyor.
        let mut shape: Vec<(bool, bool)> = Vec::with_capacity(self.model.elements.len());
        for e in &self.model.elements {
            match &e.kind {
                ElementKind::Sink { .. } => {
                    left += self
                        .states
                        .get(e.id.as_str())
                        .map_or(0.0, |s| s.left as f64);
                    shape.push((false, false));
                }
                ElementKind::Server { .. } | ElementKind::SharedTask { .. } => {
                    shape.push((true, false));
                }
                ElementKind::Delay { .. } => shape.push((false, false)),
                ElementKind::Conveyor { .. } => {
                    conveyors = true;
                    shape.push((false, true));
                }
                _ => shape.push((false, false)),
            }
        }
        let kinds_inside: Vec<bool> = self
            .model
            .elements
            .iter()
            .map(|e| {
                matches!(
                    e.kind,
                    ElementKind::Server { .. }
                        | ElementKind::SharedTask { .. }
                        | ElementKind::Delay { .. }
                        | ElementKind::Conveyor { .. }
                )
            })
            .collect();
        let sum = |only_conveyors: bool| -> Vec<(f64, f64)> {
            self.trace
                .iter()
                .map(|(time, v)| {
                    let total: f64 = v
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| {
                            kinds_inside.get(*i).copied().unwrap_or(false)
                                && (!only_conveyors || shape.get(*i).is_some_and(|s| s.1))
                        })
                        .map(|(i, (waiting, busy))| {
                            if shape.get(i).is_some_and(|s| s.0) {
                                waiting + busy
                            } else {
                                *busy
                            }
                        })
                        .sum();
                    (*time, total)
                })
                .collect()
        };
        Glimpse {
            left,
            measured: if now > warmup { now - warmup } else { now },
            end: self.run.end(),
            on_conveyors: conveyors.then(|| sum(true)),
            in_model: sum(false),
        }
    }
}

/// What the Dashboard shows of a run being watched: the items that have left through the sinks
/// and the time measured so far, and the number of items on the conveyors (when the model has
/// any) and in every station over time, as the trace sampled them.
pub(crate) struct Glimpse {
    pub left: f64,
    pub measured: f64,
    pub end: f64,
    pub on_conveyors: Option<Vec<(f64, f64)>>,
    pub in_model: Vec<(f64, f64)>,
}

impl App {
    /// Starts watching replication 1 of the experiment.
    pub(crate) fn start_watching(&mut self) {
        match self.engine.live_run(0) {
            Ok(run) => {
                self.watching = Some(Watching::new(run, self.engine.model().clone()));
                self.info(t("Watching run 1"));
            }
            Err(e) => self.report_error(e.message),
        }
    }

    pub(crate) fn stop_watching(&mut self) {
        if self.watching.take().is_some() {
            self.info(t("Stopped watching"));
        }
    }

    pub(crate) fn is_watching(&self) -> bool {
        self.watching.is_some()
    }

    /// The status bar's counts while a run is watched: "t = 876 of 3,600 s · 93 in, 51 out,
    /// 0 lost · 42 in the system · 717 per hour", so the whole model's flow can be followed
    /// without opening anything. The rate is what left through the sinks per hour of the time
    /// measured so far, as the Dashboard's Throughput says it. `None` when no run is watched.
    pub(crate) fn live_counters(&self) -> Option<String> {
        let w = self.watching.as_ref()?;
        let c = w.counts();
        let unit = self.time_unit_label();
        let rate = if c.measured > 0.0 {
            c.left / c.measured
                * crate::dashboard::per_hour(self.engine.model().experiment.time_unit)
        } else {
            0.0
        };
        let parts = [
            tf(
                "t = {time} of {end} {unit}",
                &[
                    ("time", &grouped(c.now)),
                    ("end", &grouped(c.end)),
                    ("unit", &unit),
                ],
            ),
            tf(
                "{entered} in, {left} out, {lost} lost",
                &[
                    ("entered", &count(c.entered)),
                    ("left", &count(c.left)),
                    ("lost", &count(c.lost)),
                ],
            ),
            tf("{n} in the system", &[("n", &count(c.inside))]),
            tf("{n} per hour", &[("n", &grouped(round_sig(rate, 3)))]),
        ];
        Some(parts.join(" · "))
    }

    /// The speed of the run being watched, in time units per second (the run bar's ×N).
    pub fn watch_speed(&self) -> Option<f64> {
        self.watching.as_ref().map(|w| w.speed)
    }

    /// Advances the run by what this frame's time is worth, and stops watching if the model
    /// changed in a way that matters to the run.
    pub(crate) fn tick_watching(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.watching else {
            return;
        };
        if !same_run(&w.model, self.engine.model()) {
            self.watching = None;
            self.info(t("The model changed, so watching stopped"));
            return;
        }
        if let Some((to, announce)) = w.heading {
            let r = advance_for(&mut w.run, to, FRAME_BUDGET);
            w.sample();
            ctx.request_repaint();
            match r {
                Ok(false) => {}
                Ok(true) => {
                    w.heading = None;
                    // A step's arrival at the end is not said, as playing's is.
                    let playing = w.playing;
                    w.playing = announce;
                    self.after_advance(Ok(()));
                    if let Some(w) = &mut self.watching {
                        w.playing = w.playing && playing;
                    }
                }
                Err(e) => {
                    w.heading = None;
                    self.after_advance(Err(e));
                }
            }
            return;
        }
        if !w.playing || w.run.is_done() {
            return;
        }
        let dt = f64::from(ctx.input(|i| i.stable_dt).clamp(0.0, 0.25));
        let mut target = if w.fast {
            w.run.end()
        } else {
            w.run.now() + w.speed * dt
        };
        if let Some(at) = w.pause_at {
            target = target.min(at);
        }
        // What doesn't fit in the frame's budget is dropped: the run plays slower than asked
        // rather than freezing the page.
        let r = advance_for(&mut w.run, target, FRAME_BUDGET).map(|_| ());
        w.sample();
        ctx.request_repaint();
        // Got to the time to pause at: pause there (the end of the run is reported as ever).
        if let Some(at) = w.pause_at
            && r.is_ok()
            && w.run.now() >= at
        {
            w.pause_at = None;
            if !w.run.is_done() {
                w.playing = false;
                w.refresh_uses(true);
            }
        }
        self.after_advance(r);
    }

    fn after_advance(&mut self, r: Result<(), stochcraft_engine::RunError>) {
        let unit = self.time_unit_label();
        let Some(w) = &mut self.watching else {
            return;
        };
        match r {
            Err(e) => {
                w.playing = false;
                let message = e.to_string();
                self.report_error(message);
            }
            Ok(()) if w.run.is_done() && w.playing => {
                w.playing = false;
                let at = grouped(w.run.now());
                self.info(tf(
                    "Finished at {time} {unit}",
                    &[("time", &at), ("unit", &unit)],
                ));
            }
            Ok(()) => {}
        }
    }

    pub(crate) fn toggle_playing(&mut self) {
        if let Some(w) = &mut self.watching {
            if w.run.is_done() {
                return;
            }
            w.playing = !w.playing;
            if w.playing {
                // Playing takes over from a step still on its way, which would pause at its end.
                w.heading = None;
            } else {
                w.pause_at = None;
                // Paused, the Dashboard shows the run as it is now, not as it was up to
                // `USES_EVERY` ago.
                w.refresh_uses(true);
            }
        }
    }

    /// The run bar's Space: play or pause the run being watched, or start watching one.
    pub(crate) fn run_or_pause(&mut self) {
        if self.is_watching() {
            self.toggle_playing();
        } else if self.running.is_none() && !self.engine.model().elements.is_empty() {
            self.start_watching();
        }
    }

    /// Starts the watched run over, paused at its start, at the same speed.
    pub(crate) fn reset_watching(&mut self) {
        let Some(old) = &self.watching else {
            return;
        };
        let (speed, fast) = (old.speed, old.fast);
        match self.engine.live_run(0) {
            Ok(run) => {
                let mut w = Watching::new(run, self.engine.model().clone());
                w.speed = speed;
                w.fast = fast;
                w.playing = false;
                self.watching = Some(w);
                self.info(t("Watching run 1"));
            }
            Err(e) => self.report_error(e.message),
        }
    }

    /// Halves or doubles the speed (`factor` 0.5 or 2.0), within the range the bar offers;
    /// choosing a speed ends "as fast as possible".
    pub(crate) fn scale_speed(&mut self, factor: f64) {
        if let Some(w) = &mut self.watching {
            w.speed = (w.speed * factor).clamp(SPEED_RANGE.0, SPEED_RANGE.1);
            w.fast = false;
        }
    }

    /// Runs the next event (and every other one at the same time), from the next frame on.
    pub(crate) fn step_watching(&mut self) {
        let Some(w) = &mut self.watching else {
            return;
        };
        w.playing = false;
        let to = w.run.next_event_time().unwrap_or(w.run.end());
        w.heading = Some((to, false));
    }

    /// Plays on until the clock is at `to`, then pauses there (a time already passed pauses
    /// now: the run is not taken back).
    pub(crate) fn pause_at_time(&mut self, to: f64) {
        if let Some(w) = &mut self.watching {
            if w.run.is_done() {
                return;
            }
            if to <= w.run.now() {
                w.playing = false;
                w.pause_at = None;
                w.refresh_uses(true);
            } else {
                w.playing = true;
                w.pause_at = Some(to);
                // Playing takes over from a step still on its way, which would pause at its end.
                w.heading = None;
            }
        }
    }

    /// The run bar, above the Model and 3D views: Watch a run, or the run's controls and clock.
    /// It is for watching one run; Run in the header runs the whole experiment, fast and
    /// without animation.
    pub(crate) fn watch_bar(&mut self, ui: &mut egui::Ui, p: &theme::Palette) {
        let unit = self.time_unit_label();
        let can_watch = self.running.is_none();
        let Some(w) = &mut self.watching else {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_watch, theme::secondary(ui, t("Watch a run")))
                    .on_hover_text(t(
                        "Play run 1 step by step and see each block's waiting room on the diagram",
                    ))
                    .clicked()
                {
                    self.start_watching();
                }
            });
            ui.add_space(4.0);
            return;
        };
        let mut toggle = false;
        let mut step = false;
        let mut reset = false;
        let mut stop = false;
        let mut slower = false;
        let mut faster = false;
        let mut pause_at: Option<f64> = None;
        let done = w.run.is_done();
        ui.horizontal_wrapped(|ui| {
            let play = if w.playing { t("Pause") } else { t("Play") };
            if ui.add_enabled(!done, theme::primary(ui, play)).clicked() {
                toggle = true;
            }
            if ui.add(theme::secondary(ui, t("Reset"))).clicked() {
                reset = true;
            }
            if ui
                .add_enabled(!done, theme::secondary(ui, t("Step")))
                .on_hover_text(t("Run the next event"))
                .clicked()
            {
                step = true;
            }
            ui.separator();
            ui.label(theme::weak(ui, t("Speed")));
            let halve = ui.add(theme::secondary(ui, "÷2"));
            halve.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, t("Halve Speed"))
            });
            if halve.on_hover_text(t("Halve Speed")).clicked() {
                slower = true;
            }
            ui.label(theme::strong(speed_text(w.speed)))
                .on_hover_text(tf(
                    "{n} {unit} per second",
                    &[("n", &grouped(w.speed)), ("unit", &unit)],
                ));
            let double = ui.add(theme::secondary(ui, "×2"));
            double.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, t("Double Speed"))
            });
            if double.on_hover_text(t("Double Speed")).clicked() {
                faster = true;
            }
            ui.toggle_value(&mut w.fast, t("As fast as possible"));
            ui.separator();
            let field = ui.add(
                egui::TextEdit::singleline(&mut w.pause_text)
                    .desired_width(70.0)
                    .hint_text(t("time")),
            );
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, t("Pause at"))
            });
            if field.changed() {
                w.pause_invalid = false;
            }
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled(!done, theme::secondary(ui, t("Pause at")))
                .clicked()
                || entered
            {
                // Text that isn't a time is said so, not ignored (WCAG 3.3.1).
                match self.numbers.parse(w.pause_text.trim()) {
                    Ok(v) if v >= 0.0 && v.is_finite() => {
                        pause_at = Some(v);
                        w.pause_invalid = false;
                    }
                    _ => w.pause_invalid = true,
                }
            }
            ui.separator();
            if ui.add(theme::secondary(ui, t("Stop watching"))).clicked() {
                stop = true;
            }
        });
        // The clock: where the run is, the warm-up, the end, and how far along.
        let now = w.run.now();
        let end = w.run.end();
        if w.pause_invalid {
            theme::error_message(
                ui,
                tf(
                    "Type a time from 0 to {end} {unit}.",
                    &[("end", &grouped(end)), ("unit", &unit)],
                ),
            );
        }
        let warm = w.run.warmup();
        let clock = if now < warm {
            tf(
                "Run 1 · {time} of {end} {unit} · warm-up",
                &[
                    ("time", &grouped(now)),
                    ("end", &grouped(end)),
                    ("unit", &unit),
                ],
            )
        } else {
            tf(
                "Run 1 · {time} of {end} {unit}",
                &[
                    ("time", &grouped(now)),
                    ("end", &grouped(end)),
                    ("unit", &unit),
                ],
            )
        };
        let fraction = if end > 0.0 {
            ((now / end) as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let per_cent = (fraction * 100.0).floor();
        ui.add(
            egui::ProgressBar::new(fraction)
                .text(format!("{clock} · {per_cent}%"))
                .fill(p.accent_soft),
        );
        // One animated run hides the variation between runs: say what this one is.
        let replications = self.engine.model().experiment.replications;
        if replications > 1 {
            ui.label(theme::weak(
                ui,
                tf(
                    "One run of {n}: the results of the others differ.",
                    &[("n", &replications.to_string())],
                ),
            ));
        }
        ui.add_space(4.0);
        if toggle {
            self.toggle_playing();
        }
        if step {
            self.step_watching();
        }
        if reset {
            self.reset_watching();
        }
        if slower {
            self.scale_speed(0.5);
        }
        if faster {
            self.scale_speed(2.0);
        }
        if let Some(v) = pause_at {
            self.pause_at_time(v);
        }
        if step || pause_at.is_some() {
            ui.ctx().request_repaint();
        }
        if stop {
            self.stop_watching();
        }
    }

    /// The run's state on each shape: what is waiting, busy or inside, and how many came and
    /// went.
    pub(crate) fn live_badges(
        &self,
        painter: &egui::Painter,
        shapes: &[(String, Rect)],
        p: &theme::Palette,
        zoom: f32,
    ) {
        let Some(w) = &self.watching else {
            return;
        };
        let font = FontId::proportional((11.0 * zoom).clamp(8.0, 15.0));
        let model = self.engine.model();
        for (id, r) in shapes {
            let (Some(s), Some(e)) = (
                w.state(id),
                model.elements.iter().find(|e| e.id.as_str() == id),
            ) else {
                continue;
            };
            // Filled by state, so the eye goes to where items pile up (amber) and to what is
            // working (the accent); counts of what came and went stay neutral.
            let pill = |text: String, at: Pos2, anchor: Align2, tone: Tone| {
                paint_pill(painter, text, &font, at, anchor, tone, p);
            };
            let above = r.center_top() - Vec2::new(0.0, 4.0);
            match &e.kind {
                ElementKind::Source { .. } => pill(
                    tf("{n} created", &[("n", &count(s.entered as f64))]),
                    above,
                    Align2::CENTER_BOTTOM,
                    Tone::Idle,
                ),
                ElementKind::Sink { .. } => pill(
                    tf("{n} done", &[("n", &count(s.left as f64))]),
                    above,
                    Align2::CENTER_BOTTOM,
                    Tone::Idle,
                ),
                ElementKind::Server { .. } | ElementKind::SharedTask { .. } => {
                    let (waiting, busy) = queue_tones(s);
                    pill(
                        tf("{n} waiting", &[("n", &count(s.waiting))]),
                        above,
                        Align2::CENTER_BOTTOM,
                        waiting,
                    );
                    // Busy units as a bar along the bottom.
                    let inner = r.shrink(4.0 * zoom);
                    let bar = Rect::from_min_max(
                        Pos2::new(inner.left(), inner.bottom() - 4.0 * zoom),
                        inner.right_bottom(),
                    );
                    if let Some(units) = s.units.filter(|u| *u > 0.0) {
                        let f = (s.busy / units).clamp(0.0, 1.0) as f32;
                        painter.rect_filled(bar, 2.0, p.stripe);
                        let mut busy = bar;
                        busy.set_right(bar.left() + bar.width() * f);
                        painter.rect_filled(busy, 2.0, p.accent);
                    }
                    pill(
                        tf("{busy} busy", &[("busy", &count(s.busy))]),
                        r.center_bottom() + Vec2::new(0.0, 4.0),
                        Align2::CENTER_TOP,
                        busy,
                    );
                }
                ElementKind::Delay { .. } => {
                    let (text, tone) = live_tag(Shows::Inside, s);
                    pill(text, above, Align2::CENTER_BOTTOM, tone);
                }
                ElementKind::Conveyor { .. } => {
                    let (text, tone) = live_tag(Shows::Inside, s);
                    pill(text, above, Align2::CENTER_BOTTOM, tone);
                    // Each item as a small dot along the belt, coloured by its product.
                    let inner = r.shrink(4.0 * zoom);
                    let radius = (2.5 * zoom).clamp(1.5, 4.0);
                    for (fraction, _, key) in w.conveyor_items(id) {
                        let at =
                            Pos2::new(inner.left() + inner.width() * fraction, inner.center().y);
                        let colour = series_color(painter.ctx(), key as usize);
                        painter.circle_filled(at, radius, colour);
                        painter.circle_stroke(at, radius, Stroke::new(0.75, p.raised));
                    }
                }
                _ => {}
            }
        }
    }

    /// The inspector's part while watching: the selected block now, and over time.
    pub(crate) fn live_section(&mut self, ui: &mut egui::Ui, p: &theme::Palette) {
        let unit = self.time_unit_label();
        let Some(w) = &self.watching else {
            return;
        };
        crate::editor::section(ui, t("This run"));
        let Some(id) = self.selected.clone() else {
            ui.label(theme::weak(
                ui,
                t("Select a block to see its waiting room over time."),
            ));
            return;
        };
        let model = self.engine.model();
        let Some((index, e)) = model
            .elements
            .iter()
            .enumerate()
            .find(|(_, e)| e.id.as_str() == id)
        else {
            return;
        };
        let Some(s) = w.state(&id) else { return };
        let queue = matches!(
            e.kind,
            ElementKind::Server { .. } | ElementKind::SharedTask { .. }
        );
        let count = |v: f64| grouped(v.round());
        ui.label(tf(
            "{entered} in, {left} out, {lost} lost",
            &[
                ("entered", &count(s.entered as f64)),
                ("left", &count(s.left as f64)),
                ("lost", &count(s.lost as f64)),
            ],
        ));
        if !matches!(
            e.kind,
            ElementKind::Server { .. }
                | ElementKind::SharedTask { .. }
                | ElementKind::Delay { .. }
                | ElementKind::Conveyor { .. }
        ) {
            return;
        }
        let title = if queue {
            t("Waiting over time")
        } else {
            t("Inside over time")
        };
        ui.add_space(6.0);
        ui.label(theme::strong(title));
        let points: Vec<(f64, f64)> = w
            .trace
            .iter()
            .filter_map(|(time, v)| {
                v.get(index)
                    .map(|(waiting, busy)| (*time, if queue { *waiting } else { *busy }))
            })
            .collect();
        line_chart(ui, p, &points, w.run.end(), &unit, title);
    }
}

/// A step chart of `points` (time, value) from 0 to `end`, as values hold until they change.
fn line_chart(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    points: &[(f64, f64)],
    end: f64,
    unit: &str,
    title: &str,
) {
    let width = ui.available_width().clamp(160.0, 420.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 120.0), egui::Sense::hover());
    let most = points.iter().map(|(_, v)| *v).fold(1.0f64, f64::max).ceil();
    let last = points.last().map_or(0.0, |(_, v)| *v);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Image,
            true,
            tf(
                "{title}: now {now}, at most {most}",
                &[
                    ("title", title),
                    ("now", &grouped(last)),
                    ("most", &grouped(most)),
                ],
            ),
        )
    });
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(
        rect.min + Vec2::new(28.0, 6.0),
        rect.max - Vec2::new(6.0, 18.0),
    );
    let small = FontId::proportional(10.5);
    // A recessive frame and gridline at the top value.
    painter.line_segment(
        [plot.left_bottom(), plot.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    painter.line_segment(
        [plot.left_top(), plot.right_top()],
        Stroke::new(0.5, p.border),
    );
    painter.text(
        plot.left_top() - Vec2::new(4.0, 0.0),
        Align2::RIGHT_CENTER,
        grouped(most),
        small.clone(),
        p.text_weak,
    );
    painter.text(
        plot.left_bottom() - Vec2::new(4.0, 0.0),
        Align2::RIGHT_CENTER,
        "0",
        small.clone(),
        p.text_weak,
    );
    painter.text(
        plot.right_bottom() + Vec2::new(0.0, 3.0),
        Align2::RIGHT_TOP,
        format!("{} {unit}", grouped(end)),
        small,
        p.text_weak,
    );
    if end <= 0.0 || points.is_empty() {
        return;
    }
    let at = |time: f64, v: f64| {
        Pos2::new(
            plot.left() + plot.width() * (time / end).clamp(0.0, 1.0) as f32,
            plot.bottom() - plot.height() * (v / most).clamp(0.0, 1.0) as f32,
        )
    };
    let mut line: Vec<Pos2> = Vec::with_capacity(points.len() * 2);
    let mut prev: Option<f64> = None;
    for (time, v) in points {
        if let Some(pv) = prev {
            line.push(at(*time, pv));
        }
        line.push(at(*time, *v));
        prev = Some(*v);
    }
    painter.add(egui::Shape::line(line, Stroke::new(1.5, p.chart)));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

    use super::{Shows, Tone, default_speed, live_tag, shows, tone_colours};
    use crate::{App, EXAMPLES, Platform, theme};
    use stochcraft_engine::LiveState;
    use stochcraft_model::{ElementId, ElementKind};

    /// A block's state with `waiting` items waiting and `busy` units busy (or items inside).
    fn state(entered: u64, left: u64, waiting: f64, busy: f64) -> LiveState {
        LiveState {
            id: ElementId::new("work").expect("a valid id"),
            entered,
            left,
            lost: 0,
            waiting,
            busy,
            units: Some(2.0),
            down: 0.0,
        }
    }

    #[test]
    fn a_badge_in_3d_says_the_state_and_is_coloured_by_it() {
        assert_eq!(
            live_tag(Shows::Queue, &state(9, 6, 2.0, 1.0)),
            ("2 waiting · 1 busy".to_owned(), Tone::Waiting)
        );
        assert_eq!(
            live_tag(Shows::Queue, &state(9, 8, 0.0, 1.0)),
            ("0 waiting · 1 busy".to_owned(), Tone::Active)
        );
        assert_eq!(
            live_tag(Shows::Queue, &state(9, 9, 0.0, 0.0)),
            ("0 waiting · 0 busy".to_owned(), Tone::Idle)
        );
        assert_eq!(
            live_tag(Shows::Inside, &state(9, 4, 0.0, 5.0)),
            ("5 inside".to_owned(), Tone::Active)
        );
        assert_eq!(
            live_tag(Shows::Created, &state(93, 93, 0.0, 0.0)),
            ("93 created".to_owned(), Tone::Idle)
        );
        assert_eq!(
            live_tag(Shows::Done, &state(51, 51, 0.0, 0.0)),
            ("51 done".to_owned(), Tone::Idle)
        );
        // Gateways and the like have no badge.
        assert_eq!(shows(&ElementKind::ParallelGateway), None);
    }

    #[test]
    fn badge_text_reads_on_its_fill_in_every_theme() {
        // WCAG 1.4.3: 4.5:1 for the badges' small text, light and dark, in every preset.
        for th in theme::presets() {
            for (mode, p) in [("light", &th.light), ("dark", &th.dark)] {
                for tone in [Tone::Idle, Tone::Active, Tone::Waiting] {
                    let (fill, ink, _) = tone_colours(tone, p);
                    let ratio = theme::contrast(ink, fill);
                    assert!(ratio >= 4.5, "{} {mode} {tone:?}: {ratio:.2}:1", th.name);
                }
            }
        }
    }

    /// The M/M/1 example, open, with its run being watched, paused, and a step still on its way
    /// (one longer than a frame's budget).
    fn stepping() -> App {
        let mut app = App::new(Platform::DESKTOP);
        let e = &EXAMPLES[0];
        app.open_file(e.file, e.bytes);
        app.start_watching();
        if let Some(w) = app.watching.as_mut() {
            w.playing = false;
            w.heading = Some((w.run.end() / 2.0, false));
        }
        app
    }

    #[test]
    fn play_and_pause_at_take_over_from_a_step_on_its_way() {
        // A step pauses where it ends; Play or Pause at, pressed before it gets there, must not.
        let mut app = stepping();
        app.toggle_playing();
        let w = app.watching.as_ref();
        assert!(w.is_some_and(|w| w.playing && w.heading.is_none()));

        let mut app = stepping();
        let end = app.watching.as_ref().map_or(0.0, |w| w.run.end());
        assert!(end > 0.0);
        app.pause_at_time(end * 0.75);
        let w = app.watching.as_ref();
        assert!(w.is_some_and(|w| w.playing && w.heading.is_none()));
        assert_eq!(w.and_then(|w| w.pause_at), Some(end * 0.75));
    }

    #[test]
    fn a_run_takes_about_a_minute_to_watch() {
        assert_eq!(default_speed(540.0), 10.0);
        assert_eq!(default_speed(60.0), 1.0);
        assert_eq!(default_speed(0.0), 0.1);
    }
}
