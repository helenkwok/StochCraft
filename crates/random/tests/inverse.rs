//! The inverse samplers ([`Sampling::Inverse`]): their accuracy against 60-digit references and
//! their own distribution functions, one uniform per draw (so streams stay in step between
//! scenarios), and their draws' fit to the exact distributions.

// The references are given to 17 significant digits, as computed, whether or not an f64 holds
// them all.
#![allow(clippy::excessive_precision)]

use stochcraft_random::inverse::{self, ln_incomplete_beta, ln_incomplete_gamma, ln_normal_upper};

/// A distribution function.
type Cdf = Box<dyn Fn(f64) -> f64>;
use stochcraft_random::math::{exp, expm1, ln};
use stochcraft_random::{Dist, Rng, Sampling, ln_binomial_pmf, ln_gamma, ln_poisson_pmf};

/// The probabilities the accuracy tests try, with 1 − u exact: the extremes a draw can and
/// cannot reach (1e-300 and 1 − 2^-53, the largest uniform), and the body.
fn grid() -> Vec<(f64, f64)> {
    let mut us = vec![
        1e-300, 1e-100, 1e-20, 1e-8, 1e-3, 0.1, 0.3, 0.5, 0.7, 0.9, 0.999,
    ];
    // 1 − 10^-8, 1 − 2^-40 and 1 − 2^-53.
    us.extend([1e-8, 1.0 / (1u64 << 40) as f64, f64::EPSILON / 2.0].map(|t| 1.0 - t));
    us.into_iter().map(|u| (u, 1.0 - u)).collect()
}

/// How far `got` is from F(x) on the side the quantile was found from, allowing for x itself
/// being rounded: |ln F(x) − ln target| against `tol` plus the condition |d ln F / d ln x| times
/// a few units in the last place.
fn round_trip(ln_f: f64, ln_target: f64, slope: f64, tol: f64) -> bool {
    (ln_f - ln_target).abs() <= tol + 4.0 * f64::EPSILON * slope.abs()
}

#[test]
fn the_gamma_inverse_returns_its_probability() {
    for a in [
        1e-3, 0.01, 0.3, 1.0, 2.0, 3.0, 9.5, 31.0, 33.0, 1e3, 1e5, 1e6,
    ] {
        for (u, v) in grid() {
            let x = inverse::gamma(a, u, v);
            if x == 0.0 {
                // Only where the quantile is below the smallest f64: P(a, x) ≈ x^a / Γ(1 + a).
                assert!(
                    (ln(u) + ln_gamma(a + 1.0)) / a < -740.0,
                    "gamma({a}) at {u}: 0"
                );
                continue;
            }
            if x < f64::MIN_POSITIVE {
                // A subnormal number carries fewer digits than the inverse found.
                continue;
            }
            let (lp, lq) = ln_incomplete_gamma(a, x);
            let (lf, target) = if u <= v { (lp, ln(u)) } else { (lq, ln(v)) };
            // d ln F / d ln x = x f(x) / F.
            let ln_xf = a * ln(x) - x - ln_gamma(a);
            let slope = exp(ln_xf - lf);
            assert!(
                round_trip(lf, target, slope, 1e-12),
                "gamma({a}) at u = {u}: x = {x}, ln F {lf} against {target}"
            );
        }
    }
}

#[test]
fn the_beta_inverse_returns_its_probability() {
    for (a, b) in [
        (0.5, 0.5),
        (1e-3, 1e-3),
        (1e-3, 1.0),
        (1.0, 1e-3),
        (0.1, 5.0),
        (0.3, 0.7),
        (2.0, 5.0),
        (5.0, 2.0),
        (50.0, 50.0),
        (1e3, 10.0),
        (40.0, 1e4),
    ] {
        for (u, v) in grid() {
            let x = inverse::beta(a, b, u, v);
            assert!((0.0..=1.0).contains(&x), "beta({a}, {b}) at {u}: {x}");
            if x < f64::MIN_POSITIVE || x == 1.0 {
                // Only where the quantile is not representable to full precision: within 2^-53
                // of 1, or below the smallest normal f64.
                continue;
            }
            let (li, lj) = ln_incomplete_beta(x, a, b);
            let (lf, target) = if u <= v { (li, ln(u)) } else { (lj, ln(v)) };
            // d ln F / d ln x = x f / F, and near 1 the rounding of 1 − x matters too.
            let ln_xf =
                a * ln(x) + (b - 1.0) * ln(1.0 - x) - (ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b));
            let slope = exp(ln_xf - lf) * (1.0 + x / (1.0 - x));
            assert!(
                round_trip(lf, target, slope, 1e-11),
                "beta({a}, {b}) at u = {u}: x = {x}, ln F {lf} against {target}"
            );
        }
    }
}

