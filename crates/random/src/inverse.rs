//! Inverse distribution functions: the value x = F⁻¹(u) at which a distribution's cumulative
//! probability reaches u, for the samplers that draw with one uniform number each
//! ([`crate::Sampling::Inverse`]).
//!
//! Every function takes u together with v = 1 − u, both exact (a draw gives both, see
//! [`crate::Rng::uniform_pair`]), and works from whichever is smaller, so an upper tail is found
//! from its own small probability rather than from 1 − u rounded. Probabilities are carried as
//! logarithms, so tails far below the smallest `f64` (10^-300 and beyond) keep their digits.
//!
//! - **Normal:** Φ⁻¹ from the rational start of Abramowitz and Stegun 26.2.23 (error below
//!   4.5 × 10^-4), refined by Halley's method on ln Q(x), Q the upper tail, with
//!   Q(x) = ½ erfc(x/√2) and, beyond x = 37, the asymptotic series of erfc (DLMF 7.12.1).
//! - **Truncated normal** on [a, b]: an interval at or beyond one standard deviation on either
//!   side is worked in that tail, by Newton's method on ln Q(x) = ln((1 − u) Q(a) + u Q(b)), the
//!   two terms added as logarithms; an interval nearer the mean through ½ erf(x/√2), whose
//!   differences there lose no digits.
//! - **Gamma:** the regularised incomplete gamma functions P and Q (DLMF §8.2) by their power
//!   series and Legendre's continued fraction (DLMF §8.7 and §8.9), and from a shape of 10^5 by
//!   Temme's uniform expansion (DLMF §8.12). Their prefactor y^a e^(−y) / Γ(a) is
//!   formed from Stirling's series from a shape of 32, so it keeps its digits at large shapes.
//!   For a shape below 1 both P and Q come from the series, Q as 1 − y^a/Γ(1 + a) less the
//!   series' other terms, the expansion of DiDonato and Morris ("Computation of the incomplete
//!   gamma function ratios and their inverse", ACM TOMS 12, 1986, 377-393). The
//!   inverse is Newton's method on ln P or ln Q in ln x, kept inside a bracket by bisection, from
//!   the Wilson–Hilferty start a (1 − 1/(9a) + z/(3√a))³ (Wilson and Hilferty, PNAS 17, 1931),
//!   or near 0 from P ≈ x^a/Γ(1 + a).
//! - **Beta:** the regularised incomplete beta function I_x(a, b) by its continued fraction
//!   (DLMF 8.17.22) on the side where it converges, with the prefactor x^a (1 − x)^b / B(a, b)
//!   from Stirling's series for large shapes; near 0, where I is close to 1 for a small first
//!   shape, 1 − I from the hypergeometric series of I (DLMF §8.17). The inverse works on x below
//!   ½ (or on 1 − x, by the symmetry I_x(a, b) = 1 − I_(1−x)(b, a), above it), by Newton's method
//!   in ln x from the start of Abramowitz and Stegun 26.5.22, or near 0 from
//!   I ≈ x^a / (a B(a, b)).
//! - **Poisson and binomial:** the smallest whole k with F(k) ≥ u. A start from the
//!   Cornish–Fisher expansion of the normal quantile (its skewness term), then the exact
//!   cumulative probability there, P(X ≤ k) = Q(k + 1, mean) for a Poisson and
//!   I_(1−p)(n − k, k + 1) for a binomial (DLMF §8.4 and §8.17), and steps of one, each
//!   adding or taking away that value's probability, until u is passed. Whichever of F and
//!   1 − F is smaller is walked, and where a step leaves the decision closer than the sums can
//!   tell, the walk starts again from exact values there. Where that tail is 0 at the start (past
//!   the last count), the start moves one value towards the answer first. A binomial whose
//!   rarer side expects fewer than 30 successes has its tails summed from its probabilities
//!   instead, outward from k: cheap there, and free of the rounding of 1 − p that a huge n with
//!   a tiny p brings to the incomplete beta function.
//!
//! Against quantiles computed with 60-digit arithmetic (the tests), x is within 10^-15 of itself
//! for the normal, 2 × 10^-14 for the truncated normal, 5 × 10^-14 for the gamma and 10^-13 for
//! the beta, plus the problem's own conditioning where a tiny shape makes x about u^(1/shape). A count is the exact discrete
//! quantile except where u lies within about 10^-12 of a step of F, where it may be one off.
//! Values below the smallest `f64` are 0, as a gamma with shape 0.001 is half the time, and a
//! beta's values within 2^-53 of 1 are 1.

use crate::dist::{ln_binomial_pmf, ln_gamma, ln_poisson_pmf, stirling_tail};
use crate::math::{erf, erfc, exp, expm1, ln, log1p};

const EPS: f64 = f64::EPSILON;
const LN_HALF: f64 = -std::f64::consts::LN_2;
/// Below e^(−745) a positive `f64` underflows to 0.
const LN_SMALLEST: f64 = -745.0;
/// ln of the smallest normal f64, 2^-1022.
const LN_MIN_NORMAL: f64 = -708.396_418_532_264_1;
/// From this shape the prefactors are formed from Stirling's series.
const STIRLING_FROM: f64 = 32.0;
/// The shape from which the series and the continued fraction are not used: they need about
/// √(80a) terms near y = a, so Temme's expansion takes over.
const LARGE_SHAPE: f64 = 1e5;
/// Gamma shapes, and beta shapes both, above this have a spread below the resolution of an
/// `f64` (relative 10^-18).
const CONCENTRATED_FROM: f64 = 1e36;

