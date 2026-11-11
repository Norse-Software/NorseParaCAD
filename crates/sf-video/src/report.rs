//! The progress file of `video.encode`: the latest progress block as one small line of JSON,
//! rewritten whole (a temporary file, then a rename) so a reader never sees half of it.

use crate::progress::Progress;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The least time between two writes of a running film (ten a second at most).
pub const MIN_GAP: Duration = Duration::from_millis(100);

/// The states a progress file can say.
pub const RUNNING: &str = "running";
pub const DONE: &str = "done";
pub const CANCELLED: &str = "cancelled";
pub const FAILED: &str = "failed";

/// The line for a progress block.
pub fn line(p: &Progress, state: &str) -> Value {
    json!({
        "frame": p.frame,
        "percent": p.percent,
        "fps": p.fps,
        "speed": p.speed,
        "out_time_s": p.out_time_us as f64 / 1e6,
        "state": state,
    })
}

/// Writes the file; remembers when it last did.
pub struct ProgressFile {
    path: PathBuf,
    last_write: Option<Instant>,
    last: Option<Progress>,
}

impl ProgressFile {
    pub fn new(path: PathBuf) -> Self {
        ProgressFile {
            path,
            last_write: None,
            last: None,
        }
    }

    fn write(&mut self, v: &Value) {
        let mut tmp = self.path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        if std::fs::write(&tmp, format!("{v}\n")).is_ok()
            && std::fs::rename(&tmp, &self.path).is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
        self.last_write = Some(Instant::now());
    }

    /// A block arrived: written when the last write is old enough.
    pub fn update(&mut self, p: &Progress) {
        self.last = Some(p.clone());
        if self.last_write.is_none_or(|t| t.elapsed() >= MIN_GAP) {
            self.write(&line(p, RUNNING));
        }
    }

    /// The run is over: the last block (or zeros) with the final state, written at once.
    /// `done` shows 100 percent.
    pub fn finish(&mut self, state: &str, frames: u64) {
        let mut p = self.last.clone().unwrap_or(Progress {
            frame: frames,
            fps: 0.0,
            out_time_us: 0,
            speed: None,
            total_size: None,
            total_frames: frames,
            percent: 0.0,
            done: false,
        });
        if state == DONE {
            p.percent = 100.0;
        }
        self.write(&line(&p, state));
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
