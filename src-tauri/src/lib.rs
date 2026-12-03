use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

// ============ КАТЕГОРИИ ============
const EMPTY: &str = "Empty"; // пустые файлы (0 байт)
const EMPTY_DIRS: &str = "Empty folders"; // пустые папки
const OTHER: &str = "Other"; // незнакомые расширения
const DUPLICATES: &str = "Duplicates"; // точные копии уже разложенных файлов

// Папки внутри PetSorted, которые питомец проверяет на «чужие» файлы
const CATEGORIES: &[&str] = &[
    "Documents", "Images", "Archives", "Installers", "Video", "Music", "Code", "Fonts",
    "Torrents", OTHER, EMPTY,
];

// Хочешь добавить тип файла? Допиши его сюда.
fn category_for(ext: &str) -> Option<&'static str> {
    match ext {
        "pdf" | "doc" | "docx" | "txt" | "odt" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx"
        | "csv" | "md" | "epub" | "djvu" | "fb2" | "ods" | "odp" => Some("Documents"),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "avif" | "tif"
        | "tiff" | "ico" | "psd" | "raw" => Some("Images"),
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" => Some("Archives"),
        "exe" | "msi" | "msix" | "appx" | "apk" | "iso" | "dmg" => Some("Installers"),
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" => Some("Video"),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => Some("Music"),
        "py" | "js" | "ts" | "rs" | "c" | "cpp" | "h" | "cs" | "java" | "go" | "html"
        | "css" | "json" | "xml" | "yml" | "yaml" | "toml" | "sql" | "ipynb" => Some("Code"),
        "ttf" | "otf" | "woff" | "woff2" => Some("Fonts"),
        "torrent" => Some("Torrents"),
        _ => None,
    }
}

// Эти файлы питомец НИКОГДА не трогает: ярлыки, скрипты-запускалки,
// недокачанные загрузки и временные файлы.
const SKIP_EXT: &[&str] = &[
    "lnk", "url", "website", "appref-ms", "ini", "bat", "cmd", "ps1", "tmp", "crdownload",
    "part", "partial", "download", "opdownload", "!ut", "aria2",
];
const SKIP_NAMES: &[&str] = &["desktop.ini", "thumbs.db", ".ds_store"];

// ============ НАСТРОЙКИ ============
// Файл settings.json в папке данных приложения (%APPDATA%\com.tente.desktop-pet).
// Создаётся автоматически при первом запуске; после правки перезапусти питомца.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    /// Папки, где питомец наводит порядок (по умолчанию Рабочий стол и Загрузки)
    watch_dirs: Vec<String>,
    /// Куда раскладывать
    sorted_root: String,
    /// Незнакомые расширения -> Other (иначе оставлять на месте)
    sort_unknown: bool,
    /// Перекладывать файлы, лежащие в PetSorted не в своей папке
    tidy_sorted: bool,
    /// Точные копии уже разложенных файлов -> Duplicates
    detect_duplicates: bool,
    /// Пустые папки -> Empty folders
    move_empty_dirs: bool,
    /// Не трогать файлы моложе стольких секунд (вдруг ещё скачиваются)
    min_age_secs: u64,
    /// Пустые файлы и папки ждут дольше: их часто создают, чтобы сразу переименовать
    empty_min_age_secs: u64,
    /// true = только показывать, файлы НЕ трогать
    dry_run: bool,
    /// Имена файлов или расширения, которые трогать нельзя, напр. ["todo.txt", "pdf"]
    ignore: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let watch_dirs = [dirs::desktop_dir(), dirs::download_dir()]
            .into_iter()
            .flatten()
            .map(|d| d.to_string_lossy().to_string())
            .collect();
        let sorted_root = dirs::document_dir()
            .map(|d| d.join("PetSorted"))
            .unwrap_or_else(|| PathBuf::from("PetSorted"))
            .to_string_lossy()
            .to_string();
        Settings {
            watch_dirs,
            sorted_root,
            sort_unknown: true,
            tidy_sorted: true,
            detect_duplicates: true,
            move_empty_dirs: true,
            min_age_secs: 10,
            empty_min_age_secs: 600,
            dry_run: false,
            ignore: Vec::new(),
        }
    }
}

