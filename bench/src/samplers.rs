//! `samplers [DRAWS] [ROUNDS]`: the cost of drawing by inversion (one uniform per draw, the
//! default) against the rejection samplers (`Sampling::Fast`), for each distribution the choice
//! changes, at a few typical and extreme parameters.
//!
//! Each case draws `DRAWS` values from the same seed both ways, in rounds that alternate which
//! goes first, and reports the median time per draw and the ratio. The check: both ways give
//! draws whose mean is within six standard errors of the distribution's own.

use std::hint::black_box;
use std::time::Instant;

use stochcraft_random::{Dist, Rng, Sampling};

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(f64::total_cmp);
    xs.get(xs.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Seconds for `draws` draws of `d`, and their mean.
fn time(d: &Dist, sampling: Sampling, seed: u64, draws: u64) -> (f64, f64) {
    let mut rng = Rng::new(seed).with_sampling(sampling);
    let t = Instant::now();
    let mut sum = 0.0;
    for _ in 0..draws {
        sum += d.sample(&mut rng);
    }
    let seconds = t.elapsed().as_secs_f64();
    (seconds, black_box(sum) / draws as f64)
}

fn cases() -> Vec<(&'static str, Dist)> {
    vec![
        (
            "gamma(2)",
            Dist::Gamma {
                shape: 2.0,
                scale: 1.0,
            },
        ),
        (
            "gamma(0.3)",
            Dist::Gamma {
                shape: 0.3,
                scale: 1.0,
            },
        ),
        (
            "gamma(100)",
            Dist::Gamma {
                shape: 100.0,
                scale: 1.0,
            },
        ),
        ("beta(2, 5)", Dist::beta(2.0, 5.0)),
        ("beta(0.5, 0.5)", Dist::beta(0.5, 0.5)),
        (
            "trunc normal [0, inf)",
            Dist::TruncatedNormal {
                mean: 0.0,
                std_dev: 1.0,
                min: 0.0,
                max: 1e9,
            },
        ),
        (
            "trunc normal [-1, 2]",
            Dist::TruncatedNormal {
                mean: 0.0,
                std_dev: 1.0,
                min: -1.0,
                max: 2.0,
            },
        ),
        ("poisson(3)", Dist::Poisson { mean: 3.0 }),
        ("poisson(30)", Dist::Poisson { mean: 30.0 }),
        ("poisson(1e6)", Dist::Poisson { mean: 1e6 }),
        (
            "binomial(20, 0.3)",
            Dist::Binomial {
                probability: 0.3,
                trials: 20,
            },
        ),
        (
            "binomial(1000, 0.4)",
            Dist::Binomial {
                probability: 0.4,
                trials: 1000,
            },
        ),
        ("erlang(100)", Dist::Erlang { mean: 1.0, k: 100 }),
    ]
}

/// Runs the comparison; false if a mean is far from the distribution's.
pub fn run(draws: u64, rounds: usize) -> bool {
    let draws = draws.max(1);
    let mut ok = true;
    println!(
        "samplers: {draws} draws a case, median of {rounds} rounds (alternating order); ns/draw"
    );
    println!(
        "  {:<22} {:>10} {:>10} {:>8}",
        "distribution", "fast", "inverse", "ratio"
    );
    for (name, d) in cases() {
        let (mean, var) = (
            d.mean().unwrap_or(f64::NAN),
            d.variance().unwrap_or(f64::NAN),
        );
        let tol = 6.0 * (var / draws as f64).sqrt() + 1e-12 * mean.abs();
        let (mut fast, mut inverse) = (Vec::new(), Vec::new());
        for round in 0..rounds.max(1) {
            let seed = 2026 + round as u64;
            let order = if round % 2 == 0 {
                [Sampling::Fast, Sampling::Inverse]
            } else {
                [Sampling::Inverse, Sampling::Fast]
            };
            for s in order {
                let (t, m) = time(&d, s, seed, draws);
                let how = if s == Sampling::Fast {
                    fast.push(t);
                    "fast"
                } else {
                    inverse.push(t);
                    "inverse"
                };
                // Every round's mean is checked, so a later round cannot hide an earlier failure.
                if m.is_nan() || (m - mean).abs() > tol {
                    println!(
                        "  check FAILED: {name} {how} mean {m} against {mean} (round {round})"
                    );
                    ok = false;
                }
            }
        }
        let per = |s: f64| s / draws as f64 * 1e9;
        let (f, i) = (median(fast), median(inverse));
        println!(
            "  {name:<22} {:>10.1} {:>10.1} {:>8.2}",
            per(f),
            per(i),
            i / f
        );
    }
    if ok {
        println!("  check: every mean within six standard errors of the distribution's");
    }
    ok
}
