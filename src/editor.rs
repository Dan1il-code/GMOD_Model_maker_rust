//! Простой 3D-редактор: модель собирается из примитивов.
use eframe::egui::{self, Color32, Key, PointerButton, Pos2, Shape, Stroke};
use std::{f32::consts::PI, fs, path::PathBuf};

type V = [f32; 3];
const NAMES: [&str; 4] = ["Куб", "Цилиндр", "Конус", "Сфера"];

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit(a: V) -> V { mul(a, 1.0 / dot(a, a).sqrt().max(1e-9)) }

#[derive(Clone)]
struct Part { kind: usize, pos: V, size: V, rot: V, color: [u8; 3] }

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

/// Разбирает JSON-ответ ИИ в фигуры.
fn parse(text: &str) -> Result<Vec<Part>, String> {
    let (a, b) = text.find('[').zip(text.rfind(']')).filter(|(a, b)| a < b).ok_or("В ответе нет списка фигур")?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&text[a..=b]).map_err(|e| e.to_string())?;
    let triple = |v: &serde_json::Value, d: f64| -> V { [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(d) as f32) };
    let parts: Vec<Part> = list.iter().filter_map(|item| {
        let kind = ["cube", "cylinder", "cone", "sphere"].iter().position(|k| item["kind"].as_str() == Some(*k))?;
        Some(Part {
            kind,
            pos: triple(&item["pos"], 0.0),
            size: triple(&item["size"], 16.0).map(|v| v.abs().clamp(0.5, 2000.0)),
            rot: triple(&item["rot"], 0.0),
            color: triple(&item["color"], 160.0).map(|c| c.clamp(0.0, 255.0) as u8),
        })
    }).take(200).collect();
    if parts.is_empty() {
        return Err("ИИ не вернул ни одной фигуры".into());
    }
    Ok(parts)
}

fn key_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("GMODModelMaker.key"))
}

pub struct Editor {
    local: bool,
    model: String,
    models: Vec<String>,
    prompt: String,
    key: String,
    answer: String,
    previous: Vec<Part>,
    pending: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    parts: Vec<Part>,
    selected: Option<usize>,
    yaw: f32, pitch: f32, dist: f32,
    op: Option<(Key, Part)>,
    error: String,
}

impl Default for Editor {
    fn default() -> Self {
        Editor { local: false, model: String::new(), models: Vec::new(), prompt: String::new(), answer: String::new(), previous: Vec::new(), pending: None,
            key: key_path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default(),
            parts: Vec::new(), selected: None, yaw: -0.9, pitch: 0.5, dist: 200.0, op: None, error: String::new() }
    }
}

