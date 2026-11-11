//! What this ffmpeg can do: encoders, containers, audio readers, and a quick try of every
//! hardware encoder (a few test pictures encoded to nothing, with a time limit).

use crate::plan::{Codec, VAAPI_DEVICE};
use crate::{VideoError, missing_program};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The longest a try of a hardware encoder may take.
pub const PROBE_SECONDS: u64 = 5;

/// The containers the export makes.
pub const CONTAINERS: [&str; 5] = ["mp4", "matroska", "webm", "mov", "gif"];

/// Audio readers worth naming to a person.
pub const AUDIO_DECODERS: [&str; 8] = [
    "flac",
    "pcm_s16le",
    "mp3",
    "aac",
    "vorbis",
    "opus",
    "alac",
    "wmav2",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EncoderInfo {
    /// The name in the options (`h264_nvenc`).
    pub codec: &'static str,
    /// The name in ffmpeg.
    pub encoder: &'static str,
    pub present: bool,
    pub hardware: bool,
    /// For a hardware encoder that is present: whether a test encode worked here.
    pub hardware_ok: Option<bool>,
    /// Why it did not work (the first line ffmpeg said), when it did not.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Capabilities {
    pub program: String,
    pub version: String,
    pub encoders: Vec<EncoderInfo>,
    /// Containers by their ffmpeg names: matroska is mkv.
    pub containers: Vec<(String, bool)>,
    pub audio_decoders: Vec<String>,
    pub audio_encoders: Vec<String>,
    pub hwaccels: Vec<String>,
}

impl Capabilities {
    pub fn encoder(&self, codec: Codec) -> Option<&EncoderInfo> {
        self.encoders.iter().find(|e| e.codec == codec.name())
    }

    /// Whether a codec can be used: present, and for hardware encoders also working.
    pub fn usable(&self, codec: Codec) -> bool {
        self.encoder(codec)
            .is_some_and(|e| e.present && e.hardware_ok.unwrap_or(true))
    }
}

/// The names in the list a `-encoders` or `-decoders` run prints: after the line of dashes,
/// a six-letter flag column, the name, and a description.
pub fn parse_codec_list(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut after_rule = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("---") {
            after_rule = true;
            continue;
        }
        if !after_rule {
            continue;
        }
        let mut it = t.split_whitespace();
        if let (Some(flags), Some(name)) = (it.next(), it.next())
            && flags.len() == 6
            && name != "="
        {
            out.insert(name.to_owned());
        }
    }
    out
}

/// The names in the list a `-muxers` run prints (a name can be a list: `mov,mp4`).
pub fn parse_muxers(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut after_rule = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("---") {
            after_rule = true;
            continue;
        }
        if !after_rule {
            continue;
        }
        let mut it = t.split_whitespace();
        if let (Some(flags), Some(names)) = (it.next(), it.next())
            && flags.contains('E')
        {
            out.extend(names.split(',').map(str::to_owned));
        }
    }
    out
}

/// The methods after `Hardware acceleration methods:`.
pub fn parse_hwaccels(text: &str) -> Vec<String> {
    text.lines()
        .skip_while(|l| !l.starts_with("Hardware acceleration"))
        .skip(1)
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect()
}

/// `ffmpeg version n9.0.2 Copyright ...` becomes `n9.0.2`.
pub fn parse_version(text: &str) -> String {
    text.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(2))
        .unwrap_or("unknown")
        .to_owned()
}

/// Run a program with a time limit; returns (success, stdout, stderr).
pub fn run_limited(
    program: &str,
    args: &[String],
    seconds: u64,
) -> Result<(bool, String, String), VideoError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing_program(program, &e))?;
    // the output is read on other threads so a full pipe never stops the program
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let mut b = Vec::new();
            let _ = std::io::Read::read_to_end(o, &mut b);
            s = String::from_utf8_lossy(&b).into_owned();
        }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = err.as_mut() {
            let mut b = Vec::new();
            let _ = std::io::Read::read_to_end(o, &mut b);
            s = String::from_utf8_lossy(&b).into_owned();
        }
        s
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {}
            Err(_) => break None,
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = t_out.join();
            let _ = t_err.join();
            return Ok((false, String::new(), format!("timed out after {seconds} s")));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let so = t_out.join().unwrap_or_default();
    let se = t_err.join().unwrap_or_default();
    Ok((status.is_some_and(|s| s.success()), so, se))
}

