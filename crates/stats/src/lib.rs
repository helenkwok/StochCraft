//! Statistics for simulation output.
//!
//! - [`Tally`]: running count, mean, variance, min and max of observations (Welford's update,
//!   numerically stable in one pass), e.g. time in system per customer.
//! - [`TimeWeighted`]: the time-average of a quantity that changes at discrete instants, e.g.
//!   queue length or machine utilisation.
//! - [`Summary`]: the mean of independent replications with a confidence interval from
//!   Student's t distribution, 95% unless another level is asked for ([`Summary::at`]).
//! - [`critical`]: Student's t at any confidence level, and Bonferroni's level for several
//!   intervals that must hold together.
//! - [`spread`]: the distribution of a result across replications: percentiles, the empirical
//!   cumulative distribution with its Dvoretzky–Kiefer–Wolfowitz band, and the probability of
//!   meeting a target with Wilson's interval.
//! - [`difference`]: the difference between two systems' results with a 95% confidence interval:
//!   paired-t for runs with common random numbers, Welch's two-sample t otherwise.
//! - [`gof`]: whether a distribution fitted to data is rejected by the Kolmogorov–Smirnov or
//!   Anderson–Darling test at 5%, with critical points computed or, for estimated parameters,
//!   Stephens's.
//! - [`warmup`]: where the start-up of a series ends, for choosing a warm-up: Welch's moving
//!   average of the mean across replications, to plot, and MSER-5's suggestion.
//! - [`split`]: whether the replications split into two outcomes (some runs near one value, the
//!   rest near another), so that their mean describes no actual run.
//! - [`observed`]: a simulated result checked against real data: an observed value (with its own
//!   interval where known) agrees or differs, and a bound passes, fails or cannot yet be told,
//!   by the 95% interval.
//! - [`round`]: a mean and its 95% half-width rounded to what the interval supports, as every
//!   table of results shows them.
//! - [`precision`]: how precisely the replications pin a result down, and the stopping rule of a
//!   sequential run (more replications until every result it watches is settled).

pub mod critical;
pub mod difference;
pub mod gof;
pub mod observed;
pub mod precision;
pub mod round;
pub mod split;
pub mod spread;
pub mod warmup;
pub use difference::Difference;
pub use split::Split;
pub use spread::{Ecdf, Proportion};

/// Running statistics over observations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    n: u64,
    mean: f64,
    m2: f64,
    min: f64,
    max: f64,
}

impl Tally {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an observation. Non-finite values are ignored.
    pub fn add(&mut self, x: f64) {
        if !x.is_finite() {
            return;
        }
        self.n += 1;
        if self.n == 1 {
            self.min = x;
            self.max = x;
        } else {
            self.min = self.min.min(x);
            self.max = self.max.max(x);
        }
        let delta = x - self.mean;
        self.mean += delta / self.n as f64;
        self.m2 += delta * (x - self.mean);
    }

    pub fn count(&self) -> u64 {
        self.n
    }

    /// The mean, or `None` with no observations.
    pub fn mean(&self) -> Option<f64> {
        (self.n > 0).then_some(self.mean)
    }

    /// The sample variance (n − 1 denominator), or `None` with fewer than two observations.
    pub fn variance(&self) -> Option<f64> {
        (self.n > 1).then(|| self.m2 / (self.n - 1) as f64)
    }

    pub fn std_dev(&self) -> Option<f64> {
        self.variance().map(f64::sqrt)
    }

    pub fn min(&self) -> Option<f64> {
        (self.n > 0).then_some(self.min)
    }

    pub fn max(&self) -> Option<f64> {
        (self.n > 0).then_some(self.max)
    }
}

/// The time-average of a piecewise-constant quantity.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeWeighted {
    start: f64,
    last_time: f64,
    value: f64,
    area: f64,
}

impl TimeWeighted {
    /// Starts recording `value` at time `start`.
    pub fn new(start: f64, value: f64) -> Self {
        Self {
            start,
            last_time: start,
            value,
            area: 0.0,
        }
    }

    /// The quantity changes to `value` at `time`. Times earlier than the last update are treated
    /// as the last update's time.
    pub fn set(&mut self, time: f64, value: f64) {
        let t = if time.is_finite() {
            time.max(self.last_time)
        } else {
            self.last_time
        };
        self.area += self.value * (t - self.last_time);
        self.last_time = t;
        if value.is_finite() {
            self.value = value;
        }
    }