/// The standard normal truncated to [a, b]: its distribution function and the survival on the
/// side the inverse works from, as logarithms.
fn ln_truncated_tails(a: f64, b: f64, x: f64) -> (f64, f64) {
    let log_sub = |hi: f64, lo: f64| hi + ln(-expm1(lo - hi));
    if a >= 1.0 {
        let (la, lb, lx) = (ln_normal_upper(a), ln_normal_upper(b), ln_normal_upper(x));
        let lz = log_sub(la, lb);
        (log_sub(la, lx) - lz, log_sub(lx, lb) - lz)
    } else if b <= 0.0 {
        let (f, s) = ln_truncated_tails(-b, -a, -x);
        (s, f)
    } else {
        // Near the mean through ½ erf(t/√2) = Φ(t) − ½, whose differences keep their digits
        // there; a difference in a tail (beyond one standard deviation) from the tail itself.
        let half_erf =
            |t: f64| 0.5 * stochcraft_random::math::erf(t * std::f64::consts::FRAC_1_SQRT_2);
        let q = |t: f64| exp(ln_normal_upper(t));
        let z = half_erf(b) - half_erf(a);
        let below = if x < -1.0 {
            q(-x) - q(-a)
        } else {
            half_erf(x) - half_erf(a)
        };
        let above = if x > 1.0 {
            q(x) - q(b)
        } else {
            half_erf(b) - half_erf(x)
        };
        (ln(below / z), ln(above / z))
    }
}

#[test]
fn the_truncated_normal_inverse_returns_its_probability() {
    for (a, b) in [
        (-1.0, 1.0),
        (0.0, 60.0),
        (1.0, 60.0),
        (-1.0, 1000.0),
        (3.0, 3.4),
        (40.0, 50.0),
        (-50.0, -40.0),
        (-60.0, 0.0),
        (-0.5, 0.2),
        (-3.0, -2.9),
        (-40.0, 2.0),
        (0.9, 1.1),
        (-10.0, 10.0),
    ] {
        for (u, v) in grid() {
            let x = inverse::truncated_normal(a, b, u, v);
            assert!((a..=b).contains(&x), "[{a}, {b}] at {u}: {x}");
            let (lf, ls) = ln_truncated_tails(a, b, x);
            let (got, target) = if u <= v { (lf, ln(u)) } else { (ls, ln(v)) };
            // The truncated density over the tail on that side, times |x| (or the larger end),
            // bounds the effect of rounding x: d ln F / d ln x.
            // ln of the interval's probability, from its nearer tail.
            let tail_difference = |near: f64, far: f64| {
                let (ln, lf) = (ln_normal_upper(near), ln_normal_upper(far));
                ln + stochcraft_random::math::ln(-expm1(lf - ln))
            };
            let ln_z = if a >= 0.0 {
                tail_difference(a, b)
            } else if b <= 0.0 {
                tail_difference(-b, -a)
            } else {
                ln(1.0 - exp(ln_normal_upper(-a)) - exp(ln_normal_upper(b)))
            };
            let density = exp(-0.5 * x * x - 0.918_938_533_204_672_8 - ln_z - got);
            let slope = density * x.abs().max(a.abs()).max(b.abs());
            if !got.is_finite() {
                // x is at the end of the interval it was rounded to.
                assert!(x == a || x == b, "[{a}, {b}] at {u}: {x}");
                continue;
            }
            assert!(
                round_trip(got, target, slope, 1e-11),
                "[{a}, {b}] at u = {u}: x = {x}, ln F {got} against {target}"
            );
        }
    }
}

/// Smallest k with F(k) ≥ u: F(k − 1) < u ≤ F(k), each from its smaller side.
fn assert_discrete_quantile(name: &str, k: f64, u: f64, v: f64, tails: impl Fn(f64) -> (f64, f64)) {
    let (lf, ls) = tails(k);
    if u <= v {
        assert!(lf >= ln(u) - 1e-12, "{name} at {u}: F({k}) below u");
        if k > 0.0 {
            let (lf1, _) = tails(k - 1.0);
            assert!(lf1 < ln(u) + 1e-12, "{name} at {u}: F({k} − 1) not below u");
        }
    } else {
        assert!(ls <= ln(v) + 1e-12, "{name} at {u}: S({k}) above 1 − u");
        if k > 0.0 {
            let (_, ls1) = tails(k - 1.0);
            assert!(
                ls1 > ln(v) - 1e-12,
                "{name} at {u}: S({k} − 1) not above 1 − u"
            );
        }
    }
}

#[test]
fn the_poisson_inverse_is_the_discrete_quantile() {
    for mean in [0.1, 3.0, 10.0, 29.5, 31.0, 1e3, 1e6, 1e12] {
        for (u, v) in grid().into_iter().chain([(0.37, 0.63), (0.61, 0.39)]) {
            let k = inverse::poisson(mean, u, v);
            assert!(k >= 0.0 && k == k.trunc(), "{mean}: {k}");
            assert_discrete_quantile(&format!("Poisson({mean})"), k, u, v, |k| {
                let (lp, lq) = ln_incomplete_gamma(k + 1.0, mean);
                (lq, lp)
            });
        }
    }
}

