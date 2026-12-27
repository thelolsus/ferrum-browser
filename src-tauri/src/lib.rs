//! Ferrum — браузер на Rust.
//!
//! Устройство:
//! * `core`    — вкладки, история, закладки, настройки (общая логика);
//! * `desktop` — Windows: каждая вкладка — отдельный WebView2 внутри окна;
//! * `mobile`  — Android: каждая вкладка — системный WebView, им управляет
//!   небольшой Kotlin-модуль `BrowserPlugin`, события он шлёт обратно в Rust.
//!
//! Интерфейс (адресная строка, вкладки, меню) — HTML в папке `ui`, рисуется
//! отдельным веб-представлением; страницы сайтов показываются поверх него.
//! Важное правило: блокировку состояния никогда не держим во время вызова
//! движка — движок ждёт главный поток, а главный поток может ждать состояние.

mod account;
mod adblock;
mod core;
mod downloads;
mod spaces;
mod tor;
mod wallpaper;
#[cfg(desktop)]
mod desktop;
#[cfg(windows)]
mod extensions;
#[cfg(windows)]
mod import;
#[cfg(windows)]
mod win;
#[cfg(mobile)]
mod mobile;

#[cfg(desktop)]
use desktop as engine;
#[cfg(mobile)]
use mobile as engine;

use crate::core::{Browser, HistoryEntry, Settings, Snapshot};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

pub struct AppState(pub Mutex<Browser>);

pub type Res<T = ()> = Result<T, String>;

/// События от движка конкретной вкладки.
pub enum TabEvent {
    Started(String),
    Finished(String),
    Url(String),
    Title(String),
    Progress(u8),
    History { back: bool, forward: bool },
    OpenInNewTab(String),
    /// Играет ли звук и выключен ли он.
    Audio { audible: bool, muted: bool },
}

/// Короткая работа с состоянием под блокировкой.
fn with<T>(app: &AppHandle, f: impl FnOnce(&mut Browser) -> T) -> T {
    let state = app.state::<AppState>();
    let mut b = state.0.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut b)
}

fn emit(app: &AppHandle, snap: Snapshot) {
    #[cfg(desktop)]
    {
        let title = snap
            .tabs
            .iter()
            .find(|t| t.id == snap.active)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        desktop::set_window_title(app, &title);
    }
    let _ = app.emit_to(engine::UI, "state", snap);
}

fn emit_now(app: &AppHandle) {
    let snap = with(app, |b| b.snapshot());
    emit(app, snap);
}

/// Страницы вкладок создаём, показываем и закрываем строго по одной: команды интерфейса идут
/// в разных потоках, и две сразу, увидев «страницы ещё нет», обе её создавали.
/// В главном потоке не брать: создание страницы само ждёт главный поток.
static VIEWS: Mutex<()> = Mutex::new(());

pub(crate) fn views() -> std::sync::MutexGuard<'static, ()> {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Показывает нужное: страницу активной вкладки или интерфейс под ней.
fn sync_view(app: &AppHandle) -> Res {
    sync_view_locked(app, &views())
}

/// То же, когда очередь уже занята вызывающим: состояние и страница меняются вместе.
fn sync_view_locked(app: &AppHandle, _turn: &std::sync::MutexGuard<'static, ()>) -> Res {
    let (active, url, has_view, visible, top, bottom, tor, muted) = with(app, |b| {
        let t = b.active_tab().cloned().unwrap_or_default();
        (b.active, t.url, t.has_view, b.content_visible(), b.top, b.bottom, t.tor, t.muted)
    });
    if !url.is_empty() && !has_view {
        let proxy = if tor { Some(ensure_tor(app)?) } else { None };
        if let Err(e) = engine::create(app, active, &url, top, bottom, proxy, muted) {
            // Страницы нет — и грузить нечего: иначе вкладка «грузилась» бы вечно.
            with(app, |b| {
                if let Some(t) = b.tab_mut(active) {
                    t.loading = false;
                }
            });
            emit_now(app);
            return Err(e);
        }
        with(app, |b| {
            if let Some(t) = b.tab_mut(active) {
                t.has_view = true;
                t.loading = true;
            }
        });
    }
    engine::show(app, if visible { Some(active) } else { None }, top, bottom)
}

/// Выгрузить фоновую вкладку из памяти: адрес и заголовок остаются, страница загрузится
/// заново, когда вкладку откроют.
#[cfg(desktop)]
pub(crate) fn discard_tab(app: &AppHandle, id: u32) {
    let turn = views();
    let ok = with(app, |b| {
        if b.active == id {
            return false;
        }
        match b.tab_mut(id) {
            Some(t) if t.has_view => {
                t.has_view = false;
                t.loading = false;
                true
            }
            _ => false,
        }
    });
    if ok {
        let _ = engine::destroy(app, id);
        drop(turn);
        emit_now(app);
    }
}

