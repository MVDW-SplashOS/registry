//! `/desktop`: GSettings of whoever runs this. The schemas say everything:
//! what a setting is for, its kind, range and default.

use crate::{path, Folder, Kind, Listing, Result, Value};
use gio::prelude::*;
use gio::{Settings, SettingsSchema, SettingsSchemaKey, SettingsSchemaSource};
use glib::{Variant, VariantTy};
use gio::glib;

pub const ROOT: &str = "/desktop";

pub struct Desktop {
    source: Option<SettingsSchemaSource>,
    /// the schemas with one place; the others are parts of apps
    schemas: Vec<String>,
}

fn parts_of(id: &str) -> Vec<&str> {
    id.split('.').collect()
}

fn show(v: &Variant) -> String {
    v.str().map_or_else(|| v.print(false).to_string(), String::from)
}

fn number(v: &Variant) -> Option<f64> {
    v.print(false).parse().ok()
}

impl Desktop {
    pub fn new() -> Desktop {
        let source = SettingsSchemaSource::default();
        let mut schemas: Vec<String> = source.as_ref().map(|s| s.list_schemas(true).0.iter().map(|s| s.to_string()).collect()).unwrap_or_default();
        schemas.sort();
        Desktop { source, schemas }
    }

    fn schema(&self, parts: &[String]) -> Option<SettingsSchema> {
        let id = parts.join(".");
        self.schemas.binary_search(&id).ok()?;
        self.source.as_ref()?.lookup(&id, true)
    }

    fn value(&self, settings: &Settings, key: &SettingsSchemaKey, here: &str) -> Value {
        let name = key.name().to_string();
        let (range, about) = {
            let r = key.range();
            (r.child_value(0).str().unwrap_or("").to_string(), r.child_value(1).as_variant())
        };
        let kind = match (range.as_str(), key.value_type().as_str()) {
            ("enum", _) => Kind::Choice,
            (_, "b") => Kind::Bool,
            (_, "y" | "n" | "q" | "i" | "u" | "x" | "t") => Kind::Integer,
            (_, "d") => Kind::Number,
            _ => Kind::Text,
        };
        let mut v = Value {
            path: path::child(here, &name),
            kind,
            value: Some(show(&settings.value(&name))),
            default: Some(show(&settings.default_value(&name).unwrap_or_else(|| key.default_value()))),
            changed: settings.user_value(&name).is_some(),
            description: [key.summary(), key.description()].into_iter().flatten().map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"),
            writable: settings.is_writable(&name),
            strict: matches!(kind, Kind::Bool | Kind::Choice),
            name,
            ..Value::default()
        };
        match (range.as_str(), about) {
            ("enum", Some(a)) => v.choices = a.iter().map(|c| show(&c)).collect(),
            ("range", Some(a)) => (v.min, v.max) = (number(&a.child_value(0)), number(&a.child_value(1))),
            _ if kind == Kind::Bool => v.choices = vec!["true".into(), "false".into()],
            _ => {}
        }
        v
    }

    pub fn list(&self, parts: &[String]) -> Result<Listing> {
        let here = if parts.is_empty() { ROOT.to_string() } else { format!("{ROOT}/{}", parts.join("/")) };
        let mut l = Listing { name: parts.last().map_or("Desktop".into(), String::clone), path: here.clone(), ..Listing::default() };
        if parts.is_empty() {
            l.description = "Your own settings of the desktop and its apps. A change counts at once.".into();
        }
        for id in &self.schemas {
            let p = parts_of(id);
            if p.len() > parts.len() && p.iter().zip(parts).all(|(a, b)| a == b) {
                let name = p[parts.len()];
                let deeper = p.len() > parts.len() + 1;
                if let Some(f) = l.folders.iter_mut().find(|f| f.name == name) {
                    f.folders |= deeper;
                } else {
                    l.folders.push(Folder { name: name.into(), path: path::child(&here, name), folders: deeper, ..Folder::default() });
                }
            }
        }
        match self.schema(parts) {
            Some(schema) => {
                l.source = schema.id().to_string();
                let settings = Settings::new_full(&schema, None::<&gio::SettingsBackend>, None);
                let mut keys = schema.list_keys();
                keys.sort();
                l.values = keys.iter().map(|k| self.value(&settings, &schema.key(k), &here)).collect();
            }
            None if l.folders.is_empty() && !parts.is_empty() => return Err(format!("There is no {here}")),
            None => {}
        }
        Ok(l)
    }

    fn open(&self, parts: &[String]) -> Result<(Settings, SettingsSchemaKey)> {
        let none = || format!("There is no {ROOT}/{}", parts.join("/"));
        let (key, folder) = parts.split_last().ok_or_else(none)?;
        let schema = self.schema(folder).ok_or_else(none)?;
        if !schema.has_key(key) {
            return Err(none());
        }
        Ok((Settings::new_full(&schema, None::<&gio::SettingsBackend>, None), schema.key(key)))
    }

    pub fn get(&self, parts: &[String]) -> Result<Value> {
        let (settings, key) = self.open(parts)?;
        let here = format!("{ROOT}/{}", parts[..parts.len() - 1].join("/"));
        Ok(self.value(&settings, &key, &here))
    }

    /// The value as GSettings has it, if it fits.
    pub fn parse(&self, parts: &[String], text: &str) -> Result<Variant> {
        let (_, key) = self.open(parts)?;
        let ty = key.value_type();
        let v = if ty == *VariantTy::STRING { text.to_variant() } else { Variant::parse(Some(&ty), text).map_err(|_| format!("“{text}” is not a value for {} (type {})", key.name(), ty.as_str()))? };
        crate::fits(&self.get(parts)?, text)?;
        if !key.range_check(&v) {
            return Err(format!("{} cannot be {text}", key.name()));
        }
        Ok(v)
    }

    pub fn set(&self, parts: &[String], text: &str) -> Result<()> {
        let v = self.parse(parts, text)?;
        let (settings, key) = self.open(parts)?;
        settings.set_value(&key.name(), &v).map_err(|_| format!("{} cannot be changed", key.name()))?;
        Settings::sync();
        Ok(())
    }

    pub fn reset(&self, parts: &[String]) -> Result<()> {
        let (settings, key) = self.open(parts)?;
        settings.reset(&key.name());
        Settings::sync();
        Ok(())
    }
}

impl Default for Desktop {
    fn default() -> Self {
        Desktop::new()
    }
}