fn data_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(name))
}

fn load_settings(app: &AppHandle) -> Settings {
    let Ok(path) = data_file(app, "settings.json") else {
        return Settings::default();
    };
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            // Файл испорчен: работаем по умолчанию, но файл пользователя не перезаписываем
            eprintln!("settings.json не читается ({e}), использую настройки по умолчанию");
            Settings::default()
        }),
        Err(_) => {
            let s = Settings::default();
            if let Ok(text) = serde_json::to_string_pretty(&s) {
                let _ = fs::write(&path, text);
            }
            s
        }
    }
}

// ============ ТИПЫ ДАННЫХ ============
#[derive(Serialize, Deserialize, Clone)]
struct MoveRecord {
    from: String,
    to: String,
    time: u64,
    /// Все файлы одной уборки имеют общий batch, отмена возвращает их вместе
    #[serde(default)]
    batch: u64,
}

struct Plan {
    src: PathBuf,
    name: String,
    category: &'static str,
    is_dir: bool,
}

#[derive(Serialize)]
struct Moved {
    name: String,
    category: String,
    to: String,
    duplicate: bool,
    is_dir: bool,
}

#[derive(Serialize, Default)]
struct Report {
    dry_run: bool,
    busy: bool,
    moved: Vec<Moved>,
    errors: Vec<String>,
}

#[derive(Serialize, Default)]
struct UndoReport {
    restored: usize,
    failed: usize,
}

// ============ ВСПОМОГАТЕЛЬНЫЕ ФУНКЦИИ ============
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// Ключ для сравнения путей (Windows не различает регистр)
fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

// Возраст = время с последнего изменения ИЛИ создания (что новее).
// Важно: при копировании Windows сохраняет старую дату изменения.
fn age_of(meta: &fs::Metadata) -> Duration {
    let Ok(modified) = meta.modified() else {
        return Duration::ZERO;
    };
    let newest = match meta.created() {
        Ok(created) if created > modified => created,
        _ => modified,
    };
    SystemTime::now()
        .duration_since(newest)
        .unwrap_or(Duration::ZERO)
}

#[cfg(windows)]
fn is_hidden_or_system(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) != 0
}
#[cfg(not(windows))]
fn is_hidden_or_system(_meta: &fs::Metadata) -> bool {
    false
}

// Файл открыт другой программой (пишется, скачивается, редактируется)?
#[cfg(windows)]
fn in_use(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0) // эксклюзивно: не выйдет, если файл кем-то открыт
        .open(path)
        .is_err()
}
#[cfg(not(windows))]
fn in_use(_path: &Path) -> bool {
    false
}

fn is_ignored(name: &str, ext: &str, s: &Settings) -> bool {
    let lower = name.to_lowercase();
    if lower.starts_with('.') || lower.starts_with("~$") || SKIP_NAMES.contains(&lower.as_str())
    {
        return true;
    }
    if SKIP_EXT.contains(&ext) {
        return true;
    }
    s.ignore.iter().any(|rule| {
        let rule = rule.to_lowercase();
        rule == lower || (!ext.is_empty() && rule.trim_start_matches('.') == ext)
    })
}

// В какую папку отправить файл? None = оставить на месте.
fn classify_file(path: &Path, meta: &fs::Metadata, s: &Settings) -> Option<&'static str> {
    if is_hidden_or_system(meta) {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if is_ignored(&name, &ext, s) {
        return None;
    }
    let age = age_of(meta);
    if meta.len() == 0 {
        return (age >= Duration::from_secs(s.empty_min_age_secs)).then_some(EMPTY);
    }
    if age < Duration::from_secs(s.min_age_secs) {
        return None;
    }
    category_for(&ext).or(s.sort_unknown.then_some(OTHER))
}

fn is_empty_dir(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false)
}

