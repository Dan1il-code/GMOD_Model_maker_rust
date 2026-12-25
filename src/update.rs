//! Автообновление из релизов GitHub.
use std::{fs, io::Read, sync::mpsc, thread, time::Duration};

const API: &str = "https://api.github.com/repos/Dan1il-code/GMOD_Model_maker_rust/releases?per_page=20";
const AGENT: &str = "gmod-model-maker";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Скачивает и ставит свежий стабильный релиз. Возвращает его номер.
fn install() -> Res<Option<String>> {
    let text = ureq::get(API).set("User-Agent", AGENT).timeout(Duration::from_secs(15)).call()?.into_string()?;
    let releases: serde_json::Value = serde_json::from_str(&text)?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION"))?;
    let mut newest = None;
    for r in releases.as_array().into_iter().flatten() {
        if r["prerelease"].as_bool() == Some(true) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("").trim_start_matches(['v', 'V']);
        let asset = r["assets"].as_array().into_iter().flatten()
            .find(|a| a["name"].as_str().is_some_and(|n| n.to_lowercase().ends_with(".exe")));
        if let (Ok(v), Some(asset)) = (semver::Version::parse(tag), asset) {
            if v > current && newest.as_ref().map_or(true, |(best, _)| v > *best) {
                newest = Some((v, asset));
            }
        }
    }
    let Some((version, asset)) = newest else { return Ok(None) };
    let url = asset["browser_download_url"].as_str().ok_or("нет ссылки на файл")?;
    let mut data = Vec::new();
    ureq::get(url).set("User-Agent", AGENT).call()?.into_reader().take(200 << 20).read_to_end(&mut data)?;
    if Some(data.len() as u64) != asset["size"].as_u64() || !data.starts_with(b"MZ") {
        return Err("файл скачался с ошибкой".into());
    }
    let file = std::env::temp_dir().join("gmm_update.exe");
    fs::write(&file, data)?;
    self_replace::self_replace(&file)?;
    let _ = fs::remove_file(&file);
    Ok(Some(version.to_string()))
}

/// Проверка в фоне: (установлено ли обновление, сообщение).
pub fn start(ctx: eframe::egui::Context) -> mpsc::Receiver<(bool, String)> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let message = match install() {
            Ok(Some(v)) => (true, format!("Установлена версия {v}. Перезапустите программу.")),
            Ok(None) => (false, format!("Версия {}", env!("CARGO_PKG_VERSION"))),
            Err(e) => (false, format!("Обновление не проверено: {e}")),
        };
        let _ = tx.send(message);
        ctx.request_repaint();
    });
    rx
}
