//! What was changed, kept in /var/lib/splashos/registry/changes.json.
//!
//! /etc is the image's again after every start of SplashOS, so a change is
//! kept as what it is - this setting, that value - and made again early in
//! the boot. A newer image keeps its other settings that way.

use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const FILE: &str = "var/lib/splashos/registry/changes.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub value: String,
    /// the lines (or the value) it replaced; None: it was not there
    pub original: Option<Vec<String>>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    /// by path
    pub changes: BTreeMap<String, Change>,
    #[serde(skip)]
    file: PathBuf,
    #[serde(skip)]
    lock: Option<std::fs::File>,
}

impl State {
    /// To look at.
    pub fn read(root: &Path) -> Result<State> {
        let file = root.join(FILE);
        let mut s = match std::fs::read(&file) {
            Ok(t) => serde_json::from_slice(&t).map_err(|e| format!("{} is damaged: {e}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        s.file = file;
        Ok(s)
    }

    /// To change: one program at a time.
    pub fn open(root: &Path) -> Result<State> {
        let file = root.join(FILE);
        let say = |e: std::io::Error| format!("{}: {e}", file.display());
        std::fs::create_dir_all(file.parent().expect("in a folder")).map_err(say)?;
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(file.with_extension("lock")).map_err(say)?;
        lock.lock().map_err(say)?;
        let mut s = State::read(root).or_else(|e| {
            // not lost, but in the way of every change
            eprintln!("registry: {e}; starting again, the old one is changes.damaged");
            std::fs::rename(&file, file.with_extension("damaged")).map_err(say)?;
            State::read(root)
        })?;
        s.lock = Some(lock);
        Ok(s)
    }

    pub fn save(&self) -> Result<()> {
        debug_assert!(self.lock.is_some());
        let text = serde_json::to_string_pretty(self).expect("plain data");
        write(&self.file, &(text + "\n"))
    }
}

/// Whole or not at all, also when the power goes; owner and mode stay.
pub fn write(path: &Path, text: &str) -> Result<()> {
    // a link stays one
    let path = &path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let new = path.with_file_name(format!(".{}.registry", path.file_name().unwrap_or_default().to_string_lossy()));
    let old = std::fs::metadata(path).ok();
    let go = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().expect("in a folder"))?;
        let _ = std::fs::remove_file(&new);
        // nobody reads it before it has its mode
        let mut f = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&new)?;
        f.write_all(text.as_bytes())?;
        if let Some(m) = &old {
            let own = std::fs::metadata(&new)?;
            if (own.uid(), own.gid()) != (m.uid(), m.gid()) {
                std::os::unix::fs::chown(&new, Some(m.uid()), Some(m.gid()))?;
            }
        }
        f.set_permissions(old.map_or_else(|| std::os::unix::fs::PermissionsExt::from_mode(0o644), |m| m.permissions()))?;
        f.sync_all()?;
        std::fs::rename(&new, path)
    };
    go().map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("{}: {e}", path.display())
    })
}
