//! Changing one setting of a configuration file and nothing else.
//!
//! A file stays a list of lines. Parsing only notes where each setting is, so
//! comments, order, spacing and everything this program does not understand
//! are still there after a change.
//!
//! Values are text, as the file has them: whether `1` is a number or a "yes"
//! is for the program that reads the file to say, not for a guess here.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    /// `[section]`, `key = value`; blocks `name = {` ... `}` inside (e2fsprogs)
    Ini,
    /// `key value`; blocks `<name>` ... `</name>` (CUPS)
    Words,
    /// `key: value`
    Colon,
}

impl Style {
    fn separator(self) -> Option<char> {
        match self {
            Style::Ini => Some('='),
            Style::Words => None,
            Style::Colon => Some(':'),
        }
    }
}

/// A setting that is there, or that a comment shows (`#Key=default`).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub section: Vec<String>,
    pub key: String,
    /// 1 for the first of this name in its section, 2 for the second...
    pub nth: usize,
    pub value: String,
    pub commented: bool,
    /// the comment above it
    pub doc: String,
    lines: Range<usize>,
    /// where the value starts in the first line
    column: usize,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub path: Vec<String>,
    pub doc: String,
    /// after which line a new setting goes
    end: usize,
}

pub struct File {
    style: Style,
    lines: Vec<String>,
    pub entries: Vec<Entry>,
    pub sections: Vec<Section>,
}

/// "a = b": key, value, column of the value.
fn split(line: &str, style: Style) -> Option<(&str, &str, usize)> {
    let start = line.len() - line.trim_start().len();
    let body = &line[start..];
    let (key, at) = match style.separator() {
        Some(c) => {
            let i = body.find(c)?;
            (body[..i].trim_end(), start + i + 1)
        }
        None => {
            let i = body.find(char::is_whitespace).unwrap_or(body.trim_end().len());
            (&body[..i], start + i)
        }
    };
    if key.is_empty() {
        return None;
    }
    let rest = &line[at..];
    let column = at + rest.len() - rest.trim_start().len();
    Some((key, line[column..].trim_end(), column))
}

/// A commented setting, not a sentence.
fn commented(line: &str, style: Style) -> Option<(&str, &str, usize)> {
    let start = line.len() - line.trim_start().len();
    let body = line[start..].strip_prefix(['#', ';'])?;
    let space = body.len() - body.trim_start_matches(' ').len();
    if space > 1 {
        return None;
    }
    let skip = start + 1 + space;
    let (key, value, column) = split(&line[skip..], style)?;
    let name = key.starts_with(|c: char| c.is_ascii_alphabetic()) && key.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c));
    let fits = match style {
        // "# Default = 0 (unlimited)" is about the one above it
        Style::Ini => !key.eq_ignore_ascii_case("default") && !key.eq_ignore_ascii_case("defaults"),
        Style::Colon => false,
        // CacheDir, FAIL_DELAY; prose has neither
        Style::Words => key.chars().filter(char::is_ascii_uppercase).count() > 1 && !value.is_empty() && !(value.ends_with('.') && value.contains(' ')),
    };
    (name && fits).then_some((key, value, skip + column))
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with(['#', ';'])
}

/// The words of a comment line; empty for one that only separates.
fn words(line: &str) -> &str {
    let t = line.trim().trim_start_matches(['#', ';']).trim();
    if t.chars().any(char::is_alphanumeric) { t } else { "" }
}

/// Comments since the last setting. The top of a file is about the file (or
/// its licence): only the last paragraph belongs to the first setting.
fn doc(comments: &[&str], first: bool) -> String {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut open = false;
    for w in comments {
        match (w.is_empty(), open) {
            (true, _) => open = false,
            (false, true) => {
                let p = paragraphs.last_mut().expect("open");
                p.push(' ');
                p.push_str(w);
            }
            (false, false) => {
                paragraphs.push(w.to_string());
                open = true;
            }
        }
    }
    // a pointer to a manual page is no description
    paragraphs.retain(|p| !(p.starts_with("See ") && p.ends_with("for details.") || p.starts_with("Use 'systemd-analyze") || p.starts_with("Entries in this file show") || p.starts_with("This file is part of") || p.contains("free software")));
    if first {
        return paragraphs.pop().unwrap_or_default();
    }
    paragraphs.join("\n\n")
}

