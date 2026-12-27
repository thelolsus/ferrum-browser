//! Расширения Chrome (Windows). Пакет берём из магазина Chrome или Edge (или из файла),
//! распаковываем в папку данных Ferrum и подключаем к профилю, в котором открываются сайты.
//!
//! Безопасность: интерфейс Ferrum живёт в другом профиле, вкладки Tor — в отдельной папке
//! данных, поэтому расширения их не видят. Перед установкой человек видит список прав.

use crate::{desktop, open_tab, win, with, Res};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tokio::sync::oneshot;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, HSTRING, PWSTR};

const MAX_PACKAGE: usize = 120 * 1024 * 1024;
const MAX_UNPACKED: u64 = 400 * 1024 * 1024;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    /// Значок, data:-адрес.
    pub icon: String,
    pub popup: String,
    pub options: String,
    /// Права из манифеста: разрешения и адреса сайтов, к которым нужен доступ.
    pub permissions: Vec<String>,
    pub hosts: Vec<String>,
}

/// Откуда установлено: chrome | edge | file. Нужно для обновлений.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Entry {
    folder: String,
    store: String,
}

fn root(app: &AppHandle) -> PathBuf {
    with(app, |b| b.dir().join("extensions"))
}

fn index(app: &AppHandle) -> BTreeMap<String, Entry> {
    std::fs::read(root(app).join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_index(app: &AppHandle, ix: &BTreeMap<String, Entry>) -> Res {
    let json = serde_json::to_vec(ix).map_err(|e| e.to_string())?;
    std::fs::write(root(app).join("index.json"), json).map_err(|e| e.to_string())
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
}

// ---------------------------------------------------------------- пакет .crx

/// Поля protobuf верхнего уровня: номер → содержимое (только строки байт).
fn fields(mut d: &[u8]) -> Vec<(u64, &[u8])> {
    fn varint(d: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for s in (0..64).step_by(7) {
            let (b, rest) = d.split_first()?;
            *d = rest;
            v |= ((b & 127) as u64) << s;
            if b & 128 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while let Some(tag) = varint(&mut d) {
        match tag & 7 {
            0 => {
                if varint(&mut d).is_none() {
                    break;
                }
            }
            2 => {
                let Some(n) = varint(&mut d).filter(|n| *n <= d.len() as u64) else { break };
                let (v, rest) = d.split_at(n as usize);
                out.push((tag >> 3, v));
                d = rest;
            }
            _ => break,
        }
    }
    out
}

fn id_text(raw: &[u8]) -> String {
    raw.iter().take(16).flat_map(|b| [(b'a' + (b >> 4)) as char, (b'a' + (b & 15)) as char]).collect()
}

/// Разбирает .crx: zip-часть, номер расширения и его открытый ключ. Обычный .zip тоже годится.
fn open_package(d: &[u8]) -> Res<(&[u8], Option<(String, Vec<u8>)>)> {
    if d.starts_with(b"PK") {
        return Ok((d, None));
    }
    let word = |at: usize| d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if !d.starts_with(b"Cr24") || word(4) != Some(3) {
        return Err("not an extension".into());
    }
    let head = word(8).and_then(|n| d.get(12..12usize.checked_add(n)?)).ok_or("broken package")?;
    let zip = &d[12 + head.len()..];
    let all = fields(head);
    let id = all.iter().find(|f| f.0 == 10000).and_then(|f| fields(f.1).into_iter().find(|g| g.0 == 1).map(|g| g.1));
    // Ключ автора — тот, чей хеш равен номеру расширения (в пакете есть и ключ магазина).
    let key = all
        .iter()
        .filter(|f| f.0 == 2 || f.0 == 3)
        .filter_map(|f| fields(f.1).into_iter().find(|g| g.0 == 1).map(|g| g.1))
        .find(|k| id.is_some_and(|id| Sha256::digest(k)[..16] == *id));
    match (id, key) {
        (Some(id), Some(key)) => Ok((zip, Some((id_text(id), key.to_vec())))),
        _ => Err("broken package".into()),
    }
}

fn unpack(zip: &[u8], to: &Path) -> Res {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        // enclosed_name отбрасывает пути, выходящие за пределы папки.
        let Some(name) = f.enclosed_name() else { return Err("bad path in package".into()) };
        // Служебная подпись магазина: распакованному расширению она не нужна и мешает загрузке.
        if name.starts_with("_metadata") {
            continue;
        }
        let path = to.join(name);
        if f.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        total += std::io::copy(&mut f.by_ref().take(MAX_UNPACKED - total + 1), &mut out).map_err(|e| e.to_string())?;
        if total > MAX_UNPACKED {
            return Err("too big".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- манифест

/// Манифесты бывают с BOM и с комментариями — Chrome это допускает.
fn parse_json(d: &[u8]) -> Option<Value> {
    let s = String::from_utf8_lossy(d);
    let s = s.trim_start_matches('\u{feff}');
    serde_json::from_str(s).ok().or_else(|| {
        let clean: Vec<&str> = s.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
        serde_json::from_str(&clean.join("\n")).ok()
    })
}

fn manifest(dir: &Path) -> Option<Value> {
    parse_json(&std::fs::read(dir.join("manifest.json")).ok()?)
}

/// «__MSG_имя__» — перевод из _locales.
fn localized(dir: &Path, m: &Value, text: &str, lang: &str) -> String {
    let Some(key) = text.strip_prefix("__MSG_").and_then(|t| t.strip_suffix("__")) else { return text.to_string() };
    let default = m["default_locale"].as_str().unwrap_or("en");
    for l in [lang, default, "en"] {
        let file = dir.join("_locales").join(l).join("messages.json");
        if let Some(v) = std::fs::read(file).ok().and_then(|d| parse_json(&d)) {
            let hit = v.as_object().and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)));
            if let Some(s) = hit.and_then(|(_, v)| v["message"].as_str()) {
                return s.to_string();
            }
        }
    }
    key.to_string()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

fn info(dir: &Path, id: &str, lang: &str) -> Option<Info> {
    let m = manifest(dir)?;
    let text = |k: &str| localized(dir, &m, m[k].as_str().unwrap_or(""), lang);
    let page = |v: &Value| v.as_str().unwrap_or("").trim_start_matches('/').to_string();
    let action = if m["action"].is_object() { &m["action"] } else { &m["browser_action"] };
    // Разрешения и адреса сайтов в старых манифестах лежат в одном списке.
    let site = |s: &String| s.contains("://") || s == "<all_urls>";
    let (mut hosts, permissions): (Vec<_>, Vec<_>) = strings(&m["permissions"]).into_iter().partition(site);
    hosts.extend(strings(&m["host_permissions"]));
    for c in m["content_scripts"].as_array().into_iter().flatten() {
        hosts.extend(strings(&c["matches"]));
    }
    hosts.sort();
    hosts.dedup();
    let icon = m["icons"]
        .as_object()
        .and_then(|o| {
            let mut v: Vec<(i32, &str)> = o.iter().filter_map(|(k, p)| Some((k.parse().ok()?, p.as_str()?))).collect();
            v.sort_by_key(|(size, _)| (size - 48).abs());
            v.first().map(|x| x.1.trim_start_matches('/').to_string())
        })
        .filter(|p| !p.contains(".."))
        .and_then(|p| Some((std::fs::read(dir.join(&p)).ok().filter(|d| d.len() < 400_000)?, p)))
        .map(|(d, p)| {
            let mime = if p.ends_with(".svg") { "svg+xml" } else if p.ends_with(".jpg") { "jpeg" } else { "png" };
            format!("data:image/{mime};base64,{}", STANDARD.encode(d))
        })
        .unwrap_or_default();
    Some(Info {
        id: id.into(),
        name: text("name"),
        version: m["version"].as_str().unwrap_or("").into(),
        description: text("description"),
        enabled: true,
        icon,
        popup: page(&action["default_popup"]),
        options: page(if m["options_page"].is_string() { &m["options_page"] } else { &m["options_ui"]["page"] }),
        permissions,
        hosts,
    })
}

fn lang(app: &AppHandle) -> String {
    let l = with(app, |b| b.settings.language.clone());
    if l == "auto" { win::lang_code().into() } else { l }
}

// ---------------------------------------------------------------- профиль WebView2

/// Сколько живёт служебная страница, если расширения в это время запускаются: их поставили,
/// включили или профиль только что открыт. Закрыть профилю единственную страницу под ними — и
/// служба хранилища движка зависает: до перезапуска не откроется почти ни один сайт.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(20);

/// Выполняет действие с профилем сайтов в главном потоке и ждёт ответа движка.
/// `starts` — действие запускает расширение (см. SETTLE).
async fn on_profile<T: Send + 'static>(
    app: &AppHandle,
    starts: bool,
    f: impl FnOnce(ICoreWebView2Profile7, oneshot::Sender<Res<T>>) -> windows::core::Result<()> + Send + 'static,
) -> Res<T> {
    let (wv, temporary) = desktop::profile_view(app)?;
    let starts = starts || first_touch(app);
    let (tx, rx) = oneshot::channel();
    wv.with_webview(move |pw| {
        let _ = (|| unsafe { f(pw.controller().CoreWebView2()?.cast::<ICoreWebView2_13>()?.Profile()?.cast()?, tx) })();
    })
    .map_err(|e| e.to_string())?;
    let r = tokio::time::timeout(std::time::Duration::from_secs(20), rx).await;
    if temporary {
        tauri::async_runtime::spawn(async move {
            if starts {
                tokio::time::sleep(SETTLE).await;
            }
            let _ = wv.close();
        });
    }
    r.map_err(|_| "timeout".to_string())?.map_err(|_| "unsupported".to_string())?
}

/// Первое обращение к профилю за этот запуск: вместе с ним запускаются его расширения.
fn first_touch(app: &AppHandle) -> bool {
    static SEEN: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(with(app, |b| b.profile.clone()))
}

unsafe fn ext_id(e: &ICoreWebView2BrowserExtension) -> windows::core::Result<String> {
    let mut s = PWSTR::null();
    e.Id(&mut s)?;
    Ok(take_pwstr(s))
}

/// Все расширения профиля: номер и включено ли.
async fn installed(app: &AppHandle) -> Res<BTreeMap<String, bool>> {
    on_profile(app, false, |p, tx| unsafe {
        p.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |r, list| {
            let mut out = BTreeMap::new();
            if let (Ok(()), Some(l)) = (&r, list) {
                let mut n = 0;
                l.Count(&mut n)?;
                for i in 0..n {
                    let e = l.GetValueAtIndex(i)?;
                    let mut on = windows::core::BOOL::default();
                    e.IsEnabled(&mut on)?;
                    out.insert(ext_id(&e)?, on.as_bool());
                }
            }
            let _ = tx.send(r.map(|_| out).map_err(|e| e.to_string()));
            Ok(())
        })))
    })
    .await
}

/// Действие над одним расширением профиля.
async fn with_ext(
    app: &AppHandle,
    id: String,
    f: impl FnOnce(&ICoreWebView2BrowserExtension, oneshot::Sender<Res>) -> windows::core::Result<()> + Send + 'static,
) -> Res {
    on_profile(app, true, move |p, tx| unsafe {
        p.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
            if let Some(l) = list {
                let mut n = 0;
                l.Count(&mut n)?;
                for i in 0..n {
                    let e = l.GetValueAtIndex(i)?;
                    if ext_id(&e)? == id {
                        return f(&e, tx);
                    }
                }
            }
            let _ = tx.send(Err("not found".into()));
            Ok(())
        })))
    })
    .await
}