/// Закрыть страницу вкладки и открыть её заново по тому же адресу: прежняя замерла.
#[cfg(desktop)]
pub(crate) fn reopen_tab(app: &AppHandle, id: u32) {
    let turn = views();
    let had = with(app, |b| b.tab_mut(id).map(|t| std::mem::replace(&mut t.has_view, false)).unwrap_or(false));
    if had {
        let _ = engine::destroy(app, id);
        // Откроется сразу, если вкладка на экране, иначе — когда к ней вернутся.
        let _ = sync_view_locked(app, &turn);
        drop(turn);
        emit_now(app);
    }
}

/// Вкладка начала скачивать файл. Если её открыли только ради этого файла — закрываем
/// (как в Chrome), иначе просто убираем «идёт загрузка страницы».
#[cfg(desktop)]
pub(crate) fn tab_started_download(app: &AppHandle, id: u32, url: &str) {
    let close = with(app, |b| match b.tab_mut(id) {
        Some(t) => {
            t.loading = false;
            t.progress = 100;
            // страница так и не открылась: адрес тот же или заголовок остался «по адресу»
            t.url.is_empty() || t.url == url || t.title == core::title_from_url(&t.url)
        }
        None => false,
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if close {
            let _ = close_tab(app, id).await;
        } else {
            emit_now(&app);
        }
    });
}
fn activate(app: &AppHandle, id: u32) -> Res {
    let ok = with(app, |b| {
        if b.is_current(id) {
            b.active = id;
            b.reveal(id);
            b.save_session();
            true
        } else {
            false
        }
    });
    if !ok {
        return Err("нет такой вкладки".into());
    }
    sync_view(app)?;
    emit_now(app);
    Ok(())
}

fn open_tab(app: &AppHandle, url: Option<String>) -> Res {
    open_tab_ex(app, url, false)
}

fn open_tab_ex(app: &AppHandle, url: Option<String>, tor: bool) -> Res {
    open_tab_in(app, url, tor, 0)
}

/// Новая вкладка; `group` — сразу в группу, в её конец (0 — просто в конец полоски).
fn open_tab_in(app: &AppHandle, url: Option<String>, tor: bool, group: u32) -> Res {
    let url = url.unwrap_or_default();
    with(app, |b| {
        b.overlay = false;
        let tor = tor || (b.tor_mode && !url.is_empty());
        let id = b.add_tab_ex(url, tor);
        if group != 0 {
            b.group_tabs(&[id], Some(group), "", "");
            b.reveal(id);
        }
        b.save_session();
    });
    sync_view(app)?;
    emit_now(app);
    Ok(())
}

// ---------------------------------------------------------------- Tor

/// Запускает Tor (если ещё не запущен) и возвращает порт локального прокси.
/// Состояние подключения уходит интерфейсу событием `tor`.
fn ensure_tor(app: &AppHandle) -> Res<u16> {
    let dir = with(app, |b| b.root().join("tor"));
    let handle = tauri::async_runtime::handle();
    let _guard = handle.inner().enter();
    let ui = app.clone();
    tor::start(dir, move |s| {
        let _ = ui.emit_to(engine::UI, "tor", s);
    })
    .map_err(|e| format!("Tor: {e}"))
}

#[tauri::command]
async fn tor_status() -> tor::Status {
    tor::status()
}

/// Новая вкладка Tor (Windows): отдельный профиль, весь трафик через Tor.
#[tauri::command]
async fn new_tor_tab(app: AppHandle, input: Option<String>) -> Res {
    ensure_tor(&app)?;
    open_tab_ex(&app, input.and_then(|i| core::resolve_input(&i)), true)
}

/// Режим Tor (Android): системный WebView умеет прокси только для всего приложения сразу.
#[tauri::command]
async fn set_tor_mode(app: AppHandle, on: bool) -> Res {
    #[cfg(mobile)]
    {
        if on == with(&app, |b| b.tor_mode) {
            return Ok(());
        }
        if on {
            let port = ensure_tor(&app)?;
            mobile::set_proxy(&app, Some(port))?;
            with(&app, |b| b.enter_tor_mode());
        } else {
            // Сначала закрываем страницы из Tor и только потом включаем прямую сеть.
            for id in with(&app, |b| b.leave_tor_mode()) {
                let _ = engine::destroy(&app, id);
            }
            mobile::set_proxy(&app, None)?;
        }
        with(&app, |b| b.save_session());
        sync_view(&app)?;
        // Остальные открытые страницы загружаем заново уже через новый маршрут — когда Tor готов.
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            if on && !tor::wait_ready().await {
                return;
            }
            let ids = with(&handle, |b| {
                if b.tor_mode != on {
                    return Vec::new(); // режим уже снова переключили
                }
                b.tabs.iter().filter(|t| t.has_view).map(|t| t.id).collect()
            });
            for id in ids {
                let _ = engine::action(&handle, id, "reload");
            }
        });
        emit_now(&app);
        Ok(())
    }
    #[cfg(not(mobile))]
    {
        let _ = (app, on);
        Err("на Windows — вкладки Tor".into())
    }
}

// ---------------------------------------------------------------- вкладки: закрепление, порядок, цвет, звук

