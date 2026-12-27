//! Windows (и другие десктопы): одно окно, в нём интерфейс и по WebView2 на вкладку.

use crate::{on_tab_event, AppState, Res, TabEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::window::WindowBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl, Window};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Экономия памяти: вкладка в фоне сразу просит у WebView2 меньше памяти,
// через SUSPEND_AFTER замораживается (скрипты и таймеры стоят, часть памяти отдаётся),
// через DISCARD_AFTER выгружается совсем и загрузится заново при открытии.
// Страницы, играющие звук, WebView2 сам не замораживает.
const SUSPEND_AFTER: Duration = Duration::from_secs(5 * 60);
const DISCARD_AFTER: Duration = Duration::from_secs(60 * 60);
const TICK: Duration = Duration::from_secs(30);

/// Для проверки: FERRUM_SLEEP_TEST=1 — заморозка через 20 с, выгрузка через 60 с.
fn limits() -> (Duration, Duration) {
    if std::env::var_os("FERRUM_SLEEP_TEST").is_some() {
        (Duration::from_secs(20), Duration::from_secs(60))
    } else {
        (SUSPEND_AFTER, DISCARD_AFTER)
    }
}

/// Фоновые вкладки: с какого момента скрыта и заморожена ли.
static HIDDEN: Mutex<BTreeMap<u32, (Instant, bool)>> = Mutex::new(BTreeMap::new());

fn hidden() -> std::sync::MutexGuard<'static, BTreeMap<u32, (Instant, bool)>> {
    HIDDEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Аргументы движка. Все веб-представления окна делят одно окружение WebView2,
/// поэтому аргументы обязаны совпадать: считаем их один раз при запуске.
static BROWSER_ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn browser_args(app: &AppHandle) -> &'static str {
    BROWSER_ARGS.get_or_init(|| {
        // Стандартные аргументы Tauri: без мини-меню Edge и SmartScreen.
        let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection");
        if crate::with(app, |b| b.settings.few_processes) {
            // Меньше процессов-«рендереров». Видеокарту оставляем в своём процессе:
            // с --in-process-gpu WebGPU не получает видеокарту (игры, 3D-сайты пишут «нет ускорения»).
            // Изоляцию сайтов НЕ выключаем (--disable-site-isolation-trials): проверка Cloudflare
            // («Подтвердите, что вы человек») это замечает и крутится по кругу.
            args.push_str(" --renderer-process-limit=1");
        }
        args
    })
}

/// Профиль интерфейса внутри той же папки данных. Сайты — в профиле по умолчанию, расширения
/// ставятся туда же и до интерфейса (а значит, до команд ядра) не дотягиваются.
const UI_PROFILE: [u8; 16] = *b"ferrum-interface";

/// Хранилище профиля Ferrum внутри той же папки данных: свои cookie, входы, расширения.
/// Номер профиля — ровно 16 знаков, он и служит именем; у основного профиля имени нет.
fn site_profile<R: tauri::Runtime>(b: WebviewBuilder<R>, profile: Option<String>) -> WebviewBuilder<R> {
    match profile.and_then(|p| <[u8; 16]>::try_from(p.as_bytes()).ok()) {
        Some(key) => b.profile_identifier(key),
        None => b,
    }
}

/// Хранилище открытого профиля — для окошек расширений и служебных представлений.
fn current_profile(app: &AppHandle) -> Option<String> {
    crate::with(app, |b| Some(b.profile.clone()).filter(|p| !p.is_empty()))
}

pub fn profiles_supported(_app: &AppHandle) -> bool {
    true
}

/// Стереть хранилище удалённого профиля. Не вышло (ещё занято) — доделает уборка при запуске.
pub async fn forget_profile(app: &AppHandle, id: &str) {
    if let Ok(key) = <[u8; 16]>::try_from(id.as_bytes()) {
        let _ = app.remove_profile(key).await;
    }
}

/// При запуске: стереть хранилища профилей, которых больше нет.
fn sweep_profiles(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let Ok(found) = app.fetch_profile_identifiers().await else { return };
        let known: Vec<String> = crate::with(&app, |b| b.profiles.iter().map(|p| p.id.clone()).collect());
        for key in found {
            if key != UI_PROFILE && !known.iter().any(|k| k.as_bytes() == key) {
                let _ = app.remove_profile(key).await;
            }
        }
    });
}

/// Общее для всех представлений одного окружения WebView2: папка данных (FERRUM_PROFILE —
/// своя для отдельного экземпляра), аргументы движка, расширения. Должно совпадать у всех.
fn with_profile<R: tauri::Runtime>(b: WebviewBuilder<R>, app: &AppHandle) -> WebviewBuilder<R> {
    let b = b.additional_browser_args(browser_args(app)).browser_extensions_enabled(true);
    match crate::profile_dir() {
        Some(d) => b.data_directory(d.join("EBWebView")),
        None => b,
    }
}

/// Профиль вкладок Tor: отдельная папка WebView2 (свои cookie, кэш), очищается при запуске.
fn tor_profile(app: &AppHandle) -> std::path::PathBuf {
    crate::profile_dir()
        .or_else(|| app.path().app_local_data_dir().ok())
        .unwrap_or_else(std::env::temp_dir)
        .join("EBWebView-Tor")
}

/// Аргументы движка для вкладок Tor (у их профиля своё окружение WebView2):
/// всё через SOCKS5 к встроенному Tor; имена сайтов разрешает Tor, а не система
/// (локальный DNS запрещён правилом), WebRTC не ходит мимо прокси.
static TOR_ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn tor_args(app: &AppHandle, port: u16) -> &'static str {
    TOR_ARGS.get_or_init(|| {
        format!(
            "{} --proxy-server=socks5://127.0.0.1:{port} --host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE 127.0.0.1\" --force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            browser_args(app)
        )
    })
}

fn memory_saver(app: &AppHandle) -> bool {
    crate::with(app, |b| b.settings.memory_saver)
}

