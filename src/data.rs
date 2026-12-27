//! Данные программы хранятся в файле рядом с exe, обновления его не трогают.
use serde_json::{Map, Value};
use std::{fs, path::PathBuf};

fn file() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
        .join("GMODModelMaker_data.json")
}

fn read() -> Map<String, Value> {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn get(key: &str) -> Option<String> {
    read().get(key).and_then(Value::as_str).map(String::from)
}

pub fn set(key: &str, value: impl Into<String>) {
    let mut data = read();
    data.insert(key.into(), Value::String(value.into()));
    if let Ok(text) = serde_json::to_string_pretty(&data) {
        let _ = fs::write(file(), text);
    }
}
