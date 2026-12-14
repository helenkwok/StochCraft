//! Monte Carlo models (ROADMAP M4.1): a calculation, not a process.
//!
//! A [`MonteCarlo`] model (held in `stochcraft_model`) has inputs, each a distribution, and
//! outputs, each a BPSim expression over the inputs and the outputs before it. Each trial draws
//! every input once and evaluates every output in order. [`check`] says what is wrong with a
//! model, [`compile`] gets one ready to run, and [`Compiled::run`] runs it.
//!
//! **Trials and random streams.** Trials are made in batches of [`BATCH`]. Batch b's draws for
//! input `x` come from the stream keyed `mc/<b>/input/<x>` under the seed
//! (`stochcraft_random::Rng::keyed`), and the order Iman–Conover pairs them in from the stream
//! `mc/<b>/correlation`, so a batch depends only on the seed, its index and the model: results
//! are the same however many threads make the batches ([`Compiled::run_with`] lets a caller make
//! them in parallel), and adding an input leaves the others' draws as they were.
//!
//! **Sampling.** Plain random sampling draws each value independently. Latin hypercube sampling
//! (McKay, Beckman and Conover, "A comparison of three methods for selecting values of input
//! variables in the analysis of output from a computer code", *Technometrics* 21(2), 1979) cuts
//! each input's range, within each batch of n trials, into n equally likely strata and draws
//! one value from each, at a random place in it, through the inverse distribution function
//! ([`quantile`]); the strata are paired across inputs at random.
//!
//! Antithetic sampling (Hammersley and Morton, 1956; Glasserman, *Monte Carlo Methods in
//! Financial Engineering*, Springer, 2003, §4.2) makes trials in pairs: trial 2j + 1 uses 1 − u
//! for each input where trial 2j used u, through the inverse distribution function. For an
//! output that rises (or falls) with every input the pair's two values err in opposite
//! directions and their mean varies less than a single trial's. Inverting a correlation by
//! reordering would break the pairs, so antithetic sampling is refused with correlated inputs.
//!
//! Sobol sampling is randomised quasi-Monte Carlo ([`qmc`]): each batch takes the first n points
//! of the Sobol sequence, one dimension per input in declaration order (at most
//! [`qmc::MAX_DIMENSIONS`]), each dimension given a random linear matrix scramble and a random
//! digital shift (Matoušek, 1998; Owen, 2003), through the inverse distribution function. For a
//! smooth output of few inputs the points cover the space more evenly than random ones and the
//! error falls faster than 1/√n; the scramble keeps the points' net property and, unlike a shift
//! alone, gives each point its own place within its cell, so the error of a smooth output falls
//! faster still (it has the variance of Owen's nested uniform scrambling: Owen, 2008).
//!
//! **Correlation.** Rank correlations between inputs are induced by the method of Iman and
//! Conover (1982) within each batch ([`correlate`]).
//!
//! **Results** ([`McResults`]): for each output its mean with a 95% interval, standard
//! deviation, percentiles (Hyndman and Fan's definition 7), minimum and maximum, the probability
//! of meeting its target with its 95% interval, and a histogram and cumulative curve for charts.
//! A trial whose output is not a finite number (a division by zero, a missing value) is counted
//! apart and left out of them.
//!
//! **Intervals** ([`IntervalBasis`]). With plain random sampling and no correlations the trials
//! are independent, so the mean's interval is Student-t across trials and the target's is
//! Wilson's score interval. Latin hypercube sampling and Iman–Conover's reordering make the
//! trials within a batch dependent (a batch of 1,000 Latin hypercube draws of a uniform holds
//! exactly 500 below its median), so a per-trial interval would measure the wrong design. Each
//! batch, though, is an independently randomised design with streams of its own, so the batches
//! are independent and identically distributed: replicated Latin hypercube sampling (Owen, "A
//! central limit theorem for Latin hypercube sampling", *JRSS B* 54(2), 1992; Glasserman,
//! *Monte Carlo Methods in Financial Engineering*, Springer, 2003, §4.4). In those modes the
//! mean's interval is Student-t on the batch means (b − 1 degrees of freedom) and the target's
//! is Student-t on the batch proportions, clamped to [0, 1]; runs are whole batches (the trials
//! asked for are rounded up to a multiple of [`BATCH`]); with fewer than two batches there is
//! no interval. Point estimates are the same either way. Sobol sampling is judged the same way:
//! each batch's scramble and shift are independent, so the batch means are independent
//! replicates (Owen, 1995; L'Ecuyer and Lemieux, 2002; Owen, 2003). Antithetic pairs depend on themselves and not on
//! each other, so the interval is Student-t on the pair means (pairs − 1 degrees of freedom;
//! Glasserman, 2003, §4.2) and the target's on the pair proportions; runs are whole pairs. Where
//! a pair has lost a trial to a value with no number, the mean stays the mean of the valid trials
//! and the interval is the ratio estimator's across pairs (Cochran, 1977, §6.4), as pair means
//! would weigh a lone trial like a whole pair. Values with no spread at all give no interval
//! ([`OutputResult::no_variation`]).
//!
//! **Sequential runs.** With a stop ([`McStop`]), batches are added until every output's mean
//! has a 95% half-width within the share of itself asked for, by the rule of
//! `stochcraft_stats::precision` (Hoad, Robinson and Davies, 2010), judged on the same interval
//! the results report (across batches in the modes above, which needs two batches at least).
//!
//! **Control variates** ([`control`]). An output can name controls: inputs, whose own mean is known
//! (where the sampler draws exactly it, [`control::exact_mean`]), or earlier outputs with a mean the
//! modeller states. Each trial's Y is corrected to Y − bᵀ(C − μ) with b fitted by least squares on a
//! pilot, the first batch (the first half of a run under 2,000 trials), which the controlled
//! estimate leaves out so that it is unbiased. The controlled mean and target probability, with
//! intervals on the run's own basis, are in [`OutputResult::controlled`] beside the plain results,
//! which they leave as they are; percentiles, the histogram and the extremes are not controlled.
//! The pilot is a whole batch where trials are grouped by batch (Latin hypercube, Sobol,
//! correlated inputs), so those runs need two batches for an estimate and three for its
//! interval, and whole pairs for antithetic sampling. The unbiasedness holds for a fixed number
//! of trials, not for a run that stops at a precision target; and a trial with no number
//! withdraws the controlled estimate.
//!
//! **Which inputs matter** ([`Influence`], on each output). Two figures for each input that
//! varies. The tornado is one at a time and deterministic: the output with every input at its
//! median and one moved to its 10th and to its 90th percentile (Clemen and Reilly, *Making
//! Hard Decisions*, 3rd ed., Cengage, 2014), worked out once at the end from the quantile
//! functions ([`quantile`]); its bars say what an input does with the others held still, and
//! leave out what inputs do together, as correlated ones do. The rank correlation of each
//! input with each output (Spearman, from the run's own trials, ranked a piece at a time like
//! the rest) says how closely they go together, and for a correlated input it includes the
//! effect of the inputs it is correlated with.

use std::collections::BTreeMap;

use stochcraft_model::expr::{self, Expr, Kind, Value};
pub use stochcraft_model::{
    Control, Dist, McCorrelation, McInput, McOutput, McStop, McTarget, MonteCarlo, OutputRole,
    OutputSummary, Sampling,
};
use stochcraft_random::Rng;
use stochcraft_stats::precision::{self, Reason, Scale, Step};
use stochcraft_stats::spread::quantile as sorted_quantile;
use stochcraft_stats::{Proportion, Summary, t_critical_95};

pub mod control;
pub mod correlate;
pub mod qmc;
pub mod quantile;
pub mod sobol;
pub mod table;

pub use control::{ControlUsed, Controlled, ControlledEstimate, ControlledTarget};
pub use correlate::rank_correlation;
pub use sobol::{
    Estimate, SobolError, SobolIndex, SobolOptions, SobolOutput, SobolResults, SobolRun,
};

/// Values sorted per step when the results are worked out a piece at a time.
const SORT_CHUNK: usize = 1 << 18;

/// Elements moved per merge step of that sort.
const MERGE_BUDGET: usize = 1 << 19;

/// Trials per batch: the unit of Latin hypercube strata, of correlation and of parallel work.
pub const BATCH: u64 = 1_000;

/// The most trials a run may have (each keeps every input's and output's value).
pub const MAX_TRIALS: u64 = 10_000_000;

/// The percentiles every output reports, from 0 to 100.
pub const PERCENTILES: [f64; 5] = [5.0, 10.0, 50.0, 90.0, 95.0];

/// The probabilities of an input's low and high values in a tornado (its 10th and 90th
/// percentiles), and of its middle, where the other inputs are held (its median).
pub const SWING_LOW: f64 = 0.1;
pub const SWING_MIDDLE: f64 = 0.5;
pub const SWING_HIGH: f64 = 0.9;

/// Something wrong with a Monte Carlo model.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// An error stops the model running; a warning does not.
    pub error: bool,
    /// The input, output or correlation (`a~b`) it is about.
    pub at: Option<String>,
    /// A stable code: `no_outputs`, `bad_name`, `duplicate_name`, `bad_distribution`,
    /// `bad_expression`, `unknown_name`, `not_yet_computed`, `text_output`, `bad_target`,
    /// `bad_correlation`, `inconsistent_correlations`, `antithetic_correlated`, `too_many_inputs`,
    /// `bad_stop`, `unused_input`, `unknown_control`, `control_not_earlier`, `inexact_control`,
    /// `constant_control`, `duplicate_control` or `bad_control`.
    pub code: &'static str,
    /// What is wrong and what to do, in English.
    pub message: String,
}

impl Problem {
    fn error(at: Option<&str>, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            error: true,
            at: at.map(str::to_owned),
            code,
            message: message.into(),
        }
    }

    fn warning(at: Option<&str>, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            error: false,
            ..Self::error(at, code, message)
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let level = if self.error { "error" } else { "warning" };
        match &self.at {
            Some(at) => write!(f, "{level} at `{at}`: {}", self.message),
            None => write!(f, "{level}: {}", self.message),
        }
    }
}

/// Whether `name` can name an input or an output: letters, digits and `_`, starting with a
/// letter or `_`, so that `$name` reads it in an expression.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// What a model's expressions mean once parsed, and its correlations as a factored matrix.
struct Checked {
    exprs: Vec<Option<Expr>>,
    /// Indices (into the inputs) of the correlated inputs, and the Cholesky factor of their
    /// matrix of score correlations.
    correlated: Vec<usize>,
    factor: Vec<Vec<f64>>,
}

