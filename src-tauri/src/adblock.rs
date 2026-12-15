//! Блокировщик рекламы и окон cookie: список доменов, правила по адресу и
//! скрипты, которые встраиваются в каждую страницу. Общий для Windows и Android
//! (на Android список уходит в Kotlin при запуске).

use crate::core::Settings;
use std::collections::HashSet;
use std::sync::{OnceLock, RwLock};

const DOMAIN_LIST: &str = include_str!("../filters/ad-domains.txt");
const COSMETIC_JS: &str = include_str!("../scripts/cosmetic.js");
const ANTI_ADBLOCK_JS: &str = include_str!("../scripts/antiadblock.js");
const SPOTIFY_JS: &str = include_str!("../scripts/spotify.js");
const CONSENT_JS: &str = include_str!("../scripts/consent.js");
#[cfg(desktop)]
const PIP_JS: &str = include_str!("../scripts/pip.js");

/// Части адреса, по которым запрос считается рекламным на любом сайте.
pub const URL_PARTS: &[&str] = &[
    "/pagead/",
    "/api/stats/ads",
    "/get_midroll_",
    "/ptracking?",
    "/fbevents.js",
    "facebook.com/tr?",
    "facebook.com/tr/",
    "/adsbygoogle.js",
    "prebid.js",
];

#[derive(Clone, Default)]
pub struct Config {
    pub block_ads: bool,
    pub block_cookie_banners: bool,
    pub block_third_party_cookies: bool,
    /// Кнопка «плавающее окно» на видео (Windows).
    pub pip_button: bool,
}

static CONFIG: RwLock<Config> = RwLock::new(Config {
    block_ads: true,
    block_cookie_banners: true,
    block_third_party_cookies: true,
    pip_button: true,
});

pub fn configure(s: &Settings) {
    let mut c = CONFIG.write().unwrap_or_else(|e| e.into_inner());
    c.block_ads = s.block_ads;
    c.block_cookie_banners = s.block_cookie_banners;
    c.block_third_party_cookies = s.block_third_party_cookies;
    c.pip_button = s.pip_button;
}

pub fn config() -> Config {
    CONFIG.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn domains() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        DOMAIN_LIST
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect()
    })
}

pub fn domain_list() -> Vec<&'static str> {
    let mut v: Vec<_> = domains().iter().copied().collect();
    v.sort_unstable();
    v
}

/// Входит ли хост или любой из его родительских доменов в список.
pub fn is_blocked_host(host: &str) -> bool {
    let set = domains();
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let mut h = host.as_str();
    loop {
        if set.contains(h) {
            return true;
        }
        match h.find('.') {
            Some(i) => h = &h[i + 1..],
            None => return false,
        }
    }
}

pub fn is_blocked_url(url: &str) -> bool {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return false;
    }
    let rest = &url[url.find("//").map(|i| i + 2).unwrap_or(0)..];
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.rsplit_once('@').map(|(_, h)| h).unwrap_or(host_port);
    let host = host.split(':').next().unwrap_or(host);
    is_blocked_host(host) || URL_PARTS.iter().any(|p| url.contains(p))
}

/// GIF 1×1 прозрачный: ответ на заблокированную картинку, чтобы у неё не было ошибки загрузки.
pub const PIXEL_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

/// Что отдать вместо заблокированного запроса: не ошибку (по ней сайты замечают блокировщик),
/// а пустой ответ 200 нужного типа. `kind`: script | image | other.
pub fn stub_response(kind: &str) -> (&'static str, &'static [u8]) {
    match kind {
        "script" => ("application/javascript", b"/* blocked by Ferrum */"),
        "image" => ("image/gif", PIXEL_GIF),
        _ => ("text/plain", b""),
    }
}
/// Скрипт, который выполняется в начале каждой страницы и каждого фрейма.
pub fn page_script(c: &Config) -> String {
    let mut s = String::new();
    if c.block_ads {
        s.push_str(ANTI_ADBLOCK_JS);
        s.push('\n');
        s.push_str(COSMETIC_JS);
        s.push('\n');
        s.push_str(SPOTIFY_JS);
        s.push('\n');
    }
    if c.block_cookie_banners {
        s.push_str(CONSENT_JS);
        s.push('\n');
    }
    #[cfg(desktop)]
    if c.pip_button {
        s.push_str(PIP_JS);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ads_not_sites() {
        assert!(is_blocked_url("https://securepubads.g.doubleclick.net/tag/js/gpt.js"));
        assert!(is_blocked_url("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"));
        assert!(is_blocked_url("https://www.youtube.com/api/stats/ads?ver=2"));
        assert!(is_blocked_url("https://mc.yandex.ru/watch/123"));
        assert!(is_blocked_url("https://connect.facebook.net/en_US/fbevents.js"));
        assert!(!is_blocked_url("https://www.google.com/search?q=ads"));
        assert!(!is_blocked_url("https://www.youtube.com/watch?v=abc"));
        assert!(!is_blocked_url("https://uk.wikipedia.org/wiki/Реклама"));
        assert!(!is_blocked_url("https://notdoubleclick.net/"));
        assert!(domain_list().len() > 150);
    }
}
