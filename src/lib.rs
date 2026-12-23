//! One tree for the settings of a SplashOS system.
//!
//! - `/system`: configuration files in /etc, as `definitions/` lists them
//! - `/kernel`: the kernel's parameters (/proc/sys)
//! - `/desktop`: the settings of the desktop and its apps (GSettings), of
//!   whoever asks
//!
//! See the README.

pub mod definitions;
pub mod desktop;
pub mod files;
pub mod kernel;
pub mod path;
pub mod registry;
pub mod state;
pub mod text;

use serde::Serialize;

/// Err: a sentence for people.
pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// there are folders in it
    pub folders: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    /// on or off, in the words of `choices` (on first)
    Bool,
    Integer,
    Number,
    /// one of `choices`
    Choice,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Value {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    /// what counts now; None: not set, or it cannot be read
    pub value: Option<String>,
    /// what counts without a change
    pub default: Option<String>,
    /// what the file shows in a comment, when that is not the default
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// changed here
    pub changed: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// with `strict` the only ones that are accepted, else suggestions
    pub choices: Vec<String>,
    pub strict: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub writable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Listing {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// the file behind it
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// where more is written about it
    #[serde(skip_serializing_if = "String::is_empty")]
    pub documentation: String,
    /// when a change counts
    #[serde(skip_serializing_if = "String::is_empty")]
    pub effect: String,
    /// why nothing here can be changed
    #[serde(skip_serializing_if = "String::is_empty")]
    pub readonly: String,
    /// only an administrator may read it
    pub locked: bool,
    /// changing it needs an administrator
    pub admin: bool,
    /// a setting that is not listed can be added
    pub extensible: bool,
    pub folders: Vec<Folder>,
    pub values: Vec<Value>,
}

/// The two words for on and off that `word` is one of.
pub fn switch_words(word: &str) -> Option<[String; 2]> {
    for (on, off) in [("yes", "no"), ("true", "false"), ("on", "off")] {
        let like = |w: &str| -> String {
            if word.chars().all(|c| c.is_ascii_uppercase()) {
                w.to_uppercase()
            } else if word.starts_with(|c: char| c.is_ascii_uppercase()) {
                w[..1].to_uppercase() + &w[1..]
            } else {
                w.into()
            }
        };
        if word.eq_ignore_ascii_case(on) || word.eq_ignore_ascii_case(off) {
            return Some([like(on), like(off)]);
        }
    }
    None
}

/// Does `value` fit a setting of this kind?
pub fn fits(v: &Value, value: &str) -> Result<()> {
    let number = |n: Option<f64>| {
        let Some(n) = n else { return Err(format!("{} is a number", v.name)) };
        match (v.min, v.max) {
            (Some(min), _) if n < min => Err(format!("{} is at least {min}", v.name)),
            (_, Some(max)) if n > max => Err(format!("{} is at most {max}", v.name)),
            _ => Ok(()),
        }
    };
    match v.kind {
        Kind::Integer => number(value.parse::<i128>().ok().map(|n| n as f64)),
        Kind::Number => number(value.parse().ok().filter(|n: &f64| n.is_finite())),
        Kind::Bool | Kind::Choice if v.strict && !v.choices.iter().any(|c| c == value) => Err(format!("{} is one of: {}", v.name, v.choices.join(", "))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(switch_words("No").unwrap(), ["Yes", "No"]);
        assert_eq!(switch_words("true").unwrap(), ["true", "false"]);
        assert!(switch_words("1").is_none() && switch_words("").is_none());
        let v = |kind, strict| Value { name: "x".into(), kind, strict, min: Some(1.0), max: Some(5.0), choices: vec!["a".into(), "b".into()], ..Value::default() };
        assert!(fits(&v(Kind::Integer, true), "3").is_ok());
        assert!(["0", "6", "3.5", "a", ""].iter().all(|x| fits(&v(Kind::Integer, true), x).is_err()));
        assert!(fits(&v(Kind::Number, true), "3.5").is_ok() && fits(&v(Kind::Number, true), "nan").is_err());
        assert!(fits(&v(Kind::Choice, true), "c").is_err() && fits(&v(Kind::Choice, false), "c").is_ok());
    }
}
