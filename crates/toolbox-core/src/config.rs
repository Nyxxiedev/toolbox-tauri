//! Tiny JSON settings store shared by every tool.
//!
//! Settings live in the platform config directory, e.g.
//! `~/.config/toolbox/config.json` on Linux, `%APPDATA%\toolbox\config.json`
//! on Windows and `~/Library/Application Support/toolbox/config.json` on macOS.

use crate::Result;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn base_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("TOOLBOX_CONFIG_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("toolbox")
}

/// Path of the settings file.
pub fn config_path() -> PathBuf {
    base_dir().join("config.json")
}

/// Load the whole config as a JSON object (empty object when missing or bad).
pub fn load_config() -> Value {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| Value::Object(Default::default())),
        Err(_) => Value::Object(Default::default()),
    }
}

/// Persist the whole config document, creating the directory when needed.
pub fn save_config(value: &Value) -> Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(value)?;
    fs::write(&path, text)?;
    Ok(())
}

/// Read a single key from the persisted config.
pub fn config_get(key: &str) -> Value {
    load_config().get(key).cloned().unwrap_or(Value::Null)
}

/// Set a single key in the persisted config and save.
pub fn config_set(key: &str, value: Value) -> Result<()> {
    let mut doc = load_config();
    if !doc.is_object() {
        doc = Value::Object(Default::default());
    }
    if let Some(obj) = doc.as_object_mut() {
        if value.is_null() {
            obj.remove(key);
        } else {
            obj.insert(key.to_string(), value);
        }
    }
    save_config(&doc)
}

/// Delete a single key from the persisted config.
pub fn config_delete(key: &str) -> Result<()> {
    config_set(key, Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_values() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TOOLBOX_CONFIG_DIR", dir.path());
        assert!(config_path().starts_with(dir.path()));
        assert!(config_get("missing").is_null());
        config_set("greeting", serde_json::json!({"hello": "world"})).unwrap();
        assert_eq!(config_get("greeting")["hello"], "world");
        config_set("greeting", Value::Null).unwrap();
        assert!(config_get("greeting").is_null());
        std::env::remove_var("TOOLBOX_CONFIG_DIR");
    }
}
