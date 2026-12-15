//! Перенос из других браузеров (Windows): открытые вкладки, закладки, история.
//! Файлы чужого браузера только читаем: базу копируем во временную папку и открываем копию.
//! Пароли и cookie не переносим: браузеры шифруют их так, чтобы другие программы не прочли.

use crate::core::{Bookmark, HistoryEntry};
use crate::{emit_now, with, Res};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const MAX_HISTORY: usize = 5000;
const MAX_TABS: usize = 300;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Chromium,
    Firefox,
}

/// Профиль браузера, найденный на компьютере.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub browser: String,
    pub profile: String,
    pub tabs: usize,
    pub bookmarks: usize,
    pub history: usize,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    firefox: bool,
}

type Link = (String, String); // адрес, заголовок

fn roots() -> Vec<(&'static str, PathBuf, Kind)> {
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from).unwrap_or_default();
    let (l, r) = (dir("LOCALAPPDATA"), dir("APPDATA"));
    use Kind::*;
    vec![
        ("Google Chrome", l.join(r"Google\Chrome\User Data"), Chromium),
        ("Microsoft Edge", l.join(r"Microsoft\Edge\User Data"), Chromium),
        ("Opera", r.join(r"Opera Software\Opera Stable"), Chromium),
        ("Opera GX", r.join(r"Opera Software\Opera GX Stable"), Chromium),
        ("Brave", l.join(r"BraveSoftware\Brave-Browser\User Data"), Chromium),
        ("Vivaldi", l.join(r"Vivaldi\User Data"), Chromium),
        ("Chromium", l.join(r"Chromium\User Data"), Chromium),
        ("Firefox", r.join(r"Mozilla\Firefox\Profiles"), Firefox),
    ]
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Копия базы, чтобы не мешать открытому браузеру. Это чужая история — удаляем сразу после
/// чтения: сначала закрываем базу (иначе Windows не даст стереть файл), потом папку.
struct Copy {
    db: Option<Connection>,
    dir: PathBuf,
}

impl Copy {
    fn open(db: &Path) -> Option<Copy> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ferrum-import-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let mut copy = Copy { db: None, dir };
        let to = copy.dir.join("db");
        std::fs::copy(db, &to).ok()?;
        // Firefox держит свежие записи в соседнем файле -wal.
        let wal = PathBuf::from(format!("{}-wal", db.display()));
        if wal.exists() {
            let _ = std::fs::copy(wal, copy.dir.join("db-wal"));
        }
        copy.db = Some(Connection::open_with_flags(&to, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?);
        Some(copy)
    }