fn check_all(mc: &MonteCarlo) -> (Vec<Problem>, Checked) {
    let mut out = Vec::new();
    if mc.outputs.is_empty() {
        out.push(Problem::error(
            None,
            "no_outputs",
            "The model has no outputs. Add one: an expression over the inputs, such as $labour * $rate.",
        ));
    }
    // Names: inputs, then outputs, one namespace.
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let names = mc
        .inputs
        .iter()
        .map(|i| i.name.as_str())
        .chain(mc.outputs.iter().map(|o| o.name.as_str()));
    for (k, name) in names.enumerate() {
        if !valid_name(name) {
            out.push(Problem::error(
                Some(name),
                "bad_name",
                format!(
                    "`{name}` cannot be a name: use letters, digits and _, starting with a letter or _."
                ),
            ));
        }
        if seen.insert(name, k).is_some() {
            out.push(Problem::error(
                Some(name),
                "duplicate_name",
                format!("Two inputs or outputs are called `{name}`. Give each its own name."),
            ));
        }
    }
    for i in &mc.inputs {
        if let Err(e) = i.dist.check() {
            out.push(Problem::error(
                Some(i.name.as_str()),
                "bad_distribution",
                format!(
                    "The distribution of `{}` cannot be drawn from: {e}.",
                    i.name
                ),
            ));
        }
    }
    // Expressions: each may read the inputs and the outputs before it.
    let inputs = mc.inputs.len();
    let mut used = vec![false; inputs];
    let mut exprs = Vec::new();
    for (k, o) in mc.outputs.iter().enumerate() {
        let parsed = match expr::parse_with_variables(&o.expression) {
            Ok(e) => e,
            Err(e) => {
                out.push(Problem::error(
                    Some(o.name.as_str()),
                    "bad_expression",
                    format!("The expression of `{}` cannot be read: {e}.", o.name),
                ));
                exprs.push(None);
                continue;
            }
        };
        let mut ok = true;
        for r in parsed.references() {
            match seen.get(r) {
                Some(&at) if at < inputs => {
                    if let Some(u) = used.get_mut(at) {
                        *u = true;
                    }
                }
                Some(&at) if at < inputs + k => {}
                Some(_) => {
                    ok = false;
                    out.push(Problem::error(
                        Some(o.name.as_str()),
                        "not_yet_computed",
                        format!(
                            "`{}` uses `{r}`, which is computed after it (or is itself). Move `{r}` above it, or use the inputs instead.",
                            o.name
                        ),
                    ));
                }
                None => {
                    ok = false;
                    out.push(Problem::error(
                        Some(o.name.as_str()),
                        "unknown_name",
                        format!(
                            "`{}` uses `{r}`, which is no input or output. Add the input, or correct the name.",
                            o.name
                        ),
                    ));
                }
            }
        }
        if parsed.kind() == Kind::Text {
            ok = false;
            out.push(Problem::error(
                Some(o.name.as_str()),
                "text_output",
                format!(
                    "`{}` gives text, not a number. Make it an arithmetic expression or a condition.",
                    o.name
                ),
            ));
        }
        if let Some(t) = o.target
            && !t.value().is_finite()
        {
            out.push(Problem::error(
                Some(o.name.as_str()),
                "bad_target",
                format!("The target of `{}` is not a finite number.", o.name),
            ));
        }
        exprs.push(ok.then_some(parsed));
    }
    // An input that only some output names as a control still changes that output's controlled
    // result, so it is used.
    for o in &mc.outputs {
        for c in &o.controls {
            if let Control::Input { name } = c
                && let Some(at) = mc.inputs.iter().position(|i| i.name == *name)
                && let Some(u) = used.get_mut(at)
            {
                *u = true;
            }
        }
    }
    for (k, i) in mc.inputs.iter().enumerate() {
        if !mc.outputs.is_empty() && !used.get(k).copied().unwrap_or(true) {
            out.push(Problem::warning(
                Some(i.name.as_str()),
                "unused_input",
                format!(
                    "No output uses `{}`, so it changes no result. Use it in an output, or remove it.",
                    i.name
                ),
            ));
        }
    }
    control::check(
        mc,
        &|i| {
            exprs
                .get(i)
                .and_then(|e| e.as_ref())
                .is_some_and(|e| e.references().is_empty())
        },
        &mut out,
    );
    // Correlations: between two different inputs, strictly between -1 and 1, once per pair.
    let index = |n: &str| mc.inputs.iter().position(|i| i.name == n);
    let mut pairs: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for c in &mc.correlations {
        let at = format!("{}~{}", c.a, c.b);
        let bad = |message: String| Problem::error(Some(at.as_str()), "bad_correlation", message);
        match (index(c.a.as_str()), index(c.b.as_str())) {
            (Some(a), Some(b)) if a == b => {
                out.push(bad(format!("`{}` cannot be correlated with itself.", c.a)));
            }
            (Some(_), Some(_)) if !(c.rank.is_finite() && c.rank.abs() < 1.0) => {
                out.push(bad(format!(
                    "The rank correlation of `{}` and `{}` must be strictly between -1 and 1, not {}.",
                    c.a, c.b, c.rank
                )));
            }
            (Some(a), Some(b)) => {
                if pairs.insert((a.min(b), a.max(b)), c.rank).is_some() {
                    out.push(bad(format!(
                        "`{}` and `{}` are correlated twice. Keep one.",
                        c.a, c.b
                    )));
                }
            }
            (a, _) => {
                let missing = if a.is_none() { &c.a } else { &c.b };
                out.push(bad(format!(
                    "`{missing}` is no input, so it cannot be correlated."
                )));
            }
        }
    }
    let correlated: Vec<usize> = (0..inputs)
        .filter(|i| pairs.keys().any(|(a, b)| a == i || b == i))
        .collect();
    let k = correlated.len();
    let mut matrix = vec![vec![0.0; k]; k];
    for (r, row) in matrix.iter_mut().enumerate() {
        row[r] = 1.0;
    }
    for (&(a, b), &rank) in &pairs {
        let (Some(i), Some(j)) = (
            correlated.iter().position(|x| *x == a),
            correlated.iter().position(|x| *x == b),
        ) else {
            continue;
        };
        let c = correlate::score_correlation(rank);
        matrix[i][j] = c;
        matrix[j][i] = c;
    }
    let factor = if k >= 2 {
        match correlate::cholesky(&matrix) {
            Some(l) => l,
            None => {
                let names: Vec<String> = correlated
                    .iter()
                    .filter_map(|i| mc.inputs.get(*i))
                    .map(|i| format!("`{}`", i.name))
                    .collect();
                out.push(Problem::error(
                    None,
                    "inconsistent_correlations",
                    format!(
                        "The rank correlations between {} cannot all hold at once (their matrix is not positive definite): if a goes with b and b with c, a cannot go strongly against c. Make some of them weaker.",
                        names.join(", ")
                    ),
                ));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    if mc.sampling == Sampling::Antithetic && k >= 2 {
        out.push(Problem::error(
            None,
            "antithetic_correlated",
            "Antithetic pairs cannot be used with correlated inputs: inducing a correlation reorders the trials of a batch and so breaks the pairs. Use Latin hypercube or Sobol sampling, or remove the correlations.",
        ));
    }
    if mc.sampling == Sampling::Sobol && mc.inputs.len() > qmc::MAX_DIMENSIONS {
        out.push(Problem::error(
            None,
            "too_many_inputs",
            format!(
                "Sobol sampling has points for at most {} inputs and this model has {}. Use another sampling, or fewer inputs.",
                qmc::MAX_DIMENSIONS,
                mc.inputs.len()
            ),
        ));
    }
    if let Some(s) = mc.stop
        && !(s.relative.is_finite() && s.relative > 0.0 && s.max >= 1)
    {
        out.push(Problem::error(
            None,
            "bad_stop",
            "A sequential stop needs a share of the mean above 0 and at least one trial.",
        ));
    } else if let Some(s) = mc.stop
        && (matches!(mc.sampling, Sampling::LatinHypercube | Sampling::Sobol) || k >= 2)
        && u64::from(s.max) < BATCH
    {
        out.push(Problem::error(
            None,
            "bad_stop",
            format!(
                "Latin hypercube and Sobol sampling and correlated inputs sample in whole batches, so the most trials of a sequential stop must be at least one batch (1,000 trials); {} is too few. Raise the most, or use random sampling with no correlations.",
                s.max
            ),
        ));
    } else if let Some(s) = mc.stop
        && mc.sampling == Sampling::Antithetic
        && s.max < 2
    {
        out.push(Problem::error(
            None,
            "bad_stop",
            "Antithetic sampling runs trials in pairs, so the most trials of a sequential stop must be at least 2.",
        ));
    }
    out.sort_by_key(|p| !p.error);
    (
        out,
        Checked {
            exprs,
            correlated,
            factor,
        },
    )
}

/// Every problem with the model, errors first.
pub fn check(mc: &MonteCarlo) -> Vec<Problem> {
    check_all(mc).0
}

/// A model ready to run with a seed.
#[derive(Debug, Clone)]
pub struct Compiled {
    seed: u64,
    sampling: Sampling,
    /// How random trials draw each input's distribution (`stochcraft_random::Sampling`).
    draws: stochcraft_random::Sampling,
    inputs: Vec<McInput>,
    outputs: Vec<(McOutput, Expr)>,
    /// Where each name's value is in a trial's values: inputs, then outputs.
    names: BTreeMap<String, usize>,
    correlated: Vec<usize>,
    factor: Vec<Vec<f64>>,
    correlations: Vec<McCorrelation>,
    /// Each output's controls, resolved.
    controls: Vec<Vec<control::ControlSpec>>,
    /// The model's warnings.
    pub warnings: Vec<Problem>,
}

/// What makes a set of batches for [`Compiled::run_with`]: in the order asked, or why not.
pub type MakeBlocks<'a, E> = dyn FnMut(&[BlockJob]) -> Result<Vec<Block>, E> + 'a;

/// One batch to make: its index and its number of trials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockJob {
    pub index: u64,
    pub trials: u64,
}

/// A batch's values: each input's and each output's, one per trial.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub index: u64,
    pub inputs: Vec<Vec<f64>>,
    pub outputs: Vec<Vec<f64>>,
}

/// Gets `mc` ready to run with `seed`, or says what stops it.
pub fn compile(mc: &MonteCarlo, seed: u64) -> Result<Compiled, Vec<Problem>> {
    let (problems, checked) = check_all(mc);
    if problems.iter().any(|p| p.error) {
        return Err(problems);
    }
    let names = mc
        .inputs
        .iter()
        .map(|i| i.name.clone())
        .chain(mc.outputs.iter().map(|o| o.name.clone()))
        .enumerate()
        .map(|(k, n)| (n, k))
        .collect();
    let outputs = mc
        .outputs
        .iter()
        .zip(checked.exprs)
        .filter_map(|(o, e)| Some((o.clone(), e?)))
        .collect();
    let controls = control::resolve(mc, &names);
    Ok(Compiled {
        seed,
        sampling: mc.sampling,
        draws: stochcraft_random::Sampling::default(),
        inputs: mc.inputs.clone(),
        outputs,
        names,
        correlated: checked.correlated,
        factor: checked.factor,
        correlations: mc.correlations.clone(),
        controls,
        warnings: problems,
    })
}

/// The batches that make trials `from` up to (not including) `to`; `from` is a multiple of
/// [`BATCH`].
pub fn jobs(from: u64, to: u64) -> Vec<BlockJob> {
    let mut out = Vec::new();
    let mut start = from;
    while start < to {
        let trials = BATCH.min(to - start);
        out.push(BlockJob {
            index: start / BATCH,
            trials,
        });
        start += trials;
    }
    out
}

/// A draw from `d`: a constant is its value as given (negative too).
fn draw(d: &Dist, rng: &mut Rng) -> f64 {
    match d {
        Dist::Constant(v) => *v,
        other => other.sample(rng),
    }
}

/// What a run makes.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOptions {
    /// The trials of a fixed run; a sequential run's first trials (rounded up to whole batches).
    pub trials: u64,
    /// More trials until the outputs' means are precise enough.
    pub stop: Option<McStop>,
    /// Percentiles (0 to 100) to report besides [`PERCENTILES`].
    pub percentiles: Vec<f64>,
}

impl Compiled {
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Random trials draw each input's distribution by `draws`: by inversion, one uniform each
    /// (the default), or by the faster rejection methods (`stochcraft_random::Sampling`). Latin
    /// hypercube, antithetic and Sobol trials always go through the quantile functions.
    pub fn drawing(mut self, draws: stochcraft_random::Sampling) -> Self {
        self.draws = draws;
        self
    }

    /// Whether trials within a batch are dependent (Latin hypercube sampling, or correlations
    /// that reorder them), so that intervals come from batch means and runs are whole batches.
    pub fn batched(&self) -> bool {
        matches!(self.sampling, Sampling::LatinHypercube | Sampling::Sobol)
            || self.correlated.len() >= 2
    }

    /// Whether trials come in antithetic pairs (the trials 2j and 2j + 1 of a batch), so that
    /// intervals come from the pairs' means. Never with correlated inputs, which
    /// [`check`] refuses.
    pub fn paired(&self) -> bool {
        self.sampling == Sampling::Antithetic
    }

    /// The trials a run of `trials` makes: whole batches where [`Compiled::batched`], whole
    /// pairs where [`Compiled::paired`], at most [`MAX_TRIALS`] (itself whole batches).
    pub fn trials_for(&self, trials: u64) -> u64 {
        let t = trials.clamp(1, MAX_TRIALS);
        if self.batched() {
            t.div_ceil(BATCH).saturating_mul(BATCH).min(MAX_TRIALS)
        } else if self.paired() {
            t.div_ceil(2).saturating_mul(2).min(MAX_TRIALS)
        } else {
            t
        }
    }

    pub fn sampling(&self) -> Sampling {
        self.sampling
    }

