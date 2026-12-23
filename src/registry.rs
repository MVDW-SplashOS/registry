//! All of it together: what the command line and Settings use.

use crate::definitions::{Definitions, FOLDER};
use crate::desktop::{self, Desktop};
use crate::files::{self, Files};
use crate::kernel::{self, Kernel};
use crate::state::{Change, State};
use crate::{path, Folder, Listing, Result, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// More would not be read.
const FOUND: usize = 200;

pub struct Registry {
    root: PathBuf,
    definitions: Definitions,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    System,
    Kernel,
    Desktop,
}

fn part(p: &str) -> Result<(Part, Vec<String>)> {
    let mut parts = path::parts(p)?;
    let which = match parts.first().map(String::as_str) {
        Some("system") => Part::System,
        Some("kernel") => Part::Kernel,
        Some("desktop") => Part::Desktop,
        _ => return Err(format!("There is no {p}: paths start with {}, {} or {}", files::ROOT, kernel::ROOT, desktop::ROOT)),
    };
    parts.remove(0);
    Ok((which, parts))
}

/// Does a change of `p` need root?
pub fn needs_root(p: &str) -> Result<bool> {
    Ok(part(p)?.0 != Part::Desktop)
}

/// The same path, written in one way.
fn plain(p: &str) -> Result<String> {
    Ok(format!("/{}", path::parts(p)?.join("/")))
}

impl Registry {
    pub fn new(root: &Path) -> Registry {
        Registry { root: root.into(), definitions: Definitions::load(&root.join(FOLDER)) }
    }

    pub fn with(root: &Path, definitions: Definitions) -> Registry {
        Registry { root: root.into(), definitions }
    }

    fn real(&self) -> bool {
        self.root == Path::new("/")
    }

    fn files(&self) -> Files<'_> {
        Files { root: &self.root, definitions: &self.definitions }
    }

    fn kernel(&self) -> Kernel<'_> {
        Kernel { root: &self.root, definitions: &self.definitions }
    }

    fn mark(&self, v: &mut Value, state: &State) {
        if let Some(c) = state.changes.get(&v.path) {
            v.changed = true;
            v.default = c.original.as_ref().map(|o| o.concat());
        }
    }

    pub fn list(&self, p: &str) -> Result<Listing> {
        if path::parts(p)?.is_empty() {
            let folders = [(files::ROOT, "Configuration files of the system"), (kernel::ROOT, "Parameters of the running kernel"), (desktop::ROOT, "Your own settings of the desktop and its apps")];
            return Ok(Listing { name: "Registry".into(), path: "/".into(), folders: folders.map(|(p, d)| Folder { name: p[1..].into(), path: p.into(), description: d.into(), folders: true }).into(), ..Listing::default() });
        }
        let (which, parts) = part(p)?;
        match which {
            Part::System => self.files().list(&parts, &State::read(&self.root)?),
            Part::Kernel => {
                let mut l = self.kernel().list(&parts)?;
                let state = State::read(&self.root)?;
                l.values.iter_mut().for_each(|v| self.mark(v, &state));
                Ok(l)
            }
            Part::Desktop => Desktop::new().list(&parts),
        }
    }

    pub fn get(&self, p: &str) -> Result<Value> {
        let (which, parts) = part(p)?;
        match which {
            Part::System => self.files().get(&parts, &State::read(&self.root)?),
            Part::Kernel => {
                let mut v = self.kernel().get(&parts)?;
                self.mark(&mut v, &State::read(&self.root)?);
                Ok(v)
            }
            Part::Desktop => Desktop::new().get(&parts),
        }
    }

    /// All of them or, when one is not possible, none.
    pub fn set(&self, pairs: &[(String, String)]) -> Result<()> {
        let mut todo = Vec::new();
        for (p, value) in pairs {
            let (which, parts) = part(p)?;
            if which == Part::Desktop {
                Desktop::new().parse(&parts, value)?;
            }
            todo.push((which, parts, value));
        }
        for (_, parts, value) in todo.iter().filter(|t| t.0 == Part::Desktop) {
            Desktop::new().set(parts, value)?;
        }
        if todo.iter().all(|t| t.0 == Part::Desktop) {
            return Ok(());
        }
        let mut state = State::open(&self.root)?;
        for (which, parts, value) in &todo {
            match which {
                Part::System => self.files().check(parts, value, &state)?,
                Part::Kernel => {
                    let v = self.kernel().get(parts)?;
                    if !v.writable {
                        return Err(format!("{} cannot be changed", v.path));
                    }
                    if value.contains(['\n', '\0']) {
                        return Err("A setting is one line".into());
                    }
                    crate::fits(&v, value)?;
                }
                Part::Desktop => {}
            }
        }
        let mut reload = Vec::new();
        let mut go = || -> Result<()> {
            for (which, parts, value) in &todo {
                match which {
                    Part::System => {
                        if self.files().set(parts, value, &mut state)? {
                            self.reloads(parts, &mut reload);
                        }
                    }
                    Part::Kernel => {
                        let v = self.kernel().get(parts)?;
                        self.kernel().write(parts, value)?;
                        let ours = state.changes.get(&v.path).is_some_and(|c| Some(&c.value) == v.value.as_ref());
                        let c = state.changes.entry(v.path).or_default();
                        if !ours {
                            c.original = v.value.map(|v| vec![v]);
                        }
                        c.value = value.to_string();
                    }
                    Part::Desktop => {}
                }
            }
            Ok(())
        };
        let done = go();
        // also what was done before one failed
        state.save()?;
        self.reload(&reload, false);
        done
    }

    pub fn reset(&self, paths: &[String]) -> Result<()> {
        let mut reload = Vec::new();
        let mut state = None;
        // the last of a repeated setting first
        let mut paths: Vec<String> = paths.iter().map(|p| plain(p)).collect::<Result<_>>()?;
        paths.sort_by(|a, b| b.cmp(a));
        let mut done = Ok(());
        for p in &paths {
            let (which, parts) = part(p)?;
            if which == Part::Desktop {
                Desktop::new().reset(&parts)?;
                continue;
            }
            if state.is_none() {
                state = Some(State::open(&self.root)?);
            }
            let state = state.as_mut().expect("just opened");
            let one = if which == Part::System {
                self.files().reset(&parts, state).map(|changed| {
                    if changed {
                        self.reloads(&parts, &mut reload);
                    }
                })
            } else if let Some(Change { original: Some(o), .. }) = state.changes.get(p) {
                self.kernel().write(&parts, &o.concat()).map(|_| {
                    state.changes.remove(p);
                })
            } else {
                state.changes.remove(p);
                Ok(())
            };
            done = done.and(one);
        }
        if let Some(s) = state {
            s.save()?;
        }
        self.reload(&reload, false);
        done
    }

    /// What was changed: of the system and, for the desktop, by this user.
    pub fn changes(&self) -> Result<Vec<Value>> {
        let state = State::read(&self.root)?;
        let mut out: Vec<Value> = state.changes.iter().map(|(p, c)| Value { name: path::unescape(p.rsplit('/').next().unwrap_or(p)), path: p.clone(), value: Some(c.value.clone()), default: self.get(p).ok().and_then(|v| v.default), changed: true, writable: true, ..Value::default() }).collect();
        // SAFETY: geteuid has no preconditions and cannot fail
        if unsafe { libc::geteuid() } != 0 {
            self.walk(desktop::ROOT, &mut |l| {
                out.extend(l.values.iter().filter(|v| v.changed).cloned());
                true
            });
        }
        Ok(out)
    }

    /// `f` for every folder; false: enough.
    fn walk(&self, from: &str, f: &mut dyn FnMut(&Listing) -> bool) -> bool {
        // one that cannot be read does not end it
        let Ok(l) = self.list(from) else { return true };
        f(&l) && l.folders.iter().all(|x| self.walk(&x.path, f))
    }

    /// Folders and settings with every word of `text` in the name, the value
    /// or the description; those with it in the name first. True: there are
    /// more.
    pub fn search(&self, text: &str) -> (Vec<Folder>, Vec<Value>, bool) {
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
        let (mut folders, mut values): (Vec<(u8, Folder)>, Vec<(u8, Value)>) = Default::default();
        if words.is_empty() {
            return (Vec::new(), Vec::new(), false);
        }
        // 0: the name begins with it, 1: it is in the name, 2: in the rest
        let rank = |name: &str, rest: &[&str]| -> Option<u8> {
            let name = name.to_lowercase();
            if name.starts_with(&words.join(" ")) {
                return Some(0);
            }
            if words.iter().all(|w| name.contains(w)) {
                return Some(1);
            }
            let rest: Vec<String> = rest.iter().map(|r| r.to_lowercase()).collect();
            words.iter().all(|w| name.contains(w) || rest.iter().any(|r| r.contains(w))).then_some(2)
        };
        self.walk("/", &mut |l| {
            folders.extend(l.folders.iter().filter_map(|f| Some((rank(&f.name, &[])?, f.clone()))));
            values.extend(l.values.iter().filter_map(|v| Some((rank(&v.name, &[&v.path, v.value.as_deref().unwrap_or(""), &v.description])?, v.clone()))));
            true
        });
        folders.sort_by_key(|f| f.0);
        values.sort_by_key(|v| v.0);
        let more = values.len() > FOUND || folders.len() > FOUND;
        (folders.into_iter().take(FOUND).map(|f| f.1).collect(), values.into_iter().take(FOUND).map(|v| v.1).collect(), more)
    }

    /// Makes the changes again, at boot. Err: those that failed.
    pub fn apply(&self) -> std::result::Result<(), Vec<String>> {
        let off = std::fs::read_to_string(self.root.join("proc/cmdline")).is_ok_and(|c| c.split_whitespace().any(|w| w == "splashos.registry=off"));
        if off {
            eprintln!("registry: splashos.registry=off: nothing is changed");
            return Ok(());
        }
        let mut state = State::open(&self.root).map_err(|e| vec![e])?;
        let (mut failed, mut reload) = (Vec::new(), Vec::new());
        let changes: Vec<(String, String)> = state.changes.iter().map(|(p, c)| (p.clone(), c.value.clone())).collect();
        for (p, value) in &changes {
            let one = part(p).and_then(|(which, parts)| match which {
                Part::System => {
                    // a newer image may have other rules
                    self.files().check(&parts, value, &state)?;
                    if self.files().set(&parts, value, &mut state)? && self.files().place(&parts)?.file.early {
                        self.reloads(&parts, &mut reload);
                    }
                    Ok(())
                }
                Part::Kernel => {
                    let now = self.kernel().get(&parts)?;
                    if now.value.as_ref() != Some(value) {
                        self.kernel().write(&parts, value)?;
                        state.changes.get_mut(p).expect("it is one of them").original = now.value.map(|v| vec![v]);
                    }
                    Ok(())
                }
                Part::Desktop => Ok(()),
            });
            if let Err(e) = one {
                failed.push(format!("{p}: {e}"));
            }
        }
        if let Err(e) = state.save() {
            failed.push(e);
        }
        self.reload(&reload, true);
        if failed.is_empty() { Ok(()) } else { Err(failed) }
    }

    fn reloads(&self, parts: &[String], out: &mut Vec<Vec<String>>) {
        if let Ok(place) = self.files().place(parts) {
            let r = &place.file.reload;
            if !r.is_empty() && !out.contains(r) {
                out.push(r.clone());
            }
        }
    }

    /// The setting is saved: a program that does not want to read it again
    /// is no reason to fail.
    fn reload(&self, commands: &[Vec<String>], boot: bool) {
        for c in commands.iter().filter(|_| self.real()) {
            let mut run = Command::new(&c[0]);
            // at boot systemd waits for this program
            if boot && c[0] == "systemctl" {
                run.arg("--no-block");
            }
            match run.args(&c[1..]).stdin(std::process::Stdio::null()).output() {
                Ok(o) if o.status.success() => {}
                Ok(o) => eprintln!("registry: saved, but {} failed: {}", c.join(" "), String::from_utf8_lossy(&o.stderr).trim()),
                Err(e) => eprintln!("registry: saved, but {} failed: {e}", c.join(" ")),
            }
        }
    }
}
