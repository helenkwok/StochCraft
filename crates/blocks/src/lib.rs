//! Flow blocks: turning a [`Model`] into a simulation.
//!
//! [`compile`] checks a [`stochcraft_model::Model`] and returns a [`Compiled`] model, or every
//! problem found. [`Compiled::run`] runs one replication and returns a [`Report`] of statistics
//! per element, collected after the warm-up. [`Compiled`] is `Send + Sync`, so replications can
//! run in parallel (with `stochcraft-experiment`), and [`summarise`] turns their reports into a
//! 95% confidence interval per element and [`Metric`].
//!
//! Entities are created by a source, wait for and occupy a server with one or more identical
//! units, spend time in a delay with no capacity limit, and leave through a sink. Gateways route
//! them at once: an exclusive gateway down one outgoing connection (by probability, or the first
//! condition that holds), a parallel gateway down all of them as copies, after waiting for one on
//! each incoming connection when it has several (a join). Each copy is a new entity with the
//! original's creation time and properties. Each exclusive gateway draws from its own stream.
//!
//! Entities carry BPSim properties. Each element's [`stochcraft_model::Property`] assignments
//! are made as an entity enters it (at a source, as it is created), all together, from the
//! values the entity arrived with. Each element reports the mean of the values it assigned to
//! each property (numbers as they are, booleans as 0 or 1). Values drawn for properties come
//! from streams of their own, so adding a property never changes the other random numbers.
//!
//! [`Builder`] writes the same models from code, as in the tests and examples:
//!
//! ```
//! use stochcraft_blocks::Builder;
//! use stochcraft_random::{Dist, Rng};
//!
//! let mut m = Builder::new();
//! let arrivals = m.source("arrivals", Dist::exponential_rate(0.75), None);
//! let machine = m.server("machine", 1, Dist::exponential_rate(1.0));
//! let exit = m.sink("exit");
//! m.connect(arrivals, machine);
//! m.connect(machine, exit);
//! let report = m.run(Rng::new(1), 1_000.0, 10_000.0).expect("valid model");
//! assert!(report.element("machine").and_then(|e| e.utilisation).is_some());
//! ```

pub mod checks;
mod runtime;
pub mod series;

pub use runtime::{Live, LiveState};
pub use series::{Quantity, Recording, Series, record_interval, summarise_series};

use std::collections::{BTreeMap, BTreeSet};

pub use stochcraft_model::calendar::{Calendar, Event, Rule};
use stochcraft_model::expr;
pub use stochcraft_model::{
    BalkJoin, BalkRow, Balking, Breakdown, ByResource, ByValue, Change, ConveyorShape, Demand,
    DemandPer, HealthCheck, OnShiftEnd, OnTakeout, Patience, PatienceUntil, PlaceWhileOut, Power,
    ProcessingBy, ProcessingByResource, QueueLimit, Routing, Scrap, Setup, TimeInSystem, Transfer,
};
use stochcraft_model::{
    Connection, Diagnostic, Element, ElementId, ElementKind, Experiment, Model, Need, Problem,
    Property, PropertyType, PropertyValue, Requirement, ResourcePool, Severity, Timed,
};
use stochcraft_random::{Dist, Rng};
use stochcraft_stats::Summary;

/// A property value an entity holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Held {
    Long(i64),
    Double(f64),
    Boolean(bool),
    Text(String),
}

impl Held {
    /// As an expression value.
    pub fn value(&self) -> expr::Value {
        match self {
            Held::Long(n) => expr::Value::Number(*n as f64),
            Held::Double(n) => expr::Value::Number(*n),
            Held::Boolean(b) => expr::Value::Boolean(*b),
            Held::Text(s) => expr::Value::Text(s.clone()),
        }
    }

    /// `v` as a property of type `ty`: a long is rounded to the nearest whole number (halves
    /// away from zero), and is not set at all when `v` is not a finite number.
    pub fn of(v: &expr::Value, ty: PropertyType) -> Option<Held> {
        Some(match ty {
            PropertyType::Long => {
                let n = v.number();
                if !n.is_finite() {
                    return None;
                }
                // `as` saturates at the ends of i64's range.
                Held::Long(n.round() as i64)
            }
            PropertyType::Double | PropertyType::Duration => Held::Double(v.number()),
            PropertyType::Boolean => Held::Boolean(v.boolean()),
            PropertyType::String | PropertyType::DateTime => Held::Text(v.text()),
        })
    }

    /// The number recorded in an element's statistics: numbers as they are, booleans as 0 or 1.
    fn statistic(&self) -> Option<f64> {
        match self {
            Held::Long(n) => Some(*n as f64),
            Held::Double(n) if n.is_finite() => Some(*n),
            Held::Boolean(b) => Some(f64::from(u8::from(*b))),
            Held::Double(_) | Held::Text(_) => None,
        }
    }
}

/// Something that flows through the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Unique within a run, in creation order.
    pub id: u64,
    /// When its source created it.
    pub created: f64,
    /// When it entered the element it is in now.
    pub entered: f64,
    /// Its properties, by the slot [`Compiled::property_names`] gives each name (`None`: not
    /// set). Empty when the model has no properties.
    pub properties: Vec<Option<Held>>,
    /// A batch ([`ElementKind::Batch`]): the other entities it carries, until an
    /// [`ElementKind::Unbatch`] sends them on again. Empty for any other entity.
    pub members: Vec<Entity>,
    /// The element index of the last server it finished at, which scrap and rework count
    /// against. It travels as the properties do: a copy keeps its original's.
    pub last_server: Option<usize>,
}

/// Where an assigned value comes from.
#[derive(Debug, Clone)]
enum Source {
    Fixed(Option<Held>),
    Random(Dist),
    /// A mix: a value's index drawn from the shares, and the values.
    Choice(Dist, Vec<String>),
    Expr(expr::Expr),
}

/// One property assignment, ready to run.
#[derive(Debug, Clone)]
struct Assign {
    name: String,
    slot: usize,
    ty: PropertyType,
    source: Source,
}

/// A decision table an element evaluates as an entity enters (D30), and where its outputs go:
/// per output, in column order, the property's slot and type (`None`: not held, which cannot
/// happen once the model is valid), and the element's statistic its values are recorded in
/// (`None` for a property the element assigns itself, whose statistic is the assignment's).
#[derive(Debug, Clone)]
struct Decide {
    table: stochcraft_model::dmn::Compiled,
    outputs: Vec<Option<(usize, PropertyType)>>,
    tally: Vec<Option<usize>>,
}

/// The condition that output `output` (the property it writes) is `v`, compared as a value of
/// its own kind. The property holds the kind the output gives (validation sees to it), so the
/// comparison is exact, where XPath's `=` would turn a string compared with a boolean into one.
fn equals(output: &str, v: &stochcraft_model::dmn::Literal) -> expr::Expr {
    use stochcraft_model::dmn::Literal;
    let property = expr::Expr::Property(output.to_owned());
    let (left, right) = match v {
        Literal::Number(x) => (property, expr::Expr::Number(*x)),
        Literal::Text(s) => (property, expr::Expr::Text(s.clone())),
        // `string()` of a boolean is "true" or "false"; of a missing property, "".
        Literal::Boolean(b) => (
            expr::Expr::Call(expr::Func::String, vec![property]),
            expr::Expr::Text(b.to_string()),
        ),
    };
    expr::Expr::Binary(expr::BinOp::Eq, Box::new(left), Box::new(right))
}

/// For each way out of `gateway`, if it is routed directly by its decision table, the
/// condition that takes it: the routing output is one of the values that name that way, and
/// that way only ([`Model::ways_named`]), each compared exactly. A way no value names is never
/// taken (but as the default).
fn decision_conditions(model: &Model, gateway: &ElementId) -> Option<Vec<(ElementId, expr::Expr)>> {
    use stochcraft_model::dmn::Literal;
    let ways = model.decision_ways(gateway)?;
    let u = model.decisions.get(gateway)?;
    let (d, table) = model.decision_table(u).ok()?;
    let j = Model::route_output(u, &table).ok()?;
    let output = d.output_name(j);
    // The values the output can give, each with the ways out it names: the table's own, by
    // their text; for an aggregation (which can give any number), the numbers the ways' names
    // read as, compared as numbers (as validation compares them).
    let values: Vec<(Literal, Vec<&Connection>)> = if table.aggregation().is_some() {
        Model::ways_by_number(&ways)
            .into_iter()
            .map(|(x, _, named)| (Literal::Number(x), named))
            .collect()
    } else {
        table
            .output_values(j)
            .into_iter()
            .map(|v| {
                let named = Model::ways_named(&ways, &v.text());
                (v, named)
            })
            .collect()
    };
    Some(
        ways.iter()
            .map(|(c, _)| {
                let condition = values
                    .iter()
                    .filter(|(_, named)| matches!(named.as_slice(), [only] if only.id == c.id))
                    .map(|(v, _)| equals(&output, v))
                    .reduce(|a, b| expr::Expr::Binary(expr::BinOp::Or, Box::new(a), Box::new(b)))
                    .unwrap_or_else(|| expr::Expr::Call(expr::Func::False, Vec::new()));
                (c.id.clone(), condition)
            })
            .collect(),
    )
}

/// One of the connections an element sends entities down.
#[derive(Debug, Clone)]
struct Route {
    /// The element it leads to.
    to: usize,
    /// Which of that element's inputs it arrives on: a join has one per incoming connection, in
    /// model order; every other element has one.
    input: usize,
    /// Out of an exclusive gateway routing by probability: this connection's share.
    weight: f64,
    /// Out of an exclusive gateway routing by condition: what must hold to take it.
    condition: Option<expr::Expr>,
    /// The gateway's default connection.
    default: bool,
    /// Entities taking it are rework.
    rework: bool,
    /// Out of a server with a patience: the way entities that give up take, not its ordinary
    /// way out.
    abandoned: bool,
    /// Out of a server with a finite waiting room: the way entities finding no room take, not
    /// its ordinary way out.
    turned_away: bool,
    /// Out of a server with balking: the way entities not joining its queue take, not its
    /// ordinary way out.
    balked: bool,
    /// From a conveyor to a conveyor across a junction with a transfer time above 0: that time
    /// ([`stochcraft_model::Junction`]).
    junction: Option<f64>,
}

/// A model checked and ready to run.
#[derive(Debug, Clone)]
pub struct Compiled {
    model: Model,
    /// For each element, the connections it sends entities down, in model order.
    routes: Vec<Vec<Route>>,
    /// For each element, how many inputs it has (more than one only for a join).
    inputs: Vec<usize>,
    /// For each element, how many entities each of its inputs gives a parallel gateway's
    /// output (its bill of materials; 1 each unless a connection says otherwise).
    quantities: Vec<Vec<u32>>,
    warnings: Vec<Diagnostic>,
    /// Property names, sorted: an entity's slots.
    slots: Vec<String>,
    /// For each element, its property assignments.
    assigns: Vec<Vec<Assign>>,
    /// For each element, the properties it reports the mean value of
    /// ([`ElementReport::properties`]): those it assigns, then those its decision table writes.
    reported: Vec<Vec<String>>,
    /// For each element, the decision table it evaluates, if any.
    decides: Vec<Option<Decide>>,
    /// Sources create their first entity at time 0 rather than after the first interval.
    first_arrival_at_zero: bool,
    /// See [`Compiled::max_events_at_one_time`].
    max_events_at_one_time: u64,
    /// See [`Compiled::record_every`].
    record: Option<f64>,
}

