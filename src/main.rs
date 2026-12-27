#![windows_subsystem = "windows"]
#[macro_use]
mod lang;
mod data;
mod ai;
mod editor;
mod update;
use eframe::egui;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::{fs, process::Command, sync::mpsc, thread, time::{Duration, SystemTime}};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const ACCENT: egui::Color32 = egui::Color32::from_rgb(70, 160, 255);
const GREEN: egui::Color32 = egui::Color32::from_rgb(90, 200, 120);
const RED: egui::Color32 = egui::Color32::from_rgb(235, 90, 90);
const IMAGES: [&str; 5] = ["png", "tga", "jpg", "jpeg", "bmp"];

#[derive(Clone)]
struct Job {
    gmod: String, smd: String, phys: String, texture: String, folder: String, name: String, surface: String, addon: String, to_addon: bool, fit: bool, fit_size: f64, kind: usize, anims: Vec<String>,
    offset: [f64; 3], yaw: f64, scale: f64, mass: f64, concave: bool,
}

fn find_gmod() -> String {
    let steam: String = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value("SteamPath"))
        .unwrap_or_else(|_| r"C:\Program Files (x86)\Steam".into());
    let mut libs = vec![steam.clone()];
    if let Ok(vdf) = fs::read_to_string(Path::new(&steam).join("steamapps/libraryfolders.vdf")) {
        for line in vdf.lines() {
            let p: Vec<&str> = line.split('"').collect();
            if p.len() > 3 && p[1] == "path" {
                libs.push(p[3].replace(r"\\", r"\"));
            }
        }
    }
    libs.iter()
        .map(|l| Path::new(l).join("steamapps").join("common").join("GarrysMod"))
        .find(|p| p.is_dir())
        .map(|p| p.display().to_string().replace('/', "\\"))
        .unwrap_or_default()
}

/// Добавляет к ошибке действие и путь.
fn at<T, E: std::fmt::Display>(r: Result<T, E>, what: &str, path: &Path) -> Res<T> {
    r.map_err(|e| format!("{what}: {}\n{e}", path.display()).into())
}

fn clean(s: &str) -> String {
    s.to_lowercase().chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect()
}

/// Ищет рядом с SMD картинку с именем `stem`.
fn image_named(dir: &Path, stem: &str) -> Option<PathBuf> {
    IMAGES.iter().map(|e| dir.join(format!("{stem}.{e}"))).find(|p| p.is_file())
}

/// Масштаб, поворот вокруг Z и сдвиг. Возвращает имена материалов.
fn transform(src: &str, dst: &Path, j: &Job, need_mesh: bool) -> Res<Vec<String>> {
    let text = String::from_utf8_lossy(&at(fs::read(src), crate::lang::tr("Не читается SMD", "Cannot read SMD"), Path::new(src))?).into_owned();
    let a = j.yaw.to_radians();
    let rot = |x: f64, y: f64| (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
    let place = |v: &[f64]| {
        let (x, y) = rot(v[0] * j.scale, v[1] * j.scale);
        [x + j.offset[0], y + j.offset[1], v[2] * j.scale + j.offset[2]]
    };
    let join = |v: &[f64]| v.iter().map(|n| format!("{n:.6}")).collect::<Vec<_>>().join(" ");
    let nums = |p: &[&str]| p.iter().map(|s| s.parse::<f64>()).collect::<Result<Vec<_>, _>>();

    let (mut out, mut materials, mut roots) = (String::new(), Vec::<String>::new(), Vec::new());
    let (mut block, mut left, mut has_mesh) = ("", 0, false);
    for line in text.lines() {
        let key = line.trim();
        let p: Vec<&str> = key.split_whitespace().collect();
        let mut new = line.to_string();
        match key {
            "nodes" | "skeleton" | "triangles" | "vertexanimation" => {
                block = key;
                has_mesh |= key == "triangles";
            }
            "end" => block = "",
            "" => {}
            _ if block == "nodes" => {
                if p.last() == Some(&"-1") {
                    roots.push(p[0].to_string());
                }
            }
            _ if block == "skeleton" && p.len() >= 7 && p[0] != "time" => {
                let v = nums(&p[1..7])?;
                let mut pos = [v[0] * j.scale, v[1] * j.scale, v[2] * j.scale];
                let mut ang = [v[3], v[4], v[5]];
                if roots.iter().any(|r| r == p[0]) {
                    pos = place(&v[0..3]);
                    ang[2] += a;
                }
                new = format!("{} {} {}", p[0], join(&pos), join(&ang));
            }
            _ if block == "triangles" => {
                if left == 0 {
                    let stem = Path::new(key).file_stem().and_then(|s| s.to_str()).unwrap_or("material");
                    let m = stem.replace(['\\', '/', ':', '"'], "_");
                    if !materials.contains(&m) {
                        materials.push(m.clone());
                    }
                    new = m;
                    left = 3;
                } else {
                    if p.len() < 9 {
                        return Err(trf!("Повреждённая строка вершины: {key}", "Damaged vertex line: {key}").into());
                    }
                    let v = nums(&p[1..7])?;
                    let (nx, ny) = rot(v[3], v[4]);
                    new = format!("{} {} {} {}", p[0], join(&place(&v[0..3])),
                        join(&[nx, ny, v[5]]), p[7..].join(" "));
                    left -= 1;
                }
            }
            _ => {}
        }
        out.push_str(&new);
        out.push('\n');
    }
    if need_mesh && !has_mesh {
        return Err(crate::lang::tr("В SMD нет геометрии (блока triangles).", "The SMD has no geometry (no triangles block).").into());
    }
    at(fs::write(dst, out), crate::lang::tr("Не записывается файл", "Cannot write file"), dst)?;
    Ok(materials)
}

/// Картинка -> VTF 7.2 (BGRA8888). Возвращает true, если есть прозрачность.
fn to_vtf(src: &Path, dst: &Path) -> Res<bool> {
    let img = image::open(src)?;
    let pow2 = |n: u32| (1u32 << (n.max(4) as f32).log2().round() as u32).min(2048);
    let (w, h) = (pow2(img.width()), pow2(img.height()));
    let rgba = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3).to_rgba8();
    let alpha = rgba.pixels().any(|p| p[3] < 255);
    let mut d = vec![0u8; 80];
    let mut put = |at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
    put(0, b"VTF\0");
    put(4, &7u32.to_le_bytes());
    put(8, &2u32.to_le_bytes());
    put(12, &80u32.to_le_bytes());
    put(16, &(w as u16).to_le_bytes());
    put(18, &(h as u16).to_le_bytes());
    put(20, &(if alpha { 0x2300u32 } else { 0x300 }).to_le_bytes());
    put(24, &1u16.to_le_bytes()); // кадры
    for at in [32, 36, 40] {
        put(at, &0.5f32.to_le_bytes());
    }
    put(48, &1.0f32.to_le_bytes());
    put(52, &12i32.to_le_bytes()); // BGRA8888
    put(56, &[1]); // один mip-уровень
    put(57, &(-1i32).to_le_bytes()); // без миниатюры
    put(63, &1u16.to_le_bytes()); // глубина
    for p in rgba.pixels() {
        d.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    fs::write(dst, d)?;
    Ok(alpha)
}

/// Путь модели внутри models/ без расширения.
fn rel_path(j: &Job) -> Option<String> {
    let folder = j.folder.replace('\\', "/").split('/').filter(|s| !s.is_empty())
        .map(clean).collect::<Vec<_>>().join("/");
    let name = clean(&j.name);
    (!folder.is_empty() && !name.is_empty()).then(|| format!("{folder}/{name}"))
}

/// Куда в итоге попадут models/ и materials/.
fn output_root(j: &Job) -> PathBuf {
    let game = Path::new(j.gmod.trim().trim_matches('"')).join("garrysmod");
    if j.to_addon { game.join("addons").join(clean(&j.addon)) } else { game }
}

/// Переносит файлы, имя которых начинается с prefix.
fn move_files(from: &Path, to: &Path, prefix: &str) -> Res<()> {
    at(fs::create_dir_all(to), crate::lang::tr("Не создаётся папка", "Cannot create folder"), to)?;
    let entries: Vec<_> = at(fs::read_dir(from), crate::lang::tr("Не читается папка", "Cannot read folder"), from)?.flatten().collect();
    for e in entries {
        let n = e.file_name();
        if e.path().is_file() && n.to_string_lossy().to_lowercase().starts_with(prefix) {
            at(fs::rename(e.path(), to.join(&n)), crate::lang::tr("Не перемещается файл (закройте игру)", "Cannot move file (close the game)"), &e.path())?;
        }
    }
    Ok(())
}

/// Масштаб, при котором наибольшая сторона модели равна target.
fn fit_scale(smd: &str, target: f64) -> Res<f64> {
    let text = String::from_utf8_lossy(&at(fs::read(smd), crate::lang::tr("Не читается SMD", "Cannot read SMD"), Path::new(smd))?).into_owned();
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut inside, mut left) = (false, 0);
    for line in text.lines().map(str::trim) {
        if line == "triangles" {
            inside = true;
        } else if line == "end" {
            inside = false;
        } else if inside && !line.is_empty() {
            if left == 0 {
                left = 3; // строка с материалом
                continue;
            }
            let v: Vec<f64> = line.split_whitespace().skip(1).take(3).filter_map(|n| n.parse().ok()).collect();
            if v.len() == 3 {
                for i in 0..3 {
                    min[i] = f64::min(min[i], v[i]);
                    max[i] = f64::max(max[i], v[i]);
                }
            }
            left -= 1;
        }
    }
    let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
    if size <= 0.0 {
        return Err(crate::lang::tr("Не удалось определить размер модели.", "Could not measure the model.").into());
    }
    Ok(target / size)
}

/// Действие анимации по имени файла.
fn activity(name: &str, kind: usize) -> String {
    let table: &[(&str, &str)] = match kind {
        2 => &[("idle", "ACT_IDLE"), ("walk", "ACT_WALK"), ("run", "ACT_RUN")],
        3 => &[("idle", "ACT_VM_IDLE"), ("draw", "ACT_VM_DRAW"), ("deploy", "ACT_VM_DRAW"), ("reload", "ACT_VM_RELOAD"),
            ("fire", "ACT_VM_PRIMARYATTACK"), ("shoot", "ACT_VM_PRIMARYATTACK")],
        _ => &[],
    };
    table.iter().find(|(key, _)| name.contains(key)).map(|(_, a)| format!(" activity {a} 1")).unwrap_or_default()
}

/// Делит меш ref.smd на части, чтобы каждая укладывалась в предел вершин.
fn split_mesh(work: &Path) -> Res<(String, usize)> {
    const TRIANGLES: usize = 10_000; // не больше 30 000 вершин в части
    let src = work.join("ref.smd");
    let text = at(fs::read_to_string(&src), crate::lang::tr("Не читается SMD", "Cannot read SMD"), &src)?;
    let (head, tail) = text.split_once("triangles\n").ok_or(crate::lang::tr("В SMD нет блока triangles", "The SMD has no triangles block"))?;
    let lines: Vec<&str> = tail.lines().take_while(|l| l.trim() != "end")
        .filter(|l| !l.trim().is_empty()).collect();
    let parts = lines.chunks(TRIANGLES * 4); // материал и три вершины
    let count = parts.len();
    if count > 32 {
        return Err(crate::lang::tr("Модель слишком подробная даже для деления. Уменьшите её в Blender (Decimate).", "The model is too detailed even to split. Reduce it in Blender (Decimate).").into());
    }
    let mut bodies = String::new();
    for (i, part) in parts.enumerate() {
        let file = work.join(format!("ref_{i}.smd"));
        at(fs::write(&file, format!("{head}triangles\n{}\nend\n", part.join("\n"))), crate::lang::tr("Не записывается часть", "Cannot write part"), &file)?;
        bodies += &format!("$body \"part{i}\" \"ref_{i}.smd\"\n");
    }
    Ok((bodies, count))
}

fn build(j: &Job) -> Res<String> {
    let mut j = j.clone();
    for s in [&mut j.gmod, &mut j.smd, &mut j.phys, &mut j.texture] {
        *s = s.trim().trim_matches('"').to_string();
    }
    if j.fit && Path::new(&j.smd).is_file() {
        j.scale = fit_scale(&j.smd, j.fit_size)?;
    }
    let j = &j;
    for (what, p) in [(crate::lang::tr("коллизии", "collision"), &j.phys), (crate::lang::tr("текстуры", "texture"), &j.texture)] {
        if !p.is_empty() && !Path::new(p).is_file() {
            return Err(trf!("Файл {what} не найден: {p}\nОчистите поле или выберите файл заново.", "The {what} file was not found: {p}\nClear the field or choose the file again.").into());
        }
    }
    let root = Path::new(&j.gmod);
    let game = root.join("garrysmod");
    let tool = ["bin/studiomdl.exe", "bin/win64/studiomdl.exe"].iter()
        .map(|p| root.join(p)).find(|p| p.is_file())
        .ok_or(crate::lang::tr("Не найден studiomdl.exe. Укажите папку GarrysMod.", "studiomdl.exe not found. Select the GarrysMod folder."))?;
    if !Path::new(&j.smd).is_file() {
        return Err(crate::lang::tr("Выберите SMD файл модели.", "Choose the model SMD file.").into());
    }
    let rel = rel_path(j).ok_or(crate::lang::tr("Укажите папку и название модели.", "Enter the model folder and name."))?;
    if j.scale <= 0.0 || j.mass <= 0.0 {
        return Err(crate::lang::tr("Масштаб и масса должны быть больше нуля.", "Scale and mass must be above zero.").into());
    }
    let work = game.join("modelsrc/gmodmodelmaker").join(&rel);
    if j.to_addon && clean(&j.addon).is_empty() {
        return Err(crate::lang::tr("Укажите название аддона.", "Enter the addon name.").into());
    }
    let dest = output_root(j);
    let mats = dest.join("materials/models").join(&rel);
    at(fs::create_dir_all(&work), crate::lang::tr("Не создаётся папка", "Cannot create folder"), &work)?;
    at(fs::create_dir_all(&mats), crate::lang::tr("Не создаётся папка", "Cannot create folder"), &mats)?;
    let old_mats = game.join("materials/models").join(&rel);
    if j.to_addon && old_mats.is_dir() {
        move_files(&old_mats, &mats, "")?;
    }

    let materials = transform(&j.smd, &work.join("ref.smd"), j, true)?;
    let phys = if j.phys.is_empty() { &j.smd } else { &j.phys };
    transform(phys, &work.join("phys.smd"), j, true)?;

    let dir = Path::new(&j.smd).parent().unwrap_or(Path::new("."));
    for m in &materials {
        // сначала картинка с именем материала, потом общая
        let source = image_named(dir, m)
            .or_else(|| Some(PathBuf::from(&j.texture)).filter(|p| p.is_file()));
        let vmt = mats.join(format!("{m}.vmt"));
        let (base, alpha) = match source {
            Some(s) => (format!("models/{rel}/{m}"), at(to_vtf(&s, &mats.join(format!("{m}.vtf"))), crate::lang::tr("Ошибка текстуры", "Texture error"), &s)?),
            None if vmt.exists() => continue,
            None => ("models/debug/debugwhite".into(), false),
        };
        let extra = if alpha { "\t\"$alphatest\" \"1\"\n" } else { "" };
        at(fs::write(&vmt, format!(
            "\"VertexLitGeneric\"\n{{\n\t\"$basetexture\" \"{base}\"\n\t\"$model\" \"1\"\n{extra}}}\n")), crate::lang::tr("Не записывается материал", "Cannot write material"), &vmt)?;
    }

    let concave = if j.concave { "\t$concave\n\t$maxconvexpieces 128\n" } else { "" };
    let mut text = format!("$modelname \"{rel}.mdl\"\n$body \"body\" \"ref.smd\"\n$surfaceprop \"{}\"\n$cdmaterials \"models/{rel}/\"\n", j.surface);
    let biped = j.kind == 1 && fs::read_to_string(work.join("ref.smd"))?.contains("ValveBiped.Bip01_Pelvis");
    if j.kind == 0 {
        text += "$staticprop\n";
    }
    if biped {
        text += "$includemodel \"m_anm.mdl\"\n";
    }
    let stem = |p: &String| clean(&Path::new(p).file_stem().unwrap_or_default().to_string_lossy());
    let mut anims = if j.kind == 0 { Vec::new() } else { j.anims.clone() };
    anims.sort_by_key(|p| !stem(p).contains("idle")); // idle должна быть первой
    if !anims.first().is_some_and(|p| stem(p).contains("idle")) {
        let act = ["", "", " activity ACT_IDLE 1", " activity ACT_VM_IDLE 1"][j.kind];
        text += &format!("$sequence \"idle\" \"ref.smd\"{act}\n");
    }
    for (i, p) in anims.iter().enumerate() {
        let name = stem(p);
        transform(p, &work.join(format!("anim{i}.smd")), j, false)?;
        let looped = if ["idle", "walk", "run"].iter().any(|k| name.contains(k)) { " loop" } else { "" };
        text += &format!("$sequence \"{name}\" \"anim{i}.smd\" fps 30{looped}{}\n", activity(&name, j.kind));
    }
    text += &if j.kind == 1 {
        format!("$collisionjoints \"phys.smd\"\n{{\n\t$mass {}\n\t$inertia 10\n\t$damping 0.01\n\t$rotdamping 1.5\n}}\n", j.mass)
    } else {
        format!("$collisionmodel \"phys.smd\"\n{{\n\t$mass {}\n{concave}}}\n", j.mass)
    };
    let qc = work.join("model.qc");
    at(fs::write(&qc, text), crate::lang::tr("Не записывается QC", "Cannot write QC"), &qc)?;

    // Lua: чтобы оружие и модель игрока появились в меню игры
    let id = format!("gmm_{}", clean(&rel));
    let lua = match j.kind {
        3 => Some(("lua/weapons", format!(r#"SWEP.PrintName = "{id}"
SWEP.Category = "GMOD Model maker"
SWEP.Spawnable = true
SWEP.ViewModel = "models/{rel}.mdl"
SWEP.WorldModel = "models/{rel}.mdl"
SWEP.Primary = {{ ClipSize = 30, DefaultClip = 90, Automatic = true, Ammo = "SMG1" }}
SWEP.Secondary = {{ ClipSize = -1, DefaultClip = -1, Automatic = false, Ammo = "none" }}

function SWEP:PrimaryAttack()
    if not self:CanPrimaryAttack() then return end
    self:SetNextPrimaryFire(CurTime() + 0.15)
    self:EmitSound("Weapon_SMG1.Single")
    self:ShootBullet(12, 1, 0.02)
    self:TakePrimaryAmmo(1)
end

function SWEP:Reload()
    self:DefaultReload(ACT_VM_RELOAD)
end
"#))),
        1 if biped => Some(("lua/autorun", format!("player_manager.AddValidModel(\"{id}\", \"models/{rel}.mdl\")\n"))),
        _ => None,
    };
    if let Some((folder, code)) = lua {
        let dir = dest.join(folder);
        at(fs::create_dir_all(&dir), crate::lang::tr("Не создаётся папка", "Cannot create folder"), &dir)?;
        let file = dir.join(format!("{id}.lua"));
        at(fs::write(&file, code), crate::lang::tr("Не записывается Lua", "Cannot write Lua"), &file)?;
    }

    let start = SystemTime::now() - Duration::from_secs(2);
    let run = || -> Res<(bool, String)> {
        let out = at(Command::new(&tool).arg("-game").arg(&game).arg("-nop4").arg(&qc)
            .current_dir(&work).creation_flags(0x0800_0000).output(), crate::lang::tr("Не запускается studiomdl", "Cannot run studiomdl"), &tool)?;
        let log = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        Ok((out.status.success(), log))
    };
    let (mut success, mut log) = run()?;
    if log.to_lowercase().contains("too many verts") {
        let (bodies, count) = split_mesh(&work)?;
        let text = at(fs::read_to_string(&qc), crate::lang::tr("Не читается QC", "Cannot read QC"), &qc)?.replace("$body \"body\" \"ref.smd\"\n", &bodies);
        at(fs::write(&qc, text), crate::lang::tr("Не записывается QC", "Cannot write QC"), &qc)?;
        (success, log) = run()?;
        log = trf!("Вершин было слишком много: модель разделена на части ({count}) и собрана заново.\n{log}", "Too many vertices: the model was split into parts ({count}) and rebuilt.\n{log}");
    }
    let mdl = game.join("models").join(format!("{rel}.mdl"));
    let fresh = fs::metadata(&mdl).and_then(|m| m.modified()).map_or(false, |t| t >= start);
    if !success || !fresh {
        return Err(trf!("{log}\nМодель не создана.", "{log}\nThe model was not created.").into());
    }
    if j.to_addon {
        let target = dest.join("models").join(format!("{rel}.mdl"));
        if let (Some(from), Some(to)) = (mdl.parent(), target.parent()) {
            let name = rel.rsplit('/').next().unwrap_or(&rel);
            move_files(from, to, &format!("{name}."))?;
        }
    }
    Ok(trf!("{log}\nМасштаб: {:.3}\nФайлы в: {}\nГОТОВО. Команда для консоли игры:\ngm_spawn models/{rel}.mdl", "{log}\nScale: {:.3}\nFiles in: {}\nDONE. Game console command:\ngm_spawn models/{rel}.mdl", j.scale, dest.display()))
}

struct App {
    editor: editor::Editor,
    editing: bool,
    updates: Option<mpsc::Receiver<(bool, String)>>,
    version: (bool, String),
    job: Job,
    log: String,
    status: (String, egui::Color32),
    done: Option<(String, PathBuf)>,
    rx: Option<mpsc::Receiver<Result<String, String>>>,
}

impl App {
    /// Всё, что можно определить по выбранному SMD.
    fn pick_smd(&mut self, path: PathBuf) {
        let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let base = stem.trim_end_matches("_reference").trim_end_matches("_ref").to_string();
        let j = &mut self.job;
        j.smd = path.display().to_string();
        j.name = clean(&base);
        j.phys = ["_phys", "_physics", "_collision", "_col"].iter()
            .map(|s| dir.join(format!("{base}{s}.smd"))).find(|p| p.is_file())
            .map(|p| p.display().to_string()).unwrap_or_default();
        let only_image = || -> Option<PathBuf> {
            let found: Vec<PathBuf> = fs::read_dir(&dir).ok()?.flatten().map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str())
                    .is_some_and(|e| IMAGES.contains(&e.to_lowercase().as_str())))
                .collect();
            (found.len() == 1).then(|| found[0].clone())
        };
        j.texture = image_named(&dir, &base).or_else(only_image)
            .map(|p| p.display().to_string()).unwrap_or_default();
    }

    fn start(&mut self, ctx: &egui::Context) {
        let j = &self.job;
        {
            data::set("settings", format!("{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}", j.gmod, j.folder, j.surface, j.mass, j.addon, j.to_addon, j.fit, j.fit_size));
        }
        let (tx, rx) = mpsc::channel();
        let (job, ctx) = (j.clone(), ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(build(&job).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.done = None;
        self.log.clear();
        self.status = (crate::lang::tr("Компиляция…", "Compiling…").into(), ACCENT);
    }
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("GMODModelMaker.cfg"))
}

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).inner_margin(12.0).rounding(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(title).size(15.0).strong());
        ui.add_space(4.0);
        add(ui);
    });
    ui.add_space(8.0);
}