impl Editor {
    /// None: работаем дальше. Some(None): закрыть. Some(путь): модель сохранена.
    pub fn show(&mut self, ctx: &egui::Context, name: &str) -> Option<Option<PathBuf>> {
        let mut result = None;
        if let Some(reply) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) {
            self.pending = None;
            self.apply(reply);
        }
        egui::SidePanel::right("parts").min_width(240.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt("panel").show(ui, |ui| {
            ui.heading("Редактор");
            egui::CollapsingHeader::new("AI Model Maker").default_open(true).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.prompt).hint_text("Например: деревянный стул"));
                let mut refresh = false;
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.local, false, "Claude");
                    refresh = ui.radio_value(&mut self.local, true, "Ollama").clicked();
                });
                if self.local {
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("ollama").width(170.0).selected_text(self.model.clone()).show_ui(ui, |ui| {
                            for m in &self.models {
                                ui.selectable_value(&mut self.model, m.clone(), m);
                            }
                        });
                        refresh |= ui.button("⟳").on_hover_text("Обновить список").clicked();
                    });
                } else {
                    ui.add(egui::TextEdit::singleline(&mut self.key).password(true).hint_text("API-ключ Claude"));
                }
                if refresh {
                    match crate::ai::ollama_models() {
                        Ok(models) => {
                            self.error = if models.is_empty() { "В Ollama нет моделей.".into() } else { String::new() };
                            if !models.contains(&self.model) {
                                self.model = models.first().cloned().unwrap_or_default();
                            }
                            self.models = models;
                        }
                        Err(e) => self.error = e,
                    }
                }
                let source = if self.local { &self.model } else { &self.key };
                let ready = self.pending.is_none() && !self.prompt.trim().is_empty() && !source.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Сгенерировать")).clicked() {
                    if let Some(p) = key_path().filter(|_| !self.local) {
                        let _ = fs::write(p, self.key.trim());
                    }
                    self.error = "ИИ думает…".into();
                    self.pending = Some(crate::ai::ask(self.local.then(|| self.model.clone()), self.key.clone(), self.prompt.clone(), ui.ctx().clone()));
                }
                if self.pending.is_some() {
                    ui.spinner();
                }
                ui.weak("Другой ИИ-чат: скопируйте запрос в любой ИИ-чат и вставьте ответ сюда.");
                if ui.button("Копировать запрос").clicked() {
                    let text = format!("{}\n\n{}", crate::ai::SYSTEM, self.prompt);
                    ui.output_mut(|o| o.copied_text = text);
                }
                ui.add(egui::TextEdit::multiline(&mut self.answer).desired_rows(2).hint_text("Ответ ИИ (JSON)"));
                if ui.button("Применить ответ").clicked() {
                    self.apply(Ok(self.answer.clone()));
                }
                if !self.previous.is_empty() && ui.button("Вернуть прошлую модель").clicked() {
                    std::mem::swap(&mut self.parts, &mut self.previous);
                    self.selected = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in NAMES.iter().enumerate() {
                    if ui.button(format!("+ {label}")).clicked() {
                        self.parts.push(Part { kind, pos: [0.0, 0.0, 16.0], size: [32.0; 3], rot: [0.0; 3], color: [160, 160, 170] });
                        self.selected = Some(self.parts.len() - 1);
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                for (i, p) in self.parts.iter().enumerate() {
                    if ui.selectable_label(self.selected == Some(i), format!("{} {}", NAMES[p.kind], i + 1)).clicked() {
                        self.selected = Some(i);
                    }
                }
            });
            if let Some(p) = self.selected.and_then(|i| self.parts.get_mut(i)) {
                for (label, values) in [("Позиция", &mut p.pos), ("Размер", &mut p.size), ("Поворот", &mut p.rot)] {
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
            ui.weak("G двигать, R вращать, S размер\nЩелчок: применить, Esc: отмена\nShift+D копия, Delete удалить\nПравая кнопка: камера, колесо: зум");
            if ui.add_enabled(!self.parts.is_empty(), egui::Button::new("Готово, в компиляцию")).clicked() {
                match self.export(name) {
                    Ok(path) => result = Some(Some(path)),
                    Err(e) => self.error = e.to_string(),
                }
            }
            if ui.button("Назад").clicked() {
                result = Some(None);
            }
            ui.label(&self.error);
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| self.viewport(ui));
        result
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
        let mut faces: Vec<(f32, Vec<Pos2>, Color32, usize)> = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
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
                    faces.push((depth, points, Color32::from_rgb(r, g, b), i));
                }
            }
        }
        faces.sort_by(|a, b| b.0.total_cmp(&a.0));
        let click = resp.interact_pointer_pos().filter(|_| clicked);
        if click.is_some() {
            self.selected = None;
        }
        for (_, points, color, i) in faces {
            if let Some(m) = click {
                let side = |a: Pos2, b: Pos2| (b - a).x * (m - a).y - (b - a).y * (m - a).x;
                let s = [side(points[0], points[1]), side(points[1], points[2]), side(points[2], points[0])];
                if s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0) {
                    self.selected = Some(i);
                }
            }
            let stroke = if self.selected == Some(i) { Stroke::new(1.0, Color32::from_rgb(255, 160, 40)) } else { Stroke::NONE };
            painter.add(Shape::convex_polygon(points, color, stroke));
        }
    }

    /// SMD, коллизия из тех же выпуклых частей и по картинке на каждый цвет.
    fn export(&self, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let name = crate::clean(name);
        let home = std::env::var_os("USERPROFILE").ok_or("Не найдена папка пользователя")?;
        let dir = PathBuf::from(home).join("Documents/GMODModelMaker").join(&name);
        fs::create_dir_all(&dir)?;
        let mut smd = String::from("version 1\nnodes\n0 \"root\" -1\nend\nskeleton\ntime 0\n0 0 0 0 0 0 0\nend\ntriangles\n");
        for part in &self.parts {
            let [r, g, b] = part.color;
            let material = format!("mm_{r:02x}{g:02x}{b:02x}");
            image::RgbaImage::from_pixel(4, 4, image::Rgba([r, g, b, 255])).save(dir.join(format!("{material}.png")))?;
            for t in part.triangles() {
                let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                smd += &format!("{material}\n");
                for p in t {
                    smd += &format!("0 {} {} {} {} {} {} 0 0\n", p[0], p[1], p[2], n[0], n[1], n[2]);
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
