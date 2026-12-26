//! Android: вкладки — системные WebView, ими управляет Kotlin-класс
//! `dev.ferrum.browser.BrowserPlugin`. Rust шлёт ему команды, он присылает
//! события через канал (`Channel`), и они попадают в общий `on_tab_event`.

use crate::{on_tab_event, Res, TabEvent};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// Метка веб-представления интерфейса (единственное окно на Android).
pub const UI: &str = "main";

struct Native(PluginHandle<Wry>);

static EVENTS_READY: AtomicBool = AtomicBool::new(false);

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("browser")
        .setup(|app, api| {
            let handle = api.register_android_plugin("dev.ferrum.browser", "BrowserPlugin")?;
            app.manage(Native(handle));
            Ok(())
        })
        .build()
}

fn call(app: &AppHandle, cmd: &str, args: Value) -> Res {
    app.state::<Native>()
        .0
        .run_mobile_plugin::<Value>(cmd, args)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum NativeEvent {
    Started { id: u32, url: String },
    Finished { id: u32, url: String },
    Url { id: u32, url: String },
    Title { id: u32, title: String },
    Progress { id: u32, progress: u8 },
    History { id: u32, back: bool, forward: bool },
    NewTab { url: String },
    Back {},
    #[serde(rename_all = "camelCase")]
    Download { dm_id: i64, url: String, name: String },
    #[serde(rename_all = "camelCase")]
    DownloadProgress { dm_id: i64, received: i64, total: i64, status: String },
}

fn handle_native(app: &AppHandle, ev: NativeEvent) {
    match ev {
        NativeEvent::Started { id, url } => on_tab_event(app, id, TabEvent::Started(url)),
        NativeEvent::Finished { id, url } => on_tab_event(app, id, TabEvent::Finished(url)),
        NativeEvent::Url { id, url } => on_tab_event(app, id, TabEvent::Url(url)),
        NativeEvent::Title { id, title } => on_tab_event(app, id, TabEvent::Title(title)),
        NativeEvent::Progress { id, progress } => on_tab_event(app, id, TabEvent::Progress(progress)),
        NativeEvent::History { id, back, forward } => {
            on_tab_event(app, id, TabEvent::History { back, forward })
        }
        NativeEvent::NewTab { url } => on_tab_event(app, 0, TabEvent::OpenInNewTab(url)),
        NativeEvent::Back {} => {
            let _ = app.emit_to(UI, "back", ());
        }
        NativeEvent::Download { dm_id, url, name } => {
            let tor = crate::with(app, |b| b.tor_mode);
            crate::downloads::start(app, &url, "", Some(name), -1, dm_id, tor);
        }
        NativeEvent::DownloadProgress { dm_id, received, total, status } => {
            if let Some(id) = crate::downloads::by_native(dm_id) {
                if received > 0 || total > 0 {
                    crate::downloads::progress(app, id, received, total);
                }
                crate::downloads::set_state(app, id, &status, None);
            }
        }
    }
}

pub fn init(app: &AppHandle) -> Res {
    if EVENTS_READY.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let handle = app.clone();
    let channel: Channel<Value> = Channel::new(move |body| {
        let parsed = match body {
            InvokeResponseBody::Json(s) => serde_json::from_str::<NativeEvent>(&s).ok(),
            InvokeResponseBody::Raw(bytes) => serde_json::from_slice::<NativeEvent>(&bytes).ok(),
        };
        if let Some(ev) = parsed {
            handle_native(&handle, ev);
        }
        Ok(())
    });
    let res = call(app, "setEventHandler", json!({ "handler": channel }));
    if res.is_err() {
        EVENTS_READY.store(false, Ordering::SeqCst);
    }
    res
}

/// Передаёт Kotlin-модулю фильтры: список доменов, правила адресов, скрипт страниц, cookie, язык.
pub fn configure(app: &AppHandle) -> Res {
    let c = crate::adblock::config();
    let lang = app
        .state::<crate::AppState>()
        .0
        .lock()
        .map(|b| b.settings.language.clone())
        .unwrap_or_default();
    call(
        app,
        "configure",
        json!({
            "blockAds": c.block_ads,
            "blockThirdPartyCookies": c.block_third_party_cookies,
            "domains": crate::adblock::domain_list(),
            "urlParts": crate::adblock::URL_PARTS,
            "script": crate::adblock::page_script(&c),
            "lang": lang,
        }),
    )
}

/// Tor на Android включается для всего приложения (`set_proxy`), поэтому порт здесь не нужен.
pub fn create(app: &AppHandle, id: u32, url: &str, _top: f64, _bottom: f64, _tor: Option<u16>, _muted: bool) -> Res {
    let profile = crate::with(app, |b| b.engine_profile(id)).unwrap_or_default();
    call(app, "create", json!({ "id": id, "url": url, "profile": profile }))
}

/// Умеет ли системный WebView отдельные хранилища (нужен WebView не старее 2023 года).
pub fn profiles_supported(app: &AppHandle) -> bool {
    #[derive(Deserialize)]
    struct Resp {
        value: bool,
    }
    app.state::<Native>().0.run_mobile_plugin::<Resp>("profileSupport", json!({})).map(|r| r.value).unwrap_or(false)
}

/// Стереть хранилище удалённого профиля.
pub async fn forget_profile(app: &AppHandle, id: &str) {
    let _ = call(app, "deleteProfile", json!({ "profile": id }));
}

/// Системный WebView не сообщает, играет ли страница звук; заглушать вкладки — только на Windows.
pub fn set_muted(_app: &AppHandle, _id: u32, _muted: bool) -> Res {
    Ok(())
}

/// Прокси для всех WebView приложения: `Some(port)` — через встроенный Tor, `None` — напрямую.
pub fn set_proxy(app: &AppHandle, port: Option<u16>) -> Res {
    call(app, "setProxy", json!({ "port": port.unwrap_or(0) }))
}

pub fn navigate(app: &AppHandle, id: u32, url: &str) -> Res {
    call(app, "navigate", json!({ "id": id, "url": url }))
}

pub fn destroy(app: &AppHandle, id: u32) -> Res {
    call(app, "destroy", json!({ "id": id }))
}

pub fn show(app: &AppHandle, active: Option<u32>, _top: f64, _bottom: f64) -> Res {
    call(app, "show", json!({ "id": active }))
}

pub fn focus(_app: &AppHandle, _id: u32) {}

pub fn layout(app: &AppHandle, top: f64, bottom: f64) -> Res {
    call(app, "layout", json!({ "top": top, "bottom": bottom }))
}

pub fn action(app: &AppHandle, id: u32, action: &str) -> Res {
    call(app, "action", json!({ "id": id, "action": action }))
}

pub fn clear_data(app: &AppHandle) -> Res {
    call(app, "clearData", json!({ "profile": crate::with(app, |b| b.profile.clone()) }))
}

/// GET через Kotlin (HttpURLConnection): тело ответа как текст.
pub fn http_get(app: &AppHandle, url: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Resp {
        body: String,
    }
    app.state::<Native>()
        .0
        .run_mobile_plugin::<Resp>("httpGet", json!({ "url": url }))
        .ok()
        .map(|r| r.body)
}

/// Открыть адрес в невидимом WebView профиля и дождаться, пока выражение JS даст не null.
/// `login` — только если в профиле уже есть вход в Google: иначе None, и в сеть ничего не уходит.
pub async fn hidden_read(app: &AppHandle, profile: &str, url: &str, js: &'static str, login: bool) -> Option<String> {
    #[derive(Deserialize)]
    struct Resp {
        value: String,
    }
    let app = app.clone();
    let args = json!({ "profile": profile, "url": url, "script": js, "login": login });
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Native>().0.run_mobile_plugin::<Resp>("hiddenRead", args).ok().map(|r| r.value).filter(|v| v != "null")
    })
    .await
    .ok()?
}

/// Значение выражения JS на странице вкладки, в виде JSON.
pub async fn read_page(app: &AppHandle, id: u32, js: &'static str) -> Option<String> {
    #[derive(Deserialize)]
    struct Resp {
        value: String,
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Native>().0.run_mobile_plugin::<Resp>("readPage", json!({ "id": id, "script": js })).ok().map(|r| r.value)
    })
    .await
    .ok()?
}

/// open | show | cancel (пауза в DownloadManager недоступна).
pub fn download_action(app: &AppHandle, d: &crate::downloads::Download, action: &str) -> Res {
    if !matches!(action, "open" | "show" | "cancel") || d.native == 0 {
        return Ok(());
    }
    call(app, "downloadAction", json!({ "dmId": d.native, "action": action }))?;
    if action == "cancel" {
        crate::downloads::set_state(app, d.id, "canceled", None);
    }
    Ok(())
}

pub fn exit(app: &AppHandle) -> Res {
    call(app, "minimize", json!({}))
}
