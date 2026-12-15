//! Встроенный Tor (библиотека arti от Tor Project) и локальный SOCKS5-прокси к нему.
//!
//! Вкладки Tor ходят в сеть через `socks5://127.0.0.1:<порт>`: движок (WebView2 / Android
//! WebView) отдаёт прокси имя сайта, прокси открывает поток через сеть Tor. Имена сайтов
//! тоже разрешаются внутри Tor, поэтому DNS-запросы не утекают мимо него.
//! Tor запускается только по требованию (первая Tor-вкладка) и живёт до выхода из Ferrum.

use arti_client::config::TorClientConfigBuilder;
use arti_client::{StreamPrefs, TorAddr, TorClient};
use futures::StreamExt;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

type Client = std::sync::Arc<TorClient<tor_rtcompat::PreferredRuntime>>;

/// Состояние Tor для интерфейса.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Off,
    Starting { percent: u8 },
    Ready,
    Failed { error: String },
}

struct Tor {
    port: u16,
    status: watch::Sender<Status>,
    dir: PathBuf,
}

static TOR: OnceLock<Tor> = OnceLock::new();
static CLIENT: OnceLock<Client> = OnceLock::new();
static BOOTING: Mutex<bool> = Mutex::new(false);
/// Сколько ждать готовности Tor, прежде чем ответить вкладке ошибкой.
const WAIT_READY: Duration = Duration::from_secs(120);

pub fn status() -> Status {
    TOR.get().map(|t| t.status.borrow().clone()).unwrap_or(Status::Off)
}

/// Запускает прокси и подключение к Tor (если ещё не запущены или прошлый запуск не удался).
/// `dir` — папка для каталога узлов Tor; `on_status` вызывается при каждом изменении.
/// Вызывать внутри tokio-рантайма. Возвращает порт SOCKS5-прокси.
pub fn start(dir: PathBuf, on_status: impl Fn(Status) + Send + Sync + 'static) -> std::io::Result<u16> {
    // arti берёт TLS из rustls, а тот сам провайдера шифрования не выбирает (иначе паника).
    #[allow(deprecated)] // ring-провайдер собирается и MinGW, и NDK; aws-lc требует cmake/nasm.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tor = match TOR.get() {
        Some(t) => t,
        None => {
            let std_listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            std_listener.set_nonblocking(true)?;
            let port = std_listener.local_addr()?.port();
            let (tx, mut rx) = watch::channel(Status::Off);
            let _ = TOR.set(Tor { port, status: tx, dir });
            let listener = tokio::net::TcpListener::from_std(std_listener)?;
            tokio::spawn(async move {
                while let Ok((s, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let _ = serve(s).await;
                    });
                }
            });
            tokio::spawn(async move {
                while rx.changed().await.is_ok() {
                    let s = rx.borrow_and_update().clone();
                    on_status(s);
                }
            });
            TOR.get().expect("только что задан")
        }
    };
    if CLIENT.get().is_none() {
        let mut booting = BOOTING.lock().unwrap_or_else(|e| e.into_inner());
        if !*booting {
            *booting = true;
            tor.status.send_replace(Status::Starting { percent: 0 });
            tokio::spawn(bootstrap(tor.dir.clone()));
        }
    }
    Ok(tor.port)
}

async fn bootstrap(dir: PathBuf) {
    let set = |s: Status| {
        if let Some(t) = TOR.get() {
            t.status.send_replace(s);
        }
    };
    let result = async {
        let mut b = TorClientConfigBuilder::from_directories(dir.join("state"), dir.join("cache"));
        // Права на папки проверяет сам arti; в папке приложения (Android, %LOCALAPPDATA%) они и так наши.
        b.storage().permissions().dangerously_trust_everyone();
        b.address_filter().allow_onion_addrs(true);
        let cfg = b.build().map_err(|e| e.to_string())?;
        let client = TorClient::builder()
            .config(cfg)
            .create_unbootstrapped()
            .map_err(|e| e.to_string())?;
        let mut events = client.bootstrap_events();
        tokio::spawn(async move {
            while let Some(ev) = events.next().await {
                if ev.ready_for_traffic() {
                    break;
                }
                let percent = (ev.as_frac() * 100.0).clamp(0.0, 99.0) as u8;
                if let Some(t) = TOR.get() {
                    if matches!(*t.status.borrow(), Status::Starting { .. }) {
                        t.status.send_replace(Status::Starting { percent });
                    }
                }
            }
        });
        client.bootstrap().await.map_err(|e| e.to_string())?;
        Ok::<_, String>(client)
    }
    .await;
    match result {
        Ok(client) => {
            let _ = CLIENT.set(client);
            set(Status::Ready);
        }
        Err(e) => set(Status::Failed { error: e }),
    }
    *BOOTING.lock().unwrap_or_else(|e| e.into_inner()) = false;
}

/// Дождаться подключения: true — Tor готов, false — не вышло.
#[cfg_attr(desktop, allow(dead_code))]
pub async fn wait_ready() -> bool {
    ready_client().await.is_some()
}

/// Ждёт, пока Tor подключится (или не сможет).
async fn ready_client() -> Option<&'static Client> {
    if let Some(c) = CLIENT.get() {
        return Some(c);
    }
    let mut rx = TOR.get()?.status.subscribe();
    let wait = async {
        loop {
            match &*rx.borrow_and_update() {
                Status::Ready => return CLIENT.get(),
                Status::Failed { .. } | Status::Off => return None,
                Status::Starting { .. } => {}
            }
            if rx.changed().await.is_err() {
                return None;
            }
        }
    };
    tokio::time::timeout(WAIT_READY, wait).await.ok().flatten()
}

