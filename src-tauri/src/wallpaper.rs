//! Живые обои стартовой страницы: гифка или видео. Интерфейс передаёт файл кусками,
//! а показывает его по адресу http://wall.localhost/ (своя схема `wall`).

use crate::{engine, with, Res};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use tauri::{http, AppHandle, Runtime, UriSchemeContext};

/// Больше — уже не обои, а нагрузка на память и диск.
const MAX: u64 = 150 * 1024 * 1024;
/// Видео отдаём частями: плеер сам просит продолжение.
const PART: u64 = 4 * 1024 * 1024;

fn file(app: &AppHandle) -> PathBuf {
    with(app, |b| b.root().join("wallpaper.bin"))
}

/// Очередной кусок файла (base64). `first` — начать заново.
#[tauri::command]
pub async fn wallpaper_chunk(app: AppHandle, data: String, first: bool) -> Res {
    let tmp = file(&app).with_extension("part");
    let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(first)
        .append(!first)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    if f.metadata().map(|m| m.len()).unwrap_or(0) + bytes.len() as u64 > MAX {
        drop(f);
        let _ = std::fs::remove_file(tmp);
        return Err("too big".into());
    }
    f.write_all(&bytes).map_err(|e| e.to_string())
}

/// Файл передан целиком — ставим его на место прежнего.
#[tauri::command]
pub async fn wallpaper_done(app: AppHandle) -> Res {
    let to = file(&app);
    std::fs::rename(to.with_extension("part"), &to).map_err(|e| e.to_string())
}

/// Ответ схемы `wall`. Только интерфейсу: сайтам во вкладках обои не показываем.
pub fn serve<R: Runtime>(ctx: UriSchemeContext<'_, R>, req: http::Request<Vec<u8>>, path: Option<PathBuf>) -> http::Response<Vec<u8>> {
    let fail = |code: u16| http::Response::builder().status(code).body(Vec::new()).unwrap_or_default();
    if ctx.webview_label() != engine::UI {
        return fail(403);
    }
    let Some(mut f) = path.and_then(|p| std::fs::File::open(p).ok()) else { return fail(404) };
    let total = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mime: String = req.uri().query().unwrap_or("").split('&').find_map(|p| p.strip_prefix("t=")).unwrap_or("").replace("%2F", "/");
    let mime = if mime.starts_with("video/") || mime.starts_with("image/") { mime } else { "application/octet-stream".into() };
    let range = req.headers().get("range").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).map(str::to_string);
    let base = http::Response::builder().header("Content-Type", mime).header("Accept-Ranges", "bytes");
    let mut body = Vec::new();
    match range {
        Some(r) => {
            let (a, b) = r.split_once('-').unwrap_or((r.as_str(), ""));
            let from: u64 = a.trim().parse().unwrap_or(0);
            if from >= total {
                return fail(416);
            }
            let to = b.trim().parse::<u64>().unwrap_or(total - 1).min(total - 1).min(from + PART - 1);
            let _ = f.seek(SeekFrom::Start(from));
            let _ = f.take(to + 1 - from).read_to_end(&mut body);
            base.status(206).header("Content-Range", format!("bytes {from}-{to}/{total}")).body(body)
        }
        None => {
            let _ = f.read_to_end(&mut body);
            base.status(200).body(body)
        }
    }
    .unwrap_or_default()
}