#[tauri::command]
async fn pin_tab(app: AppHandle, id: u32, on: bool) -> Res {
    with(&app, |b| {
        b.set_pinned(id, on);
        b.save_session();
    });
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn move_tab(app: AppHandle, id: u32, to: usize, group: Option<u32>) -> Res {
    with(&app, |b| {
        b.move_tab(id, to, group.unwrap_or(0));
        b.save_session();
    });
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn set_tab_color(app: AppHandle, id: u32, color: String) -> Res {
    check_color(&color)?;
    with(&app, |b| {
        if let Some(t) = b.tab_mut(id) {
            t.color = color;
        }
        b.save_session();
    });
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn mute_tab(app: AppHandle, id: u32, muted: bool) -> Res {
    let has_view = with(&app, |b| match b.tab_mut(id) {
        Some(t) => {
            t.muted = muted;
            t.has_view
        }
        None => false,
    });
    if has_view {
        engine::set_muted(&app, id, muted)?;
    }
    with(&app, |b| b.save_session());
    emit_now(&app);
    Ok(())
}

/// Плавающее окно (Picture-in-Picture) для видео активной вкладки — включить или выключить.
/// Ответ: on | off | novideo | error | err:<текст>.
#[tauri::command]
async fn toggle_pip(app: AppHandle) -> Res<String> {
    #[cfg(desktop)]
    {
        let id = active_view(&app).ok_or("нет открытой страницы")?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        desktop::pip(&app, id, tx)?;
        let r = tokio::time::timeout(std::time::Duration::from_secs(8), rx)
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_else(|| "error".into());
        match r.as_str() {
            "on" => desktop::pip_opened(id),
            "off" => desktop::pip_closed(id),
            _ => {}
        }
        Ok(r)
    }
    #[cfg(mobile)]
    {
        let _ = app;
        Err("not supported".into())
    }
}

fn check_color(color: &str) -> Res {
    let ok = color.is_empty() || (color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit()));
    if ok { Ok(()) } else { Err("bad color".into()) }
}

// ---------------------------------------------------------------- группы вкладок

/// Изменить группы и показать результат. `views` — вкладки, чьи окна движка нужно закрыть.
fn regroup(app: &AppHandle, f: impl FnOnce(&mut Browser) -> Vec<u32>) -> Res {
    let turn = views();
    let (views, moved) = with(app, |b| {
        let was = b.active;
        let views = f(b);
        b.save_session();
        (views, b.active != was)
    });
    for id in views {
        engine::destroy(app, id)?;
    }
    if moved {
        sync_view_locked(app, &turn)?;
    }
    emit_now(app);
    Ok(())
}

/// Собрать вкладки в новую (`group` пуст) или существующую группу. Ответ — номер группы.
#[tauri::command]
async fn group_tabs(app: AppHandle, ids: Vec<u32>, group: Option<u32>, name: String, color: String) -> Res<u32> {
    check_color(&color)?;
    let mut made = None;
    regroup(&app, |b| {
        made = b.group_tabs(&ids, group, &name, &color);
        Vec::new()
    })?;
    made.ok_or_else(|| "no tabs".into())
}

#[tauri::command]
async fn ungroup_tab(app: AppHandle, id: u32) -> Res {
    regroup(&app, |b| {
        b.ungroup_tab(id);
        Vec::new()
    })
}

#[tauri::command]
async fn edit_group(app: AppHandle, id: u32, name: String, color: String) -> Res {
    check_color(&color)?;
    regroup(&app, |b| {
        b.edit_group(id, &name, &color);
        Vec::new()
    })
}

#[tauri::command]
async fn collapse_group(app: AppHandle, id: u32, on: bool) -> Res {
    regroup(&app, |b| {
        b.collapse_group(id, on);
        Vec::new()
    })
}

#[tauri::command]
async fn move_group(app: AppHandle, id: u32, to: usize) -> Res {
    regroup(&app, |b| {
        b.move_group(id, to);
        Vec::new()
    })
}

/// Закрыть группу вместе с вкладками (`close`) или только расформировать.
#[tauri::command]
async fn remove_group(app: AppHandle, id: u32, close: bool) -> Res {
    regroup(&app, |b| {
        if close {
            return b.close_group(id);
        }
        b.dissolve_group(id);
        Vec::new()
    })
}

#[tauri::command]
async fn new_tab_in_group(app: AppHandle, group: u32) -> Res {
    open_tab_in(&app, None, false, group)
}

// ---------------------------------------------------------------- профили

#[derive(serde::Serialize)]
struct ProfileInfo {
    #[serde(flatten)]
    profile: spaces::Profile,
    account: Option<account::Account>,
    /// Сколько вкладок открыто (у профилей, которые в этом запуске не открывали, — 0).
    tabs: usize,
}

#[tauri::command]
async fn list_profiles(app: AppHandle) -> Vec<ProfileInfo> {
    let list: Vec<_> = with(&app, |b| {
        b.profiles.iter().map(|p| {
            let tabs = if p.id == b.profile { b.tabs.len() } else { b.parked.get(&p.id).map(|s| s.tabs.len()).unwrap_or(0) };
            (p.clone(), tabs)
        }).collect()
    });
    list.into_iter().map(|(profile, tabs)| ProfileInfo { account: account::load(&app, &profile.id), profile, tabs }).collect()
}

/// Открыть профиль: его вкладки, закладки, история и входы на сайты.
#[tauri::command]
async fn switch_profile(app: AppHandle, id: String) -> Res {
    if with(&app, |b| b.tor_mode) {
        return Err("tor mode".into());
    }
    with(&app, |b| {
        b.overlay = false;
        b.switch_profile(&id);
    });
    sync_view(&app)?;
    emit_now(&app);
    account::refresh(&app, false);
    Ok(())
}

/// Создать профиль и сразу открыть его.
#[tauri::command]
async fn new_profile(app: AppHandle, name: String, color: String) -> Res {
    check_color(&color)?;
    if !engine::profiles_supported(&app) {
        return Err("unsupported".into());
    }
    if with(&app, |b| b.tor_mode) {
        return Err("tor mode".into());
    }
    let id = with(&app, |b| b.add_profile(&name, &color));
    switch_profile(app, id).await
}

#[tauri::command]
async fn edit_profile(app: AppHandle, id: String, name: String, color: String) -> Res {
    check_color(&color)?;
    with(&app, |b| b.edit_profile(&id, &name, &color));
    emit_now(&app);
    Ok(())
}

/// Удалить профиль вместе с вкладками, закладками, историей и входами на сайты.
#[tauri::command]
async fn delete_profile(app: AppHandle, id: String) -> Res {
    let turn = views();
    let views = with(&app, |b| {
        b.overlay = false;
        b.delete_profile(&id)
    });
    let Some(views) = views else { return Err("not found".into()) };
    for v in views {
        let _ = engine::destroy(&app, v);
    }
    sync_view_locked(&app, &turn)?;
    emit_now(&app);
    // Хранилище движка освобождается не сразу после закрытия окон.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        engine::forget_profile(&app, &id).await;
    });
    Ok(())
}