/// Строка выбора файла с отметкой, найден ли он.
fn row(ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(400.0));
    let clicked = ui.button(crate::lang::tr("Обзор…", "Browse…")).clicked();
    if value.is_empty() {
        ui.weak("—");
    } else if Path::new(value.trim().trim_matches('"')).exists() {
        ui.colored_label(GREEN, "✔");
    } else {
        ui.colored_label(RED, "✖").on_hover_text(crate::lang::tr("Файл или папка не найдены", "File or folder not found"));
    }
    ui.end_row();
    clicked
}

fn browse(kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter(kind, extensions).pick_file()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            self.pick_smd(p);
        }
        if let Some(result) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.rx = None;
            match result {
                Ok(log) => {
                    self.log = log;
                    self.done = rel_path(&self.job).map(|rel| {
                        let file = output_root(&self.job).join("models").join(format!("{rel}.mdl"));
                        (rel, file)
                    });
                    self.status = (crate::lang::tr("Модель создана", "Model created").into(), GREEN);
                }
                Err(log) => {
                    self.log = log;
                    self.status = (crate::lang::tr("Ошибка, подробности в журнале", "Error, see the log").into(), RED);
                }
            }
        }
        if let Some(message) = self.updates.as_ref().and_then(|r| r.try_recv().ok()) {
            self.version = message;
            self.updates = None;
        }
        if self.editing {
            if let Some(saved) = self.editor.show(ctx, &self.job.name) {
                self.editing = false;
                if let Some(path) = saved {
                    self.pick_smd(path);
                    (self.job.concave, self.job.fit, self.job.scale, self.job.kind) = (true, false, 1.0, 0);
                    (self.job.offset, self.job.yaw) = ([0.0; 3], 0.0);
                }
            }
            return;
        }
        egui::TopBottomPanel::top("head").show(ctx, |ui| {
            ui.add_space(8.0);
            lang::switch(ui);
            ui.label(egui::RichText::new("GMOD Model maker").size(22.0).strong().color(ACCENT));
            ui.weak(crate::lang::tr("Компиляция SMD в модели Garry's Mod. Файл модели можно перетащить в окно.", "Compiles SMD into Garry's Mod models. You can drop a model file into the window."));
            ui.horizontal(|ui| {
                ui.weak(&self.version.1);
                if self.version.0 && ui.button(crate::lang::tr("Перезапустить", "Restart")).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        if Command::new(exe).spawn().is_ok() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
            });
            ui.add_space(8.0);
        });
        egui::TopBottomPanel::bottom("actions").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = self.rx.is_none() && !self.job.smd.is_empty();
                let button = egui::Button::new(egui::RichText::new(crate::lang::tr("Создать модель", "Create model")).strong().color(egui::Color32::WHITE))
                    .fill(egui::Color32::from_rgb(20, 110, 210))
                    .min_size(egui::vec2(180.0, 34.0));
                if ui.add_enabled(ready, button).clicked() {
                    self.start(ctx);
                }
                if let Some((rel, file)) = &self.done {
                    if ui.button(crate::lang::tr("Копировать команду", "Copy command")).clicked() {
                        ui.output_mut(|o| o.copied_text = format!("gm_spawn models/{rel}.mdl"));
                    }
                    if ui.button(crate::lang::tr("Открыть папку", "Open folder")).clicked() {
                        let path = file.display().to_string().replace('/', "\\");
                        if let Some(dir) = Path::new(&path).parent() {
                            let _ = Command::new("explorer").arg(dir).spawn();
                        }
                    }
                }
                if self.rx.is_some() {
                    ui.spinner();
                }
                ui.colored_label(self.status.1, &self.status.0);
            });
            ui.add_space(8.0);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if ui.button(crate::lang::tr("Создать модель в редакторе", "Create a model in the editor")).clicked() {
                    self.editing = true;
                }
                ui.add_space(8.0);
                section(ui, crate::lang::tr("Исходные файлы", "Source files"), |ui| {
                    egui::Grid::new("files").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
                        if row(ui, crate::lang::tr("Модель SMD", "Model SMD"), &mut self.job.smd) {
                            if let Some(p) = browse("SMD", &["smd"]) {
                                self.pick_smd(p);
                            }
                        }
                        if row(ui, crate::lang::tr("Коллизия", "Collision"), &mut self.job.phys) {
                            if let Some(p) = browse("SMD", &["smd"]) {
                                self.job.phys = p.display().to_string();
                            }
                        }
                        if row(ui, crate::lang::tr("Текстура", "Texture"), &mut self.job.texture) {
                            if let Some(p) = browse(crate::lang::tr("Картинка", "Image"), &IMAGES) {
                                self.job.texture = p.display().to_string();
                            }
                        }
                        if row(ui, "Garry's Mod", &mut self.job.gmod) {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.job.gmod = p.display().to_string();
                            }
                        }
                    });
                });
                let j = &mut self.job;
                section(ui, crate::lang::tr("Тип модели и анимации", "Model type and animations"), |ui| {
                    let kinds = [crate::lang::tr("Предмет", "Prop"), crate::lang::tr("Персонаж (рэгдолл)", "Character (ragdoll)"), crate::lang::tr("Анимированная модель / NPC", "Animated model / NPC"), crate::lang::tr("Оружие", "Weapon")];
                    egui::ComboBox::from_id_salt("kind").width(240.0).selected_text(kinds[j.kind]).show_ui(ui, |ui| {
                        for (i, label) in kinds.iter().enumerate() {
                            ui.selectable_value(&mut j.kind, i, *label);
                        }
                    });
                    if j.kind != 0 {
                        ui.horizontal(|ui| {
                            if ui.button(crate::lang::tr("Добавить анимации…", "Add animations…")).clicked() {
                                if let Some(files) = rfd::FileDialog::new().add_filter("SMD", &["smd"]).pick_files() {
                                    j.anims.extend(files.iter().map(|p| p.display().to_string()));
                                }
                            }
                            if ui.button(crate::lang::tr("Очистить", "Clear")).clicked() {
                                j.anims.clear();
                            }
                        });
                        for a in &j.anims {
                            ui.weak(a);
                        }
                    }
                });
                section(ui, crate::lang::tr("Размещение в игре", "Placement in game"), |ui| {
                    egui::Grid::new("place").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        ui.label(crate::lang::tr("Папка в models/", "Folder in models/"));
                        ui.text_edit_singleline(&mut j.folder);
                        ui.end_row();
                        ui.label(crate::lang::tr("Название", "Name"));
                        ui.text_edit_singleline(&mut j.name);
                        ui.end_row();
                    });
                    if let Some(rel) = rel_path(j) {
                        ui.weak(trf!("Итоговый путь: models/{rel}.mdl", "Final path: models/{rel}.mdl"));
                    }
                    ui.checkbox(&mut j.to_addon, crate::lang::tr("Сразу переместить в addons", "Move to addons right away"));
                    if j.to_addon {
                        ui.horizontal(|ui| {
                            ui.label(crate::lang::tr("Название аддона", "Addon name"));
                            ui.text_edit_singleline(&mut j.addon);
                        });
                        ui.weak(trf!("Папка: garrysmod/addons/{}", "Folder: garrysmod/addons/{}", clean(&j.addon)));
                    }
                });
                section(ui, crate::lang::tr("Геометрия и физика", "Geometry and physics"), |ui| {
                    egui::Grid::new("shape").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        ui.label(crate::lang::tr("Сдвиг X / Y / Z", "Offset X / Y / Z"));
                        ui.horizontal(|ui| {
                            for v in &mut j.offset {
                                ui.add(egui::DragValue::new(v));
                            }
                        });
                        ui.end_row();
                        ui.label(crate::lang::tr("Поворот", "Rotation"));
                        ui.add(egui::DragValue::new(&mut j.yaw).suffix("°"));
                        ui.end_row();
                        ui.label(crate::lang::tr("Масштаб", "Scale"));
                        ui.add_enabled(!j.fit, egui::DragValue::new(&mut j.scale).speed(0.05).range(0.01..=1000.0));
                        ui.end_row();
                        ui.label(crate::lang::tr("Масса", "Mass"));
                        ui.add(egui::DragValue::new(&mut j.mass).range(1.0..=50000.0).suffix(crate::lang::tr(" кг", " kg")));
                        ui.end_row();
                        ui.label(crate::lang::tr("Материал физики", "Physics material"));
                        egui::ComboBox::from_id_salt("surface").selected_text(j.surface.clone()).show_ui(ui, |ui| {
                            for s in ["metal", "wood", "plastic", "concrete", "glass", "rubber", "flesh"] {
                                ui.selectable_value(&mut j.surface, s.to_string(), s);
                            }
                        });
                        ui.end_row();
                    });
                    ui.checkbox(&mut j.fit, crate::lang::tr("Подходящий размер для модели", "Fit the model to a suitable size"));
                    if j.fit {
                        ui.horizontal(|ui| {
                            ui.label(crate::lang::tr("Наибольшая сторона", "Longest side"));
                            ui.add(egui::DragValue::new(&mut j.fit_size).range(1.0..=4096.0).suffix(crate::lang::tr(" ед.", " units")));
                            ui.weak(crate::lang::tr("рост игрока — 72 ед.", "player height is 72 units"));
                        });
                    }
                    ui.checkbox(&mut j.concave, crate::lang::tr("Вогнутая коллизия", "Concave collision"));
                    if ui.button(crate::lang::tr("Сбросить сдвиг, поворот и масштаб", "Reset offset, rotation and scale")).clicked() {
                        (j.offset, j.yaw, j.scale) = ([0.0; 3], 0.0, 1.0);
                    }
                });
                egui::CollapsingHeader::new(crate::lang::tr("Журнал компиляции", "Compile log")).default_open(true).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut self.log.as_str())
                        .font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                });
            });
        });
    }
}

