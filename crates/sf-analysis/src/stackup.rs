//! A one-dimensional tolerance stack-up (wave 6): a chain of dimensions, each with a nominal
//! value, an upper and a lower deviation and a direction (adds to or takes from the result),
//! gives the closing dimension (a gap, a clearance, an overall length) by worst case, by root
//! sum of squares and, when asked, by a Monte Carlo run with a fixed seed (the same seed always
//! gives the same numbers).
//!
//! **Indicative only.** The chain is linear (sensitivity +1 or -1, or a factor given), the
//! dimensions are independent, a normal dimension's tolerance band is taken as plus or minus
//! `sigma_level` standard deviations (3 when not given) about its middle, and a uniform one is
//! spread evenly over its band. Real processes drift, are skewed and are correlated: the
//! statistical numbers are an estimate, the worst case is the only bound.

/// How a dimension is spread over its tolerance band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Distribution {
    /// Normal, the band being +- `sigma_level` standard deviations.
    Normal,
    /// Even over the band.
    Uniform,
}

impl Distribution {
    pub fn name(self) -> &'static str {
        match self {
            Distribution::Normal => "normal",
            Distribution::Uniform => "uniform",
        }
    }
}

/// One dimension of the chain.
#[derive(Debug, Clone, PartialEq)]
pub struct Contributor {
    pub name: String,
    pub nominal: f64,
    /// The upper deviation (largest size is `nominal + upper`).
    pub upper: f64,
    /// The lower deviation, signed (smallest size is `nominal + lower`, so usually negative).
    pub lower: f64,
    /// How the dimension enters the closing dimension: +1 adds, -1 takes away, or another factor
    /// (a lever ratio, the cosine of an angle).
    pub sensitivity: f64,
    pub distribution: Distribution,
    /// For a normal dimension: how many standard deviations half the band is.
    pub sigma_level: f64,
}

impl Contributor {
    /// The middle of the band.
    pub fn middle(&self) -> f64 {
        self.nominal + 0.5 * (self.upper + self.lower)
    }

    /// Half the width of the band.
    pub fn half_band(&self) -> f64 {
        0.5 * (self.upper - self.lower)
    }

    /// The standard deviation of the dimension.
    pub fn sigma(&self) -> f64 {
        match self.distribution {
            Distribution::Normal => self.half_band() / self.sigma_level,
            Distribution::Uniform => self.half_band() / 3f64.sqrt(),
        }
    }
}

/// The stack.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub contributors: Vec<Contributor>,
    /// The smallest closing dimension allowed.
    pub lower_limit: Option<f64>,
    /// The largest closing dimension allowed.
    pub upper_limit: Option<f64>,
}

/// A Monte Carlo run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonteCarlo {
    pub samples: usize,
    pub seed: u64,
    /// The number of equal bins of the histogram between the smallest and largest sample.
    pub bins: usize,
}

/// The largest number of Monte Carlo samples.
pub const MAX_SAMPLES: usize = 2_000_000;

/// One dimension's share of the result.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub name: String,
    /// Its part of the worst-case range, 0 to 1.
    pub worst_case: f64,
    /// Its part of the variance (root sum of squares), 0 to 1.
    pub variance: f64,
}

