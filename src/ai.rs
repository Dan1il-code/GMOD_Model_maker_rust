//! AI Model Maker: описание словами -> список фигур (Claude, Ollama и OpenAI-совместимые API).
use base64::Engine;
use eframe::egui;
use std::{io::{BufRead, BufReader}, sync::mpsc, thread, time::Duration};

pub const SYSTEM: &str = "You design low-poly models for Garry's Mod from primitives. Reply with ONLY a JSON array, no prose. \
Each item: {\"kind\":\"cube\"|\"cylinder\"|\"cone\"|\"sphere\",\"pos\":[x,y,z] (center),\"size\":[x,y,z] (full extents),\
\"rot\":[x,y,z] (degrees),\"color\":[r,g,b]}. Z is up, the ground is z=0, units are Hammer units (a player is 72 tall). \
Every item also has \"total\": how many items the whole array will have. Use parts that touch or overlap so nothing floats. Colors are integers 0-255, choose realistic ones and never pure black.\n\
Example, a chair: [{\"kind\":\"cube\",\"pos\":[0,0,18],\"size\":[20,20,3],\"rot\":[0,0,0],\"color\":[150,100,55],\"total\":6},\
{\"kind\":\"cube\",\"pos\":[8,8,8.5],\"size\":[3,3,17],\"rot\":[0,0,0],\"color\":[120,80,45],\"total\":6},\
(three more legs at [-8,8,8.5], [8,-8,8.5], [-8,-8,8.5]),\
{\"kind\":\"cube\",\"pos\":[0,8.5,30],\"size\":[20,3,22],\"rot\":[0,0,0],\"color\":[150,100,55],\"total\":6}]";

/// (название, имя для файла ключа, адрес API)
pub const PROVIDERS: [(&str, &str, &str); 9] = [
    ("Claude", "claude", "https://api.anthropic.com/v1"),
    ("Ollama", "ollama", "http://127.0.0.1:11434"),
    ("ChatGPT", "openai", "https://api.openai.com/v1"),
    ("DeepSeek", "deepseek", "https://api.deepseek.com"),
    ("OpenRouter", "openrouter", "https://openrouter.ai/api/v1"),
    ("Gemini", "gemini", "https://generativelanguage.googleapis.com/v1beta/openai"),
    ("Groq", "groq", "https://api.groq.com/openai/v1"),
    ("Mistral", "mistral", "https://api.mistral.ai/v1"),
    ("Свой адрес", "custom", ""),
];
pub const CLAUDE: usize = 0;
pub const OLLAMA: usize = 1;
pub const CUSTOM: usize = 8;

fn read(reply: Result<ureq::Response, ureq::Error>) -> Result<serde_json::Value, String> {
    let text = match reply {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => return Err(trf!("Ошибка {code}: {}", "Error {code}: {}", r.into_string().unwrap_or_default())),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Список моделей у выбранного сервиса.
pub fn models(provider: usize, base: &str, key: &str) -> Result<Vec<String>, String> {
    let base = base.trim().trim_end_matches('/');
    let ollama = provider == OLLAMA;
    let url = format!("{base}{}", if ollama { "/api/tags" } else { "/models" });
    let mut call = ureq::get(&url).timeout(Duration::from_secs(10));
    if !key.trim().is_empty() && !ollama {
        call = call.set("Authorization", &format!("Bearer {}", key.trim()));
    }
    let value = read(call.call())?;
    let (list, field) = if ollama { ("models", "name") } else { ("data", "id") };
    let skip = ["embed", "whisper", "tts", "dall-e", "image", "audio", "realtime", "moderation", "transcribe"];
    let mut names: Vec<String> = value[list].as_array().into_iter().flatten()
        .filter_map(|m| m[field].as_str())
        .filter(|n| ollama || !skip.iter().any(|s| n.contains(s)))
        .map(String::from).collect();
    names.sort();
    Ok(names)
}

/// Отправляет запрос с потоковым ответом.
/// Картинка для vision-моделей: уменьшенный JPEG в base64.
pub fn encode(path: &std::path::Path) -> Result<String, String> {
    let mut img = image::open(path).map_err(|e| e.to_string())?;
    if img.width() > 1024 || img.height() > 1024 {
        img = img.thumbnail(1024, 1024);
    }
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut jpeg, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg.into_inner()))
}