/// Раз в TICK проверяет фоновые вкладки (в главном потоке).
fn tick(app: &AppHandle) {
    if !memory_saver(app) {
        hidden().clear();
        return;
    }
    let now = Instant::now();
    let (suspend_after, discard_after) = limits();
    let (mut suspend, mut discard) = (Vec::new(), Vec::new());
    let audible = crate::with(app, |b| b.audible_ids());
    {
        let mut map = hidden();
        for (&id, (since, suspended)) in map.iter_mut() {
            // Музыка в фоне и видео в плавающем окне: вкладку не трогаем, отсчёт — с тишины.
            if audible.contains(&id) || in_pip(id) {
                (*since, *suspended) = (now, false);
                continue;
            }
            let age = now.duration_since(*since);
            if age >= discard_after {
                discard.push(id);
            } else if age >= suspend_after && !*suspended {
                *suspended = true;
                suspend.push(id);
            }
        }
        for id in &discard {
            map.remove(id);
        }
    }
    for id in suspend {
        if let Some(wv) = app.get_webview(&label(id)) {
            let _ = wv.with_webview(move |pw| {
                let _ = unsafe { webview2::suspend(&pw.controller(), id) };
            });
        }
    }
    if !discard.is_empty() {
        // Не здесь: очередь к страницам в главном потоке ждать нельзя (см. crate::views).
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || discard.into_iter().for_each(|id| crate::discard_tab(&app, id)));
    }
}

/// Метка веб-представления интерфейса.
pub const UI: &str = "ui";
const MAIN: &str = "main";
const TAB_PREFIX: &str = "tab-";

fn label(id: u32) -> String {
    format!("{TAB_PREFIX}{id}")
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    // Вкладки Tor ничего не хранят между запусками.
    let _ = std::fs::remove_dir_all(tor_profile(app));
    sweep_profiles(app);
    let window = WindowBuilder::new(app, MAIN)
        .title("Ferrum")
        .inner_size(1280.0, 820.0)
        .min_inner_size(480.0, 360.0)
        // Без системной рамки и заголовка: вкладки в самом верху, кнопки окна рисует интерфейс.
        // Изменять размер можно за края (тень окна) и за верхнюю кромку (см. window_ctl).
        .decorations(false)
        .build()?;
    let size = window.inner_size()?;
    window.add_child(
        with_profile(WebviewBuilder::new(UI, WebviewUrl::App("index.html".into())), app)
            .profile_identifier(UI_PROFILE)
            .auto_resize(),
        LogicalPosition::new(0.0, 0.0),
        size,
    )?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. } = event {
            let (top, bottom) = {
                let st = handle.state::<AppState>();
                let b = st.0.lock().unwrap_or_else(|e| e.into_inner());
                (b.top, b.bottom)
            };
            let _ = layout(&handle, top, bottom);
            emit_window_state(&handle);
        }
    });
    let handle = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(if std::env::var_os("FERRUM_SLEEP_TEST").is_some() { Duration::from_secs(5) } else { TICK });
        let h = handle.clone();
        if handle.run_on_main_thread(move || tick(&h)).is_err() {
            break;
        }
    });
    Ok(())
}

fn main_window(app: &AppHandle) -> Res<Window> {
    app.get_window(MAIN).ok_or_else(|| "окно не найдено".to_string())
}

fn content_rect(window: &Window, top: f64, bottom: f64) -> Res<Rect> {
    let scale = window.scale_factor().map_err(err)?;
    let size = window.inner_size().map_err(err)?.to_logical::<f64>(scale);
    let (left, right) = crate::with(window.app_handle(), |b| (b.left, b.right));
    Ok(Rect {
        position: LogicalPosition::new(left, top).into(),
        size: LogicalSize::new((size.width - left - right).max(1.0), (size.height - top - bottom).max(1.0)).into(),
    })
}

/// Сообщает интерфейсу, развёрнуто ли окно и включён ли полный экран.
fn emit_window_state(app: &AppHandle) {
    use tauri::Emitter;
    if let Some(w) = app.get_window(MAIN) {
        let state = serde_json::json!({
            "maximized": w.is_maximized().unwrap_or(false),
            "fullscreen": w.is_fullscreen().unwrap_or(false),
        });
        let _ = app.emit_to(UI, "window", state);
    }
}

/// Кнопки окна: minimize | maximize | close | drag | resize_top | state.
pub fn window_ctl(app: &AppHandle, action: &str) -> Res {
    let w = main_window(app)?;
    match action {
        "minimize" => w.minimize(),
        "maximize" => {
            if w.is_maximized().unwrap_or(false) {
                w.unmaximize()
            } else {
                w.maximize()
            }
        }
        "close" => w.close(),
        "drag" => w.start_dragging(),
        "resize_top" => w.start_resize_dragging(tauri_runtime::ResizeDirection::North),
        "state" => {
            emit_window_state(app);
            Ok(())
        }
        _ => Ok(()),
    }
    .map_err(err)
}

pub fn set_fullscreen(app: &AppHandle, on: bool) -> Res {
    main_window(app)?.set_fullscreen(on).map_err(err)?;
    emit_window_state(app);
    Ok(())
}

/// Загрузки WebView2 (живут в главном потоке): номер загрузки → операция.
mod ops {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation;
    thread_local! {
        pub static OPS: RefCell<HashMap<u64, ICoreWebView2DownloadOperation>> = RefCell::new(HashMap::new());
    }
}

pub fn download_action(app: &AppHandle, d: &crate::downloads::Download, action: &str) -> Res {
    match action {
        "open" => {
            if !crate::win::open_path(&d.path) {
                return Err("не удалось открыть файл".into());
            }
            Ok(())
        }
        "show" => {
            crate::win::reveal(&d.path);
            Ok(())
        }
        "pause" | "resume" | "cancel" => {
            let (id, action) = (d.id, action.to_string());
            app.run_on_main_thread(move || {
                // Копию берём заранее: Cancel() сразу вызывает StateChanged, который правит карту.
                let op = ops::OPS.with(|m| m.borrow().get(&id).cloned());
                if let Some(op) = op {
                    let _ = unsafe {
                        match action.as_str() {
                            "pause" => op.Pause(),
                            "resume" => op.Resume(),
                            _ => op.Cancel(),
                        }
                    };
                }
            })
            .map_err(err)
        }
        _ => Ok(()),
    }
}

fn tab_webviews(window: &Window) -> impl Iterator<Item = (u32, tauri::Webview)> {
    window.webviews().into_iter().filter_map(|w| {
        let id = w.label().strip_prefix(TAB_PREFIX)?.parse().ok()?;
        Some((id, w))
    })
}

pub fn init(_app: &AppHandle) -> Res {
    Ok(())
}

/// На Windows настройки фильтров читаются при создании каждой вкладки.
pub fn configure(_app: &AppHandle) -> Res {
    Ok(())
}

