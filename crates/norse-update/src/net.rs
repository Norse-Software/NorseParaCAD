//! All network access of the crate: plain GET requests with a generic User-Agent (`norse-update`), no cookies, no tokens, no other
//! headers than `Accept`. HTTPS only, except to the loopback address (tests against a local server).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::error::{Error, ErrorKind, Result};

/// The User-Agent of every request: the same for every app and version, so it says nothing about the person.
pub const USER_AGENT: &str = "norse-update";

/// How many requests this process has started (a test hook: a test of an app checks that nothing
/// was asked of the network before the person pressed the button). Counts attempts, also failed ones.
static REQUESTS: AtomicU64 = AtomicU64::new(0);

/// The number of requests this process has started so far.
pub fn requests_started() -> u64 {
    REQUESTS.load(Ordering::SeqCst)
}

/// The largest download accepted (an AppImage).
pub const MAX_DOWNLOAD: u64 = 4 << 30;

/// Whether `url` may be fetched over plain HTTP: only `http://127.0.0.1`, `http://localhost` and `http://[::1]`.
pub fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if let Some(h) = host.strip_prefix('[') {
        h.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').map_or(host, |(h, _)| h)
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn check_scheme(url: &str) -> Result<()> {
    if url.starts_with("https://") || is_loopback_http(url) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::BadResponse,
            format!("refusing a non-HTTPS address: {url}"),
        ))
    }
}

/// A fresh agent per request (nothing is kept between requests). Redirects from an HTTPS address stay on HTTPS.
fn agent(url: &str, per_read: Duration) -> ureq::Agent {
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    let cfg = ureq::Agent::config_builder()
        .https_only(!is_loopback_http(url))
        .user_agent(USER_AGENT)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(per_read))
        .max_redirects(8)
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn map_err(url: &str, e: ureq::Error) -> Error {
    match e {
        ureq::Error::StatusCode(404) => {
            Error::new(ErrorKind::NoRelease, format!("{url}: not found (404)"))
        }
        ureq::Error::StatusCode(c) => Error::new(ErrorKind::Http, format!("{url}: HTTP {c}")),
        ureq::Error::BodyExceedsLimit(n) => Error::new(
            ErrorKind::BadResponse,
            format!("{url}: answer larger than {n} bytes"),
        ),
        ureq::Error::BadUri(s) => {
            Error::new(ErrorKind::BadResponse, format!("{url}: bad address {s}"))
        }
        other => Error::new(ErrorKind::Network, format!("{url}: {other}")),
    }
}

/// GET `url` and read at most `limit` bytes. `accept` is the `Accept` header.
pub fn get_bytes(url: &str, accept: &str, limit: u64) -> Result<Vec<u8>> {
    check_scheme(url)?;
    let mut resp = agent(url, Duration::from_secs(30))
        .get(url)
        .header("Accept", accept)
        .call()
        .map_err(|e| map_err(url, e))?;
    resp.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| map_err(url, e))
}

/// GET `url` as text.
pub fn get_text(url: &str, limit: u64) -> Result<String> {
    let b = get_bytes(url, "application/octet-stream, text/plain, */*", limit)?;
    String::from_utf8(b)
        .map_err(|_| Error::new(ErrorKind::BadResponse, format!("{url}: not UTF-8 text")))
}

/// Progress of a download: bytes so far and the expected total.
pub type Progress<'a> = &'a (dyn Fn(u64, u64) + Sync);

/// Downloads `url` into the new file `dest` (made with `create_new`; an old file of that name is removed first), at most `size`
/// bytes when `size > 0`, and returns its SHA-256 (hex). The file is removed again on any error or when `cancel` becomes true.
pub fn download(
    url: &str,
    dest: &Path,
    size: u64,
    progress: Progress<'_>,
    cancel: &AtomicBool,
) -> Result<String> {
    check_scheme(url)?;
    let _ = std::fs::remove_file(dest);
    let result = download_inner(url, dest, size, progress, cancel);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

fn download_inner(
    url: &str,
    dest: &Path,
    size: u64,
    progress: Progress<'_>,
    cancel: &AtomicBool,
) -> Result<String> {
    // One byte over the expected size, so a body of exactly `size` bytes is read to its end (and a longer one fails below).
    let limit = if size > 0 { size + 1 } else { MAX_DOWNLOAD };
    let resp = agent(url, Duration::from_secs(60))
        .get(url)
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| map_err(url, e))?;
    let total = if size > 0 {
        size
    } else {
        resp.body().content_length().unwrap_or(0)
    };
    let mut reader = resp.into_body().into_with_config().limit(limit).reader();
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| Error::io(&dest.display().to_string(), &e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    progress(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::new(ErrorKind::Cancelled, "download cancelled"));
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::new(ErrorKind::Network, format!("{url}: {e}"))),
        };
        let chunk = buf.get(..n).unwrap_or_default();
        hasher.update(chunk);
        out.write_all(chunk)
            .map_err(|e| Error::io(&dest.display().to_string(), &e))?;
        done += n as u64;
        progress(done, total.max(done));
    }
    if size > 0 && done != size {
        return Err(Error::new(
            ErrorKind::Network,
            format!("{url}: got {done} of {size} bytes"),
        ));
    }
    out.sync_all()
        .map_err(|e| Error::io(&dest.display().to_string(), &e))?;
    Ok(crate::sums::hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_to_loopback() {
        assert!(is_loopback_http("http://127.0.0.1:8080/x"));
        assert!(is_loopback_http("http://localhost/x"));
        assert!(is_loopback_http("http://[::1]:9/x"));
        assert!(!is_loopback_http("http://example.org/x"));
        assert!(!is_loopback_http("http://127.0.0.1.example.org/x"));
        assert!(!is_loopback_http("https://127.0.0.1/x"));
        assert!(check_scheme("https://api.github.com/x").is_ok());
        assert!(check_scheme("http://example.org/").is_err());
        assert!(check_scheme("ftp://127.0.0.1/").is_err());
    }
}