impl File {
    pub fn parse(text: &str, style: Style) -> File {
        let mut f = File { style, lines: text.split_inclusive('\n').map(String::from).collect(), entries: Vec::new(), sections: Vec::new() };
        f.index();
        f
    }

    pub fn text(&self) -> String {
        self.lines.concat()
    }

    fn index(&mut self) {
        let lines: Vec<&str> = self.lines.iter().map(|l| l.trim_end_matches(['\n', '\r'])).collect();
        let mut entries: Vec<Entry> = Vec::new();
        // the top of the file is a section without a name
        let mut sections = vec![Section { path: Vec::new(), doc: String::new(), end: 0 }];
        let mut path: Vec<String> = Vec::new();
        let mut comments: Vec<&str> = Vec::new();
        let mut first = true;
        let mut i = 0;
        // the line after which the section goes on
        let mut mark = |path: &[String], doc: String, end: usize| match sections.iter_mut().find(|s| s.path == path) {
            Some(s) => s.end = end,
            None => sections.push(Section { path: path.to_vec(), doc, end }),
        };
        while i < lines.len() {
            let line = lines[i];
            let t = line.trim();
            let at = i;
            i += 1;
            if t.is_empty() {
                comments.push("");
                continue;
            }
            let found = if is_comment(line) {
                let isolated = self.style != Style::Words || {
                    let part = |l: Option<&&str>| l.is_some_and(|l| is_comment(l) && !words(l).is_empty() && commented(l, self.style).is_none());
                    !(part(at.checked_sub(1).and_then(|p| lines.get(p))) && line.contains("# ")) && !part(lines.get(at + 1)) || !line.contains("# ")
                };
                match commented(line, self.style).filter(|_| isolated) {
                    Some(c) => (c, true),
                    None => {
                        comments.push(words(line));
                        continue;
                    }
                }
            } else {
                if self.style == Style::Ini && t.starts_with('[') {
                    if let Some(name) = t[1..].split(']').next() {
                        path = vec![name.to_string()];
                        mark(&path, doc(&comments, first), i);
                    }
                    (comments, first) = (Vec::new(), true);
                    continue;
                }
                if self.style == Style::Ini && t == "}" && path.len() > 1 {
                    path.pop();
                    mark(&path, String::new(), i);
                    comments.clear();
                    continue;
                }
                if self.style == Style::Words && t.starts_with('<') {
                    if t.starts_with("</") {
                        path.pop();
                        mark(&path, String::new(), i);
                    } else {
                        path.push(t.trim_matches(['<', '>']).to_string());
                        mark(&path, doc(&comments, first), i);
                    }
                    comments.clear();
                    continue;
                }
                match split(line, self.style) {
                    Some((key, "{", _)) if self.style == Style::Ini => {
                        path.push(key.to_string());
                        mark(&path, doc(&comments, false), i);
                        comments.clear();
                        continue;
                    }
                    Some(s) => (s, false),
                    None => {
                        comments.clear();
                        continue;
                    }
                }
            };
            let ((key, value, column), off) = found;
            let mut value = value.to_string();
            // a value that goes on on the next line
            while !off && value.ends_with('\\') && i < lines.len() {
                value.pop();
                value = format!("{} {}", value.trim_end(), lines[i].trim());
                i += 1;
            }
            let nth = 1 + entries.iter().filter(|e| e.section == path && e.key == key && e.commented == off).count();
            let mut about = doc(&comments, first && off || first && entries.is_empty());
            // several in a row share what is above them
            if comments.is_empty() && at > 0 {
                if let Some(e) = entries.last().filter(|e| e.lines.end == at && e.key == key) {
                    about.clone_from(&e.doc);
                }
            }
            entries.push(Entry { section: path.clone(), key: key.into(), nth, value, commented: off, doc: about, lines: at..i, column });
            mark(&path, String::new(), i);
            (comments, first) = (Vec::new(), false);
        }
        (self.entries, self.sections) = (entries, sections);
    }