/// `tor` — порт прокси Tor, если вкладка ходит через Tor.
pub fn create(app: &AppHandle, id: u32, url: &str, top: f64, bottom: f64, tor: Option<u16>, muted: bool) -> Res {
    let window = main_window(app)?;
    let url: tauri::Url = url.parse().map_err(err)?;
    // Движок этой вкладки ещё жив: он скрыто докачивает файл (см. ORPHANS). Берём его обратно.
    if let Some(wv) = app.get_webview(&label(id)) {
        if let Ok(mut o) = ORPHANS.lock() {
            o.remove(&id);
        }
        set_muted(app, id, muted)?;
        return wv.navigate(url).map_err(err);
    }
    let (a1, a2, a3) = (app.clone(), app.clone(), app.clone());
    let filters = crate::adblock::config();
    let script = crate::adblock::page_script(&filters);
    // Сначала пустая страница: фильтр запросов должен встать до загрузки сайта.
    let blank = WebviewBuilder::new(label(id), WebviewUrl::External("about:blank".parse().unwrap()));
    let mut builder = match tor {
        Some(port) => blank.data_directory(tor_profile(app)).additional_browser_args(tor_args(app, port)),
        None => site_profile(with_profile(blank, app), crate::with(app, |b| b.engine_profile(id))),
    }
    .zoom_hotkeys_enabled(true);
    if !script.is_empty() {
        builder = builder.initialization_script_for_all_frames(script);
    }
    let builder = builder
        .on_page_load(move |_wv, payload| {
            let url = payload.url().to_string();
            let ev = match payload.event() {
                PageLoadEvent::Started => TabEvent::Started(url),
                PageLoadEvent::Finished => TabEvent::Finished(url),
            };
            on_tab_event(&a1, id, ev);
        })
        .on_document_title_changed(move |_wv, title| on_tab_event(&a2, id, TabEvent::Title(title)))
        .on_new_window(move |url, features| {
            // Всплывающие окна с размером (вход через Google и т.п.) оставляем окнами,
            // обычные target=_blank открываем новой вкладкой.
            if features.size().is_some() {
                NewWindowResponse::Allow
            } else {
                on_tab_event(&a3, id, TabEvent::OpenInNewTab(url.to_string()));
                NewWindowResponse::Deny
            }
        });
    let rect = content_rect(&window, top, bottom)?;
    let wv = window.add_child(builder, rect.position, rect.size).map_err(err)?;
    // Строгая защита Edge обрывает запросы к рекламным доменам ошибкой — по ней сайты замечают
    // блокировщик. Когда блокировщик включён, рекламу режет он сам (пустым ответом 200),
    // а защита Edge остаётся «сбалансированной».
    let strict = filters.block_third_party_cookies && !filters.block_ads;
    let app_for_install = app.clone();
    wv.with_webview(move |pw| {
        if let Err(e) = unsafe { webview2::install(&pw.controller(), strict, &app_for_install, id) } {
            eprintln!("Ferrum: фильтр не установлен: {e}");
        }
        let _ = unsafe { webview2::audio(&pw.controller(), &app_for_install, id, muted) };
    })
    .map_err(err)?;
    // Команды выполняются в главном потоке по очереди: фильтр встанет раньше навигации.
    wv.navigate(url).map_err(err)?;
    if tor.is_none() {
        guard(app, id);
    }
    Ok(())
}

// ---------------------------------------------------------------- сторож замершей страницы
//
// Изредка (примерно один запуск из ста, чаще первый) у WebView2 при старте зависает служба
// хранилища: любое обращение сайта к sessionStorage останавливает его страницу навсегда. Им
// пользуется почти каждый сайт, поэтому «не открывается ничего», пока не перезапустишь браузер.
// Перезапускать весь Ferrum незачем: движок сам поднимает завершённую службу заново.

/// Когда после начала загрузки спрашивать страницу, жива ли она (промежутки).
const GUARD_STEPS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(3),
    Duration::from_secs(6),
    Duration::from_secs(12),
];

/// Присмотреть за страницей вкладки после начала загрузки. Новая загрузка начинает отсчёт заново.
pub fn guard(app: &AppHandle, id: u32) {
    static ROUNDS: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let rounds = || ROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    let my = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    rounds().insert(id, my);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for wait in GUARD_STEPS {
            tokio::time::sleep(wait).await;
            if rounds().get(&id) != Some(&my) {
                return;
            }
            let Some(wv) = app.get_webview(&label(id)) else { break };
            // Замороженная ради памяти вкладка и не должна отвечать.
            let asleep = || hidden().get(&id).is_some_and(|(_, suspended)| *suspended);
            if asleep() || answers(&wv).await || asleep() {
                continue;
            }
            rescue(&app, id, &wv).await;
        }
        let mut r = rounds();
        if r.get(&id) == Some(&my) {
            r.remove(&id);
        }
    });
}

/// Отвечает ли страница: простейший скрипт должен выполниться быстро.
async fn answers(wv: &tauri::Webview) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(2), eval(wv, "1")).await, Ok(Some(_)))
}

/// Страница замерла. Виновата служба хранилища — перезапускаем её и открываем страницу заново.
/// Занятую своим делом страницу не трогаем.
async fn rescue(app: &AppHandle, id: u32, wv: &tauri::Webview) {
    // Замерли сразу несколько вкладок — разбираемся по одной: первая починит всех.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = match ONE.try_lock() {
        Ok(turn) => turn,
        Err(_) => {
            let turn = ONE.lock().await;
            if answers(wv).await {
                return;
            }
            turn
        }
    };
    if storage_alive(app, id).await != Some(false) {
        return;
    }
    let killed = match browser_pid(wv).await {
        Some(pid) => crate::win::stop_engine_service(pid, "storage.mojom.StorageService"),
        None => 0,
    };
    // Ответ на зависший вопрос страница получит с ошибкой, поэтому загружаем её с начала.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let how = if answers(wv).await {
        let _ = wv.reload();
        "reload"
    } else {
        crate::reopen_tab(app, id);
        "reopen"
    };
    crate::win::note(app, &format!("storage service hung: stopped {killed}, tab {how}"));
}