/// Обработка событий движка (вызывается из главного потока платформы).
pub fn on_tab_event(app: &AppHandle, id: u32, ev: TabEvent) {
    if let TabEvent::OpenInNewTab(url) = ev {
        // Ссылка из вкладки Tor открывается тоже во вкладке Tor.
        // Из вкладки группы — в ту же группу. Android номер вкладки не сообщает: это открытая.
        let (tor, group, here) = with(app, |b| {
            let t = b.tab(if id == 0 { b.active } else { id });
            let (tor, group) = t.map(|t| (t.tor, t.group)).unwrap_or((false, 0));
            (tor, group, id == 0 || b.is_current(id))
        });
        if !here {
            with(app, |b| b.add_parked_tab(id, url));
            return;
        }
        let app = app.clone();
        let _ = app.emit_to(engine::UI, "hidepanel", ());
        tauri::async_runtime::spawn(async move {
            let _ = open_tab_in(&app, Some(url), tor, group);
        });
        return;
    }
    // Служебная пустая страница, с которой стартует вкладка, — не событие для пользователя.
    match &ev {
        TabEvent::Started(u) | TabEvent::Finished(u) | TabEvent::Url(u) if u == "about:blank" => return,
        TabEvent::Title(t) if t == "about:blank" => return,
        _ => {}
    }
    let mut moved: Option<String> = None;
    let loaded = matches!(ev, TabEvent::Finished(_));
    #[cfg(desktop)]
    if matches!(ev, TabEvent::Started(_)) && !with(app, |b| b.is_tor(id)) {
        desktop::guard(app, id);
    }
    let snap = with(app, |b| {
        let tor_mode = b.tor_mode;
        let mut visit: Option<(String, String)> = None;
        let mut retitle: Option<(String, String)> = None;
        {
            let Some(t) = b.tab_mut(id) else { return None };
            match ev {
                TabEvent::Started(url) => {
                    // Новая загрузка начинается с начала полоски, а не с прошлых 100%
                    // (на Android прогресс может прийти раньше этого события — тогда его не трогаем).
                    if !t.loading {
                        t.progress = 5;
                    }
                    t.loading = true;
                    if !url.is_empty() && url != "about:blank" {
                        // Ушли на другой сайт — кнопка звука снова только по звуку.
                        let host = |u: &str| url::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string));
                        if host(&url) != host(&t.url) {
                            t.had_audio = false;
                        }
                        t.tor |= tor_mode && url != t.url;
                        t.url = url;
                    }
                    #[cfg(desktop)]
                    desktop::pip_closed(id);
                }
                TabEvent::Finished(url) => {
                    t.loading = false;
                    t.progress = 100;
                    if !url.is_empty() && url != "about:blank" {
                        t.url = url;
                    }
                    if t.title.is_empty() {
                        t.title = core::title_from_url(&t.url);
                    }
                    visit = Some((t.url.clone(), t.title.clone()));
                }
                TabEvent::Url(url) => {
                    if url.is_empty() || url == "about:blank" || t.url == url {
                        return None;
                    }
                    t.tor |= tor_mode;
                    t.url = url;
                    moved = Some(t.url.clone());
                }
                TabEvent::Title(title) => {
                    let title = title.trim().to_string();
                    if title.is_empty() || t.title == title {
                        return None;
                    }
                    t.title = title;
                    retitle = Some((t.url.clone(), t.title.clone()));
                }
                TabEvent::Progress(p) => {
                    if t.progress == p {
                        return None;
                    }
                    t.progress = p;
                    // Android присылает прогресс и для догрузок без перехода (YouTube, ленты), а «страница
                    // загружена» — нет. 100% и есть конец загрузки, иначе вкладка «грузится» вечно.
                    t.loading = p < 100;
                }
                TabEvent::History { back, forward } => {
                    if t.can_back == back && t.can_forward == forward {
                        return None;
                    }
                    t.can_back = back;
                    t.can_forward = forward;
                }
                TabEvent::Audio { audible, muted } => {
                    if t.audible == audible && t.muted == muted && (t.had_audio || !audible) {
                        return None;
                    }
                    t.audible = audible;
                    t.muted = muted;
                    t.had_audio |= audible;
                }
                TabEvent::OpenInNewTab(_) => unreachable!(),
            }
        }
        // Вкладки Tor (и режим Tor) в историю не пишутся; фоновые вкладки других профилей — тоже,
        // иначе они попали бы в историю открытого.
        if b.is_tor(id) || !b.is_current(id) {
            visit = None;
            retitle = None;
        }
        if let Some((url, title)) = visit {
            b.record_visit(&url, &title);
            b.save_session();
        }
        if let Some((url, title)) = retitle {
            b.update_history_title(&url, &title);
            b.save_session();
        }
        Some(b.snapshot())
    });
    if let Some(snap) = snap {
        emit(app, snap);
    }
    if loaded {
        account::look(app, id);
    }
    // Адрес сменился без перезагрузки: в историю — через секунду, уже с новым заголовком.
    // Карты и ленты меняют адрес на каждое движение — такие промежуточные адреса не пишем.
    if let Some(url) = moved {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            with(&app, |b| {
                let Some(t) = b.tab(id).filter(|t| t.url == url && !t.loading).cloned() else { return };
                if !b.is_tor(id) && b.is_current(id) {
                    b.record_visit(&t.url, &t.title);
                }
                b.save_session();
            });
        });
    }
}