/// A range of the closing dimension and whether it keeps to the limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    /// None when no limit is given.
    pub within_limits: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct McResult {
    pub samples: usize,
    pub seed: u64,
    pub mean: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
    /// The 0.135 % and 99.865 % points (the +- 3 sigma points of a normal spread).
    pub p_low: f64,
    pub p_high: f64,
    /// The share of samples outside the limits (None without limits).
    pub outside: Option<f64>,
    /// `bins` counts over equal bins from `min` to `max`.
    pub histogram: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackResult {
    pub nominal: f64,
    pub worst_case: Range,
    /// Middle of the result (with the bands' middles) +- the root sum of squares of the half
    /// bands.
    pub rss: Range,
    /// The statistical estimate: the result's mean and standard deviation from the
    /// dimensions' standard deviations.
    pub mean: f64,
    pub std_dev: f64,
    /// The share outside the limits estimated from a normal spread with that mean and standard
    /// deviation (None without limits).
    pub estimated_outside: Option<f64>,
    /// Process capability index Cpk against the limits (None without a limit or with no
    /// spread).
    pub cpk: Option<f64>,
    pub shares: Vec<Share>,
    pub monte_carlo: Option<McResult>,
    pub warnings: Vec<String>,
}

fn within(min: f64, max: f64, lo: Option<f64>, hi: Option<f64>) -> Option<bool> {
    if lo.is_none() && hi.is_none() {
        return None;
    }
    Some(lo.is_none_or(|l| min >= l) && hi.is_none_or(|h| max <= h))
}

/// The error function by Abramowitz and Stegun 7.1.26 (absolute error below 1.5e-7).
pub fn erf(x: f64) -> f64 {
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    s * y
}

/// The normal cumulative distribution.
pub fn normal_cdf(z: f64) -> f64 {
    0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2))
}

/// A small fixed random generator (SplitMix64): the same seed always gives the same stream.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in (0, 1), never 0.
    pub fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// Standard normal (Box-Muller, one value per call).
    pub fn normal(&mut self) -> f64 {
        let (u1, u2) = (self.uniform(), self.uniform());
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
}

fn check(stack: &Stack) -> Result<(), String> {
    if stack.contributors.is_empty() {
        return Err("The stack needs at least one dimension.".to_owned());
    }
    for c in &stack.contributors {
        let n = &c.name;
        if ![c.nominal, c.upper, c.lower, c.sensitivity, c.sigma_level]
            .iter()
            .all(|x| x.is_finite())
        {
            return Err(format!("Dimension `{n}` has a value that is not a number."));
        }
        if c.upper < c.lower {
            return Err(format!(
                "Dimension `{n}`: the upper deviation ({}) is below the lower one ({}).",
                c.upper, c.lower
            ));
        }
        if c.sigma_level <= 0.0 {
            return Err(format!("Dimension `{n}`: sigma_level must be above 0."));
        }
    }
    if let (Some(l), Some(h)) = (stack.lower_limit, stack.upper_limit)
        && l > h
    {
        return Err(format!(
            "The lower limit ({l}) is above the upper limit ({h})."
        ));
    }
    Ok(())
}

