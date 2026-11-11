//! The `-progress` stream of ffmpeg: blocks of `key=value` lines, each ending with
//! `progress=continue` or `progress=end`.

use serde::Serialize;

/// How far the encoding has come.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    /// Pictures written so far.
    pub frame: u64,
    /// Pictures a second ffmpeg is making now.
    pub fps: f64,
    /// Length of the film written so far, in microseconds.
    pub out_time_us: u64,
    /// How many times faster than playing (`None` while ffmpeg says N/A).
    pub speed: Option<f64>,
    /// Bytes written so far (`None` while ffmpeg says N/A).
    pub total_size: Option<u64>,
    /// Pictures the film will hold (0 when not known).
    pub total_frames: u64,
    /// From 0 to 100.
    pub percent: f64,
    /// `progress=end` was read.
    pub done: bool,
}

/// Reads the stream a line at a time.
#[derive(Debug, Clone)]
pub struct ProgressParser {
    total: u64,
    frame: u64,
    fps: f64,
    out_time_us: u64,
    speed: Option<f64>,
    total_size: Option<u64>,
}

impl ProgressParser {
    /// `total_frames` is what the film will hold, for the percentage (0 when not known).
    pub fn new(total_frames: u64) -> Self {
        ProgressParser {
            total: total_frames,
            frame: 0,
            fps: 0.0,
            out_time_us: 0,
            speed: None,
            total_size: None,
        }
    }

    /// Give one line; a block is complete at its `progress=` line, which returns the state.
    pub fn feed(&mut self, line: &str) -> Option<Progress> {
        let (key, value) = line.split_once('=')?;
        let value = value.trim();
        match key.trim() {
            "frame" => self.frame = value.parse().unwrap_or(self.frame),
            "fps" => self.fps = value.parse().unwrap_or(0.0),
            "out_time_us" => self.out_time_us = value.parse().unwrap_or(self.out_time_us),
            "speed" => self.speed = value.trim_end_matches('x').trim().parse().ok(),
            "total_size" => self.total_size = value.parse().ok(),
            "progress" => {
                let done = value == "end";
                if !done && value != "continue" {
                    return None;
                }
                let percent = if self.total == 0 {
                    0.0
                } else {
                    (self.frame as f64 / self.total as f64 * 100.0).min(100.0)
                };
                return Some(Progress {
                    frame: self.frame,
                    fps: self.fps,
                    out_time_us: self.out_time_us,
                    speed: self.speed,
                    total_size: self.total_size,
                    total_frames: self.total,
                    percent,
                    done,
                });
            }
            _ => {}
        }
        None
    }
}

/// Every block in a text.
pub fn parse_progress(text: &str, total_frames: u64) -> Vec<Progress> {
    let mut p = ProgressParser::new(total_frames);
    text.lines().filter_map(|l| p.feed(l)).collect()
}