// ---------------------------------------------------------------- команды

#[tauri::command]
async fn init(app: AppHandle, top: f64, bottom: f64) -> Res<Snapshot> {
    engine::init(&app)?;
    engine::configure(&app)?;
    with(&app, |b| {
        b.top = top;
        b.bottom = bottom;
        b.overlay = false;
    });
    engine::layout(&app, top, bottom)?;
    sync_view(&app)?;
    account::refresh(&app, false);
    Ok(with(&app, |b| b.snapshot()))
}

#[tauri::command]
async fn set_viewport(app: AppHandle, top: f64, bottom: f64, left: Option<f64>, right: Option<f64>) -> Res {
    let (left, right) = (left.unwrap_or(0.0), right.unwrap_or(0.0));
    let changed = with(&app, |b| {
        let changed = (b.top - top).abs() > 0.5
            || (b.bottom - bottom).abs() > 0.5
            || (b.left - left).abs() > 0.5
            || (b.right - right).abs() > 0.5;
        b.top = top;
        b.bottom = bottom;
        b.left = left;
        b.right = right;
        changed
    });
    if changed {
        engine::layout(&app, top, bottom)?;
    }
    Ok(())
}

#[tauri::command]
async fn new_tab(app: AppHandle, input: Option<String>) -> Res {
    open_tab(&app, input.and_then(|i| core::resolve_input(&i)))
}