#[test]
fn the_binomial_inverse_is_the_discrete_quantile() {
    for (p, n) in [
        (0.3, 10u64),
        (0.01, 100),
        (0.5, 1000),
        (0.9, 50),
        (1e-6, 1_000_000_000),
        (0.001, 100_000),
        (0.3, 1_000_000_000),
    ] {
        for (u, v) in grid().into_iter().chain([(0.37, 0.63)]) {
            let k = inverse::binomial(p, n, u, v);
            assert!(k <= n, "{p} {n}: {k}");
            let nf = n as f64;
            assert_discrete_quantile(&format!("Binomial({n}, {p})"), k as f64, u, v, |k| {
                if k >= nf {
                    return (0.0, f64::NEG_INFINITY);
                }
                let (ls, lf) = ln_incomplete_beta(p, k + 1.0, nf - k);
                (lf, ls)
            });
        }
    }
}

/// The same checks at uniforms drawn as a run draws them, 400 for each case, so that the cases
/// between the grid's points are tried too.
#[test]
fn the_inverses_hold_at_random_uniforms() {
    let mut rng = Rng::new(4242);
    let mut draws = || (0..400).map(|_| rng.uniform_pair()).collect::<Vec<_>>();
    for mean in [0.4, 7.0, 45.0, 3e3, 2e6] {
        for (u, v) in draws() {
            let k = inverse::poisson(mean, u, v);
            assert_discrete_quantile(&format!("Poisson({mean})"), k, u, v, |k| {
                let (lp, lq) = ln_incomplete_gamma(k + 1.0, mean);
                (lq, lp)
            });
        }
    }
    for (p, n) in [(0.2, 30u64), (0.97, 400), (0.5, 5_000)] {
        let nf = n as f64;
        for (u, v) in draws() {
            let k = inverse::binomial(p, n, u, v) as f64;
            assert_discrete_quantile(&format!("Binomial({n}, {p})"), k, u, v, |k| {
                if k >= nf {
                    return (0.0, f64::NEG_INFINITY);
                }
                let (ls, lf) = ln_incomplete_beta(p, k + 1.0, nf - k);
                (lf, ls)
            });
        }
    }
    for a in [1e-3, 0.05, 0.3, 0.7, 2.0, 40.0, 3e4] {
        for (u, v) in draws() {
            let x = inverse::gamma(a, u, v);
            if x < f64::MIN_POSITIVE {
                continue;
            }
            let (lp, lq) = ln_incomplete_gamma(a, x);
            let (lf, target) = if u <= v { (lp, ln(u)) } else { (lq, ln(v)) };
            let slope = exp(a * ln(x) - x - ln_gamma(a) - lf);
            assert!(
                round_trip(lf, target, slope, 1e-11),
                "gamma({a}) at u = {u}: x = {x}"
            );
        }
    }
}

/// The draws by inversion: one uniform each, so a stream drawing a gamma and then a normal
/// gives the same normal draws whatever the gamma's shape. The rejection samplers use a varying
/// number of uniforms, so there the normals shift.
#[test]
fn a_parameter_change_leaves_the_rest_of_the_stream_in_step() {
    let normals = |shape: f64, sampling: Sampling| -> Vec<u64> {
        let mut rng = Rng::new(2026).with_sampling(sampling);
        let gamma = Dist::Gamma { shape, scale: 1.0 };
        let normal = Dist::Normal {
            mean: 0.0,
            std_dev: 1.0,
        };
        (0..1_000)
            .map(|_| {
                let _ = gamma.sample(&mut rng);
                normal.sample(&mut rng).to_bits()
            })
            .collect()
    };
    assert_eq!(
        normals(2.0, Sampling::Inverse),
        normals(3.0, Sampling::Inverse),
        "by inversion the normals stay in step"
    );
    assert_ne!(
        normals(2.0, Sampling::Fast),
        normals(3.0, Sampling::Fast),
        "the rejection sampler shifts them"
    );
    // And for every distribution the setting changes: each draw takes exactly one uniform.
    for d in [
        Dist::Gamma {
            shape: 0.4,
            scale: 2.0,
        },
        Dist::beta(0.3, 4.0),
        Dist::TruncatedNormal {
            mean: 1.0,
            std_dev: 2.0,
            min: 0.0,
            max: 3.0,
        },
        Dist::Poisson { mean: 0.7 },
        Dist::Poisson { mean: 250.0 },
        Dist::Binomial {
            probability: 0.8,
            trials: 40,
        },
        Dist::Erlang { mean: 2.0, k: 100 },
    ] {
        let mut a = Rng::new(7).with_sampling(Sampling::Inverse);
        let mut b = Rng::new(7);
        for _ in 0..500 {
            let _ = d.sample(&mut a);
            let _ = b.next_u64();
        }
        assert_eq!(a.next_u64(), b.next_u64(), "{d:?} took one uniform a draw");
    }
}