    /// The current value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// The time-average from the start to `time`, or `None` if no time has passed.
    pub fn average(&self, time: f64) -> Option<f64> {
        let t = if time.is_finite() {
            time.max(self.last_time)
        } else {
            self.last_time
        };
        let span = t - self.start;
        (span > 0.0).then_some((self.area + self.value * (t - self.last_time)) / span)
    }

    /// The integral of the quantity over time from the start to `time` (the average times the
    /// time passed; 0 when no time has passed).
    pub fn integral(&self, time: f64) -> f64 {
        let t = if time.is_finite() {
            time.max(self.last_time)
        } else {
            self.last_time
        };
        self.area + self.value * (t - self.last_time)
    }

    /// Restarts the average at `time`, keeping the current value (to discard a warm-up period).
    pub fn reset(&mut self, time: f64) {
        let t = if time.is_finite() {
            time.max(self.last_time)
        } else {
            self.last_time
        };
        *self = Self::new(t, self.value);
    }
}

/// The two-sided 95% critical value of Student's t distribution for `df` degrees of freedom.
///
/// Exact table values (to three decimals) for 1–30, 40, 60 and 120, linear interpolation in
/// 1/df between them, and 1.960 (the normal limit) as df grows without bound.
pub fn t_critical_95(df: u64) -> Option<f64> {
    const SMALL: [f64; 30] = [
        12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
        2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
        2.052, 2.048, 2.045, 2.042,
    ];
    const LARGE: [(f64, f64); 4] = [(30.0, 2.042), (40.0, 2.021), (60.0, 2.000), (120.0, 1.980)];
    match df {
        0 => None,
        1..=30 => SMALL.get(usize::try_from(df - 1).ok()?).copied(),
        _ => {
            let x = 1.0 / df as f64;
            // Pairs bracketing df, ending with the normal limit at 1/df = 0.
            let points = LARGE
                .iter()
                .map(|(d, t)| (1.0 / d, *t))
                .chain(std::iter::once((0.0, 1.960)));
            let pts: Vec<(f64, f64)> = points.collect();
            pts.windows(2).find_map(|w| {
                let ((x0, t0), (x1, t1)) = (w[0], w[1]);
                (x <= x0 && x >= x1).then_some(t1 + (t0 - t1) * (x - x1) / (x0 - x1))
            })
        }
    }
}

/// The mean of independent replication results with a 95% confidence interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub n: u64,
    pub mean: f64,
    /// Sample standard deviation across replications (0 for a single one).
    pub std_dev: f64,
    /// Half-width of the confidence interval for the mean (infinite for a single one): 95%
    /// from [`Summary::of`], the level asked for from [`Summary::at`].
    pub half_width: f64,
}

impl Summary {
    /// Summarises `values`, ignoring non-finite ones, with a 95% interval. `None` if none are
    /// left.
    pub fn of(values: &[f64]) -> Option<Self> {
        let mut t = Tally::new();
        values.iter().for_each(|v| t.add(*v));
        let mean = t.mean()?;
        let n = t.count();
        let std_dev = t.std_dev().unwrap_or(0.0);
        let half_width = match t_critical_95(n - 1) {
            Some(tc) => tc * std_dev / (n as f64).sqrt(),
            None => f64::INFINITY,
        };
        Some(Self {
            n,
            mean,
            std_dev,
            half_width,
        })
    }

    /// Summarises `values` as [`Summary::of`] does, with the interval at confidence `level`
    /// (0.90 for 90%; [`critical::t_two_sided`]): at 0.95 exactly the same as [`Summary::of`].
    /// An unusable level gives an infinite half-width, as with a single value.
    pub fn at(values: &[f64], level: f64) -> Option<Self> {
        let mut s = Self::of(values)?;
        if level != critical::DEFAULT_LEVEL {
            s.half_width = match critical::t_two_sided(level, s.n - 1) {
                Some(tc) => tc * s.std_dev / (s.n as f64).sqrt(),
                None => f64::INFINITY,
            };
        }
        Some(s)
    }

    /// Whether `value` lies inside the confidence interval.
    pub fn contains(&self, value: f64) -> bool {
        (value - self.mean).abs() <= self.half_width
    }
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:.4} ± {:.4} (95% CI, n = {})",
            self.mean, self.half_width, self.n
        )
    }
}

/// Machine-checked properties (Kani, `cargo kani -p stochcraft-stats`; see docs/developers.md).
#[cfg(kani)]
mod proofs {
    use super::*;

