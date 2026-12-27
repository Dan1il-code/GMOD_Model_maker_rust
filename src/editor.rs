//! Простой 3D-редактор: модель собирается из примитивов.
use eframe::egui::{self, Color32, Key, PointerButton, Pos2, Shape, Stroke};
use std::{f32::consts::PI, fs, path::PathBuf};
use crate::ai::{Event, CLAUDE, CUSTOM, OLLAMA, PROVIDERS};
use std::time::Instant;
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}};

type V = [f32; 3];
fn names() -> [&'static str; 4] { [crate::lang::tr("Куб", "Cube"), crate::lang::tr("Цилиндр", "Cylinder"), crate::lang::tr("Конус", "Cone"), crate::lang::tr("Сфера", "Sphere")] }

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit(a: V) -> V { mul(a, 1.0 / dot(a, a).sqrt().max(1e-9)) }

#[derive(Clone)]
struct Part { kind: usize, pos: V, size: V, rot: V, color: [u8; 3], tex: Tex }

impl Part {
    /// Треугольники (против часовой стрелки снаружи): все фигуры строятся вращением профиля.
    fn triangles(&self) -> Vec<[V; 3]> {
        let (profile, n): (Vec<(f32, f32)>, usize) = match self.kind {
            0 => (vec![(0.0, -0.5), (0.7071, -0.5), (0.7071, 0.5), (0.0, 0.5)], 4),
            1 => (vec![(0.0, -0.5), (0.5, -0.5), (0.5, 0.5), (0.0, 0.5)], 16),
            2 => (vec![(0.0, -0.5), (0.5, -0.5), (0.0, 0.5)], 16),
            _ => ((0..=8).map(|k| {
                let a = PI * (k as f32 / 8.0 - 0.5);
                (0.5 * a.cos(), 0.5 * a.sin())
            }).collect(), 16),
        };
        let point = |i: usize, j: usize| {
            let a = 2.0 * PI * j as f32 / n as f32 + if n == 4 { PI / 4.0 } else { 0.0 };
            let (r, z) = profile[i];
            let mut p = [r * a.cos() * self.size[0], r * a.sin() * self.size[1], z * self.size[2]];
            for (axis, deg) in self.rot.iter().enumerate() {
                let (s, c) = deg.to_radians().sin_cos();
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let (x, y) = (p[u], p[v]);
                p[u] = x * c - y * s;
                p[v] = x * s + y * c;
            }
            add(p, self.pos)
        };
        let mut out = Vec::new();
        for i in 0..profile.len() - 1 {
            for j in 0..n {
                let (a, b, c, d) = (point(i, j), point(i, j + 1), point(i + 1, j + 1), point(i + 1, j));
                for t in [[a, b, c], [a, c, d]] {
                    let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    if dot(normal, normal) > 1e-6 {
                        out.push(t);
                    }
                }
            }
        }
        out
    }
}

/// Некоторые модели пишут цвета долями от 0 до 1.
fn rgb(c: V) -> [u8; 3] {
    let k = if c.iter().all(|&v| v <= 1.0) && c.iter().any(|&v| v > 0.0) { 255.0 } else { 1.0 };
    c.map(|v| (v * k).clamp(0.0, 255.0) as u8)
}

fn to_json(parts: &[Part]) -> String {
    let list: Vec<_> = parts.iter().map(|p| {
        let mut item = serde_json::json!({
            "kind": (["cube", "cylinder", "cone", "sphere"][p.kind]), "pos": p.pos, "size": p.size,
            "rot": p.rot, "color": p.color, "total": parts.len()
        });
        if let Some((rows, color2)) = &p.tex {
            item["tex"] = serde_json::json!(rows);
            item["color2"] = serde_json::json!(color2);
        }
        item
    }).collect();
    serde_json::Value::from(list).to_string()
}

/// Узор строками из '0' и '1' и второй цвет.
type Tex = Option<(Vec<String>, [u8; 3])>;

/// Плоская развёртка: текстура повторяется каждые 32 единицы.
fn uv(p: V, n: V) -> (f32, f32) {
    let a = n.map(f32::abs);
    let (u, v) = if a[2] >= a[0] && a[2] >= a[1] { (p[0], p[1]) } else if a[0] >= a[1] { (p[1], p[2]) } else { (p[0], p[2]) };
    (u / 32.0, v / 32.0)
}

impl Part {
    fn material(&self) -> String {
        let [r, g, b] = self.color;
        let base = format!("mm_{r:02x}{g:02x}{b:02x}");
        match &self.tex {
            None => base,
            Some(tex) => {
                let mut hasher = DefaultHasher::new();
                tex.hash(&mut hasher);
                format!("{base}_{:x}", hasher.finish() as u32)
            }
        }
    }

    fn pixels(&self) -> Option<image::RgbaImage> {
        let (rows, color2) = self.tex.as_ref()?;
        Some(image::RgbaImage::from_fn(64, 64, |x, y| {
            let row = rows[y as usize * rows.len() / 64].as_bytes();
            let [r, g, b] = if row[x as usize * row.len() / 64] == b'1' { *color2 } else { self.color };
            image::Rgba([r, g, b, 255])
        }))
    }
}

/// (меньше всего фигур, больше всего, самопроверок)
const QUALITY: [(u32, u32, u8); 4] = [(5, 15, 0), (10, 40, 1), (25, 80, 2), (40, 150, 3)];

/// Что видно без глаз: висящие, слишком тонкие и почти чёрные части.
fn problems(parts: &[Part]) -> String {
    let boxes: Vec<(V, V)> = parts.iter().map(|p| {
        p.triangles().iter().flatten().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), v| {
            ([0, 1, 2].map(|i| lo[i].min(v[i])), [0, 1, 2].map(|i| hi[i].max(v[i])))
        })
    }).collect();
    // опора: всё, что касается земли напрямую или через другие части
    let mut held: Vec<bool> = boxes.iter().map(|b| b.0[2] <= 1.0).collect();
    for _ in 0..boxes.len() {
        for i in 0..boxes.len() {
            let touches = |j: usize| (0..3).all(|a| boxes[i].0[a] <= boxes[j].1[a] + 0.5 && boxes[j].0[a] <= boxes[i].1[a] + 0.5);
            if !held[i] && (0..boxes.len()).any(|j| held[j] && touches(j)) {
                held[i] = true;
            }
        }
    }
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if !held[i] { out += &format!("item {i} floats in the air\n"); }
        if boxes[i].0[2] < -1.0 { out += &format!("item {i} goes below the ground\n"); }
        if p.size.iter().any(|&v| v < 2.0) { out += &format!("item {i} is too thin\n"); }
        if p.color.iter().all(|&v| v < 30) { out += &format!("item {i} is almost black\n"); }
    }
    if out.is_empty() { "none".into() } else { out }
}