#[tauri::command]
async fn close_tab(app: AppHandle, id: u32) -> Res {
    // Закреплённую вкладку закрыть нельзя — сначала открепить.
    if with(&app, |b| b.tab(id).map(|t| t.pinned).unwrap_or(false)) {
        emit_now(&app);
        return Ok(());
    }
    let turn = views();
    let (had_view, new_active) = with(&app, |b| {
        let had = b.tab(id).map(|t| t.has_view).unwrap_or(false);
        let next = b.remove_tab(id);
        b.save_session();
        (had, next)
    });
    if had_view {
        engine::destroy(&app, id)?;
    }
    if new_active.is_some() {
        sync_view_locked(&app, &turn)?;
    }
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn activate_tab(app: AppHandle, id: u32) -> Res {
    with(&app, |b| b.overlay = false);
    activate(&app, id)
}

#[tauri::command]
async fn navigate(app: AppHandle, input: String) -> Res {
    let turn = views();
    let plan = with(&app, |b| {
        let url = core::resolve_input(&input)?;
        b.overlay = false;
        let id = b.active;
        let tor_mode = b.tor_mode;
        let t = b.tab_mut(id)?;
        t.tor |= tor_mode;
        t.url = url.clone();
        t.loading = true;
        t.progress = 5;
        if t.title.is_empty() {
            t.title = core::title_from_url(&url);
        }
        Some((id, url, t.has_view))
    });
    let Some((id, url, has_view)) = plan else { return Ok(()) };
    if has_view {
        engine::navigate(&app, id, &url)?;
    }
    sync_view_locked(&app, &turn)?;
    emit_now(&app);
    engine::focus(&app, id);
    Ok(())
}

fn active_view(app: &AppHandle) -> Option<u32> {
    with(app, |b| b.active_tab().filter(|t| t.has_view).map(|t| t.id))
}

#[tauri::command]
async fn go_back(app: AppHandle) -> Res {
    match active_view(&app) {
        Some(id) => engine::action(&app, id, "back"),
        None => Ok(()),
    }
}

#[tauri::command]
async fn go_forward(app: AppHandle) -> Res {
    match active_view(&app) {
        Some(id) => engine::action(&app, id, "forward"),
        None => Ok(()),
    }
}

#[tauri::command]
async fn reload(app: AppHandle) -> Res {
    match active_view(&app) {
        Some(id) => engine::action(&app, id, "reload"),
        None => Ok(()),
    }
}

#[tauri::command]
async fn stop(app: AppHandle) -> Res {
    match active_view(&app) {
        Some(id) => {
            engine::action(&app, id, "stop")?;
            with(&app, |b| {
                if let Some(t) = b.tab_mut(id) {
                    t.loading = false;
                }
            });
            emit_now(&app);
            Ok(())
        }
        None => Ok(()),
    }
}

/// Возвращает активную вкладку на стартовую страницу.
#[tauri::command]
async fn go_home(app: AppHandle) -> Res {
    let turn = views();
    let id = with(&app, |b| {
        b.overlay = false;
        let id = b.active;
        let t = b.tab_mut(id)?;
        let had = t.has_view;
        *t = core::Tab { id, tor: t.tor, pinned: t.pinned, color: std::mem::take(&mut t.color), group: t.group, muted: t.muted, ..Default::default() };
        b.save_session();
        had.then_some(id)
    });
    if let Some(id) = id {
        engine::destroy(&app, id)?;
    }
    sync_view_locked(&app, &turn)?;
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn set_overlay(app: AppHandle, open: bool, has_focus: Option<bool>) -> Res {
    let changed = with(&app, |b| std::mem::replace(&mut b.overlay, open) != open);
    if changed {
        #[cfg(desktop)]
        desktop::UI_HAS_FOCUS.store(has_focus.unwrap_or(false), std::sync::atomic::Ordering::Relaxed);
        #[cfg(not(desktop))]
        let _ = has_focus;
        sync_view(&app)?;
    }
    Ok(())
}

#[tauri::command]
async fn toggle_bookmark(app: AppHandle, url: Option<String>, title: Option<String>) -> Res<bool> {
    let added = with(&app, |b| {
        let (u, t) = match url {
            Some(u) => (u, title.unwrap_or_default()),
            None => {
                let tab = b.active_tab().cloned().unwrap_or_default();
                (tab.url, tab.title)
            }
        };
        b.toggle_bookmark(&u, &t)
    });
    emit_now(&app);
    Ok(added)
}

#[tauri::command]
async fn remove_bookmark(app: AppHandle, url: String) -> Res {
    with(&app, |b| b.remove_bookmark(&url));
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn get_history(app: AppHandle, query: String, limit: Option<usize>) -> Res<Vec<HistoryEntry>> {
    Ok(with(&app, |b| b.search_history(&query, limit.unwrap_or(300))))
}

#[tauri::command]
async fn clear_history(app: AppHandle) -> Res {
    with(&app, |b| b.clear_history());
    Ok(())
}

#[tauri::command]
async fn clear_data(app: AppHandle) -> Res {
    account::forget(&app, &with(&app, |b| b.profile.clone())); // вместе с cookie пропадает и вход
    engine::clear_data(&app)
}

/// Закрепить сайт на стартовой странице. Без адреса — текущую страницу.
#[tauri::command]
async fn add_pin(app: AppHandle, input: Option<String>, title: Option<String>) -> Res {
    with(&app, |b| {
        let (url, t) = match input.as_deref().and_then(core::resolve_input) {
            Some(u) => (u, title.unwrap_or_default()),
            None => {
                let tab = b.active_tab().cloned().unwrap_or_default();
                (tab.url, title.unwrap_or(tab.title))
            }
        };
        b.add_pin(&url, &t);
    });
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn remove_pin(app: AppHandle, url: String) -> Res {
    with(&app, |b| b.remove_pin(&url));
    emit_now(&app);
    Ok(())
}

#[tauri::command]
async fn set_settings(app: AppHandle, settings: Settings) -> Res {
    let (was, on) = (with(&app, |b| b.settings.show_account), settings.show_account);
    if was && !on {
        account::forget_all(&app);
    }
    let changed = with(&app, |b| {
        let changed = b.settings.filters_differ(&settings);
        adblock::configure(&settings);
        b.set_settings(settings);
        changed
    });
    if on && !was {
        account::refresh(&app, true);
    }
    if changed {
        // Фильтры и правила cookie задаются при создании вкладки — пересоздаём открытые.
        engine::configure(&app)?;
        let turn = views();
        let ids = with(&app, |b| {
            b.all_tabs_mut()
                .filter(|t| t.has_view)
                .map(|t| {
                    t.has_view = false;
                    t.id
                })
                .collect::<Vec<_>>()
        });
        for id in ids {
            engine::destroy(&app, id)?;
        }
        sync_view_locked(&app, &turn)?;
    }
    emit_now(&app);
    Ok(())
}

/// Подсказки Google для набранного текста (как в Chrome). Интерфейс сам не может их
/// запросить: сервер подсказок не отдаёт CORS-заголовки. Пусто, если подсказки выключены.
#[tauri::command]
async fn search_suggest(app: AppHandle, query: String, lang: String) -> Res<Vec<String>> {
    let q = query.trim().to_string();
    if q.is_empty() || q.len() > 200 || !with(&app, |b| b.settings.search_suggestions) {
        return Ok(Vec::new());
    }
    let lang: String = lang.chars().filter(|c| c.is_ascii_alphabetic()).take(5).collect();
    let enc: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
    let path = format!("/complete/search?client=firefox&ie=utf-8&oe=utf-8&hl={lang}&q={enc}");
    let body = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            let _ = &app;
            win::https_get("suggestqueries.google.com", &path, 1024 * 1024)
        }
        #[cfg(target_os = "android")]
        {
            mobile::http_get(&app, &format!("https://suggestqueries.google.com{path}")).map(String::into_bytes)
        }
        #[cfg(not(any(windows, target_os = "android")))]
        {
            let _ = (&app, &path);
            None::<Vec<u8>>
        }
    })
    .await
    .ok()
    .flatten();
    // Ответ: ["запрос", ["вариант 1", "вариант 2", …], …]
    // Сбой сети — ошибка, а не пустой список: интерфейс не должен запомнить «подсказок нет».
    body.and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get(1).and_then(|a| a.as_array()).cloned())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).take(8).collect())
        .ok_or_else(|| "no suggestions".into())
}