// Собираем план уборки: что и куда переложить
fn collect(s: &Settings, keep: &HashSet<String>) -> Vec<Plan> {
    let root = PathBuf::from(&s.sorted_root);
    let root_key = key(&root);
    let mut seen = HashSet::new();
    let mut plans = Vec::new();

    let mut push = |src: PathBuf, category: &'static str, is_dir: bool| {
        let k = key(&src);
        if keep.contains(&k) || !seen.insert(k) {
            return;
        }
        if !is_dir && in_use(&src) {
            return;
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        plans.push(Plan { src, name, category, is_dir });
    };

    // 1. Беспорядок в наблюдаемых папках (Рабочий стол, Загрузки…)
    for dir in &s.watch_dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let k = key(&path);
                // Саму PetSorted и папки, внутри которых она лежит, не трогаем
                let related = root_key.starts_with(&k) || k.starts_with(&root_key);
                let name = path.file_name().map(|n| n.to_string_lossy().to_string());
                if s.move_empty_dirs
                    && !related
                    && !is_hidden_or_system(&meta)
                    && !name.is_some_and(|n| n.starts_with('.'))
                    && age_of(&meta) >= Duration::from_secs(s.empty_min_age_secs)
                    && is_empty_dir(&path)
                {
                    push(path, EMPTY_DIRS, true);
                }
            } else if let Some(category) = classify_file(&path, &meta, s) {
                push(path, category, false);
            }
        }
    }

    // 2. Файлы, лежащие в PetSorted не на своём месте
    if s.tidy_sorted {
        let mut check = |dir: PathBuf, current: Option<&str>| {
            let Ok(entries) = fs::read_dir(&dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else { continue };
                if !meta.is_file() {
                    continue;
                }
                if let Some(category) = classify_file(&path, &meta, s) {
                    if Some(category) != current {
                        push(path, category, false);
                    }
                }
            }
        };
        check(root.clone(), None); // брошенные прямо в корень PetSorted
        for cat in CATEGORIES {
            check(root.join(cat), Some(cat));
        }
    }

    plans
}

// Если файл с таким именем уже есть, добавляем " (1)", " (2)" и т.д.
fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

fn same_content(a: &Path, b: &Path) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let Ok(na) = fa.read(&mut ba) else { return false };
        if na == 0 {
            return fb.read(&mut bb).map(|n| n == 0).unwrap_or(false);
        }
        if fb.read_exact(&mut bb[..na]).is_err() || ba[..na] != bb[..na] {
            return false;
        }
    }
}

// Есть ли в папке точная копия файла? Сначала сравниваем размер (быстро),
// содержимое читаем только у файлов того же размера.
fn has_duplicate(src: &Path, dir: &Path) -> bool {
    let Ok(len) = fs::metadata(src).map(|m| m.len()) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let p = e.path();
        p != src
            && e.metadata().is_ok_and(|m| m.is_file() && m.len() == len)
            && same_content(src, &p)
    })
}

// Перемещение: сначала быстрый rename, при неудаче (другой диск) копирование + удаление
fn move_any(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if from.is_dir() {
        // Пустую папку на другом диске просто создаём заново
        fs::create_dir_all(to).map_err(|e| format!("Не удалось создать папку: {e}"))?;
        return fs::remove_dir(from).map_err(|e| {
            let _ = fs::remove_dir(to);
            format!("Не удалось убрать папку: {e}")
        });
    }
    fs::copy(from, to).map_err(|e| format!("Не удалось скопировать: {e}"))?;
    if let Err(e) = fs::remove_file(from) {
        let _ = fs::remove_file(to); // откатываем копию, чтобы не было дубля
        return Err(format!("Не удалось убрать оригинал: {e}"));
    }
    Ok(())
}

fn execute(plan: &Plan, s: &Settings) -> Result<Moved, String> {
    let root = PathBuf::from(&s.sorted_root);
    let mut dest_dir = root.join(plan.category);
    let mut duplicate = false;
    if s.detect_duplicates
        && !plan.is_dir
        && plan.category != EMPTY
        && has_duplicate(&plan.src, &dest_dir)
    {
        dest_dir = root.join(DUPLICATES);
        duplicate = true;
    }
    let dest = unique_path(&dest_dir.join(&plan.name));
    if !s.dry_run {
        move_any(&plan.src, &dest)?;
    }
    Ok(Moved {
        name: plan.name.clone(),
        category: plan.category.to_string(),
        to: dest.to_string_lossy().to_string(),
        duplicate,
        is_dir: plan.is_dir,
    })
}

