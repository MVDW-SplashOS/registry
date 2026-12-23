//! registry - the command line. Settings uses it too, with --json.

use splash_registry::registry::{needs_root, Registry};
use splash_registry::{Kind, Listing, Result, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "registry - the settings of this computer in one tree

  registry list [PATH]                 folders and settings in PATH (default: /)
  registry get PATH                    the value of a setting
  registry info PATH                   all about a setting
  registry set PATH VALUE [PATH VALUE]...
  registry reset PATH...               back to what it was
  registry search TEXT
  registry changes                     everything that was changed
  registry export                      the changes, as JSON
  registry import FILE                 makes those changes (-: standard input)
  registry apply                       makes the changes again (at boot)

  --json, before the command           for programs

/system   configuration files      /kernel   kernel parameters
/desktop  your desktop's settings  Settings has a page for all of it: Registry.
";

fn root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail
    unsafe { libc::geteuid() == 0 }
}

/// The same command as root; only comes back when that did not work.
fn as_root(args: &[&str]) -> String {
    let e = std::process::Command::new("pkexec").arg("/usr/bin/registry").args(args).exec();
    format!("pkexec: {e}")
}

fn show(v: &Value) -> String {
    let value = v.value.as_deref().unwrap_or(if v.writable { "(not set)" } else { "(cannot be read)" });
    format!("{} = {value}{}", v.name, if v.changed { "   (changed)" } else { "" })
}

fn print_list(l: &Listing) {
    for (what, text) in [("", &l.description), ("File: ", &l.source), ("More: ", &l.documentation), ("Counts: ", &l.effect), ("Only shown: ", &l.readonly)] {
        if !text.is_empty() {
            println!("# {what}{text}");
        }
    }
    if l.locked {
        println!("# Only an administrator may read this: run it with run0");
    }
    for f in &l.folders {
        println!("{}/", f.path.trim_end_matches('/'));
    }
    for v in &l.values {
        println!("{}", show(v));
    }
}

fn print_info(v: &Value) {
    println!("{}\n{}", v.path, show(v));
    if let Some(d) = &v.default {
        println!("Default: {d}");
    }
    if let Some(e) = &v.example {
        println!("Example: {e}");
    }
    if v.kind != Kind::Text {
        println!("Kind: {}", format!("{:?}", v.kind).to_lowercase());
    }
    if !v.choices.is_empty() {
        println!("{}: {}", if v.strict { "One of" } else { "For example" }, v.choices.join(", "));
    }
    if let (Some(a), Some(b)) = (v.min, v.max) {
        println!("From {a} to {b}");
    }
    if !v.description.is_empty() {
        println!("\n{}", v.description);
    }
}

fn json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string(v).expect("plain data"));
}

/// Of the user first, then as root the rest.
fn set(r: &Registry, pairs: Vec<(String, String)>, elevate: bool) -> Result<()> {
    let mut admin = Vec::new();
    let mut own = Vec::new();
    for p in pairs {
        if needs_root(&p.0)? { admin.push(p) } else { own.push(p) }
    }
    if root() && !own.is_empty() {
        return Err("The settings in /desktop are a user's: run this without root".into());
    }
    if !elevate {
        return r.set(&own.into_iter().chain(admin).collect::<Vec<_>>());
    }
    r.set(&own)?;
    if admin.is_empty() {
        return Ok(());
    }
    // a wrong value is no reason to ask for a password... root checks again
    Err(as_root(&std::iter::once("set").chain(admin.iter().flat_map(|(p, v)| [p.as_str(), v.as_str()])).collect::<Vec<_>>()))
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut as_json = false;
    let by_pkexec = std::env::var_os("PKEXEC_UID").is_some();
    // another system (an image, a test); not for whoever gets root here
    let mut place = PathBuf::from("/");
    while let Some(option) = args.first().cloned().filter(|a| a == "--json" || a == "--root") {
        if option == "--json" {
            as_json = true;
            args.remove(0);
            continue;
        }
        if by_pkexec {
            return Err("--root is not possible here".into());
        }
        args.remove(0);
        place = PathBuf::from(if args.is_empty() { return Err("--root needs a folder".into()) } else { args.remove(0) });
    }
    let elevate = !root() && place == PathBuf::from("/");
    let r = Registry::new(&place);
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["list"] | ["list", _] => {
            let l = r.list(words.get(1).unwrap_or(&"/"))?;
            if as_json { json(&l) } else { print_list(&l) }
        }
        ["get", p] => {
            let v = r.get(p)?;
            if as_json { json(&v) } else { println!("{}", v.value.ok_or("It is not set")?) }
        }
        ["info", p] => print_info(&r.get(p)?),
        ["set", ref pairs @ ..] if !pairs.is_empty() && pairs.len() % 2 == 0 => {
            set(&r, pairs.chunks(2).map(|p| (p[0].into(), p[1].into())).collect(), elevate)?;
        }
        ["reset", ref paths @ ..] if !paths.is_empty() => {
            let (mut admin, mut own) = (Vec::new(), Vec::new());
            for p in paths {
                if needs_root(p)? { admin.push(*p) } else { own.push(p.to_string()) }
            }
            if root() && !own.is_empty() {
                return Err("The settings in /desktop are a user's: run this without root".into());
            }
            if !elevate {
                own.extend(admin.drain(..).map(String::from));
            }
            r.reset(&own)?;
            if !admin.is_empty() {
                return Err(as_root(&[&["reset"], &admin[..]].concat()));
            }
        }
        ["search", ref text @ ..] if !text.is_empty() => {
            let (folders, values, more) = r.search(&text.join(" "));
            if as_json {
                json(&serde_json::json!({ "folders": folders, "values": values, "more": more }));
            } else {
                folders.iter().for_each(|f| println!("{}/", f.path));
                values.iter().for_each(|v| println!("{} = {}", v.path, v.value.as_deref().unwrap_or("")));
                if more {
                    println!("# there are more");
                }
            }
        }
        ["changes"] => {
            let c = r.changes()?;
            if as_json { json(&c) } else { c.iter().for_each(|v| println!("{} = {}", v.path, v.value.as_deref().unwrap_or(""))) }
        }
        ["export"] => {
            let all: BTreeMap<String, String> = r.changes()?.into_iter().filter_map(|v| Some((v.path, v.value?))).collect();
            println!("{}", serde_json::to_string_pretty(&all).expect("plain data"));
        }
        ["import", file] => {
            let mut text = String::new();
            let read = if file == "-" { std::io::stdin().read_to_string(&mut text).map(|_| ()) } else { std::fs::read_to_string(file).map(|t| text = t) };
            read.map_err(|e| format!("{file}: {e}"))?;
            let all: BTreeMap<String, String> = serde_json::from_str(&text).map_err(|e| format!("{file} is not an export of the registry: {e}"))?;
            set(&r, all.into_iter().collect(), elevate)?;
        }
        ["apply"] => r.apply().map_err(|e| e.join("\nregistry: "))?,
        ["help"] | ["--help"] | ["-h"] | [] => print!("{HELP}"),
        _ => return Err("I do not understand that; see registry --help".into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    // SAFETY: before anything else runs; `registry list | head` just ends
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("registry: {e}");
            ExitCode::FAILURE
        }
    }
}
