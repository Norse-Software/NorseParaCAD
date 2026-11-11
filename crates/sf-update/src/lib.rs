//! Check for updates for Norse ParaCAD: the app's settings for `norse-update` (repository, file
//! name, version, built-in keys) and the commands `update.check` / `update.install` /
//! `update.status` / `update.cancel`, which MCP (`update_check`, `update_install`, ...) and the
//! window share; the command line (`norseparacad update check|install`) runs [`run`], which
//! waits for the download. The window runs the same [`config`] on its own background job
//! (`crates/sf-gui/src/updateui.rs`), and so does `update.install`: it checks what needs no
//! network, starts the download on the process's update job ([`job`]) and answers at once, so
//! that a download never holds the session (an agent's other commands go on meanwhile);
//! `update.status` says how far it got.
//!
//! Nothing here runs by itself: no check at start-up, no timer, no setting for it. A check is one
//! GET to the GitHub Releases API; an install needs `confirm: true`, a writable AppImage and a
//! release signed by a key in `crates/norse-update/release-keys.txt`. All network code is in
//! `norse-update` (`net.rs`).
//!
//! In **debug builds only**, [`FEED_ENV`] (or `set_feed_override`, for tests in this process)
//! replaces GitHub with another server of the same API (a local test server), and
//! `set_target_override` names the file to treat as the running AppImage. Neither exists in a
//! release build, which always asks `api.github.com` and reads `APPIMAGE`.

use norse_update::{Config, Feed, Job, Phase, Target, TrustedKeys};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, NoInput, Output};

/// The organisation the releases come from.
pub const OWNER: &str = "Norse-Software";
/// The repository the releases come from (public from the first release on).
pub const REPO: &str = "NorseParaCAD";
/// The module of the two commands.
pub const MODULE: &str = "update";
/// Debug builds only: base URL of a GitHub-compatible API (`http://127.0.0.1:<port>/repos/o/r`)
/// used instead of GitHub.
pub const FEED_ENV: &str = "NORSE_PARACAD_UPDATE_FEED";

#[cfg(debug_assertions)]
static FEED_OVERRIDE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
#[cfg(debug_assertions)]
static TARGET_OVERRIDE: std::sync::RwLock<Option<std::path::PathBuf>> =
    std::sync::RwLock::new(None);

/// The running version as the releases are tagged: the workspace version and the release label
/// as a pre-release (`26.11.1-alpha`), the same as in the AppImage's file name
/// (`tools/version.sh --file`).
pub fn version() -> String {
    version_of(sf_core::VERSION, sf_core::RELEASE_LABEL)
}

/// `26.11.1` and `alpha` give `26.11.1-alpha`; an empty label gives the version alone.
pub fn version_of(version: &str, label: &str) -> String {
    if label.trim().is_empty() {
        version.to_owned()
    } else {
        format!("{version}-{}", label.trim())
    }
}

/// The AppImage's name in a release: `NorseParaCAD-<version>-<arch>.AppImage` (what
/// `tools/appimage.sh` writes).
pub fn asset_pattern() -> String {
    format!("NorseParaCAD-*-{}.AppImage", std::env::consts::ARCH)
}

/// Debug builds only: use this feed instead of GitHub (`None` = back to normal).
#[cfg(debug_assertions)]
pub fn set_feed_override(url: Option<String>) {
    *FEED_OVERRIDE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = url;
}

/// Debug builds only: treat this file as the running AppImage (`None` = read `APPIMAGE` again).
#[cfg(debug_assertions)]
pub fn set_target_override(path: Option<std::path::PathBuf>) {
    *TARGET_OVERRIDE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = path;
}

#[cfg(debug_assertions)]
fn feed_override() -> Option<String> {
    if let Some(u) = FEED_OVERRIDE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    {
        return Some(u);
    }
    std::env::var(FEED_ENV).ok().filter(|v| !v.is_empty())
}

#[cfg(not(debug_assertions))]
fn feed_override() -> Option<String> {
    None
}

/// Where releases are listed: GitHub (always in a release build).
pub fn feed() -> Feed {
    match feed_override() {
        Some(u) => Feed::Url(u),
        None => Feed::github(OWNER, REPO),
    }
}

/// What this process runs from (`APPIMAGE`; in a debug build a test may name another file).
pub fn target() -> Target {
    #[cfg(debug_assertions)]
    if let Some(p) = TARGET_OVERRIDE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    {
        return Target::from_env(Some(p.into_os_string()));
    }
    Target::current()
}

