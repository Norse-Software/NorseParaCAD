//! Running ffmpeg and following it.

use crate::plan::Plan;
use crate::progress::{Progress, ProgressParser};
use crate::{VideoError, missing_program};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How much of ffmpeg's complaint is kept in an error.
const STDERR_KEPT: usize = 1500;

/// What a finished run says.
#[derive(Debug, Clone, PartialEq)]
pub struct RunStats {
    /// Pictures written, as the last progress block says (the plan's number when ffmpeg gave
    /// no progress at all).
    pub frames: u64,
    pub seconds: f64,
    pub last: Option<Progress>,
}

/// How long ffmpeg is given to stop after it was asked to quit (`q` on its input), before it
/// is killed.
pub const QUIT_GRACE: Duration = Duration::from_secs(2);

/// How often the cancel file is looked for.
const CANCEL_POLL: Duration = Duration::from_millis(40);

/// The words of a cancelled run.
pub const CANCELLED: &str = "The film was cancelled.";

/// Start `program` with the plan's arguments and read its progress until it ends.
/// `on_progress` is called at every block. A failure carries what ffmpeg wrote on stderr.
pub fn run(
    program: &str,
    plan: &Plan,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<RunStats, VideoError> {
    run_with(program, plan, None, on_progress)
}

/// As [`run`], and when `cancel_file` appears ffmpeg is asked to quit (`q`), and killed if it
/// has not ended after [`QUIT_GRACE`]; the answer is then the error `cancelled`.
pub fn run_with(
    program: &str,
    plan: &Plan,
    cancel_file: Option<&Path>,
    on_progress: &mut dyn FnMut(&Progress),
) -> Result<RunStats, VideoError> {
    let started = Instant::now();
    let mut child = Command::new(program)
        .args(&plan.args)
        .stdin(if cancel_file.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing_program(program, &e))?;
    let mut err = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut b);
        }
        String::from_utf8_lossy(&b).into_owned()
    });
    // the lines come through a channel, so the loop can look at the cancel file while ffmpeg
    // is quiet
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    } else {
        drop(tx);
    }
    let mut stdin = child.stdin.take();
    let mut parser = ProgressParser::new(u64::from(plan.expected_frames));
    let mut last = None;
    let mut asked_at: Option<Instant> = None;
    let mut killed = false;
    loop {
        match rx.recv_timeout(CANCEL_POLL) {
            Ok(line) => {
                if let Some(p) = parser.feed(&line) {
                    on_progress(&p);
                    last = Some(p);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if asked_at.is_none() && cancel_file.is_some_and(Path::exists) {
            asked_at = Some(Instant::now());
            if let Some(mut i) = stdin.take() {
                let _ = i.write_all(b"q\n");
                let _ = i.flush();
            }
        }
        if let Some(t) = asked_at
            && !killed
            && t.elapsed() >= QUIT_GRACE
        {
            let _ = child.kill();
            killed = true;
            break;
        }
    }
    drop(stdin);
    let status = child.wait();
    // a killed program may have left a helper that still holds the pipe: do not wait for it
    let stderr = if killed {
        String::new()
    } else {
        reader.join().unwrap_or_default()
    };
    let seconds = started.elapsed().as_secs_f64();
    if asked_at.is_some() {
        return Err(VideoError::new("cancelled", CANCELLED));
    }
    let status = status
        .map_err(|e| VideoError::new("encode_failed", format!("Waiting for ffmpeg failed: {e}")))?;
    if !status.success() {
        let how = match status.code() {
            Some(c) => format!("ffmpeg stopped with exit code {c}"),
            None => "ffmpeg was stopped by a signal".to_owned(),
        };
        let tail = tail_of(stderr.trim());
        return Err(VideoError::new(
            "encode_failed",
            if tail.is_empty() {
                format!("{how}.")
            } else {
                format!("{how}: {tail}")
            },
        ));
    }
    let frames = last
        .as_ref()
        .map(|p| p.frame)
        .unwrap_or(u64::from(plan.expected_frames));
    Ok(RunStats {
        frames,
        seconds,
        last,
    })
}

fn tail_of(s: &str) -> String {
    let n = s.chars().count();
    if n <= STDERR_KEPT {
        s.to_owned()
    } else {
        let cut: String = s.chars().skip(n - STDERR_KEPT).collect();
        format!("...{cut}")
    }
}
