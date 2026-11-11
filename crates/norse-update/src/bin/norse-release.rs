//! `norse-release`: the release signing tool for the Norse apps (feature `sign` of norse-update; never shipped in an app).
//!
//! ```text
//! norse-release keygen [--id <id>] [--out <file>]     new key pair; writes ONLY the secret key file (mode 0600), prints the public line
//! norse-release pubkey [--key <file>]                 prints the public line for release-keys.txt
//! norse-release sign [--key <file>] [--force] <SHA256SUMS>   writes <SHA256SUMS>.sig
//! norse-release verify [--keys <file>] [--files] <SHA256SUMS> [<SHA256SUMS.sig>]
//! ```
//! The key file defaults to `$NORSE_RELEASE_KEY`, else `~/.config/norse-release/release.key`. `keygen` refuses folders inside a
//! repository, a synced folder or a project (see `norse_update::sign::SHARED_MARKERS`). `verify` uses the keys built into this
//! version unless `--keys` names a file of `release <id> <base64>` lines; `--files` also checks the hashes of the listed files.
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::wildcard_imports
)]
#![warn(clippy::todo, clippy::dbg_macro)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use norse_update::TrustedKeys;
use norse_update::sign::{SecretKey, default_key_path, read_key_file, write_key_file};

const USAGE: &str = "usage:
  norse-release keygen [--id <id>] [--out <file>]
  norse-release pubkey [--key <file>]
  norse-release sign [--key <file>] [--force] <SHA256SUMS>
  norse-release verify [--keys <file>] [--files] <SHA256SUMS> [<SHA256SUMS.sig>]
The key file defaults to $NORSE_RELEASE_KEY, else ~/.config/norse-release/release.key.";

struct Args {
    flags: Vec<(String, Option<String>)>,
    free: Vec<String>,
}

impl Args {
    fn parse(raw: &[String], with_value: &[&str]) -> Result<Args, String> {
        let mut a = Args {
            flags: Vec::new(),
            free: Vec::new(),
        };
        let mut it = raw.iter();
        while let Some(s) = it.next() {
            if let Some(name) = s.strip_prefix("--") {
                if with_value.contains(&name) {
                    let v = it.next().ok_or_else(|| format!("--{name} needs a value"))?;
                    a.flags.push((name.to_owned(), Some(v.clone())));
                } else {
                    a.flags.push((name.to_owned(), None));
                }
            } else {
                a.free.push(s.clone());
            }
        }
        Ok(a)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }

    fn only(&self, allowed: &[&str]) -> Result<(), String> {
        match self
            .flags
            .iter()
            .find(|(n, _)| !allowed.contains(&n.as_str()))
        {
            Some((n, _)) => Err(format!("unknown option --{n}")),
            None => Ok(()),
        }
    }
}

fn key_path(a: &Args) -> Result<PathBuf, String> {
    a.value("key")
        .or(a.value("out"))
        .map(PathBuf::from)
        .or_else(default_key_path)
        .ok_or_else(|| "no key file: set NORSE_RELEASE_KEY or pass --key".into())
}

/// `norse-YYYY-MM` from the system clock.
#[allow(clippy::disallowed_methods)] // a native command-line tool: reading the clock is fine
fn default_id() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("norse-{y}-{m:02}")
}

fn check_sums_format(text: &str) -> Result<usize, String> {
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (hash, name) = line
            .split_once(' ')
            .ok_or_else(|| format!("SHA256SUMS line {}: want '<sha256>  <file>'", i + 1))?;
        if hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || name.trim_start_matches([' ', '*']).is_empty()
        {
            return Err(format!(
                "SHA256SUMS line {}: want '<sha256>  <file>'",
                i + 1
            ));
        }
        n += 1;
    }
    if n == 0 {
        Err("SHA256SUMS is empty".into())
    } else {
        Ok(n)
    }
}

fn keygen(a: &Args) -> Result<(), String> {
    a.only(&["id", "out"])?;
    let id = a.value("id").map_or_else(default_id, str::to_owned);
    let path = key_path(a)?;
    let key = SecretKey::generate(&id)?;
    write_key_file(&path, &key)?;
    println!(
        "wrote the secret key to {} (mode 0600; it is not printed)",
        path.display()
    );
    println!("key id: {id}");
    println!("public key line (put it in crates/norse-update/release-keys.txt):");
    print!("{}", key.public_line());
    Ok(())
}

fn pubkey(a: &Args) -> Result<(), String> {
    a.only(&["key"])?;
    print!("{}", read_key_file(&key_path(a)?)?.public_line());
    Ok(())
}

fn sign(a: &Args) -> Result<(), String> {
    a.only(&["key", "force"])?;
    let [sums] = a.free.as_slice() else {
        return Err("sign: give the SHA256SUMS file".into());
    };
    let data = std::fs::read(sums).map_err(|e| format!("{sums}: {e}"))?;
    let text = String::from_utf8(data.clone()).map_err(|_| format!("{sums}: not text"))?;
    let n = check_sums_format(&text)?;
    let key = read_key_file(&key_path(a)?)?;
    let out = PathBuf::from(format!("{sums}.sig"));
    if out.exists() && !a.has("force") {
        return Err(format!(
            "{} exists; pass --force to replace it",
            out.display()
        ));
    }
    std::fs::write(&out, key.sign(&data)).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "signed {sums} ({n} files) with key {}: wrote {}",
        key.id(),
        out.display()
    );
    Ok(())
}

fn verify(a: &Args) -> Result<(), String> {
    a.only(&["keys", "files"])?;
    let (sums, sig) = match a.free.as_slice() {
        [s] => (s.clone(), format!("{s}.sig")),
        [s, g] => (s.clone(), g.clone()),
        _ => return Err("verify: give the SHA256SUMS file (and optionally its .sig)".into()),
    };
    let keys = match a.value("keys") {
        Some(f) => {
            let text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
            TrustedKeys::parse(&text).map_err(|bad| format!("{f}: {}", bad.join("; ")))?
        }
        None => {
            let k = TrustedKeys::embedded().clone();
            if k.is_empty() {
                return Err("this build has no trusted release key (crates/norse-update/release-keys.txt is empty); pass --keys <file>".into());
            }
            k
        }
    };
    let data = std::fs::read(&sums).map_err(|e| format!("{sums}: {e}"))?;
    let sig_text = std::fs::read_to_string(&sig).map_err(|e| format!("{sig}: {e}"))?;
    let id = keys.verify(&data, &sig_text).map_err(|e| e.detail)?;
    println!("good signature on {sums} by key {id}");
    if a.has("files") {
        let text = String::from_utf8_lossy(&data);
        let dir = Path::new(&sums).parent().unwrap_or(Path::new("."));
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Some((_, name)) = line.split_once(' ') else {
                continue;
            };
            let name = name.trim_start_matches([' ', '*']);
            let want = norse_update::sums::expected(
                &text,
                Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(name),
            )
            .map_err(|e| e.detail)?;
            let got = norse_update::sums::file_sha256(&dir.join(name))
                .map_err(|e| format!("{name}: {e}"))?;
            if got != want {
                return Err(format!("{name}: SHA-256 does not match SHA256SUMS"));
            }
            println!("ok  {name}");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = raw.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let parsed = Args::parse(rest, &["id", "out", "key", "keys"]);
    let r = parsed.and_then(|a| match cmd.as_str() {
        "keygen" => keygen(&a),
        "pubkey" => pubkey(&a),
        "sign" => sign(&a),
        "verify" => verify(&a),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other:?}\n{USAGE}")),
    });
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("norse-release: {e}");
            ExitCode::FAILURE
        }
    }
}
