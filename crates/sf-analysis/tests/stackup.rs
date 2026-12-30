#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tolerance stack-up (wave 6) against sums done by hand here: worst case, root sum of
//! squares with the bands' middles, the statistical spread of normal and uniform dimensions,
//! the share outside a limit two standard deviations out (2.275 % from a normal table), and a
//! Monte Carlo run that gives the same numbers for the same seed.

use sf_analysis::stackup::{self, Contributor, Distribution, MonteCarlo, Stack, erf, normal_cdf};

fn dim(name: &str, nominal: f64, upper: f64, lower: f64, sens: f64) -> Contributor {
    Contributor {
        name: name.to_owned(),
        nominal,
        upper,
        lower,
        sensitivity: sens,
        distribution: Distribution::Normal,
        sigma_level: 3.0,
    }
}

fn close(got: f64, want: f64, abs: f64) -> bool {
    (got - want).abs() <= abs
}

/// A shaft in a housing bore with two spacers: the end gap is
/// housing 60 +0.1/0 - spacer 10 +-0.05 - shaft shoulder 39.8 +0/-0.06 - spacer 10 +-0.05.
fn gap() -> Stack {
    Stack {
        contributors: vec![
            dim("Housing", 60.0, 0.1, 0.0, 1.0),
            dim("Spacer A", 10.0, 0.05, -0.05, -1.0),
            dim("Shaft", 39.8, 0.0, -0.06, -1.0),
            dim("Spacer B", 10.0, 0.05, -0.05, -1.0),
        ],
        lower_limit: Some(0.0),
        upper_limit: Some(0.45),
    }
}

#[test]
fn worst_case_and_rss_of_a_gap_are_the_hand_sums() {
    let r = stackup::solve(&gap(), None).unwrap();
    // nominal: 60 - 10 - 39.8 - 10 = 0.2
    assert!(close(r.nominal, 0.2, 1e-12), "{}", r.nominal);
    // largest gap: 60.1 - 9.95 - 39.74 - 9.95 = 0.46; smallest: 60 - 10.05 - 39.8 - 10.05 = 0.1
    assert!(close(r.worst_case.max, 0.46, 1e-12), "{}", r.worst_case.max);
    assert!(close(r.worst_case.min, 0.1, 1e-12), "{}", r.worst_case.min);
    assert_eq!(r.worst_case.within_limits, Some(false));
    // middles: 60.05, 10, 39.77, 10 -> 0.28; half bands 0.05, 0.05, 0.03, 0.05
    let rss = (3.0f64 * 0.0025 + 0.0009).sqrt();
    assert!(close(r.mean, 0.28, 1e-12), "{}", r.mean);
    assert!(close(r.rss.min, 0.28 - rss, 1e-12) && close(r.rss.max, 0.28 + rss, 1e-12));
    assert_eq!(r.rss.within_limits, Some(true));
    // normal, band = +-3 sigma: sigma = rss / 3
    assert!(close(r.std_dev, rss / 3.0, 1e-12));
    // Cpk: the nearer limit is 0.45, (0.45 - 0.28) / (3 sigma) = 0.17 / rss
    assert!(close(r.cpk.unwrap(), 0.17 / rss, 1e-9), "{:?}", r.cpk);
    // shares: the shaft has 0.03 of 0.18 of the worst case and 0.0009 of 0.0084 of the variance
    let shaft = r.shares.iter().find(|s| s.name == "Shaft").unwrap();
    assert!(close(shaft.worst_case, 0.03 / 0.18, 1e-12));
    assert!(close(shaft.variance, 0.0009 / 0.0084, 1e-12));
    let total: f64 = r.shares.iter().map(|s| s.variance).sum();
    assert!(close(total, 1.0, 1e-12));
}