/// Разбирает JSON-ответ ИИ в фигуры.
fn parse(text: &str) -> Result<Vec<Part>, String> {
    let (a, b) = text.find('[').zip(text.rfind(']')).filter(|(a, b)| a < b).ok_or(crate::lang::tr("В ответе нет списка фигур", "No list of shapes in the reply"))?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&text[a..=b]).map_err(|e| e.to_string())?;
    let triple = |v: &serde_json::Value, d: f64| -> V { [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(d) as f32) };
    let parts: Vec<Part> = list.iter().filter_map(|item| {
        let kind = ["cube", "cylinder", "cone", "sphere"].iter().position(|k| item["kind"].as_str() == Some(*k))?;
        Some(Part {
            kind,
            pos: triple(&item["pos"], 0.0),
            size: triple(&item["size"], 16.0).map(|v| v.abs().clamp(0.5, 2000.0)),
            rot: triple(&item["rot"], 0.0),
            color: rgb(triple(&item["color"], 160.0)),
            tex: item["tex"].as_array().map(|rows| rows.iter().filter_map(|r| r.as_str()).filter(|r| !r.is_empty())
                    .take(16).map(String::from).collect::<Vec<_>>())
                .filter(|rows| !rows.is_empty()).map(|rows| (rows, rgb(triple(&item["color2"], 60.0)))),
        })
    }).take(200).collect();
    if parts.is_empty() {
        return Err(crate::lang::tr("ИИ не вернул ни одной фигуры", "The AI returned no shapes").into());
    }
    Ok(parts)
}

