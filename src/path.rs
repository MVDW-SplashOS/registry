//! Paths: `/system/bluetooth/main/General/Name`. A `/` in a name is `%2F`, so
//! that every name can be in one; `#2` after a name is the second of that
//! name (files may repeat a setting).

use crate::Result;

pub fn escape(name: &str) -> String {
    name.replace('%', "%25").replace('/', "%2F").replace('#', "%23")
}

pub fn unescape(name: &str) -> String {
    name.replace("%23", "#").replace("%2F", "/").replace("%2f", "/").replace("%25", "%")
}

/// The names in a path.
pub fn parts(path: &str) -> Result<Vec<String>> {
    if !path.starts_with('/') {
        return Err(format!("“{path}” is not a path: it starts with /"));
    }
    Ok(path.split('/').filter(|p| !p.is_empty()).map(String::from).collect())
}

pub fn child(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), escape(name))
}

/// The same with a number, when it is not the first of its name.
pub fn numbered(parent: &str, name: &str, nth: usize) -> String {
    let p = child(parent, name);
    if nth > 1 { format!("{p}#{nth}") } else { p }
}

/// "Name#2" -> ("Name", 2)
pub fn number(part: &str) -> Result<(String, usize)> {
    match part.split_once('#') {
        None => Ok((unescape(part), 1)),
        Some((n, i)) => match i.parse() {
            Ok(i) if i > 0 => Ok((unescape(n), i)),
            _ => Err(format!("“{i}” is not a number")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in ["Location /", "a%2Fb", "100%", "#x", "%23"] {
            assert_eq!(number(&escape(n)).unwrap(), (n.to_string(), 1));
        }
        assert_eq!(numbered("/a/", "b/c", 2), "/a/b%2Fc#2");
        assert_eq!(number("b%2Fc#2").unwrap(), ("b/c".to_string(), 2));
        assert!(number("b#0").is_err() && number("b#x").is_err() && parts("a").is_err());
        assert_eq!(parts("//a/b/").unwrap(), ["a", "b"]);
    }
}