/// The Kolmogorov–Smirnov distance of `xs` from `cdf`.
fn ks(mut xs: Vec<f64>, cdf: impl Fn(f64) -> f64) -> f64 {
    xs.sort_by(f64::total_cmp);
    let n = xs.len() as f64;
    xs.iter()
        .enumerate()
        .map(|(i, &x)| {
            // A NaN distance would be passed over by the fold below, so none is let through.
            assert!(x.is_finite(), "a draw is not finite: {x}");
            let f = cdf(x);
            assert!(f.is_finite(), "F({x}) is not finite: {f}");
            (f - i as f64 / n).max((i + 1) as f64 / n - f)
        })
        .fold(0.0, f64::max)
}

/// Draws by inversion, and by the rejection samplers, against the exact distribution functions:
/// √n D below 1.95, the 0.1% point of Kolmogorov's distribution.
#[test]
fn the_draws_fit_the_exact_distributions() {
    let n = 20_000;
    let gamma_cdf = |a: f64| {
        move |x: f64| {
            if x <= 0.0 {
                0.0
            } else {
                exp(ln_incomplete_gamma(a, x).0)
            }
        }
    };
    let beta_cdf = |a: f64, b: f64| move |x: f64| exp(ln_incomplete_beta(x, a, b).0);
    for sampling in [Sampling::Inverse, Sampling::Fast] {
        let cases: Vec<(Dist, Cdf)> = vec![
            (
                Dist::Gamma {
                    shape: 0.3,
                    scale: 1.0,
                },
                Box::new(gamma_cdf(0.3)),
            ),
            (
                Dist::Gamma {
                    shape: 2.0,
                    scale: 1.0,
                },
                Box::new(gamma_cdf(2.0)),
            ),
            (
                Dist::Gamma {
                    shape: 50.0,
                    scale: 1.0,
                },
                Box::new(gamma_cdf(50.0)),
            ),
            (Dist::beta(0.5, 0.5), Box::new(beta_cdf(0.5, 0.5))),
            (Dist::beta(2.0, 5.0), Box::new(beta_cdf(2.0, 5.0))),
            (Dist::beta(0.2, 3.0), Box::new(beta_cdf(0.2, 3.0))),
            (
                Dist::TruncatedNormal {
                    mean: 0.0,
                    std_dev: 1.0,
                    min: -1.0,
                    max: 2.0,
                },
                Box::new(|x: f64| {
                    let phi = |t: f64| exp(ln_normal_upper(-t));
                    (phi(x) - phi(-1.0)) / (phi(2.0) - phi(-1.0))
                }),
            ),
            (
                Dist::TruncatedNormal {
                    mean: 0.0,
                    std_dev: 1.0,
                    min: 3.0,
                    max: 10.0,
                },
                Box::new(|x: f64| {
                    let q = |t: f64| exp(ln_normal_upper(t));
                    (q(3.0) - q(x)) / (q(3.0) - q(10.0))
                }),
            ),
        ];
        for (i, (d, cdf)) in cases.into_iter().enumerate() {
            let mut rng = Rng::new(300 + i as u64).with_sampling(sampling);
            let xs: Vec<f64> = (0..n).map(|_| d.sample(&mut rng)).collect();
            let distance = ks(xs, cdf);
            assert!(
                distance * (n as f64).sqrt() < 1.95,
                "{d:?} {sampling:?}: √n D = {}",
                distance * (n as f64).sqrt()
            );
        }
    }
}

/// Counts by inversion against their exact probabilities by chi-squared, at a fixed seed.
#[test]
fn inverted_counts_fit_their_probabilities() {
    let draws = 200_000usize;
    for (d, pmf, top) in [
        (
            Dist::Poisson { mean: 0.1 },
            Box::new(|k: u64| exp(ln_poisson_pmf(k as f64, 0.1))) as Box<dyn Fn(u64) -> f64>,
            20u64,
        ),
        (
            Dist::Poisson { mean: 3.0 },
            Box::new(|k: u64| exp(ln_poisson_pmf(k as f64, 3.0))),
            40,
        ),
        (
            Dist::Binomial {
                probability: 0.3,
                trials: 12,
            },
            Box::new(|k: u64| exp(ln_binomial_pmf(k as f64, 12.0, 0.3))),
            12,
        ),
    ] {
        let mut rng = Rng::new(77).with_sampling(Sampling::Inverse);
        let mut counts = vec![0usize; top as usize + 1];
        for _ in 0..draws {
            let x = d.sample(&mut rng);
            // A cast would send NaN to 0 and cut a fraction off, so each draw is checked first.
            assert!(
                x.is_finite() && x >= 0.0 && x.fract() == 0.0,
                "{d:?}: {x} is not a count"
            );
            if let Dist::Binomial { trials, .. } = d {
                assert!(x <= trials as f64, "{d:?}: {x} is above the trials");
            }
            if let Some(c) = counts.get_mut(x as usize) {
                *c += 1;
            }
        }
        let n = draws as f64;
        let (mut chi, mut cells) = (0.0, 0usize);
        let (mut seen, mut expected) = (0.0, 0.0);
        for (k, count) in counts.iter().enumerate() {
            seen += *count as f64;
            expected += pmf(k as u64) * n;
            if expected >= 5.0 {
                chi += (seen - expected) * (seen - expected) / expected;
                cells += 1;
                (seen, expected) = (0.0, 0.0);
            }
        }
        let df = cells as f64 - 1.0;
        assert!(
            chi < df + 8.0 * (2.0 * df).sqrt() + 10.0,
            "{d:?}: {chi} on {df}"
        );
    }
}