/// Скачанный установщик новой версии: ставится молча, когда Ferrum закрывается.
#[cfg(windows)]
static PENDING_UPDATE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

const UPDATE_PREFIX: &str = "https://github.com/thelolsus/ferrum-browser/releases/download/";

/// Автообновление (Windows): скачать установщик в фоне.
/// Ok(true) — готово, поставится при закрытии (или сразу через `restart_to_update`);
/// Ok(false) — Ferrum запущен без установки (из zip) или это не Windows: обновлять вручную.
#[tauri::command]
async fn download_update(url: String) -> Res<bool> {
    if !url.starts_with(UPDATE_PREFIX) || !url.ends_with("-setup.exe") {
        return Err("bad update url".into());
    }
    #[cfg(windows)]
    {
        if !win::is_installed() {
            return Ok(false);
        }
        let path = tauri::async_runtime::spawn_blocking(move || win::download_update(&url))
            .await
            .map_err(|e| e.to_string())?
            .ok_or("download failed")?;
        *PENDING_UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Ok(false)
    }
}

/// «Перезапустить и обновить»: установщик с полоской прогресса, потом Ferrum откроется снова.
#[tauri::command]
async fn restart_to_update(app: AppHandle) -> Res {
    #[cfg(windows)]
    {
        let path = PENDING_UPDATE.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("no update")?;
        if !win::launch_installer(&path, "/P /R /UPDATE") {
            return Err("installer failed".into());
        }
        app.exit(0);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("not supported".into())
    }
}
// ---------------------------------------------------------------- окно (Windows)

/// Кнопки окна без рамки: minimize | maximize | close | drag | resize_top.
#[tauri::command]
async fn window_ctl(app: AppHandle, action: String) -> Res {
    #[cfg(desktop)]
    return desktop::window_ctl(&app, &action);
    #[cfg(mobile)]
    {
        let _ = (app, action);
        Ok(())
    }
}

#[tauri::command]
async fn set_fullscreen(app: AppHandle, on: bool) -> Res {
    #[cfg(desktop)]
    return desktop::set_fullscreen(&app, on);
    #[cfg(mobile)]
    {
        let _ = (app, on);
        Ok(())
    }
}

// ---------------------------------------------------------------- загрузки

#[tauri::command]
async fn get_downloads() -> Vec<downloads::Download> {
    downloads::list()
}

/// pause | resume | cancel | open | show | remove
#[tauri::command]
async fn download_action(app: AppHandle, id: u64, action: String) -> Res {
    let d = downloads::get(id).ok_or("нет такой загрузки")?;
    if action == "remove" {
        if d.state == "progress" || d.state == "paused" {
            let _ = engine::download_action(&app, &d, "cancel");
        }
        downloads::remove(&app, id);
        return Ok(());
    }
    engine::download_action(&app, &d, &action)
}

#[tauri::command]
async fn clear_downloads(app: AppHandle) {
    downloads::clear(&app);
}

// ---------------------------------------------------------------- фон стартовой страницы

fn image_file(app: &AppHandle, name: &str) -> std::path::PathBuf {
    with(app, |b| b.root().join(name))
}

fn save_image(file: std::path::PathBuf, data: String) -> Res {
    if data.is_empty() {
        let _ = std::fs::remove_file(file);
        return Ok(());
    }
    if !data.starts_with("data:image/") {
        return Err("not an image".into());
    }
    std::fs::write(file, data).map_err(|e| e.to_string())
}