/// The most events a replication may process at one simulated time before it stops with
/// [`RunError::TimeStopped`] (see [`Compiled::max_events_at_one_time`]).
///
/// Many events can legitimately happen at one time: a source whose time between arrivals is 0
/// may create up to its limit of entities at once (allowed since #36), and each entity costs a
/// few events at each element it passes. Ten million leaves room for a batch of about a million
/// entities through several elements at one instant, far beyond what a model needs, while a
/// model looping without time moving reaches it within seconds (the error path is the only one
/// that pays) instead of never ending.
pub const MAX_EVENTS_AT_ONE_TIME: u64 = 10_000_000;

/// Why a replication stopped without a [`Report`].
#[derive(Debug, Clone, PartialEq)]
pub enum RunError {
    /// It was cancelled ([`Compiled::run_watched`]).
    Cancelled,
    /// Simulated time stopped moving: more than `events` events happened at time `time`, the
    /// last of them in `element` (by id and name), which is part of a loop whose steps all take
    /// no time.
    TimeStopped {
        time: f64,
        events: u64,
        element: Option<(ElementId, String)>,
    },
    /// At time `time`, `element` (by id and name) drew a time to wait so long that it would end
    /// later than the largest time that can be represented.
    TimeOutOfRange {
        time: f64,
        element: Option<(ElementId, String)>,
    },
    /// The replication read a file of random bytes and its segment ran out at time `time`,
    /// having read all `used` bytes of it; `needed` estimates the bytes the whole replication
    /// would read (those asked for so far, scaled by the share of the run done). Its results are
    /// discarded, and the file is never read again from the start.
    RandomDataExhausted { time: f64, used: u64, needed: u64 },
}

/// Writes `element` as `"name" (id)`, or just the id when the name adds nothing.
fn write_element(
    f: &mut std::fmt::Formatter<'_>,
    element: Option<&(ElementId, String)>,
) -> std::fmt::Result {
    match element {
        Some((id, name)) if !name.is_empty() && name != id.as_str() => {
            write!(f, "\"{name}\" ({id})")
        }
        Some((id, _)) => write!(f, "{id}"),
        None => f.write_str("an element"),
    }
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Cancelled => f.write_str("the run was cancelled"),
            RunError::TimeStopped {
                time,
                events,
                element,
            } => {
                write!(
                    f,
                    "simulated time stopped moving at {time}: more than {events} events \
                     happened at that time"
                )?;
                if element.is_some() {
                    f.write_str(", the last at ")?;
                    write_element(f, element.as_ref())?;
                }
                f.write_str(
                    ". Entities seem to go round a loop whose steps all take no time; give a step \
                     in it a duration, or the loop a way out",
                )
            }
            RunError::TimeOutOfRange { time, element } => {
                write!(f, "at {time}, ")?;
                write_element(f, element.as_ref())?;
                f.write_str(
                    " drew a time so long that it would end later than the largest time that \
                     can be represented; check its durations",
                )
            }
            RunError::RandomDataExhausted { time, used, needed } => write!(
                f,
                "the random-data file ran out: this replication used all {used} bytes of its \
                 segment by time {time}, and would need about {needed} (an estimate). Give each \
                 replication a longer segment (`segment_bytes`) or use a larger file; bytes are \
                 never read twice"
            ),
        }
    }
}

impl std::error::Error for RunError {}

/// Why [`Builder::run`] gave no report.
#[derive(Debug, Clone, PartialEq)]
pub enum Failed {
    /// The model has errors: every diagnostic, as [`compile`] returns them.
    Invalid(Vec<Diagnostic>),
    /// The replication stopped.
    Run(RunError),
}

fn compile_assign(p: &Property, slots: &[String], ty: PropertyType) -> Option<Assign> {
    let source = match &p.value {
        PropertyValue::Number(n) => Source::Fixed(Held::of(&expr::Value::Number(*n), ty)),
        PropertyValue::Boolean(b) => Source::Fixed(Held::of(&expr::Value::Boolean(*b), ty)),
        PropertyValue::Text(s) => Source::Fixed(Held::of(&expr::Value::Text(s.clone()), ty)),
        PropertyValue::Random(d) => Source::Random(d.clone()),
        // The value's index drawn from a discrete distribution of the shares, so a mix draws as a
        // discrete user distribution does.
        PropertyValue::Choice(values) => Source::Choice(
            Dist::User {
                points: values
                    .iter()
                    .enumerate()
                    .map(|(i, (share, _))| (*share, i as f64))
                    .collect(),
                discrete: true,
            },
            values.iter().map(|(_, v)| v.clone()).collect(),
        ),
        PropertyValue::Expression(src) => Source::Expr(expr::parse(src).ok()?),
    };
    Some(Assign {
        name: p.name.clone(),
        slot: slots.binary_search(&p.name).ok()?,
        ty,
        source,
    })
}

/// Checks `model` and prepares it to run. On any error, returns every diagnostic (errors and
/// warnings) so all of them can be fixed at once.
pub fn compile(model: &Model) -> Result<Compiled, Vec<Diagnostic>> {
    let mut diagnostics = model.validate();
    diagnostics.extend(headline_problems(model));
    // Transports can be built and saved, but there is no runtime for them yet (M5.2).
    diagnostics.extend(
        model
            .elements
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Transport { .. }))
            .map(|e| Diagnostic {
                severity: Severity::Error,
                at: Some(e.id.clone()),
                problem: Problem::TransportNotSimulated,
            }),
    );
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(diagnostics);
    }
    // Validation guarantees every non-sink element has an output, only gateways more than one,
    // and every connection joins known elements.
    let index = |id: &ElementId| model.elements.iter().position(|e| &e.id == id);
    let incoming = |e: &Element| -> Vec<&Connection> {
        model.connections.iter().filter(|c| c.to == e.id).collect()
    };
    let is_join =
        |e: &Element| matches!(e.kind, ElementKind::ParallelGateway) && incoming(e).len() > 1;
    let inputs = model
        .elements
        .iter()
        .map(|e| if is_join(e) { incoming(e).len() } else { 1 })
        .collect();
    let quantities = model
        .elements
        .iter()
        .map(|e| {
            let ins = incoming(e);
            if !matches!(e.kind, ElementKind::ParallelGateway) || ins.is_empty() {
                return vec![1];
            }
            if is_join(e) {
                ins.iter().map(|c| c.quantity.unwrap_or(1)).collect()
            } else {
                // One input: every connection into it shares it.
                vec![ins.first().and_then(|c| c.quantity).unwrap_or(1)]
            }
        })
        .collect();
    // Only junctions between two conveyors count (`Site::kept`).
    let junctions = model.site.kept(model);
    let routes = model
        .elements
        .iter()
        .map(|e| {
            let outs: Vec<&Connection> = model
                .connections
                .iter()
                .filter(|c| c.from == e.id)
                .collect();
            let default = match &e.kind {
                ElementKind::ExclusiveGateway { default, .. } => default.as_ref(),
                _ => None,
            };
            let by_condition = outs.iter().any(|c| c.condition.is_some());
            // A gateway routed directly by its decision table: each way's condition is that the
            // output names it.
            let direct = decision_conditions(model, &e.id);
            // Probabilities: those not given share evenly what the given ones leave; if
            // nothing is left to share, every connection counts the same.
            let given: f64 = outs.iter().filter_map(|c| c.probability).sum();
            let unset = outs.iter().filter(|c| c.probability.is_none()).count();
            let share = if unset > 0 {
                (1.0 - given).max(0.0) / unset as f64
            } else {
                0.0
            };
            let mut weights: Vec<f64> = outs
                .iter()
                .map(|c| c.probability.unwrap_or(share))
                .collect();
            if weights.iter().sum::<f64>() <= 0.0 {
                weights.iter_mut().for_each(|w| *w = 1.0);
            }
            outs.iter()
                .zip(weights)
                .filter_map(|(c, weight)| {
                    let to = index(&c.to)?;
                    let target = model.elements.get(to)?;
                    let input = if is_join(target) {
                        incoming(target).iter().position(|x| x.id == c.id)?
                    } else {
                        0
                    };
                    Some(Route {
                        to,
                        input,
                        weight,
                        condition: match &direct {
                            Some(ways) => ways
                                .iter()
                                .find(|(id, _)| id == &c.id)
                                .map(|(_, condition)| condition.clone()),
                            None if by_condition => {
                                c.condition.as_deref().and_then(|s| expr::parse(s).ok())
                            }
                            None => None,
                        },
                        default: default == Some(&c.id),
                        rework: c.rework,
                        abandoned: c.abandoned
                            && matches!(
                                e.kind,
                                ElementKind::Server {
                                    patience: Some(_),
                                    ..
                                }
                            ),
                        turned_away: c.turned_away
                            && matches!(
                                e.kind,
                                ElementKind::Server {
                                    queue_capacity: Some(_),
                                    ..
                                }
                            ),
                        balked: c.balked
                            && matches!(
                                e.kind,
                                ElementKind::Server {
                                    balking: Some(_),
                                    ..
                                }
                            ),
                        junction: junctions
                            .junctions
                            .get(&c.id)
                            .map(|j| j.transfer)
                            .filter(|t| *t > 0.0 && t.is_finite()),
                    })
                })
                .collect()
        })
        .collect();
    let types = model.property_types();
    let slots: Vec<String> = types.keys().cloned().collect();
    // Validation guarantees every expression parses and every property has a type.
    let assigns: Vec<Vec<Assign>> = model
        .elements
        .iter()
        .map(|e| {
            e.properties
                .iter()
                .filter_map(|p| compile_assign(p, &slots, *types.get(&p.name)?))
                .collect()
        })
        .collect();
    // What each element reports the mean of: the properties it assigns, then those its decision
    // table writes that it does not assign itself.
    let mut reported: Vec<Vec<String>> = assigns
        .iter()
        .map(|a| a.iter().map(|x| x.name.clone()).collect())
        .collect();
    // Validation guarantees every decision table named compiles and gives one row.
    let decides = model
        .elements
        .iter()
        .zip(&mut reported)
        .map(|(e, names)| {
            let u = model.decisions.get(&e.id)?;
            let (_, table) = model.decision_table(u).ok()?;
            let outputs = table
                .outputs()
                .iter()
                .map(|(name, _)| {
                    let slot = slots.iter().position(|s| s == name)?;
                    Some((slot, *types.get(*name)?))
                })
                .collect();
            let assigned = names.len();
            let tally = table
                .outputs()
                .iter()
                .map(|(name, _)| {
                    if names.iter().take(assigned).any(|n| n == name) {
                        return None;
                    }
                    names.push((*name).to_owned());
                    Some(names.len() - 1)
                })
                .collect();
            Some(Decide {
                table,
                outputs,
                tally,
            })
        })
        .collect();
    Ok(Compiled {
        model: model.clone(),
        routes,
        inputs,
        quantities,
        warnings: diagnostics,
        slots,
        assigns,
        reported,
        decides,
        first_arrival_at_zero: false,
        max_events_at_one_time: MAX_EVENTS_AT_ONE_TIME,
        record: None,
    })
}