    /// Over the table (1 to 30 degrees of freedom), the critical value is defined, lies between
    /// the normal limit 1.960 and t(1) = 12.706, and never rises as the degrees of freedom grow;
    /// undefined for none. (Past the table the same shape is tested for every df up to a million
    /// and at the largest values: the interpolation's floating-point division on a symbolic df is
    /// beyond the checker in CI time.) Each df is checked in turn: with one symbolic df the
    /// checker also encoded the unreachable interpolation and took up to 245 s of its 300.
    #[kani::proof]
    #[kani::unwind(31)]
    fn the_table_is_defined_bounded_and_never_rises() {
        for df in 1..30_u64 {
            let (Some(t), Some(next)) = (t_critical_95(df), t_critical_95(df + 1)) else {
                panic!("defined over the table");
            };
            assert!((1.960..=12.706).contains(&t) && (1.960..=12.706).contains(&next));
            assert!(next <= t);
        }
        assert!(t_critical_95(0).is_none());
    }

    /// The half-width of two replications' 95% interval is finite and not negative, and the mean
    /// is finite, for any finite results of moderate size (two replications, the smallest case
    /// with an interval).
    #[kani::proof]
    #[kani::unwind(4)]
    fn two_replications_give_a_finite_non_negative_half_width() {
        let (a, b): (f64, f64) = (kani::any(), kani::any());
        kani::assume(a.abs() <= 1.0e6 && b.abs() <= 1.0e6);
        let summary = Summary::of(&[a, b]);
        assert!(summary.is_some_and(|s| s.n == 2
            && s.mean.is_finite()
            && s.half_width.is_finite()
            && s.half_width >= 0.0));
    }