/// Where the quantile cannot be held in an `f64`, the draw is the nearest that can: half of a
/// gamma with shape 0.001 lies below 10^-300.
#[test]
fn unrepresentable_quantiles_round_to_the_nearest_f64() {
    assert_eq!(inverse::gamma(1e-3, 1e-300, 1.0 - 1e-300), 0.0);
    assert_eq!(inverse::gamma(1e-3, 0.4, 0.6), 0.0);
    assert!(inverse::gamma(1e-3, 0.9, 0.1) > 0.0);
    // A beta whose second shape is tiny is within 2^-53 of 1 nearly always.
    let x = inverse::beta(1.0, 1e-3, 0.5, 0.5);
    assert_eq!(x, 1.0);
}

/// Extreme parameters that pass the distributions' checks: a scaled gamma quantile that is
/// representable although the unit one is not, shapes so large that a + b or 4x overflows, and a
/// count search whose start is e^2983 away from its target.
#[test]
fn extreme_parameters_give_the_representable_quantile() {
    // Gamma(0.001, 10^300) at 0.4: the unit quantile is below the smallest f64, the scaled one
    // about 10^-98, with P = (y / scale)^a / Γ(1 + a) there.
    let (a, scale, u) = (1e-3, 1e300, 0.4);
    assert_eq!(inverse::gamma(a, u, 1.0 - u), 0.0);
    let y = inverse::gamma_scaled(a, scale, u, 1.0 - u);
    assert!(y > 1e-100 && y < 1e-96, "{y}");
    let ln_p = a * (ln(y) - ln(scale)) - ln_gamma(1.0 + a);
    assert!(
        (ln_p - ln(u)).abs() < 1e-12,
        "ln P {ln_p} against {}",
        ln(u)
    );
    // Gamma(10^-19, 10^300) near 1: 1 + a rounds to 1, yet ln Γ(1 + a) / a → −γ must stay.
    let (a, scale, v) = (1e-19, 1e300, f64::EPSILON / 2.0);
    let u = 1.0 - v;
    let y = inverse::gamma_scaled(a, scale, u, v);
    let want = ln(u) / a - std::f64::consts::EULER_GAMMA + ln(scale);
    assert!((ln(y) - want).abs() < 1e-9, "ln y {} against {want}", ln(y));
    // Gamma(10^308): its spread (10^154) is below x's resolution, so every quantile is the shape.
    for u in [0.25, 0.75] {
        assert_eq!(inverse::gamma(1e308, u, 1.0 - u), 1e308, "at {u}");
        let y = inverse::gamma_scaled(1e308, 1e-308, u, 1.0 - u);
        assert!((y - 1.0).abs() < 1e-15, "at {u}: {y}");
    }
    // Beta shapes whose sum overflows: the quantile is the mean.
    for u in [1e-300, 0.3, 0.5, 0.9] {
        assert_eq!(inverse::beta(1e308, 1e308, u, 1.0 - u), 0.5, "at {u}");
        let x = inverse::beta(1e308, 5e307, u, 1.0 - u);
        assert!((x - 2.0 / 3.0).abs() < 1e-15, "at {u}: {x}");
    }
    // Binomial(100, 1 − 2^-53) at 10^-300: F(79) ≈ e^-722.4 < 10^-300 ≤ F(80) ≈ e^-687.0.
    assert_eq!(
        inverse::binomial(1.0 - f64::EPSILON / 2.0, 100, 1e-300, 1.0),
        80
    );
}

/// Quantiles to 17 significant digits, computed independently with 60-digit arithmetic (mpmath's
/// incomplete gamma and beta functions and normal distribution function, inverted by
/// bisection): (parameters, u, x).
const NORMAL: &[(f64, f64)] = &[
    (1e-300, -37.047096299361199),
    (1e-08, -5.6120012441747887),
    (0.3, -0.52440051270804082),
    (0.5, 0.0),
    (0.9, 1.2815515655446006),
    (0.99999999, 5.612001243305505),
    (0.9999999999999999, 8.2095361516013869),
    (1e-100, -21.273453560965324),
    (0.1, -1.2815515655446004),
];