impl Compiled {
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Makes sources create their first entity at time 0 instead of after the first interval
    /// (decision D8 in ROADMAP.md is open; the default is after the first interval). For
    /// cross-checks against simulators that start at time 0.
    #[doc(hidden)]
    pub fn first_arrival_at_zero(mut self, yes: bool) -> Self {
        self.first_arrival_at_zero = yes;
        self
    }

    /// Sets the most events a replication may process at one simulated time before it stops
    /// with [`RunError::TimeStopped`] ([`MAX_EVENTS_AT_ONE_TIME`] unless set; at least 1). For
    /// tests that need the guard to act quickly.
    pub fn max_events_at_one_time(mut self, events: u64) -> Self {
        self.max_events_at_one_time = events.max(1);
        self
    }

    /// Records each element's state at time 0 and every `interval` after it in every
    /// replication, into [`Report::recording`] (see [`series`]; [`record_interval`] gives the
    /// interval the experiment asks for). `None`, the default, records nothing. Recording
    /// changes no event, draw or result.
    pub fn record_every(mut self, interval: Option<f64>) -> Self {
        self.record = interval.filter(|i| i.is_finite() && *i > 0.0);
        self
    }

    /// The interval set by [`Compiled::record_every`].
    pub fn recorded_every(&self) -> Option<f64> {
        self.record
    }

    /// The names of the properties entities can carry, in slot order.
    pub fn property_names(&self) -> &[String] {
        &self.slots
    }

    /// Warnings found when compiling (the model runs, but perhaps not as intended).
    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }
}

/// A statistic an element reports.
///
/// Counts balance on every element: what entered either left, was lost there ([`Metric::Lost`],
/// where reported), or was still inside at the end; except where entities are combined or split:
/// a batch of k reports k entered for each one left, an assembly counts every part it takes, and
/// a split sends on each entity of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Metric {
    /// Entities that entered (for a source: created). A join counts every entity that arrives, on
    /// any of its inputs, so a join of two reports twice what it sends on.
    Entered,
    /// Entities that left, sent on to the next element (for a sink: removed). A parallel
    /// gateway counts one per copy it sends out, so a split into two reports twice what entered.
    /// Entities lost do not leave.
    Left,
    /// Servers: time-average number waiting for a unit.
    MeanQueueLength,
    /// Servers: mean time from arrival to start of service (a unit taking the entity; a setup
    /// is part of its service, as BPSim counts it in the activity's duration), over the
    /// entities that started service. Entities still waiting at the end are left out, so for an overloaded server the
    /// mean is biased low.
    MeanWait,
    /// Servers: time-average fraction of units busy, that is processing or setting up. A unit
    /// idle, blocked (holding a finished entity), failed or restarting is not busy, even holding a
    /// job: time failed part-way through a job is capacity lost, as in Law's busy time within up
    /// time and ISO 22400-2's busy time. A server whose units go off shift (shifts, or an
    /// availability calendar): over the time-average of units on shift (those finishing a job
    /// after their shift included), as for a pool, so planned time off is left out of both; it
    /// is in the unit states.
    Utilisation,
    /// Servers and delays: time-average number of entities being served or delayed.
    MeanContents,
    /// Servers, shared tasks, delays, batches and joins: entities still inside at the end of
    /// the replication (waiting, being served or delayed, held while blocked, collected into a
    /// batch, or waiting at a join for their partners). Work that arrived and was never
    /// finished: large, or growing with the run length, when more work arrives than the
    /// element can do (see [`run_warnings`]).
    WorkInProgress,
    /// Servers, shared tasks, delays, batches and joins: time-average number of entities inside
    /// over the measured window, each counted once wherever it is in the element: on its way in
    /// (in transfer), waiting, being served or delayed (or collected into a batch, or waiting at
    /// a join), or held while blocked after service. An entity in transfer to the next element
    /// is that element's. Summed over the elements of a line, the line's time-average work in
    /// progress.
    MeanWorkInProgress,
    /// Servers, shared tasks, delays, conveyors, batches and joins: the share of the measured
    /// window with nothing inside, counted as for [`Metric::MeanWorkInProgress`] (no entity on
    /// its way in, waiting, being served or delayed, or held while blocked). For a server, the
    /// share of time with no entity waiting and no unit holding one (1 − ρ for M/M/1); for the
    /// machines running in a closed loop, the share of time with none running.
    TimeEmpty,
    /// Sinks: mean time from creation to arrival, over the entities that arrived. Entities still
    /// inside the model at the end (see [`Metric::WorkInProgress`]) are left out, so when work
    /// piles up the mean is biased low.
    MeanTimeInSystem,
    /// Sinks that report time in system ([`stochcraft_model::TimeInSystem`]): the median of the
    /// times from creation to arrival of the entities that arrived in the measured window (Hyndman
    /// and Fan's type 7 sample quantile), counting only the calendar's active time when it names
    /// one. Entities still inside the model at the end are left out (censored), so with work
    /// piling up it is biased low: stop the run once all are done.
    TimeInSystemP50,
    /// Sinks that report time in system: the 90th percentile, as [`Metric::TimeInSystemP50`].
    TimeInSystemP90,
    /// Sinks that report time in system: the 95th percentile, as [`Metric::TimeInSystemP50`].
    TimeInSystemP95,
    /// Sinks that report time in system with a target: the share of the entities that arrived
    /// whose time in system (working time, with a calendar) was at most the target. Entities
    /// still inside at the end are left out, as for [`Metric::TimeInSystemP50`].
    WithinTargetShare,
    /// Servers and delays sending to a finite buffer: mean time an entity that left waited,
    /// after its service or delay, for room in the next buffer (zero when there was room).
    MeanBlockedTime,
    /// A conveyor's mean time from an item getting on until it has left its end, waiting at the
    /// end included.
    MeanTimeOn,
    /// Servers sending to a finite buffer: time-average fraction of units blocked (holding a
    /// served entity while the next buffer is full).
    BlockingProbability,
    /// Entities lost. Servers with a finite buffer: arrivals from sources turned away because
    /// the buffer was full (these never entered); with a way out for those turned away, every
    /// entity turned away, from a source or any other element, each time it is (it takes that
    /// way rather than leave the model or wait). Sources sending to a finite buffer: their
    /// arrivals lost that way (these entered, but never left), so one lost arrival counts at
    /// both. Exclusive gateways: entities for which no condition held and there was no default
    /// connection, which leave the model there.
    Lost,
    /// Servers with a finite buffer: the fraction of arrivals lost (lost over lost plus
    /// entered): of the attempts to get in, with a way out for those turned away.
    LossProbability,
    /// Servers with a patience: entities that gave up, counted once each as they give up
    /// (waiting, or in transfer here when the transfer ends; with patience until done, in
    /// service or held blocked after it, at the deadline). They do not count as left, so every
    /// server balances: entered = left + lost + abandoned + still inside, except that an entity
    /// that gave up in service counts as abandoned and as inside until its unit discards it.
    Abandoned,
    /// Servers with a patience: the share of entities that gave up, abandoned over abandoned
    /// plus left.
    AbandonedShare,
    /// Servers with a patience: the mean time those that gave up had been here when they did
    /// (their patience), from entering, transfer included.
    AbandonedWait,
    /// Servers with balking: arrivals that did not join the queue, counted each time (so with
    /// retries it counts attempts). They never enter, so every server still balances.
    Balked,
    /// Servers with balking: the share of arrivals that balked, balked over balked plus lost
    /// (turned away) plus entered.
    BalkedShare,
    /// Servers with patience until done, or a health check or a shift's end that retries the job
    /// under way: the service time (the time drawn for the job, and its setup) spent on jobs
    /// whose entity gave up before they were done, and the part of a job done before its unit
    /// was taken out or went off shift (the entity starts afresh), in time units.
    Wasted,
    /// Servers with patience until done, or a health check or a shift's end that retries:
    /// [`Metric::Wasted`] over the time the units spent processing and setting up.
    WastedShare,
    /// Servers with a health check: units taken out of service by a failed check, each time
    /// counted.
    TakenOut,
    /// Servers with a health check: time-average number of units in service (not failed or
    /// under repair, not out restarting, and not off shift).
    MeanInService,
    /// Servers whose units fail: time-average fraction of units up (not failed or under
    /// repair).
    Availability,
    /// Servers whose units follow a calendar, or that have a power: time-average fraction of
    /// units off shift. A unit is in exactly one state at a time, the first that applies of
    /// failed (or under repair), processing, blocked, off shift and starved: off shift means
    /// only idle because the calendar has the units unavailable. A job that runs on into a
    /// break, or resumes off shift after a repair, is processing; a finished entity held
    /// during a break is blocked.
    TimeOffShift,
    /// Servers: time-average fraction of units processing (serving an entity, in a
    /// break too, and not failed).
    TimeProcessing,
    /// Servers: time-average fraction of units starved (idle, on shift and up).
    TimeStarved,
    /// Servers that send to a finite buffer or across a transfer (all with a power):
    /// time-average fraction of units blocked (holding a finished entity
    /// while the next buffer is full, or through a transfer to the next element, in a break too;
    /// not failed). Unlike [`Metric::BlockingProbability`], a failed unit holding an entity is
    /// not counted as blocked.
    TimeBlocked,
    /// Servers with breakdowns (all with a power): time-average fraction of units failed or under repair; the
    /// complement of [`Metric::Availability`].
    TimeFailed,
    /// Servers with a health check: time-average fraction of units out of service restarting
    /// after a failed check (not counting those that fail meanwhile, which are failed).
    TimeRestarting,
    /// Servers that set up (a setup before every job, or changeovers): time-average fraction of
    /// units setting up. Their utilisation includes it (a unit setting up holds its part).
    TimeSetup,
    /// Servers: ISO 22400-2's availability, the time producing over the time planned to be
    /// busy: [`Metric::TimeProcessing`] over one less [`Metric::TimeOffShift`] (planned
    /// downtime). Setups, failures, starving and blocking all lower it. Unlike
    /// [`Metric::Availability`], which only failures lower.
    OeeAvailability,
    /// Servers with a planned run time per item: ISO 22400-2's effectiveness, the planned run
    /// time per item times the items produced (jobs finished, including any still held while
    /// blocked) over the time producing. Below 1 when jobs take longer than planned.
    OeeEffectiveness,
    /// Servers that set up: ISO 22400-2's setup ratio, the time setting up over the time
    /// setting up and producing.
    SetupRatio,
    /// Servers, when the model marks scrap or rework: ISO 22400-2's quality ratio, the good
    /// quantity over the produced quantity (jobs finished, each pass counted). The good
    /// quantity is taken as what was produced less what was scrapped or sent to rework, charged
    /// to this server (see [`stochcraft_model::Scrap`]).
    QualityRatio,
    /// Servers, when the model marks scrap or rework: ISO 22400-2's scrap ratio, the scrap
    /// quantity charged to this server over its produced quantity.
    ScrapRatio,
    /// Servers, when the model marks scrap or rework: ISO 22400-2's rework ratio, the rework
    /// quantity charged to this server over its produced quantity.
    ReworkRatio,
    /// Servers with a planned run time per item: ISO 22400-2's OEE index, availability times
    /// effectiveness times the quality ratio, which counts as 1 when the model marks no scrap
    /// or rework.
    Oee,
    /// Sinks with a demand: takt, the time available over the measured window (or that of the
    /// demand's calendar in it) divided by the demand over it, in time units per part.
    Takt,
    /// Sinks with a demand: the demand over the measured window, in parts (a share of a day,
    /// week or shift counting by its share).
    Demand,
    /// Sinks with a demand: the parts that arrived over the demand, as a share (1 or more: the
    /// demand is met).
    DemandMet,
    /// Servers, when any sink has a demand: the time each part takes the server, set up and
    /// processing, over its units (so 2 units halve it), in time units: what to compare with
    /// takt.
    CycleTime,
    /// Servers with a power: energy used in the measured window, in kilowatt-hours: each
    /// state's power times the exact time the units spent in it, cut at the end of the warm-up
    /// and at the end of the run.
    Energy,
    /// Sinks, when any server has a power: the energy of every server with a power over the
    /// measured window, divided by the entities that reached this sink in it, in kilowatt-hours
    /// each. A replication in which none reached it has no value (never 0), so the summary is
    /// the mean of the ratios of the replications that have one, and its `n` says how many.
    SpecificEnergy,
    /// Tasks, delays and batches with starting contents ([`stochcraft_model::Model::starting`]):
    /// the entities placed inside as the replication started. They count in
    /// [`Metric::Entered`] too, as entering at time 0. Reported only where some were placed in
    /// the measured window: with a warm-up, those still inside when it ends count as inside at
    /// its end, like any other, and none were placed after it.
    Started,
}