    /// Makes one batch: draws each input, induces the correlations, evaluates the outputs.
    pub fn block(&self, job: BlockJob) -> Block {
        let n = usize::try_from(job.trials).unwrap_or(0);
        let mut inputs: Vec<Vec<f64>> = self
            .inputs
            .iter()
            .enumerate()
            .map(|(dim, input)| {
                // Sobol points have streams of their own: only the scramble and shift are random.
                let key = if self.sampling == Sampling::Sobol {
                    format!("mc/qmc/{}/{}", job.index, input.name)
                } else {
                    format!("mc/{}/input/{}", job.index, input.name)
                };
                let mut rng = Rng::keyed(self.seed, &key).with_sampling(self.draws);
                match self.sampling {
                    Sampling::Random => (0..n).map(|_| draw(&input.dist, &mut rng)).collect(),
                    Sampling::LatinHypercube => {
                        let mut strata: Vec<u64> = (0..job.trials).collect();
                        correlate::shuffle(&mut strata, &mut rng);
                        let ps: Vec<f64> = strata
                            .iter()
                            .map(|s| (*s as f64 + rng.uniform()) / job.trials as f64)
                            .collect();
                        quantile::quantiles(&input.dist, &ps)
                    }
                    Sampling::Antithetic => {
                        // Trial 2j draws u and trial 2j + 1 draws 1 - u, through the inverse
                        // distribution function.
                        let ps: Vec<f64> = (0..n.div_ceil(2))
                            .flat_map(|_| {
                                let u = rng.uniform();
                                [u, 1.0 - u]
                            })
                            .take(n)
                            .collect();
                        quantile::quantiles(&input.dist, &ps)
                    }
                    Sampling::Sobol => {
                        let scramble = qmc::Scramble::draw(&mut rng);
                        qmc::scrambled(dim, n, &scramble)
                            .map(|ps| quantile::quantiles(&input.dist, &ps))
                            .unwrap_or_default()
                    }
                }
            })
            .collect();
        if self.correlated.len() >= 2 && !self.factor.is_empty() {
            let mut rng = Rng::keyed(self.seed, &format!("mc/{}/correlation", job.index));
            let mut columns: Vec<Vec<f64>> = self
                .correlated
                .iter()
                .map(|&i| inputs.get_mut(i).map(std::mem::take).unwrap_or_default())
                .collect();
            correlate::induce(&mut columns, &self.factor, &mut rng);
            for (&i, column) in self.correlated.iter().zip(columns) {
                if let Some(slot) = inputs.get_mut(i) {
                    *slot = column;
                }
            }
        }
        let k = self.inputs.len();
        let mut outputs = vec![Vec::with_capacity(n); self.outputs.len()];
        let mut values = vec![0.0; k + self.outputs.len()];
        for t in 0..n {
            for (slot, column) in values.iter_mut().zip(&inputs) {
                *slot = column.get(t).copied().unwrap_or(f64::NAN);
            }
            self.evaluate_into(&mut values);
            for (column, v) in outputs.iter_mut().zip(values.iter().skip(k)) {
                column.push(*v);
            }
        }
        Block {
            index: job.index,
            inputs,
            outputs,
        }
    }

    /// Works out every output, in order, from the inputs' values (the first of `values`),
    /// writing each into its place after them.
    fn evaluate_into(&self, values: &mut [f64]) {
        let k = self.inputs.len();
        for (o, (_, e)) in self.outputs.iter().enumerate() {
            let v = {
                let read = |name: &str| {
                    self.names
                        .get(name)
                        .and_then(|&at| values.get(at))
                        .map(|v| Value::Number(*v))
                };
                e.eval(&read).number()
            };
            if let Some(slot) = values.get_mut(k + o) {
                *slot = v;
            }
        }
    }

    /// The indices of the inputs that vary: those whose distribution is not a constant.
    fn varying(&self) -> Vec<usize> {
        self.inputs
            .iter()
            .enumerate()
            .filter(|(_, i)| !matches!(i.dist, Dist::Constant(_)))
            .map(|(k, _)| k)
            .collect()
    }

    /// For each output, its value with every input at its median, and with each input that
    /// varies, one at a time, at its 10th and at its 90th percentile and the others at their
    /// medians: the tornado of decision analysis (Clemen and Reilly, *Making Hard Decisions*,
    /// 3rd ed., Cengage, 2014, the swing from the 10th to the 90th percentile). The median, not
    /// the mean, is the middle, so that a skewed input swings about the same middle either way.
    /// No sampling is involved: 2k + 1 evaluations of the outputs for k varying inputs. Each
    /// output's inputs are in input order, with no rank correlation yet.
    fn tornado(&self) -> Vec<Influence> {
        let k = self.inputs.len();
        let medians: Vec<f64> = self
            .inputs
            .iter()
            .map(|i| quantile::quantile(&i.dist, SWING_MIDDLE))
            .collect();
        let mut values = vec![0.0; k + self.outputs.len()];
        let mut evaluate = |at: Option<(usize, f64)>| -> Vec<f64> {
            for (slot, m) in values.iter_mut().zip(&medians) {
                *slot = *m;
            }
            if let Some((i, x)) = at
                && let Some(slot) = values.get_mut(i)
            {
                *slot = x;
            }
            self.evaluate_into(&mut values);
            values.iter().skip(k).copied().collect()
        };
        let finite_at = |v: &[f64], o: usize| v.get(o).copied().filter(|x| x.is_finite());
        let base = evaluate(None);
        let mut out: Vec<Influence> = (0..self.outputs.len())
            .map(|o| Influence {
                base: finite_at(&base, o),
                inputs: Vec::new(),
            })
            .collect();
        for i in self.varying() {
            let Some(input) = self.inputs.get(i) else {
                continue;
            };
            let p10 = quantile::quantile(&input.dist, SWING_LOW);
            let p90 = quantile::quantile(&input.dist, SWING_HIGH);
            let lows = evaluate(Some((i, p10)));
            let highs = evaluate(Some((i, p90)));
            for (o, influence) in out.iter_mut().enumerate() {
                influence.inputs.push(InputInfluence {
                    input: input.name.clone(),
                    p10,
                    p90,
                    low: finite_at(&lows, o),
                    high: finite_at(&highs, o),
                    rank_correlation: None,
                });
            }
        }
        out
    }

    /// Runs on this thread.
    pub fn run(&self, options: &RunOptions) -> McResults {
        let mut serial = |jobs: &[BlockJob]| -> Result<Vec<Block>, std::convert::Infallible> {
            Ok(jobs.iter().map(|j| self.block(*j)).collect())
        };
        match self.run_with(options, &mut serial) {
            Ok(r) => r,
            Err(never) => match never {},
        }
    }

    /// Runs, with `make` making each set of batches asked for (in parallel, say); it must
    /// return them in the order asked. This is [`Compiled::stepper`] with every batch it wants
    /// made at once.
    pub fn run_with<E>(
        &self,
        options: &RunOptions,
        make: &mut MakeBlocks<'_, E>,
    ) -> Result<McResults, E> {
        let mut stepper = self.stepper(options);
        loop {
            if let Some(results) = stepper.take_results() {
                return Ok(results);
            }
            if stepper.is_summarising() {
                stepper.summarise_step(self);
                continue;
            }
            let wanted = stepper.wanted().to_vec();
            let blocks = make(&wanted)?;
            stepper.deliver(self, blocks);
        }
    }

    /// A run made a few batches at a time: see [`Stepper`].
    pub fn stepper(&self, options: &RunOptions) -> Stepper {
        let (asked, max) = match options.stop {
            None => (self.trials_for(options.trials), None),
            Some(stop) => {
                let mut max = u64::from(stop.max).clamp(1, MAX_TRIALS);
                if self.batched() {
                    // Every batch full, so the batches are alike.
                    max = (max / BATCH).max(1) * BATCH;
                } else if self.paired() {
                    // Every pair whole.
                    max = (max / 2).max(1) * 2;
                }
                let n = options
                    .trials
                    .max(1)
                    .div_ceil(BATCH)
                    .saturating_mul(BATCH)
                    .min(max);
                (n, Some(max))
            }
        };
        Stepper {
            options: options.clone(),
            max,
            asked,
            made: 0,
            blocks: Vec::new(),
            wanted: jobs(0, asked),
            next: 0,
            looks: vec![asked],
            summing: None,
            results: None,
            done: false,
        }
    }

    /// Whether a sequential run stops after `n` trials, or how many it goes on to (whole
    /// batches, at most `max`), judged on `blocks`.
    fn next_look(&self, blocks: &[Block], stop: McStop, n: u64, max: u64) -> Step {
        match precision::next_count(n, max, &self.verdicts(blocks, stop)) {
            Step::Continue(next) => {
                Step::Continue(next.div_ceil(BATCH).saturating_mul(BATCH).min(max))
            }
            stop => stop,
        }
    }

    /// Each output's precision verdict on `blocks` against `stop`'s share of the mean.
    fn verdicts(&self, blocks: &[Block], stop: McStop) -> Vec<precision::Verdict> {
        (0..self.outputs.len())
            .map(|o| {
                // Judged on the interval the results report: across trials, or across batches
                // (whose count, not the trials', says whether there is one), or across pairs.
                let s = if self.batched() || self.paired() {
                    unit_summary(blocks, o, self.paired())
                } else {
                    Summary::of(&finite(blocks, o))
                };
                precision::verdict(
                    s.map_or(0, |s| s.n),
                    s.map(|s| s.mean),
                    s.map(|s| s.half_width),
                    s.map(|s| s.std_dev),
                    Scale::Relative(stop.relative),
                )
            })
            .collect()
    }

    /// The results of `blocks` (in index order), every piece worked out without a pause, as
    /// [`Stepper::summarise_step`] does one at a time.
    pub fn summarise(&self, blocks: &[Block], percentiles: &[f64]) -> McResults {
        let mut summing = Summing::new(percentiles, None);
        while !summing.step(self, blocks) {}
        let mut results = summing.finish(self, blocks);
        results.requested_trials = results.trials;
        results
    }
}

/// The results of a run, worked out a piece at a time: each [`Summing::step`] summarises one
/// output (a copy of its values, sorted), or one input, or one correlation, so that a window can
/// draw between the pieces when a run has millions of trials. [`Compiled::summarise`] does the
/// same pieces without stopping, so the results are the same.
#[derive(Debug, Clone)]
struct Summing {
    /// The percentiles to report, ascending.
    ps: Vec<f64>,
    outputs: Vec<OutputResult>,
    /// Each input's values, in trial order, for the correlations.
    columns: Vec<Vec<f64>>,
    inputs: Vec<InputResult>,
    correlations: Vec<CorrelationResult>,
    /// How a sequential run went, for the results.
    stop: Option<StopReport>,
    /// The output being worked out: its finite values being sorted, and how many trials gave a
    /// value of any kind.
    sorting: Option<(Sorter<f64>, usize)>,
    /// The input being ranked (its column's values in order, with their trials) and which.
    ranking: Option<(Sorter<(f64, usize)>, usize)>,
    /// Each correlated input's average ranks, once ranked.
    ranks: Vec<Option<Vec<f64>>>,
    /// The rank correlations of the inputs with the outputs, worked out last.
    influence: Ranking,
    /// Values sorted per chunk, and elements moved per merge step ([`Sorter`]).
    chunk: usize,
    budget: usize,
}

/// The rank correlation (Spearman's) of each input that varies with each output, worked out a
/// piece at a time like the rest. Each output is ranked over the trials where it has a number;
/// each input is ranked over the trials of each group of outputs that share those trials (all
/// the trials for the outputs that have a number in every one, else the output's own), so that
/// every correlation is of ranks within the trials it uses, with no copy of the ranks of more
/// than one input at a time.
#[derive(Debug, Clone, Default)]
struct Ranking {
    /// Each output's average ranks over its trials with a number, once ranked.
    outputs: Vec<Vec<f64>>,
    /// The values being ranked, an output's or an input's.
    sorter: Option<Sorter<(f64, usize)>>,
    /// The trials each group of outputs is ranked over, once known: `None` for every trial (the
    /// outputs with a number in each), `Some(o)` for the trials where output `o` has a number.
    groups: Option<Vec<Option<usize>>>,
    /// The next input that varies, and the next group, to rank.
    next: (usize, usize),
    /// Each input that varies (outer) with each output (inner).
    rho: Vec<Vec<Option<f64>>>,
    done: bool,
}

/// Values sorted in fixed-size chunks, one chunk per step, and then merged in bottom-up passes
/// of at most `budget` elements per step into a second buffer, which becomes the first at the
/// end of each pass. The order is `cmp`'s, a total order (`f64::total_cmp`, or that and then
/// the trial's index for ranking), so the result is that of `sort_by(cmp)` however the work is
/// cut into steps.
#[derive(Debug, Clone)]
struct Sorter<T> {
    /// The values: sorted runs of `width` (the last may be shorter) once the chunks are done.
    a: Vec<T>,
    /// The merge's output buffer.
    b: Vec<T>,
    cmp: fn(&T, &T) -> std::cmp::Ordering,
    chunk: usize,
    budget: usize,
    /// Chunks sorted so far.
    chunks: usize,
    /// The length of the runs being merged; 0 while chunks are still being sorted.
    width: usize,
    /// The merge of the pair of runs from `lo`: next of the left run (`i`), of the right (`j`),
    /// and the next place in `b` (`k`).
    lo: usize,
    i: usize,
    j: usize,
    k: usize,
}