fn request(provider: usize, base: &str, model: &str, key: &str, prompt: &str, image: Option<&str>) -> Result<ureq::Response, String> {
    let base = base.trim().trim_end_matches('/');
    let post = |path: &str| ureq::post(&format!("{base}{path}")).set("content-type", "application/json")
        .timeout(Duration::from_secs(900));
    // каждый API принимает картинку по-своему
    let user = match image {
        None => serde_json::json!({ "role": "user", "content": prompt }),
        Some(data) if provider == CLAUDE => serde_json::json!({ "role": "user", "content": [
            { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": data } },
            { "type": "text", "text": prompt }] }),
        Some(data) if provider == OLLAMA => serde_json::json!({ "role": "user", "content": prompt, "images": [data] }),
        Some(data) => serde_json::json!({ "role": "user", "content": [
            { "type": "text", "text": prompt },
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{data}") } }] }),
    };
    let messages = serde_json::json!([{ "role": "system", "content": SYSTEM }, user.clone()]);
    let reply = if provider == CLAUDE {
        let body = serde_json::json!({ "model": "claude-sonnet-5-6", "max_tokens": 32000, "system": SYSTEM, "stream": true,
            "messages": [user] });
        post("/messages").set("x-api-key", key.trim()).set("anthropic-version", "2023-06-01")
            .send_string(&body.to_string())
    } else if provider == OLLAMA {
    let vec3 = serde_json::json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
        // схема заставляет даже небольшую модель отвечать нужным JSON
        let schema = serde_json::json!({ "type": "array", "minItems": 3, "items": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["cube", "cylinder", "cone", "sphere"] },
                "pos": vec3, "size": vec3, "rot": vec3, "color": vec3, "total": { "type": "integer" }, "color2": vec3,
            "tex": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["kind", "pos", "size", "rot", "color", "total"]
        }});
        let body = serde_json::json!({ "model": model, "stream": true, "format": schema, "messages": messages, "options": { "num_ctx": 16384 } });
        post("/api/chat").send_string(&body.to_string())
    } else {
        let body = serde_json::json!({ "model": model, "messages": messages, "stream": true });
        let mut call = post("/chat/completions");
        if !key.trim().is_empty() {
            call = call.set("Authorization", &format!("Bearer {}", key.trim()));
        }
        call.send_string(&body.to_string())
    };
    match reply {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(code, r)) => Err(trf!("Ошибка {code}: {}", "Error {code}: {}", r.into_string().unwrap_or_default())),
        Err(e) => Err(e.to_string()),
    }
}

pub enum Event { Piece(String), Done, Fail(String) }

/// Читает поток построчно: SSE (Claude, OpenAI) или JSON-строки (Ollama).
fn stream(reply: ureq::Response, tx: &mpsc::Sender<Event>, ctx: &egui::Context) -> Result<(), String> {
    for line in BufReader::new(reply.into_reader()).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let data = line.strip_prefix("data:").unwrap_or(&line).trim();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { continue };
        if !v["error"].is_null() {
            return Err(v["error"].to_string());
        }
        let piece = v["delta"]["text"].as_str()
            .or_else(|| v["choices"][0]["delta"]["content"].as_str())
            .or_else(|| v["message"]["content"].as_str());
        if let Some(piece) = piece {
            if tx.send(Event::Piece(piece.into())).is_err() {
                break; // пользователь отменил
            }
            ctx.request_repaint();
        }
    }
    Ok(())
}

pub fn ask(provider: usize, base: String, model: String, key: String, prompt: String, image: Option<String>,
    ctx: egui::Context)
    -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = request(provider, &base, &model, &key, &prompt, image.as_deref()).and_then(|r| stream(r, &tx, &ctx));
        let _ = tx.send(match result {
            Ok(()) => Event::Done,
            Err(e) => Event::Fail(e),
        });
        ctx.request_repaint();
    });
    rx
}
