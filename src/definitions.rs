//! What is known about the configuration files of the system: a TOML file for
//! each package in /usr/share/splashos/registry. The format is in
//! `definitions/README.md`.
//!
//! A definition says where a file is and how it is written. The settings in
//! it are read from the file itself, with the comments above them; `keys`
//! only adds what the file does not say.

use crate::text::Style;
use crate::{Kind, Result, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const FOLDER: &str = "usr/share/splashos/registry";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Ini,
    Words,
    Colon,
    /// one entry a line, without names: only shown
    Lines,
}

impl Format {
    pub fn style(self) -> Style {
        match self {
            Format::Ini => Style::Ini,
            Format::Words | Format::Lines => Style::Words,
            Format::Colon => Style::Colon,
        }
    }
}

/// `#Name = Blue`: is it Blue without a change, or could it be?
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Comments {
    #[default]
    Examples,
    Defaults,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Key {
    pub description: String,
    pub kind: Option<Kind>,
    pub default: Option<String>,
    pub choices: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Key {
    pub fn describe(&self, v: &mut Value) {
        if !self.description.is_empty() {
            v.description.clone_from(&self.description);
        }
        if self.default.is_some() {
            v.default.clone_from(&self.default);
        }
        if let Some(k) = self.kind {
            v.kind = k;
            v.strict = matches!(k, Kind::Bool | Kind::Choice);
        }
        if !self.choices.is_empty() {
            v.choices.clone_from(&self.choices);
        }
        (v.min, v.max) = (self.min, self.max);
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    /// its folder in the package's; none: the settings are in that itself
    #[serde(default)]
    pub name: String,
    pub path: String,
    pub format: Format,
    /// what settings in comments are
    #[serde(default)]
    pub comments: Comments,
    #[serde(default)]
    pub description: String,
    /// folders with files that add to it, the last one is for changes
    #[serde(default)]
    pub dropins: Vec<String>,
    /// makes the program read it again
    #[serde(default)]
    pub reload: Vec<String>,
    /// the program has started before the changes are made again at boot
    #[serde(default)]
    pub early: bool,
    /// when a change counts, if `reload` is not enough
    #[serde(default)]
    pub effect: String,
    #[serde(default)]
    pub documentation: String,
    /// why it is only shown
    #[serde(default)]
    pub readonly: String,
    /// "section/key", or "key"
    #[serde(default)]
    pub keys: BTreeMap<String, Key>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "file")]
    pub files: Vec<File>,
}

#[derive(Default)]
pub struct Definitions {
    pub packages: Vec<Package>,
    /// of kernel.toml, by the kernel's name (vm.swappiness)
    pub kernel: BTreeMap<String, Key>,
}

impl Definitions {
    pub fn load(folder: &Path) -> Definitions {
        let mut d = Definitions::default();
        let Ok(files) = std::fs::read_dir(folder) else { return d };
        for path in files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            // a wrong one does not take the others away
            if let Err(e) = d.add(&path) {
                eprintln!("registry: {}: {e}", path.display());
            }
        }
        d.packages.sort_by_key(|p| p.name.to_lowercase());
        d
    }

    pub fn add(&mut self, path: &Path) -> Result<()> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        if path.file_name().is_some_and(|n| n == "kernel.toml") {
            self.kernel = toml::from_str(&text).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let p: Package = toml::from_str(&text).map_err(|e| e.to_string())?;
        if p.files.len() > 1 && p.files.iter().any(|f| f.name.is_empty()) {
            return Err("with more than one file each needs a name".into());
        }
        if p.files.iter().any(|f| std::iter::once(&f.path).chain(&f.dropins).any(|p| !p.starts_with('/') || p.contains(".."))) {
            return Err("paths start with /".into());
        }
        self.packages.push(p);
        Ok(())
    }
}
