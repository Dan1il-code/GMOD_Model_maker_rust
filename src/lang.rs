//! Язык интерфейса: русский или английский.
use std::{fs, path::PathBuf, sync::atomic::{AtomicBool, Ordering}};

static EN: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool { EN.load(Ordering::Relaxed) }

pub fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { ru }
}

/// format! на выбранном языке.
macro_rules! trf {
    ($ru:literal, $en:literal $($rest:tt)*) => {
        if crate::lang::english() { format!($en $($rest)*) } else { format!($ru $($rest)*) }
    };
}

fn file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("GMODModelMaker.lang"))
}

pub fn load() {
    let saved = file().and_then(|p| fs::read_to_string(p).ok());
    EN.store(saved.as_deref() == Some("en"), Ordering::Relaxed);
}

pub fn switch(ui: &mut eframe::egui::Ui) {
    ui.horizontal(|ui| {
        for (label, en) in [("Русский", false), ("English", true)] {
            if ui.selectable_label(english() == en, label).clicked() {
                EN.store(en, Ordering::Relaxed);
                if let Some(p) = file() {
                    let _ = fs::write(p, if en { "en" } else { "ru" });
                }
            }
        }
    });
}
