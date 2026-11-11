//! Whether the scripts of a document may run. The question is "do I want this file's code on my
//! machine", and the file is never the one asked: trust is held here, for this session, or in a
//! list of folders in the user's own settings. Nothing is written into a document.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct Trust {
    /// Run everything (the server was started with `--allow-scripts`).
    pub allow_all: bool,
    session: HashSet<String>,
    /// Files allowed for this session (the parts an allowed assembly places).
    paths: HashSet<PathBuf>,
    folders: Vec<PathBuf>,
    store: Option<PathBuf>,
}

/// Where the user's list of trusted folders is kept: `SF_TRUST_FILE`, or in the settings
/// folder (`norseparacad`).
pub fn default_store() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SF_TRUST_FILE") {
        return Some(PathBuf::from(p));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(store_in(&base))
}

/// The list's file under `base`.
pub fn store_in(base: &Path) -> PathBuf {
    sf_core::names::config_file_in(base, "trusted-folders.json")
}

fn folded(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

impl Trust {
    /// With the folders found in this file (none if it is missing or unreadable).
    pub fn load(store: Option<PathBuf>) -> Trust {
        let folders = store
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_array().cloned())
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(PathBuf::from)
                    .collect()
            })
            .unwrap_or_default();
        Trust {
            allow_all: false,
            session: HashSet::new(),
            paths: HashSet::new(),
            folders,
            store,
        }
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// May the scripts of this document run? Not if it arrived from a file, until it is
    /// allowed (for the session, or by its folder), or everything is.
    pub fn allows(&self, doc: &str, path: Option<&Path>, from_disk: bool) -> bool {
        if self.allow_all || !from_disk || (!doc.is_empty() && self.session.contains(doc)) {
            return true;
        }
        if path.is_some_and(|p| self.paths.contains(&folded(p))) {
            return true;
        }
        path.and_then(Path::parent)
            .is_some_and(|dir| self.folder_trusted(dir))
    }

    /// Trust one file for the session.
    pub fn allow_path(&mut self, path: &Path) {
        self.paths.insert(folded(path));
    }

    /// Something that changes whenever what this allows may have changed.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.allow_all.hash(&mut h);
        let mut docs: Vec<&String> = self.session.iter().collect();
        docs.sort();
        docs.hash(&mut h);
        let mut paths: Vec<&PathBuf> = self.paths.iter().collect();
        paths.sort();
        paths.hash(&mut h);
        self.folders.hash(&mut h);
        h.finish()
    }

    pub fn folder_trusted(&self, dir: &Path) -> bool {
        let dir = folded(dir);
        self.folders.iter().any(|f| dir.starts_with(folded(f)))
    }

    /// Trust this document for the session.
    pub fn allow_document(&mut self, doc: &str) {
        self.session.insert(doc.to_owned());
    }

    /// Trust everything in a folder from now on, and keep that in the user's settings.
    pub fn allow_folder(&mut self, dir: &Path) -> Result<(), String> {
        let dir = folded(dir);
        if !self.folders.contains(&dir) {
            self.folders.push(dir);
        }
        let Some(store) = &self.store else {
            return Err("there is nowhere to keep the list of trusted folders".to_owned());
        };
        if let Some(parent) = store.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let list: Vec<Value> = self
            .folders
            .iter()
            .map(|f| Value::String(f.display().to_string()))
            .collect();
        std::fs::write(
            store,
            serde_json::to_string_pretty(&list).unwrap_or_default(),
        )
        .map_err(|e| format!("could not write {}: {e}", store.display()))
    }

    /// Take the trust a document had away (it is closed, or the user changed their mind).
    pub fn forget_document(&mut self, doc: &str) {
        self.session.remove(doc);
    }
}