impl<T: Copy> Sorter<T> {
    fn new(
        values: Vec<T>,
        chunk: usize,
        budget: usize,
        cmp: fn(&T, &T) -> std::cmp::Ordering,
    ) -> Self {
        Self {
            a: values,
            b: Vec::new(),
            cmp,
            chunk: chunk.max(1),
            budget: budget.max(1),
            chunks: 0,
            width: 0,
            lo: 0,
            i: 0,
            j: 0,
            k: 0,
        }
    }

    fn is_done(&self) -> bool {
        self.width != 0 && self.width >= self.a.len()
    }

    /// The sorted values; only once [`Sorter::is_done`].
    fn into_sorted(self) -> Vec<T> {
        self.a
    }

    /// Does the next piece of work: sorts a chunk, or moves up to `budget` elements in a merge.
    fn step(&mut self) {
        let n = self.a.len();
        if self.width == 0 {
            let start = self.chunks * self.chunk;
            if start < n {
                let end = (start + self.chunk).min(n);
                if let Some(part) = self.a.get_mut(start..end) {
                    part.sort_by(self.cmp);
                }
                self.chunks += 1;
            }
            if self.chunks * self.chunk >= n {
                self.width = self.chunk;
                self.b = self.a.clone();
                self.start_pair(0);
            }
            return;
        }
        let mut moved = 0;
        while moved < self.budget && self.width < n {
            let mid = (self.lo + self.width).min(n);
            let hi = (self.lo + 2 * self.width).min(n);
            if self.k < hi {
                let left = match (self.a.get(self.i), self.a.get(self.j)) {
                    (Some(l), Some(r)) if self.i < mid && self.j < hi => {
                        (self.cmp)(l, r) != std::cmp::Ordering::Greater
                    }
                    _ => self.i < mid,
                };
                let at = if left { self.i } else { self.j };
                if let (Some(v), Some(slot)) = (self.a.get(at).copied(), self.b.get_mut(self.k)) {
                    *slot = v;
                }
                if left {
                    self.i += 1;
                } else {
                    self.j += 1;
                }
                self.k += 1;
                moved += 1;
            } else if hi >= n {
                // A pass is done: its output is the input of the next, with runs twice as long.
                std::mem::swap(&mut self.a, &mut self.b);
                self.width = self.width.saturating_mul(2);
                self.start_pair(0);
            } else {
                self.start_pair(hi);
            }
        }
    }

    fn start_pair(&mut self, lo: usize) {
        self.lo = lo;
        self.i = lo;
        self.j = (lo + self.width).min(self.a.len());
        self.k = lo;
    }
}

impl Summing {
    fn new(percentiles: &[f64], stop: Option<StopReport>) -> Self {
        let mut ps: Vec<f64> = PERCENTILES
            .iter()
            .chain(percentiles)
            .copied()
            .filter(|p| (0.0..=100.0).contains(p))
            .collect();
        ps.sort_by(f64::total_cmp);
        ps.dedup();
        Self {
            ps,
            outputs: Vec::new(),
            columns: Vec::new(),
            inputs: Vec::new(),
            correlations: Vec::new(),
            stop,
            sorting: None,
            ranking: None,
            ranks: Vec::new(),
            influence: Ranking::default(),
            chunk: SORT_CHUNK,
            budget: MERGE_BUDGET,
        }
    }

    /// Works out the next output, input or correlation. True once there is none left.
    fn step(&mut self, c: &Compiled, blocks: &[Block]) -> bool {
        if let Some((out, _)) = c.outputs.get(self.outputs.len()) {
            let o = self.outputs.len();
            match self.sorting.take() {
                // First the values are copied; then they are sorted a piece at a time; then the
                // output is described from them.
                None => {
                    let total = blocks
                        .iter()
                        .filter_map(|b| b.outputs.get(o))
                        .map(Vec::len)
                        .sum();
                    let sorter =
                        Sorter::new(finite(blocks, o), self.chunk, self.budget, f64::total_cmp);
                    self.sorting = Some((sorter, total));
                }
                Some((mut sorter, total)) if !sorter.is_done() => {
                    sorter.step();
                    self.sorting = Some((sorter, total));
                }
                Some((sorter, total)) => {
                    let mut r = describe_output(out, &sorter.into_sorted(), total, &self.ps);
                    if c.batched() || c.paired() {
                        by_units(&mut r, out, blocks, o, c.paired());
                    }
                    // Two or more values with no spread at all: no interval, and say so.
                    if r.half_width == Some(0.0) {
                        r.half_width = None;
                        r.no_variation = true;
                    }
                    r.controlled = control::controlled(c, o, blocks);
                    self.outputs.push(r);
                }
            }
        } else if let Some(input) = c.inputs.get(self.inputs.len()) {
            let values = column(blocks, self.inputs.len(), true);
            let s = Summary::of(&values);
            self.inputs.push(InputResult {
                name: input.name.clone(),
                unit: input.unit.clone(),
                mean: s.map(|s| s.mean),
                std_dev: s.map(|s| s.std_dev),
                min: values.iter().copied().reduce(f64::min),
                max: values.iter().copied().reduce(f64::max),
                expected_mean: match &input.dist {
                    Dist::Constant(v) => Some(*v),
                    d => d.mean(),
                },
            });
            self.columns.push(values);
        } else if let Some(k) = self.next_unranked(c) {
            // A correlated input is ranked once, however many correlations it is in: its values
            // are paired with their trials, sorted a piece at a time, and given average ranks.
            match self.ranking.take() {
                None => {
                    let pairs: Vec<(f64, usize)> = self
                        .columns
                        .get(k)
                        .map(|col| col.iter().copied().zip(0..).collect())
                        .unwrap_or_default();
                    let sorter = Sorter::new(pairs, self.chunk, self.budget, correlate::pair_order);
                    self.ranking = Some((sorter, k));
                }
                Some((mut sorter, at)) if !sorter.is_done() => {
                    sorter.step();
                    self.ranking = Some((sorter, at));
                }
                Some((sorter, at)) => {
                    if let Some(slot) = self.ranks.get_mut(at) {
                        *slot = Some(correlate::assign_ranks(&sorter.into_sorted()));
                    }
                }
            }
        } else if let Some(want) = c.correlations.get(self.correlations.len()) {
            let index = |n: &str| c.inputs.iter().position(|i| i.name == n);
            let ranked = |k: usize| self.ranks.get(k)?.as_deref();
            let achieved = index(want.a.as_str())
                .zip(index(want.b.as_str()))
                .and_then(|(a, b)| correlate::correlation_of_ranks(ranked(a)?, ranked(b)?));
            self.correlations.push(CorrelationResult {
                a: want.a.clone(),
                b: want.b.clone(),
                target: want.rank,
                achieved,
            });
        } else if !self.influence.done {
            self.rank_step(c, blocks);
        }
        self.outputs.len() >= c.outputs.len()
            && self.inputs.len() >= c.inputs.len()
            && self.correlations.len() >= c.correlations.len()
            && self.influence.done
    }

    /// Works out the next piece of the rank correlations of the inputs with the outputs: a piece
    /// of an output's ranking, or an input's (an input's column is dropped once it has been
    /// ranked over every group).
    fn rank_step(&mut self, c: &Compiled, blocks: &[Block]) {
        let (chunk, budget) = (self.chunk, self.budget);
        let varying = c.varying();
        let r = &mut self.influence;
        let outputs = c.outputs.len();
        if r.outputs.len() < outputs {
            let o = r.outputs.len();
            match r.sorter.take() {
                None => {
                    let pairs: Vec<(f64, usize)> = finite(blocks, o).into_iter().zip(0..).collect();
                    r.sorter = Some(Sorter::new(pairs, chunk, budget, correlate::pair_order));
                }
                Some(mut sorter) if !sorter.is_done() => {
                    sorter.step();
                    r.sorter = Some(sorter);
                }
                Some(sorter) => r
                    .outputs
                    .push(correlate::assign_ranks(&sorter.into_sorted())),
            }
            return;
        }
        let Some(groups) = r.groups.clone() else {
            let whole = |o: usize| self.outputs.get(o).is_some_and(|x| x.invalid == 0);
            let mut groups: Vec<Option<usize>> = Vec::new();
            if (0..outputs).any(whole) {
                groups.push(None);
            }
            groups.extend((0..outputs).filter(|o| !whole(*o)).map(Some));
            r.groups = Some(groups);
            r.rho = vec![vec![None; outputs]; varying.len()];
            return;
        };
        let Some(&input) = varying.get(r.next.0) else {
            r.done = true;
            return;
        };
        let Some(&group) = groups.get(r.next.1) else {
            // Ranked over every group: this input is finished.
            if let Some(col) = self.columns.get_mut(input) {
                *col = Vec::new();
            }
            r.next = (r.next.0 + 1, 0);
            return;
        };
        match r.sorter.take() {
            None => {
                let col = self.columns.get(input).map_or(&[][..], Vec::as_slice);
                let pairs: Vec<(f64, usize)> = match group {
                    None => col.iter().copied().zip(0..).collect(),
                    Some(o) => col
                        .iter()
                        .zip(column(blocks, o, false))
                        .filter(|(_, y)| y.is_finite())
                        .map(|(x, _)| *x)
                        .zip(0..)
                        .collect(),
                };
                r.sorter = Some(Sorter::new(pairs, chunk, budget, correlate::pair_order));
            }
            Some(mut sorter) if !sorter.is_done() => {
                sorter.step();
                r.sorter = Some(sorter);
            }
            Some(sorter) => {
                let ranks = correlate::assign_ranks(&sorter.into_sorted());
                for (o, out_ranks) in r.outputs.iter().enumerate() {
                    let uses = match group {
                        None => self.outputs.get(o).is_some_and(|x| x.invalid == 0),
                        Some(g) => g == o,
                    };
                    if uses
                        && let Some(slot) = r.rho.get_mut(r.next.0).and_then(|row| row.get_mut(o))
                    {
                        *slot = correlate::correlation_of_ranks(&ranks, out_ranks);
                    }
                }
                r.next.1 += 1;
            }
        }
    }

    /// The first input that a correlation names and that has no ranks yet, once every input's
    /// values are in.
    fn next_unranked(&mut self, c: &Compiled) -> Option<usize> {
        if self.inputs.len() < c.inputs.len() {
            return None;
        }
        self.ranks.resize_with(c.inputs.len(), || None);
        c.inputs.iter().enumerate().position(|(k, input)| {
            self.ranks.get(k).is_some_and(Option::is_none)
                && c.correlations
                    .iter()
                    .any(|w| w.a == input.name || w.b == input.name)
        })
    }

    /// The results, once every piece is in.
    fn finish(self, c: &Compiled, blocks: &[Block]) -> McResults {
        let trials: u64 = blocks
            .iter()
            .map(|b| {
                b.outputs
                    .first()
                    .or(b.inputs.first())
                    .map_or(0, |col| col.len() as u64)
            })
            .sum();
        let basis = if c.batched() {
            IntervalBasis::Batches {
                batches: blocks.len() as u64,
                size: BATCH,
            }
        } else if c.paired() {
            IntervalBasis::Pairs { pairs: trials / 2 }
        } else {
            IntervalBasis::Trials
        };
        // The tornado, which takes no sampling, with the rank correlations, the widest swing
        // first (inputs with equal swings in the order the model has them).
        let mut outputs = self.outputs;
        for (o, (result, mut influence)) in outputs.iter_mut().zip(c.tornado()).enumerate() {
            for (v, entry) in influence.inputs.iter_mut().enumerate() {
                entry.rank_correlation = self
                    .influence
                    .rho
                    .get(v)
                    .and_then(|row| row.get(o))
                    .copied()
                    .flatten();
            }
            influence.inputs.sort_by(|a, b| {
                let width = |x: &InputInfluence| x.swing().unwrap_or(-1.0);
                width(b).total_cmp(&width(a))
            });
            result.influence = influence;
        }
        McResults {
            trials,
            requested_trials: trials,
            interval: basis,
            seed: c.seed,
            sampling: c.sampling,
            inputs: self.inputs,
            outputs,
            correlations: self.correlations,
            stop: self.stop,
        }
    }
}