fn ask(program: &str, args: &[&str]) -> Result<String, VideoError> {
    let a: Vec<String> = args.iter().map(|x| (*x).to_owned()).collect();
    let (ok, out, err) = run_limited(program, &a, 20)?;
    if !ok {
        return Err(VideoError::new(
            "ffmpeg_failed",
            format!(
                "`{program} {}` failed: {}",
                args.join(" "),
                err.lines().next().unwrap_or("")
            ),
        ));
    }
    Ok(out)
}

/// The arguments of a test encode of 4 pictures with a hardware encoder.
pub fn probe_args(codec: Codec) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    if codec == Codec::Av1Vaapi {
        a.extend(["-vaapi_device".to_owned(), VAAPI_DEVICE.to_owned()]);
    }
    a.extend(
        [
            "-f",
            "lavfi",
            "-i",
            "color=c=gray:s=256x256:r=25",
            "-frames:v",
            "4",
        ]
        .iter()
        .map(|s| (*s).to_owned()),
    );
    if codec == Codec::Av1Vaapi {
        a.extend(["-vf".to_owned(), "format=nv12,hwupload".to_owned()]);
    }
    a.extend(
        ["-c:v", codec.encoder(), "-f", "null", "-"]
            .iter()
            .map(|s| (*s).to_owned()),
    );
    a
}

/// Ask the program what it can do. Hardware encoders that are present are tried.
pub fn detect(program: &str) -> Result<Capabilities, VideoError> {
    let version = parse_version(
        &ask(program, &["-hide_banner", "-version"]).or_else(|_| ask(program, &["-version"]))?,
    );
    let encoders = parse_codec_list(&ask(program, &["-hide_banner", "-encoders"])?);
    let decoders = parse_codec_list(&ask(program, &["-hide_banner", "-decoders"])?);
    let muxers = parse_muxers(&ask(program, &["-hide_banner", "-muxers"])?);
    let hwaccels = parse_hwaccels(&ask(program, &["-hide_banner", "-hwaccels"])?);
    let mut infos = Vec::new();
    for c in Codec::ALL {
        let present = match c {
            Codec::Copy => true,
            _ => encoders.contains(c.encoder()),
        };
        let mut info = EncoderInfo {
            codec: c.name(),
            encoder: c.encoder(),
            present,
            hardware: c.is_hardware(),
            hardware_ok: None,
            note: None,
        };
        if present && c.is_hardware() {
            let (ok, _, err) = run_limited(program, &probe_args(c), PROBE_SECONDS)?;
            info.hardware_ok = Some(ok);
            if !ok {
                info.note = Some(first_line(&err));
            }
        }
        infos.push(info);
    }
    let containers = CONTAINERS
        .iter()
        .map(|c| ((*c).to_owned(), muxers.contains(*c)))
        .collect();
    let mut audio_decoders: Vec<String> = AUDIO_DECODERS
        .iter()
        .filter(|d| decoders.contains(**d))
        .map(|d| (*d).to_owned())
        .collect();
    audio_decoders.sort();
    let audio_encoders = ["aac", "libopus"]
        .iter()
        .filter(|e| encoders.contains(**e))
        .map(|e| (*e).to_owned())
        .collect();
    Ok(Capabilities {
        program: program.to_owned(),
        version,
        encoders: infos,
        containers,
        audio_decoders,
        audio_encoders,
        hwaccels,
    })
}

fn first_line(s: &str) -> String {
    let l = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("it did not work");
    l.trim().chars().take(200).collect()
}

static CACHE: Mutex<Option<HashMap<String, Capabilities>>> = Mutex::new(None);

/// As [`detect`], but only once for each program in this process (`refresh` asks again).
pub fn detect_cached(program: &str, refresh: bool) -> Result<Capabilities, VideoError> {
    if !refresh
        && let Ok(g) = CACHE.lock()
        && let Some(c) = g.as_ref().and_then(|m| m.get(program))
    {
        return Ok(c.clone());
    }
    let c = detect(program)?;
    if let Ok(mut g) = CACHE.lock() {
        g.get_or_insert_with(HashMap::new)
            .insert(program.to_owned(), c.clone());
    }
    Ok(c)
}