impl Metric {
    pub const ALL: [Metric; 50] = [
        Metric::Entered,
        Metric::Left,
        Metric::MeanQueueLength,
        Metric::MeanWait,
        Metric::Utilisation,
        Metric::MeanContents,
        Metric::WorkInProgress,
        Metric::MeanWorkInProgress,
        Metric::TimeEmpty,
        Metric::MeanTimeInSystem,
        Metric::TimeInSystemP50,
        Metric::TimeInSystemP90,
        Metric::TimeInSystemP95,
        Metric::WithinTargetShare,
        Metric::MeanBlockedTime,
        Metric::MeanTimeOn,
        Metric::BlockingProbability,
        Metric::Lost,
        Metric::LossProbability,
        Metric::Abandoned,
        Metric::AbandonedShare,
        Metric::AbandonedWait,
        Metric::Balked,
        Metric::BalkedShare,
        Metric::Wasted,
        Metric::WastedShare,
        Metric::TakenOut,
        Metric::MeanInService,
        Metric::Availability,
        Metric::TimeOffShift,
        Metric::TimeProcessing,
        Metric::TimeStarved,
        Metric::TimeBlocked,
        Metric::TimeFailed,
        Metric::TimeRestarting,
        Metric::TimeSetup,
        Metric::OeeAvailability,
        Metric::OeeEffectiveness,
        Metric::SetupRatio,
        Metric::QualityRatio,
        Metric::ScrapRatio,
        Metric::ReworkRatio,
        Metric::Oee,
        Metric::Takt,
        Metric::Demand,
        Metric::DemandMet,
        Metric::CycleTime,
        Metric::Energy,
        Metric::SpecificEnergy,
        Metric::Started,
    ];

    /// The metric with this [`Metric::name`].
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == s)
    }

    /// A stable name for tables, files and agents.
    pub fn name(self) -> &'static str {
        match self {
            Metric::Entered => "entered",
            Metric::Left => "left",
            Metric::MeanQueueLength => "mean_queue_length",
            Metric::MeanWait => "mean_wait",
            Metric::Utilisation => "utilisation",
            Metric::MeanContents => "mean_contents",
            Metric::WorkInProgress => "work_in_progress",
            Metric::MeanWorkInProgress => "mean_work_in_progress",
            Metric::TimeEmpty => "time_empty",
            Metric::MeanTimeInSystem => "mean_time_in_system",
            Metric::TimeInSystemP50 => "time_in_system_p50",
            Metric::TimeInSystemP90 => "time_in_system_p90",
            Metric::TimeInSystemP95 => "time_in_system_p95",
            Metric::WithinTargetShare => "within_target_share",
            Metric::MeanBlockedTime => "mean_blocked_time",
            Metric::MeanTimeOn => "mean_time_on",
            Metric::BlockingProbability => "blocking_probability",
            Metric::Lost => "lost",
            Metric::LossProbability => "loss_probability",
            Metric::Abandoned => "abandoned",
            Metric::AbandonedShare => "abandoned_share",
            Metric::AbandonedWait => "abandoned_wait",
            Metric::Balked => "balked",
            Metric::BalkedShare => "balked_share",
            Metric::Wasted => "wasted",
            Metric::WastedShare => "wasted_share",
            Metric::TakenOut => "taken_out",
            Metric::MeanInService => "mean_in_service",
            Metric::Availability => "availability",
            Metric::TimeOffShift => "time_off_shift",
            Metric::TimeProcessing => "time_processing",
            Metric::TimeStarved => "time_starved",
            Metric::TimeBlocked => "time_blocked",
            Metric::TimeFailed => "time_failed",
            Metric::TimeRestarting => "time_restarting",
            Metric::TimeSetup => "time_setup",
            Metric::OeeAvailability => "oee_availability",
            Metric::OeeEffectiveness => "oee_effectiveness",
            Metric::SetupRatio => "setup_ratio",
            Metric::QualityRatio => "quality_ratio",
            Metric::ScrapRatio => "scrap_ratio",
            Metric::ReworkRatio => "rework_ratio",
            Metric::Oee => "oee",
            Metric::Takt => "takt",
            Metric::Demand => "demand",
            Metric::DemandMet => "demand_met",
            Metric::CycleTime => "cycle_time",
            Metric::Energy => "energy",
            Metric::SpecificEnergy => "specific_energy",
            Metric::Started => "started",
        }
    }
}

/// How a metric reads: `Time` takes the model's time unit, `Share` is a fraction shown as a
/// percentage (and judged in percentage points).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Count,
    Time,
    Share,
    Items,
    /// Kilowatt-hours.
    Energy,
}

/// The unit of metric `name` (its name in the results, such as `mean_wait`), whatever the kind of
/// element (a conveyor's `blocking_probability` is a share of time, another's a share of units).
pub fn unit(name: &str) -> Unit {
    match name {
        "mean_queue_length"
        | "mean_contents"
        | "work_in_progress"
        | "mean_work_in_progress"
        | "mean_in_service" => Unit::Items,
        "mean_wait"
        | "mean_time_in_system"
        | "time_in_system_p50"
        | "time_in_system_p90"
        | "time_in_system_p95"
        | "mean_blocked_time"
        | "mean_time_on"
        | "abandoned_wait"
        | "wasted"
        | "takt"
        | "cycle_time" => Unit::Time,
        "utilisation"
        | "blocking_probability"
        | "loss_probability"
        | "abandoned_share"
        | "balked_share"
        | "wasted_share"
        | "availability"
        | "time_off_shift"
        | "time_processing"
        | "time_starved"
        | "time_blocked"
        | "time_failed"
        | "time_restarting"
        | "time_setup"
        | "oee_availability"
        | "oee_effectiveness"
        | "setup_ratio"
        | "quality_ratio"
        | "scrap_ratio"
        | "rework_ratio"
        | "oee"
        | "demand_met"
        | "within_target_share"
        | "time_empty" => Unit::Share,
        "energy" | "specific_energy" => Unit::Energy,
        _ => Unit::Count,
    }
}

/// The problems with the model's headline ([`stochcraft_model::Headline`]) that need the
/// results' names and kinds, which [`Model::validate`] cannot know: a warning for each term whose
/// metric is no [`Metric`] (the results then say why the headline cannot be worked out), and an
/// error for each term whose metric is of another [`Unit`] than the first term's (a share and a
/// count, a time and a count…), since their sum means nothing. A term for a block the model does
/// not have is [`Model::validate`]'s. [`compile`] reports these with the rest, as does the
/// engine's check of the model.
pub fn headline_problems(model: &Model) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let Some(h) = &model.experiment.headline else {
        return out;
    };
    if model.is_monte_carlo() || model.is_agents() {
        return out;
    }
    // A kind is its unit and whether it is per item: energy (kWh) and energy per item (kWh an
    // item) share a unit but not a dimension.
    let mut first: Option<(&stochcraft_model::HeadlineTerm, (Unit, bool))> = None;
    for term in &h.terms {
        if Metric::from_name(&term.metric).is_none() {
            out.push(Diagnostic {
                severity: Severity::Warning,
                at: Some(term.element.clone()),
                problem: Problem::HeadlineUnknownMetric {
                    metric: term.metric.clone(),
                },
            });
            continue;
        }
        let kind = (unit(&term.metric), term.metric == "specific_energy");
        match first {
            None => first = Some((term, kind)),
            Some((lead, lead_kind)) if lead_kind != kind => out.push(Diagnostic {
                severity: Severity::Error,
                at: Some(term.element.clone()),
                problem: Problem::HeadlineMixedUnits {
                    metric: term.metric.clone(),
                    other: lead.element.clone(),
                    other_metric: lead.metric.clone(),
                },
            }),
            Some(_) => {}
        }
    }
    out
}

/// The most bins a [`Histogram`] has.
pub const HISTOGRAM_BINS: usize = 20;

/// Values within this share of the largest of them count as equal when binning: float noise in
/// a time measured as a difference of two clock readings must not spread one value over bins.
const HISTOGRAM_TOLERANCE: f64 = 1e-9;

/// Counts of values in equal bins: bin `i` holds the values from `start + i * width` up to (not
/// including, except the last bin) `start + (i + 1) * width`.
#[derive(Debug, Clone, PartialEq)]
pub struct Histogram {
    pub start: f64,
    /// The bins' width: 0 when all the values are equal (one bin).
    pub width: f64,
    pub counts: Vec<u64>,
}

impl Histogram {
    /// `HISTOGRAM_BINS` equal bins from the smallest to the largest of `values` (one bin when
    /// they are all equal); `None` when there are none.
    pub fn of(values: &[f64]) -> Option<Self> {
        let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if values.is_empty() || !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        Some(Self::binned(
            lo,
            hi,
            values.iter().map(|v| (*v, 1)),
            values.len() as u64,
        ))
    }

    /// The histogram of `items` (value, count) between `lo` and `hi`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn binned(lo: f64, hi: f64, items: impl Iterator<Item = (f64, u64)>, total: u64) -> Self {
        if hi - lo <= HISTOGRAM_TOLERANCE * hi.abs().max(lo.abs()).max(1e-300) {
            return Self {
                start: lo,
                width: 0.0,
                counts: vec![total],
            };
        }
        let width = (hi - lo) / HISTOGRAM_BINS as f64;
        let mut counts = vec![0u64; HISTOGRAM_BINS];
        for (v, n) in items {
            let i = (((v - lo) / width) as usize).min(HISTOGRAM_BINS - 1);
            counts[i] += n;
        }
        Self {
            start: lo,
            width,
            counts,
        }
    }

    /// The number of values.
    pub fn total(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// The histograms added together on common bins, each of another's counts placed by the
    /// middle of its bin; `None` when there are none.
    pub fn merge(parts: &[Histogram]) -> Option<Self> {
        let lo = parts.iter().map(|h| h.start).fold(f64::INFINITY, f64::min);
        let hi = parts
            .iter()
            .map(|h| h.start + h.width * h.counts.len() as f64)
            .fold(f64::NEG_INFINITY, f64::max);
        if parts.is_empty() || !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        let total = parts.iter().map(Histogram::total).sum();
        let items = parts.iter().flat_map(|h| {
            h.counts
                .iter()
                .enumerate()
                .map(move |(i, n)| (h.start + h.width * (i as f64 + 0.5), *n))
        });
        Some(Self::binned(lo, hi, items, total))
    }
}