/// Своя картинка фона (data:-адрес) или пусто.
#[tauri::command]
async fn get_background(app: AppHandle) -> String {
    std::fs::read_to_string(image_file(&app, "background.txt")).unwrap_or_default()
}

#[tauri::command]
async fn set_background(app: AppHandle, data: String) -> Res {
    save_image(image_file(&app, "background.txt"), data)
}

/// Закладки из файла .html (его умеет сохранять любой браузер; разбирает файл интерфейс).
#[tauri::command]
async fn import_bookmarks(app: AppHandle, list: Vec<core::Bookmark>) -> usize {
    let n = with(&app, |b| b.import_bookmarks(list));
    emit_now(&app);
    n
}

#[tauri::command]
async fn exit_app(app: AppHandle) -> Res {
    engine::exit(&app)
}

/// Для проверок: FERRUM_PROFILE=папка запускает отдельный Ferrum со своими данными,
/// не мешая уже открытому.
pub(crate) fn profile_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("FERRUM_PROFILE").filter(|v| !v.is_empty()).map(Into::into)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Без WebView2 окно не создать: предлагаем установить его, а не падаем молча.
    #[cfg(windows)]
    if !win::ensure_webview2() {
        return;
    }
    let builder = tauri::Builder::default();
    // Повторный запуск (например, по ссылке) не открывает второе окно, а передаёт адрес первому.
    #[cfg(desktop)]
    let builder = if profile_dir().is_some() { builder } else { builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        desktop::focus_window(app);
        if let Some(arg) = args.into_iter().skip(1).find(|a| !a.starts_with('-')) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(url) = core::resolve_input(&arg) {
                    let _ = app.emit_to(engine::UI, "hidepanel", ());
                    let _ = open_tab(&app, Some(url));
                }
            });
        }
    })) };
    #[cfg(mobile)]
    let builder = builder.plugin(mobile::plugin());
    let result = builder
        .register_uri_scheme_protocol("wall", |ctx, req| {
            let path = ctx.app_handle().try_state::<AppState>().map(|s| s.0.lock().unwrap_or_else(|e| e.into_inner()).root().join("wallpaper.bin"));
            wallpaper::serve(ctx, req, path)
        })
        .setup(|app| {
            let dir = profile_dir().unwrap_or_else(|| {
                app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("ferrum"))
            });
            let mut browser = Browser::load(dir);
            // Ferrum.exe https://example.com — открыть адрес в новой вкладке.
            #[cfg(desktop)]
            if let Some(arg) = std::env::args().skip(1).find(|a| !a.starts_with('-')) {
                if let Some(url) = core::resolve_input(&arg) {
                    browser.add_tab(url);
                }
            }
            adblock::configure(&browser.settings);
            downloads::load(browser.root());
            app.manage(AppState(Mutex::new(browser)));
            #[cfg(desktop)]
            desktop::setup(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            init,
            set_viewport,
            new_tab,
            close_tab,
            activate_tab,
            navigate,
            go_back,
            go_forward,
            reload,
            stop,
            go_home,
            set_overlay,
            toggle_bookmark,
            remove_bookmark,
            get_history,
            clear_history,
            clear_data,
            set_settings,
            add_pin,
            remove_pin,
            download_update,
            search_suggest,
            restart_to_update,
            exit_app,
            window_ctl,
            set_fullscreen,
            get_downloads,
            download_action,
            clear_downloads,
            get_background,
            set_background,
            group_tabs,
            ungroup_tab,
            edit_group,
            collapse_group,
            move_group,
            remove_group,
            new_tab_in_group,
            list_profiles,
            switch_profile,
            new_profile,
            edit_profile,
            delete_profile,
            account::get_account,
            wallpaper::wallpaper_chunk,
            wallpaper::wallpaper_done,
            wallpaper::desktop_wallpaper,
            import_bookmarks,
            #[cfg(windows)]
            import::import_sources,
            #[cfg(windows)]
            import::import_run,
            #[cfg(windows)]
            extensions::ext_list,
            #[cfg(windows)]
            extensions::ext_prepare,
            #[cfg(windows)]
            extensions::ext_install,
            #[cfg(windows)]
            extensions::ext_enable,
            #[cfg(windows)]
            extensions::ext_remove,
            #[cfg(windows)]
            extensions::ext_update,
            #[cfg(windows)]
            extensions::ext_open,
            #[cfg(windows)]
            extensions::ext_close,
            tor_status,
            new_tor_tab,
            set_tor_mode,
            pin_tab,
            move_tab,
            set_tab_color,
            mute_tab,
            toggle_pip,
        ])
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|_app, event| {
                // Ferrum закрывается — ставим скачанное обновление молча.
                #[cfg(windows)]
                if let tauri::RunEvent::Exit = event {
                    if let Some(path) = PENDING_UPDATE.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        win::launch_installer(&path, "/S /UPDATE");
                    }
                }
                #[cfg(not(windows))]
                let _ = event;
            })
        });
    if let Err(e) = result {
        #[cfg(windows)]
        win::error_box(&e.to_string());
        #[cfg(not(windows))]
        eprintln!("Ferrum: {e}");
    }
}