/// ln(e^x + e^y).
fn log_add(x: f64, y: f64) -> f64 {
    if x == f64::NEG_INFINITY {
        return y;
    }
    if y == f64::NEG_INFINITY {
        return x;
    }
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    hi + log1p(exp(lo - hi))
}

/// ln(1 − e^x) for x < 0, accurately on both sides of x = −ln 2.
fn log1m_exp(x: f64) -> f64 {
    if x > LN_HALF {
        ln(-expm1(x))
    } else {
        log1p(-exp(x))
    }
}

/// m − ln(1 + m) for m > −1, by its series where the difference would lose its digits.
fn log_excess(m: f64) -> f64 {
    if m.abs() < 0.1 {
        let (mut power, mut sum) = (m * m, 0.0);
        for n in 2..60 {
            let term = power / f64::from(n);
            sum += term;
            if term.abs() <= sum.abs() * 1e-17 {
                break;
            }
            power *= -m;
        }
        return sum;
    }
    m - log1p(m)
}

/// λ − 1 − ln λ for λ > 0: the excess above formed from λ itself away from 1, where λ − 1 would
/// lose the digits of a small λ.
fn ratio_excess(lambda: f64) -> f64 {
    if (lambda - 1.0).abs() < 0.1 {
        log_excess(lambda - 1.0)
    } else {
        (lambda - 1.0) - ln(lambda)
    }
}

// ------------------------------------------------------------------------------------------
// The normal distribution.

/// The scaled complementary error function e^(w²) erfc(w) for w ≥ 0: directly below 10, where
/// erfc(w) is still far from underflow, and above it by the asymptotic series
/// 1/(w√π) · Σ (−1)ⁿ (2n − 1)!! / (2w²)ⁿ (DLMF 7.12.1).
pub(crate) fn erfcx(w: f64) -> f64 {
    if w < 10.0 {
        return erfc(w) * exp(w * w);
    }
    let r = 1.0 / (2.0 * w * w);
    let (mut term, mut sum) = (1.0, 1.0);
    for n in 1..30 {
        term *= -f64::from(2 * n - 1) * r;
        sum += term;
        if term.abs() < 1e-17 {
            break;
        }
    }
    sum / (w * std::f64::consts::PI.sqrt())
}

/// ln Q(x), Q(x) = 1 − Φ(x) the standard normal's upper tail, for any x; finite however far
/// out x is.
pub fn ln_normal_upper(x: f64) -> f64 {
    let r = std::f64::consts::FRAC_1_SQRT_2;
    if x < 0.0 {
        return log1p(-0.5 * erfc(-x * r));
    }
    if x < 37.0 {
        return ln(0.5 * erfc(x * r));
    }
    ln(0.5 * erfcx(x * r)) - 0.5 * x * x
}

/// Mills' ratio Q(x)/φ(x) for x ≥ 0.
fn mills(x: f64) -> f64 {
    (std::f64::consts::PI / 2.0).sqrt() * erfcx(x * std::f64::consts::FRAC_1_SQRT_2)
}

/// The x ≥ 0 at which ln Q(x) = t, for t ≤ ln ½: the rational start of Abramowitz and Stegun
/// 26.2.23, then Halley's method on ln Q (g′ = −1/M, g″ = x/M − 1/M², M Mills' ratio).
fn upper_inverse(t: f64) -> f64 {
    if t.is_nan() || t >= LN_HALF {
        return 0.0;
    }
    let s = (-2.0 * t).sqrt();
    let mut x = (s
        - (2.515_517 + 0.802_853 * s + 0.010_328 * s * s)
            / (1.0 + 1.432_788 * s + 0.189_269 * s * s + 0.001_308 * s * s * s))
        .max(0.0);
    for _ in 0..8 {
        let g = ln_normal_upper(x) - t;
        let m = mills(x);
        let gp = -1.0 / m;
        let gpp = x / m - 1.0 / (m * m);
        let mut step = g / gp;
        let denominator = 1.0 - g * gpp / (2.0 * gp * gp);
        if denominator > 0.5 {
            step /= denominator;
        }
        let next = (x - step).max(0.0);
        if !next.is_finite() {
            return x;
        }
        if (next - x).abs() <= 2.0 * EPS * next.max(1e-300) {
            return next;
        }
        x = next;
    }
    x
}

/// The standard normal quantile Φ⁻¹(u), given u and v = 1 − u (both in (0, 1)).
pub fn normal(u: f64, v: f64) -> f64 {
    if u <= v {
        -upper_inverse(ln(u))
    } else {
        upper_inverse(ln(v))
    }
}

/// ½ erf(x/√2) = Φ(x) − ½.
fn half_erf(x: f64) -> f64 {
    0.5 * erf(x * std::f64::consts::FRAC_1_SQRT_2)
}

/// The standard normal restricted to [a, b] (a < b) at u, v = 1 − u.
pub fn truncated_normal(a: f64, b: f64, u: f64, v: f64) -> f64 {
    if b <= 0.0 {
        // By symmetry: the mirrored interval starts at or above 0.
        return -truncated_normal(-b, -a, v, u);
    }
    if a >= 1.0 {
        // In the upper tail: Q(x) = (1 − u) Q(a) + u Q(b).
        let (la, lb) = (ln_normal_upper(a), ln_normal_upper(b));
        if !la.is_finite() {
            // So far out that its tail underflows even as a logarithm: everything is at a.
            return a;
        }
        let t = la + log_add(ln(v), ln(u) + (lb - la));
        return solve_upper(t, a, b);
    }
    // a < 1 and b > 0: the probability below a, inside, and above b.
    let (ea, eb) = (half_erf(a), half_erf(b));
    let inside = eb - ea;
    let ln_inside = ln(inside);
    let ln_below = ln_normal_upper(-a);
    let ln_above = ln_normal_upper(b);
    let ln_p = log_add(ln_below, ln(u) + ln_inside);
    let ln_q = log_add(ln_above, ln(v) + ln_inside);
    let quarter = -2.0 * std::f64::consts::LN_2;
    let x = if ln_p < quarter {
        -upper_inverse(ln_p)
    } else if ln_q < quarter {
        upper_inverse(ln_q)
    } else {
        let t = if u <= v {
            ea + u * inside
        } else {
            eb - v * inside
        };
        solve_central(t, a, b)
    };
    x.clamp(a, b)
}

