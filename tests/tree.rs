//! The whole tree on a small system in a temporary folder.

use splash_registry::definitions::{Definitions, Format};
use splash_registry::registry::{needs_root, Registry};
use splash_registry::Kind;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PLAIN: &str = "# The top.\n\n[General]\n# Its name\n#Name = Example\n\n# Seconds\nTime=5\nList=a\nList=b\n";
const LOGIN: &str = "[Login]\n#Kill=yes\n#Delay=5\n";

impl Tmp {
    fn new(name: &str) -> Tmp {
        let t = Tmp(std::env::temp_dir().join(format!("splash-registry-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&t.0);
        t.boot();
        t.write(
            "usr/share/splashos/registry/a.toml",
            r#"
name = "app"
[[file]]
path = "/etc/app.conf"
format = "ini"
[file.keys."General/Time"]
description = "How long"
kind = "integer"
min = 1
max = 9
[file.keys."Other/New"]
kind = "choice"
choices = ["x", "y"]
default = "x"
"#,
        );
        t.write(
            "usr/share/splashos/registry/b.toml",
            r#"
name = "many"
[[file]]
name = "login"
path = "/etc/login.conf"
format = "ini"
comments = "defaults"
dropins = ["/usr/lib/login.conf.d", "/etc/login.conf.d"]
[[file]]
name = "fixed"
path = "/etc/fixed"
format = "lines"
readonly = "No"
[[file]]
name = "gone"
path = "/etc/gone"
format = "ini"
"#,
        );
        t.write("usr/share/splashos/registry/broken.toml", "name = ");
        t.write("usr/share/splashos/registry/kernel.toml", "[\"vm.swappiness\"]\ndescription = \"Swap\"\nkind = \"integer\"\nmin = 0\nmax = 200\n");
        t
    }

    /// As SplashOS after a start: /etc and /proc are new, /var is not.
    fn boot(&self) {
        let _ = std::fs::remove_dir_all(self.0.join("etc"));
        self.write("etc/app.conf", PLAIN);
        std::fs::set_permissions(self.0.join("etc/app.conf"), std::fs::Permissions::from_mode(0o640)).unwrap();
        self.write("etc/login.conf", LOGIN);
        self.write("usr/lib/login.conf.d/50-image.conf", "[Login]\nDelay=7\n");
        self.write("etc/fixed", "# c\none\ntwo\n");
        self.write("proc/sys/vm/swappiness", "60\n");
        self.write("proc/sys/vm/info", "a\nb\n");
        self.write("proc/cmdline", "quiet\n");
    }

    fn write(&self, p: &str, text: &str) {
        let p = self.0.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.0.join(p)).unwrap()
    }

    fn registry(&self) -> Registry {
        Registry::new(&self.0)
    }

    fn set(&self, p: &str, v: &str) -> Result<(), String> {
        self.registry().set(&[(p.into(), v.into())])
    }

    fn reset(&self, p: &str) -> Result<(), String> {
        self.registry().reset(&[p.into()])
    }

    fn value(&self, p: &str) -> Option<String> {
        self.registry().get(p).unwrap().value
    }
}

#[test]
fn looking() {
    let t = Tmp::new("looking");
    let r = t.registry();
    let names = |p: &str| r.list(p).unwrap().folders.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names("/"), ["system", "kernel", "desktop"]);
    assert_eq!(names("/system"), ["app", "many"]);
    assert_eq!(names("/system/many"), ["login", "fixed"], "what is not installed is not there");
    assert_eq!(names("/system/app"), ["General", "Other"]);
    let l = r.list("/system/app/General").unwrap();
    assert_eq!(l.values.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Name", "Time", "List", "List (2)"]);
    // an example is not the value
    assert_eq!((l.values[0].value.as_deref(), l.values[0].example.as_deref(), l.values[0].description.as_str()), (None, Some("Example"), "Its name"));
    assert_eq!((l.values[1].kind, l.values[1].max, l.values[1].description.as_str()), (Kind::Integer, Some(9.0), "How long"));
    assert_eq!(l.values[3].path, "/system/app/General/List#2");
    assert_eq!(t.value("/system/app/Other/New").as_deref(), Some("x"));
    // the image's own drop-in counts, and is what a reset goes back to
    let v = r.get("/system/many/login/Login/Delay").unwrap();
    assert_eq!((v.value.as_deref(), v.default.as_deref(), v.changed), (Some("7"), Some("7"), false));
    let v = r.get("/system/many/login/Login/Kill").unwrap();
    assert_eq!((v.kind, v.strict, v.value.as_deref()), (Kind::Bool, false, Some("yes")));
    assert_eq!(r.list("/system/many/fixed").unwrap().values.len(), 2);
    assert!(!r.get("/kernel/vm/info").unwrap().writable);
    for p in ["/system/nothing", "/system/app/None", "/kernel/../../etc", "/kernel/%2E%2E", "/kernel/..%2F..", "/other", "x"] {
        assert!(r.list(p).is_err(), "{p}");
    }
    let (_, found, _) = r.search("time");
    assert_eq!(found[0].path, "/system/app/General/Time");
    assert!(needs_root("/system/a").unwrap() && !needs_root("/desktop/a").unwrap());
}

#[test]
fn changing() {
    let t = Tmp::new("changing");
    t.set("/system/app/General/Time", "8").unwrap();
    t.set("/system/app/General/Name", "Mine").unwrap();
    t.set("/system/app/Other/New", "y").unwrap();
    t.set("/system/app/General/List#3", "c").unwrap();
    assert_eq!(t.read("etc/app.conf"), "# The top.\n\n[General]\n# Its name\n#Name = Example\nName = Mine\n\n# Seconds\nTime=8\nList=a\nList=b\nList=c\n\n[Other]\nNew = y\n");
    assert_eq!(std::fs::metadata(t.0.join("etc/app.conf")).unwrap().permissions().mode() & 0o777, 0o640);
    let v = t.registry().get("/system/app/General/Time").unwrap();
    assert_eq!((v.changed, v.default.as_deref()), (true, Some("5")));
    // twice: the default is still the first one
    t.set("/system/app/General/Time", "9").unwrap();
    assert_eq!(t.registry().get("/system/app/General/Time").unwrap().default.as_deref(), Some("5"));
    // not possible: nothing happens, not even the first half
    let before = t.read("etc/app.conf");
    for (p, v) in [("/system/app/General/Time", "10"), ("/system/app/General/Time", "x"), ("/system/app/Other/New", "z"), ("/system/app/General/Name", "a\nb"), ("/system/many/fixed/1", "x"), ("/kernel/vm/swappiness", "300"), ("/kernel/vm/info", "1"), ("/kernel/vm/none", "1"), ("/system/app/General", "")] {
        assert!(t.registry().set(&[("/system/app/General/List".into(), "changed".into()), (p.into(), v.into())]).is_err(), "{p} {v}");
        assert_eq!(t.read("etc/app.conf"), before);
    }
    t.registry().reset(&["/system/app/General/Time", "/system/app/General/Name", "/system/app/Other/New", "/system/app/General/List#3"].map(String::from)).unwrap();
    assert_eq!(t.read("etc/app.conf"), PLAIN);
    assert!(t.registry().changes().unwrap().iter().all(|c| c.path.starts_with("/desktop")));
}

#[test]
fn files_of_our_own() {
    let t = Tmp::new("dropins");
    t.set("/system/many/login/Login/Delay", "9").unwrap();
    assert_eq!(t.read("etc/login.conf"), LOGIN, "the program's own file stays as it is");
    assert_eq!(t.read("etc/login.conf.d/zz-registry.conf"), "[Login]\nDelay=9\n");
    let v = t.registry().get("/system/many/login/Login/Delay").unwrap();
    assert_eq!((v.value.as_deref(), v.default.as_deref(), v.changed), (Some("9"), Some("7"), true));
    t.reset("/system/many/login/Login/Delay").unwrap();
    assert!(!t.0.join("etc/login.conf.d/zz-registry.conf").exists());
    assert_eq!(t.value("/system/many/login/Login/Delay").as_deref(), Some("7"));
}

#[test]
fn after_a_restart() {
    let t = Tmp::new("restart");
    let all = [("/system/app/General/Time", "8"), ("/system/app/General/List#3", "c"), ("/system/app/General/List#4", "d"), ("/system/many/login/Login/Kill", "no"), ("/kernel/vm/swappiness", "10")];
    for (p, v) in all {
        t.set(p, v).unwrap();
    }
    t.boot();
    assert_eq!(t.value("/kernel/vm/swappiness").as_deref(), Some("60"));
    t.registry().apply().unwrap();
    for (p, v) in all {
        assert_eq!(t.value(p).as_deref(), Some(v));
    }
    // twice is the same as once
    let (file, state) = (t.read("etc/app.conf"), t.read("var/lib/splashos/registry/changes.json"));
    t.registry().apply().unwrap();
    assert_eq!((t.read("etc/app.conf"), t.read("var/lib/splashos/registry/changes.json")), (file, state));
    // a newer image has another original
    t.boot();
    t.write("etc/app.conf", &PLAIN.replace("Time=5", "Time=6"));
    t.registry().apply().unwrap();
    t.reset("/system/app/General/Time").unwrap();
    assert_eq!(t.value("/system/app/General/Time").as_deref(), Some("6"));
    assert!(t.reset("/system/app/General/List#3").is_err(), "the fourth would become the third");
    t.registry().reset(&["/system/app/General/List#3".into(), "/system/app/General/List#4".into()]).unwrap();
    t.reset("/kernel/vm/swappiness").unwrap();
    assert_eq!(t.value("/kernel/vm/swappiness").as_deref(), Some("60"));

    // one that is no longer possible does not stop the others
    t.set("/system/app/Other/New", "y").unwrap();
    t.boot();
    std::fs::remove_file(t.0.join("etc/app.conf")).unwrap();
    assert_eq!(t.registry().apply().unwrap_err().len(), 1);
    assert_eq!(t.value("/system/many/login/Login/Kill").as_deref(), Some("no"));
    // the way out
    t.boot();
    let _ = std::fs::remove_dir_all(t.0.join("etc/login.conf.d"));
    t.write("proc/cmdline", "quiet splashos.registry=off\n");
    t.registry().apply().unwrap();
    assert_eq!(t.value("/system/many/login/Login/Kill").as_deref(), Some("yes"));
}

#[test]
fn a_damaged_list_of_changes() {
    let t = Tmp::new("damaged");
    t.write("var/lib/splashos/registry/changes.json", "{");
    assert!(t.registry().list("/system").is_err());
    t.set("/system/app/General/Time", "8").unwrap();
    assert_eq!(t.read("var/lib/splashos/registry/changes.damaged"), "{");
    assert_eq!(t.value("/system/app/General/Time").as_deref(), Some("8"));
}

/// The definitions that SplashOS has.
#[test]
fn definitions() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("definitions");
    let mut d = Definitions::default();
    let mut names = Vec::new();
    for f in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
        d.add(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
    }
    for p in &d.packages {
        assert!(!p.description.is_empty() && p.name == p.name.to_lowercase(), "{}", p.name);
        for f in &p.files {
            names.push(f.path.clone());
            assert!(f.format != Format::Lines || f.dropins.is_empty());
            for (k, key) in &f.keys {
                assert!(!key.description.is_empty(), "{k}");
                assert!(key.kind != Some(Kind::Choice) || !key.choices.is_empty(), "{k}");
            }
        }
    }
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all, "a file is in it twice");
    assert!(!d.kernel.is_empty());
}

