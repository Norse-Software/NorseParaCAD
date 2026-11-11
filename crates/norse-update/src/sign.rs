//! Release signing (feature `sign`, used by the `norse-release` tool and the tests; the apps are built without it).
//!
//! The secret key file holds one line `secret <id> <base64 32-byte Ed25519 seed>` (plus comments). It is written with mode 0600, never
//! overwritten, and never inside a folder that a version control system, a file sync tool or a development project would pick up
//! ([`refuse_shared_location`]).

use std::io::Write;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use zeroize::Zeroize;

use crate::keys::{b64_decode, b64_encode, public_line, signature_line, valid_id};

/// Names whose presence in a folder or any folder above it means «shared or project folder»: version control (`.git`, `.hg`, `.svn`),
/// a file sync tool (`.stfolder`, `.stignore`), a Rust project (`Cargo.toml`), and an explicit marker anyone can put in a folder that must
/// never hold secrets, such as a folder of projects (`.norse-no-secrets`).
pub const SHARED_MARKERS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".stfolder",
    ".stignore",
    "Cargo.toml",
    ".norse-no-secrets",
];

/// The variable that names the secret key file.
pub const KEY_ENV: &str = "NORSE_RELEASE_KEY";

/// The key file: `NORSE_RELEASE_KEY`, else `$XDG_CONFIG_HOME/norse-release/release.key`, else `~/.config/norse-release/release.key`.
pub fn default_key_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(KEY_ENV).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".config"))
        })?;
    Some(config.join("norse-release").join("release.key"))
}

/// A signing key with its id. `Debug` does not print the secret.
pub struct SecretKey {
    id: String,
    key: SigningKey,
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretKey")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl SecretKey {
    /// From a 32-byte seed (the tool takes it from the operating system's random source; tests use fixed test seeds).
    pub fn from_seed(id: &str, seed: &[u8; 32]) -> Result<SecretKey, String> {
        if !valid_id(id) {
            return Err(format!(
                "bad key id {id:?}: use letters, digits, '-', '_' or '.', at most {} characters",
                crate::keys::MAX_ID
            ));
        }
        Ok(SecretKey {
            id: id.to_owned(),
            key: SigningKey::from_bytes(seed),
        })
    }

    /// A new key from the operating system's random source.
    pub fn generate(id: &str) -> Result<SecretKey, String> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| format!("no random source: {e}"))?;
        let k = SecretKey::from_seed(id, &seed);
        seed.zeroize();
        k
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn public(&self) -> VerifyingKey {
        self.key.verifying_key()
    }

    /// The line for `release-keys.txt`.
    pub fn public_line(&self) -> String {
        public_line(&self.id, &self.public())
    }

    /// The text of the key file.
    pub fn to_file(&self) -> String {
        let mut seed = self.key.to_bytes();
        let s = format!(
            "# Norse release signing key (SECRET). Keep it offline. Never copy it into a repository, a synced folder or a server.\n# Public key: {}secret {} {}\n",
            self.public_line(),
            self.id,
            b64_encode(&seed)
        );
        seed.zeroize();
        s
    }

    /// Reads the text of a key file.
    pub fn from_file(text: &str) -> Result<SecretKey, String> {
        for line in text.lines() {
            let c = line.split_once('#').map_or(line, |(a, _)| a).trim();
            let parts: Vec<&str> = c.split_whitespace().collect();
            if let ["secret", id, seed] = parts.as_slice() {
                let mut bytes = b64_decode(seed).ok_or("the key file has a bad seed")?;
                let arr: Result<[u8; 32], _> = bytes.as_slice().try_into();
                bytes.zeroize();
                let mut arr = arr.map_err(|_| "the key file's seed is not 32 bytes")?;
                let k = SecretKey::from_seed(id, &arr);
                arr.zeroize();
                return k;
            }
        }
        Err("not a Norse release key file (no 'secret <id> <seed>' line)".into())
    }

    /// The `SHA256SUMS.sig` line for `data` (the bytes of `SHA256SUMS`).
    pub fn sign(&self, data: &[u8]) -> String {
        signature_line(&self.id, &self.key.sign(data).to_bytes())
    }
}