/// Input (or output) `k`'s values across `blocks`, in trial order.
fn column(blocks: &[Block], k: usize, input: bool) -> Vec<f64> {
    blocks
        .iter()
        .filter_map(|b| {
            if input {
                b.inputs.get(k)
            } else {
                b.outputs.get(k)
            }
        })
        .flatten()
        .copied()
        .collect()
}

/// Output `o`'s finite values in each block.
fn per_block(blocks: &[Block], o: usize) -> Vec<Vec<f64>> {
    blocks
        .iter()
        .map(|b| {
            b.outputs
                .get(o)
                .map(|c| c.iter().copied().filter(|v| v.is_finite()).collect())
                .unwrap_or_default()
        })
        .collect()
}

/// Output `o`'s finite values in each antithetic pair (trials 2j and 2j + 1 of a block): a pair
/// with one trial that has no number is its other trial alone, and one with neither is empty.
fn per_pair(blocks: &[Block], o: usize) -> Vec<Vec<f64>> {
    blocks
        .iter()
        .filter_map(|b| b.outputs.get(o))
        .flat_map(|c| {
            c.chunks(2).map(|pair| {
                pair.iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .collect::<Vec<f64>>()
            })
        })
        .collect()
}

/// The independent units an interval is across: each block's finite values, or each pair's.
fn per_unit(blocks: &[Block], o: usize, pairs: bool) -> Vec<Vec<f64>> {
    if pairs {
        per_pair(blocks, o)
    } else {
        per_block(blocks, o)
    }
}

/// The mean of each unit that has a valid trial (a unit with none is left out).
fn means_of(units: &[Vec<f64>]) -> Vec<f64> {
    units
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| v.iter().sum::<f64>() / v.len() as f64)
        .collect()
}

/// The mean over all the valid trials of antithetic pairs, with the 95% Student-t interval of
/// the ratio estimator of the mean of clustered trials (Cochran, *Sampling Techniques*, 3rd ed.,
/// Wiley, 1977, §2.11 and §6.4): each pair j is a cluster of `n_j` valid trials (2, or 1 where
/// one trial has no number) with total `y_j`; the pairs are the independent units, so
/// R = Σy_j / Σn_j and
/// Var(R) ≈ Σ(y_j − R n_j)² / ((k − 1) k n̄²), with k the pairs that have a valid trial and
/// n̄ the mean `n_j`, on k − 1 degrees of freedom. A pair with no valid trial is left out.
/// With every pair complete this is the mean of the pair means and the usual interval across
/// them (Glasserman, 2003, §4.2). Where a pair has lost a trial it is still the mean of the valid
/// trials, which the mean of the pair means is not (it gives a lone trial the weight of a whole
/// pair), and the interval allows for the pairs' different sizes. `std_dev` is the one for which
/// `half_width` = t · `std_dev` / √k. `None` with no pair.
fn ratio_summary(pairs: &[Vec<f64>]) -> Option<Summary> {
    let units: Vec<(f64, f64)> = pairs
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| (v.iter().sum::<f64>(), v.len() as f64))
        .collect();
    let k = units.len();
    let (total, count) = units
        .iter()
        .fold((0.0, 0.0), |(y, n), (uy, un)| (y + uy, n + un));
    if k == 0 || count <= 0.0 {
        return None;
    }
    let mean = total / count;
    if k == 1 {
        return Some(Summary {
            n: 1,
            mean,
            std_dev: 0.0,
            half_width: f64::INFINITY,
        });
    }
    // Values that are all the same have no spread, exactly (a sum of them divided by their
    // count need not give them back).
    let first = pairs.iter().flatten().next().copied();
    if let Some(v) = first
        && pairs.iter().flatten().all(|x| *x == v)
    {
        return Some(Summary {
            n: k as u64,
            mean: v,
            std_dev: 0.0,
            half_width: 0.0,
        });
    }
    let kf = k as f64;
    let residual: f64 = units
        .iter()
        .map(|(y, n)| {
            let miss = y - mean * n;
            miss * miss
        })
        .sum();
    let std_dev = (residual / (kf - 1.0)).sqrt() / (count / kf);
    let half_width = match t_critical_95(k as u64 - 1) {
        Some(t) => t * std_dev / kf.sqrt(),
        None => f64::INFINITY,
    };
    Some(Summary {
        n: k as u64,
        mean,
        std_dev,
        half_width,
    })
}

/// Whether every antithetic pair that has a valid trial has both (none has lost one to a value
/// with no number).
fn all_complete(pairs: &[Vec<f64>]) -> bool {
    pairs.iter().all(|v| v.is_empty() || v.len() == 2)
}

/// The summary across antithetic pairs: with every pair complete, the mean of the pair means
/// and the Student-t interval across them (Glasserman, 2003, §4.2), worked out as for batches;
/// otherwise the ratio estimator's ([`ratio_summary`]).
fn pair_summary(pairs: &[Vec<f64>]) -> Option<Summary> {
    if all_complete(pairs) {
        Summary::of(&means_of(pairs))
    } else {
        ratio_summary(pairs)
    }
}

/// Output `o`'s summary across its independent units: the mean and ± of the batches' means, or
/// of the pairs ([`pair_summary`]). The one set of numbers the reported interval and a
/// sequential stop's precision both use.
fn unit_summary(blocks: &[Block], o: usize, pairs: bool) -> Option<Summary> {
    if pairs {
        pair_summary(&per_pair(blocks, o))
    } else {
        Summary::of(&means_of(&per_block(blocks, o)))
    }
}

/// The half-width of the 95% Student-t interval of the mean of `xs` (independent values), or
/// `None` with fewer than two.
fn t_half_width(xs: &[f64]) -> Option<f64> {
    let s = Summary::of(xs)?;
    let t = t_critical_95(s.n.checked_sub(1)?)?;
    Some(t * s.std_dev / (s.n as f64).sqrt()).filter(|h| h.is_finite())
}

/// Replaces an output's intervals by those across batches, or across antithetic pairs where
/// `pairs`: the mean's from the batch (pair) means, the target's from the batch (pair)
/// proportions (clamped to [0, 1]); none with fewer than two of them, and none for the target
/// when every one gave the same proportion (their spread says nothing about how far the chance
/// may be from it, and a width of 0 would claim it is exact).
///
/// With antithetic pairs the mean stays the mean of all the valid trials (the finite-trial
/// estimate, which is also what the target's probability is the share of), and its interval is
/// the ratio estimator's across pairs ([`ratio_summary`]), which allows for a pair that has lost
/// a trial to a value with no number; the target's probability gets the same, on the trials'
/// hits. Where every pair is complete these are the mean of the pair means and the interval
/// across them. Percentiles, the extremes and the histogram are over all valid trials.
fn by_units(r: &mut OutputResult, out: &McOutput, blocks: &[Block], o: usize, pairs: bool) {
    let each = per_unit(blocks, o, pairs);
    if pairs {
        let s = pair_summary(&each);
        r.half_width = s
            .filter(|s| s.n >= 2)
            .map(|s| s.half_width)
            .filter(|h| h.is_finite());
        r.interval_count = s.map_or(0, |s| s.n);
        // With every pair complete the mean of the pair means is the mean of the trials; the
        // one worked out for the interval is kept, as it always was.
        if all_complete(&each)
            && let Some(s) = s
        {
            r.mean = Some(s.mean);
        }
        if let (Some(t), Some(result)) = (out.target, r.target.as_mut()) {
            let hits: Vec<Vec<f64>> = each
                .iter()
                .map(|v| v.iter().map(|x| f64::from(u8::from(t.met(*x)))).collect())
                .collect();
            result.interval = result
                .probability
                .zip(
                    pair_summary(&hits)
                        .filter(|s| s.n >= 2)
                        .map(|s| s.half_width)
                        .filter(|h| h.is_finite() && *h > 0.0),
                )
                .map(|(p, h)| ((p - h).max(0.0), (p + h).min(1.0)));
        }
        return;
    }
    let means = means_of(&each);
    r.half_width = t_half_width(&means);
    r.interval_count = means.len() as u64;
    if let (Some(t), Some(result)) = (out.target, r.target.as_mut()) {
        let shares: Vec<f64> = each
            .iter()
            .filter(|v| !v.is_empty())
            .map(|v| v.iter().filter(|x| t.met(**x)).count() as f64 / v.len() as f64)
            .collect();
        result.interval = result
            .probability
            .zip(t_half_width(&shares).filter(|h| *h > 0.0))
            .map(|(p, h)| ((p - h).max(0.0), (p + h).min(1.0)));
    }
}

/// Output `o`'s finite values across `blocks`.
fn finite(blocks: &[Block], o: usize) -> Vec<f64> {
    blocks
        .iter()
        .filter_map(|b| b.outputs.get(o))
        .flatten()
        .copied()
        .filter(|v| v.is_finite())
        .collect()
}

/// A run's results.
#[derive(Debug, Clone, PartialEq)]
pub struct McResults {
    /// The trials run: whole batches where the intervals are across batches.
    pub trials: u64,
    /// The trials asked for (fewer than `trials` when rounded up to whole batches, or for a
    /// sequential run its first look).
    pub requested_trials: u64,
    /// What the intervals are across.
    pub interval: IntervalBasis,
    pub seed: u64,
    pub sampling: Sampling,
    pub inputs: Vec<InputResult>,
    pub outputs: Vec<OutputResult>,
    /// Each correlation asked for, with the rank correlation the trials have.
    pub correlations: Vec<CorrelationResult>,
    /// How a sequential run went; `None` for a fixed one.
    pub stop: Option<StopReport>,
}

/// What a run's intervals are across.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalBasis {
    /// Independent trials (plain random sampling, no correlations): Student-t for the mean,
    /// Wilson's score interval for a target's probability.
    Trials,
    /// Independent batches of `size` trials (Latin hypercube sampling or correlations, which
    /// make the trials within a batch dependent): Student-t on the batch means and on the batch
    /// proportions, with `batches` − 1 degrees of freedom.
    Batches { batches: u64, size: u64 },
    /// Independent pairs of trials (antithetic sampling): each pair's two trials use u and
    /// 1 - u, so they depend on each other and the pairs do not; Student-t on the pair means
    /// and on the pair proportions (the ratio estimator's where a pair has lost a trial), with
    /// `pairs` - 1 degrees of freedom.
    Pairs { pairs: u64 },
}

/// What an input's draws were, to check them against its distribution.
#[derive(Debug, Clone, PartialEq)]
pub struct InputResult {
    pub name: String,
    pub unit: String,
    pub mean: Option<f64>,
    pub std_dev: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The distribution's own mean, where it has a closed form.
    pub expected_mean: Option<f64>,
}

/// An output's results.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputResult {
    pub name: String,
    pub unit: String,
    /// The output's role in the model: an answer, or a working step.
    pub role: OutputRole,
    /// The summary the model asks for beside the mean, if any ([`OutputSummary::of`]).
    pub summary: Option<OutputSummary>,
    /// Trials whose value is a finite number.
    pub valid: u64,
    /// Trials whose value is not (left out of everything below).
    pub invalid: u64,
    pub mean: Option<f64>,
    /// Half-width of the 95% Student-t interval of the mean, across trials or across batches
    /// ([`IntervalBasis`]); `None` without two of them.
    pub half_width: Option<f64>,
    /// How many values the intervals are across: this output's valid trials, or the batches
    /// that have a valid trial of it (so the run's count less those left out).
    pub interval_count: u64,
    /// Every value the interval would be across was the same (two or more of them), so its
    /// spread is 0 and `half_width` is `None`: a width of 0 would claim the mean is exact,
    /// which a run can only show if it knows the output cannot vary, and a rare event the trials
    /// did not reach is exactly what they would not show. Say "no variation observed".
    pub no_variation: bool,
    pub std_dev: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// (percentile from 0 to 100, value), ascending.
    pub percentiles: Vec<(f64, f64)>,
    pub target: Option<TargetResult>,
    pub histogram: Histogram,
    /// Points (x, share of trials at or below x) of the empirical cumulative distribution, at
    /// every 1% (its quantiles), for a chart.
    pub cdf: Vec<(f64, f64)>,
    /// Which inputs it depends on.
    pub influence: Influence,
    /// The output's control variates and the controlled estimate, if it has controls. The
    /// fields above are the uncontrolled results and stay as they are.
    pub controlled: Option<Controlled>,
}