/// Работает ли sessionStorage в профиле вкладки: проверяем на своей пустой странице, до сети
/// дело не доходит. None — проверить не вышло.
async fn storage_alive(app: &AppHandle, id: u32) -> Option<bool> {
    let window = main_window(app).ok()?;
    let page = WebviewUrl::CustomProtocol("wall://localhost/probe".parse().ok()?);
    let b = WebviewBuilder::new(helper_label(), page).focused(false);
    let b = site_profile(with_profile(b, app), crate::with(app, |b| b.engine_profile(id)));
    let wv = {
        let _turn = crate::views();
        window.add_child(b, LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0)).ok()?
    };
    let _ = wv.hide();
    let mut alive = None;
    for _ in 0..20 {
        // Пока наша страница не открылась, ответ — 0.
        let asked = eval(&wv, "location.host === 'wall.localhost' ? sessionStorage.length + 1 : 0");
        match tokio::time::timeout(Duration::from_secs(3), asked).await {
            Ok(Some(n)) if n == "0" => tokio::time::sleep(Duration::from_millis(150)).await,
            Ok(Some(_)) => {
                alive = Some(true);
                break;
            }
            Ok(None) => break,
            Err(_) => {
                alive = Some(false);
                break;
            }
        }
    }
    let _turn = crate::views();
    let _ = wv.close();
    alive
}

async fn browser_pid(wv: &tauri::Webview) -> Option<u32> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    wv.with_webview(move |pw| {
        let mut pid = 0u32;
        let ok = unsafe { pw.controller().CoreWebView2().and_then(|c| c.BrowserProcessId(&mut pid)) }.is_ok();
        let _ = tx.send(Some(pid).filter(|p| ok && *p != 0));
    })
    .ok()?;
    tokio::time::timeout(Duration::from_secs(3), rx).await.ok()?.ok()?
}