    /// What the interval of two replications is built from: their running mean lies between
    /// them, and the spread (sum of squared deviations) is zero exactly when they are equal, for
    /// finite results of moderate size. (Finite and non-negative alone is true of a constant.)
    /// Results that differ by less than 1e-9, a few units in the last place at 1e6, are left
    /// out: there the rounded mean can land on one of them, and the spread is rounding.
    #[kani::proof]
    fn two_results_give_a_mean_between_them_and_spread_only_if_they_differ() {
        let (a, b): (f64, f64) = (kani::any(), kani::any());
        kani::assume(a.abs() <= 1.0e6 && b.abs() <= 1.0e6);
        kani::assume(a == b || (a - b).abs() >= 1.0e-9);
        let mut tally = Tally::new();
        tally.add(a);
        tally.add(b);
        assert!(tally.mean >= a.min(b) && tally.mean <= a.max(b));
        assert_eq!(tally.m2 == 0.0, a == b);
        assert!(tally.m2 >= 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn tally_matches_two_pass_formulas() {
        let xs = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
        let mut t = Tally::new();
        xs.iter().for_each(|x| t.add(*x));
        assert_eq!(t.count(), 8);
        assert!(t.mean().is_some_and(|m| close(m, 5.0)));
        // Sum of squared deviations is 32, so the sample variance is 32 / 7.
        assert!(t.variance().is_some_and(|v| close(v, 32.0 / 7.0)));
        assert_eq!((t.min(), t.max()), (Some(2.0), Some(9.0)));
    }

    #[test]
    fn tally_edge_cases() {
        let mut t = Tally::new();
        assert_eq!((t.mean(), t.variance(), t.min()), (None, None, None));
        t.add(f64::NAN);
        t.add(3.0);
        assert_eq!((t.count(), t.mean(), t.variance()), (1, Some(3.0), None));
    }

    #[test]
    fn time_weighted_average() {
        // 0 for 2 units, 3 for 1 unit, 1 for 1 unit: area 4 over 4 units.
        let mut q = TimeWeighted::new(0.0, 0.0);
        q.set(2.0, 3.0);
        q.set(3.0, 1.0);
        assert!(q.average(4.0).is_some_and(|a| close(a, 1.0)));
        assert_eq!(TimeWeighted::new(5.0, 2.0).average(5.0), None);
    }

    #[test]
    fn time_weighted_reset_discards_warmup() {
        let mut q = TimeWeighted::new(0.0, 10.0);
        q.set(5.0, 2.0);
        q.reset(5.0);
        q.set(7.0, 4.0);
        // 2 for 2 units, 4 for 2 units.
        assert!(q.average(9.0).is_some_and(|a| close(a, 3.0)));
    }

    #[test]
    fn t_table() {
        assert_eq!(t_critical_95(0), None);
        assert_eq!(t_critical_95(1), Some(12.706));
        assert_eq!(t_critical_95(7), Some(2.365));
        assert_eq!(t_critical_95(30), Some(2.042));
        assert!(t_critical_95(60).is_some_and(|t| close(t, 2.000)));
        // df 48 is 1/48 between 1/40 and 1/60: published value 2.011.
        assert!(t_critical_95(48).is_some_and(|t| (t - 2.011).abs() < 0.002));
        assert!(t_critical_95(1_000_000).is_some_and(|t| (t - 1.960).abs() < 0.001));
    }

    #[test]
    fn t_table_interpolates_between_rows() {
        // Between the table rows 30 and 40 (2.042 and 2.021): strictly inside, and falling as
        // df grows.
        let mid: Vec<f64> = (31..=39)
            .map(|df| t_critical_95(df).unwrap_or(f64::NAN))
            .collect();
        assert!(mid.iter().all(|t| *t > 2.021 && *t < 2.042), "{mid:?}");
        assert!(mid.windows(2).all(|w| w[1] < w[0]), "{mid:?}");
        // Published value for df 35 (NIST/SEMATECH e-Handbook of Statistical Methods, section
        // 1.3.6.7.2, "Critical values of the Student's t distribution"): 2.030.
        assert!(t_critical_95(35).is_some_and(|t| (t - 2.030).abs() < 0.002));
        // Between 120 (1.980) and the normal limit 1.960: strictly inside, and falling as df
        // grows.
        let tail: Vec<f64> = (121..=999)
            .map(|df| t_critical_95(df).unwrap_or(f64::NAN))
            .collect();
        assert!(tail.iter().all(|t| *t > 1.960 && *t < 1.980), "{tail:?}");
        assert!(tail.windows(2).all(|w| w[1] < w[0]));
    }

    #[test]
    fn t_table_agrees_with_quantiles_computed_independently() {
        // Two-sided 95% critical values (the 0.975 quantile), computed outside StochCraft from
        // the exact finite series for integer df (Abramowitz and Stegun, Handbook of
        // Mathematical Functions, 26.7.3) solved for 0.95 by bisection, and cross-checked by the
        // regularized incomplete beta function, P(|T| > t) = I_x(df/2, 1/2) with
        // x = df/(df + t²), evaluated by its continued fraction and also solved by bisection.
        // The two agreed to 4e-13 on every df from 31 to 39 and 121 to 999; a sample is kept
        // here, to six decimals. Known values check the method: df 1, 30 and 120 give 12.706205,
        // 2.042272 and 1.979930.
        const REFERENCE: [(u64, f64); 26] = [
            (31, 2.039513),
            (32, 2.036933),
            (33, 2.034515),
            (34, 2.032245),
            (35, 2.030108),
            (36, 2.028094),
            (37, 2.026192),
            (38, 2.024394),
            (39, 2.022691),
            (121, 1.979764),
            (122, 1.979600),
            (125, 1.979124),
            (130, 1.978380),
            (140, 1.977054),
            (150, 1.975905),
            (175, 1.973612),
            (200, 1.971896),
            (250, 1.969498),
            (300, 1.967903),
            (400, 1.965912),
            (500, 1.964720),
            (600, 1.963926),
            (700, 1.963359),
            (800, 1.962934),
            (900, 1.962603),
            (999, 1.962341),
        ];
        // The table is to three decimals, so its values, and the values interpolated between
        // them, are right to within half the last place. (Over every df in both ranges the
        // largest error is 2.3e-4, at the low end of 31–39.)
        for (df, want) in REFERENCE {
            let got = t_critical_95(df);
            assert!(
                got.is_some_and(|t| (t - want).abs() < 5e-4),
                "df {df}: {got:?} vs {want}"
            );
        }
    }

    /// The critical value's shape past the table, where the checker cannot reach: defined,
    /// between 1.960 and 12.706, and never rising, for every df up to a million and at the
    /// largest values.
    #[test]
    fn the_critical_value_never_rises_for_any_df_up_to_a_million() {
        let mut last = f64::INFINITY;
        let large = (1..=1_000_000u64).chain([10_000_000, 1 << 40, u64::MAX - 1, u64::MAX]);
        for df in large {
            let t = t_critical_95(df).unwrap_or(f64::NAN);
            assert!((1.960..=12.706).contains(&t), "df {df}: {t}");
            assert!(t <= last, "df {df}: {t} rose above {last}");
            last = t;
        }
    }

    /// Two replications lie inside their own 95% interval (half-width 12.706 times half their
    /// distance), whichever order they come in, and a single value gives no width.
    #[test]
    fn two_replications_lie_inside_their_interval() {
        let pairs = [
            (0.0, 1.0),
            (-3.5, 2.25),
            (1.0e6, -1.0e6),
            (5.0, 5.0 + 1e-9),
            (7.0, 7.0),
        ];
        for (a, b) in pairs {
            for (x, y) in [(a, b), (b, a)] {
                let s = Summary::of(&[x, y]).unwrap_or(Summary {
                    n: 0,
                    mean: f64::NAN,
                    std_dev: 0.0,
                    half_width: 0.0,
                });
                assert!(s.contains(x) && s.contains(y), "{x}, {y}: {s:?}");
                let want = 12.706 * (x - y).abs() / 2.0;
                assert!((s.half_width - want).abs() <= 1e-9 * want.max(1.0), "{s:?}");
                assert_eq!(s.half_width == 0.0, x == y);
            }
        }
    }

    #[test]
    fn summary_interval() {
        let s = Summary::of(&[4.0, 6.0]).unwrap_or(Summary {
            n: 0,
            mean: 0.0,
            std_dev: 0.0,
            half_width: 0.0,
        });
        assert_eq!(s.n, 2);
        assert!(close(s.mean, 5.0));
        // std dev sqrt(2), half width 12.706 * sqrt(2) / sqrt(2).
        assert!(close(s.half_width, 12.706));
        assert!(s.contains(15.0) && !s.contains(18.0));
        assert_eq!(Summary::of(&[]), None);
        assert!(Summary::of(&[1.0]).is_some_and(|s| s.half_width.is_infinite()));
    }

    /// The default level leaves every interval as it was, to the last bit.
    #[test]
    fn a_summary_at_95_percent_is_the_summary_of_before() {
        let sets: [&[f64]; 5] = [
            &[4.0, 6.0],
            &[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0],
            &[1.0],
            &[3.5; 12],
            &[
                0.1, 0.25, 0.33, 0.41, 0.2, 0.18, 0.3, 0.27, 0.26, 0.19, 0.4, 0.35, 0.22, 0.31,
                0.24, 0.29, 0.21, 0.38, 0.36, 0.23, 0.28, 0.32, 0.34, 0.37, 0.39, 0.17, 0.16, 0.15,
                0.14, 0.13, 0.12, 0.11, 0.42, 0.43, 0.44,
            ],
        ];
        for xs in sets {
            assert_eq!(Summary::at(xs, 0.95), Summary::of(xs));
        }
    }

    /// Law, 5th ed., Example 9.14 (p. 498; data in Table 9.1, p. 490): the bank's average delay
    /// over 10 replications, 2.03 with a 90% interval [1.71, 2.35]; and Example 9.34 (Table
    /// 9.13, p. 546), the three measures at 96.667% each so that they hold together with at
    /// least 90%: queue length 1.97 [1.55, 2.40], delay 2.03 [1.59, 2.47], share delayed under
    /// 5 minutes 0.85 [0.80, 0.90]. The queue length's upper end is 2.3944 computed, so 2.39
    /// here; the book prints 2.40.
    #[test]
    fn the_bank_s_intervals_at_90_percent_and_with_bonferroni() {
        let delay = [1.53, 1.66, 1.24, 2.34, 2.00, 1.69, 2.69, 2.86, 1.70, 2.60];
        let queue = [1.52, 1.62, 1.23, 2.34, 1.89, 1.56, 2.50, 2.83, 1.74, 2.50];
        let share = [
            0.917, 0.916, 0.952, 0.822, 0.840, 0.866, 0.783, 0.782, 0.873, 0.779,
        ];
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let s = Summary::at(&delay, 0.90);
        assert!(s.is_some_and(|s| r2(s.mean) == 2.03
            && r2(s.mean - s.half_width) == 1.71
            && r2(s.mean + s.half_width) == 2.35));
        let each = critical::bonferroni(0.90, 3).unwrap_or(f64::NAN);
        for (xs, mean, lo, hi) in [
            (&queue[..], 1.97, 1.55, 2.39),
            (&delay[..], 2.03, 1.59, 2.47),
            (&share[..], 0.85, 0.80, 0.90),
        ] {
            let s = Summary::at(xs, each);
            assert!(
                s.is_some_and(|s| r2(s.mean) == mean
                    && r2(s.mean - s.half_width) == lo
                    && r2(s.mean + s.half_width) == hi),
                "{s:?}"
            );
        }
    }
}