/// The x in [a, b] (1 ≤ a) at which ln Q(x) = t, by Newton's method kept inside the bracket.
fn solve_upper(t: f64, a: f64, b: f64) -> f64 {
    let mut x = upper_inverse(t).clamp(a, b);
    let (mut lo, mut hi) = (a, b);
    for _ in 0..100 {
        let g = ln_normal_upper(x) - t;
        if g == 0.0 {
            return x;
        }
        if g > 0.0 {
            lo = x;
        } else {
            hi = x;
        }
        let newton = x + g * mills(x);
        let next = if (lo..=hi).contains(&newton) {
            newton
        } else {
            0.5 * (lo + hi)
        };
        if (next - x).abs() <= 2.0 * EPS * next.abs() || hi - lo <= 2.0 * EPS * hi.abs() {
            return next;
        }
        x = next;
    }
    x
}

/// The x in [a, b] at which ½ erf(x/√2) = t, by Newton's method kept inside the bracket.
fn solve_central(t: f64, a: f64, b: f64) -> f64 {
    let mut x = (t * (2.0 * std::f64::consts::PI).sqrt()).clamp(a, b);
    let (mut lo, mut hi) = (a, b);
    for _ in 0..100 {
        let g = half_erf(x) - t;
        if g == 0.0 {
            return x;
        }
        if g < 0.0 {
            lo = x;
        } else {
            hi = x;
        }
        let density = exp(-0.5 * x * x) / (2.0 * std::f64::consts::PI).sqrt();
        let newton = x - g / density;
        let next = if (lo..=hi).contains(&newton) {
            newton
        } else {
            0.5 * (lo + hi)
        };
        let scale = hi.abs().max(lo.abs());
        if (next - x).abs() <= 2.0 * EPS * next.abs().max(1e-300) || hi - lo <= 2.0 * EPS * scale {
            return next;
        }
        x = next;
    }
    x
}

// ------------------------------------------------------------------------------------------
// The gamma distribution.

/// ln(y^a e^(−y) / Γ(a)), from Stirling's series from a shape of 32 so that the large terms
/// cancel analytically: −a (λ − 1 − ln λ) + ½ ln(a / 2π) − μ(a), λ = y/a, μ Stirling's tail.
fn ln_gamma_front(a: f64, y: f64) -> f64 {
    if a >= STIRLING_FROM {
        return -a * ratio_excess(y / a) + 0.5 * ln(a / (2.0 * std::f64::consts::PI))
            - stirling_tail(a);
    }
    a * ln(y) - y - ln_gamma(a)
}

/// ln P(a, y) and ln Q(a, y), the regularised lower and upper incomplete gamma functions, for
/// a, y > 0 (see the module's notes for the methods).
pub fn ln_incomplete_gamma(a: f64, y: f64) -> (f64, f64) {
    if a >= LARGE_SHAPE {
        ln_incomplete_gamma_large(a, y)
    } else {
        ln_incomplete_gamma_by_terms(a, y)
    }
}

/// ln P(a, y) and ln Q(a, y) for a large by Temme's uniform asymptotic expansion (DLMF 8.12.1
/// to 8.12.9): with λ = y/a, μ = λ − 1 and η = sign(μ)·√(2(μ − ln λ)),
/// Q = ½ erfc(η√(a/2)) + S and P = ½ erfc(−η√(a/2)) − S, where
/// S ≈ e^(−aη²/2) / √(2πa) · (c₀(η) + c₁(η)/a), c₀ = 1/μ − 1/η and
/// c₁ = 1/η³ − 1/μ³ − 1/μ² − 1/(12μ). Near η = 0, where those differences lose digits, c₀ and c₁
/// by their Taylor series (DLMF 8.12.11 to 8.12.14, with g₁ = 1/12 from 5.11.3). The terms left
/// out are of order c₂/a² of S, c₂(0) = 25/6048 (DLMF 8.12.17).
pub(crate) fn ln_incomplete_gamma_large(a: f64, y: f64) -> (f64, f64) {
    let mu = y / a - 1.0;
    let half_eta2 = ratio_excess(y / a);
    let eta = (2.0 * half_eta2).sqrt().copysign(mu);
    let (c0, c1) = if eta.abs() < 1e-2 {
        temme_c_series(eta)
    } else {
        temme_c_closed(mu, eta)
    };
    // The smaller side, Q above the mean and P below it, is e^(−aη²/2) times a bracket, with
    // ½ erfc(w) = e^(−w²) · ½ erfcx(w) and w² = aη²/2: its logarithm stays finite in a far tail,
    // where erfc and S themselves underflow.
    let w = eta.abs() * (a / 2.0).sqrt();
    let correction = (c0 + c1 / a) / (2.0 * std::f64::consts::PI * a).sqrt();
    let bracket = 0.5 * erfcx(w) + if eta >= 0.0 { correction } else { -correction };
    let ln_small = ln(bracket.max(0.0)) - a * half_eta2;
    let ln_large = log1p(-exp(ln_small));
    if eta >= 0.0 {
        (ln_large, ln_small)
    } else {
        (ln_small, ln_large)
    }
}