// ============ ЖУРНАЛ И СПИСОК «НЕ ТРОГАТЬ» ============
const JOURNAL_LIMIT: usize = 5000;

fn read_json<T: for<'de> Deserialize<'de> + Default>(app: &AppHandle, name: &str) -> T {
    data_file(app, name)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(app: &AppHandle, name: &str, value: &T) -> Result<(), String> {
    let path = data_file(app, name)?;
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

// keep.json: файлы, которые пользователь вернул через «отмену».
// Питомец их больше не трогает (пока они существуют).
fn load_keep(app: &AppHandle) -> Vec<String> {
    let mut keep: Vec<String> = read_json(app, "keep.json");
    let before = keep.len();
    keep.retain(|p| Path::new(p).exists());
    if keep.len() != before {
        let _ = write_json(app, "keep.json", &keep);
    }
    keep
}

// Одновременно может идти только одна уборка или отмена
static RUN: Mutex<()> = Mutex::new(());

macro_rules! lock_or_busy {
    ($busy:expr) => {
        match RUN.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok($busy),
        }
    };
}

// ============ КОМАНДЫ (их вызывает JS) ============

// Найти беспорядок и разложить всё за один проход
#[tauri::command]
fn tidy_up(app: AppHandle) -> Result<Report, String> {
    let _guard = lock_or_busy!(Report { busy: true, ..Default::default() });
    let s = load_settings(&app);
    let keep: HashSet<String> = load_keep(&app).iter().map(|p| key(Path::new(p))).collect();

    let mut report = Report { dry_run: s.dry_run, ..Default::default() };
    let mut journal: Vec<MoveRecord> = if s.dry_run { Vec::new() } else { read_json(&app, "journal.json") };
    let batch = now_millis();

    for plan in collect(&s, &keep) {
        match execute(&plan, &s) {
            Ok(moved) => {
                journal.push(MoveRecord {
                    from: plan.src.to_string_lossy().to_string(),
                    to: moved.to.clone(),
                    time: batch / 1000,
                    batch,
                });
                report.moved.push(moved);
            }
            Err(e) => report.errors.push(format!("{}: {e}", plan.name)),
        }
    }

    if !s.dry_run && !report.moved.is_empty() {
        let extra = journal.len().saturating_sub(JOURNAL_LIMIT);
        journal.drain(..extra);
        write_json(&app, "journal.json", &journal)?;
    }
    Ok(report)
}

// Отменить последнюю уборку целиком (все файлы из неё)
#[tauri::command]
fn undo_last(app: AppHandle) -> Result<UndoReport, String> {
    let _guard = lock_or_busy!(UndoReport::default());
    let mut journal: Vec<MoveRecord> = read_json(&app, "journal.json");
    let mut keep = load_keep(&app);
    let mut report = UndoReport::default();

    let Some(batch) = journal.last().map(|r| r.batch) else {
        return Ok(report); // журнал пуст
    };

    while journal.last().is_some_and(|r| r.batch == batch) {
        let record = journal.pop().unwrap();
        let current = PathBuf::from(&record.to);
        let back = unique_path(&PathBuf::from(&record.from));
        if current.exists() && move_any(&current, &back).is_ok() {
            keep.push(back.to_string_lossy().to_string());
            report.restored += 1;
        } else {
            report.failed += 1;
        }
        if batch == 0 {
            break; // старые записи (до пачек) отменяем по одной
        }
    }

    write_json(&app, "journal.json", &journal)?;
    write_json(&app, "keep.json", &keep)?;
    Ok(report)
}

// Открыть папку с разложенными файлами в Проводнике
#[tauri::command]
fn open_sorted(app: AppHandle) -> Result<(), String> {
    let root = PathBuf::from(load_settings(&app).sorted_root);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(root.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

// Открыть окно меню (описание, функции, управление). Если уже открыто, показать его.
// async: на Windows создание окна из синхронной команды может зависнуть.
#[tauri::command]
async fn open_menu(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("menu") {
        let _ = win.unminimize();
        let _ = win.show();
        return win.set_focus().map_err(|e| e.to_string());
    }
    tauri::WebviewWindowBuilder::new(&app, "menu", tauri::WebviewUrl::App("menu.html".into()))
        .title("Desktop Pet — меню")
        .inner_size(640.0, 470.0)
        .resizable(false)
        .decorations(false)
        .center()
        .focused(true)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// ============ СЛЕЖЕНИЕ ЗА ПАПКАМИ ============
fn start_watcher(app: AppHandle) {
    let s = load_settings(&app);
    std::thread::spawn(move || {
        let mut watcher =
            match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(ev) = res {
                    if !matches!(ev.kind, notify::EventKind::Access(_)) {
                        let _ = app.emit("files-changed", ());
                    }
                }
            }) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("Не удалось создать наблюдатель: {e}");
                    return;
                }
            };

        for dir in &s.watch_dirs {
            if let Err(e) = watcher.watch(Path::new(dir), RecursiveMode::NonRecursive) {
                eprintln!("Не удалось следить за {dir}: {e}");
            }
        }
        if s.tidy_sorted {
            let root = PathBuf::from(&s.sorted_root);
            let _ = fs::create_dir_all(&root);
            if let Err(e) = watcher.watch(&root, RecursiveMode::Recursive) {
                eprintln!("Не удалось следить за {}: {e}", root.display());
            }
        }

        // watcher работает, только пока он жив, поэтому держим поток
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

// ============ ЗАПУСК ============
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            start_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![tidy_up, undo_last, open_sorted, open_menu])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_messy_folder() {
        let base = std::env::temp_dir().join(format!("pet-test-{}", now_millis()));
        let desk = base.join("Desktop");
        let root = base.join("PetSorted");
        fs::create_dir_all(&desk).unwrap();
        fs::create_dir_all(root.join("Documents")).unwrap();
        fs::create_dir_all(root.join("Images")).unwrap();

        fs::write(desk.join("report.pdf"), "pdf").unwrap();
        fs::write(desk.join("empty.txt"), "").unwrap();
        fs::write(desk.join("weird.xyz"), "?").unwrap();
        fs::write(desk.join("App.lnk"), "lnk").unwrap();
        fs::write(desk.join("film.mp4.crdownload"), "...").unwrap();
        fs::write(desk.join("pic.png"), "same").unwrap();
        fs::write(root.join("Images").join("pic.png"), "same").unwrap();
        fs::write(root.join("Documents").join("photo.jpg"), "jpg").unwrap();
        fs::write(root.join("loose.mp3"), "mp3").unwrap();
        fs::create_dir(desk.join("New folder")).unwrap();

        let s = Settings {
            watch_dirs: vec![desk.to_string_lossy().to_string()],
            sorted_root: root.to_string_lossy().to_string(),
            min_age_secs: 0,
            empty_min_age_secs: 0,
            ..Settings::default()
        };
        let plans = collect(&s, &HashSet::new());
        let mut got: Vec<(String, String)> = plans
            .iter()
            .map(|p| {
                let m = execute(p, &s).unwrap();
                let dest = Path::new(&m.to).parent().unwrap().file_name().unwrap();
                (m.name, dest.to_string_lossy().to_string())
            })
            .collect();
        got.sort();
        let _ = fs::remove_dir_all(&base);
        let want: Vec<(String, String)> = [
            ("New folder", "Empty folders"),
            ("empty.txt", "Empty"),
            ("loose.mp3", "Music"),
            ("photo.jpg", "Images"),
            ("pic.png", "Duplicates"),
            ("report.pdf", "Documents"),
            ("weird.xyz", "Other"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn young_empty_file_is_left_alone() {
        let base = std::env::temp_dir().join(format!("pet-young-{}", now_millis()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("New Text Document.txt"), "").unwrap();
        let s = Settings {
            watch_dirs: vec![base.to_string_lossy().to_string()],
            sorted_root: base.join("PetSorted").to_string_lossy().to_string(),
            min_age_secs: 0,
            ..Settings::default()
        };
        let n = collect(&s, &HashSet::new()).len();
        let _ = fs::remove_dir_all(&base);
        assert_eq!(n, 0);
    }
}