    fn find(&self, section: &[String], key: &str, nth: usize) -> Option<&Entry> {
        self.entries.iter().find(|e| !e.commented && e.nth == nth && e.key == key && e.section == section)
    }

    pub fn get(&self, section: &[String], key: &str, nth: usize) -> Option<&str> {
        self.find(section, key, nth).map(|e| e.value.as_str())
    }

    /// The lines of a setting, to put back later.
    pub fn raw(&self, section: &[String], key: &str, nth: usize) -> Option<Vec<String>> {
        self.find(section, key, nth).map(|e| self.lines[e.lines.clone()].to_vec())
    }

    fn put(&mut self, at: Range<usize>, new: Vec<String>) {
        // the last line of a file may not end
        if let Some(l) = at.start.checked_sub(1).and_then(|p| self.lines.get_mut(p)).filter(|l| !l.ends_with('\n')) {
            l.push('\n');
        }
        self.lines.splice(at, new);
        self.index();
    }

    /// Err: a sentence for people.
    pub fn set(&mut self, section: &[String], key: &str, nth: usize, value: &str) -> Result<(), String> {
        check(section, key, value, self.style)?;
        if let Some(e) = self.find(section, key, nth) {
            let first = &self.lines[e.lines.start];
            // `key =` has no value to start at
            let space = if first[..e.column].ends_with(char::is_whitespace) || self.style == Style::Ini { "" } else { " " };
            let new = format!("{}{space}{value}\n", first[..e.column].trim_end_matches(['\n', '\r']));
            let at = e.lines.clone();
            self.put(at, vec![new]);
            return Ok(());
        }
        let have = self.entries.iter().filter(|e| !e.commented && e.key == key && e.section == section).count();
        if nth != have + 1 {
            return Err(format!("{key} is there {have} times: the next one is number {}", have + 1));
        }
        // below the last of its name, or the comment that shows it
        let near = self.entries.iter().filter(|e| e.key == key && e.section == section).max_by_key(|e| (!e.commented, if e.commented { usize::MAX - e.lines.start } else { e.lines.start }));
        if let Some(e) = near {
            let line = &self.lines[e.lines.start];
            let head = &line[..e.column];
            let indent = &head[..head.len() - head.trim_start().len()];
            let head = head.trim_start().trim_start_matches(['#', ';']).trim_start();
            let space = if self.style == Style::Ini || head.ends_with(char::is_whitespace) { "" } else { " " };
            let new = format!("{indent}{}{space}{value}\n", head.trim_end_matches(['\n', '\r']));
            let at = e.lines.end;
            self.put(at..at, vec![new]);
            return Ok(());
        }
        let line = match self.style {
            // as the others in the file are written
            Style::Ini if self.entries.iter().any(|e| self.lines[e.lines.start].contains(" = ")) => format!("{key} = {value}\n"),
            Style::Ini => format!("{key}={value}\n"),
            Style::Words => format!("{key} {value}\n"),
            Style::Colon => format!("{key}: {value}\n"),
        };
        if let Some(s) = self.sections.iter().find(|s| s.path == section) {
            let at = if section.is_empty() && self.sections.len() == 1 { self.lines.len() } else { s.end };
            let indent: String = self.entries.iter().find(|e| e.section == section).map(|e| self.lines[e.lines.start].chars().take_while(|c| *c == ' ' || *c == '\t').collect()).unwrap_or_default();
            self.put(at..at, vec![indent + &line]);
            return Ok(());
        }
        match section {
            [name] if self.style == Style::Ini => {
                let at = self.lines.len();
                let mut new = vec![format!("[{name}]\n"), line];
                if at > 0 {
                    new.insert(0, "\n".into());
                }
                self.put(at..at, new);
                Ok(())
            }
            _ => Err(format!("There is no {}", section.join(" › "))),
        }
    }