/// Temme's c₀(η) and c₁(η) by their Taylor series about η = 0 (DLMF 8.12.11 to 8.12.14).
pub(crate) fn temme_c_series(eta: f64) -> (f64, f64) {
    (
        -1.0 / 3.0 + eta * (1.0 / 12.0 + eta * (-2.0 / 135.0 + eta * (1.0 / 864.0 + eta / 2835.0))),
        -1.0 / 540.0 + eta * (-1.0 / 288.0 + eta / 378.0),
    )
}

/// Temme's c₀(η) and c₁(η) in closed form (DLMF 8.12.9), μ = λ − 1.
pub(crate) fn temme_c_closed(mu: f64, eta: f64) -> (f64, f64) {
    (
        1.0 / mu - 1.0 / eta,
        1.0 / (eta * eta * eta) - 1.0 / (mu * mu * mu) - 1.0 / (mu * mu) - 1.0 / (12.0 * mu),
    )
}

/// [`ln_incomplete_gamma`] by the series and the continued fraction, for a below `LARGE_SHAPE`:
/// P by its power series when y < a + 1, otherwise Q by Legendre's continued fraction in its
/// even (contracted) form, evaluated by the modified Lentz method; the other as the complement
/// (Abramowitz and Stegun, *Handbook of Mathematical Functions*, chapter 6). A shape below 1
/// with y up to 1.5 has both from the series (DiDonato and Morris, 1986), since there P is near
/// 1 and Q as its complement would lose its digits.
pub(crate) fn ln_incomplete_gamma_by_terms(a: f64, y: f64) -> (f64, f64) {
    if y < a + 1.0 {
        if a < 1.0 && y <= 1.5 {
            // P = y^a/Γ(1 + a) · (1 + s), Q = 1 − y^a/Γ(1 + a) − y^a/Γ(1 + a) · s, with
            // s = Σ_(n ≥ 1) (−y)ⁿ a / (n! (a + n)).
            let lg = a * ln(y) - ln_gamma(a + 1.0);
            let (mut s, mut term) = (0.0, 1.0);
            for n in 1..200 {
                let nf = f64::from(n);
                term *= -y / nf;
                let t = a * term / (a + nf);
                s += t;
                if t.abs() <= 1e-17 * s.abs() {
                    break;
                }
            }
            let g = exp(lg);
            return (ln(g * (1.0 + s)), ln(-expm1(lg) - g * s));
        }
        let mut term = 1.0 / a;
        let mut sum = term;
        for n in 1..100_000 {
            term *= y / (a + f64::from(n));
            sum += term;
            if term < sum * 1e-17 {
                break;
            }
        }
        let ln_p = ln_gamma_front(a, y) + ln(sum);
        return (ln_p, log1m_exp(ln_p));
    }
    const TINY: f64 = 1e-300;
    let mut f = y + 1.0 - a;
    if f.abs() < TINY {
        f = TINY;
    }
    let (mut c, mut d) = (f, 0.0);
    for n in 1..100_000 {
        let nf = f64::from(n);
        let an = -nf * (nf - a);
        let bn = y + 2.0 * nf + 1.0 - a;
        d = bn + an * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = bn + an / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let delta = c * d;
        f *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    let ln_q = ln_gamma_front(a, y) - ln(f);
    (log1m_exp(ln_q), ln_q)
}

/// The Gamma(`shape`, `scale`) quantile at u, v = 1 − u: `scale` times [`gamma`], except where
/// that quantile is below the smallest normal `f64` (a tiny shape), so 0 or short of digits,
/// and the scaled one need not be. There x is so small that P = x^a / Γ(1 + a) to the last
/// digit, so the scaled quantile is taken from ln x = ln u / a + ln Γ(1 + a) / a with ln(scale)
/// added before it is rounded.
pub fn gamma_scaled(shape: f64, scale: f64, u: f64, v: f64) -> f64 {
    let x = gamma(shape, u, v);
    if x >= f64::MIN_POSITIVE {
        return scale * x;
    }
    let ln_u = if u <= v { ln(u) } else { log1p(-v) };
    exp(ln_u / shape + ln_gamma_1p_over(shape) + ln(scale))
}

/// ln Γ(1 + a) / a. Below 10^-5, 1 + a would lose a's last digits (and is 1 below 2^-53), so
/// the series −γ + ζ(2)a/2 − ζ(3)a²/3 + ζ(4)a³/4 is used, its next term below 10^-20.
fn ln_gamma_1p_over(a: f64) -> f64 {
    if a < 1e-5 {
        const ZETA_2: f64 = 1.644_934_066_848_226_4;
        const ZETA_3: f64 = 1.202_056_903_159_594_2;
        const ZETA_4: f64 = 1.082_323_233_711_138_2;
        -std::f64::consts::EULER_GAMMA + a * (ZETA_2 / 2.0 - a * (ZETA_3 / 3.0 - a * ZETA_4 / 4.0))
    } else {
        ln_gamma(1.0 + a) / a
    }
}

/// The Gamma(`shape`, 1) quantile at u, v = 1 − u.
pub fn gamma(shape: f64, u: f64, v: f64) -> f64 {
    let a = shape;
    let lower = u <= v;
    let target = if lower { ln(u) } else { ln(v) };
    let z = normal(u, v);
    // Wilson and Hilferty's cube.
    let wilson_hilferty = if a >= 0.5 {
        let c = 1.0 / (9.0 * a);
        let base = 1.0 - c + z * c.sqrt();
        (base > 0.0).then_some(a * base * base * base)
    } else {
        None
    };
    let mut x = if lower {
        // P ≈ x^a / Γ(1 + a) near 0.
        let ln_small = (target + ln_gamma(a + 1.0)) / a;
        if ln_small < LN_SMALLEST {
            return 0.0;
        }
        let small = exp(ln_small);
        match wilson_hilferty {
            Some(w) if a >= 1.0 && small >= 0.5 * w => w,
            Some(w) => small.min(w),
            None => small,
        }
    } else {
        // A tiny shape puts even a P near 1 below the smallest normal f64, where
        // P = x^a / Γ(1 + a) to the last digit (and Q is 1 − P to too few digits to solve).
        let ln_small = log1p(-v) / a + ln_gamma_1p_over(a);
        if ln_small < LN_MIN_NORMAL {
            return exp(ln_small);
        }
        match wilson_hilferty {
            Some(w) => w,
            // P = u is not small: P ≈ x^a / Γ(1 + a).
            None if v > 0.1 => exp(((ln(u) + ln_gamma(a + 1.0)) / a).min(700.0)),
            None => {
                // Q ≈ x^(a − 1) e^(−x) / Γ(a) far out.
                let mut x = (-target - ln_gamma(a)).max(1.0);
                for _ in 0..3 {
                    x = (-target - ln_gamma(a) + (a - 1.0) * ln(x)).max(1.0);
                }
                x
            }
        }
    };
    let (mut lo, mut hi) = (0.0, f64::INFINITY);
    let mut miss = f64::INFINITY;
    for _ in 0..200 {
        if x <= 0.0 {
            // Bisected below the smallest f64.
            return 0.0;
        }
        let (lp, lq) = ln_incomplete_gamma(a, x);
        let lf = if lower { lp } else { lq };
        let g = lf - target;
        // Within rounding of the target: x is as good as it gets.
        if g.abs() <= 4.0 * EPS * target.abs().max(1.0) {
            return x;
        }
        // P rises with x and Q falls.
        if (g < 0.0) == lower {
            lo = x;
        } else {
            hi = x;
        }
        // d ln F / d ln x = x f(x) / F, x f(x) the prefactor.
        let slope = exp(ln_gamma_front(a, x) - lf) * if lower { 1.0 } else { -1.0 };
        let dt = -g / slope;
        // A step that did not halve the miss, once the root is bracketed, gives way to bisection.
        let stalled = lo > 0.0 && hi < f64::INFINITY && g.abs() > 0.5 * miss;
        miss = g.abs();
        let newton = if dt.is_finite() && !stalled {
            x * exp(dt.clamp(-5.0, 5.0))
        } else {
            f64::NAN
        };
        let next = if newton > lo && newton < hi {
            newton
        } else if a > CONCENTRATED_FROM && newton == x && (hi == f64::INFINITY || lo == 0.0) {
            // Not yet bracketed, but the step is below one unit in the last place of x, the
            // shape so large that its spread is below x's resolution: x is the quantile as
            // rounded (expanding the bracket from near the largest f64 would overflow).
            return x;
        } else if hi == f64::INFINITY {
            // Never past the largest f64, so an infinity is never taken as converged.
            (x * 4.0).min(f64::MAX)
        } else if lo == 0.0 {
            x / 4.0
        } else {
            lo.sqrt() * hi.sqrt()
        };
        if next.is_finite()
            && ((next - x).abs() <= 4.0 * EPS * next
                || (hi < f64::INFINITY && hi - lo <= 4.0 * EPS * hi))
        {
            return next;
        }
        x = next;
    }
    x
}

// ------------------------------------------------------------------------------------------
// The beta distribution.

/// ln B(a, b), with Stirling's series where a shape is large so that ln Γ's large terms cancel
/// analytically.
fn ln_beta(a: f64, b: f64) -> f64 {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let s = a + b;
    if lo >= STIRLING_FROM {
        return 0.5 * ln(2.0 * std::f64::consts::PI)
            + (a - 0.5) * ln(a / s)
            + (b - 0.5) * ln(b / s)
            - 0.5 * ln(s)
            + stirling_tail(a)
            + stirling_tail(b)
            - stirling_tail(s);
    }
    if hi >= STIRLING_FROM {
        // ln Γ(hi) − ln Γ(hi + lo) by Stirling's series.
        let difference =
            -(hi - 0.5) * log1p(lo / hi) - lo * ln(s) + lo + stirling_tail(hi) - stirling_tail(s);
        return ln_gamma(lo) + difference;
    }
    ln_gamma(a) + ln_gamma(b) - ln_gamma(s)
}

/// ln(x^a y^b / B(a, b)) with y = 1 − x given as exactly as the caller has it (a binomial's
/// 1 − p), each logarithm taken from the smaller of x and y; for large shapes from Stirling's
/// series, as −a (λ − 1 − ln λ) − b (κ − 1 − ln κ) + ½ ln(ab / (2π(a + b))) − μ(a) − μ(b) +
/// μ(a + b), with λ = x(a + b)/a and κ = y(a + b)/b.
fn ln_beta_front(x: f64, y: f64, a: f64, b: f64) -> f64 {
    if a.min(b) >= STIRLING_FROM {
        let s = a + b;
        return -a * ratio_excess(x * s / a) - b * ratio_excess(y * s / b)
            + 0.5 * ln(a * b / (2.0 * std::f64::consts::PI * s))
            - stirling_tail(a)
            - stirling_tail(b)
            + stirling_tail(s);
    }
    let (lx, ly) = if x <= 0.5 {
        (ln(x), log1p(-x))
    } else {
        (log1p(-y), ln(y))
    };
    a * lx + b * ly - ln_beta(a, b)
}

/// The continued fraction 1 / (1 + d₁ / (1 + d₂ / (1 + …))) of DLMF 8.17.22, by the modified
/// Lentz method.
fn beta_fraction(x: f64, a: f64, b: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut c = 1.0;
    let mut d = 1.0 - (a + b) * x / (a + 1.0);
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..200_000 {
        let m = f64::from(m);
        for coefficient in [
            m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m)),
            -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0)),
        ] {
            d = 1.0 + coefficient * d;
            if d.abs() < TINY {
                d = TINY;
            }
            c = 1.0 + coefficient / c;
            if c.abs() < TINY {
                c = TINY;
            }
            d = 1.0 / d;
            h *= d * c;
        }
        if (d * c - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// ln I_x(a, b) by the continued fraction, for x below (a + 1)/(a + b + 2) where it converges
/// (y = 1 − x).
fn ln_beta_by_fraction(x: f64, y: f64, a: f64, b: f64) -> f64 {
    ln_beta_front(x, y, a, b) + ln(beta_fraction(x, a, b) / a)
}

/// ln(1 − I_x(a, b)) where I_x(a, b) is above ½ although x is below (a + 1)/(a + b + 2) (a
/// small first shape). Near 0 by the series I = x^a/(a B) · (1 + Σ_(n ≥ 1) (1 − b)ₙ xⁿ a /
/// (n! (a + n))) (DLMF §8.17), so 1 − I = −expm1(a ln x − ln(a B)) − x^a/(a B) · Σ; otherwise
/// by the fraction for y = 1 − x, unless y has rounded to 1 (x below 2^-53), where that fraction
/// does not hold and the complement is taken from ln I itself.
fn ln_beta_complement(x: f64, y: f64, a: f64, b: f64, li: f64) -> f64 {
    if x <= 0.5 && (b - 1.0) * x < 1.0 {
        let lg = a * ln(x) - ln(a) - ln_beta(a, b);
        let (mut s, mut term) = (0.0, 1.0);
        for n in 1..400 {
            let nf = f64::from(n);
            term *= (nf - b) * x / nf;
            let t = a * term / (a + nf);
            s += t;
            if t.abs() <= 1e-17 * s.abs() || term == 0.0 {
                break;
            }
        }
        let g = exp(lg);
        return ln(-expm1(lg) - g * s);
    }
    if y >= 1.0 {
        return log1m_exp(li);
    }
    ln_beta_by_fraction(y, x, b, a)
}

/// ln I_x(a, b) and ln(1 − I_x(a, b)), the regularised incomplete beta function and its
/// complement, each computed directly where it is the smaller.
pub fn ln_incomplete_beta(x: f64, a: f64, b: f64) -> (f64, f64) {
    ln_incomplete_beta_at(x, 1.0 - x, a, b)
}

/// [`ln_incomplete_beta`] with y = 1 − x given, as exactly as the caller has it.
fn ln_incomplete_beta_at(x: f64, y: f64, a: f64, b: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (f64::NEG_INFINITY, 0.0);
    }
    if y <= 0.0 {
        return (0.0, f64::NEG_INFINITY);
    }
    if x < (a + 1.0) / (a + b + 2.0) {
        let li = ln_beta_by_fraction(x, y, a, b);
        if li > LN_HALF {
            return (li, ln_beta_complement(x, y, a, b, li));
        }
        return (li, log1m_exp(li));
    }
    let lj = ln_beta_by_fraction(y, x, b, a);
    if lj > LN_HALF {
        return (ln_beta_complement(y, x, b, a, lj), lj);
    }
    (log1m_exp(lj), lj)
}