/// Работа с WebView2 напрямую: то, чего нет в Tauri.
mod webview2 {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        take_pwstr, AcceleratorKeyPressedEventHandler, BytesReceivedChangedEventHandler,
        ContainsFullScreenElementChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
        IsMutedChangedEventHandler, SourceChangedEventHandler,
        DownloadStartingEventHandler, StateChangedEventHandler, WebResourceRequestedEventHandler,
    };
    use tauri::{AppHandle, Emitter, Manager};
    use windows::core::{Interface, PWSTR};
    use windows::Win32::System::Com::IStream;

    /// Блокировка рекламных запросов (во всех фреймах) и защита от трекеров.
    pub unsafe fn install(controller: &ICoreWebView2Controller, strict: bool, app: &AppHandle, tab: u32) -> windows::core::Result<()> {
        shortcuts(controller, app)?;
        let core = controller.CoreWebView2()?;
        match core.cast::<ICoreWebView2_22>() {
            Ok(c) => c.AddWebResourceRequestedFilterWithRequestSourceKinds(
                windows::core::w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => core.AddWebResourceRequestedFilter(windows::core::w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }
        let env = core.cast::<ICoreWebView2_2>()?.Environment()?;
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            if !crate::adblock::config().block_ads {
                return Ok(());
            }
            let mut uri = PWSTR::null();
            args.Request()?.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            if crate::adblock::is_blocked_url(&uri) {
                // Не ошибка, а пустой ответ 200: по ошибке загрузки сайты замечают блокировщик.
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut ctx)?;
                let kind = if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
                    "script"
                } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
                    "image"
                } else {
                    "other"
                };
                let (mime, body) = crate::adblock::stub_response(kind);
                let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(body));
                let headers = windows::core::HSTRING::from(format!(
                    "Content-Type: {mime}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store"
                ));
                let resp = env.CreateWebResourceResponse(
                    stream.as_ref(),
                    200,
                    windows::core::w!("OK"),
                    &headers,
                )?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        core.add_WebResourceRequested(&handler, &mut token)?;
        downloads(&core, app, tab)?;
        address(&core, app, tab)?;
        page_fullscreen(&core, app)?;
        // Встроенная защита Edge от отслеживания: «строгая» режет сторонние cookie трекеров.
        if let Ok(c13) = core.cast::<ICoreWebView2_13>() {
            if let Ok(p3) = c13.Profile()?.cast::<ICoreWebView2Profile3>() {
                p3.SetPreferredTrackingPreventionLevel(if strict {
                    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
                } else {
                    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
                })?;
            }
        }
        Ok(())
    }

    /// Есть ли среди cookie Google те, что появляются только после входа.
    pub unsafe fn google_login(controller: &ICoreWebView2Controller, tx: tokio::sync::oneshot::Sender<bool>) -> windows::core::Result<()> {
        let jar = controller.CoreWebView2()?.cast::<ICoreWebView2_2>()?.CookieManager()?;
        jar.GetCookies(
            windows::core::w!("https://www.google.com/"),
            &webview2_com::GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                let mut found = false;
                if let Some(l) = list {
                    let mut n = 0;
                    l.Count(&mut n)?;
                    for i in 0..n {
                        let mut name = PWSTR::null();
                        l.GetValueAtIndex(i)?.Name(&mut name)?;
                        found |= matches!(take_pwstr(name).as_str(), "SID" | "__Secure-1PSID" | "__Secure-3PSID");
                    }
                }
                let _ = tx.send(found);
                Ok(())
            })),
        )
    }

    /// Окошко расширения: закрыть, когда щёлкнули мимо или оно само попросило (window.close).
    pub unsafe fn popup(controller: &ICoreWebView2Controller, app: &AppHandle) -> windows::core::Result<()> {
        // Закрываем не из самого события, а следом: движок ещё работает с этим представлением.
        let later = |app: &AppHandle| {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { super::close_popup(&app) });
        };
        let (a1, a2) = (app.clone(), app.clone());
        let mut t = 0i64;
        // Пока окошко появляется, фокус гуляет между представлениями — это не щелчок мимо.
        let born = std::time::Instant::now();
        controller.add_LostFocus(
            &webview2_com::FocusChangedEventHandler::create(Box::new(move |_, _| {
                if born.elapsed() > super::POPUP_SETTLE {
                    later(&a1);
                }
                Ok(())
            })),
            &mut t,
        )?;
        controller.CoreWebView2()?.add_WindowCloseRequested(
            &webview2_com::WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                later(&a2);
                Ok(())
            })),
            &mut t,
        )
    }

    pub unsafe fn popup_size(controller: &ICoreWebView2Controller, app: &AppHandle) -> windows::core::Result<()> {
        let app = app.clone();
        let handler = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, json| {
            let Ok(Some([w, h])) = serde_json::from_str::<Option<[f64; 2]>>(&json) else { return Ok(()) };
            tauri::async_runtime::spawn(async move {
                if let Some(wv) = app.get_webview(super::POPUP) {
                    let _ = super::place_popup(&app, &wv, w, h);
                }
            });
            Ok(())
        }));
        controller.CoreWebView2()?.ExecuteScript(
            windows::core::w!("(b => b && b.offsetHeight ? [Math.ceil(Math.max(b.offsetWidth, b.scrollWidth)), Math.ceil(Math.max(b.offsetHeight, b.scrollHeight))] : null)(document.body)"),
            &handler,
        )
    }

    /// Адрес страницы сменился — в том числе без перезагрузки (YouTube, соцсети): узнаём сразу,
    /// раньше нового заголовка, иначе он приписался бы в истории старому адресу.
    unsafe fn address(core: &ICoreWebView2, app: &AppHandle, tab: u32) -> windows::core::Result<()> {
        let app = app.clone();
        let handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            let Some(core) = sender else { return Ok(()) };
            let mut u = PWSTR::null();
            core.Source(&mut u)?;
            crate::on_tab_event(&app, tab, crate::TabEvent::Url(take_pwstr(u)));
            Ok(())
        }));
        let mut token = 0i64;
        core.add_SourceChanged(&handler, &mut token)
    }

    /// Звук вкладки: сообщаем интерфейсу, когда страница начинает или перестаёт играть звук
    /// (значок 🔊 на вкладке), и выключаем звук, если вкладка была заглушена.
    pub unsafe fn audio(controller: &ICoreWebView2Controller, app: &AppHandle, tab: u32, muted: bool) -> windows::core::Result<()> {
        let core = controller.CoreWebView2()?.cast::<ICoreWebView2_8>()?;
        if muted {
            core.SetIsMuted(true)?;
        }
        let report = {
            let app = app.clone();
            move |c: &ICoreWebView2_8| -> windows::core::Result<()> {
                let (mut playing, mut muted) = (windows::core::BOOL::default(), windows::core::BOOL::default());
                c.IsDocumentPlayingAudio(&mut playing)?;
                c.IsMuted(&mut muted)?;
                crate::on_tab_event(&app, tab, crate::TabEvent::Audio { audible: playing.as_bool(), muted: muted.as_bool() });
                Ok(())
            }
        };
        let r1 = report.clone();
        let on_audio = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(c) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                r1(&c)?;
            }
            Ok(())
        }));
        let on_muted = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(c) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                report(&c)?;
            }
            Ok(())
        }));
        let (mut t1, mut t2) = (0i64, 0i64);
        core.add_IsDocumentPlayingAudioChanged(&on_audio, &mut t1)?;
        core.add_IsMutedChanged(&on_muted, &mut t2)
    }

    /// Скрипт плавающего окна: самое подходящее видео (играющее, затем самое большое).
    const PIP_JS: &str = r#"(async () => {
  if (document.pictureInPictureElement) { await document.exitPictureInPicture(); return 'off'; }
  const area = v => { const r = v.getBoundingClientRect(); return r.width * r.height; };
  const vids = [...document.querySelectorAll('video')].filter(v => v.readyState > 0 && area(v) > 0);
  if (!vids.length) return 'novideo';
  vids.sort((a, b) => (Number(!b.paused) - Number(!a.paused)) || (area(b) - area(a)));
  const v = vids[0];
  v.removeAttribute('disablepictureinpicture');
  v.disablePictureInPicture = false;
  try { await v.requestPictureInPicture(); return 'on'; } catch (e) { return 'err:' + e.message; }
})()"#;

    /// requestPictureInPicture работает только «от жеста пользователя». ExecuteScript жеста
    /// не даёт, а встроенная DevTools-команда Runtime.evaluate с userGesture — даёт.
    /// Вызывается только по кнопке, отладчик к странице не подключается.
    pub unsafe fn pip(controller: &ICoreWebView2Controller, tx: tokio::sync::oneshot::Sender<String>) -> windows::core::Result<()> {
        let core = controller.CoreWebView2()?;
        let params = serde_json::json!({
            "expression": PIP_JS, "userGesture": true, "awaitPromise": true, "returnByValue": true,
        })
        .to_string();
        let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |res, json| {
            let out = match res {
                Ok(()) => serde_json::from_str::<serde_json::Value>(&json)
                    .ok()
                    .and_then(|v| v.pointer("/result/value").and_then(|x| x.as_str()).map(str::to_string))
                    .unwrap_or_else(|| "error".into()),
                Err(_) => "error".into(),
            };
            let _ = tx.send(out);
            Ok(())
        }));
        core.CallDevToolsProtocolMethod(
            windows::core::w!("Runtime.evaluate"),
            &windows::core::HSTRING::from(params),
            &handler,
        )
    }

    pub unsafe fn set_muted(controller: &ICoreWebView2Controller, muted: bool) -> windows::core::Result<()> {
        controller.CoreWebView2()?.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)
    }

    /// Горячие клавиши, нажатые на странице (страница перехватывает клавиатуру у интерфейса):
    /// F11 / Esc — полный экран, Ctrl+T/W/L/D/H/B/J, Ctrl+Tab, F6.
    /// Сайт развернул элемент на весь экран (видео YouTube и т. п.): интерфейс разворачивает
    /// окно и прячет вкладки с панелью, чтобы видео заняло весь монитор.
    unsafe fn page_fullscreen(core: &ICoreWebView2, app: &AppHandle) -> windows::core::Result<()> {
        let app = app.clone();
        let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
            let Some(core) = sender else { return Ok(()) };
            let mut on = windows::core::BOOL::default();
            core.ContainsFullScreenElement(&mut on)?;
            let _ = app.emit_to(super::UI, "pagefullscreen", on.as_bool());
            Ok(())
        }));
        let mut token = 0i64;
        core.add_ContainsFullScreenElementChanged(&handler, &mut token)
    }

    unsafe fn shortcuts(controller: &ICoreWebView2Controller, app: &AppHandle) -> windows::core::Result<()> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT};
        let app = app.clone();
        let core = controller.CoreWebView2()?;
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            args.KeyEventKind(&mut kind)?;
            // Сочетания с Alt приходят как «системные» нажатия (SYSTEM_KEY_DOWN).
            let system = kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && !system {
                return Ok(());
            }
            let mut vk = 0u32;
            args.VirtualKey(&mut vk)?;
            let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
            if system || down(VK_MENU) {
                // Alt+P — плавающее окно для видео; остальное с Alt оставляем странице.
                if vk == 0x50 && !down(VK_CONTROL) {
                    args.SetHandled(true)?;
                    let _ = app.emit_to(super::UI, "shortcut", "pip");
                }
                return Ok(());
            }
            let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
            // F11 / Esc при видео на весь экран — сначала выйти из полного экрана сайта.
            if (vk == 0x7A || vk == 0x1B) && !ctrl && !shift {
                let mut page = windows::core::BOOL::default();
                if core.ContainsFullScreenElement(&mut page).is_ok() && page.as_bool() {
                    args.SetHandled(true)?;
                    core.ExecuteScript(
                        windows::core::w!("document.exitFullscreen && document.exitFullscreen()"),
                        None::<&ICoreWebView2ExecuteScriptCompletedHandler>,
                    )?;
                    return Ok(());
                }
            }
            let full = app.get_window(super::MAIN).and_then(|w| w.is_fullscreen().ok()).unwrap_or(false);
            let name = match (vk, ctrl, shift) {
                (0x7A, false, false) => "fullscreen",
                (0x1B, false, false) if full => "fullscreen",
                (0x75, false, false) => "address",
                (0x54, true, false) => "newtab",
                (0x4E, true, true) => "newtortab",
                (0x41, true, true) => "alltabs",
                (0x57, true, false) => "closetab",
                (0x4C, true, false) => "address",
                (0x44, true, false) => "bookmark",
                (0x48, true, false) => "history",
                (0x42, true, false) => "bookmarks",
                (0x4A, true, false) => "downloads",
                (0x09, true, false) => "nexttab",
                (0x09, true, true) => "prevtab",
                _ => return Ok(()),
            };
            args.SetHandled(true)?;
            let _ = app.emit_to(super::UI, "shortcut", name);
            Ok(())
        }));
        let mut token = 0i64;
        controller.add_AcceleratorKeyPressed(&handler, &mut token)
    }

    /// Загрузки: своё окно со списком вместо всплывающего окна Edge.
    unsafe fn downloads(core: &ICoreWebView2, app: &AppHandle, tab: u32) -> windows::core::Result<()> {
        let Ok(c4) = core.cast::<ICoreWebView2_4>() else { return Ok(()) };
        let app = app.clone();
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            args.SetHandled(true)?;
            let op = args.DownloadOperation()?;
            let mut p = PWSTR::null();
            args.ResultFilePath(&mut p)?;
            let path = take_pwstr(p);
            let mut u = PWSTR::null();
            op.Uri(&mut u)?;
            let url = take_pwstr(u);
            let mut total = 0i64;
            op.TotalBytesToReceive(&mut total)?;
            let id = crate::downloads::start(&app, &url, &path, None, total, 0, crate::with(&app, |b| b.is_tor(tab)));
            super::download_begun(tab);
            crate::tab_started_download(&app, tab, &url);

            let a1 = app.clone();
            let on_bytes = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op {
                    let (mut r, mut t) = (0i64, 0i64);
                    op.BytesReceived(&mut r)?;
                    op.TotalBytesToReceive(&mut t)?;
                    crate::downloads::progress(&a1, id, r, t);
                }
                Ok(())
            }));
            let a2 = app.clone();
            let on_state = StateChangedEventHandler::create(Box::new(move |op, _| {
                let Some(op) = op else { return Ok(()) };
                let mut st = COREWEBVIEW2_DOWNLOAD_STATE::default();
                op.State(&mut st)?;
                let mut p = PWSTR::null();
                op.ResultFilePath(&mut p)?;
                let path = take_pwstr(p);
                let state = if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                    "done"
                } else if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                    let mut r = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                    op.InterruptReason(&mut r)?;
                    if r == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                        "canceled"
                    } else if r == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
                        "paused"
                    } else {
                        "failed"
                    }
                } else {
                    "progress"
                };
                crate::downloads::set_state(&a2, id, state, Some(path));
                if matches!(state, "done" | "canceled" | "failed") {
                    let was = super::ops::OPS.with(|m| m.borrow_mut().remove(&id).is_some());
                    if was {
                        super::download_ended(&a2, tab);
                    }
                }
                Ok(())
            }));
            let mut t1 = 0i64;
            op.add_BytesReceivedChanged(&on_bytes, &mut t1)?;
            let mut t2 = 0i64;
            op.add_StateChanged(&on_state, &mut t2)?;
            super::ops::OPS.with(|m| {
                m.borrow_mut().insert(id, op);
            });
            Ok(())
        }));
        let mut token = 0i64;
        c4.add_DownloadStarting(&handler, &mut token)
    }

    fn memory_level(core: &ICoreWebView2, level: COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL) {
        if let Ok(c) = core.cast::<ICoreWebView2_19>() {
            let _ = unsafe { c.SetMemoryUsageTargetLevel(level) };
        }
    }

    /// Вкладка ушла в фон: просим движок держать меньше памяти (кэши, сжатие).
    pub unsafe fn background(controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
        memory_level(&controller.CoreWebView2()?, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
        Ok(())
    }

    /// Заморозить скрытую вкладку. Плавающее окно могли открыть кнопкой на самой странице —
    /// поэтому сначала спрашиваем страницу; такую вкладку оставляем работать.
    pub unsafe fn suspend(controller: &ICoreWebView2Controller, id: u32) -> windows::core::Result<()> {
        let core = controller.CoreWebView2()?;
        let c = core.clone();
        let handler = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, json| {
            let mut map = super::hidden();
            let Some(entry) = map.get_mut(&id) else { return Ok(()) }; // вкладку уже открыли
            if json == "true" {
                *entry = (std::time::Instant::now(), false);
                return Ok(());
            }
            drop(map);
            c.cast::<ICoreWebView2_3>()?.TrySuspend(None::<&ICoreWebView2TrySuspendCompletedHandler>)
        }));
        core.ExecuteScript(windows::core::w!("!!document.pictureInPictureElement"), &handler)
    }

    /// Вкладку снова открыли.
    pub unsafe fn wake(controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
        let core = controller.CoreWebView2()?;
        if let Ok(c3) = core.cast::<ICoreWebView2_3>() {
            c3.Resume()?;
        }
        memory_level(&core, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
        Ok(())
    }
}