const TRUNCATED_NORMAL: &[(f64, f64, f64, f64)] = &[
    (-1.000000e+00, 1.000000e+00, 1e-300, -1.0),
    (-1.000000e+00, 1.000000e+00, 1e-08, -0.99999997178627771),
    (-1.000000e+00, 1.000000e+00, 0.3, -0.34921993245688217),
    (-1.000000e+00, 1.000000e+00, 0.5, -2.9913350913127624e-703),
    (-1.000000e+00, 1.000000e+00, 0.9, 0.74901459896957013),
    (-1.000000e+00, 1.000000e+00, 0.99999999, 0.99999997178627756),
    (
        -1.000000e+00,
        1.000000e+00,
        0.9999999999999999,
        0.99999999999999969,
    ),
    (0.000000e+00, 6.000000e+01, 1e-300, 1.2533141373155003e-300),
    (0.000000e+00, 6.000000e+01, 1e-08, 1.2533141373155003e-8),
    (0.000000e+00, 6.000000e+01, 0.3, 0.38532046640756761),
    (0.000000e+00, 6.000000e+01, 0.5, 0.67448975019608174),
    (0.000000e+00, 6.000000e+01, 0.9, 1.6448536269514728),
    (0.000000e+00, 6.000000e+01, 0.99999999, 5.730728867384048),
    (
        0.000000e+00,
        6.000000e+01,
        0.9999999999999999,
        8.2923610758135955,
    ),
    (3.000000e+00, 3.400000e+00, 1e-300, 3.0),
    (3.000000e+00, 3.400000e+00, 1e-08, 3.0000000022856575),
    (3.000000e+00, 3.400000e+00, 0.3, 3.076848666851275),
    (3.000000e+00, 3.400000e+00, 0.5, 3.1404600196347089),
    (3.000000e+00, 3.400000e+00, 0.9, 3.3274483702890473),
    (3.000000e+00, 3.400000e+00, 0.99999999, 3.3999999917793133),
    (
        3.000000e+00,
        3.400000e+00,
        0.9999999999999999,
        3.3999999999999998,
    ),
    (4.000000e+01, 5.000000e+01, 1e-300, 40.0),
    (4.000000e+01, 5.000000e+01, 1e-08, 40.000000000249844),
    (4.000000e+01, 5.000000e+01, 0.3, 40.008910319783513),
    (4.000000e+01, 5.000000e+01, 0.5, 40.017314126764651),
    (4.000000e+01, 5.000000e+01, 0.9, 40.057487458036022),
    (4.000000e+01, 5.000000e+01, 0.99999999, 40.457615335493477),
    (
        4.000000e+01,
        5.000000e+01,
        0.9999999999999999,
        40.907563906503473,
    ),
    (-5.000000e+01, -4.000000e+01, 1e-300, -50.0),
    (-5.000000e+01, -4.000000e+01, 1e-08, -40.4576153356176),
    (-5.000000e+01, -4.000000e+01, 0.3, -40.030069255274611),
    (-5.000000e+01, -4.000000e+01, 0.5, -40.017314126764651),
    (-5.000000e+01, -4.000000e+01, 0.9, -40.002632283207007),
    (
        -5.000000e+01,
        -4.000000e+01,
        0.99999999,
        -40.000000000249844,
    ),
    (-5.000000e+01, -4.000000e+01, 0.9999999999999999, -40.0),
    (-5.000000e-01, 2.000000e-01, 1e-300, -0.5),
    (-5.000000e-01, 2.000000e-01, 1e-08, -0.49999999231045634),
    (-5.000000e-01, 2.000000e-01, 0.3, -0.27995975715449873),
    (-5.000000e-01, 2.000000e-01, 0.5, -0.14109201941955834),
    (-5.000000e-01, 2.000000e-01, 0.9, 0.13118998883481118),
    (-5.000000e-01, 2.000000e-01, 0.99999999, 0.19999999307691524),
    (
        -5.000000e-01,
        2.000000e-01,
        0.9999999999999999,
        0.19999999999999993,
    ),
    (-4.000000e+01, 2.000000e+00, 1e-300, -37.047717022399517),
    (-4.000000e+01, 2.000000e+00, 1e-08, -5.6159811460454079),
    (-4.000000e+01, 2.000000e+00, 0.3, -0.54413304705234289),
    (-4.000000e+01, 2.000000e+00, 0.5, -0.028516926590917475),
    (-4.000000e+01, 2.000000e+00, 0.9, 1.1726149848371952),
    (-4.000000e+01, 2.000000e+00, 0.99999999, 1.9999998189975547),
    (
        -4.000000e+01,
        2.000000e+00,
        0.9999999999999999,
        1.999999999999998,
    ),
];