async fn add(app: &AppHandle, dir: &Path) -> Res<String> {
    let path = HSTRING::from(dir.as_os_str());
    on_profile(app, true, move |p, tx| unsafe {
        p.AddBrowserExtension(
            &path,
            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, e| {
                let out = match (r, e) {
                    (Ok(()), Some(e)) => ext_id(&e).map_err(|e| e.to_string()),
                    (Err(e), _) => Err(e.to_string()),
                    _ => Err("not added".into()),
                };
                let _ = tx.send(out);
                Ok(())
            })),
        )
    })
    .await
}

// ---------------------------------------------------------------- команды

#[tauri::command]
pub async fn ext_list(app: AppHandle) -> Res<Vec<Info>> {
    let ix = index(&app);
    if ix.is_empty() {
        return Ok(Vec::new());
    }
    let on = installed(&app).await?;
    let (dir, lang) = (root(&app), lang(&app));
    Ok(ix
        .iter()
        .filter_map(|(id, e)| {
            let enabled = *on.get(id)?;
            Some(Info { enabled, ..info(&dir.join(&e.folder), id, &lang)? })
        })
        .collect())
}

/// Номер расширения из ссылки на магазин или самого номера: (номер, chrome | edge).
fn parse_source(s: &str) -> Option<(String, &'static str)> {
    let s = s.trim();
    if valid_id(s) {
        return Some((s.into(), "chrome"));
    }
    let u = url::Url::parse(s).ok()?;
    let store = match u.host_str()? {
        "chromewebstore.google.com" | "chrome.google.com" => "chrome",
        "microsoftedge.microsoft.com" => "edge",
        _ => return None,
    };
    let id = u.path_segments()?.find(|p| valid_id(p))?.to_string();
    Some((id, store))
}