/// Statistics for one element over the reporting period of one replication.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementReport {
    pub id: ElementId,
    pub name: String,
    /// The element's kind: its `ElementKind` name (`source`, `server`, `shared_task`, `delay`,
    /// `sink`, `exclusive_gateway`, `parallel_gateway`, `batch` or `unbatch`), or `resource` for a
    /// pool's report.
    pub kind: &'static str,
    pub entered: u64,
    pub left: u64,
    pub mean_queue_length: Option<f64>,
    pub mean_wait: Option<f64>,
    pub utilisation: Option<f64>,
    pub mean_contents: Option<f64>,
    /// [`Metric::WorkInProgress`]: entities inside at the end.
    pub work_in_progress: Option<u64>,
    /// [`Metric::MeanWorkInProgress`]: the time-average number inside.
    pub mean_work_in_progress: Option<f64>,
    /// [`Metric::TimeEmpty`]: the share of time with nothing inside.
    pub time_empty: Option<f64>,
    pub mean_time_in_system: Option<f64>,
    /// Sinks that report time in system: [`Metric::TimeInSystemP50`], [`Metric::TimeInSystemP90`]
    /// and [`Metric::TimeInSystemP95`], and with a target [`Metric::WithinTargetShare`] (`None`
    /// elsewhere, and where no entity arrived).
    pub time_in_system_p50: Option<f64>,
    pub time_in_system_p90: Option<f64>,
    pub time_in_system_p95: Option<f64>,
    pub within_target_share: Option<f64>,
    /// Only where a finite buffer is involved (`None` otherwise, so models without one report
    /// as before): see [`Metric::MeanBlockedTime`] and the metrics after it. `lost` is also
    /// reported by every exclusive gateway, buffer or not.
    pub mean_blocked_time: Option<f64>,
    /// A conveyor's mean time on it ([`Metric::MeanTimeOn`]).
    pub mean_time_on: Option<f64>,
    /// A conveyor's items' times on it, in [`HISTOGRAM_BINS`] equal bins (the dashboard's).
    pub time_on_histogram: Option<Histogram>,
    pub blocking_probability: Option<f64>,
    /// Servers whose units fail: [`Metric::Availability`].
    pub availability: Option<f64>,
    /// Servers whose units follow a calendar: [`Metric::TimeOffShift`].
    pub time_off_shift: Option<f64>,
    /// Servers: [`Metric::TimeProcessing`] and the other states that can happen to them;
    /// servers with a power: all of them, and [`Metric::Energy`].
    pub time_processing: Option<f64>,
    pub time_starved: Option<f64>,
    pub time_blocked: Option<f64>,
    pub time_failed: Option<f64>,
    /// Servers that set up: [`Metric::TimeSetup`].
    pub time_setup: Option<f64>,
    /// Servers: [`Metric::OeeAvailability`].
    pub oee_availability: Option<f64>,
    /// Servers with a planned run time per item: [`Metric::OeeEffectiveness`].
    pub oee_effectiveness: Option<f64>,
    /// Servers that set up: [`Metric::SetupRatio`].
    pub setup_ratio: Option<f64>,
    /// Servers, when the model marks scrap or rework: [`Metric::QualityRatio`].
    pub quality_ratio: Option<f64>,
    /// Servers, when the model marks scrap or rework: [`Metric::ScrapRatio`].
    pub scrap_ratio: Option<f64>,
    /// Servers, when the model marks scrap or rework: [`Metric::ReworkRatio`].
    pub rework_ratio: Option<f64>,
    /// Servers with a planned run time per item: [`Metric::Oee`].
    pub oee: Option<f64>,
    /// Sinks with a demand: [`Metric::Takt`], [`Metric::Demand`] and [`Metric::DemandMet`].
    pub takt: Option<f64>,
    pub demand: Option<f64>,
    pub demand_met: Option<f64>,
    /// Servers, when any sink has a demand: [`Metric::CycleTime`].
    pub cycle_time: Option<f64>,
    pub energy: Option<f64>,
    /// Sinks, when any server has a power: [`Metric::SpecificEnergy`].
    pub specific_energy: Option<f64>,
    pub lost: Option<u64>,
    pub loss_probability: Option<f64>,
    /// Servers with a patience: [`Metric::Abandoned`], [`Metric::AbandonedShare`] and
    /// [`Metric::AbandonedWait`].
    pub abandoned: Option<u64>,
    pub abandoned_share: Option<f64>,
    pub abandoned_wait: Option<f64>,
    /// Servers with balking: [`Metric::Balked`] and [`Metric::BalkedShare`].
    pub balked: Option<u64>,
    pub balked_share: Option<f64>,
    /// Servers with patience until done, or a health check or a shift's end that retries:
    /// [`Metric::Wasted`] and [`Metric::WastedShare`].
    pub wasted: Option<f64>,
    pub wasted_share: Option<f64>,
    /// Servers with a health check: [`Metric::TakenOut`], [`Metric::MeanInService`] and
    /// [`Metric::TimeRestarting`].
    pub taken_out: Option<u64>,
    pub mean_in_service: Option<f64>,
    pub time_restarting: Option<f64>,
    /// For each property the element assigns, in the element's order, then each its decision
    /// table writes that it does not assign itself: the mean of the values it assigned (`None`
    /// when it assigned none, or the property holds text). A decision's null result assigns
    /// nothing.
    pub properties: Vec<(String, Option<f64>)>,
    /// Not metrics, but what the behaviour checks ([`checks`]) need: the entities inside the
    /// element when the statistics started (0, or those inside as the warm-up ended) and at
    /// the end (0 for a pool).
    pub inside_at_start: u64,
    pub inside_at_end: u64,
    /// Servers with patience until done, for the behaviour checks: of those inside at the start
    /// and at the end, the entities that had given up during their job (counted as abandoned
    /// then, a stand-in taking their way out) while their unit carried on with it.
    pub given_up_inside: [u64; 2],
    /// For the behaviour checks: entities that had left this element by a way marked for those
    /// giving up, balking or turned away and were waiting for room on it, counted inside
    /// neither element, at the start and at the end.
    pub leaving: [u64; 2],
    /// Servers, shared tasks and delays, for the behaviour checks: the time entities spent
    /// inside over the measured window, from the times each came in and went out (those inside
    /// at its start from then, those inside at its end until then), apart from the counts of
    /// entities inside that give [`Metric::MeanWorkInProgress`].
    pub time_inside: Option<f64>,
    /// Servers whose units go off shift, for the behaviour checks: the time-average number of
    /// units on shift (those finishing a job after their shift included), which their
    /// [`Metric::Utilisation`] is over.
    pub on_shift: Option<f64>,
    /// Blocks with starting contents: [`Metric::Started`], the entities placed inside as the
    /// replication started (`None` where none were placed in the measured window). They are
    /// part of `entered`.
    pub started: Option<u64>,
}

impl ElementReport {
    /// The value of `metric`, if this element reports it.
    pub fn metric(&self, metric: Metric) -> Option<f64> {
        match metric {
            Metric::Entered => Some(self.entered as f64),
            Metric::Left => Some(self.left as f64),
            Metric::MeanQueueLength => self.mean_queue_length,
            Metric::MeanWait => self.mean_wait,
            Metric::Utilisation => self.utilisation,
            Metric::MeanContents => self.mean_contents,
            Metric::WorkInProgress => self.work_in_progress.map(|n| n as f64),
            Metric::MeanWorkInProgress => self.mean_work_in_progress,
            Metric::TimeEmpty => self.time_empty,
            Metric::MeanTimeInSystem => self.mean_time_in_system,
            Metric::TimeInSystemP50 => self.time_in_system_p50,
            Metric::TimeInSystemP90 => self.time_in_system_p90,
            Metric::TimeInSystemP95 => self.time_in_system_p95,
            Metric::WithinTargetShare => self.within_target_share,
            Metric::MeanBlockedTime => self.mean_blocked_time,
            Metric::MeanTimeOn => self.mean_time_on,
            Metric::BlockingProbability => self.blocking_probability,
            Metric::Lost => self.lost.map(|n| n as f64),
            Metric::LossProbability => self.loss_probability,
            Metric::Abandoned => self.abandoned.map(|n| n as f64),
            Metric::AbandonedShare => self.abandoned_share,
            Metric::AbandonedWait => self.abandoned_wait,
            Metric::Balked => self.balked.map(|n| n as f64),
            Metric::BalkedShare => self.balked_share,
            Metric::Wasted => self.wasted,
            Metric::WastedShare => self.wasted_share,
            Metric::TakenOut => self.taken_out.map(|n| n as f64),
            Metric::MeanInService => self.mean_in_service,
            Metric::Availability => self.availability,
            Metric::TimeOffShift => self.time_off_shift,
            Metric::TimeProcessing => self.time_processing,
            Metric::TimeStarved => self.time_starved,
            Metric::TimeBlocked => self.time_blocked,
            Metric::TimeFailed => self.time_failed,
            Metric::TimeRestarting => self.time_restarting,
            Metric::TimeSetup => self.time_setup,
            Metric::OeeAvailability => self.oee_availability,
            Metric::OeeEffectiveness => self.oee_effectiveness,
            Metric::SetupRatio => self.setup_ratio,
            Metric::QualityRatio => self.quality_ratio,
            Metric::ScrapRatio => self.scrap_ratio,
            Metric::ReworkRatio => self.rework_ratio,
            Metric::Oee => self.oee,
            Metric::Takt => self.takt,
            Metric::Demand => self.demand,
            Metric::DemandMet => self.demand_met,
            Metric::CycleTime => self.cycle_time,
            Metric::Energy => self.energy,
            Metric::SpecificEnergy => self.specific_energy,
            Metric::Started => self.started.map(|n| n as f64),
        }
    }
}

/// The results of one replication.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub warmup: f64,
    /// The time statistics were collected over: from the warm-up to the time limit, or to the
    /// stop (0 if the run stopped during the warm-up, when the statistics are from time 0).
    pub duration: f64,
    /// In model order.
    pub elements: Vec<ElementReport>,
    /// When the model's stop condition was met, ending the run; `None` if it ran to its time
    /// limit (or has none). A time to an event, from time 0.
    pub stopped_at: Option<f64>,
    /// The span the element statistics actually cover: from the warm-up's end (0 with no
    /// warm-up, or when the run stopped before the warm-up ended) to the run's end.
    pub measured_from: f64,
    pub measured_to: f64,
    /// Whether the statistics come from after the warm-up: true unless the run stopped before
    /// the warm-up ended, when they come from the warm-up alone and [`summarise`] leaves them
    /// out.
    pub after_warmup: bool,
    /// The values recorded at fixed times, when asked for ([`Compiled::record_every`]).
    pub recording: Option<Recording>,
    /// The bytes it read from a file of random bytes (0 when its numbers are pseudo-random).
    pub random_bytes: u64,
}

impl Report {
    /// The element with this id.
    pub fn element(&self, id: &str) -> Option<&ElementReport> {
        self.elements.iter().find(|e| e.id.as_str() == id)
    }
}

