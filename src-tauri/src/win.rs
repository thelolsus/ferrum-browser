//! Windows: проверка WebView2 перед запуском и понятные сообщения об ошибках.
//! Без WebView2 окно браузера не создать — раньше программа просто закрывалась.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
use webview2_com::take_pwstr;
use windows::core::{PCWSTR, PWSTR};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Com::Urlmon::URLDownloadToFileW;
use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, SystemParametersInfoW, SPI_GETDESKWALLPAPER, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, SW_SHOWNORMAL,
};

/// Официальный загрузчик WebView2 от Microsoft (Evergreen Bootstrapper).
const BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

#[derive(Clone, Copy)]
enum Lang {
    Uk,
    Ru,
    En,
}

fn lang() -> Lang {
    // Младшие 10 бит — основной язык: 0x22 украинский, 0x19 русский.
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x22 => Lang::Uk,
        0x19 => Lang::Ru,
        _ => Lang::En,
    }
}

fn tr(uk: &'static str, ru: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Uk => uk,
        Lang::Ru => ru,
        Lang::En => en,
    }
}

fn message(text: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide("Ferrum"));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), flags) }
}

/// Завершить службу движка: процесс, запущенный браузерным процессом `browser`, у которого
/// в командной строке есть `kind`. Движок сразу запускает её заново. Ответ — сколько завершено.
pub fn stop_engine_service(browser: u32, kind: &str) -> usize {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};
    let mut stopped = 0;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            if e.th32ParentProcessID == browser {
                let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, 0, e.th32ProcessID);
                if !p.is_null() {
                    if command_line(p).contains(kind) && TerminateProcess(p, 1) != 0 {
                        stopped += 1;
                    }
                    CloseHandle(p);
                }
            }
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    stopped
}

/// Командная строка процесса (пусто — не узнать).
unsafe fn command_line(process: windows_sys::Win32::Foundation::HANDLE) -> String {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
    // Ответ — UNICODE_STRING и следом сам текст; u64 — ради выравнивания.
    let mut buf = vec![0u64; 9000];
    let mut len = 0u32;
    let status = NtQueryInformationProcess(process, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len);
    if status < 0 {
        return String::new();
    }
    let s = &*buf.as_ptr().cast::<windows_sys::Win32::Foundation::UNICODE_STRING>();
    if s.Buffer.is_null() {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(s.Buffer, s.Length as usize / 2))
}

/// Строчка в журнал сбоев движка (engine.log в папке данных): только время и что случилось,
/// без адресов. Нужен, чтобы разобраться, если сбой повторится.
pub fn note(app: &tauri::AppHandle, text: &str) {
    use std::io::Write;
    let file = crate::with(app, |b| b.root().join("engine.log"));
    let fresh = std::fs::metadata(&file).map(|m| m.len() > 64 * 1024).unwrap_or(true);
    let f = std::fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(file);
    if let Ok(mut f) = f {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{at} {} {text}", env!("CARGO_PKG_VERSION"));
    }
}

pub fn error_box(details: &str) {
    let text = format!(
        "{}\n\n{details}",
        tr("Не вдалося запустити Ferrum.", "Не удалось запустить Ferrum.", "Ferrum could not start.")
    );
    message(&text, MB_OK | MB_ICONERROR);
}

/// Установлен ли рабочий WebView2 (любой канал: стабильный, бета, Edge Dev…).
pub fn webview2_available() -> bool {
    let mut version = PWSTR::null();
    let ok = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }.is_ok();
    let version = if version.is_null() { String::new() } else { take_pwstr(version) };
    ok && !version.is_empty()
}

/// true — можно запускаться; false — WebView2 нет и пользователь не стал/не смог его поставить.
pub fn ensure_webview2() -> bool {
    if webview2_available() {
        return true;
    }
    let ask = tr(
        "Для роботи Ferrum потрібен компонент Microsoft Edge WebView2, а його на цьому комп'ютері немає.\n\nЗавантажити й встановити його зараз? (близько 2 МБ, далі встановлення займе хвилину)",
        "Для работы Ferrum нужен компонент Microsoft Edge WebView2, а его на этом компьютере нет.\n\nСкачать и установить его сейчас? (около 2 МБ, дальше установка займёт минуту)",
        "Ferrum needs Microsoft Edge WebView2, which is not installed on this computer.\n\nDownload and install it now? (about 2 MB, setup takes a minute)",
    );
    if message(ask, MB_YESNO | MB_ICONINFORMATION) != IDYES {
        return false;
    }
    if install_webview2() && webview2_available() {
        return true;
    }
    let fail = tr(
        "Не вдалося встановити WebView2 автоматично. Зараз відкриється сторінка завантаження — встановіть його й запустіть Ferrum знову.",
        "Не удалось установить WebView2 автоматически. Сейчас откроется страница загрузки — установите его и запустите Ferrum снова.",
        "WebView2 could not be installed automatically. The download page will open now — install it and start Ferrum again.",
    );
    message(fail, MB_OK | MB_ICONWARNING);
    let (verb, url) = (wide("open"), wide(BOOTSTRAPPER_URL));
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
    false
}