/// The updater settings of this build. Pre-releases are offered while the running version is one
/// itself (an alpha gets the next alpha), because GitHub's `/releases/latest` leaves them out.
pub fn config() -> Config {
    let current = version();
    let prerelease = norse_update::Version::parse(&current).is_some_and(|v| v.is_prerelease());
    Config {
        current_version: current,
        feed: feed(),
        asset_pattern: asset_pattern(),
        keys: TrustedKeys::embedded().clone(),
        prerelease,
    }
}

/// Where this process runs from, as JSON (`appimage`, `path`, or `code` and `reason`).
pub fn target_json(t: &Target) -> Json {
    match t {
        Target::AppImage(p) => json!({"appimage": true, "path": p}),
        Target::Elsewhere(e) => {
            json!({"appimage": false, "code": e.kind.code(), "reason": e.detail})
        }
    }
}

fn base(cfg: &Config, target: &Target) -> Map<String, Json> {
    let mut m = Map::new();
    m.insert("current".into(), json!(cfg.current_version));
    m.insert("page_url".into(), json!(cfg.feed.page()));
    m.insert(
        "can_install".into(),
        json!(cfg.can_install() && matches!(target, Target::AppImage(_))),
    );
    m.insert(
        "trusted_keys".into(),
        json!(cfg.keys.ids().collect::<Vec<_>>()),
    );
    m.insert("target".into(), target_json(target));
    m
}

fn merge(mut m: Map<String, Json>, v: Json) -> Json {
    if let Json::Object(o) = v {
        m.extend(o);
    }
    Json::Object(m)
}

fn ok(m: Map<String, Json>, v: Json) -> Json {
    merge(
        m,
        merge(Map::from_iter([("ok".to_owned(), json!(true))]), v),
    )
}

/// `update.check`: one request, no change. `ok: false` with `code` and `error` when it failed (no
/// network, no release yet ...).
pub fn check_json(cfg: &Config, target: &Target) -> Json {
    let m = base(cfg, target);
    match norse_update::check(cfg) {
        Ok(c) => ok(m, c.to_json()),
        Err(e) => merge(m, norse_update::error_json(&e)),
    }
}

/// `update.install`: check, then download, verify and swap the AppImage. Refused without
/// `confirm`. Does not restart: the new version runs from the next start (`restart_needed`).
pub fn install_json(
    cfg: &Config,
    target: &Target,
    confirm: bool,
    allow_downgrade: bool,
) -> Result<Json, String> {
    if !confirm {
        return Err(
            "update.install replaces the program's AppImage: pass \"confirm\": true (look first with update.check)"
                .into(),
        );
    }
    let m = base(cfg, target);
    let c = match norse_update::check(cfg) {
        Ok(c) => c,
        Err(e) => return Ok(merge(m, norse_update::error_json(&e))),
    };
    let never = std::sync::atomic::AtomicBool::new(false);
    let quiet = |_: u64, _: u64| {};
    Ok(
        match norse_update::install(cfg, &c.release, target, allow_downgrade, &quiet, &never) {
            Ok(i) => ok(m, i.to_json()),
            Err(e) => merge(m, norse_update::error_json(&e)),
        },
    )
}

/// The two commands by name, with the app's settings and target (the CLI calls this).
pub fn run(name: &str, req: &Json) -> Result<Json, String> {
    let cfg = config();
    let t = target();
    match name {
        "update.check" => Ok(check_json(&cfg, &t)),
        "update.install" => install_json(
            &cfg,
            &t,
            req.get("confirm") == Some(&json!(true)),
            req.get("allow_downgrade") == Some(&json!(true)),
        ),
        _ => Err(format!("unknown update command `{name}`")),
    }
}

/// The process's update job for the commands (`update.install` starts it, `update.status` reads
/// it, `update.cancel` stops it): one per process, as there is one program file to replace.
pub fn job() -> &'static Job {
    static JOB: std::sync::OnceLock<Job> = std::sync::OnceLock::new();
    JOB.get_or_init(Job::new)
}