/// One element's results across replications.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementSummary {
    pub id: ElementId,
    pub name: String,
    pub kind: &'static str,
    /// Each metric the element reports, in [`Metric::ALL`] order.
    pub metrics: Vec<(Metric, Summary)>,
    /// The mean value assigned to each property, as in [`ElementReport::properties`].
    pub properties: Vec<(String, Summary)>,
    /// Each metric's value in every replication, in replication order (`None` where a
    /// replication had none), in the order of `metrics`: the distribution behind the summary.
    pub samples: Vec<(Metric, Vec<Option<f64>>)>,
    /// A conveyor's items' times on it, over the replications that are used, merged onto common
    /// bins ([`Histogram::merge`]); `None` for other elements and conveyors no item left.
    pub time_on_histogram: Option<Histogram>,
}

impl ElementSummary {
    /// `metric`'s value in each replication, in replication order.
    pub fn samples(&self, metric: Metric) -> Option<&[Option<f64>]> {
        self.samples
            .iter()
            .find(|(m, _)| *m == metric)
            .map(|(_, v)| v.as_slice())
    }

    pub fn metric(&self, metric: Metric) -> Option<&Summary> {
        self.metrics
            .iter()
            .find(|(m, _)| *m == metric)
            .map(|(_, s)| s)
    }
}

/// The results of an experiment: a confidence interval per element and metric.
#[derive(Debug, Clone, PartialEq)]
pub struct ExperimentSummary {
    pub replications: u64,
    pub elements: Vec<ElementSummary>,
    /// How many replications met the model's stop condition before their time limit, and the
    /// time they met it (over those only, so biased low when some did not: the distribution of
    /// [`Report::stopped_at`], with those censored at the limit, is the full picture). `None`
    /// when none met it, or there is none.
    pub stopped: Option<(u64, Summary)>,
    /// When each replication met the stop condition, in replication order (`None`: it did
    /// not, or there is none).
    pub stop_times: Vec<Option<f64>>,
    /// What each replication measured, in replication order.
    pub measured: Vec<Measured>,
    /// Results over time, when the replications recorded them ([`Compiled::record_every`]).
    pub series: Option<Series>,
}

/// The span one replication's statistics cover, and whether they are used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub from: f64,
    pub to: f64,
    /// False when the replication stopped before its warm-up ended: its statistics are all
    /// from the warm-up, so [`summarise`] leaves them out (its stop time still counts).
    pub used: bool,
}

impl ExperimentSummary {
    /// The mean time measured over the replications whose statistics are used; `None` when
    /// none is.
    pub fn mean_measured(&self) -> Option<f64> {
        let used: Vec<f64> = self
            .measured
            .iter()
            .filter(|m| m.used)
            .map(|m| m.to - m.from)
            .collect();
        (!used.is_empty()).then(|| used.iter().sum::<f64>() / used.len() as f64)
    }
}

impl ExperimentSummary {
    pub fn get(&self, id: &str, metric: Metric) -> Option<&Summary> {
        self.elements
            .iter()
            .find(|e| e.id.as_str() == id)?
            .metric(metric)
    }
}

/// Summarises replication reports of the same model (as [`Compiled::run`] returns them, in any
/// order). A metric is left out of an element when no replication reported a value for it, for
/// example the mean wait of a server that no entity reached. Replications without a value are
/// left out of that metric's summary, so its `n` can be less than the number of replications,
/// and differ from metric to metric.
///
/// A replication that stopped before its warm-up ended ([`Report::after_warmup`] false) has
/// statistics from the warm-up alone, which describe the start-up rather than the system: they
/// are left out of every metric and property (as `None` in the samples), and only its stop time
/// counts. [`run_warnings`] says so.
///
/// The intervals are 95%; [`summarise_at`] gives them at another level.
pub fn summarise(reports: &[Report]) -> ExperimentSummary {
    summarise_at(reports, stochcraft_stats::critical::DEFAULT_LEVEL)
}

/// [`summarise`] with every interval at confidence `level` (0.90 for 90%,
/// [`Summary::at`]); at 0.95 exactly [`summarise`].
pub fn summarise_at(reports: &[Report], level: f64) -> ExperimentSummary {
    let elements = reports.first().map_or_else(Vec::new, |first| {
        first
            .elements
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut samples = Vec::new();
                let metrics = Metric::ALL
                    .iter()
                    .filter_map(|&m| {
                        let each: Vec<Option<f64>> = reports
                            .iter()
                            .map(|r| r.elements.get(i).filter(|_| r.after_warmup)?.metric(m))
                            .collect();
                        let values: Vec<f64> = each.iter().flatten().copied().collect();
                        let s = Summary::at(&values, level)?;
                        samples.push((m, each));
                        Some((m, s))
                    })
                    .collect();
                let properties = e
                    .properties
                    .iter()
                    .enumerate()
                    .filter_map(|(j, (name, _))| {
                        let values: Vec<f64> = reports
                            .iter()
                            .filter(|r| r.after_warmup)
                            .filter_map(|r| r.elements.get(i)?.properties.get(j)?.1)
                            .collect();
                        Summary::at(&values, level).map(|s| (name.clone(), s))
                    })
                    .collect();
                let histograms: Vec<Histogram> = reports
                    .iter()
                    .filter(|r| r.after_warmup)
                    .filter_map(|r| r.elements.get(i)?.time_on_histogram.clone())
                    .collect();
                ElementSummary {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    kind: e.kind,
                    metrics,
                    properties,
                    samples,
                    time_on_histogram: Histogram::merge(&histograms),
                }
            })
            .collect()
    });
    let times: Vec<f64> = reports.iter().filter_map(|r| r.stopped_at).collect();
    ExperimentSummary {
        replications: reports.len() as u64,
        elements,
        stopped: Summary::at(&times, level).map(|s| (times.len() as u64, s)),
        stop_times: reports.iter().map(|r| r.stopped_at).collect(),
        measured: reports
            .iter()
            .map(|r| Measured {
                from: r.measured_from,
                to: r.measured_to,
                used: r.after_warmup,
            })
            .collect(),
        series: summarise_series(reports, level),
    }
}

/// A server busy at least this share of the time its units were up is saturated: with a queue
/// that does not empty, it is working flat out ([`run_warnings`]).
///
/// Chosen with the backlog thresholds below so that stable queues stay quiet. Measured
/// (4 to 10 replications each): the committed models' servers are busy at most 0.75 (mm1.bpmn;
/// the others 0.11 to 0.21; the BPSim reference models have no servers), and stable M/M/1
/// queues at 0.75 and 0.9 over 20,000 time units stay below it (one at 0.98 reaches it, and the
/// backlog test keeps it quiet); an M/M/1 with 12.5% or 50% more work than capacity is busy
/// more than 0.999.
pub const SATURATED_UTILISATION: f64 = 0.98;

/// The fewest entities that must still be waiting at a saturated server at the end, on
/// average, for [`run_warnings`] to call its queue growing: a handful waiting says nothing.
pub const BACKLOG_MIN: f64 = 10.0;

/// The backlog, as a share of the entities that left the server during the run, from which
/// [`run_warnings`] calls its queue growing. A stable queue holds what arrives in about one
/// mean time through it (Little's law), a small share of a run many times longer: a share of
/// 0.05 means entities wait a twentieth of the whole run, which a stable queue in a run long
/// enough to measure it does not do. Measured: the committed models end with at most 0.03% of
/// their departures still waiting (mm1.bpmn: 3.7 of 14,970); an M/M/1 with 12.5% more work
/// than capacity, over 3,000 time units after a warm-up of 1,000, ends with about 19%. A queue
/// at exactly its capacity (load 1, about 3% here) is not called growing: it has no steady
/// state either, but its backlog grows only as the square root of the run length.
pub const BACKLOG_SHARE: f64 = 0.05;

/// Warnings about a run's results (`model`'s, summarised in `summary`) that only the run can
/// show, in the same form as [`Model::validate`]'s:
///
/// - Replications that stopped before the warm-up ended
///   ([`stochcraft_model::Problem::EndedInWarmup`]).
/// - A server with no steady state ([`stochcraft_model::Problem::NoSteadyState`]): busy at least
///   [`SATURATED_UTILISATION`] of the time its units were up, with at least [`BACKLOG_MIN`]
///   entities, and at least [`BACKLOG_SHARE`] of those that left, still waiting at the end
///   (means across replications). The backlog is what was inside beyond the server's units,
///   so it never counts entities in service. Only servers with an unlimited queue are judged: a
///   finite buffer loses arrivals instead of growing, and tasks with shared resources report no
///   utilisation of their own.
/// - A run with one replication ([`stochcraft_model::Problem::OneReplication`]).
/// - A run with no stop condition and no warm-up whose replications recorded results over time
///   ([`Compiled::record_every`]), in which MSER-5 finds a start-up at some task that moves its
///   mean number inside by more than chance ([`stochcraft_model::Problem::NoWarmup`]; see
///   [`series::WarmupSuggestion`]): the latest such task's.
pub fn run_warnings(model: &Model, summary: &ExperimentSummary) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    if summary.replications == 1 {
        out.push(Diagnostic {
            severity: Severity::Warning,
            at: None,
            problem: Problem::OneReplication,
        });
    }
    let x = &model.experiment;
    let suggested = summary.series.as_ref().and_then(|s| s.warmup.as_ref());
    if let Some(w) = suggested.filter(|_| x.stop.is_none() && x.warmup <= 0.0) {
        // The latest start-up that matters; one too long to place counts as the latest.
        let worst = w.elements.iter().filter(|e| e.matters()).max_by(|a, b| {
            let t = |e: &series::ElementWarmup| e.warmup.unwrap_or(f64::INFINITY);
            t(a).total_cmp(&t(b))
        });
        if let Some(e) = worst {
            out.push(Diagnostic {
                severity: Severity::Warning,
                at: Some(e.id.clone()),
                problem: Problem::NoWarmup {
                    warmup: e.warmup,
                    shift: e.shift.map_or(0.0, |s| s.mean),
                    unit: x.time_unit.bpsim_name(),
                },
            });
        }
    }
    let unused = summary.measured.iter().filter(|m| !m.used).count() as u64;
    if unused > 0 {
        out.push(Diagnostic {
            severity: Severity::Warning,
            at: None,
            problem: Problem::EndedInWarmup {
                replications: unused,
                of: summary.measured.len() as u64,
            },
        });
    }
    for e in &summary.elements {
        let Some(
            kind @ ElementKind::Server {
                queue_capacity: None,
                ..
            },
        ) = model.element(&e.id).map(|x| &x.kind)
        else {
            continue;
        };
        let mean = |m: Metric| e.metric(m).map(|s| s.mean);
        let (Some(busy), Some(inside), Some(left)) = (
            mean(Metric::Utilisation),
            mean(Metric::WorkInProgress),
            mean(Metric::Left),
        ) else {
            continue;
        };
        // Busy as a share of the time up and on shift, for servers whose units fail: the
        // utilisation is already over the units on shift.
        let up = mean(Metric::Availability).unwrap_or(1.0);
        let utilisation = if up > 0.0 && up < 1.0 {
            busy / up
        } else {
            busy
        };
        // Beyond every unit the server has (with shifts, the most on shift at once).
        let backlog = inside - f64::from(kind.most_units().unwrap_or(0));
        if utilisation >= SATURATED_UTILISATION
            && backlog >= BACKLOG_MIN
            && backlog >= BACKLOG_SHARE * left
        {
            out.push(Diagnostic {
                severity: Severity::Warning,
                at: Some(e.id.clone()),
                problem: Problem::NoSteadyState {
                    backlog,
                    left,
                    utilisation,
                },
            });
        }
    }
    out
}

