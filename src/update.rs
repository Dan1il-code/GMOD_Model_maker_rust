//! Автообновление из релизов GitHub.
use std::{fs, io::Read, sync::mpsc, thread, time::Duration};

const REPO: &str = "https://github.com/Dan1il-code/GMOD_Model_maker_rust";
const AGENT: &str = "gmod-model-maker";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Скачивает и ставит свежий стабильный релиз. Возвращает его номер.
/// Используется обычная страница релизов, а не API с его лимитом запросов.
fn install() -> Res<Option<String>> {
    // /releases/latest перенаправляет на /releases/tag/<тег>
    let page = ureq::get(&format!("{REPO}/releases/latest")).set("User-Agent", AGENT)
        .timeout(Duration::from_secs(15)).call()?;
    let Some((_, tag)) = page.get_url().split_once("/releases/tag/") else { return Ok(None) };
    let tag = tag.to_string();
    let version = semver::Version::parse(tag.trim_start_matches(['v', 'V']))?;
    if version <= semver::Version::parse(env!("CARGO_PKG_VERSION"))? {
        return Ok(None);
    }
    let url = format!("{REPO}/releases/download/{tag}/GMOD.Model.maker.exe");
    let reply = ureq::get(&url).set("User-Agent", AGENT).call()?;
    let size: Option<usize> = reply.header("Content-Length").and_then(|n| n.parse().ok());
    let mut data = Vec::new();
    reply.into_reader().take(200 << 20).read_to_end(&mut data)?;
    if size.is_some_and(|n| n != data.len()) || !data.starts_with(b"MZ") {
        return Err(crate::lang::tr("файл скачался с ошибкой", "download was corrupted").into());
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
            Ok(Some(v)) => (true, trf!("Установлена версия {v}. Перезапустите программу.", "Version {v} installed. Restart the program.")),
            Ok(None) => (false, trf!("Версия {}", "Version {}", env!("CARGO_PKG_VERSION"))),
            Err(e) => (false, trf!("Обновление не проверено: {e}", "Could not check for updates: {e}")),
        };
        let _ = tx.send(message);
        ctx.request_repaint();
    });
    rx
}
