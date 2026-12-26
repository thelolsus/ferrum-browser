//! Имя и аватарка аккаунта Google для стартовой страницы.
//!
//! Берём их из шапки страниц Google, где человек уже вошёл: её видит сам браузер, доступ к
//! аккаунту и пароль не нужны, лишних запросов к Google нет. Почту не сохраняем. Файл
//! account.json (у каждого профиля свой) остаётся на устройстве; вкладки и режим Tor не читаем никогда.

use crate::{engine, with, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const JS: &str = include_str!("../scripts/account.js");
/// Адрес одной и той же аватарки у Google меняется — чаще этого заново её не скачиваем.
const REFRESH: u64 = 12 * 3600;

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: String,
    /// Аватарка: data:-адрес (скачивает интерфейс).
    pub avatar: String,
    /// Когда обновлено, секунды с 1970 года.
    pub at: u64,
}

#[derive(Deserialize)]
struct Seen {
    signed: bool,
    #[serde(default)]
    label: String,
    #[serde(default)]
    src: String,
}

/// Новый вход: интерфейс скачает картинку и вернёт её в `save_account`.
#[derive(Clone, Serialize)]
struct Fresh {
    profile: String,
    name: String,
    src: String,
}

fn file(app: &AppHandle, profile: &str) -> PathBuf {
    with(app, |b| b.profile_dir(profile).join("account.json"))
}

pub fn load(app: &AppHandle, profile: &str) -> Option<Account> {
    serde_json::from_slice(&std::fs::read(file(app, profile)).ok()?).ok()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// «Обліковий запис Google: Ім'я Прізвище  \n(почта)» → «Ім'я Прізвище».
fn name_of(label: &str) -> String {
    let after = label.split_once([':', '：']).map(|x| x.1).unwrap_or("");
    let end = after.rfind(['(', '（']).unwrap_or(after.len());
    let name = after[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if name.contains('@') {
        return String::new();
    }
    name.chars().filter(|c| !c.is_control()).take(60).collect()
}

/// Только картинки Google; просим размер 128 px вместо мелкого значка из шапки.
fn picture(src: &str) -> String {
    let ok = url::Url::parse(src).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h.ends_with(".googleusercontent.com")));
    if !ok || src.len() > 2000 {
        return String::new();
    }
    let slash = src.rfind('/').unwrap_or(0);
    let base = src[slash..].find('=').map(|i| &src[..slash + i]).unwrap_or(src);
    format!("{base}=s128-c")
}

/// Страница Google загрузилась — посмотреть, кто вошёл. Шапка иногда появляется не сразу.
pub fn look(app: &AppHandle, id: u32) {
    let app = app.clone();
    let profile = with(&app, |b| b.profile.clone());
    tauri::async_runtime::spawn(async move {
        for wait in [600, 2500, 5000] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            // Тот же профиль и до, и после чтения: чужой аккаунт в него попасть не должен.
            let allowed = || {
                with(&app, |b| {
                    let google = b.tab(id).is_some_and(|t| t.has_view && is_google(&t.url));
                    b.settings.show_account && google && b.profile == profile && b.is_current(id) && !b.is_tor(id)
                })
            };
            if !allowed() {
                return;
            }
            let Some(json) = engine::read_page(&app, id, JS).await else { continue };
            if let Ok(Some(seen)) = serde_json::from_str::<Option<Seen>>(&json) {
                if allowed() {
                    apply(&app, &profile, seen);
                }
                return;
            }
        }
    });
}

fn is_google(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h.contains(".google.")))
}

fn apply(app: &AppHandle, profile: &str, seen: Seen) {
    let old = load(app, profile);
    if !seen.signed {
        if old.is_some() {
            forget(app, profile);
        }
        return;
    }
    let (name, src) = (name_of(&seen.label), picture(&seen.src));
    if name.is_empty() && src.is_empty() {
        return;
    }
    if let Some(o) = &old {
        if o.name == name && (src.is_empty() || (!o.avatar.is_empty() && now() < o.at + REFRESH)) {
            return;
        }
    }
    let _ = app.emit_to(engine::UI, "account", Some(Fresh { profile: profile.into(), name, src }));
}

/// Вышли из аккаунта или очистили данные сайтов.
pub fn forget(app: &AppHandle, profile: &str) {
    let _ = std::fs::remove_file(file(app, profile));
    if with(app, |b| b.profile == profile) {
        let _ = app.emit_to(engine::UI, "account", None::<Fresh>);
    }
}

/// Показ аккаунта выключили в настройках.
pub fn forget_all(app: &AppHandle) {
    for p in with(app, |b| b.profiles.clone()) {
        forget(app, &p.id);
    }
}

#[tauri::command]
pub async fn get_account(app: AppHandle) -> Option<Account> {
    let profile = with(&app, |b| b.profile.clone());
    load(&app, &profile)
}

#[tauri::command]
pub async fn save_account(app: AppHandle, profile: String, name: String, avatar: String) -> Res {
    if (!avatar.is_empty() && !avatar.starts_with("data:image/")) || avatar.len() > 400_000 || name.chars().count() > 60 {
        return Err("bad account".into());
    }
    if !with(&app, |b| b.settings.show_account && b.profiles.iter().any(|p| p.id == profile)) {
        return Ok(());
    }
    let json = serde_json::to_vec(&Account { name, avatar, at: now() }).map_err(|e| e.to_string())?;
    std::fs::write(file(&app, &profile), json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_of("Обліковий запис Google: Захар Тест  \n(a@b.com)"), "Захар Тест");
        assert_eq!(name_of("Google Account: John (Jo) Doe  \n(john@gmail.com)"), "John (Jo) Doe");
        assert_eq!(name_of("Compte Google : Jean"), "Jean");
        assert_eq!(name_of("Google Account: a@b.com"), "");
        assert_eq!(name_of("Google Account"), "");
    }

    #[test]
    fn pictures() {
        assert_eq!(picture("https://lh3.googleusercontent.com/ogw/AF2-x_=s32-c-mo"), "https://lh3.googleusercontent.com/ogw/AF2-x_=s128-c");
        assert_eq!(picture("https://lh3.googleusercontent.com/a/default-user"), "https://lh3.googleusercontent.com/a/default-user=s128-c");
        assert_eq!(picture("https://evil.com/a.googleusercontent.com/x"), "");
        assert_eq!(picture("http://lh3.googleusercontent.com/a"), "");
        assert_eq!(picture("data:image/png;base64,AA"), "");
        assert!(is_google("https://www.google.com.ua/search?q=1") && !is_google("http://www.google.com/") && !is_google("https://example.com/"));
    }
}
