//! История загрузок. Движок (WebView2 на Windows, DownloadManager на Android) сообщает сюда
//! о начале, ходе и конце загрузки; интерфейс получает список событием "downloads".

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const MAX: usize = 300;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub name: String,
    /// Полный путь к файлу (на Android может быть пустым).
    pub path: String,
    /// Размер файла; -1 — неизвестен.
    pub total: i64,
    pub received: i64,
    /// progress | paused | done | failed | canceled
    pub state: String,
    pub started: u64,
    pub finished: u64,
    /// Скорость, байт/с (пока качается).
    pub speed: f64,
    /// Номер загрузки в DownloadManager (Android).
    pub native: i64,
    /// Начата во вкладке Tor: на диск не записывается, повтор — тоже через Tor.
    pub tor: bool,
}

struct Store {
    list: Vec<Download>,
    file: Option<PathBuf>,
    next: u64,
    last_emit: Option<Instant>,
    /// Для скорости: id → (время, байт) последнего замера.
    samples: Vec<(u64, Instant, i64)>,
}

static STORE: Mutex<Store> = Mutex::new(Store {
    list: Vec::new(),
    file: None,
    next: 1,
    last_emit: None,
    samples: Vec::new(),
});

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn name_of(path: &str, url: &str) -> String {
    let from_path = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string());
    from_path.filter(|n| !n.is_empty()).unwrap_or_else(|| {
        let u = url.split(['?', '#']).next().unwrap_or(url);
        let last = u.rsplit('/').find(|s| !s.is_empty()).unwrap_or("download");
        url::form_urlencoded::parse(format!("x={last}").as_bytes())
            .next()
            .map(|(_, v)| v.to_string())
            .unwrap_or_else(|| last.to_string())
    })
}

/// Загружает историю. Незаконченные загрузки прошлого запуска считаются прерванными.
pub fn load(dir: &Path) {
    let file = dir.join("downloads.json");
    let mut list: Vec<Download> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    for d in &mut list {
        if d.state == "progress" || d.state == "paused" {
            d.state = "failed".into();
        }
        d.speed = 0.0;
    }
    let mut st = store();
    st.next = list.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    st.list = list;
    st.file = Some(file);
}

fn save(st: &Store) {
    let Some(file) = &st.file else { return };
    if let Ok(json) = serde_json::to_string(&st.list.iter().filter(|d| !d.tor).collect::<Vec<_>>()) {
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, file);
        }
    }
}

fn emit(app: &AppHandle, st: &mut Store, force: bool) {
    let now = Instant::now();
    if !force {
        if let Some(t) = st.last_emit {
            if now.duration_since(t).as_millis() < 200 {
                return;
            }
        }
    }
    st.last_emit = Some(now);
    let _ = app.emit_to(crate::engine::UI, "downloads", &st.list);
}

pub fn list() -> Vec<Download> {
    store().list.clone()
}

pub fn get(id: u64) -> Option<Download> {
    store().list.iter().find(|d| d.id == id).cloned()
}

pub fn by_native(native: i64) -> Option<u64> {
    store().list.iter().rev().find(|d| d.native == native && native != 0).map(|d| d.id)
}

/// Новая загрузка; возвращает её номер.
pub fn start(app: &AppHandle, url: &str, path: &str, name: Option<String>, total: i64, native: i64, tor: bool) -> u64 {
    let mut st = store();
    let id = st.next;
    st.next += 1;
    let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| name_of(path, url));
    st.list.push(Download {
        id,
        url: url.to_string(),
        name,
        path: path.to_string(),
        total: if total > 0 { total } else { -1 },
        received: 0,
        state: "progress".into(),
        started: now(),
        native,
        tor,
        ..Default::default()
    });
    if st.list.len() > MAX {
        let extra = st.list.len() - MAX;
        st.list.drain(..extra);
    }
    st.samples.push((id, Instant::now(), 0));
    save(&st);
    emit(app, &mut st, true);
    id
}

pub fn progress(app: &AppHandle, id: u64, received: i64, total: i64) {
    let mut st = store();
    let now = Instant::now();
    let mut speed = None;
    if let Some(s) = st.samples.iter_mut().find(|s| s.0 == id) {
        let dt = now.duration_since(s.1).as_secs_f64();
        if dt >= 0.4 {
            speed = Some(((received - s.2).max(0) as f64) / dt);
            s.1 = now;
            s.2 = received;
        }
    } else {
        st.samples.push((id, now, received));
    }
    if let Some(d) = st.list.iter_mut().find(|d| d.id == id) {
        d.received = received;
        if total > 0 {
            d.total = total;
        }
        if let Some(v) = speed {
            d.speed = if d.speed <= 0.0 { v } else { d.speed * 0.6 + v * 0.4 };
        }
    }
    emit(app, &mut st, false);
}

/// Смена состояния. `path` — окончательный путь, если движок его поменял.
pub fn set_state(app: &AppHandle, id: u64, state: &str, path: Option<String>) {
    let mut st = store();
    if let Some(d) = st.list.iter_mut().find(|d| d.id == id) {
        if d.state == state && path.is_none() {
            return;
        }
        d.state = state.to_string();
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            d.name = name_of(&p, &d.url);
            d.path = p;
        }
        if state != "progress" {
            d.speed = 0.0;
        }
        if matches!(state, "done" | "failed" | "canceled") {
            d.finished = now();
            if state == "done" && d.total > 0 {
                d.received = d.total;
            } else if state == "done" {
                d.total = d.received;
            }
        }
    }
    if matches!(state, "done" | "failed" | "canceled") {
        st.samples.retain(|s| s.0 != id);
    }
    save(&st);
    emit(app, &mut st, true);
}

pub fn remove(app: &AppHandle, id: u64) {
    let mut st = store();
    st.list.retain(|d| d.id != id);
    save(&st);
    emit(app, &mut st, true);
}

/// Очистить историю (идущие загрузки остаются).
pub fn clear(app: &AppHandle) {
    let mut st = store();
    st.list.retain(|d| d.state == "progress" || d.state == "paused");
    save(&st);
    emit(app, &mut st, true);
}
