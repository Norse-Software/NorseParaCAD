#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The kernel measured against formulas (`docs/KERNEL-MEASURED.md`).
//!
//! The normal test runs a quick subset. The whole measurement is
//! `cargo test -p sf-kernel --test measured measure_all -- --ignored --nocapture`: each group of
//! cases runs in a process of its own, so a crash or a hang loses one case and not the rest.

mod measured_cases;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use measured_cases::{Case, Want, all};
use sf_kernel::{BoolOp, Shape, boolean, box_shape};

/// A case that takes longer than this is "too slow".
const LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Right,
    Wrong,
    Refused,
    Crashed,
    Slow,
}

impl Status {
    fn word(self) -> &'static str {
        match self {
            Status::Right => "right",
            Status::Wrong => "wrong",
            Status::Refused => "refused",
            Status::Crashed => "crashed",
            Status::Slow => "too-slow",
        }
    }
}

fn close(got: f64, want: f64, tol: f64) -> bool {
    (got - want).abs() <= tol * want.abs() + 1e-9
}

/// Whether there is material at a point: what a 0.02 cube there has in common with the body.
fn is_in_material(shape: &Shape, at: [f64; 3]) -> bool {
    let low = at.map(|x| x - 0.01);
    let bit = box_shape(0.02, 0.02, 0.02, low, false).expect("a small cube");
    boolean(shape, &bit, BoolOp::Intersect)
        .ok()
        .and_then(|s| s.properties().ok())
        .is_some_and(|p| p.volume > 4e-6)
}

/// Run one case and judge it. A refusal the case asks for counts as right.
fn judge(case: &Case) -> (Status, String) {
    let made = (case.make)();
    let allowed: &[f64] = match &case.want {
        Want::Volume(v) | Want::RefuseOr(v) => v,
        Want::Refuse => &[],
    };
    let shape = match made {
        Err(e) => {
            assert!(!e.0.contains("HARNESS"), "{}: {}", case.name, e.0);
            return match case.want {
                Want::Volume(_) => (Status::Refused, e.0),
                _ => (Status::Right, format!("refused: {}", e.0)),
            };
        }
        Ok(s) => s,
    };
    let got = match shape.properties() {
        Ok(p) => (p.volume, p.solids),
        // an empty result measures as nothing
        Err(_) => (0.0, 0),
    };
    let (volume, solids) = got;
    let wanted = allowed
        .iter()
        .map(|w| format!("{w:.6}"))
        .collect::<Vec<_>>()
        .join(" or ");
    let said = format!("volume {volume:.6}, {solids} solid(s); want {wanted}");
    if case.want == Want::Refuse {
        return (Status::Wrong, format!("{said}a refusal"));
    }
    if !allowed.iter().any(|w| close(volume, *w, case.tol)) {
        return (Status::Wrong, said);
    }
    if volume != 0.0 && (solids == 0 || !shape.is_valid()) {
        return (Status::Wrong, format!("{said}; not a valid solid"));
    }
    for (point, inside) in &case.probes {
        if is_in_material(&shape, *point) != *inside {
            return (
                Status::Wrong,
                format!("point {point:?} should be inside={inside}"),
            );
        }
    }
    (Status::Right, said)
}

impl PartialEq for Want {
    fn eq(&self, other: &Want) -> bool {
        matches!(
            (self, other),
            (Want::Refuse, Want::Refuse)
                | (Want::Volume(_), Want::Volume(_))
                | (Want::RefuseOr(_), Want::RefuseOr(_))
        )
    }
}