fn key_path(provider: usize) -> Option<PathBuf> {
    let file = if provider == CLAUDE { "GMODModelMaker.key".into() } else { format!("GMODModelMaker.{}.key", PROVIDERS[provider].1) };
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(file))
}

fn load_key(provider: usize) -> String {
    key_path(provider).and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default()
}

pub struct Editor {
    paid: bool,
    provider: usize,
    url: String,
    model: String,
    models: Vec<String>,
    prompt: String,
    key: String,
    answer: String,
    previous: Vec<Part>,
    pending: Option<std::sync::mpsc::Receiver<Event>>,
    stream: String,
    started: Instant,
    task: String,
    checks: u8,
    saved: String,
    quality: usize,
    textures: bool,
    image: Option<(String, String)>,
    cache: HashMap<String, egui::TextureHandle>,
    checks_left: u8,
    draft: Vec<Part>,
    parts: Vec<Part>,
    selected: Option<usize>,
    yaw: f32, pitch: f32, dist: f32,
    op: Option<(Key, Part)>,
    error: String,
}

impl Default for Editor {
    fn default() -> Self {
        Editor { paid: false, provider: OLLAMA, url: String::new(), model: String::new(), models: Vec::new(), prompt: String::new(), answer: String::new(), previous: Vec::new(), pending: None, stream: String::new(), started: Instant::now(), task: String::new(), saved: String::new(), checks: 1, quality: 1, textures: true, image: None, cache: HashMap::new(), checks_left: 0, draft: Vec::new(),
            key: load_key(OLLAMA),
            parts: Vec::new(), selected: None, yaw: -0.9, pitch: 0.5, dist: 200.0, op: None, error: String::new() }
    }
}