/// The stack-up of `stack`, with a Monte Carlo run when `mc` is given.
pub fn solve(stack: &Stack, mc: Option<MonteCarlo>) -> Result<StackResult, String> {
    check(stack)?;
    let (lo, hi) = (stack.lower_limit, stack.upper_limit);
    let cs = &stack.contributors;
    let nominal: f64 = cs.iter().map(|c| c.sensitivity * c.nominal).sum();
    // worst case: each dimension at the end of its band that moves the result most
    let (mut wmin, mut wmax) = (0.0, 0.0);
    for c in cs {
        let a = c.sensitivity * (c.nominal + c.upper);
        let b = c.sensitivity * (c.nominal + c.lower);
        wmin += a.min(b);
        wmax += a.max(b);
    }
    let mean: f64 = cs.iter().map(|c| c.sensitivity * c.middle()).sum();
    let rss = cs
        .iter()
        .map(|c| (c.sensitivity * c.half_band()).powi(2))
        .sum::<f64>()
        .sqrt();
    let std_dev = cs
        .iter()
        .map(|c| (c.sensitivity * c.sigma()).powi(2))
        .sum::<f64>()
        .sqrt();
    let wsum: f64 = cs
        .iter()
        .map(|c| (c.sensitivity * c.half_band()).abs())
        .sum();
    let vsum: f64 = rss * rss;
    let shares = cs
        .iter()
        .map(|c| {
            let t = (c.sensitivity * c.half_band()).abs();
            Share {
                name: c.name.clone(),
                worst_case: if wsum > 0.0 { t / wsum } else { 0.0 },
                variance: if vsum > 0.0 { t * t / vsum } else { 0.0 },
            }
        })
        .collect();
    let estimated_outside = if lo.is_none() && hi.is_none() {
        None
    } else if std_dev > 0.0 {
        let below = lo.map_or(0.0, |l| normal_cdf((l - mean) / std_dev));
        let above = hi.map_or(0.0, |h| 1.0 - normal_cdf((h - mean) / std_dev));
        Some(below + above)
    } else {
        Some(if within(mean, mean, lo, hi) == Some(true) {
            0.0
        } else {
            1.0
        })
    };
    let cpk = if std_dev > 0.0 && (lo.is_some() || hi.is_some()) {
        let a = lo.map_or(f64::INFINITY, |l| (mean - l) / (3.0 * std_dev));
        let b = hi.map_or(f64::INFINITY, |h| (h - mean) / (3.0 * std_dev));
        Some(a.min(b))
    } else {
        None
    };
    let mut warnings = Vec::new();
    if cs.iter().any(|c| c.sensitivity.abs() != 1.0) {
        warnings.push(
            "Some dimensions enter with a factor other than 1: the chain is taken as linear."
                .to_owned(),
        );
    }
    if cs.len() < 4 {
        warnings.push(format!(
            "Only {} dimension(s): a statistical result from so few is rough; the worst case is the safe bound.",
            cs.len()
        ));
    }
    let monte_carlo = match mc {
        None => None,
        Some(m) => Some(monte_carlo(stack, m)?),
    };
    Ok(StackResult {
        nominal,
        worst_case: Range {
            min: wmin,
            max: wmax,
            within_limits: within(wmin, wmax, lo, hi),
        },
        rss: Range {
            min: mean - rss,
            max: mean + rss,
            within_limits: within(mean - rss, mean + rss, lo, hi),
        },
        mean,
        std_dev,
        estimated_outside,
        cpk,
        shares,
        monte_carlo,
        warnings,
    })
}

/// The Monte Carlo run alone.
pub fn monte_carlo(stack: &Stack, m: MonteCarlo) -> Result<McResult, String> {
    check(stack)?;
    if m.samples < 2 || m.samples > MAX_SAMPLES {
        return Err(format!(
            "The number of samples must be from 2 to {MAX_SAMPLES}."
        ));
    }
    let mut rng = Rng::new(m.seed);
    let mut xs: Vec<f64> = Vec::with_capacity(m.samples);
    for _ in 0..m.samples {
        let mut x = 0.0;
        for c in &stack.contributors {
            let d = match c.distribution {
                Distribution::Normal => c.middle() + c.sigma() * rng.normal(),
                Distribution::Uniform => c.nominal + c.lower + (c.upper - c.lower) * rng.uniform(),
            };
            x += c.sensitivity * d;
        }
        xs.push(x);
    }
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let outside = if stack.lower_limit.is_none() && stack.upper_limit.is_none() {
        None
    } else {
        let bad = xs
            .iter()
            .filter(|x| {
                stack.lower_limit.is_some_and(|l| **x < l)
                    || stack.upper_limit.is_some_and(|h| **x > h)
            })
            .count();
        Some(bad as f64 / n)
    };
    let mut sorted = xs.clone();
    sorted.sort_by(f64::total_cmp);
    let at = |p: f64| sorted[((p * (n - 1.0)).round() as usize).min(sorted.len() - 1)];
    let (min, max) = (sorted[0], sorted[sorted.len() - 1]);
    let bins = m.bins.clamp(1, 1000);
    let mut histogram = vec![0u64; bins];
    let w = (max - min) / bins as f64;
    for x in &xs {
        let k = if w > 0.0 {
            (((x - min) / w) as usize).min(bins - 1)
        } else {
            0
        };
        histogram[k] += 1;
    }
    Ok(McResult {
        samples: m.samples,
        seed: m.seed,
        mean,
        std_dev: var.sqrt(),
        min,
        max,
        p_low: at(0.00135),
        p_high: at(0.99865),
        outside,
        histogram,
    })
}