/// The nearest folder of `path` that exists, made absolute.
fn existing_ancestor(path: &Path) -> Result<PathBuf, String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("current folder: {e}"))?
            .join(path)
    };
    for a in abs.ancestors().skip(1) {
        if a.exists() {
            return std::fs::canonicalize(a).map_err(|e| format!("{}: {e}", a.display()));
        }
    }
    Err(format!("{}: no folder above it exists", path.display()))
}

/// Refuses a secret key path inside a repository, a synced folder or a project folder (see [`SHARED_MARKERS`]).
pub fn refuse_shared_location(path: &Path) -> Result<(), String> {
    let dir = existing_ancestor(path)?;
    for a in dir.ancestors() {
        for m in SHARED_MARKERS {
            if a.join(m).exists() {
                return Err(format!(
                    "refusing to write a secret key inside {} (it contains {m}); choose a folder outside every repository, synced folder and project, for example on a separate disk",
                    a.display()
                ));
            }
        }
    }
    Ok(())
}

/// Writes the key file: refuses shared locations, makes missing folders with mode 0700, never overwrites, file mode 0600.
pub fn write_key_file(path: &Path, key: &SecretKey) -> Result<(), String> {
    refuse_shared_location(path)?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(parent)
            .map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .map_err(|e| format!("{}: {e} (the tool never overwrites a key)", path.display()))?;
    let mut text = key.to_file();
    let r = f
        .write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("{}: {e}", path.display()));
    text.zeroize();
    r
}

/// Reads a key file (and warns on stderr when others can read it).
pub fn read_key_file(path: &Path) -> Result<SecretKey, String> {
    #[cfg(unix)]
    if let Ok(m) = std::fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        if m.permissions().mode() & 0o077 != 0 {
            eprintln!(
                "warning: {} can be read by other users; run chmod 600 on it",
                path.display()
            );
        }
    }
    let mut text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let k = SecretKey::from_file(&text);
    text.zeroize();
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::TrustedKeys;

    #[test]
    fn key_file_roundtrip_and_signature() {
        let k = SecretKey::from_seed("test-1", &[9; 32]).unwrap();
        let back = SecretKey::from_file(&k.to_file()).unwrap();
        assert_eq!(back.id(), "test-1");
        assert_eq!(back.public(), k.public());
        assert!(
            format!("{k:?}").contains("test-1")
                && !format!("{k:?}").contains(&b64_encode(&[9; 32]))
        );
        let keys = TrustedKeys::parse(&k.public_line()).unwrap();
        assert_eq!(keys.verify(b"data", &k.sign(b"data")).unwrap(), "test-1");
        assert!(SecretKey::from_seed("bad id", &[1; 32]).is_err());
        assert!(SecretKey::from_file("release x y").is_err());
    }

    #[test]
    fn refuses_repositories_synced_and_project_folders() {
        let d = tempfile::tempdir().unwrap();
        let k = SecretKey::from_seed("t", &[3; 32]).unwrap();
        for m in [".git", ".stfolder", ".norse-no-secrets", "Cargo.toml"] {
            let root = d.path().join(format!("case{}", m.replace('.', "_")));
            std::fs::create_dir_all(root.join("deep/er")).unwrap();
            if m.starts_with(".git") || m.starts_with(".st") {
                std::fs::create_dir(root.join(m)).unwrap();
            } else {
                std::fs::write(root.join(m), "").unwrap();
            }
            let p = root.join("deep/er/new-folder/release.key");
            let e = write_key_file(&p, &k).unwrap_err();
            assert!(e.contains(m), "{e}");
            assert!(!p.exists());
        }
        // A plain folder (a separate disk, ~/.config) is fine; the file is 0600, the new folder 0700, and it is never overwritten.
        let p = d.path().join("plain/norse-release/release.key");
        write_key_file(&p, &k).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(p.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
        assert!(
            write_key_file(&p, &k)
                .unwrap_err()
                .contains("never overwrites")
        );
        assert_eq!(read_key_file(&p).unwrap().public(), k.public());
    }
}