/// Which inputs an output depends on, two ways. The tornado holds every input at its median and
/// moves one at a time to its 10th and its 90th percentile ([`SWING_LOW`], [`SWING_HIGH`]; the
/// swing of decision analysis, Clemen and Reilly, *Making Hard Decisions*, 3rd ed., Cengage,
/// 2014): no sampling, and an input's effect with the others held still. The rank correlation
/// (Spearman's) is of the trials' values of the input and of the output, so it is the input's
/// effect together with that of the inputs it is correlated with. An input with a constant
/// distribution is left out of both.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Influence {
    /// The output with every input at its median; `None` if that is not a number.
    pub base: Option<f64>,
    /// Each input that varies, the widest swing first.
    pub inputs: Vec<InputInfluence>,
}

/// One input's influence on an output.
#[derive(Debug, Clone, PartialEq)]
pub struct InputInfluence {
    pub input: String,
    /// The input's 10th and 90th percentiles.
    pub p10: f64,
    pub p90: f64,
    /// The output with this input at its 10th and at its 90th percentile and the others at their
    /// medians; `None` if it is not a number there.
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Spearman's rank correlation of the input with the output across the trials where the
    /// output has a number; `None` if either has no spread, or with fewer than two trials.
    pub rank_correlation: Option<f64>,
}

impl InputInfluence {
    /// How far the output moves from the input's 10th to its 90th percentile (always 0 or more);
    /// `None` if either end is not a number.
    pub fn swing(&self) -> Option<f64> {
        Some((self.high? - self.low?).abs())
    }

    /// Whether the output at the input's median (`base`, with every input at its median) lies
    /// outside the values at its 10th and 90th percentiles: the output then goes up and down as
    /// the input goes from one end to the other (a square, say), so the two endpoints, which
    /// are all the swing looks at, understate its effect or show none. `false` if any of the
    /// three is not a number.
    pub fn not_monotone(&self, base: Option<f64>) -> bool {
        let (Some(base), Some(low), Some(high)) = (base, self.low, self.high) else {
            return false;
        };
        let slack = 1e-9 * (base.abs() + low.abs() + high.abs());
        base < low.min(high) - slack || base > low.max(high) + slack
    }
}

/// The chance of meeting an output's target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TargetResult {
    pub target: McTarget,
    pub met: u64,
    pub of: u64,
    pub probability: Option<f64>,
    /// The 95% interval: Wilson's score interval across trials, or Student-t on the batch
    /// proportions ([`IntervalBasis`]).
    pub interval: Option<(f64, f64)>,
}

/// Equal-width bins from the least value to the greatest.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Histogram {
    /// Bin edges, one more than the counts.
    pub edges: Vec<f64>,
    pub counts: Vec<u64>,
}

/// A correlation asked for and the one the trials have.
#[derive(Debug, Clone, PartialEq)]
pub struct CorrelationResult {
    pub a: String,
    pub b: String,
    pub target: f64,
    pub achieved: Option<f64>,
}

/// How a sequential run went.
#[derive(Debug, Clone, PartialEq)]
pub struct StopReport {
    pub relative: f64,
    pub max: u64,
    pub reason: Reason,
    /// The trials after each look.
    pub looks: Vec<u64>,
    /// For each output, whether its mean was within the share asked for at the stop. A run
    /// stops on its target with some output not settled when every one of those gave the same
    /// value in every trial: no variation was observed, which does not establish its precision.
    pub settled: Vec<bool>,
}

/// A run made a few batches at a time ([`Compiled::stepper`]), so a window can draw between
/// them: it says which batches it wants ([`Stepper::wanted`]), takes them as they are made
/// ([`Stepper::deliver`]), and once every batch it asked for is in, it looks at the results:
/// a fixed run, or a sequential one that has stopped, has its results
/// ([`Stepper::take_results`]); a sequential one that goes on wants more. The looks fall at the
/// same numbers of trials however the batches are handed over, so the results are those of
/// [`Compiled::run_with`].
#[derive(Debug, Clone)]
pub struct Stepper {
    options: RunOptions,
    /// A sequential run's most trials; `None` for a fixed run.
    max: Option<u64>,
    /// The trials asked for so far.
    asked: u64,
    /// The trials made so far.
    made: u64,
    blocks: Vec<Block>,
    /// The batches asked for, the first `next` of them made.
    wanted: Vec<BlockJob>,
    next: usize,
    /// The trials at each look so far.
    looks: Vec<u64>,
    /// The results being worked out, a piece at a time, once the run has all its batches.
    summing: Option<Summing>,
    results: Option<McResults>,
    /// The run has its results (taken or not).
    done: bool,
}

impl Stepper {
    /// The batches wanted next, in order: those asked for and not yet made.
    pub fn wanted(&self) -> &[BlockJob] {
        self.wanted.get(self.next..).unwrap_or(&[])
    }

    /// The trials made so far.
    pub fn made(&self) -> u64 {
        self.made
    }

    /// The trials asked for so far: a sequential run asks for more after a look.
    pub fn asked(&self) -> u64 {
        self.asked
    }

    /// The run has its results (they may have been taken).
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Every batch is in and the results are being worked out, a piece at a time
    /// ([`Stepper::summarise_step`]), so that a window can draw between the pieces.
    pub fn is_summarising(&self) -> bool {
        self.summing.is_some()
    }

    /// Works out the next piece of the results (an output's, an input's or a correlation's):
    /// the same pieces, in the same order, as [`Compiled::summarise`]. Once the last is in,
    /// [`Stepper::is_done`] is true. Nothing to do unless [`Stepper::is_summarising`].
    pub fn summarise_step(&mut self, compiled: &Compiled) {
        let Some(summing) = self.summing.as_mut() else {
            return;
        };
        if !summing.step(compiled, &self.blocks) {
            return;
        }
        if let Some(summing) = self.summing.take() {
            let mut results = summing.finish(compiled, &self.blocks);
            results.requested_trials = self.options.trials;
            self.results = Some(results);
            self.done = true;
        }
    }

    /// The results, once the run has them (the first call takes them).
    pub fn take_results(&mut self) -> Option<McResults> {
        self.results.take()
    }

    /// Takes batches made by `compiled` from the front of [`Stepper::wanted`], in its order (one
    /// that is not the next wanted is left out). Once every batch asked for is in, looks at the
    /// results.
    pub fn deliver(&mut self, compiled: &Compiled, blocks: Vec<Block>) {
        for b in blocks {
            if let Some(job) = self.wanted.get(self.next)
                && job.index == b.index
            {
                self.made += job.trials;
                self.next += 1;
                self.blocks.push(b);
            }
        }
        if self.next >= self.wanted.len() && !self.done && self.summing.is_none() {
            self.look(compiled);
        }
    }

    /// Every batch asked for is in: more batches for a sequential run, or else the results begin
    /// to be worked out.
    fn look(&mut self, compiled: &Compiled) {
        let step = match (self.options.stop, self.max) {
            (Some(stop), Some(max)) => Some((
                stop,
                max,
                compiled.next_look(&self.blocks, stop, self.asked, max),
            )),
            _ => None,
        };
        if let Some((_, _, Step::Continue(next))) = step
            && next > self.asked
        {
            self.wanted = jobs(self.asked, next);
            self.next = 0;
            self.asked = next;
            self.looks.push(next);
            return;
        }
        let stop = step.map(|(stop, max, step)| StopReport {
            relative: stop.relative,
            max,
            reason: match step {
                Step::Stop(reason) => reason,
                // Not expected: no more trials to go on to.
                Step::Continue(_) => Reason::MaxReached,
            },
            looks: self.looks.clone(),
            settled: compiled
                .verdicts(&self.blocks, stop)
                .iter()
                .map(|v| v.is_settled())
                .collect(),
        });
        self.summing = Some(Summing::new(&self.options.percentiles, stop));
    }
}

/// An output's results from its finite values `sorted` (ascending) among `total` trials.
fn describe_output(out: &McOutput, sorted: &[f64], total: usize, ps: &[f64]) -> OutputResult {
    let valid = sorted.len() as u64;
    let s = Summary::of(sorted);
    let target = out.target.map(|t| {
        let met = sorted.iter().filter(|v| t.met(**v)).count() as u64;
        let prop = Proportion::new(met, valid);
        TargetResult {
            target: t,
            met,
            of: valid,
            probability: prop.estimate(),
            interval: prop.wilson(0.95),
        }
    });
    OutputResult {
        name: out.name.clone(),
        unit: out.unit.clone(),
        role: out.role,
        summary: out.summary,
        valid,
        invalid: (total as u64).saturating_sub(valid),
        mean: s.map(|s| s.mean),
        half_width: s.map(|s| s.half_width).filter(|h| h.is_finite()),
        interval_count: valid,
        no_variation: false,
        std_dev: s.map(|s| s.std_dev),
        min: sorted.first().copied(),
        max: sorted.last().copied(),
        percentiles: ps
            .iter()
            .filter_map(|p| Some((*p, sorted_quantile(sorted, p / 100.0)?)))
            .collect(),
        target,
        histogram: histogram(sorted),
        cdf: (0..=100)
            .filter_map(|i| {
                let p = f64::from(i) / 100.0;
                Some((sorted_quantile(sorted, p)?, p))
            })
            .collect(),
        influence: Influence::default(),
        controlled: None,
    }
}