impl Editor {
    /// None: работаем дальше. Some(None): закрыть. Some(путь): модель сохранена.
    pub fn show(&mut self, ctx: &egui::Context, name: &str) -> Option<Option<PathBuf>> {
        let mut result = None;
        self.poll(ctx);
        egui::SidePanel::right("parts").min_width(240.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt("panel").show(ui, |ui| {
            crate::lang::switch(ui);
            ui.heading(crate::lang::tr("Редактор", "Editor"));
            egui::CollapsingHeader::new("AI Model Maker").default_open(true).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.prompt).hint_text(crate::lang::tr("Например: деревянный стул", "For example: a wooden chair")));
                let mut refresh = false;
                let (old, was_paid) = (self.provider, self.paid);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.paid, false, crate::lang::tr("Бесплатные", "Free"));
                    ui.radio_value(&mut self.paid, true, crate::lang::tr("Платные", "Paid"));
                });
                let list: &[usize] = if self.paid { &[0, 2, 3, 4, 8] } else { &[1, 4, 5, 6, 7, 8] };
                if !list.contains(&self.provider) {
                    self.provider = list[0];
                }
                if was_paid != self.paid {
                    self.model.clear();
                    self.models.clear();
                }
                let title = |i: usize| if i == CUSTOM { crate::lang::tr("Свой адрес", "Custom URL") } else { PROVIDERS[i].0 };
                egui::ComboBox::from_id_salt("provider").width(200.0).selected_text(title(self.provider)).show_ui(ui, |ui| {
                    for &i in list {
                        ui.selectable_value(&mut self.provider, i, title(i));
                    }
                });
                if old != self.provider {
                    // у каждого сервиса свой ключ
                    self.key = load_key(self.provider);
                    self.url = PROVIDERS[self.provider].2.into();
                    self.model.clear();
                    self.models.clear();
                    self.error.clear();
                    refresh = self.provider == OLLAMA;
                }
                if self.provider == CUSTOM {
                    ui.add(egui::TextEdit::singleline(&mut self.url).hint_text("http://127.0.0.1:1234/v1"));
                }
                if self.provider != OLLAMA {
                    ui.add(egui::TextEdit::singleline(&mut self.key).password(true).hint_text(crate::lang::tr("API-ключ", "API key")));
                }
                if self.provider != CLAUDE {
                    ui.add(egui::TextEdit::singleline(&mut self.model).hint_text(crate::lang::tr("Название модели", "Model name")));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("model").width(170.0).selected_text(crate::lang::tr("Список моделей", "Model list")).show_ui(ui, |ui| {
                            for m in &self.models {
                                ui.selectable_value(&mut self.model, m.clone(), m);
                            }
                        });
                        refresh |= ui.button("⟳").on_hover_text(crate::lang::tr("Загрузить список", "Load list")).clicked();
                    });
                }
                let url = if self.provider == CUSTOM || !self.url.is_empty() { self.url.clone() } else { PROVIDERS[self.provider].2.into() };
                if refresh {
                    match crate::ai::models(self.provider, &url, &self.key) {
                        Ok(mut models) => {
                            if self.provider == 4 {
                                models.retain(|m| m.ends_with(":free") != self.paid);
                            }
                            self.error = if models.is_empty() { crate::lang::tr("Список моделей пуст.", "The model list is empty.").into() } else { String::new() };
                            if self.model.is_empty() && self.provider == OLLAMA {
                                self.model = models.first().cloned().unwrap_or_default();
                            }
                            self.models = models;
                        }
                        Err(e) => self.error = e,
                    }
                }
                let has_key = !self.key.trim().is_empty() || self.provider == OLLAMA || self.provider == CUSTOM;
                let has_model = self.provider == CLAUDE || (!self.model.trim().is_empty() && (self.paid || self.provider != 4 || self.model.trim().ends_with(":free")));
                let ready = self.pending.is_none() && (!self.prompt.trim().is_empty() || self.image.is_some()) && has_key && has_model && !url.is_empty();
                ui.horizontal(|ui| {
                    ui.label(crate::lang::tr("Качество:", "Quality:"));
                    let names = [crate::lang::tr("Быстро", "Fast"), crate::lang::tr("Стандартно", "Standard"),
                        crate::lang::tr("Долго", "Long"), crate::lang::tr("Качественно", "Best quality")];
                    egui::ComboBox::from_id_salt("quality").selected_text(names[self.quality]).show_ui(ui, |ui| {
                        for (i, label) in names.iter().enumerate() {
                            ui.selectable_value(&mut self.quality, i, *label);
                        }
                    });
                });
                ui.checkbox(&mut self.textures, crate::lang::tr("ИИ делает текстуры", "AI makes textures"));
                ui.horizontal(|ui| {
                    if ui.button(crate::lang::tr("Прикрепить картинку…", "Attach image…")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "bmp"]).pick_file() {
                            match crate::ai::encode(&p) {
                                Ok(data) => self.image = Some((p.display().to_string(), data)),
                                Err(e) => self.error = e,
                            }
                        }
                    }
                    if self.image.is_some() && ui.button("✖").clicked() {
                        self.image = None;
                    }
                });
                if let Some((name, _)) = &self.image {
                    ui.weak(name);
                    ui.weak(crate::lang::tr("Нужна vision-модель (VL).", "A vision (VL) model is required."));
                }
                let mut request = None;
                if ui.add_enabled(ready, egui::Button::new(crate::lang::tr("Сгенерировать новую", "Generate new"))).clicked() {
                    self.task = self.prompt.clone();
                    request = Some(self.prompt.clone());
                }
                if ui.add_enabled(ready && !self.parts.is_empty(), egui::Button::new(crate::lang::tr("Изменить текущую", "Change current"))).on_hover_text(crate::lang::tr("Например: покрась ножки в красный", "For example: paint the legs red")).clicked() {
                    self.task = self.prompt.clone();
                    request = Some(format!("Current model:\n{}\nChange request: {}\nReturn the full updated array, keep everything else as it is.",
                        to_json(&self.parts), self.prompt));
                }
                if let Some(request) = request {
                    if let Some(p) = key_path(self.provider).filter(|_| !self.key.trim().is_empty()) {
                        let _ = fs::write(p, self.key.trim());
                    }
                    self.previous = std::mem::take(&mut self.parts);
                    self.draft.clear();
                    self.checks = QUALITY[self.quality].2;
                    self.checks_left = self.checks;
                    self.selected = None;
                    self.op = None;
                    self.send(request, ui.ctx());
                }
                if self.pending.is_some() && ui.button(crate::lang::tr("Отмена", "Cancel")).clicked() {
                    self.pending = None;
                    self.parts = if self.draft.is_empty() { self.previous.clone() } else { self.draft.clone() };
                }
                ui.weak(crate::lang::tr("Другой ИИ-чат: скопируйте запрос в любой ИИ-чат и вставьте ответ сюда.", "Other AI chat: copy the prompt into any AI chat and paste the reply here."));
                if ui.button(crate::lang::tr("Копировать запрос", "Copy prompt")).clicked() {
                    let text = format!("{}\n\n{}", crate::ai::SYSTEM, self.prompt);
                    ui.output_mut(|o| o.copied_text = text);
                }
                ui.add(egui::TextEdit::multiline(&mut self.answer).desired_rows(2).hint_text(crate::lang::tr("Ответ ИИ (JSON)", "AI reply (JSON)")));
                if ui.button(crate::lang::tr("Применить ответ", "Apply reply")).clicked() {
                    self.apply(Ok(self.answer.clone()));
                }
                if self.pending.is_none() && !self.previous.is_empty() && ui.button(crate::lang::tr("Вернуть прошлую модель", "Restore previous model")).clicked() {
                    std::mem::swap(&mut self.parts, &mut self.previous);
                    self.selected = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in names().iter().enumerate() {
                    if ui.button(format!("+ {label}")).clicked() {
                        self.parts.push(Part { kind, pos: [0.0, 0.0, 16.0], size: [32.0; 3], rot: [0.0; 3], color: [160, 160, 170], tex: None });
                        self.selected = Some(self.parts.len() - 1);
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                for (i, p) in self.parts.iter().enumerate() {
                    if ui.selectable_label(self.selected == Some(i), format!("{} {}", names()[p.kind], i + 1)).clicked() {
                        self.selected = Some(i);
                    }
                }
            });
            if let Some(p) = self.selected.and_then(|i| self.parts.get_mut(i)) {
                for (label, values) in [(crate::lang::tr("Позиция", "Position"), &mut p.pos), (crate::lang::tr("Размер", "Size"), &mut p.size), (crate::lang::tr("Поворот", "Rotation"), &mut p.rot)] {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        for v in values {
                            ui.add(egui::DragValue::new(v));
                        }
                    });
                }
                p.size = p.size.map(|v| v.max(0.5));
                ui.color_edit_button_srgb(&mut p.color);
            }
            ui.separator();
            ui.weak(crate::lang::tr("G двигать, R вращать, S размер\nЩелчок: применить, Esc: отмена\nShift+D копия, Delete удалить\nПравая кнопка: камера, колесо: зум", "G move, R rotate, S scale\nClick: apply, Esc: cancel\nShift+D copy, Delete remove\nRight button: camera, wheel: zoom"));
            if ui.add_enabled(self.pending.is_none() && !self.parts.is_empty(), egui::Button::new(crate::lang::tr("Готово, в компиляцию", "Done, send to compiler"))).clicked() {
                match self.export(name) {
                    Ok(path) => result = Some(Some(path)),
                    Err(e) => self.error = e.to_string(),
                }
            }
            if ui.button(crate::lang::tr("Назад", "Back")).clicked() {
                result = Some(None);
            }
            ui.label(&self.error);
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.pending.is_some() {
                self.progress(ui);
            }
            self.viewport(ui);
        });
        self.persist(ctx);
        result
    }

    /// Забирает новые куски ответа и достраивает модель из готовых фигур.
    /// Редактор с тем, что было в прошлый раз.
    pub fn load() -> Self {
        let mut editor = Self::default();
        let Some(v) = crate::data::get("editor").and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
            return editor;
        };
        let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
        editor.parts = parse(&text("parts")).unwrap_or_default();
        editor.provider = (v["provider"].as_u64().unwrap_or(OLLAMA as u64) as usize).min(PROVIDERS.len() - 1);
        editor.paid = v["paid"].as_bool().unwrap_or(false);
        editor.quality = (v["quality"].as_u64().unwrap_or(1) as usize).min(3);
        editor.textures = v["textures"].as_bool().unwrap_or(true);
        editor.model = text("model");
        editor.url = text("url");
        editor.prompt = text("prompt");
        editor.key = load_key(editor.provider);
        editor
    }

    /// Сохраняет изменения, когда мышь отпущена и ИИ не работает.
    fn persist(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let snapshot = serde_json::json!({
            "parts": to_json(&self.parts), "provider": self.provider, "paid": self.paid, "model": self.model,
            "url": self.url, "quality": self.quality, "textures": self.textures, "prompt": self.prompt
        }).to_string();
        if snapshot != self.saved {
            crate::data::set("editor", snapshot.clone());
            self.saved = snapshot;
        }
    }

    fn send(&mut self, request: String, ctx: &egui::Context) {
        let url = if self.url.is_empty() { PROVIDERS[self.provider].2.into() } else { self.url.clone() };
        self.stream.clear();
        self.error.clear();
        self.started = Instant::now();
        let (low, high, _) = QUALITY[self.quality];
        let mut request = format!("{request}\nUse {low} to {high} parts.");
        if self.textures {
            request += " Texture the parts where it helps: add \"color2\":[r,g,b] and \"tex\": 8 to 16 equal-length strings of '0' (color) and '1' (color2) drawing wood grain, bricks, fabric, buttons and so on. A texture repeats every 32 units.";
        }
        if self.image.is_some() {
            request += " Recreate the object shown in the attached image.";
        }
        self.pending = Some(crate::ai::ask(self.provider, url, self.model.trim().to_string(),
            self.key.clone(), request, self.image.as_ref().map(|i| i.1.clone()), ctx.clone()));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        let mut end = None;
        while let Ok(event) = rx.try_recv() {
            match event {
                Event::Piece(text) => self.stream.push_str(&text),
                Event::Done => end = Some(Ok(())),
                Event::Fail(e) => end = Some(Err(e)),
            }
        }
        if let Some(cut) = self.stream.rfind('}') {
            if let Ok(parts) = parse(&format!("{}]", &self.stream[..=cut])) {
                self.parts = parts;
            }
        }
        if let Some(end) = end {
            self.pending = None;
            match end.and_then(|()| parse(&self.stream)) {
                Ok(parts) => {
                    self.error = trf!("Готово: 100%, фигур: {}", "Done: 100%, shapes: {}", parts.len());
                    self.parts = parts;
                    if self.checks_left > 0 {
                        // показываем ИИ его же работу и найденные проблемы
                        self.checks_left -= 1;
                        self.draft = self.parts.clone();
                        let request = format!("Task: {}\nYour model:\n{}\nAutomatic checks found:\n{}\nRe-check it critically: does it really look like the task, is any piece missing or misplaced, are proportions and colors right? Return the full corrected array.",
                            self.task, to_json(&self.draft), problems(&self.draft));
                        self.send(request, ctx);
                    }
                }
                Err(e) => {
                    self.parts = if self.draft.is_empty() { self.previous.clone() } else { self.draft.clone() };
                    self.error = e;
                }
            }
        }
    }

    fn progress(&self, ui: &mut egui::Ui) {
        // ИИ сам сообщает в "total", сколько фигур задумал
        let total = self.stream.split("\"total\"").nth(1).and_then(|t| {
            t.trim_start_matches([':', ' ', '\n']).split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok()
        }).filter(|&t| t > 0);
        let (done, secs) = (self.parts.len(), self.started.elapsed().as_secs());
        let (value, text) = match total {
            Some(total) => {
                let value = (done as f32 / total as f32).min(0.99);
                (value, trf!("{}% · фигур {done} из {total} · {secs} с", "{}% · shapes {done} of {total} · {secs} s", (value * 100.0) as u32))
            }
            None => (0.0, trf!("ИИ думает… {secs} с", "AI is thinking… {secs} s")),
        };
        let stage = if self.draft.is_empty() { crate::lang::tr("Создание", "Creating") } else { crate::lang::tr("Самопроверка", "Self-check") };
        ui.add(egui::ProgressBar::new(value).text(format!("{stage}: {text}")).animate(true));
        if let Some(part) = self.parts.last() {
            ui.weak(trf!("Добавлено: {}", "Added: {}", names()[part.kind]));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// Заменяет модель ответом ИИ, старую оставляет для отката.
    fn apply(&mut self, reply: Result<String, String>) {
        match reply.and_then(|text| parse(&text)) {
            Ok(parts) => {
                self.previous = std::mem::replace(&mut self.parts, parts);
                self.selected = None;
                self.op = None;
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let delta = ctx.input(|i| i.pointer.delta());
        if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
            self.yaw -= delta.x * 0.01;
            self.pitch = (self.pitch + delta.y * 0.01).clamp(-1.5, 1.5);
        }
        if resp.hovered() {
            self.dist = (self.dist - ctx.input(|i| i.raw_scroll_delta.y) * 0.3).clamp(20.0, 2000.0);
        }
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let forward = [-cp * cy, -cp * sy, -sp];
        let right = [-sy, cy, 0.0];
        let up = cross(right, forward);
        let eye = sub([0.0, 0.0, 24.0], mul(forward, self.dist));
        let focal = resp.rect.height() * 1.2;
        let project = |p: V| {
            let v = sub(p, eye);
            let z = dot(v, forward);
            (z > 1.0).then(|| resp.rect.center() + egui::vec2(dot(v, right), -dot(v, up)) * (focal / z))
        };

        // горячие клавиши
        if !ctx.wants_keyboard_input() {
            let pressed = |k| ctx.input(|i| i.key_pressed(k));
            if let Some(i) = self.selected.filter(|&i| i < self.parts.len()) {
                if self.op.is_none() {
                    for k in [Key::G, Key::R, Key::S] {
                        if pressed(k) {
                            self.op = Some((k, self.parts[i].clone()));
                        }
                    }
                    if pressed(Key::D) && ctx.input(|i| i.modifiers.shift) {
                        self.parts.push(self.parts[i].clone());
                        self.selected = Some(self.parts.len() - 1);
                        self.op = Some((Key::G, self.parts[i].clone()));
                    } else if pressed(Key::Delete) {
                        self.parts.remove(i);
                        self.selected = None;
                    }
                }
            }
        }
        let mut clicked = resp.clicked();
        if let (Some((key, backup)), Some(i)) = (self.op.clone(), self.selected) {
            let p = &mut self.parts[i];
            match key {
                Key::G => p.pos = add(p.pos, mul(sub(mul(right, delta.x), mul(up, delta.y)), self.dist / focal)),
                Key::R => p.rot[2] += delta.x * 0.5,
                _ => p.size = mul(p.size, (1.0 + delta.x * 0.005).max(0.1)),
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                *p = backup;
                self.op = None;
            } else if clicked {
                self.op = None;
                clicked = false;
            }
        }

        painter.rect_filled(resp.rect, 0.0, Color32::from_gray(45));
        for k in -8..=8 {
            let t = k as f32 * 16.0;
            for (a, b) in [([t, -128.0, 0.0], [t, 128.0, 0.0]), ([-128.0, t, 0.0], [128.0, t, 0.0])] {
                if let (Some(a), Some(b)) = (project(a), project(b)) {
                    painter.line_segment([a, b], Stroke::new(1.0, Color32::from_gray(if k == 0 { 120 } else { 70 })));
                }
            }
        }
        let mut faces: Vec<(f32, Vec<Pos2>, Color32, usize, Option<(egui::TextureId, [Pos2; 3])>)> = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            let texture = part.tex.is_some().then(|| {
                let key = part.material();
                self.cache.entry(key.clone()).or_insert_with(|| {
                    let pixels = part.pixels().unwrap_or_else(|| image::RgbaImage::new(64, 64));
                    let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], pixels.as_raw());
                    ctx.load_texture(key, image, egui::TextureOptions {
                        magnification: egui::TextureFilter::Nearest,
                        wrap_mode: egui::TextureWrapMode::Repeat,
                        ..Default::default()
                    })
                }).id()
            });
            for t in part.triangles() {
                let normal = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                if dot(normal, sub(t[0], eye)) >= 0.0 {
                    continue;
                }
                let points: Vec<Pos2> = t.iter().filter_map(|&p| project(p)).collect();
                if points.len() == 3 {
                    let light = 0.45 + 0.55 * dot(normal, unit([0.4, -0.5, 0.8])).max(0.0);
                    let [r, g, b] = part.color.map(|c| (c as f32 * light) as u8);
                    let depth = dot(sub(mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0), eye), forward);
                    let mapped = texture.map(|id| (id, t.map(|p| {
                        let (u, v) = uv(p, normal);
                        egui::pos2(u, v)
                    })));
                    let color = if mapped.is_some() { Color32::from_gray((light * 255.0) as u8) } else { Color32::from_rgb(r, g, b) };
                    faces.push((depth, points, color, i, mapped));
                }
            }
        }
        faces.sort_by(|a, b| b.0.total_cmp(&a.0));
        let click = resp.interact_pointer_pos().filter(|_| clicked);
        if click.is_some() {
            self.selected = None;
        }
        for (_, points, color, i, mapped) in faces {
            if let Some(m) = click {
                let side = |a: Pos2, b: Pos2| (b - a).x * (m - a).y - (b - a).y * (m - a).x;
                let s = [side(points[0], points[1]), side(points[1], points[2]), side(points[2], points[0])];
                if s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0) {
                    self.selected = Some(i);
                }
            }
            let stroke = if self.selected == Some(i) { Stroke::new(1.0, Color32::from_rgb(255, 160, 40)) } else { Stroke::NONE };
            if let Some((id, uvs)) = mapped {
                let mut mesh = egui::Mesh::with_texture(id);
                for k in 0..3 {
                    mesh.vertices.push(egui::epaint::Vertex { pos: points[k], uv: uvs[k], color });
                }
                mesh.add_triangle(0, 1, 2);
                painter.add(Shape::mesh(mesh));
                painter.add(Shape::closed_line(points, stroke));
            } else {
                painter.add(Shape::convex_polygon(points, color, stroke));
            }
        }
    }

    /// SMD, коллизия из тех же выпуклых частей и по картинке на каждый цвет.
    fn export(&self, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let name = crate::clean(name);
        let home = std::env::var_os("USERPROFILE").ok_or(crate::lang::tr("Не найдена папка пользователя", "User folder not found"))?;
        let dir = PathBuf::from(home).join("Documents/GMODModelMaker").join(&name);
        fs::create_dir_all(&dir)?;
        let mut smd = String::from("version 1\nnodes\n0 \"root\" -1\nend\nskeleton\ntime 0\n0 0 0 0 0 0 0\nend\ntriangles\n");
        for part in &self.parts {
            let material = part.material();
            let [r, g, b] = part.color;
            part.pixels().unwrap_or_else(|| image::RgbaImage::from_pixel(4, 4, image::Rgba([r, g, b, 255])))
                .save(dir.join(format!("{material}.png")))?;
            for t in part.triangles() {
                let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                smd += &format!("{material}\n");
                for p in t {
                    let (u, v) = uv(p, n);
                    smd += &format!("0 {} {} {} {} {} {} {u} {v}\n", p[0], p[1], p[2], n[0], n[1], n[2]);
                }
            }
        }
        smd += "end\n";
        fs::write(dir.join(format!("{name}_phys.smd")), &smd)?;
        let path = dir.join(format!("{name}.smd"));
        fs::write(&path, smd)?;
        Ok(path)
    }
}