/// Запрос к серверу обновлений магазина: сам пакет (redirect) или сведения о версии (updatecheck).
fn store_get(store: &str, id: &str, what: &str, version: &str) -> Option<Vec<u8>> {
    let v = if version.is_empty() { String::new() } else { format!("%26v%3D{version}") };
    let engine = win::engine_version();
    let (host, path) = if store == "edge" {
        ("edge.microsoft.com", format!("/extensionwebstorebase/v1/crx?response={what}&prod=chromiumcrx&prodchannel=&prodversion={engine}&acceptformat=crx3&x=id%3D{id}{v}%26installsource%3Dondemand%26uc"))
    } else {
        ("clients2.google.com", format!("/service/update2/crx?response={what}&prodversion={engine}&acceptformat=crx2,crx3&x=id%3D{id}{v}%26installsource%3Dondemand%26uc"))
    };
    win::https_get(host, &path, MAX_PACKAGE)
}

/// Распаковывает пакет во временную папку, дописывает ключ (чтобы номер остался прежним).
fn stage(root: &Path, package: &[u8], want: Option<&str>) -> Res<(PathBuf, String)> {
    let (zip, key) = open_package(package)?;
    if let Some(w) = want {
        if key.as_ref().map(|k| k.0.as_str()) != Some(w) {
            return Err("broken package".into());
        }
    }
    let folder = key.as_ref().map(|k| k.0.clone()).unwrap_or_else(|| format!("file-{}", id_text(&Sha256::digest(zip))));
    let dir = root.join("staging").join(&folder);
    let _ = std::fs::remove_dir_all(root.join("staging"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    unpack(zip, &dir)?;
    let mut m = manifest(&dir).ok_or("not an extension")?;
    if m["theme"].is_object() {
        return Err("theme".into());
    }
    if let Some((_, k)) = key {
        m["key"] = Value::String(STANDARD.encode(k));
        std::fs::write(dir.join("manifest.json"), m.to_string()).map_err(|e| e.to_string())?;
    }
    Ok((dir, folder))
}

/// Скачать (по ссылке или номеру) или принять файл и показать, что это и какие права просит.
/// Ничего не устанавливает: установка — `ext_install` после согласия.
#[tauri::command]
pub async fn ext_prepare(app: AppHandle, source: String, file: Option<String>) -> Res<Info> {
    let (dir, l) = (root(&app), lang(&app));
    tauri::async_runtime::spawn_blocking(move || {
        let (folder, name) = match file {
            Some(data) => stage(&dir, &STANDARD.decode(data).map_err(|e| e.to_string())?, None)?,
            None => {
                let (id, store) = parse_source(&source).ok_or("bad link")?;
                let d = store_get(store, &id, "redirect", "").filter(|d| !d.is_empty()).ok_or("download failed")?;
                let r = stage(&dir, &d, Some(&id))?;
                let _ = std::fs::write(dir.join("staging").join("store"), store);
                r
            }
        };
        info(&folder, &name, &l).ok_or_else(|| "not an extension".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Человек согласился: ставим подготовленное расширение.
#[tauri::command]
pub async fn ext_install(app: AppHandle, id: String) -> Res {
    let dir = root(&app);
    let from = dir.join("staging").join(&id);
    if id.contains(['/', '\\', '.']) || !from.is_dir() {
        return Err("not found".into());
    }
    let store = std::fs::read_to_string(dir.join("staging").join("store")).unwrap_or_else(|_| "file".into());
    let to = dir.join(&id);
    let _ = std::fs::remove_dir_all(&to);
    std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(dir.join("staging"));
    match add(&app, &to).await {
        Ok(real) => {
            let mut ix = index(&app);
            ix.insert(real, Entry { folder: id, store });
            save_index(&app, &ix)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(to);
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn ext_enable(app: AppHandle, id: String, on: bool) -> Res {
    with_ext(&app, id, move |e, tx| unsafe {
        e.Enable(
            on,
            &BrowserExtensionEnableCompletedHandler::create(Box::new(move |r| {
                let _ = tx.send(r.map_err(|e| e.to_string()));
                Ok(())
            })),
        )
    })
    .await
}

#[tauri::command]
pub async fn ext_remove(app: AppHandle, id: String) -> Res {
    let removed = with_ext(&app, id.clone(), |e, tx| unsafe {
        e.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
            let _ = tx.send(r.map_err(|e| e.to_string()));
            Ok(())
        })))
    })
    .await;
    if let Err(e) = removed {
        if e != "not found" {
            return Err(e);
        }
    }
    let mut ix = index(&app);
    if let Some(e) = ix.remove(&id) {
        if !e.folder.is_empty() {
            let _ = std::fs::remove_dir_all(root(&app).join(e.folder));
        }
    }
    save_index(&app, &ix)
}

#[derive(Default, Serialize)]
pub struct Updates {
    updated: Vec<String>,
    /// Новая версия просит больше прав — такую нужно поставить заново с согласием.
    asks: Vec<String>,
}

/// Обновить расширения из магазинов. Новые файлы подхватываются после перезапуска Ferrum.
#[tauri::command]
pub async fn ext_update(app: AppHandle) -> Res<Updates> {
    let (dir, l, ix) = (root(&app), lang(&app), index(&app));
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Updates::default();
        for (id, e) in ix.iter().filter(|(_, e)| e.store != "file") {
            let Some(old) = info(&dir.join(&e.folder), id, &l) else { continue };
            let xml = store_get(&e.store, id, "updatecheck", &old.version).unwrap_or_default();
            let xml = String::from_utf8_lossy(&xml);
            let fresh = xml.split("<updatecheck").nth(1).and_then(|s| s.split(" version=\"").nth(1)).and_then(|s| s.split('"').next());
            if fresh.is_none_or(|v| v == old.version) {
                continue;
            }
            let Some(d) = store_get(&e.store, id, "redirect", "") else { continue };
            let Ok((new, _)) = stage(&dir, &d, Some(id)) else { continue };
            let Some(n) = info(&new, id, &l).filter(|n| n.version != old.version) else { continue };
            if n.permissions.iter().any(|p| !old.permissions.contains(p)) || n.hosts.iter().any(|h| !old.hosts.contains(h)) {
                out.asks.push(n.name);
                continue;
            }
            let to = dir.join(&e.folder);
            let bak = dir.join("staging-old");
            let _ = std::fs::remove_dir_all(&bak);
            if std::fs::rename(&to, &bak).is_ok() {
                if std::fs::rename(&new, &to).is_ok() {
                    out.updated.push(n.name);
                    let _ = std::fs::remove_dir_all(&bak);
                } else {
                    let _ = std::fs::rename(&bak, &to);
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir.join("staging"));
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// Окошко расширения (как по щелчку на значок в Chrome) или страница его настроек во вкладке.
#[tauri::command]
pub async fn ext_open(app: AppHandle, id: String, options: bool) -> Res {
    let e = index(&app).get(&id).cloned().ok_or("not found")?;
    let i = info(&root(&app).join(e.folder), &id, "en").ok_or("not found")?;
    let page = if options { i.options } else { i.popup };
    if page.is_empty() {
        return Err("no page".into());
    }
    let url = format!("chrome-extension://{id}/{page}");
    if options {
        open_tab(&app, Some(url))
    } else {
        desktop::open_popup(&app, &url)
    }
}

/// Щёлкнули по интерфейсу — окошко расширения закрываем.
#[tauri::command]
pub async fn ext_close(app: AppHandle) {
    desktop::close_popup(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        assert_eq!(parse_source(id), Some((id.into(), "chrome")));
        assert_eq!(parse_source(&format!("https://chromewebstore.google.com/detail/ublock/{id}?hl=uk")), Some((id.into(), "chrome")));
        assert_eq!(parse_source(&format!("https://microsoftedge.microsoft.com/addons/detail/x/{id}")).unwrap().1, "edge");
        assert_eq!(parse_source(&format!("https://evil.com/detail/x/{id}")), None);
        assert_eq!(parse_source("../../x"), None);
    }

    #[test]
    fn broken_packages_do_not_panic() {
        for d in [&b""[..], b"Cr24", b"Cr24\x03\0\0\0\xff\xff\xff\xff", b"Cr24\x03\0\0\0\x03\0\0\0\x12\xff\xff", b"hello"] {
            assert!(open_package(d).is_err());
        }
    }
}