/// Открыть скачанный файл программой по умолчанию.
pub fn open_path(path: &str) -> bool {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return false;
    }
    let (verb, file) = (wide("open"), wide(path));
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}

/// Показать файл в Проводнике (выделенным).
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    let p = std::path::Path::new(path);
    if p.exists() {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
    } else if let Some(dir) = p.parent().filter(|d| d.exists()) {
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
}

/// Ferrum установлен установщиком (рядом лежит uninstall.exe), а не распакован из zip.
pub fn is_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("uninstall.exe").exists()))
        .unwrap_or(false)
}

/// Скачивает установщик новой версии во временную папку.
pub fn download_update(url: &str) -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join("Ferrum-update-setup.exe");
    let _ = std::fs::remove_file(&path);
    let (url, file) = (wide(url), wide(&path.to_string_lossy()));
    let ok = unsafe { URLDownloadToFileW(null_mut(), url.as_ptr(), file.as_ptr(), 0, null_mut()) } == 0;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    (ok && size > 100_000).then_some(path)
}

/// Короткий HTTPS GET через WinHTTP (подсказки поиска): тело ответа или None.
/// Сессия одна на всё время работы — соединение с сервером переиспользуется.
pub fn https_get(host: &str, path: &str, limit: usize) -> Option<Vec<u8>> {
    use std::sync::OnceLock;
    use windows_sys::Win32::Networking::WinHttp::*;
    static SESSION: OnceLock<usize> = OnceLock::new();
    let session = *SESSION.get_or_init(|| unsafe {
        let agent = wide("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Ferrum");
        let h = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if !h.is_null() {
            WinHttpSetTimeouts(h, 3000, 3000, 3000, 4000);
        }
        h as usize
    }) as *mut core::ffi::c_void;
    if session.is_null() {
        return None;
    }
    unsafe {
        let (host, path, verb) = (wide(host), wide(path), wide("GET"));
        let conn = WinHttpConnect(session, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT as u16, 0);
        if conn.is_null() {
            return None;
        }
        let req = WinHttpOpenRequest(conn, verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        let mut out = None;
        if !req.is_null()
            && WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(req, null_mut()) != 0
        {
            let mut status: u32 = 0;
            let mut len = 4u32;
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status as *mut u32 as *mut _,
                &mut len,
                null_mut(),
            );
            let mut body = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let mut read = 0u32;
                if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read) == 0 || read == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..read as usize]);
                if body.len() > limit {
                    body.clear(); // обрезанный файл хуже, чем никакого
                    break;
                }
            }
            if status == 200 {
                out = Some(body);
            }
        }
        if !req.is_null() {
            WinHttpCloseHandle(req);
        }
        WinHttpCloseHandle(conn);
        out
    }
}

/// Запускает скачанный установщик.
/// `/S /UPDATE` — молча (при закрытии браузера), `/P /R /UPDATE` — с полоской прогресса
/// и повторным запуском Ferrum («перезапустить сейчас»).
pub fn launch_installer(path: &std::path::Path, args: &str) -> bool {
    let file = wide(&path.to_string_lossy());
    let (verb, args) = (wide("open"), wide(args));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    unsafe { ShellExecuteExW(&mut info) != 0 }
}

/// Скачивает загрузчик Microsoft во временную папку и запускает его, дожидаясь конца.
fn install_webview2() -> bool {
    let path = std::env::temp_dir().join("MicrosoftEdgeWebview2Setup.exe");
    let (url, file) = (wide(BOOTSTRAPPER_URL), wide(&path.to_string_lossy()));
    if unsafe { URLDownloadToFileW(null_mut(), url.as_ptr(), file.as_ptr(), 0, null_mut()) } != 0 {
        return false;
    }
    let (verb, args) = (wide("open"), wide("/install"));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    let started = unsafe { ShellExecuteExW(&mut info) } != 0;
    if !started || info.hProcess.is_null() {
        return false;
    }
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        CloseHandle(info.hProcess);
    }
    let _ = std::fs::remove_file(&path);
    true
}

/// Картинка рабочего стола. Windows хранит её готовую копию (TranscodedWallpaper) — берём её,
/// если сам файл убрали или он в формате, который страница не покажет.
pub fn desktop_wallpaper() -> Option<std::path::PathBuf> {
    let mut buf = [0u16; 1024];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr() as *mut _, 0) } != 0;
    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
    if !ok || len == 0 {
        return None; // вместо картинки — сплошной цвет
    }
    let set = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    let copy = std::env::var_os("APPDATA").map(|d| std::path::Path::new(&d).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"));
    std::iter::once(set).chain(copy).find(|p| crate::wallpaper::picture_type(p).is_some())
}

/// Язык Windows: uk | ru | en.
pub fn lang_code() -> &'static str {
    tr("uk", "ru", "en")
}

/// Версия движка (Chromium) — магазины расширений отдают пакеты под неё.
pub fn engine_version() -> String {
    let mut v = PWSTR::null();
    match unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut v) } {
        Ok(()) => take_pwstr(v).split(' ').next().unwrap_or("").to_string(),
        Err(_) => "150.0.0.0".into(),
    }
}