#[test]
fn the_quick_cases_come_out_right() {
    sf_kernel::init();
    let cases = all();
    let mut bad = Vec::new();
    let mut ran = 0;
    for case in cases.iter().filter(|c| c.quick) {
        ran += 1;
        let (status, said) = judge(case);
        if status != Status::Right {
            bad.push(format!(
                "{}: {}: {} ({said})",
                case.group,
                case.name,
                status.word()
            ));
        }
    }
    assert!(ran >= 30, "only {ran} quick cases");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_cases_are_enough_and_named_apart() {
    let cases = all();
    assert!(cases.len() >= 150, "{}", cases.len());
    let mut names: Vec<String> = cases
        .iter()
        .map(|c| format!("{}/{}", c.group, c.name))
        .collect();
    names.sort();
    let before = names.len();
    names.dedup();
    assert_eq!(before, names.len());
}

#[test]
fn a_wrong_volume_and_a_missing_refusal_are_seen() {
    sf_kernel::init();
    let mut cases = all();
    let case = cases
        .iter_mut()
        .find(|c| c.group == "face-offset" && c.quick)
        .unwrap();
    case.want = Want::Volume(vec![30_000.0 * 1.00001]);
    assert_eq!(judge(case).0, Status::Wrong);
    case.want = Want::Refuse;
    assert_eq!(judge(case).0, Status::Wrong);
    case.want = Want::Volume(vec![30_000.0]);
    assert_eq!(judge(case).0, Status::Right);
    case.probes.push(([20.0, 15.0, 100.0], true));
    assert_eq!(judge(case).0, Status::Wrong);
}

/// The child process of `measure_all`: one group, from a given case on.
#[test]
#[ignore = "a part of measure_all"]
fn child_group() {
    let Ok(group) = std::env::var("KERNEL_GROUP") else {
        return;
    };
    let from: usize = std::env::var("KERNEL_FROM").unwrap().parse().unwrap();
    sf_kernel::init();
    let cases = all();
    for (i, case) in cases
        .iter()
        .filter(|c| c.group == group)
        .enumerate()
        .skip(from)
    {
        println!("@BEGIN {i}");
        let start = Instant::now();
        let (status, said) = judge(case);
        println!(
            "@END {i}\t{}\t{:.3}\t{}",
            status.word(),
            start.elapsed().as_secs_f64(),
            said.replace(['\n', '\t'], " ")
        );
    }
    println!("@DONE");
}

struct Outcome {
    status: String,
    seconds: f64,
    said: String,
}

/// Run one group in child processes until every case has an outcome.
fn run_group(group: &str, count: usize) -> Vec<Outcome> {
    let mut out: Vec<Outcome> = Vec::new();
    while out.len() < count {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["child_group", "--exact", "--ignored", "--nocapture"])
            .env("KERNEL_GROUP", group)
            .env("KERNEL_FROM", out.len().to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the child");
        let pipe = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut open = false;
        let mut slow = false;
        loop {
            match lines.recv_timeout(LIMIT) {
                Ok(line) => {
                    if line.contains("@BEGIN ") {
                        open = true;
                    } else if let Some(at) = line.find("@END ") {
                        let mut f = line[at..].split('\t').skip(1);
                        out.push(Outcome {
                            status: f.next().unwrap().to_owned(),
                            seconds: f.next().unwrap().parse().unwrap(),
                            said: f.next().unwrap_or("").to_owned(),
                        });
                        open = false;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    slow = true;
                    // only our own child
                    let _ = child.kill();
                    break;
                }
            }
        }
        let status = child.wait().expect("wait for the child");
        drop(lines);
        let _ = reader.join();
        if open {
            let kind = if slow { Status::Slow } else { Status::Crashed };
            out.push(Outcome {
                status: kind.word().to_owned(),
                seconds: if slow { LIMIT.as_secs_f64() } else { 0.0 },
                said: format!("the process ended with {status}"),
            });
        } else if out.len() < count {
            assert!(
                status.success() && !slow,
                "{group}: the child stopped between cases: {status}"
            );
        }
    }
    out
}

#[test]
#[ignore = "the whole measurement; see docs/KERNEL-MEASURED.md"]
fn measure_all() {
    let cases = all();
    let mut groups: Vec<&str> = Vec::new();
    for c in &cases {
        if !groups.contains(&c.group) {
            groups.push(c.group);
        }
    }
    let start = Instant::now();
    let mut table: BTreeMap<&str, [usize; 5]> = BTreeMap::new();
    let mut failed = Vec::new();
    for group in &groups {
        let mine: Vec<&Case> = cases.iter().filter(|c| c.group == *group).collect();
        for (case, o) in mine.iter().zip(run_group(group, mine.len())) {
            let column = ["right", "wrong", "refused", "crashed", "too-slow"]
                .iter()
                .position(|w| *w == o.status)
                .unwrap();
            table.entry(group).or_default()[column] += 1;
            println!(
                "CASE\t{group}\t{}\t{}\t{:.3}\t{}",
                case.name, o.status, o.seconds, o.said
            );
            if column != 0 {
                failed.push(format!(
                    "{group} / {}: {} ({})",
                    case.name, o.status, o.said
                ));
            }
        }
    }
    println!("\ngroup              cases right wrong refused crashed too-slow");
    let mut sum = [0; 5];
    for group in &groups {
        let t = table[group];
        for k in 0..5 {
            sum[k] += t[k];
        }
        println!(
            "{group:<18} {:>5} {:>5} {:>5} {:>7} {:>7} {:>8}",
            t.iter().sum::<usize>(),
            t[0],
            t[1],
            t[2],
            t[3],
            t[4]
        );
    }
    println!(
        "{:<18} {:>5} {:>5} {:>5} {:>7} {:>7} {:>8}",
        "all",
        sum.iter().sum::<usize>(),
        sum[0],
        sum[1],
        sum[2],
        sum[3],
        sum[4]
    );
    println!("\nNOT RIGHT ({}):", failed.len());
    for f in &failed {
        println!("  {f}");
    }
    println!("measured in {:.1} s", start.elapsed().as_secs_f64());
}