/// The Beta(`a`, `b`) quantile on [0, 1] at u, v = 1 − u.
pub fn beta(a: f64, b: f64, u: f64, v: f64) -> f64 {
    if a.min(b) > CONCENTRATED_FROM {
        // The spread, relative to x and to 1 − x, is below 1/√min(a, b) < 10^-18, so even 40
        // standard deviations out (u = 10^-300) is within half a unit in the last place of the
        // mean a/(a + b), formed here from the shapes' ratio so that a + b cannot overflow.
        return if a <= b {
            let r = a / b;
            r / (1.0 + r)
        } else {
            1.0 / (1.0 + b / a)
        };
    }
    // At or below ½ when u is at most I_½: solved for x there, and above it for 1 − x, so that
    // the variable solved for keeps its digits.
    let (li, lj) = ln_incomplete_beta(0.5, a, b);
    let below_half = if u <= v { ln(u) <= li } else { ln(v) >= lj };
    if below_half {
        beta_low(a, b, u, v)
    } else {
        1.0 - beta_low(b, a, v, u)
    }
}

/// The x at or below ½ (given that it is) with I_x(a, b) = u, v = 1 − u.
fn beta_low(a: f64, b: f64, u: f64, v: f64) -> f64 {
    let lower = u <= v;
    let target = if lower { ln(u) } else { ln(v) };
    // I ≈ x^a / (a B(a, b)) near 0.
    let ln_small = (ln(u) + ln(a) + ln_beta(a, b)) / a;
    let mut start = None;
    if a > 1.0 && b > 1.0 {
        // Abramowitz and Stegun 26.5.22.
        let z = normal(u, v);
        let lambda = (z * z - 3.0) / 6.0;
        let h = 2.0 / (1.0 / (2.0 * a - 1.0) + 1.0 / (2.0 * b - 1.0));
        let w = z * (h + lambda).sqrt() / h
            - (1.0 / (2.0 * b - 1.0) - 1.0 / (2.0 * a - 1.0))
                * (lambda + 5.0 / 6.0 - 2.0 / (3.0 * h));
        if 2.0 * w < 700.0 {
            start = Some(a / (a + b * exp(2.0 * w)));
        }
    }
    let mut x = match start {
        Some(s) if s > 0.0 && s <= 0.5 && !(lower && ln_small < ln(s) - 0.7) => s,
        _ => {
            if ln_small < LN_SMALLEST {
                return 0.0;
            }
            exp(ln_small).min(0.5)
        }
    };
    if x.is_nan() || x <= 0.0 || x >= 1.0 {
        x = 0.25;
    }
    let (mut lo, mut hi) = (0.0, 0.5 * (1.0 + 1e-7));
    let mut miss = f64::INFINITY;
    for _ in 0..200 {
        if x <= 0.0 {
            return 0.0;
        }
        let (li, lj) = ln_incomplete_beta(x, a, b);
        let lf = if lower { li } else { lj };
        let g = lf - target;
        // Within rounding of the target: x is as good as it gets.
        if g.abs() <= 4.0 * EPS * target.abs().max(1.0) {
            return x;
        }
        if (g < 0.0) == lower {
            lo = x;
        } else {
            hi = x;
        }
        // d ln I / d ln x = x f(x) / I, x f(x) = x^a (1 − x)^(b − 1) / B(a, b).
        let ln_xf = ln_beta_front(x, 1.0 - x, a, b) - log1p(-x);
        let slope = exp(ln_xf - lf) * if lower { 1.0 } else { -1.0 };
        let dt = -g / slope;
        let stalled = lo > 0.0 && g.abs() > 0.5 * miss;
        miss = g.abs();
        let newton = if dt.is_finite() && !stalled {
            x * exp(dt.clamp(-5.0, 5.0))
        } else {
            f64::NAN
        };
        let next = if newton > lo && newton < hi {
            newton
        } else if lo > 0.0 && hi / lo < 4.0 {
            0.5 * (lo + hi)
        } else if lo > 0.0 {
            lo.sqrt() * hi.sqrt()
        } else {
            hi / 4.0
        };
        if (next - x).abs() <= 4.0 * EPS * next || hi - lo <= 4.0 * EPS * hi {
            return next;
        }
        x = next;
    }
    x
}