const GAMMA: &[(f64, f64, f64)] = &[
    (1.000000e-03, 0.5, 5.2442064082779784e-302),
    (1.000000e-03, 0.9, 9.821659644066882e-47),
    (1.000000e-03, 0.99999999, 9.2015398129258968),
    (1.000000e-03, 0.9999999999999999, 26.519284839650977),
    (3.000000e-01, 1e-08, 1.5022224816458265e-27),
    (3.000000e-01, 0.3, 0.012726657769948701),
    (3.000000e-01, 0.5, 0.073131135866951896),
    (3.000000e-01, 0.9, 0.88481077336024404),
    (3.000000e-01, 0.99999999, 15.370086910318128),
    (3.000000e-01, 0.9999999999999999, 33.169553612604871),
    (2.000000e+00, 1e-300, 1.4142135623730951e-150),
    (2.000000e+00, 1e-08, 0.00014142802333612884),
    (2.000000e+00, 0.3, 1.0973492107034916),
    (2.000000e+00, 0.5, 1.6783469900166607),
    (2.000000e+00, 0.9, 3.8897201698674293),
    (2.000000e+00, 0.99999999, 21.535785239806209),
    (2.000000e+00, 0.9999999999999999, 40.461567483087465),
    (3.300000e+01, 1e-300, 1.0676896209545621e-8),
    (3.300000e+01, 1e-08, 10.131466930410288),
    (3.300000e+01, 0.3, 29.76348219947145),
    (3.300000e+01, 0.5, 32.667271884227211),
    (3.300000e+01, 0.9, 40.542743062800826),
    (3.300000e+01, 0.99999999, 75.961644286737963),
    (3.300000e+01, 0.9999999999999999, 104.23128863871971),
    (1.000000e+03, 1e-300, 233.92836429052843),
    (1.000000e+03, 1e-08, 832.57304059236726),
    (1.000000e+03, 0.3, 983.17844675789871),
    (1.000000e+03, 0.5, 999.66668642696518),
    (1.000000e+03, 0.9, 1040.7343080136901),
    (1.000000e+03, 0.99999999, 1187.7488134371747),
    (1.000000e+03, 0.9999999999999999, 1282.1590384247146),
    (1.000000e+06, 1e-300, 963408.6539398657),
    (1.000000e+06, 1e-08, 994398.15978612127),
    (1.000000e+06, 0.3, 999475.35791723596),
    (1.000000e+06, 0.5, 999999.66666668642),
    (1.000000e+06, 0.9, 1001281.765499621),
    (1.000000e+06, 0.99999999, 1005622.1699104636),
    (1.000000e+06, 0.9999999999999999, 1008231.6820684779),
];

const BETA: &[(f64, f64, f64, f64)] = &[
    (5.000000e-01, 5.000000e-01, 1e-08, 2.4674011002723396e-16),
    (5.000000e-01, 5.000000e-01, 0.3, 0.20610737385376342),
    (5.000000e-01, 5.000000e-01, 0.5, 0.5),
    (5.000000e-01, 5.000000e-01, 0.9, 0.9755282581475768),
    (1.000000e-03, 1.000000e+00, 0.5, 9.3326361850323235e-302),
    (1.000000e-03, 1.000000e+00, 0.9, 1.7478712517226986e-46),
    (1.000000e-03, 1.000000e+00, 0.99999999, 0.99999000004989959),
    (
        1.000000e-03,
        1.000000e+00,
        0.9999999999999999,
        0.99999999999988898,
    ),
    (2.000000e+00, 5.000000e+00, 1e-300, 2.5819888974716113e-151),
    (2.000000e+00, 5.000000e+00, 1e-08, 2.5820777914291938e-5),
    (2.000000e+00, 5.000000e+00, 0.3, 0.18180347131894916),
    (2.000000e+00, 5.000000e+00, 0.5, 0.26444998329565996),
    (2.000000e+00, 5.000000e+00, 0.9, 0.51031630655149167),
    (2.000000e+00, 5.000000e+00, 0.99999999, 0.98239429036982991),
    (
        2.000000e+00,
        5.000000e+00,
        0.9999999999999999,
        0.99954971819899027,
    ),
    (1.000000e-01, 5.000000e+00, 1e-08, 1.3321008721895418e-81),
    (1.000000e-01, 5.000000e+00, 0.3, 7.8659449394544586e-7),
    (1.000000e-01, 5.000000e+00, 0.5, 0.00013014955240919753),
    (1.000000e-01, 5.000000e+00, 0.9, 0.056682323295981254),
    (1.000000e-01, 5.000000e+00, 0.99999999, 0.94766473213155998),
    (
        1.000000e-01,
        5.000000e+00,
        0.9999999999999999,
        0.99864705980219233,
    ),
    (1.000000e+03, 1.000000e+01, 1e-300, 0.47983441468950632),
    (1.000000e+03, 1.000000e+01, 1e-08, 0.96211055871999912),
    (1.000000e+03, 1.000000e+01, 0.3, 0.98872766064206691),
    (1.000000e+03, 1.000000e+01, 0.5, 0.99042070234966047),
    (1.000000e+03, 1.000000e+01, 0.9, 0.99382566623241069),
    (1.000000e+03, 1.000000e+01, 0.99999999, 0.99923412914833064),
    (
        1.000000e+03,
        1.000000e+01,
        0.9999999999999999,
        0.99988435451914912,
    ),
];