/// Where an update job stands, as JSON: `state` is `idle`, `checking`, `checked`,
/// `downloading` (`version`, `done`, `total` bytes; 0 = not known), `installed` (what
/// `update.install` used to answer: `path`, `old`, `version`, `key`, `restart_needed`) or `failed`
/// (`code`, `error`, `hint`); `busy` while it runs.
pub fn phase_json(p: &Phase) -> Json {
    let mut m = Map::new();
    m.insert("busy".into(), json!(p.busy()));
    let (state, more) = match p {
        Phase::Idle => ("idle", json!({})),
        Phase::Checking => ("checking", json!({})),
        Phase::Checked(c) => ("checked", c.to_json()),
        Phase::Downloading {
            version,
            done,
            total,
        } => (
            "downloading",
            json!({"version": version, "done": done, "total": total}),
        ),
        Phase::Installed(i) => ("installed", i.to_json()),
        Phase::Failed(e) => {
            let code = e.kind.code();
            (
                "failed",
                json!({"code": code, "error": e.detail, "hint": hint(code)}),
            )
        }
    };
    m.insert("state".into(), json!(state));
    merge(m, more)
}

/// `update.install` for an agent: refused without `confirm`; what can be told without the network
/// (not an AppImage, no trusted key) is answered at once as an error, as before. Otherwise the
/// check, download, verification and swap start on `job` and the answer comes at once:
/// `started: true` and the job's state (poll `update.status`). A job that is running already is
/// `busy`; one that has installed a version says so again instead of installing twice (the new
/// version runs from the next start).
pub fn start_install_json(
    job: &Job,
    cfg: Config,
    target: Target,
    confirm: bool,
    allow_downgrade: bool,
) -> Result<Json, String> {
    if !confirm {
        return Err(
            "update.install replaces the program's AppImage: pass \"confirm\": true (look first with update.check)"
                .into(),
        );
    }
    let m = base(&cfg, &target);
    if let Target::Elsewhere(e) = &target {
        return Ok(merge(m, norse_update::error_json(e)));
    }
    if !cfg.can_install() {
        let e = norse_update::Error::new(
            norse_update::ErrorKind::NoTrustedKeys,
            "this build trusts no release key, so it installs nothing; download the release by hand",
        );
        return Ok(merge(m, norse_update::error_json(&e)));
    }
    let now = job.phase();
    if now.busy() {
        let e = norse_update::Error::new(
            norse_update::ErrorKind::Busy,
            "an update is already being installed (see update.status)",
        );
        let mut m = m;
        if let Json::Object(o) = phase_json(&now) {
            m.extend(o);
        }
        return Ok(merge(m, norse_update::error_json(&e)));
    }
    if matches!(now, Phase::Installed(_)) {
        return Ok(ok(m, phase_json(&now)));
    }
    if !job.start_update(cfg, target, allow_downgrade, || {}) {
        return Ok(merge(m, phase_json(&job.phase())));
    }
    let mut started = phase_json(&job.phase());
    started["started"] = json!(true);
    started["poll"] = json!("update.status");
    Ok(ok(m, started))
}

/// What to try for a failure, by its code.
pub fn hint(code: &str) -> &'static str {
    match code {
        "network" => "Check the internet connection and try again.",
        "no_release" => "No release is published yet; there is nothing to install.",
        "http" | "bad_response" => "GitHub answered something unexpected; try again later.",
        "no_asset" => {
            "The release has no AppImage for this machine, or no signed SHA256SUMS; download it by hand from page_url."
        }
        "no_trusted_keys" => {
            "This build trusts no release key; download the release by hand from page_url."
        }
        "bad_signature" => {
            "Do not install this file. The signature does not match a key this build trusts."
        }
        "checksum" => "The download did not match SHA256SUMS; try again, or download it by hand.",
        "not_newer" => "The release is not newer; pass allow_downgrade to install it anyway.",
        "not_appimage" => {
            "The program does not run from an AppImage; download the new version from page_url."
        }
        "not_writable" => "Move the AppImage to a folder you can write to, or download by hand.",
        "busy" => "An update is already being installed; wait for it.",
        _ => "Try again, or download the release by hand from page_url.",
    }
}