// ------------------------------------------------------------------------------------------
// Counts.

/// A count's cumulative probabilities for [`count`]: ln F(k) and ln S(k), S(k) = P(X > k), both
/// computed directly; ln P(X = k); and P(X = k + 1) / P(X = k).
trait Count {
    fn tails(&self, k: f64) -> (f64, f64);
    fn ln_pmf(&self, k: f64) -> f64;
    fn ratio_up(&self, k: f64) -> f64;
}

struct PoissonCount(f64);

impl Count for PoissonCount {
    fn tails(&self, k: f64) -> (f64, f64) {
        // F(k) = Q(k + 1, mean), S(k) = P(k + 1, mean).
        let (lp, lq) = ln_incomplete_gamma(k + 1.0, self.0);
        (lq, lp)
    }
    fn ln_pmf(&self, k: f64) -> f64 {
        ln_poisson_pmf(k, self.0)
    }
    fn ratio_up(&self, k: f64) -> f64 {
        self.0 / (k + 1.0)
    }
}

struct BinomialCount {
    p: f64,
    n: f64,
}

/// A binomial whose rarer side expects fewer successes than this has its tails summed from its
/// probabilities (cheap there, and free of the rounding of 1 − p that a huge n with a tiny p
/// brings to the incomplete beta function).
const SUMMED_BELOW: f64 = 30.0;