    /// Undoes `set`: `raw` is what was there before it.
    pub fn restore(&mut self, section: &[String], key: &str, nth: usize, raw: Option<Vec<String>>) {
        let Some(at) = self.find(section, key, nth).map(|e| e.lines.clone()) else { return };
        let gone = raw.is_none();
        self.put(at, raw.unwrap_or_default());
        // a section that was made for it, at the end of the file
        let last = self.lines.last().map(|l| l.trim());
        if gone && section.len() == 1 && self.style == Style::Ini && last == Some(&format!("[{}]", section[0])) {
            self.lines.pop();
            if self.lines.last().is_some_and(|l| l.trim().is_empty()) {
                self.lines.pop();
            }
            self.index();
        }
    }
}

/// Nothing may end up in the file but this one setting.
fn check(section: &[String], key: &str, value: &str, style: Style) -> Result<(), String> {
    let breaks = |s: &str| s.contains(['\n', '\r', '\0']);
    if breaks(value) || breaks(key) || section.iter().any(|s| breaks(s) || s.contains([']', '<', '>'])) {
        return Err("A setting is one line".into());
    }
    if value.ends_with('\\') {
        return Err("A value cannot end with \\".into());
    }
    if value != value.trim() {
        return Err("A value cannot begin or end with a space".into());
    }
    let odd = key.is_empty() || key != key.trim() || key.starts_with(['#', ';', '[', '<', '}']) || style.separator().map_or(key.contains(char::is_whitespace), |c| key.contains(c));
    if odd {
        return Err(format!("“{key}” cannot be the name of a setting"));
    }
    if style == Style::Ini && value == "{" {
        return Err("{ is not a value".into());
    }
    if style != Style::Ini && value.is_empty() {
        return Err("This setting needs a value".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(p: &[&str]) -> Vec<String> {
        p.iter().map(|x| x.to_string()).collect()
    }

    const INI: &str = "# About the file.\n\n[General]\n\n# The name.\n# Two lines\n#Name = Blue\n\nClass=0x1 # no\nList=a \\\n  b\nList=c\n\n[Policy]\n#Auto=true";

    #[test]
    fn ini() {
        let f = File::parse(INI, Style::Ini);
        assert_eq!(f.text(), INI);
        let g = s(&["General"]);
        assert_eq!(f.get(&g, "Class", 1), Some("0x1 # no"));
        assert_eq!((f.get(&g, "List", 1), f.get(&g, "List", 2)), (Some("a  b".replace("  ", " ").as_str()), Some("c")));
        assert_eq!(f.get(&g, "Name", 1), None);
        let name = f.entries.iter().find(|e| e.key == "Name").unwrap();
        assert_eq!((name.value.as_str(), name.commented, name.doc.as_str()), ("Blue", true, "The name. Two lines"));
        assert_eq!(f.sections.iter().map(|s| s.path.join("/")).collect::<Vec<_>>(), ["", "General", "Policy"]);
    }

    /// Set, then restore: every byte is back.
    #[test]
    fn there_and_back() {
        for (text, style, section, key, nth) in [
            (INI, Style::Ini, vec!["General"], "Name", 1),
            (INI, Style::Ini, vec!["General"], "List", 1),
            (INI, Style::Ini, vec!["General"], "List", 3),
            (INI, Style::Ini, vec!["General"], "New", 1),
            ("[a]\nb=1\n", Style::Ini, vec!["other"], "x", 1),
            ("[a]\n\tb = {\n\t\tc = 1\n\t}\n\td = 2\n", Style::Ini, vec!["a", "b"], "c", 1),
            ("FAIL_DELAY\t\t3\n", Style::Words, vec![], "FAIL_DELAY", 1),
            ("<Location />\n  Order allow\n</Location>\nPort 631\n", Style::Words, vec!["Location /"], "Order", 1),
            ("hosts: files dns\n", Style::Colon, vec![], "hosts", 1),
            ("LANG=C\n", Style::Ini, vec![], "LC_TIME", 1),
        ] {
            let mut f = File::parse(text, style);
            let section = s(&section);
            let raw = f.raw(&section, key, nth);
            f.set(&section, key, nth, "new value").unwrap();
            assert_eq!(f.get(&section, key, nth), Some("new value"), "{key} in {:?}", f.text());
            assert_eq!(File::parse(&f.text(), style).get(&section, key, nth), Some("new value"));
            // nothing else changed
            let before: Vec<Entry> = File::parse(text, style).entries;
            for e in before.iter().filter(|e| !e.commented && (e.key != key || e.nth != nth)) {
                assert_eq!(f.get(&e.section, &e.key, e.nth), Some(e.value.as_str()));
            }
            f.restore(&section, key, nth, raw);
            assert_eq!(f.text().trim_end(), text.trim_end());
        }
    }

    #[test]
    fn where_it_goes() {
        let mut f = File::parse(INI, Style::Ini);
        f.set(&s(&["General"]), "Name", 1, "Red").unwrap();
        assert!(f.text().contains("#Name = Blue\nName = Red\n\nClass"), "{}", f.text());
        f.set(&s(&["Policy"]), "Auto", 1, "false").unwrap();
        assert!(f.text().ends_with("#Auto=true\nAuto=false\n"));
        let mut f = File::parse("A=\nB=2\n", Style::Ini);
        f.set(&[], "A", 1, "1").unwrap();
        assert_eq!(f.text(), "A=1\nB=2\n");
        f.set(&[], "A", 1, "").unwrap();
        assert_eq!(f.text(), "A=\nB=2\n");
        let mut f = File::parse("", Style::Ini);
        f.set(&s(&["Login"]), "KillUserProcesses", 1, "no").unwrap();
        assert_eq!(f.text(), "[Login]\nKillUserProcesses=no\n");
        // a file with sections: its top stays above them
        let mut f = File::parse("a=1\n[x]\nb=1\n", Style::Ini);
        f.set(&[], "c", 1, "2").unwrap();
        assert_eq!(f.text(), "a=1\nc=2\n[x]\nb=1\n");
    }

    #[test]
    fn prose_is_no_setting() {
        let t = "# Unknown directives are ignored.\n\n# Where is CacheDir?\n# CacheDir may be anywhere\n\n# CacheDir /var/cache\n\n# DebugLogging file\n# DebugLogging stderr\n\n#MAIL_FILE\t.mail\n";
        let f = File::parse(t, Style::Words);
        let e: Vec<_> = f.entries.iter().map(|e| (e.key.as_str(), e.value.as_str())).collect();
        assert_eq!(e, [("CacheDir", "/var/cache"), ("DebugLogging", "file"), ("DebugLogging", "stderr"), ("MAIL_FILE", ".mail")]);
        assert_eq!(f.entries[0].doc, "Where is CacheDir? CacheDir may be anywhere");
    }

    #[test]
    fn refused() {
        let mut f = File::parse(INI, Style::Ini);
        let g = s(&["General"]);
        for (key, value) in [("Class", "1\nEvil=1"), ("a=b", "1"), ("#a", "1"), ("", "1"), ("Class", "x\\"), ("Class", " x"), ("Class", "{"), ("a\nb", "1")] {
            assert!(f.set(&g, key, 1, value).is_err(), "{key}={value}");
        }
        assert!(f.set(&s(&["a]\n[b"]), "k", 1, "v").is_err());
        assert!(f.set(&g, "Class", 5, "v").is_err());
        assert_eq!(f.text(), INI);
        assert!(File::parse("a b\n", Style::Words).set(&s(&["nowhere"]), "k", 1, "v").is_err());
        assert!(File::parse("a b\n", Style::Words).set(&[], "k k", 1, "v").is_err());
    }
}