fn tor_addr(host: &str, port: u16) -> Option<TorAddr> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<std::net::IpAddr>() {
        Ok(ip) => TorAddr::dangerously_from(SocketAddr::new(ip, port)).ok(),
        Err(_) => TorAddr::from((bare, port)).ok(),
    }
}

async fn open(addr: TorAddr) -> Option<arti_client::DataStream> {
    let client = ready_client().await?;
    let mut prefs = StreamPrefs::new();
    prefs.connect_to_onion_services(arti_client::config::BoolOrAuto::Explicit(true));
    client.connect_with_prefs(addr, &prefs).await.ok()
}

/// Одно входящее соединение: SOCKS5 (Windows) или HTTP-прокси (Android WebView).
async fn serve(mut s: TcpStream) -> std::io::Result<()> {
    let _ = s.set_nodelay(true);
    let mut first = [0u8; 1];
    s.read_exact(&mut first).await?;
    if first[0] == 5 {
        socks5(s).await
    } else {
        http(s, first[0]).await
    }
}

/// HTTP-прокси: CONNECT host:port (HTTPS) и обычные запросы `GET http://…`.
async fn http(mut s: TcpStream, first: u8) -> std::io::Result<()> {
    let mut buf = vec![first];
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 32 * 1024 {
            return Ok(());
        }
        let n = s.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let rest = buf[end..].to_vec();
    let mut lines = head.split("\r\n");
    let mut parts = lines.next().unwrap_or("").split(' ');
    let (method, target, version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or("HTTP/1.1"));
    const BAD: &[u8] = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = target.rsplit_once(':') else { return s.write_all(BAD).await };
        let port = port.parse().unwrap_or(443);
        let Some(addr) = tor_addr(host, port) else { return s.write_all(BAD).await };
        // Отвечаем сразу, не дожидаясь Tor: Android WebView ждёт ответа прокси всего ~8 секунд,
        // а подключение к Tor и к .onion бывает дольше. Не вышло — просто закрываем соединение.
        s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
        let Some(mut tor) = open(addr).await else { return Ok(()) };
        if !rest.is_empty() {
            tor.write_all(&rest).await?;
            tor.flush().await?;
        }
        let _ = tokio::io::copy_bidirectional(&mut s, &mut tor).await;
        return Ok(());
    }

    // http://host[:port]/path → запрос к сайту в обычной форме, одно соединение — один запрос.
    let Some(after) = target.strip_prefix("http://") else { return s.write_all(BAD).await };
    let (authority, path) = match after.find('/') {
        Some(i) => (&after[..i], &after[i..]),
        None => (after, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || authority.starts_with('[') => match p.parse() {
            Ok(p) => (h, p),
            Err(_) => (authority, 80),
        },
        _ => (authority, 80),
    };
    let Some(mut tor) = (match tor_addr(host, port) { Some(a) => open(a).await, None => None }) else {
        return s.write_all(BAD).await;
    };
    let mut out = format!("{method} {path} {version}\r\n");
    for line in lines.filter(|l| !l.is_empty()) {
        let name = line.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        if !matches!(name.as_str(), "proxy-connection" | "connection" | "keep-alive" | "proxy-authorization") {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    tor.write_all(out.as_bytes()).await?;
    tor.write_all(&rest).await?;
    tor.flush().await?;
    let _ = tokio::io::copy_bidirectional(&mut s, &mut tor).await;
    Ok(())
}

/// SOCKS5 (RFC 1928, без пароля, только CONNECT); первый байт (версия) уже прочитан.
async fn socks5(mut s: TcpStream) -> std::io::Result<()> {
    let mut head = [5u8; 2];
    s.read_exact(&mut head[1..]).await?;
    let mut methods = vec![0u8; head[1] as usize];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xFF]).await?;
        return Ok(());
    }
    s.write_all(&[5, 0]).await?;

    let mut req = [0u8; 4];
    s.read_exact(&mut req).await?;
    if req[1] != 1 {
        return reply(&mut s, 7).await; // команда не поддерживается (BIND / UDP)
    }
    let addr = match req[3] {
        1 => {
            let mut b = [0u8; 6];
            s.read_exact(&mut b).await?;
            let ip = Ipv4Addr::new(b[0], b[1], b[2], b[3]);
            TorAddr::dangerously_from(SocketAddr::from((ip, u16::from_be_bytes([b[4], b[5]])))).ok()
        }
        3 => {
            let mut len = [0u8; 1];
            s.read_exact(&mut len).await?;
            let mut name = vec![0u8; len[0] as usize + 2];
            s.read_exact(&mut name).await?;
            let port = u16::from_be_bytes([name[name.len() - 2], name[name.len() - 1]]);
            name.truncate(name.len() - 2);
            tor_addr(&String::from_utf8_lossy(&name), port)
        }
        4 => {
            let mut b = [0u8; 18];
            s.read_exact(&mut b).await?;
            let mut ip = [0u8; 16];
            ip.copy_from_slice(&b[..16]);
            TorAddr::dangerously_from(SocketAddr::from((Ipv6Addr::from(ip), u16::from_be_bytes([b[16], b[17]])))).ok()
        }
        _ => return reply(&mut s, 8).await,
    };
    let Some(addr) = addr else { return reply(&mut s, 4).await };
    if ready_client().await.is_none() {
        return reply(&mut s, 1).await;
    }
    match open(addr).await {
        Some(mut tor) => {
            reply(&mut s, 0).await?;
            let _ = tokio::io::copy_bidirectional(&mut s, &mut tor).await;
            Ok(())
        }
        None => reply(&mut s, 4).await, // узел недоступен
    }
}

async fn reply(s: &mut TcpStream, code: u8) -> std::io::Result<()> {
    s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    s.flush().await
}