impl BinomialCount {
    /// ln F(k) and ln S(k) as sums of probabilities outward from k, each term from the last by
    /// the ratio of neighbouring probabilities, until the terms no longer count.
    fn summed(&self, k: f64) -> (f64, f64) {
        let lp = self.ln_pmf(k);
        let (mut below, mut term, mut j) = (1.0, 1.0, k);
        while j > 0.0 {
            term /= self.ratio_up(j - 1.0);
            j -= 1.0;
            below += term;
            if term <= 1e-17 * below {
                break;
            }
        }
        let (mut above, mut term, mut j) = (0.0, 1.0, k);
        while j < self.n {
            term *= self.ratio_up(j);
            j += 1.0;
            above += term;
            if term <= 1e-17 * above {
                break;
            }
        }
        let ls = if above > 0.0 {
            lp + ln(above)
        } else {
            f64::NEG_INFINITY
        };
        (lp + ln(below), ls)
    }
}

impl Count for BinomialCount {
    fn tails(&self, k: f64) -> (f64, f64) {
        if k >= self.n {
            return (0.0, f64::NEG_INFINITY);
        }
        let q = 1.0 - self.p;
        if (self.n * self.p).min(self.n * q) < SUMMED_BELOW {
            return self.summed(k);
        }
        // F(k) = I_(1 − p)(n − k, k + 1), S(k) = I_p(k + 1, n − k).
        let (ls, lf) = ln_incomplete_beta_at(self.p, q, k + 1.0, self.n - k);
        (lf, ls)
    }
    fn ln_pmf(&self, k: f64) -> f64 {
        ln_binomial_pmf(k, self.n, self.p)
    }
    fn ratio_up(&self, k: f64) -> f64 {
        (self.n - k) / (k + 1.0) * (self.p / (1.0 - self.p))
    }
}

/// A count search whose target is more than e^700 times the tail at its start walks the tail in
/// logarithms until it is within e^350 of the target, before scaling by it.
const REBASE_ABOVE: f64 = 700.0;
const REBASE_TO: f64 = 350.0;

