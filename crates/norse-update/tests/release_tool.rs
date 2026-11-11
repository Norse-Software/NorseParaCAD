//! The `norse-release` tool end to end, with keys made in a temporary folder (never a real key).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;
use std::process::{Command, Output};

fn tool(args: &[&str], key_env: Option<&Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_norse-release"));
    c.args(args).env_remove("NORSE_RELEASE_KEY");
    if let Some(k) = key_env {
        c.env("NORSE_RELEASE_KEY", k);
    }
    c.output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn keygen_sign_and_verify() {
    let d = tempfile::tempdir().unwrap();
    let key = d.path().join("keys/norse-release/release.key");
    let o = tool(&["keygen", "--id", "test-2026"], Some(&key));
    assert!(o.status.success(), "{}", text(&o));
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    let public = out
        .lines()
        .find(|l| l.starts_with("release test-2026 "))
        .expect("public line")
        .to_owned();
    // The secret seed is never printed.
    let secret = std::fs::read_to_string(&key).unwrap();
    let seed = secret
        .lines()
        .find_map(|l| l.strip_prefix("secret test-2026 "))
        .unwrap();
    assert!(!text(&o).contains(seed));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&key).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // A second keygen to the same file is refused.
    assert!(
        !tool(&["keygen", "--id", "test-2026"], Some(&key))
            .status
            .success()
    );

    let o = tool(&["pubkey"], Some(&key));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), public);

    let rel = d.path().join("release");
    std::fs::create_dir(&rel).unwrap();
    std::fs::write(rel.join("NorseX-1.0.0-x86_64.AppImage"), b"app").unwrap();
    let hash = norse_update::sums::file_sha256(&rel.join("NorseX-1.0.0-x86_64.AppImage")).unwrap();
    let sums = rel.join("SHA256SUMS");
    std::fs::write(
        &sums,
        norse_update::sums::line(&hash, "NorseX-1.0.0-x86_64.AppImage"),
    )
    .unwrap();
    let s = sums.to_str().unwrap();
    let o = tool(&["sign", "--key", key.to_str().unwrap(), s], None);
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        !tool(&["sign", s], Some(&key)).status.success(),
        "an existing .sig is not replaced without --force"
    );
    assert!(tool(&["sign", "--force", s], Some(&key)).status.success());

    let keys = d.path().join("keys.txt");
    std::fs::write(&keys, format!("{public}\n")).unwrap();
    let o = tool(
        &["verify", "--keys", keys.to_str().unwrap(), "--files", s],
        None,
    );
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("good signature")
            && text(&o).contains("ok  NorseX-1.0.0-x86_64.AppImage")
    );

    // A changed file or a changed SHA256SUMS fails.
    std::fs::write(rel.join("NorseX-1.0.0-x86_64.AppImage"), b"app2").unwrap();
    assert!(
        !tool(
            &["verify", "--keys", keys.to_str().unwrap(), "--files", s],
            None
        )
        .status
        .success()
    );
    std::fs::write(&sums, format!("{}  other\n", "0".repeat(64))).unwrap();
    let o = tool(&["verify", "--keys", keys.to_str().unwrap(), s], None);
    assert!(
        !o.status.success() && text(&o).contains("does not match"),
        "{}",
        text(&o)
    );
}

#[test]
fn keygen_refuses_repositories_and_synced_folders() {
    let d = tempfile::tempdir().unwrap();
    for marker in [".git", ".stfolder"] {
        let root = d.path().join(marker.trim_start_matches('.'));
        std::fs::create_dir_all(root.join(marker)).unwrap();
        let key = root.join("sub/release.key");
        let o = tool(&["keygen", "--out", key.to_str().unwrap()], None);
        assert!(!o.status.success());
        assert!(text(&o).contains("refusing"), "{}", text(&o));
        assert!(!key.exists());
    }
}