fn main() -> eframe::Result {
    lang::load();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([700.0, 780.0]).with_min_inner_size([640.0, 500.0]),
        ..Default::default()
    };
    let mut job = Job {
        gmod: find_gmod(), smd: String::new(), phys: String::new(), texture: String::new(),
        folder: "mymodels".into(), name: "model".into(), surface: "metal".into(), addon: "my_models".into(), to_addon: false, fit: false, fit_size: 72.0, kind: 0, anims: Vec::new(),
        offset: [0.0; 3], yaw: 0.0, scale: 1.0, mass: 50.0, concave: false,
    };
    if let Some(text) = data::get("settings").or_else(|| config_path().and_then(|p| fs::read_to_string(p).ok())) {
        let v: Vec<&str> = text.lines().collect();
        if v.len() >= 4 {
            if Path::new(v[0]).is_dir() {
                job.gmod = v[0].into();
            }
            job.folder = v[1].into();
            job.surface = v[2].into();
            job.mass = v[3].parse().unwrap_or(50.0);
            if v.len() >= 6 {
                job.addon = v[4].into();
                job.to_addon = v[5] == "true";
            }
            if v.len() >= 8 {
                job.fit = v[6] == "true";
                job.fit_size = v[7].parse().unwrap_or(72.0);
            }
        }
    }
    let app = App { editor: editor::Editor::load(), editing: false, updates: None, version: (false, crate::lang::tr("Проверка обновлений…", "Checking for updates…").into()), job, log: String::new(), status: (crate::lang::tr("Выберите SMD файл", "Choose an SMD file").into(), egui::Color32::GRAY), done: None, rx: None };
    eframe::run_native("GMOD Model maker", options, Box::new(|cc| {
        let mut app = app;
        app.updates = Some(update::start(cc.egui_ctx.clone()));
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.style_mut(|s| {
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            s.visuals.selection.bg_fill = egui::Color32::from_rgb(20, 110, 210);
        });
        Ok(Box::new(app))
    }))
}