/// Вкладки, чьё видео сейчас в плавающем окне.
static PIP: Mutex<std::collections::BTreeSet<u32>> = Mutex::new(std::collections::BTreeSet::new());

fn in_pip(id: u32) -> bool {
    PIP.lock().map(|p| p.contains(&id)).unwrap_or(false)
}

pub fn pip_opened(id: u32) {
    if let Ok(mut p) = PIP.lock() {
        p.clear(); // плавающее окно у браузера одно
        p.insert(id);
    }
}

pub fn pip_closed(id: u32) {
    if let Ok(mut p) = PIP.lock() {
        p.remove(&id);
    }
}

/// Видео страницы — в плавающее окно поверх всех окон (Picture-in-Picture) или обратно.
/// Ответ уходит в `tx`: on | off | novideo | error | err:<текст>.
pub fn pip(app: &AppHandle, id: u32, tx: tokio::sync::oneshot::Sender<String>) -> Res {
    let wv = app.get_webview(&label(id)).ok_or("вкладка не найдена")?;
    wv.with_webview(move |pw| {
        let _ = unsafe { webview2::pip(&pw.controller(), tx) };
    })
    .map_err(err)
}

/// Открыть адрес в скрытом представлении профиля и дождаться, пока выражение JS даст не null
/// (секунд двенадцать). `login` — только если в профиле уже есть вход в Google: иначе None,
/// и в сеть ничего не уходит.
pub async fn hidden_read(app: &AppHandle, profile: &str, url: &str, js: &'static str, login: bool) -> Option<String> {
    let url: tauri::Url = url.parse().ok()?;
    let window = main_window(app).ok()?;
    // Есть открытая вкладка этого профиля — спросим у неё, скрытая страница может и не понадобиться.
    if login {
        let same = |id: u32| crate::with(app, |b| !b.is_tor(id) && b.engine_profile(id).unwrap_or_default() == profile);
        let tab = tab_webviews(&window).find(|(id, _)| !orphaned(*id) && same(*id));
        if let Some((_, tab)) = tab {
            if !signed_in(&tab).await {
                return None;
            }
        }
    }
    let b = WebviewBuilder::new(helper_label(), WebviewUrl::External("about:blank".parse().unwrap())).focused(false);
    let b = site_profile(with_profile(b, app), Some(profile.to_string()).filter(|p| !p.is_empty()));
    let wv = {
        let _turn = crate::views();
        window.add_child(b, LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0)).ok()?
    };
    let _ = wv.hide();
    let out = async {
        if login && !signed_in(&wv).await {
            return None;
        }
        // Спрятанному — обычный размер окна: в узком Google рисует другую шапку.
        let _ = wv.set_size(LogicalSize::new(1200.0, 700.0));
        wv.navigate(url).ok()?;
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_millis(800)).await;
            if let Some(json) = eval(&wv, js).await.filter(|j| j != "null" && !j.is_empty()) {
                return Some(json);
            }
        }
        None
    }
    .await;
    let _turn = crate::views();
    let _ = wv.close();
    out
}

