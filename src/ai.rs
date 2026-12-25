//! AI Model Maker: описание словами -> список фигур (Claude API).
use eframe::egui;
use std::{sync::mpsc, thread, time::Duration};

pub const SYSTEM: &str = "You design low-poly models for Garry's Mod from primitives. Reply with ONLY a JSON array, no prose. \
Each item: {\"kind\":\"cube\"|\"cylinder\"|\"cone\"|\"sphere\",\"pos\":[x,y,z] (center),\"size\":[x,y,z] (full extents),\
\"rot\":[x,y,z] (degrees),\"color\":[r,g,b]}. Z is up, the ground is z=0, units are Hammer units (a player is 72 tall). \
Use 5 to 60 parts that touch or overlap so nothing floats.";

fn request(key: &str, prompt: &str) -> Result<String, String> {
    let body = serde_json::json!({
        "model": "claude-sonnet-5-6",
        "max_tokens": 16000,
        "system": SYSTEM,
        "messages": [{ "role": "user", "content": prompt }]
    });
    let reply = ureq::post("https://api.anthropic.com/v1/messages")
        .set("x-api-key", key.trim())
        .set("anthropic-version", "2023-06-01")
        .set("content-type", "application/json")
        .timeout(Duration::from_secs(180))
        .send_string(&body.to_string());
    let text = match reply {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => return Err(format!("Ошибка {code}: {}", r.into_string().unwrap_or_default())),
        Err(e) => return Err(e.to_string()),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(value["content"].as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect())
}

const OLLAMA: &str = "http://127.0.0.1:11434";

/// Модели, установленные в Ollama.
pub fn ollama_models() -> Result<Vec<String>, String> {
    let text = ureq::get(&format!("{OLLAMA}/api/tags")).timeout(Duration::from_secs(3)).call()
        .map_err(|_| "Ollama не отвечает. Запустите её и обновите список.".to_string())?
        .into_string().map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(value["models"].as_array().into_iter().flatten()
        .filter_map(|m| m["name"].as_str().map(String::from)).collect())
}

fn request_ollama(model: &str, prompt: &str) -> Result<String, String> {
    let vec3 = serde_json::json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
    // схема заставляет даже небольшую модель отвечать нужным JSON
    let schema = serde_json::json!({ "type": "array", "minItems": 3, "items": {
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["cube", "cylinder", "cone", "sphere"] },
            "pos": vec3, "size": vec3, "rot": vec3, "color": vec3
        },
        "required": ["kind", "pos", "size", "rot", "color"]
    }});
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "format": schema,
        "messages": [{ "role": "system", "content": SYSTEM }, { "role": "user", "content": prompt }]
    });
    let reply = ureq::post(&format!("{OLLAMA}/api/chat")).timeout(Duration::from_secs(900))
        .send_string(&body.to_string());
    let text = match reply {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => return Err(format!("Ollama {code}: {}", r.into_string().unwrap_or_default())),
        Err(e) => return Err(e.to_string()),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    value["message"]["content"].as_str().map(String::from).ok_or_else(|| "Пустой ответ Ollama".into())
}

/// local: имя модели Ollama; None означает Claude по ключу.
pub fn ask(local: Option<String>, key: String, prompt: String, ctx: egui::Context) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(match local {
            Some(model) => request_ollama(&model, &prompt),
            None => request(&key, &prompt),
        });
        ctx.request_repaint();
    });
    rx
}