/// An element added to a [`Builder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(usize);

/// Writes a [`Model`] from code. Each element's name is also its id, so names must be valid ids
/// (a letter or `_` first, then letters, digits, `.`, `-` or `_`) and unique; problems are
/// reported when the model is built or run.
#[derive(Debug, Clone, Default)]
pub struct Builder {
    elements: Vec<(String, ElementKind, Vec<Property>)>,
    /// `from` → `to`, with a probability and a condition; a later connection from the same
    /// element replaces the earlier one unless `from` is a gateway.
    connections: Vec<(BlockId, BlockId, Option<f64>, Option<String>)>,
    /// Bills of materials: how many entities a connection gives a parallel gateway.
    quantities: BTreeMap<(BlockId, BlockId), u32>,
    /// Connections whose entities are rework.
    reworks: BTreeSet<(BlockId, BlockId)>,
    /// Ways out for entities that give up, besides each server's ordinary one.
    abandoned: Vec<(BlockId, BlockId)>,
    /// Ways out for entities turned away, besides each server's ordinary one.
    turned_away: Vec<(BlockId, BlockId)>,
    /// Ways out for entities that balk, besides each server's ordinary one.
    balked: Vec<(BlockId, BlockId)>,
    /// Shared resource pools.
    pools: Vec<ResourcePool>,
    calendars: Vec<Calendar>,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, name: &str, kind: ElementKind) -> BlockId {
        self.elements.push((name.to_owned(), kind, Vec::new()));
        BlockId(self.elements.len() - 1)
    }

    /// Makes `block` set property `name` on every entity that enters it (or that it creates).
    pub fn property(
        &mut self,
        block: BlockId,
        name: &str,
        ty: Option<PropertyType>,
        value: PropertyValue,
    ) {
        if let Some((_, _, props)) = self.elements.get_mut(block.0) {
            props.push(Property {
                name: name.to_owned(),
                ty,
                value,
            });
        }
    }

    /// Creates entities with the given time between arrivals, up to `limit` if one is given.
    pub fn source(&mut self, name: &str, interarrival: Dist, limit: Option<u64>) -> BlockId {
        self.add(
            name,
            ElementKind::Source {
                interarrival,
                limit,
                idle_outside: false,
                timed: Vec::new(),
            },
        )
    }

    /// `capacity` identical units that each serve one entity at a time, first come first served,
    /// for a time drawn from `service`.
    pub fn server(&mut self, name: &str, capacity: u32, service: Dist) -> BlockId {
        self.add(
            name,
            ElementKind::Server {
                processing_by: None,
                capacity,
                service,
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
            },
        )
    }

    /// As [`Builder::server`], with a finite buffer: at most `queue_capacity` entities wait for
    /// a unit. When it is full, a server or delay sending here waits holding its entity
    /// (blocking after service) and a source loses its arrival.
    pub fn buffered_server(
        &mut self,
        name: &str,
        capacity: u32,
        service: Dist,
        queue_capacity: u32,
    ) -> BlockId {
        self.add(
            name,
            ElementKind::Server {
                processing_by: None,
                capacity,
                service,
                queue_capacity: Some(queue_capacity),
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
            },
        )
    }

    /// A pool of `quantity` identical units, playing `roles`, that shared tasks draw on. Its
    /// name is its id.
    pub fn pool(&mut self, name: &str, quantity: u32, roles: &[&str]) {
        self.pools.push(ResourcePool::new(
            ElementId::new(name).unwrap_or_else(|| ElementId::unchecked(name)),
            name,
            quantity,
            roles.iter().map(|r| (*r).to_owned()).collect(),
        ));
    }

    /// Makes server `block`'s units fail and be repaired.
    pub fn breakdown(&mut self, block: BlockId, breakdown: Breakdown) {
        if let Some((_, ElementKind::Server { breakdown: b, .. }, _)) =
            self.elements.get_mut(block.0)
        {
            *b = Some(breakdown);
        }
    }

    /// Gives server `block` a transfer time: each part takes a time drawn from `transfer` to
    /// get there, holding a sending server's unit meanwhile.
    pub fn transfer(&mut self, block: BlockId, transfer: Dist) {
        self.set_transfer(block, Transfer::holding(transfer));
    }

    /// Gives server `block` a minimum time in its buffer: each part takes a time drawn from
    /// `time` to get there, and a sending server's unit is free as soon as the part is in.
    pub fn min_stay(&mut self, block: BlockId, time: Dist) {
        self.set_transfer(
            block,
            Transfer {
                time,
                holds_sender: false,
            },
        );
    }

    fn set_transfer(&mut self, block: BlockId, transfer: Transfer) {
        if let Some((_, ElementKind::Server { transfer: t, .. }, _)) =
            self.elements.get_mut(block.0)
        {
            *t = Some(transfer);
        }
    }

    /// Makes server `block`'s units follow calendars: on shift while each calendar is active
    /// as `availability` says (the first active one applying), and as `available` says outside
    /// them.
    pub fn availability(&mut self, block: BlockId, available: bool, availability: &[(&str, bool)]) {
        if let Some((
            _,
            ElementKind::Server {
                available: a,
                availability: t,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *a = available;
            *t = availability
                .iter()
                .map(|(c, v)| Timed {
                    calendar: ElementId::unchecked(c),
                    value: *v,
                })
                .collect();
        }
    }

    /// Server `block`'s units while each calendar is active (the first active one applying),
    /// `outside` outside them: its timetable of units on shift. And what happens to a job under
    /// way on a unit that goes off shift.
    pub fn server_shifts(
        &mut self,
        block: BlockId,
        outside: u32,
        shifts: &[(&str, u32)],
        on_shift_end: OnShiftEnd,
    ) {
        if let Some((
            _,
            ElementKind::Server {
                capacity,
                shifts: s,
                on_shift_end: o,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *capacity = outside;
            *s = shifts
                .iter()
                .map(|(c, q)| Timed {
                    calendar: ElementId::unchecked(c),
                    value: *q,
                })
                .collect();
            *o = on_shift_end;
        }
    }

    /// Gives server `block` the power its units draw in each state, for energy results.
    pub fn power(&mut self, block: BlockId, power: Power) {
        if let Some((_, ElementKind::Server { power: p, .. }, _)) = self.elements.get_mut(block.0) {
            *p = Some(power);
        }
    }

    /// Gives server `block` a planned time to make one item, for the OEE results (its mean is
    /// the plan; it does not change the simulation).
    pub fn planned_run_time(&mut self, block: BlockId, planned: Dist) {
        if let Some((
            _,
            ElementKind::Server {
                planned_run_time: p,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *p = Some(planned);
        }
    }

    /// Gives server `block` a patience: entities that wait longer give up ([`Patience`]).
    pub fn patience(&mut self, block: BlockId, patience: Patience) {
        if let Some((_, ElementKind::Server { patience: p, .. }, _)) =
            self.elements.get_mut(block.0)
        {
            *p = Some(patience);
        }
    }

    /// Gives server `block` a health check: units taken out for a restart when too many wait
    /// ([`HealthCheck`]).
    pub fn health_check(&mut self, block: BlockId, check: HealthCheck) {
        if let Some((
            _,
            ElementKind::Server {
                health_check: h, ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *h = Some(check);
        }
    }

    /// Gives server `from` a second way out, to `to`, that the entities giving up take
    /// ([`Builder::patience`]); [`Builder::connect`] still sets its ordinary way out.
    pub fn abandoned(&mut self, from: BlockId, to: BlockId) {
        self.abandoned.push((from, to));
    }

    /// Gives server `from`, which has a finite waiting room ([`Builder::buffered_server`]), a
    /// second way out, to `to`, that the entities finding no room take at once;
    /// [`Builder::connect`] still sets its ordinary way out.
    pub fn turned_away(&mut self, from: BlockId, to: BlockId) {
        self.turned_away.push((from, to));
    }

    /// Gives server `block` balking: arrivals may not join its queue ([`Balking`]).
    pub fn balking(&mut self, block: BlockId, balking: Balking) {
        if let Some((_, ElementKind::Server { balking: b, .. }, _)) = self.elements.get_mut(block.0)
        {
            *b = Some(balking);
        }
    }

    /// Gives server `from`, which has balking ([`Builder::balking`]), a second way out, to `to`,
    /// that the entities not joining its queue take at once; [`Builder::connect`] still sets its
    /// ordinary way out.
    pub fn balked(&mut self, from: BlockId, to: BlockId) {
        self.balked.push((from, to));
    }

    /// Server `block`'s waiting room by timetable: at most `outside` waiting outside the
    /// calendars, and each calendar's number while it is active (the first active one
    /// applying). See [`QueueLimit::ByShift`].
    pub fn queue_by_shift(&mut self, block: BlockId, outside: u32, shifts: &[(&str, u32)]) {
        if let Some((
            _,
            ElementKind::Server {
                queue_capacity,
                queue_limit,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *queue_capacity = Some(outside);
            *queue_limit = QueueLimit::ByShift(
                shifts
                    .iter()
                    .map(|(c, q)| Timed {
                        calendar: ElementId::unchecked(c),
                        value: *q,
                    })
                    .collect(),
            );
        }
    }

    /// Server `block`'s waiting room per working server: at most `per` waiting for each unit
    /// working now. See [`QueueLimit::PerWorkingServer`].
    pub fn queue_per_working_server(&mut self, block: BlockId, per: u32) {
        if let Some((
            _,
            ElementKind::Server {
                queue_capacity,
                queue_limit,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *queue_capacity = Some(per);
            *queue_limit = QueueLimit::PerWorkingServer;
        }
    }

    /// Gives server `block` a setup: before every job, or a changeover ([`Setup`]).
    pub fn setup(&mut self, block: BlockId, setup: Setup) {
        if let Some((_, ElementKind::Server { setup: s, .. }, _)) = self.elements.get_mut(block.0) {
            *s = Some(setup);
        }
    }

    /// Gives task `block` (a server, a task with shared resources or a delay) processing times
    /// for entities with particular values of `property`: `(value, time)` pairs ([`ProcessingBy`]).
    pub fn processing_by(&mut self, block: BlockId, property: &str, by_value: Vec<(&str, Dist)>) {
        if let Some(p) = self
            .elements
            .get_mut(block.0)
            .and_then(|(_, kind, _)| kind.processing_by_mut())
        {
            *p = Some(ProcessingBy {
                property: property.to_owned(),
                by_value: by_value
                    .into_iter()
                    .map(|(value, time)| ByValue {
                        value: value.to_owned(),
                        time,
                    })
                    .collect(),
            });
        }
    }

    /// Gives shared task `block` service times by the pool that serves the entity: `(pool, time)`
    /// pairs, the pool by its id ([`ProcessingByResource`]).
    pub fn processing_by_resource(&mut self, block: BlockId, by_resource: Vec<(&str, Dist)>) {
        if let Some(p) = self
            .elements
            .get_mut(block.0)
            .and_then(|(_, kind, _)| kind.processing_by_resource_mut())
        {
            *p = Some(ProcessingByResource {
                by_resource: by_resource
                    .into_iter()
                    .map(|(pool, time)| ByResource {
                        resource: ElementId::unchecked(pool),
                        time,
                    })
                    .collect(),
            });
        }
    }

    /// A calendar of `events`; its name is its id.
    pub fn calendar(&mut self, name: &str, events: Vec<Event>) {
        self.calendars.push(Calendar {
            id: ElementId::unchecked(name),
            name: name.to_owned(),
            events,
        });
    }

    /// Pool `pool`'s units while each calendar is active (the first active one applying); its
    /// quantity applies outside them.
    pub fn shifts(&mut self, pool: &str, shifts: &[(&str, u32)]) {
        if let Some(p) = self.pools.iter_mut().find(|p| p.name == pool) {
            p.shifts = shifts
                .iter()
                .map(|(c, q)| Timed {
                    calendar: ElementId::unchecked(c),
                    value: *q,
                })
                .collect();
        }
    }

    /// Source `block`'s time between arrivals while each calendar is active (the first active
    /// one applying); outside them, its own interarrival time, or none with `idle_outside`.
    pub fn timed_arrivals(&mut self, block: BlockId, timed: Vec<(&str, Dist)>, idle_outside: bool) {
        if let Some((
            _,
            ElementKind::Source {
                timed: t,
                idle_outside: i,
                ..
            },
            _,
        )) = self.elements.get_mut(block.0)
        {
            *t = timed
                .into_iter()
                .map(|(c, d)| Timed {
                    calendar: ElementId::unchecked(c),
                    value: d,
                })
                .collect();
            *i = idle_outside;
        }
    }

    /// A task whose units come from the shared pools: each entity takes what the first of
    /// `needs` that can be met asks for (one requirement, with its alternatives), ahead of
    /// entities of tasks with a lower `priority`.
    pub fn shared_task(
        &mut self,
        name: &str,
        service: Dist,
        needs: Vec<Need>,
        priority: f64,
    ) -> BlockId {
        self.shared_task_all(name, service, vec![Requirement::new(needs)], priority)
    }

    /// A task that needs every one of `requirements` met together for each entity (a machine
    /// and a worker), each by the first of its alternatives that can be met: the units are
    /// taken all at once, and given back together.
    pub fn shared_task_all(
        &mut self,
        name: &str,
        service: Dist,
        requirements: Vec<Requirement>,
        priority: f64,
    ) -> BlockId {
        self.add(
            name,
            ElementKind::SharedTask {
                processing_by: None,
                processing_by_resource: None,
                service,
                needs: requirements,
                priority,
            },
        )
    }

    /// Holds every entity for a time drawn from `duration`, with no capacity limit.
    pub fn delay(&mut self, name: &str, duration: Dist) -> BlockId {
        self.add(
            name,
            ElementKind::Delay {
                duration,
                processing_by: None,
            },
        )
    }

    /// A conveyor of `length` at `speed`, each item taking `item_length + gap` of it
    /// ([`ElementKind::Conveyor`]).
    pub fn conveyor(
        &mut self,
        name: &str,
        length: f64,
        speed: f64,
        accumulating: bool,
        item_length: f64,
        gap: f64,
    ) -> BlockId {
        self.add(
            name,
            ElementKind::Conveyor {
                length,
                speed,
                accumulating,
                item_length,
                gap,
                shape: ConveyorShape::Straight,
            },
        )
    }

    /// Removes entities from the model and records their time in system.
    pub fn sink(&mut self, name: &str) -> BlockId {
        self.add(
            name,
            ElementKind::Sink {
                scrap: None,
                demand: None,
                time_in_system: None,
            },
        )
    }

    /// Sends each entity down one outgoing connection: by condition if any connection has one
    /// ([`Builder::route`]), else by the connections' probabilities.
    pub fn exclusive(&mut self, name: &str) -> BlockId {
        self.add(
            name,
            ElementKind::ExclusiveGateway {
                default: None,
                routing: Routing::Standard,
            },
        )
    }

    /// Makes the connection from exclusive gateway `gateway` to `to` its default.
    pub fn default_route(&mut self, gateway: BlockId, to: BlockId) {
        // Connection ids are only known when the model is built: keep the target's name.
        let target = self
            .elements
            .get(to.0)
            .map(|(n, _, _)| n.clone())
            .unwrap_or_default();
        if let Some((_, ElementKind::ExclusiveGateway { default, .. }, _)) =
            self.elements.get_mut(gateway.0)
        {
            *default = Some(ElementId::unchecked(&format!("->{target}")));
        }
    }

    /// Sends each entity to the way with the shortest queue that has room
    /// ([`Routing::ShortestQueue`]), the sender waiting while no way has any.
    pub fn shortest_queue(&mut self, name: &str) -> BlockId {
        self.add(
            name,
            ElementKind::ExclusiveGateway {
                default: None,
                routing: Routing::ShortestQueue,
            },
        )
    }

    /// Chooses a way as an exclusive gateway does, but sends an entity whose way is full down
    /// the default way instead ([`Routing::Divert`]). Give it a default ([`Builder::default_route`]).
    pub fn divert(&mut self, name: &str) -> BlockId {
        self.add(
            name,
            ElementKind::ExclusiveGateway {
                default: None,
                routing: Routing::Divert,
            },
        )
    }

    /// Copies each entity down every outgoing connection; with several incoming connections,
    /// waits for one entity on each first.
    pub fn parallel(&mut self, name: &str) -> BlockId {
        self.add(name, ElementKind::ParallelGateway)
    }

    /// Collects `size` entities and sends them on as one batch.
    pub fn batch(&mut self, name: &str, size: u32) -> BlockId {
        self.add(name, ElementKind::Batch { size })
    }

    /// Splits batches back into their entities.
    pub fn unbatch(&mut self, name: &str) -> BlockId {
        self.add(name, ElementKind::Unbatch)
    }

    /// Makes the connection from `from` into parallel gateway `to` give it `quantity` entities
    /// for each one it sends on (a bill of materials). Connect them first.
    pub fn quantity(&mut self, from: BlockId, to: BlockId, quantity: u32) {
        self.quantities.insert((from, to), quantity);
    }

    /// Makes the entities taking the connection from `from` to `to` rework, counted against
    /// the last server each finished at. Connect them first.
    pub fn rework(&mut self, from: BlockId, to: BlockId) {
        self.reworks.insert((from, to));
    }

    /// Gives sink `block` the customer demand it serves, for takt.
    pub fn demand(&mut self, block: BlockId, demand: Demand) {
        if let Some((_, ElementKind::Sink { demand: d, .. }, _)) = self.elements.get_mut(block.0) {
            *d = Some(demand);
        }
    }

    /// Makes sink `block` take scrap, counted against server `charged_to`, or else the last
    /// server each entity finished at.
    pub fn scrap(&mut self, block: BlockId, charged_to: Option<BlockId>) {
        let charged_to = charged_to
            .and_then(|c| self.elements.get(c.0))
            .map(|(name, ..)| ElementId::unchecked(name));
        if let Some((_, ElementKind::Sink { scrap, .. }, _)) = self.elements.get_mut(block.0) {
            *scrap = Some(Scrap { charged_to });
        }
    }

    /// Makes sink `block` report the percentiles of each entity's time in system, and the share
    /// within a target (see [`TimeInSystem`]).
    pub fn time_in_system(&mut self, block: BlockId, x: TimeInSystem) {
        if let Some((_, ElementKind::Sink { time_in_system, .. }, _)) =
            self.elements.get_mut(block.0)
        {
            *time_in_system = Some(x);
        }
    }

    fn is_gateway(&self, b: BlockId) -> bool {
        self.elements
            .get(b.0)
            .is_some_and(|(_, k, _)| k.is_gateway())
    }

    /// Sends `from`'s entities to `to`. A later call for the same `from` replaces the earlier one,
    /// unless `from` is a gateway.
    pub fn connect(&mut self, from: BlockId, to: BlockId) {
        self.route(from, to, None, None);
    }

    /// Connects exclusive gateway `from` to `to`, taken with `probability`, or when `condition`
    /// (a BPSim expression) holds.
    pub fn route(
        &mut self,
        from: BlockId,
        to: BlockId,
        probability: Option<f64>,
        condition: Option<&str>,
    ) {
        if !self.is_gateway(from) {
            self.connections.retain(|(f, ..)| *f != from);
        }
        self.connections
            .push((from, to, probability, condition.map(str::to_owned)));
    }

    /// The model, with the given experiment settings. Names that are not valid ids are kept as
    /// written in the model's diagnostics.
    pub fn build(&self, experiment: Experiment) -> Model {
        let id = |i: usize| {
            let name = self.elements.get(i).map_or("", |(n, _, _)| n.as_str());
            ElementId::new(name).unwrap_or_else(|| ElementId::unchecked(name))
        };
        // From, to, probability, condition, and what way it is: 0 an ordinary one, 1 the way
        // for those who give up, 2 the way for those turned away, 3 the way for those balking.
        type Flow = (BlockId, BlockId, Option<f64>, Option<String>, u8);
        let mut connections: Vec<Flow> = self
            .connections
            .iter()
            .map(|(f, t, p, c)| (*f, *t, *p, c.clone(), 0))
            .chain(self.abandoned.iter().map(|(f, t)| (*f, *t, None, None, 1)))
            .chain(
                self.turned_away
                    .iter()
                    .map(|(f, t)| (*f, *t, None, None, 2)),
            )
            .chain(self.balked.iter().map(|(f, t)| (*f, *t, None, None, 3)))
            .collect();
        connections.sort_by_key(|(from, to, .., way)| (*from, *way, *to));
        let connections: Vec<Connection> = connections
            .into_iter()
            .enumerate()
            .map(|(n, (from, to, probability, condition, way))| Connection {
                id: ElementId::unchecked(&format!("flow-{}", n + 1)),
                from: id(from.0),
                to: id(to.0),
                probability,
                condition,
                quantity: self.quantities.get(&(from, to)).copied(),
                rework: self.reworks.contains(&(from, to)),
                abandoned: way == 1,
                turned_away: way == 2,
                balked: way == 3,
            })
            .collect();
        let elements = self
            .elements
            .iter()
            .enumerate()
            .map(|(i, (name, kind, properties))| {
                // A default route names its target (`->name`) until connection ids exist.
                let kind = match kind {
                    ElementKind::ExclusiveGateway {
                        default: Some(d),
                        routing,
                    } => ElementKind::ExclusiveGateway {
                        default: d.as_str().strip_prefix("->").and_then(|t| {
                            connections
                                .iter()
                                .find(|c| c.from == id(i) && c.to.as_str() == t)
                                .map(|c| c.id.clone())
                        }),
                        routing: *routing,
                    },
                    other => other.clone(),
                };
                Element {
                    id: id(i),
                    name: name.clone(),
                    kind,
                    properties: properties.clone(),
                }
            })
            .collect();
        Model {
            name: String::new(),
            elements,
            connections,
            resources: self.pools.clone(),
            calendars: self.calendars.clone(),
            experiment,
            ..Model::default()
        }
    }

    /// Builds, compiles and runs one replication for `warmup + duration` time units.
    pub fn run(&self, rng: Rng, warmup: f64, duration: f64) -> Result<Report, Failed> {
        let experiment = Experiment {
            warmup,
            duration,
            replications: 1,
            ..Experiment::default()
        };
        compile(&self.build(experiment))
            .map_err(Failed::Invalid)?
            .run(rng)
            .map_err(Failed::Run)
    }
}

#[cfg(test)]
mod tests;