/// Есть ли в хранилище профиля вход в Google. Смотрим только имена cookie, не значения.
async fn signed_in(wv: &tauri::Webview) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let asked = wv.with_webview(move |pw| {
        let _ = unsafe { webview2::google_login(&pw.controller(), tx) };
    });
    asked.is_ok() && matches!(tokio::time::timeout(Duration::from_secs(5), rx).await, Ok(Ok(true)))
}

fn helper_label() -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    format!("helper-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Значение выражения JS на странице вкладки, в виде JSON.
pub async fn read_page(app: &AppHandle, id: u32, js: &'static str) -> Option<String> {
    eval(&app.get_webview(&label(id))?, js).await
}

async fn eval(wv: &tauri::Webview, js: &'static str) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    wv.with_webview(move |pw| {
        let handler = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, json| {
            let _ = tx.send(json);
            Ok(())
        }));
        let _ = unsafe { pw.controller().CoreWebView2().and_then(|c| c.ExecuteScript(&windows::core::HSTRING::from(js), &handler)) };
    })
    .ok()?;
    tokio::time::timeout(Duration::from_secs(5), rx).await.ok()?.ok()
}

pub fn set_muted(app: &AppHandle, id: u32, muted: bool) -> Res {
    let wv = app.get_webview(&label(id)).ok_or("вкладка не найдена")?;
    wv.with_webview(move |pw| {
        let _ = unsafe { webview2::set_muted(&pw.controller(), muted) };
    })
    .map_err(err)
}

pub fn navigate(app: &AppHandle, id: u32, url: &str) -> Res {
    let wv = app.get_webview(&label(id)).ok_or("вкладка не найдена")?;
    wv.navigate(url.parse().map_err(err)?).map_err(err)
}

// Сколько файлов качает WebView каждой вкладки. Закрытая вкладка с идущей загрузкой
// пропадает из списка сразу, а её WebView живёт скрытым, пока файл не докачается.
static BUSY: std::sync::Mutex<BTreeMap<u32, u32>> = std::sync::Mutex::new(BTreeMap::new());
static ORPHANS: std::sync::Mutex<std::collections::BTreeSet<u32>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

fn orphaned(id: u32) -> bool {
    ORPHANS.lock().map(|o| o.contains(&id)).unwrap_or(false)
}

fn download_begun(tab: u32) {
    if let Ok(mut b) = BUSY.lock() {
        *b.entry(tab).or_insert(0) += 1;
    }
}

fn download_ended(app: &AppHandle, tab: u32) {
    let idle = match BUSY.lock() {
        Ok(mut b) => match b.get_mut(&tab) {
            Some(n) if *n > 1 => {
                *n -= 1;
                false
            }
            _ => {
                b.remove(&tab);
                true
            }
        },
        Err(_) => true,
    };
    if idle && ORPHANS.lock().map(|mut o| o.remove(&tab)).unwrap_or(false) {
        if let Some(wv) = app.get_webview(&label(tab)) {
            let _ = wv.close();
        }
    }
}

pub fn destroy(app: &AppHandle, id: u32) -> Res {
    hidden().remove(&id);
    pip_closed(id);
    if BUSY.lock().map(|b| b.contains_key(&id)).unwrap_or(false) {
        if let Ok(mut o) = ORPHANS.lock() {
            o.insert(id);
        }
        if let Some(wv) = app.get_webview(&label(id)) {
            wv.hide().map_err(err)?;
        }
        return Ok(());
    }
    if let Some(wv) = app.get_webview(&label(id)) {
        wv.close().map_err(err)?;
    }
    Ok(())
}