    fn sql(&self, q: &str) -> Res<rusqlite::Statement<'_>> {
        self.db.as_ref().ok_or("locked")?.prepare(q).map_err(|e| e.to_string())
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        drop(self.db.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn count(db: &Path, sql: &str) -> usize {
    let Some(copy) = Copy::open(db) else { return 0 };
    let n = copy.sql(sql).ok().and_then(|mut q| q.query_row([], |r| r.get::<_, i64>(0)).ok()).unwrap_or(0);
    n.max(0) as usize
}

fn is_web(u: &str) -> bool {
    crate::core::is_web_url(u)
}

// ---------------------------------------------------------------- Chromium

fn chromium_bookmarks(profile: &Path) -> Vec<Link> {
    fn walk(v: &serde_json::Value, out: &mut Vec<Link>) {
        if v["type"] == "url" {
            if let Some(u) = v["url"].as_str().filter(|u| is_web(u)) {
                out.push((u.into(), v["name"].as_str().unwrap_or("").into()));
            }
        }
        for c in v["children"].as_array().into_iter().flatten() {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    if let Some(v) = read_json(&profile.join("Bookmarks")) {
        for root in v["roots"].as_object().into_iter().flat_map(|o| o.values()) {
            walk(root, &mut out);
        }
    }
    out
}

/// Открытые вкладки: журнал сеанса Chromium (Sessions/Session_*, формат SNSS) — записи
/// «размер, команда, данные»; последняя запись о вкладке описывает её нынешнее состояние.
fn chromium_tabs(profile: &Path) -> Vec<Link> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(profile.join("Sessions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Session_")))
        .collect();
    files.sort();
    // Самый свежий сеанс, где есть хоть один сайт (только что открытый браузер ещё пуст).
    files.iter().rev().filter_map(|f| std::fs::read(f).ok()).map(|d| snss_tabs(&d)).find(|t| !t.is_empty()).unwrap_or_default()
}

fn snss_tabs(d: &[u8]) -> Vec<Link> {
    fn int(b: &[u8], at: usize) -> Option<i32> {
        Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }
    #[derive(Default)]
    struct T {
        window: i32,
        index: i32,
        current: Option<i32>,
        pages: BTreeMap<i32, Link>,
    }
    let mut tabs: BTreeMap<i32, T> = BTreeMap::new();
    let mut closed_windows = HashSet::new();
    if !d.starts_with(b"SNSS") {
        return Vec::new();
    }
    let mut at = 8;
    while let Some(size) = d.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize) {
        at += 2;
        let Some(rec) = d.get(at..at + size).filter(|r| !r.is_empty()) else { break };
        at += size;
        let b = &rec[1..];
        let mut apply = || -> Option<()> {
            match rec[0] {
                0 => tabs.entry(int(b, 4)?).or_default().window = int(b, 0)?,
                2 => tabs.entry(int(b, 0)?).or_default().index = int(b, 4)?,
                6 => {
                    let (tab, page, len) = (int(b, 4)?, int(b, 8)?, int(b, 12)? as usize);
                    let url = String::from_utf8_lossy(b.get(16..16usize.checked_add(len)?)?).into_owned();
                    let t = 16 + len.div_ceil(4) * 4;
                    let title = int(b, t)
                        .and_then(|n| b.get(t + 4..(t + 4).checked_add((n.max(0) as usize).checked_mul(2)?)?))
                        .map(|s| String::from_utf16_lossy(&s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
                        .unwrap_or_default();
                    tabs.entry(tab).or_default().pages.insert(page, (url, title));
                }
                7 => tabs.entry(int(b, 0)?).or_default().current = Some(int(b, 4)?),
                16 => {
                    tabs.remove(&int(b, 0)?);
                }
                17 => {
                    closed_windows.insert(int(b, 0)?);
                }
                _ => {}
            }
            Some(())
        };
        apply();
    }
    let mut open: Vec<T> = tabs.into_values().filter(|t| !t.pages.is_empty() && !closed_windows.contains(&t.window)).collect();
    open.sort_by_key(|t| (t.window, t.index));
    open.into_iter()
        .filter_map(|mut t| {
            let i = t.current.filter(|i| t.pages.contains_key(i)).or_else(|| t.pages.keys().last().copied())?;
            t.pages.remove(&i)
        })
        .filter(|(u, _)| is_web(u))
        .take(MAX_TABS)
        .collect()
}

// ---------------------------------------------------------------- Firefox

/// Блок LZ4 без внешних библиотек: файлы сеанса Firefox — «mozLz40\0», размер, блок.
fn lz4(src: &[u8], size: usize) -> Option<Vec<u8>> {
    if size > 256 * 1024 * 1024 {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut i = 0;
    let more = |i: &mut usize, mut n: usize| -> Option<usize> {
        if n == 15 {
            loop {
                let b = *src.get(*i)? as usize;
                *i += 1;
                n += b;
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while i < src.len() {
        let token = src[i] as usize;
        i += 1;
        let lit = more(&mut i, token >> 4)?;
        out.extend_from_slice(src.get(i..i + lit)?);
        i += lit;
        if i >= src.len() {
            break;
        }
        let back = u16::from_le_bytes([*src.get(i)?, *src.get(i + 1)?]) as usize;
        i += 2;
        let len = more(&mut i, token & 15)? + 4;
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + len > size {
            return None;
        }
        for k in 0..len {
            out.push(out[from + k]);
        }
    }
    Some(out)
}

fn firefox_tabs(profile: &Path) -> Vec<Link> {
    let read = |p: &str| -> Option<serde_json::Value> {
        let d = std::fs::read(profile.join(p)).ok()?;
        let body = d.strip_prefix(b"mozLz40\0")?;
        let size = u32::from_le_bytes(body.get(..4)?.try_into().ok()?) as usize;
        serde_json::from_slice(&lz4(&body[4..], size)?).ok()
    };
    let Some(v) = read("sessionstore-backups/recovery.jsonlz4")
        .or_else(|| read("sessionstore.jsonlz4"))
        .or_else(|| read("sessionstore-backups/previous.jsonlz4"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for tab in v["windows"].as_array().into_iter().flatten().flat_map(|w| w["tabs"].as_array().into_iter().flatten()) {
        let Some(list) = tab["entries"].as_array() else { continue };
        let i = (tab["index"].as_u64().unwrap_or(list.len() as u64) as usize).clamp(1, list.len().max(1)) - 1;
        if let Some((u, t)) = list.get(i).and_then(|e| Some((e["url"].as_str()?, e["title"].as_str().unwrap_or("")))) {
            if is_web(u) && out.len() < MAX_TABS {
                out.push((u.to_string(), t.to_string()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- общее

impl Source {
    fn db(&self) -> PathBuf {
        self.path.join(if self.firefox { "places.sqlite" } else { "History" })
    }

    fn read_tabs(&self) -> Vec<Link> {
        if self.firefox { firefox_tabs(&self.path) } else { chromium_tabs(&self.path) }
    }

    fn read_bookmarks(&self) -> Res<Vec<Link>> {
        if !self.firefox {
            return Ok(chromium_bookmarks(&self.path));
        }
        let sql = "SELECT p.url, b.title FROM moz_bookmarks b JOIN moz_places p ON b.fk = p.id WHERE b.type = 1 ORDER BY b.dateAdded";
        let copy = Copy::open(&self.db()).ok_or("locked")?;
        let mut q = copy.sql(sql)?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().filter(|(u, _)| is_web(u)).collect())
    }

    fn read_history(&self) -> Res<Vec<HistoryEntry>> {
        // Время Chromium — микросекунды с 1601 года, Firefox — с 1970-го.
        let (sql, shift) = if self.firefox {
            ("SELECT url, title, last_visit_date FROM moz_places WHERE hidden = 0 AND last_visit_date > 0 ORDER BY last_visit_date DESC LIMIT ?1", 0)
        } else {
            ("SELECT url, title, last_visit_time FROM urls WHERE hidden = 0 AND last_visit_time > 0 ORDER BY last_visit_time DESC LIMIT ?1", 11_644_473_600)
        };
        let copy = Copy::open(&self.db()).ok_or("locked")?;
        let mut q = copy.sql(sql)?;
        let rows = q
            .query_map([MAX_HISTORY as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, i64>(2)?))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows
            .flatten()
            .filter(|(u, _, _)| is_web(u))
            .map(|(url, title, t)| HistoryEntry {
                title: if title.is_empty() { crate::core::title_from_url(&url) } else { title },
                url,
                time: (t / 1_000_000 - shift).max(0) as u64,
            })
            .collect())
    }
}

fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    for (browser, root, kind) in roots() {
        if !root.is_dir() {
            continue;
        }
        let names = read_json(&root.join("Local State")).unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        dirs.insert(0, root.clone()); // старые Opera держат профиль прямо в корне
        for path in dirs {
            let dir = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let firefox = kind == Kind::Firefox;
            if !path.join(if firefox { "places.sqlite" } else { "History" }).is_file() || dir == "System Profile" || dir == "Guest Profile" {
                continue;
            }
            let named = names["profile"]["info_cache"][&dir]["name"].as_str().unwrap_or("").to_string();
            let mut s = Source {
                id: format!("{browser}|{dir}"),
                browser: browser.into(),
                profile: if firefox { dir.split_once('.').map(|(_, n)| n.to_string()).unwrap_or(dir) } else { named },
                tabs: 0,
                bookmarks: 0,
                history: 0,
                path,
                firefox,
            };
            s.tabs = s.read_tabs().len();
            s.bookmarks = s.read_bookmarks().map(|b| b.len()).unwrap_or(0);
            let sql = if firefox { "SELECT count(*) FROM moz_places WHERE hidden = 0 AND last_visit_date > 0" } else { "SELECT count(*) FROM urls WHERE hidden = 0" };
            s.history = count(&s.db(), sql).min(MAX_HISTORY);
            if s.tabs + s.bookmarks + s.history > 0 {
                out.push(s);
            }
        }
    }
    out
}

#[derive(Serialize)]
pub struct Done {
    tabs: usize,
    bookmarks: usize,
    history: usize,
}

#[tauri::command]
pub async fn import_sources() -> Vec<Source> {
    tauri::async_runtime::spawn_blocking(sources).await.unwrap_or_default()
}

#[tauri::command]
pub async fn import_run(app: AppHandle, id: String, tabs: bool, bookmarks: bool, history: bool) -> Res<Done> {
    let (t, b, h) = tauri::async_runtime::spawn_blocking(move || -> Res<_> {
        let s = sources().into_iter().find(|s| s.id == id).ok_or("not found")?;
        Ok((
            if tabs { s.read_tabs() } else { Vec::new() },
            if bookmarks { s.read_bookmarks()? } else { Vec::new() },
            if history { s.read_history()? } else { Vec::new() },
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    let done = with(&app, |x| Done {
        tabs: x.import_tabs(t),
        bookmarks: x.import_bookmarks(b.into_iter().map(|(url, title)| Bookmark { url, title }).collect()),
        history: x.import_history(h),
    });
    emit_now(&app);
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: u8, body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 1) as u16).to_le_bytes().to_vec();
        v.push(id);
        v.extend_from_slice(body);
        v
    }
    fn ints(v: &[i32]) -> Vec<u8> {
        v.iter().flat_map(|i| i.to_le_bytes()).collect()
    }
    fn nav(tab: i32, page: i32, url: &str, title: &str) -> Vec<u8> {
        let mut b = ints(&[0, tab, page, url.len() as i32]);
        b.extend_from_slice(url.as_bytes());
        b.resize(b.len().div_ceil(4) * 4, 0);
        let t: Vec<u16> = title.encode_utf16().collect();
        b.extend(ints(&[t.len() as i32]));
        b.extend(t.iter().flat_map(|c| c.to_le_bytes()));
        rec(6, &b)
    }

    #[test]
    fn reads_chromium_session() {
        let mut d = b"SNSS\x03\0\0\0".to_vec();
        for r in [
            rec(0, &ints(&[1, 10])), rec(0, &ints(&[1, 11])), rec(0, &ints(&[1, 12])), rec(0, &ints(&[2, 13])),
            rec(2, &ints(&[10, 1])), rec(2, &ints(&[11, 0])),
            nav(10, 0, "https://a.com/1", "Старая"), nav(10, 1, "https://a.com/2", "Нова"), rec(7, &ints(&[10, 1])),
            nav(11, 0, "https://b.com/", "B"), nav(12, 0, "https://closed.com/", "x"), rec(16, &ints(&[12])),
            nav(13, 0, "https://window.com/", "x"), rec(17, &ints(&[2])),
        ] {
            d.extend(r);
        }
        let t = snss_tabs(&d);
        assert_eq!(t, vec![("https://b.com/".into(), "B".into()), ("https://a.com/2".into(), "Нова".into())]);
        for cut in 0..d.len() {
            snss_tabs(&d[..cut]); // обрезанный файл не роняет программу
        }
    }

    #[test]
    fn unpacks_lz4() {
        // «abcabcabcabc»: литералы abc, затем повтор длиной 9 со сдвигом 3
        assert_eq!(lz4(&[0x35, b'a', b'b', b'c', 3, 0], 12).unwrap(), b"abcabcabcabc");
        assert!(lz4(&[0x10], 4).is_none());
        assert!(lz4(&[0x15, b'a', 9, 0], 20).is_none());
    }
}
