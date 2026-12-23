//! `/system`: the configuration files that `definitions/` lists.

use crate::definitions::{Comments, Definitions, File as Definition, Format, Package};
use crate::state::{self, State};
use crate::text::File;
use crate::{path, switch_words, Folder, Kind, Listing, Result, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const ROOT: &str = "/system";
/// changes to a program with drop-ins are in a file of their own; the last
/// one counts
const DROPIN: &str = "zz-registry.conf";

pub struct Files<'a> {
    pub root: &'a Path,
    pub definitions: &'a Definitions,
}

enum Read {
    Text(String),
    Missing,
    Locked,
}

fn read(p: &Path) -> Result<Read> {
    match std::fs::read(p) {
        Ok(t) => Ok(Read::Text(String::from_utf8(t).map_err(|_| format!("{} is not text", p.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Read::Missing),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Ok(Read::Locked),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// Where a path leads.
pub struct Place<'a> {
    pub file: &'a Definition,
    /// the path of the file's folder
    here: String,
    /// what comes after it
    rest: Vec<String>,
}

impl Place<'_> {
    fn key(&self) -> Result<(Vec<String>, String, usize)> {
        let (key, section) = self.rest.split_last().ok_or("That is a folder")?;
        let (key, nth) = path::number(key)?;
        Ok((section.iter().map(|s| path::unescape(s)).collect(), key, nth))
    }
}

/// `Key=` in a file, seen from all of them.
#[derive(Default)]
struct Seen {
    value: Option<String>,
    /// without the changes made here
    default: Option<String>,
    example: Option<String>,
    doc: String,
}

type Order = Vec<(Vec<String>, String, usize)>;

impl<'a> Files<'a> {
    fn at(&self, p: &str) -> PathBuf {
        self.root.join(p.trim_start_matches('/'))
    }

    /// Is it on this system?
    fn there(&self, f: &Definition) -> bool {
        self.at(&f.path).exists()
    }

    fn packages(&self) -> impl Iterator<Item = &'a Package> + '_ {
        self.definitions.packages.iter().filter(|p| p.files.iter().any(|f| self.there(f)))
    }

    pub fn place(&self, parts: &[String]) -> Result<Place<'a>> {
        let none = || format!("There is no {ROOT}/{}", parts.join("/"));
        let p = self.definitions.packages.iter().find(|p| parts.first().is_some_and(|n| path::unescape(n) == p.name)).ok_or_else(none)?;
        let mut here = path::child(ROOT, &p.name);
        let (file, used) = match p.files.iter().find(|f| f.name.is_empty()) {
            Some(f) => (f, 1),
            None => {
                let f = p.files.iter().find(|f| parts.get(1).is_some_and(|n| path::unescape(n) == f.name)).ok_or_else(none)?;
                here = path::child(&here, &f.name);
                (f, 2)
            }
        };
        if !self.there(file) {
            return Err(none());
        }
        Ok(Place { file, here, rest: parts[used..].to_vec() })
    }

    /// The file itself, then what adds to it; true: the one with the changes.
    fn layers(&self, f: &Definition) -> Vec<(PathBuf, bool)> {
        // by name, whatever the folder; a later folder replaces a file
        let mut more: BTreeMap<String, PathBuf> = BTreeMap::new();
        for d in &f.dropins {
            for e in std::fs::read_dir(self.at(d)).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".conf") && !name.starts_with('.') {
                    more.insert(name, e.path());
                }
            }
        }
        let changes = f.dropins.last().map(|d| self.at(d).join(DROPIN));
        std::iter::once(self.at(&f.path)).chain(more.into_values()).map(|p| (p.clone(), Some(&p) == changes.as_ref())).collect()
    }

    /// The file that changes go to.
    fn target(&self, f: &Definition) -> PathBuf {
        f.dropins.last().map_or_else(|| self.at(&f.path), |d| self.at(d).join(DROPIN))
    }

    fn has_folders(&self, parts: &[String], state: &State) -> bool {
        self.list(parts, state).is_ok_and(|l| !l.folders.is_empty())
    }

    pub fn list(&self, parts: &[String], state: &State) -> Result<Listing> {
        if parts.is_empty() {
            let folders = self.packages().map(|p| Folder { name: p.name.clone(), path: path::child(ROOT, &p.name), description: p.description.clone(), folders: !p.files[0].name.is_empty() || self.has_folders(&[path::escape(&p.name)], state) }).collect();
            return Ok(Listing { name: "System".into(), path: ROOT.into(), description: "Configuration files of the system. Changes are kept when the computer restarts.".into(), admin: true, folders, ..Listing::default() });
        }
        if let Some(p) = self.packages().find(|p| parts.len() == 1 && path::unescape(&parts[0]) == p.name && p.files.iter().all(|f| !f.name.is_empty())) {
            let here = path::child(ROOT, &p.name);
            let folders = p.files.iter().filter(|f| self.there(f)).map(|f| Folder { name: f.name.clone(), path: path::child(&here, &f.name), description: f.description.clone(), folders: self.has_folders(&[parts[0].clone(), path::escape(&f.name)], state) }).collect();
            return Ok(Listing { name: p.name.clone(), path: here, description: p.description.clone(), admin: true, folders, ..Listing::default() });
        }
        let place = self.place(parts)?;
        let f = place.file;
        let mut l = Listing {
            path: format!("{ROOT}/{}", parts.join("/")),
            name: path::unescape(parts.last().expect("not empty")),
            description: if place.rest.is_empty() { f.description.clone() } else { String::new() },
            source: f.path.clone(),
            documentation: f.documentation.clone(),
            effect: f.effect.clone(),
            readonly: f.readonly.clone(),
            admin: true,
            extensible: f.readonly.is_empty(),
            ..Listing::default()
        };
        let section: Vec<String> = place.rest.iter().map(|s| path::unescape(s)).collect();
        let (mut seen, mut order): (BTreeMap<(Vec<String>, String, usize), Seen>, Order) = Default::default();
        let mut sections: Vec<(Vec<String>, String)> = Vec::new();
        for (file, ours) in self.layers(f) {
            let text = match read(&file)? {
                Read::Text(t) => t,
                Read::Missing => continue,
                Read::Locked => {
                    l.locked = true;
                    return Ok(l);
                }
            };
            if f.format == Format::Lines {
                for (i, line) in text.lines().filter(|x| !x.trim().is_empty() && !x.trim().starts_with('#')).enumerate() {
                    l.values.push(Value { name: (i + 1).to_string(), path: path::child(&l.path, &(i + 1).to_string()), value: Some(line.trim().into()), ..Value::default() });
                }
                l.extensible = false;
                return Ok(l);
            }
            let doc = File::parse(&text, f.format.style());
            for s in &doc.sections {
                if !s.path.is_empty() && !sections.iter().any(|x| x.0 == s.path) {
                    sections.push((s.path.clone(), s.doc.clone()));
                }
            }
            for e in &doc.entries {
                let id = (e.section.clone(), e.key.clone(), e.nth);
                // of several comments the first is the default
                if e.commented && (e.nth > 1 || seen.get(&id).is_some_and(|s| s.default.is_some() || s.example.is_some())) {
                    continue;
                }
                let s = seen.entry(id.clone()).or_insert_with(|| {
                    order.push(id);
                    Seen::default()
                });
                if !e.doc.is_empty() && !ours && (s.doc.is_empty() || e.commented) {
                    s.doc.clone_from(&e.doc);
                }
                if !e.commented {
                    s.value = Some(e.value.clone());
                }
                match (e.commented && f.comments == Comments::Examples, ours) {
                    (true, _) => s.example = Some(e.value.clone()).filter(|v| !v.is_empty()),
                    (false, false) => s.default = Some(e.value.clone()),
                    (false, true) => {}
                }
            }
        }
        // known, but not in the file
        for k in f.keys.keys() {
            let mut p: Vec<String> = k.split('/').map(String::from).collect();
            let key = p.pop().expect("a name");
            let id = (p, key, 1);
            if !seen.contains_key(&id) {
                if !id.0.is_empty() && !sections.iter().any(|s| s.0 == id.0) {
                    sections.push((id.0.clone(), String::new()));
                }
                seen.insert(id.clone(), Seen::default());
                order.push(id);
            }
        }
        if !section.is_empty() && !sections.iter().any(|s| s.0 == section) {
            return Err(format!("There is no {}", l.path));
        }
        if let Some((_, doc)) = sections.iter().find(|s| s.0 == section) {
            l.description.clone_from(doc);
        }
        for (p, doc) in sections.iter().filter(|s| s.0.len() == section.len() + 1 && s.0.starts_with(&section)) {
            let name = p.last().expect("not empty");
            l.folders.push(Folder { name: name.clone(), path: path::child(&l.path, name), description: doc.clone(), folders: sections.iter().any(|s| s.0.len() > p.len() && s.0.starts_with(p)) });
        }
        for id in order.iter().filter(|id| id.0 == section) {
            let s = &seen[id];
            let mut v = Value { name: if id.2 > 1 { format!("{} ({})", id.1, id.2) } else { id.1.clone() }, path: path::numbered(&l.path, &id.1, id.2), description: s.doc.clone(), default: s.default.clone(), example: s.example.clone(), writable: f.readonly.is_empty() && (id.2 == 1 || f.dropins.is_empty()), ..Value::default() };
            // the file has the changed value: what was there is noted
            if let Some(c) = state.changes.get(&v.path) {
                v.changed = true;
                if f.dropins.is_empty() {
                    v.default = match &c.original {
                        Some(raw) => {
                            let doc = File::parse(&raw.concat(), f.format.style());
                            doc.entries.first().map(|e| e.value.clone())
                        }
                        None => self.shown_default(f, id),
                    };
                }
            }
            let k = f.keys.get(&id.0.iter().chain([&id.1]).cloned().collect::<Vec<_>>().join("/"));
            if let Some(k) = k {
                let file_says = v.default.take();
                k.describe(&mut v);
                v.default = file_says.filter(|d| !d.is_empty()).or(v.default);
            }
            v.value = s.value.clone().or_else(|| v.default.clone());
            // a guess: only to suggest
            if let (true, Some([on, off])) = (v.choices.is_empty(), v.default.as_deref().or(v.value.as_deref()).or(v.example.as_deref()).and_then(switch_words)) {
                if v.kind == Kind::Text {
                    v.kind = Kind::Bool;
                }
                v.choices = vec![on, off];
            }
            l.values.push(v);
        }
        if f.format == Format::Words && !section.is_empty() || f.format == Format::Colon {
            l.extensible = false;
        }
        Ok(l)
    }

    /// The default that a comment in the file shows.
    fn shown_default(&self, f: &Definition, id: &(Vec<String>, String, usize)) -> Option<String> {
        if f.comments == Comments::Examples {
            return None;
        }
        let Ok(Read::Text(t)) = read(&self.at(&f.path)) else { return None };
        File::parse(&t, f.format.style()).entries.into_iter().find(|e| e.commented && e.section == id.0 && e.key == id.1).map(|e| e.value).filter(|_| id.2 == 1)
    }

    pub fn get(&self, parts: &[String], state: &State) -> Result<Value> {
        let (last, folder) = parts.split_last().ok_or("That is a folder")?;
        let l = self.list(folder, state)?;
        if l.locked {
            return Err(format!("Only an administrator may read {}", l.source));
        }
        let p = format!("{}/{last}", l.path);
        l.values.into_iter().find(|v| v.path == p).ok_or_else(|| format!("There is no {p}"))
    }

    /// Is this change possible? (of one that is there: does it fit?)
    pub fn check(&self, parts: &[String], value: &str, state: &State) -> Result<()> {
        let place = self.place(parts)?;
        if !place.file.readonly.is_empty() {
            return Err(place.file.readonly.clone());
        }
        if place.file.format == Format::Lines {
            return Err(format!("{} can only be read here", place.file.path));
        }
        if let Ok(v) = self.get(parts, state) {
            crate::fits(&v, value)?;
        }
        let (section, key, nth) = place.key()?;
        if nth > 1 && !place.file.dropins.is_empty() {
            return Err(format!("Only the first {key} can be changed here"));
        }
        if self.list(parts, state).is_ok_and(|l| !l.locked) {
            return Err(format!("{ROOT}/{} is a folder", parts.join("/")));
        }
        self.load(place.file)?.set(&section, &key, nth, value)
    }

    fn load(&self, f: &Definition) -> Result<File> {
        let p = self.target(f);
        match read(&p)? {
            Read::Text(t) => Ok(File::parse(&t, f.format.style())),
            Read::Missing => Ok(File::parse("", f.format.style())),
            Read::Locked => Err(format!("Only an administrator may read {}", p.display())),
        }
    }

    /// Sets it; true: the file changed.
    pub fn set(&self, parts: &[String], value: &str, state: &mut State) -> Result<bool> {
        let place = self.place(parts)?;
        let (section, key, nth) = place.key()?;
        let mut file = self.load(place.file)?;
        let p = path::numbered(&section.iter().fold(place.here.clone(), |p, s| path::child(&p, s)), &key, nth);
        if file.get(&section, &key, nth) == Some(value) {
            // somebody else set it the same: from now on it is kept
            state.changes.entry(p).or_insert_with(|| state::Change { value: value.into(), original: file.raw(&section, &key, nth) }).value = value.into();
            return Ok(false);
        }
        let now = file.raw(&section, &key, nth);
        // (after a restart the file has the original again)
        let ours = state.changes.get(&p).is_some_and(|c| file.get(&section, &key, nth) == Some(&c.value));
        file.set(&section, &key, nth, value)?;
        state::write(&self.target(place.file), &file.text())?;
        let c = state.changes.entry(p).or_default();
        if !ours {
            c.original = now;
        }
        c.value = value.into();
        Ok(true)
    }

    pub fn reset(&self, parts: &[String], state: &mut State) -> Result<bool> {
        let p = format!("{ROOT}/{}", parts.join("/"));
        let Some(change) = state.changes.get(&p).cloned() else { return Ok(false) };
        let place = match self.place(parts) {
            Ok(p) => p,
            // the program is gone
            Err(_) => {
                state.changes.remove(&p);
                return Ok(false);
            }
        };
        let (section, key, nth) = place.key()?;
        // the numbers of those after it would no longer be right
        let next = path::numbered(p.split('#').next().expect("a path").rsplit_once('/').expect("a path").0, &key, nth + 1);
        if change.original.is_none() && state.changes.contains_key(&next) {
            return Err(format!("Reset {next} first"));
        }
        let mut file = self.load(place.file)?;
        file.restore(&section, &key, nth, change.original);
        let target = self.target(place.file);
        if !place.file.dropins.is_empty() && file.entries.is_empty() {
            match std::fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", target.display())),
                _ => {}
            }
        } else {
            state::write(&target, &file.text())?;
        }
        state.changes.remove(&p);
        Ok(true)
    }
}