fn snapshot(root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if e.path().is_dir() && !e.path().is_symlink() {
            snapshot(&e.path(), out);
        } else if let Ok(t) = std::fs::read(e.path()) {
            out.insert(e.path(), t);
        }
    }
}

/// Every setting of a copy of a real system: changed, read again, reset, and
/// then every file is what it was. REGISTRY_ROOT is the copy.
#[test]
#[ignore = "needs a copy of a system in REGISTRY_ROOT"]
fn every_setting() {
    let root = PathBuf::from(std::env::var_os("REGISTRY_ROOT").expect("REGISTRY_ROOT"));
    let r = Registry::new(&root);
    let mut before = BTreeMap::new();
    snapshot(&root.join("etc"), &mut before);
    let (mut todo, mut done) = (vec!["/system".to_string()], 0);
    while let Some(p) = todo.pop() {
        let l = r.list(&p).unwrap();
        todo.extend(l.folders.iter().map(|f| f.path.clone()));
        for v in l.values.iter().filter(|v| v.writable) {
            let new = match v.kind {
                Kind::Integer => "3".to_string(),
                _ if v.strict => v.choices.iter().find(|c| Some(*c) != v.value.as_ref()).unwrap().clone(),
                _ => "something else".into(),
            };
            r.set(&[(v.path.clone(), new.clone())]).unwrap_or_else(|e| panic!("{}: {e}", v.path));
            let now = r.get(&v.path).unwrap();
            assert_eq!((now.value.as_ref(), now.changed), (Some(&new), true), "{}", v.path);
            assert_eq!(now.default, v.default, "{}", v.path);
            r.reset(&[v.path.clone()]).unwrap();
            assert_eq!(r.get(&v.path).unwrap(), *v);
            done += 1;
        }
    }
    let mut after = BTreeMap::new();
    snapshot(&root.join("etc"), &mut after);
    for (p, t) in &before {
        assert!(after.get(p) == Some(t), "{} changed:\n{}", p.display(), String::from_utf8_lossy(&after[p]));
    }
    assert_eq!(after.len(), before.len());
    eprintln!("{done} settings");
    assert!(done > 100);
}