/// x against the reference, relative to itself, within `tol` plus 16 units in the last place
/// times the problem's own condition number |d ln x / d ln u| where the caller gives it (a
/// gamma or beta with a tiny shape, whose x is about u^(1/shape)).
fn close(name: &str, got: f64, want: f64, u: f64, tol: f64, condition: f64) {
    let allowed = tol + 16.0 * f64::EPSILON * condition;
    let error = if want.abs() < 1e-300 {
        got.abs()
    } else {
        ((got - want) / want).abs()
    };
    assert!(
        error <= allowed,
        "{name} at u = {u}: {got} against {want} (relative error {error:e})"
    );
}

/// Discrete quantiles computed independently with 60-digit arithmetic (mpmath's incomplete
/// gamma and beta functions): (mean, u, k) and (p, n, u, k).
const POISSON: &[(f64, f64, f64)] = &[
    (1.000000e-01, 1e-300, 0.0),
    (1.000000e-01, 1e-08, 0.0),
    (1.000000e-01, 0.3, 0.0),
    (1.000000e-01, 0.5, 0.0),
    (1.000000e-01, 0.9, 0.0),
    (1.000000e-01, 0.99999999, 5.0),
    (1.000000e-01, 0.9999999999999999, 9.0),
    (1.000000e+01, 1e-300, 0.0),
    (1.000000e+01, 1e-08, 0.0),
    (1.000000e+01, 0.3, 8.0),
    (1.000000e+01, 0.5, 10.0),
    (1.000000e+01, 0.9, 14.0),
    (1.000000e+01, 0.99999999, 32.0),
    (1.000000e+01, 0.9999999999999999, 45.0),
    (1.000000e+03, 1e-300, 93.0),
    (1.000000e+03, 1e-08, 828.0),
    (1.000000e+03, 0.3, 983.0),
    (1.000000e+03, 0.5, 1000.0),
    (1.000000e+03, 0.9, 1041.0),
    (1.000000e+03, 0.99999999, 1182.0),
    (1.000000e+03, 0.9999999999999999, 1270.0),
];

const BINOMIAL: &[(f64, u64, f64, u64)] = &[
    (0.3, 10, 1e-300, 0),
    (0.3, 10, 1e-08, 0),
    (0.3, 10, 0.3, 2),
    (0.3, 10, 0.5, 3),
    (0.3, 10, 0.9, 5),
    (0.3, 10, 0.99999999, 10),
    (0.3, 10, 0.9999999999999999, 10),
    (0.9, 25, 1e-300, 0),
    (0.9, 25, 1e-08, 11),
    (0.9, 25, 0.3, 22),
    (0.9, 25, 0.5, 23),
    (0.9, 25, 0.9, 24),
    (0.9, 25, 0.99999999, 25),
    (0.9, 25, 0.9999999999999999, 25),
    (0.01, 1000, 1e-300, 0),
    (0.01, 1000, 1e-08, 0),
    (0.01, 1000, 0.3, 8),
    (0.01, 1000, 0.5, 10),
    (0.01, 1000, 0.9, 14),
    (0.01, 1000, 0.99999999, 32),
    (0.01, 1000, 0.9999999999999999, 45),
];

#[test]
fn the_inverses_match_independent_references() {
    // The tolerances are just above the largest errors found: 10^-15 for the normal, 2 × 10^-14
    // for the truncated normal, 5 × 10^-14 for the gamma and 10^-13 for the beta, plus each
    // problem's condition allowance (Beta(0.001, 1) at u = 0.9, where x = u^1000, is off by
    // 10^-12 of x).
    for &(u, x) in NORMAL {
        close("normal", inverse::normal(u, 1.0 - u), x, u, 1e-15, 1.0);
    }
    for &(a, b, u, x) in TRUNCATED_NORMAL {
        let got = inverse::truncated_normal(a, b, u, 1.0 - u);
        close(&format!("normal on [{a}, {b}]"), got, x, u, 2e-14, 1.0);
    }
    for &(a, u, x) in GAMMA {
        let got = inverse::gamma(a, u, 1.0 - u);
        close(&format!("gamma({a})"), got, x, u, 5e-14, 1.0 / a);
    }
    for &(a, b, u, x) in BETA {
        let got = inverse::beta(a, b, u, 1.0 - u);
        close(&format!("beta({a}, {b})"), got, x, u, 1e-13, 1.0 / a.min(b));
    }
    for &(mean, u, k) in POISSON {
        assert_eq!(
            inverse::poisson(mean, u, 1.0 - u),
            k,
            "Poisson({mean}) at {u}"
        );
    }
    for &(p, n, u, k) in BINOMIAL {
        assert_eq!(
            inverse::binomial(p, n, u, 1.0 - u),
            k,
            "Binomial({n}, {p}) at {u}"
        );
    }
}