#[test]
fn the_share_outside_two_sigma_is_the_normal_table_value() {
    // nine dimensions of +-0.3 (sigma 0.1 each): sigma of the sum is 0.3; a limit 0.6 above
    // the mean is two sigma out, 2.275 % beyond it (normal table)
    let cs: Vec<Contributor> = (0..9)
        .map(|k| dim(&format!("P{k}"), 5.0, 0.3, -0.3, 1.0))
        .collect();
    let s = Stack {
        contributors: cs,
        lower_limit: None,
        upper_limit: Some(45.6),
    };
    let r = stackup::solve(
        &s,
        Some(MonteCarlo {
            samples: 400_000,
            seed: 11,
            bins: 40,
        }),
    )
    .unwrap();
    assert!(close(r.std_dev, 0.3, 1e-12));
    assert!(
        close(r.estimated_outside.unwrap(), 0.022_75, 2e-5),
        "{:?}",
        r.estimated_outside
    );
    let mc = r.monte_carlo.unwrap();
    // the count's own spread at 400 000 samples is about 0.00024
    assert!(
        close(mc.outside.unwrap(), 0.022_75, 0.001),
        "{:?}",
        mc.outside
    );
    assert!(
        close(mc.mean, 45.0, 4.0 * 0.3 / 400_000f64.sqrt()),
        "{}",
        mc.mean
    );
    assert!(close(mc.std_dev, 0.3, 0.003), "{}", mc.std_dev);
    // the 99.865 % point is 3 sigma above the mean
    assert!(close(mc.p_high, 45.9, 0.02), "{}", mc.p_high);
    assert!(close(mc.p_low, 44.1, 0.02), "{}", mc.p_low);
    assert_eq!(mc.histogram.len(), 40);
    assert_eq!(mc.histogram.iter().sum::<u64>(), 400_000);
}

#[test]
fn uniform_dimensions_have_sigma_of_half_band_over_root_3() {
    let mut s = gap();
    for c in &mut s.contributors {
        c.distribution = Distribution::Uniform;
    }
    let r = stackup::solve(
        &s,
        Some(MonteCarlo {
            samples: 300_000,
            seed: 3,
            bins: 30,
        }),
    )
    .unwrap();
    let want = ((3.0f64 * 0.0025 + 0.0009) / 3.0).sqrt();
    assert!(close(r.std_dev, want, 1e-12));
    let mc = r.monte_carlo.unwrap();
    assert!(
        close(mc.std_dev, want, 0.01 * want),
        "{} vs {want}",
        mc.std_dev
    );
    // no sample beyond the worst case
    assert!(
        mc.min >= 0.1 - 1e-12 && mc.max <= 0.46 + 1e-12,
        "{} {}",
        mc.min,
        mc.max
    );
}

#[test]
fn the_same_seed_gives_the_same_numbers_and_another_seed_others() {
    let run = |seed| {
        stackup::monte_carlo(
            &gap(),
            MonteCarlo {
                samples: 5_000,
                seed,
                bins: 20,
            },
        )
        .unwrap()
    };
    let (a, b, c) = (run(42), run(42), run(43));
    assert_eq!(a, b);
    assert_ne!(a.mean, c.mean);
}

#[test]
fn erf_and_the_normal_table_agree() {
    // erf(0.5), erf(1), erf(2) from tables
    assert!(close(erf(0.5), 0.520_499_9, 2e-7));
    assert!(close(erf(1.0), 0.842_700_8, 2e-7));
    assert!(close(erf(-2.0), -0.995_322_3, 2e-7));
    assert!(close(normal_cdf(1.0), 0.841_344_7, 2e-7));
    assert!(close(normal_cdf(-3.0), 0.001_349_9, 2e-7));
}

#[test]
fn a_bad_stack_is_refused_with_a_reason() {
    let mut s = gap();
    s.contributors[0].upper = -1.0;
    assert!(
        stackup::solve(&s, None)
            .unwrap_err()
            .contains("upper deviation")
    );
    let s = Stack {
        contributors: vec![],
        lower_limit: None,
        upper_limit: None,
    };
    assert!(stackup::solve(&s, None).is_err());
    let mut s = gap();
    s.lower_limit = Some(1.0);
    s.upper_limit = Some(0.0);
    assert!(
        stackup::solve(&s, None)
            .unwrap_err()
            .contains("lower limit")
    );
    assert!(
        stackup::monte_carlo(
            &gap(),
            MonteCarlo {
                samples: 1,
                seed: 1,
                bins: 1
            }
        )
        .is_err()
    );
}