/// The smallest whole k from 0 to `most` with F(k) ≥ u (v = 1 − u), from the start `k0`.
fn count(c: &impl Count, u: f64, v: f64, k0: f64, most: f64) -> f64 {
    let lower = u <= v;
    let mut k = k0.clamp(0.0, most);
    let mut attempt = 0;
    while attempt < 3 {
        // Everything is scaled by the exact tail at the start, so it stays near 1.
        let (lf, ls) = c.tails(k);
        let reference = if lower { lf } else { ls };
        if reference == f64::NEG_INFINITY {
            // The tail is 0 here (below the support, or past the last count): the answer lies
            // the other way.
            if lower && k < most {
                k += 1.0;
                continue;
            }
            if !lower && k > 0.0 {
                k -= 1.0;
                continue;
            }
            return k;
        }
        let ln_target = if lower { ln(u) } else { ln(v) };
        if ln_target - reference > REBASE_ABOVE && (if lower { k < most } else { k > 0.0 }) {
            // The target is too far above the tail here to be scaled by it (e^709 overflows),
            // as from a start far from the answer: the tail is walked towards it as a logarithm,
            // F(k + 1) = F(k) + P(k + 1) or S(k − 1) = S(k) + P(k), and the search starts again
            // from exact values there.
            let mut tail = reference;
            while ln_target - tail > REBASE_TO && (if lower { k < most } else { k > 0.0 }) {
                if lower {
                    k += 1.0;
                    tail = log_add(tail, c.ln_pmf(k));
                } else {
                    tail = log_add(tail, c.ln_pmf(k));
                    k -= 1.0;
                }
            }
            continue;
        }
        attempt += 1;
        let target = exp(ln_target - reference);
        let mut tail = 1.0;
        let mut p = exp(c.ln_pmf(k) - reference);
        // A bound on the sums' rounding, relative to the tail (the exact tails are good to
        // about 10^-13).
        let mut error = 1e-12;
        let decided = if lower {
            // F(k − 1) = F(k) − P(k).
            if tail >= target {
                while k > 0.0 {
                    let below = tail - p;
                    error += 4.0 * EPS;
                    if below < target {
                        break;
                    }
                    tail = below;
                    p /= c.ratio_up(k - 1.0);
                    k -= 1.0;
                }
            } else {
                while k < most {
                    p *= c.ratio_up(k);
                    k += 1.0;
                    tail += p;
                    error += 4.0 * EPS;
                    if tail >= target {
                        break;
                    }
                }
            }
            let margin = error * tail.max(target);
            tail - target > margin && (k == 0.0 || target - (tail - p) > margin)
        } else {
            // S(k − 1) = S(k) + P(k); the answer is the smallest k with S(k) ≤ v.
            if tail <= target {
                while k > 0.0 {
                    let above = tail + p;
                    error += 4.0 * EPS;
                    if above > target {
                        break;
                    }
                    tail = above;
                    p /= c.ratio_up(k - 1.0);
                    k -= 1.0;
                }
            } else {
                while k < most {
                    p *= c.ratio_up(k);
                    k += 1.0;
                    tail -= p;
                    error += 4.0 * EPS;
                    if tail <= target {
                        break;
                    }
                }
            }
            let margin = error * (tail + p).max(target);
            target - tail > margin && (k == 0.0 || tail + p - target > margin)
        };
        if decided || attempt == 3 || !p.is_finite() {
            return k;
        }
    }
    k
}

/// The mean from which a Poisson count is a rounded expansion rather than a whole-number search:
/// far above 2^53, where adding 1 to a count stalls.
const POISSON_EXPANSION_FROM: f64 = 1e15;

/// 2^52: from here a `f64` no longer steps through the whole numbers one at a time.
const WHOLE_STEPS: f64 = 4_503_599_627_370_496.0;

/// The value at u of a count with this mean, standard deviation and skewness, from the
/// Cornish–Fisher expansion to its skewness term, x = mean + sd (z + skew (z² − 1)/6), with a
/// count's continuity correction: the search's start, and the value itself past 2^52.
fn cornish_fisher(u: f64, v: f64, mean: f64, sd: f64, skew: f64) -> f64 {
    let z = normal(u, v);
    mean + sd * (z + skew * (z * z - 1.0) / 6.0)
}

/// The Poisson quantile with this `mean` (0 or more) at u, v = 1 − u.
pub fn poisson(mean: f64, u: f64, v: f64) -> f64 {
    if mean.is_nan() || mean <= 0.0 {
        return 0.0;
    }
    let sd = mean.sqrt();
    let x = cornish_fisher(u, v, mean, sd, 1.0 / sd);
    if mean >= POISSON_EXPANSION_FROM {
        return (x - 0.5).ceil().max(0.0);
    }
    count(&PoissonCount(mean), u, v, x.floor(), f64::INFINITY)
}

/// The binomial quantile, `trials` with success `probability`, at u, v = 1 − u.
pub fn binomial(probability: f64, trials: u64, u: f64, v: f64) -> u64 {
    let p = probability;
    if p.is_nan() || p <= 0.0 || trials == 0 {
        return 0;
    }
    if p >= 1.0 {
        return trials;
    }
    let n = trials as f64;
    let q = 1.0 - p;
    let (mean, sd) = (n * p, (n * p * q).sqrt());
    let x = cornish_fisher(u, v, mean, sd, (q - p) / sd);
    let k = if mean + 50.0 * sd + 100.0 >= WHOLE_STEPS {
        (x - 0.5).ceil().clamp(0.0, n)
    } else {
        count(&BinomialCount { p, n }, u, v, x.floor(), n)
    };
    (k as u64).min(trials)
}