/// A histogram of `sorted` (ascending, finite) with as many bins as the larger of Sturges' rule
/// (log₂ n + 1) and the Freedman–Diaconis rule (bin width 2 IQR / n^(1/3)) give, as numpy's
/// `auto` estimator does (its documentation, `numpy.histogram_bin_edges`), at most 200.
pub fn histogram(sorted: &[f64]) -> Histogram {
    use stochcraft_random::math::{ln, powf};
    let (Some(&lo), Some(&hi)) = (sorted.first(), sorted.last()) else {
        return Histogram::default();
    };
    let n = sorted.len() as f64;
    if hi <= lo {
        return Histogram {
            edges: vec![lo, hi],
            counts: vec![sorted.len() as u64],
        };
    }
    let sturges = (ln(n) / std::f64::consts::LN_2).ceil() + 1.0;
    let iqr =
        sorted_quantile(sorted, 0.75).unwrap_or(hi) - sorted_quantile(sorted, 0.25).unwrap_or(lo);
    let fd = if iqr > 0.0 {
        ((hi - lo) / (2.0 * iqr / powf(n, 1.0 / 3.0))).ceil()
    } else {
        0.0
    };
    let bins = sturges.max(fd).clamp(1.0, 200.0) as usize;
    let width = (hi - lo) / bins as f64;
    let edges: Vec<f64> = (0..=bins)
        .map(|i| if i == bins { hi } else { lo + width * i as f64 })
        .collect();
    let mut counts = vec![0u64; bins];
    for v in sorted {
        let at = (((v - lo) / width) as usize).min(bins - 1);
        if let Some(c) = counts.get_mut(at) {
            *c += 1;
        }
    }
    Histogram { edges, counts }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, dist: Dist) -> McInput {
        McInput {
            name: name.into(),
            dist,
            unit: String::new(),
        }
    }

    fn output(name: &str, expression: &str) -> McOutput {
        McOutput {
            name: name.into(),
            expression: expression.into(),
            unit: String::new(),
            target: None,
            controls: Vec::new(),
            role: Default::default(),
            summary: None,
        }
    }

    fn codes(mc: &MonteCarlo) -> Vec<&'static str> {
        check(mc).iter().map(|p| p.code).collect()
    }

    #[test]
    fn names_and_expressions_are_checked() {
        let mut mc = MonteCarlo {
            inputs: vec![
                input("a", Dist::Constant(1.0)),
                input("b", Dist::Uniform { min: 1.0, max: 0.0 }),
            ],
            outputs: vec![
                output("total", "$a + $later"),
                output("later", "$a * 2"),
                output("label", "concat('x', $a)"),
                output("x y", "1"),
                output("broken", "1 +"),
                output("ghost", "$nobody"),
            ],
            ..MonteCarlo::default()
        };
        let got = codes(&mc);
        for want in [
            "bad_distribution",
            "not_yet_computed",
            "text_output",
            "bad_name",
            "bad_expression",
            "unknown_name",
            "unused_input",
        ] {
            assert!(got.contains(&want), "{want} missing from {got:?}");
        }
        // Errors come first.
        let first_warning = check(&mc).iter().position(|p| !p.error).unwrap_or(0);
        assert!(check(&mc)[first_warning..].iter().all(|p| !p.error));
        mc.outputs = vec![output("a", "1")];
        assert!(codes(&mc).contains(&"duplicate_name"));
        mc.outputs.clear();
        assert!(codes(&mc).contains(&"no_outputs"));
        assert!(valid_name("cost_2") && valid_name("_x") && valid_name("été"));
        assert!(!valid_name("2x") && !valid_name("a-b") && !valid_name(""));
    }

    #[test]
    fn correlations_are_checked() {
        let three = |pairs: &[(&str, &str, f64)]| MonteCarlo {
            inputs: ["a", "b", "c"]
                .iter()
                .map(|n| input(n, Dist::Uniform { min: 0.0, max: 1.0 }))
                .collect(),
            outputs: vec![output("s", "$a + $b + $c")],
            correlations: pairs
                .iter()
                .map(|(a, b, r)| McCorrelation {
                    a: (*a).into(),
                    b: (*b).into(),
                    rank: *r,
                })
                .collect(),
            ..MonteCarlo::default()
        };
        assert!(check(&three(&[("a", "b", 0.5), ("b", "c", -0.3)])).is_empty());
        assert!(codes(&three(&[("a", "a", 0.5)])).contains(&"bad_correlation"));
        assert!(codes(&three(&[("a", "b", 1.0)])).contains(&"bad_correlation"));
        assert!(codes(&three(&[("a", "z", 0.5)])).contains(&"bad_correlation"));
        assert!(codes(&three(&[("a", "b", 0.5), ("b", "a", 0.4)])).contains(&"bad_correlation"));
        assert_eq!(
            codes(&three(&[
                ("a", "b", 0.9),
                ("b", "c", 0.9),
                ("a", "c", -0.9)
            ])),
            vec!["inconsistent_correlations"]
        );
    }

    #[test]
    fn a_batch_depends_only_on_the_seed_and_its_index() {
        let mc = MonteCarlo {
            inputs: vec![
                input(
                    "x",
                    Dist::Normal {
                        mean: 0.0,
                        std_dev: 1.0,
                    },
                ),
                input("y", Dist::Exponential { mean: 2.0 }),
            ],
            outputs: vec![output("s", "$x + $y")],
            correlations: vec![McCorrelation {
                a: "x".into(),
                b: "y".into(),
                rank: 0.6,
            }],
            sampling: Sampling::LatinHypercube,
            stop: None,
        };
        let c = compile(&mc, 7).unwrap_or_else(|p| unreachable!("{p:?}"));
        let job = BlockJob {
            index: 3,
            trials: 200,
        };
        assert_eq!(c.block(job), c.block(job));
        assert_ne!(c.block(job), c.block(BlockJob { index: 4, ..job }));
        // Adding an input leaves the others' draws as they were (without correlations, which
        // pair them anew).
        let plain = MonteCarlo {
            correlations: vec![],
            ..mc.clone()
        };
        let mut more = plain.clone();
        more.inputs.push(input("z", Dist::Constant(1.0)));
        let (a, b) = (
            compile(&plain, 7).map(|c| c.block(job)),
            compile(&more, 7).map(|c| c.block(job)),
        );
        assert_eq!(
            a.map(|b| b.inputs[0].clone()),
            b.map(|b| b.inputs[0].clone())
        );
    }

    #[test]
    fn negative_constants_and_invalid_trials() {
        let mc = MonteCarlo {
            inputs: vec![
                input("discount", Dist::Constant(-5.0)),
                input(
                    "u",
                    Dist::Uniform {
                        min: -1.0,
                        max: 1.0,
                    },
                ),
            ],
            outputs: vec![
                output("price", "100 + $discount"),
                output("ratio", "1 div ($u > 0)"),
            ],
            ..MonteCarlo::default()
        };
        let c = compile(&mc, 1).unwrap_or_else(|p| unreachable!("{p:?}"));
        let r = c.run(&RunOptions {
            trials: 2_000,
            stop: None,
            percentiles: vec![],
        });
        assert_eq!(r.outputs[0].mean, Some(95.0));
        // No spread across the trials: no interval, and the result says so.
        assert_eq!(r.outputs[0].half_width, None);
        assert!(r.outputs[0].no_variation);
        // About half the trials divide by zero (infinite), and are counted apart.
        let ratio = &r.outputs[1];
        assert_eq!(ratio.valid + ratio.invalid, 2_000);
        assert!(ratio.invalid > 800 && ratio.invalid < 1_200, "{ratio:?}");
        assert_eq!(ratio.mean, Some(1.0));
    }

    #[test]
    fn histograms_cover_every_value() {
        let xs: Vec<f64> = (0..1000).map(|i| f64::from(i) / 10.0).collect();
        let h = histogram(&xs);
        assert_eq!(h.edges.len(), h.counts.len() + 1);
        assert_eq!(h.counts.iter().sum::<u64>(), 1000);
        assert_eq!(h.edges.first(), Some(&0.0));
        assert_eq!(h.edges.last(), Some(&99.9));
        assert_eq!(histogram(&[2.0, 2.0]).counts, vec![2]);
        assert_eq!(histogram(&[]), Histogram::default());
    }

    #[test]
    fn jobs_cut_trials_into_batches() {
        assert_eq!(
            jobs(0, 2_500),
            vec![
                BlockJob {
                    index: 0,
                    trials: 1_000
                },
                BlockJob {
                    index: 1,
                    trials: 1_000
                },
                BlockJob {
                    index: 2,
                    trials: 500
                },
            ]
        );
        assert_eq!(jobs(2_000, 3_000).first().map(|j| j.index), Some(2));
        assert!(jobs(5, 5).is_empty());
    }

    /// A run made one batch at a time, as the window makes it between frames, has the results
    /// of one made at once: fixed, and sequential with its looks at the same trials.
    #[test]
    fn a_run_made_a_batch_at_a_time_is_the_same_run() {
        let mc = MonteCarlo {
            inputs: vec![
                input(
                    "x",
                    Dist::Normal {
                        mean: 10.0,
                        std_dev: 3.0,
                    },
                ),
                input("y", Dist::Exponential { mean: 2.0 }),
            ],
            outputs: vec![output("s", "$x + $y")],
            correlations: vec![],
            sampling: Sampling::Random,
            stop: None,
        };
        let c = compile(&mc, 11).unwrap_or_else(|p| unreachable!("{p:?}"));
        for stop in [
            None,
            Some(McStop {
                relative: 0.002,
                max: 40_000,
            }),
        ] {
            let options = RunOptions {
                trials: 2_500,
                stop,
                percentiles: vec![],
            };
            let at_once = c.run(&options);
            let mut stepper = c.stepper(&options);
            let mut steps = 0;
            let mut pieces = 0;
            while !stepper.is_done() && steps < 1_000 {
                if stepper.is_summarising() {
                    // The results come one output, input or correlation at a time.
                    assert!(stepper.take_results().is_none());
                    stepper.summarise_step(&c);
                    pieces += 1;
                } else {
                    let next: Vec<BlockJob> = stepper.wanted().iter().take(1).copied().collect();
                    let blocks = next.iter().map(|j| c.block(*j)).collect();
                    stepper.deliver(&c, blocks);
                    assert!(stepper.made() <= stepper.asked());
                }
                steps += 1;
            }
            // Two inputs; for the output a step to copy its values, one to sort them (all in one
            // chunk here) and one to describe them; then the rank correlations of the inputs
            // with it, ranked a piece at a time too.
            assert!(pieces > 5, "{stop:?}: {pieces}");
            assert_eq!(stepper.take_results(), Some(at_once), "{stop:?}");
            assert!(stepper.is_done());
        }
    }
    fn model(sampling: Sampling, stop: Option<McStop>) -> MonteCarlo {
        MonteCarlo {
            inputs: vec![input("x", Dist::Uniform { min: 0.0, max: 1.0 })],
            outputs: vec![output("y", "$x")],
            correlations: vec![],
            sampling,
            stop,
        }
    }

    /// Sequential runs of Latin hypercube sampling or correlated inputs are whole batches, so a
    /// most below one batch is refused, not raised; random sampling can stop after 500.
    #[test]
    fn a_most_below_one_batch_is_refused_where_runs_are_whole_batches() {
        let stop = Some(McStop {
            relative: 0.01,
            max: 500,
        });
        assert!(codes(&model(Sampling::LatinHypercube, stop)).contains(&"bad_stop"));
        assert!(compile(&model(Sampling::LatinHypercube, stop), 1).is_err());
        assert!(!codes(&model(Sampling::Random, stop)).contains(&"bad_stop"));
        let mut mc = model(Sampling::Random, stop);
        mc.inputs
            .push(input("z", Dist::Uniform { min: 0.0, max: 1.0 }));
        mc.correlations.push(McCorrelation {
            a: "x".into(),
            b: "z".into(),
            rank: 0.5,
        });
        assert!(codes(&mc).contains(&"bad_stop"));
        let stop = Some(McStop {
            relative: 0.01,
            max: 1_000,
        });
        assert!(!codes(&model(Sampling::LatinHypercube, stop)).contains(&"bad_stop"));
    }

    /// When every batch meets its target alike, their spread gives no interval (not a width of
    /// 0), and the interval of the mean still says how many batches it is across.
    #[test]
    fn identical_batch_shares_give_no_interval() {
        let mut mc = model(Sampling::LatinHypercube, None);
        if let Some(o) = mc.outputs.first_mut() {
            o.target = Some(McTarget::AtMost(2.0));
        }
        let c = compile(&mc, 3).unwrap_or_else(|p| unreachable!("{p:?}"));
        let r = c.run(&RunOptions {
            trials: 4_000,
            stop: None,
            percentiles: vec![],
        });
        let out = &r.outputs[0];
        let Some(t) = out.target else {
            unreachable!("the output has a target")
        };
        assert_eq!(t.probability, Some(1.0));
        assert_eq!(t.interval, None);
        assert_eq!(out.interval_count, 4);
        assert!(out.half_width.is_some());
    }

    /// An output's interval counts the values it is across: its valid trials, or the batches
    /// with one.
    #[test]
    fn an_interval_counts_what_it_is_across() {
        let mc = MonteCarlo {
            inputs: vec![input("x", Dist::Uniform { min: 0.0, max: 1.0 })],
            outputs: vec![output("y", "1 div ($x - $x)"), output("z", "$x")],
            ..MonteCarlo::default()
        };
        let c = compile(&mc, 5).unwrap_or_else(|p| unreachable!("{p:?}"));
        let r = c.run(&RunOptions {
            trials: 100,
            stop: None,
            percentiles: vec![],
        });
        assert_eq!(r.outputs[0].valid, 0);
        assert_eq!(r.outputs[0].interval_count, 0);
        assert_eq!(r.outputs[1].interval_count, 100);
    }

    /// Values in a spread of lengths, with the odd ones (infinities, both zeros, not a number),
    /// sorted a chunk and a merge budget at a time, come out as `sort_by(total_cmp)` has them.
    #[test]
    fn a_sort_made_in_pieces_is_the_whole_sort() {
        let mut seed = 12345_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1_u64 << 53) as f64
        };
        for n in [0, 1, 2, 63, 64, 65, 127, 129, 1_000, 1_003] {
            let mut values: Vec<f64> = (0..n).map(|_| next() * 200.0 - 100.0).collect();
            if n > 8 {
                values[1] = f64::INFINITY;
                values[2] = f64::NEG_INFINITY;
                values[3] = 0.0;
                values[4] = -0.0;
                values[5] = f64::NAN;
                values[6] = 7.0;
                values[7] = 7.0;
            }
            let mut want = values.clone();
            want.sort_by(f64::total_cmp);
            for (chunk, budget) in [(64, 50), (1, 1), (7, 1_000), (100_000, 100_000)] {
                let mut sorter = Sorter::new(values.clone(), chunk, budget, f64::total_cmp);
                let mut steps = 0;
                while !sorter.is_done() {
                    sorter.step();
                    steps += 1;
                    assert!(steps < 1_000_000, "n {n}, chunk {chunk}");
                }
                let got: Vec<u64> = sorter.into_sorted().iter().map(|v| v.to_bits()).collect();
                let want: Vec<u64> = want.iter().map(|v| v.to_bits()).collect();
                assert_eq!(got, want, "n {n}, chunk {chunk}, budget {budget}");
            }
        }
    }

    /// Results worked out with a small chunk and merge budget (so many pieces) are the results
    /// worked out with the usual sizes, whatever the columns hold.
    #[test]
    fn results_in_small_pieces_are_the_same_results() {
        let mc = MonteCarlo {
            inputs: vec![input("x", Dist::Uniform { min: 0.0, max: 1.0 })],
            outputs: vec![
                McOutput {
                    target: Some(McTarget::AtMost(2.0)),
                    ..output("y", "$x * 3")
                },
                output("gap", "1 div ($x - $x)"),
                output("some", "if($x > 0.5, $x, 1 div ($x - $x))"),
            ],
            correlations: vec![],
            sampling: Sampling::LatinHypercube,
            stop: None,
        };
        let c = compile(&mc, 9).unwrap_or_else(|p| unreachable!("{p:?}"));
        let blocks: Vec<Block> = jobs(0, 2_500).iter().map(|j| c.block(*j)).collect();
        let whole = c.summarise(&blocks, &[1.0, 99.0]);
        let mut small = Summing::new(&[1.0, 99.0], None);
        small.chunk = 100;
        small.budget = 37;
        let mut steps = 0;
        while !small.step(&c, &blocks) {
            steps += 1;
        }
        assert!(steps > 100, "{steps} pieces");
        let mut got = small.finish(&c, &blocks);
        got.requested_trials = got.trials;
        assert_eq!(got, whole);
        assert!(whole.outputs[2].invalid > 0 && whole.outputs[2].valid > 0);
        assert_eq!(whole.outputs[1].valid, 0);
    }

    /// Ranks made by sorting (value, trial) pairs in small pieces, with many ties, are those
    /// `rank_correlation` makes whole: the same correlation to the last bit.
    #[test]
    fn ranks_made_in_pieces_give_rank_correlation_bit_for_bit() {
        let mut seed = 99_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1_u64 << 53) as f64
        };
        for n in [0, 1, 2, 3, 70, 1_003] {
            // Values to one place of decimals, so that many are tied; both zeros among them.
            let x: Vec<f64> = (0..n).map(|_| (next() * 30.0).round() / 10.0).collect();
            let mut y: Vec<f64> = x
                .iter()
                .map(|v| (v * 2.0 + next() * 4.0).round() / 10.0)
                .collect();
            if n > 5 {
                y[2] = 0.0;
                y[3] = -0.0;
            }
            let in_pieces = |v: &[f64]| {
                let pairs: Vec<(f64, usize)> = v.iter().copied().zip(0..).collect();
                let mut sorter = Sorter::new(pairs, 64, 50, correlate::pair_order);
                while !sorter.is_done() {
                    sorter.step();
                }
                correlate::assign_ranks(&sorter.into_sorted())
            };
            let got = correlate::correlation_of_ranks(&in_pieces(&x), &in_pieces(&y));
            let want = rank_correlation(&x, &y);
            assert_eq!(got.map(f64::to_bits), want.map(f64::to_bits), "n {n}");
            if n >= 70 {
                assert!(got.is_some(), "n {n}");
            }
        }
    }

    /// Correlations worked out in small pieces (each input ranked once) are those of the usual
    /// sizes, and `rank_correlation`'s on the same columns.
    #[test]
    fn correlations_in_small_pieces_are_the_same_correlations() {
        let u = || Dist::Uniform { min: 0.0, max: 1.0 };
        let mc = MonteCarlo {
            inputs: vec![input("x", u()), input("y", u()), input("z", u())],
            outputs: vec![output("s", "$x + $y + $z")],
            correlations: vec![
                McCorrelation {
                    a: "x".into(),
                    b: "y".into(),
                    rank: 0.4,
                },
                McCorrelation {
                    a: "y".into(),
                    b: "z".into(),
                    rank: 0.3,
                },
                McCorrelation {
                    a: "x".into(),
                    b: "z".into(),
                    rank: 0.2,
                },
            ],
            sampling: Sampling::Random,
            stop: None,
        };
        let c = compile(&mc, 4).unwrap_or_else(|p| unreachable!("{p:?}"));
        let blocks: Vec<Block> = jobs(0, 2_500).iter().map(|j| c.block(*j)).collect();
        let whole = c.summarise(&blocks, &[]);
        let mut small = Summing::new(&[], None);
        small.chunk = 100;
        small.budget = 37;
        while !small.step(&c, &blocks) {}
        let mut got = small.finish(&c, &blocks);
        got.requested_trials = got.trials;
        assert_eq!(got, whole);
        let col = |k| column(&blocks, k, true);
        for (r, (a, b)) in whole.correlations.iter().zip([(0, 1), (1, 2), (0, 2)]) {
            let want = rank_correlation(&col(a), &col(b));
            assert!(want.is_some());
            assert_eq!(r.achieved.map(f64::to_bits), want.map(f64::to_bits));
        }
    }

    /// With antithetic pairs where some have one trial with no number, the reported mean is the
    /// mean of the valid trials (not of the pair means, which would give a lone trial the weight
    /// of a whole pair), the ± is the ratio estimator's across pairs, and the sequential stop
    /// judges those same numbers.
    #[test]
    fn paired_mean_is_the_trials_mean_with_a_ratio_interval_that_the_stop_shares() {
        let nan = f64::NAN;
        // Pairs: (10, 20) -> total 30 of 2; (nan, 100) -> 100 of 1; (40, nan) -> 40 of 1;
        // (nan, nan) dropped; (30, 50) -> 80 of 2. The mean of the six valid trials is
        // 250 / 6 = 41.67; the mean of the pair means (15, 100, 40, 40) would be 48.75.
        // Cochran's ratio estimator: the residuals y - R n are -53.33, 58.33, -1.667 and
        // -3.333, their squares sum to 6261.1, so with k = 4 pairs and n-bar = 1.5 the
        // standard error is sqrt(6261.1 / 3) / 1.5 / sqrt(4) = 15.228, and the half-width is
        // t(3) = 3.182 times it, 48.454.
        let y = vec![10.0, 20.0, nan, 100.0, 40.0, nan, nan, nan, 30.0, 50.0];
        let block = Block {
            index: 0,
            inputs: vec![vec![0.5; y.len()]],
            outputs: vec![y],
        };
        let mut mc = model(Sampling::Antithetic, None);
        mc.outputs = vec![output("y", "$x")];
        let c = compile(&mc, 1).unwrap_or_else(|p| unreachable!("{p:?}"));
        let blocks = [block];
        let results = c.summarise(&blocks, &[]);
        let r = &results.outputs[0];
        let want = 48.454;
        assert!(
            (r.mean.unwrap_or(f64::NAN) - 250.0 / 6.0).abs() < 1e-12,
            "{:?}",
            r.mean
        );
        assert!(
            (r.half_width.unwrap_or(f64::NAN) - want).abs() < 0.01,
            "{:?}",
            r.half_width
        );
        assert_eq!(r.interval_count, 4);
        // The sequential stop judges the same numbers.
        let s = unit_summary(&blocks, 0, true).unwrap_or_else(|| unreachable!("a summary"));
        assert!((s.mean - r.mean.unwrap_or(f64::NAN)).abs() < 1e-12);
        assert!(
            (s.half_width - r.half_width.unwrap_or(f64::NAN)).abs() < 1e-12,
            "{} {want}",
            s.half_width
        );
        // Everything else is over the six valid trials.
        assert_eq!((r.valid, r.invalid), (6, 4));
        assert_eq!((r.min, r.max), (Some(10.0), Some(100.0)));
        // A stop far tighter than the interval goes on.
        let stop = McStop {
            relative: 0.001,
            max: 1_000,
        };
        assert!(matches!(
            c.next_look(&blocks, stop, 10, 1_000),
            Step::Continue(_)
        ));
    }

    /// Results of antithetic pairs whose values are `y`, an output `y` with a target `y >= 100`.
    fn paired_results(y: Vec<f64>, target: Option<McTarget>) -> OutputResult {
        let block = Block {
            index: 0,
            inputs: vec![vec![0.5; y.len()]],
            outputs: vec![y],
        };
        let mut mc = model(Sampling::Antithetic, None);
        mc.outputs = vec![output("y", "$x")];
        mc.outputs[0].target = target;
        let c = compile(&mc, 1).unwrap_or_else(|p| unreachable!("{p:?}"));
        let mut results = c.summarise(&[block], &[]);
        results.outputs.remove(0)
    }

    /// Pairs that are mostly 100 when complete and 0 when a lone trial: the mean is the trials'
    /// own (and the share meeting `>= 100` is the same number over 100), not the mean of the
    /// pair means, which gives each lone 0 the weight of a pair of 100s.
    #[test]
    fn incomplete_pairs_keep_the_trials_mean_and_the_target_share() {
        let nan = f64::NAN;
        let mut y = Vec::new();
        for _ in 0..25 {
            y.extend([100.0, 100.0]); // a complete pair
        }
        for _ in 0..50 {
            y.extend([0.0, nan]); // a lone 0
        }
        // 50 trials of 100 and 50 of 0: mean 50; the mean of the pair means (25 at 100 and 50 at
        // 0) would be 33.33.
        let r = paired_results(y, Some(McTarget::AtLeast(100.0)));
        assert_eq!((r.valid, r.invalid), (100, 50));
        assert!(
            (r.mean.unwrap_or(f64::NAN) - 50.0).abs() < 1e-12,
            "{:?}",
            r.mean
        );
        let t = r.target.unwrap_or_else(|| unreachable!());
        assert_eq!(t.probability, Some(0.5));
        // The ± is the ratio estimator's: the pairs are 25 of (total 200, 2 trials) and 50 of
        // (0, 1), so y - R n (R = 50) is 100 and -50, and with k = 75 pairs and n-bar = 100 / 75
        // the standard error is sqrt(sum of squares / 74) / n-bar / sqrt(75).
        let (k, nbar) = (75.0_f64, 100.0 / 75.0);
        let resid: f64 = 25.0 * 100.0 * 100.0 + 50.0 * 50.0 * 50.0;
        let se = (resid / (k - 1.0)).sqrt() / nbar / k.sqrt();
        let want = t_critical_95(74).unwrap_or(f64::NAN) * se;
        assert!(
            (r.half_width.unwrap_or(f64::NAN) - want).abs() < 1e-9,
            "{:?} {want}",
            r.half_width
        );
        assert_eq!(r.interval_count, 75);
        let (lo, hi) = t.interval.unwrap_or_else(|| unreachable!());
        assert!(lo < 0.5 && 0.5 < hi && (hi - lo) / 2.0 > 0.01, "{lo} {hi}");
    }

    /// With every pair complete the mean is the mean of the pair means and the interval the
    /// usual Student-t one across them (the same numbers, to the bit, as before incomplete
    /// pairs were allowed for), so complete-pair runs are as they were.
    #[test]
    fn complete_pairs_give_the_interval_across_the_pair_means() {
        let y = vec![1.0, 3.0, 2.0, 6.0, 5.0, 5.0, 0.0, 4.0];
        let r = paired_results(y, None);
        let means = [2.0, 4.0, 5.0, 2.0];
        assert_eq!(r.mean, Summary::of(&means).map(|s| s.mean));
        assert_eq!(r.half_width, t_half_width(&means));
    }

    /// A constant that does not add up exactly (0.1) has no spread whether the pairs are
    /// complete or one has lost a trial, so the result says no variation was observed (and a
    /// sequential stop is not told the interval is settled by a width of 1e-17).
    #[test]
    fn a_constant_that_does_not_add_up_exactly_has_no_spread() {
        let nan = f64::NAN;
        for lone in [false, true] {
            let mut y: Vec<f64> = (0..4_000).map(|_| 0.1).collect();
            if lone {
                y.extend([0.1, nan]);
            }
            let block = Block {
                index: 0,
                inputs: vec![vec![0.5; y.len()]],
                outputs: vec![y],
            };
            let mut mc = model(Sampling::Antithetic, None);
            mc.outputs = vec![output("y", "$x")];
            let c = compile(&mc, 1).unwrap_or_else(|p| unreachable!("{p:?}"));
            let blocks = [block];
            let r = c.summarise(&blocks, &[]).outputs.remove(0);
            assert_eq!((r.half_width, r.no_variation), (None, true), "{lone}");
            assert_eq!(r.mean, Some(0.1), "{lone}");
            let stop = McStop {
                relative: 0.05,
                max: 1_000_000,
            };
            assert!(
                matches!(
                    c.next_look(&blocks, stop, 4_002, 1_000_000),
                    Step::Continue(_)
                ),
                "{lone}"
            );
        }
    }

    /// Values with no spread at all (a rare event that never happened in the trials) have no
    /// interval, and the result says so instead of giving one of width 0.
    #[test]
    fn no_spread_is_no_variation_and_not_a_zero_width_interval() {
        let r = paired_results(vec![1.0; 10], None);
        assert_eq!((r.half_width, r.no_variation), (None, true));
        assert_eq!(r.mean, Some(1.0));
        let r = paired_results(vec![1.0, 2.0, 3.0, 4.0], None);
        assert!(r.half_width.is_some() && !r.no_variation);
    }
}
