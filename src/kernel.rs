//! `/kernel`: the kernel's parameters, as files in /proc/sys.

use crate::definitions::Definitions;
use crate::{path, Folder, Kind, Listing, Result, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub const ROOT: &str = "/kernel";

pub struct Kernel<'a> {
    pub root: &'a Path,
    pub definitions: &'a Definitions,
}

impl Kernel<'_> {
    fn file(&self, parts: &[String]) -> Result<PathBuf> {
        let mut f = self.root.join("proc/sys");
        for p in parts {
            let p = path::unescape(p);
            if p.is_empty() || p == "." || p == ".." || p.contains('/') {
                return Err(format!("There is no {p} here"));
            }
            f.push(p);
        }
        Ok(f)
    }

    fn value(&self, parts: &[String], f: &Path) -> Value {
        let name = path::unescape(parts.last().map_or("", |p| p));
        let text = std::fs::read(f).ok().map(|t| String::from_utf8_lossy(&t).trim_end().to_string());
        let mode = std::fs::metadata(f).map_or(0, |m| m.permissions().mode());
        let one_line = text.as_ref().is_none_or(|t| !t.contains('\n'));
        let mut v = Value {
            path: format!("{ROOT}/{}", parts.join("/")),
            kind: if text.as_ref().is_some_and(|t| t.parse::<i128>().is_ok()) { Kind::Integer } else { Kind::Text },
            // some do something when they are written, and have no value
            writable: mode & 0o200 != 0 && one_line && mode & 0o444 != 0,
            value: text.map(|t| if one_line { t } else { t.trim().replace('\n', " · ") }),
            name,
            ..Value::default()
        };
        if let Some(k) = self.definitions.kernel.get(&parts.iter().map(|p| path::unescape(p)).collect::<Vec<_>>().join(".")) {
            k.describe(&mut v);
        }
        v
    }

    pub fn list(&self, parts: &[String]) -> Result<Listing> {
        let folder = self.file(parts)?;
        let here = if parts.is_empty() { ROOT.to_string() } else { format!("{ROOT}/{}", parts.join("/")) };
        let mut l = Listing { name: parts.last().map_or("Kernel".into(), |p| path::unescape(p)), path: here.clone(), source: format!("/{}", folder.strip_prefix(self.root).unwrap_or(&folder).display()), admin: true, documentation: "https://docs.kernel.org/admin-guide/sysctl/".into(), ..Listing::default() };
        if parts.is_empty() {
            l.description = "Parameters of the running kernel. A change counts at once.".into();
        }
        let entries = std::fs::read_dir(&folder).map_err(|e| format!("{here}: {e}"))?;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() {
                let folders = std::fs::read_dir(e.path()).is_ok_and(|d| d.flatten().any(|e| e.path().is_dir()));
                l.folders.push(Folder { path: path::child(&here, &name), name, folders, ..Folder::default() });
            } else {
                let mut p = parts.to_vec();
                p.push(path::escape(&name));
                l.values.push(self.value(&p, &e.path()));
            }
        }
        l.folders.sort_by(|a, b| a.name.cmp(&b.name));
        l.values.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(l)
    }

    pub fn get(&self, parts: &[String]) -> Result<Value> {
        let f = self.file(parts)?;
        if !f.is_file() {
            return Err(format!("The kernel has no {}", parts.join("/")));
        }
        Ok(self.value(parts, &f))
    }

    pub fn write(&self, parts: &[String], value: &str) -> Result<()> {
        let f = self.file(parts)?;
        // not std::fs::write: that would create it
        let mut file = std::fs::OpenOptions::new().write(true).open(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        std::io::Write::write_all(&mut file, format!("{value}\n").as_bytes()).map_err(|e| match e.raw_os_error() {
            Some(libc::EINVAL) | Some(libc::ERANGE) => format!("The kernel does not accept {value} for {}", parts.join("/")),
            _ => format!("{}: {e}", f.display()),
        })
    }
}