pub fn show(app: &AppHandle, active: Option<u32>, top: f64, bottom: f64) -> Res {
    let window = main_window(app)?;
    let rect = content_rect(&window, top, bottom)?;
    let saver = memory_saver(app);
    for (id, wv) in tab_webviews(&window) {
        if orphaned(id) {
            continue;
        }
        if Some(id) == active {
            wv.set_bounds(rect).map_err(err)?;
            wv.show().map_err(err)?;
            hidden().remove(&id);
            let _ = wv.with_webview(|pw| {
                let _ = unsafe { webview2::wake(&pw.controller()) };
            });
        } else {
            wv.hide().map_err(err)?;
            let newly = saver && {
                let mut map = hidden();
                let fresh = !map.contains_key(&id);
                map.entry(id).or_insert((Instant::now(), false));
                fresh
            };
            if newly {
                let _ = wv.with_webview(|pw| {
                    let _ = unsafe { webview2::background(&pw.controller()) };
                });
            }
        }
    }
    // Страница спрятана — клавиатуру отдаём интерфейсу. Но если фокус и так в нём
    // (человек печатает в адресной строке), не трогаем: перестановка фокуса на ~10 мс
    // «моргает» окном, и нажатая в этот миг буква теряется.
    if active.is_none() && !UI_HAS_FOCUS.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if let Some(ui) = app.get_webview(UI) {
            let _ = ui.set_focus();
        }
    }
    Ok(())
}

/// Интерфейс сообщил, что фокус уже у него (см. `set_overlay`); действует на один `show`.
pub static UI_HAS_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn focus(app: &AppHandle, id: u32) {
    if let Some(wv) = app.get_webview(&label(id)) {
        let _ = wv.set_focus();
    }
}

pub fn layout(app: &AppHandle, top: f64, bottom: f64) -> Res {
    let window = main_window(app)?;
    let rect = content_rect(&window, top, bottom)?;
    for (_, wv) in tab_webviews(&window) {
        wv.set_bounds(rect).map_err(err)?;
    }
    Ok(())
}

pub fn action(app: &AppHandle, id: u32, action: &str) -> Res {
    let wv = app.get_webview(&label(id)).ok_or("вкладка не найдена")?;
    match action {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        "stop" => wv.eval("window.stop()"),
        _ => Ok(()),
    }
    .map_err(err)
}

pub fn clear_data(app: &AppHandle) -> Res {
    let (wv, temporary) = profile_view(app)?;
    wv.clear_all_browsing_data().map_err(err)?;
    if temporary {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let _ = wv.close();
        });
    }
    Ok(())
}

/// Представление в профиле сайтов — через него управляют расширениями и очищают данные.
/// Если обычных вкладок нет, создаёт скрытое; второе значение — его нужно закрыть после дела.
pub fn profile_view(app: &AppHandle) -> Res<(tauri::Webview, bool)> {
    let window = main_window(app)?;
    if let Some((_, wv)) = tab_webviews(&window).find(|(id, _)| !orphaned(*id) && crate::with(app, |b| b.is_current(*id) && !b.is_tor(*id))) {
        return Ok((wv, false));
    }
    let b = WebviewBuilder::new(helper_label(), WebviewUrl::External("about:blank".parse().unwrap())).focused(false);
    // Расширение открыло страницу (приветствие, вход) — ей место во вкладке, а не в отдельном окне.
    let a = app.clone();
    let b = b.on_new_window(move |url, _| {
        let app = a.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::open_tab(&app, Some(url.to_string()));
        });
        NewWindowResponse::Deny
    });
    let _turn = crate::views();
    let wv = window
        .add_child(site_profile(with_profile(b, app), current_profile(app)), LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0))
        .map_err(err)?;
    wv.hide().map_err(err)?;
    Ok((wv, true))
}

/// Окошко расширения под панелью, справа. Закрывается, как только щёлкнут мимо него.
const POPUP: &str = "extpopup";
const POPUP_SETTLE: Duration = Duration::from_millis(900);

pub fn close_popup(app: &AppHandle) {
    if let Some(wv) = app.get_webview(POPUP) {
        let _ = wv.close();
    }
}

fn place_popup(app: &AppHandle, wv: &tauri::Webview, w: f64, h: f64) -> Res {
    let window = main_window(app)?;
    let scale = window.scale_factor().map_err(err)?;
    let size = window.inner_size().map_err(err)?.to_logical::<f64>(scale);
    let top = crate::with(app, |b| b.top);
    let (w, h) = (w.clamp(160.0, 800.0), h.clamp(60.0, 600.0).min(size.height - top - 12.0));
    wv.set_bounds(Rect {
        position: LogicalPosition::new((size.width - w - 12.0).max(0.0), top + 6.0).into(),
        size: LogicalSize::new(w, h).into(),
    })
    .map_err(err)
}

pub fn open_popup(app: &AppHandle, url: &str) -> Res {
    close_popup(app);
    let window = main_window(app)?;
    let url: tauri::Url = url.parse().map_err(err)?;
    let (a1, a2) = (app.clone(), app.clone());
    let b = WebviewBuilder::new(POPUP, WebviewUrl::External(url))
        .on_new_window(move |url, _| {
            let app = a1.clone();
            tauri::async_runtime::spawn(async move {
                close_popup(&app);
                let _ = crate::open_tab(&app, Some(url.to_string()));
            });
            NewWindowResponse::Deny
        });
    let _turn = crate::views();
    let wv = window
        .add_child(site_profile(with_profile(b, app), current_profile(app)), LogicalPosition::new(0.0, 0.0), LogicalSize::new(360.0, 480.0))
        .map_err(err)?;
    place_popup(app, &wv, 360.0, 480.0)?;
    wv.with_webview(move |pw| {
        let _ = unsafe { webview2::popup(&pw.controller(), &a2) };
    })
    .map_err(err)?;
    let _ = wv.set_focus();
    // Размер задаёт сама страница расширения; она часто дорисовывается не сразу.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for wait in [250, 400, 800, 1500] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let Some(wv) = app.get_webview(POPUP) else { return };
            if wait == 400 {
                let _ = wv.set_focus(); // дальше потеря фокуса закрывает окошко
            }
            let a = app.clone();
            let _ = wv.with_webview(move |pw| {
                let _ = unsafe { webview2::popup_size(&pw.controller(), &a) };
            });
        }
    });
    Ok(())
}

pub fn exit(app: &AppHandle) -> Res {
    app.exit(0);
    Ok(())
}

pub fn focus_window(app: &AppHandle) {
    if let Some(w) = app.get_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn set_window_title(app: &AppHandle, title: &str) {
    if let Some(w) = app.get_window(MAIN) {
        let t = if title.is_empty() { "Ferrum".to_string() } else { format!("{title} — Ferrum") };
        let _ = w.set_title(&t);
    }
}