/// A JSON answer with `ok: false` as a command error (code, the English detail, a hint, and the
/// whole answer as details).
fn as_result(v: Json) -> Result<Output, CommandError> {
    if v["ok"] == json!(true) {
        return Ok(Output::new(v));
    }
    let code = v["code"].as_str().unwrap_or("update_failed").to_owned();
    let msg = v["error"]
        .as_str()
        .unwrap_or("the update failed")
        .to_owned();
    Err(CommandError::new(&code, msg)
        .with_hint(hint(&code))
        .with_details(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InstallInput {
    /// Must be true: you (or the person) have decided to replace the program's AppImage.
    confirm: bool,
    /// Also install when the release is not newer than the running version (default false).
    #[serde(default)]
    allow_downgrade: bool,
}

/// What `update.check` does, for `commands.list` and the MCP tool list.
pub const CHECK_DESCRIPTION: &str = "Ask GitHub Releases whether a newer Norse ParaCAD exists. One HTTPS GET to api.github.com with the generic User-Agent norse-update; nothing about the person, the machine or the documents is sent, and nothing is checked automatically: only this command, `norseparacad update check` and the Check for updates button ask. Answer: current and latest version, relation (newer, same, older), update_available, release (version, tag, notes as short plain text, page_url, asset, signed), page_url, can_install (runs from a writable AppImage and this build trusts a release key), target, trusted_keys. Errors carry a code (network, http, no_release, bad_response ...). Changes nothing.";

/// What `update.install` does.
pub const INSTALL_DESCRIPTION: &str = "Install the newer Norse ParaCAD release over the running AppImage: checks the release, verifies SHA256SUMS.sig (Ed25519, a key built into the program) and the SHA-256 of the download, keeps the current file as <file>.old and swaps the new one in atomically. Requires confirm: true. Only when the program runs from a writable AppImage (else the error not_appimage or not_writable; open page_url instead); never a downgrade unless allow_downgrade. The download runs in the background and this answers at once with started: true and state (checking): other commands keep working meanwhile. Poll update.status until state is installed (path, version, restart_needed) or failed (code such as bad_signature, checksum, not_newer, network; error; hint); update.cancel stops it. A second install while one runs is refused (busy). Every failure leaves the installed program untouched. Does not restart: the new version runs from the next start (restart_needed). Changes no document.";

/// What `update.status` does.
pub const STATUS_DESCRIPTION: &str = "Where the update started by update.install stands, without waiting: state idle, checking, downloading (version, done and total bytes), installed (path, old, version, key, restart_needed) or failed (code, error, hint), busy while it runs, and as update.check: current, page_url, can_install, target. Asks nothing of the network. Changes nothing.";

/// What `update.cancel` does.
pub const CANCEL_DESCRIPTION: &str = "Stop the update started by update.install while it checks or downloads: the partly downloaded file is removed and the installed program stays as it was (state failed, code cancelled; cancelled: true when one was running). A swap that has already happened is not undone. Changes no document.";

/// Adds `update.check` (looks) and `update.install` (replaces the AppImage; marked destructive
/// and as writing a file, so a person beside an agent is asked first).
pub fn register(r: &mut CommandRegistry) {
    r.add::<NoInput>(
        MODULE,
        "update.check",
        CommandKind::Read,
        CHECK_DESCRIPTION,
        |_s, _i| as_result(check_json(&config(), &target())),
    );
    r.add::<InstallInput>(
        MODULE,
        "update.install",
        CommandKind::Session,
        INSTALL_DESCRIPTION,
        |_s, i| {
            let v = start_install_json(job(), config(), target(), i.confirm, i.allow_downgrade)
                .map_err(|e| {
                    CommandError::new("confirm_required", e)
                        .with_hint("Run update.check, ask the person, then pass confirm: true.")
                })?;
            as_result(v)
        },
    );
    r.mark_destructive("update.install");
    r.mark_writes_files("update.install");
    r.add::<NoInput>(
        MODULE,
        "update.status",
        CommandKind::Read,
        STATUS_DESCRIPTION,
        |_s, _i| {
            Ok(Output::new(merge(
                base(&config(), &target()),
                phase_json(&job().phase()),
            )))
        },
    );
    r.add::<NoInput>(
        MODULE,
        "update.cancel",
        CommandKind::Session,
        CANCEL_DESCRIPTION,
        |_s, _i| {
            let j = job();
            let was = j.phase().busy();
            j.cancel();
            let mut v = phase_json(&j.phase());
            v["cancelled"] = json!(was);
            Ok(Output::new(v))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_workspace_version_with_the_label_as_a_pre_release() {
        assert_eq!(version_of("26.11.1", "alpha"), "26.11.1-alpha");
        assert_eq!(version_of("26.11.1", ""), "26.11.1");
        assert_eq!(
            version(),
            format!("{}-{}", sf_core::VERSION, sf_core::RELEASE_LABEL)
        );
        let c = config();
        assert_eq!(c.current_version, version());
        assert!(c.prerelease, "an alpha also looks at pre-releases");
        assert_eq!(c.asset_pattern, "NorseParaCAD-*-x86_64.AppImage");
    }
}
