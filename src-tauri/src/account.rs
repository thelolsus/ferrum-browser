//! Имя и аватарка аккаунта Google для стартовой страницы и кнопки профиля.
//!
//! Берём их из шапки страниц Google, где человек уже вошёл: её видит сам браузер, пароль и
//! доступ к аккаунту не нужны. Смотрим в двух случаях: загрузилась любая страница Google или
//! вход уже есть, а аккаунта мы ещё не знаем — тогда один раз открываем google.com в скрытом
//! представлении. Кто в Google не вошёл, у того запросов нет вовсе (проверяем по имени cookie).
//! Почту не сохраняем. account.json (у каждого профиля свой) остаётся на устройстве;
//! вкладки и режим Tor не читаем никогда.

use crate::{engine, with, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const JS: &str = include_str!("../scripts/account.js");
const HOME: &str = "https://www.google.com/";
/// Картинка, открытая сама по себе, → data:-адрес 128×128.
const PICTURE_JS: &str = "(function () {
  var i = document.images[0];
  if (location.protocol !== 'https:' || document.images.length !== 1 || !i.complete || !i.naturalWidth) return null;
  var c = document.createElement('canvas');
  c.width = c.height = 128;
  c.getContext('2d').drawImage(i, 0, 0, 128, 128);
  return c.toDataURL('image/png');
})()";
/// Адрес одной и той же аватарки у Google меняется — чаще этого заново её не скачиваем.
const REFRESH: u64 = 12 * 3600;
/// Не получилось скачать — повторяем не сразу.
const RETRY: u64 = 10 * 60;
/// Сами (без открытых страниц Google) перепроверяем аккаунт раз в неделю.
const RECHECK: u64 = 7 * 24 * 3600;

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: String,
    /// Аватарка: data:-адрес.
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

/// Событие интерфейсу: аккаунт профиля изменился (account = None — вышли).
#[derive(Clone, Serialize)]
struct Changed {
    profile: String,
    account: Option<Account>,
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
    let google = |h: &str| h.ends_with(".googleusercontent.com") || (h.starts_with("lh") && h.ends_with(".google.com") && h.matches('.').count() == 2);
    let ok = url::Url::parse(src).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(google));
    if !ok || src.len() > 2000 {
        return String::new();
    }
    let slash = src.rfind('/').unwrap_or(0);
    let base = src[slash..].find('=').map(|i| &src[..slash + i]).unwrap_or(src);
    format!("{base}=s128-c")
}

fn is_google(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h.contains(".google.")))
}

fn allowed(app: &AppHandle, profile: &str) -> bool {
    with(app, |b| b.settings.show_account && !b.tor_mode && b.profiles.iter().any(|p| p.id == profile))
}

/// Страница Google загрузилась — посмотреть, кто вошёл. Шапка иногда появляется не сразу.
pub fn look(app: &AppHandle, id: u32) {
    let app = app.clone();
    let profile = with(&app, |b| b.profile.clone());
    tauri::async_runtime::spawn(async move {
        let waits = [600, 2500, 5000];
        for (n, wait) in waits.iter().enumerate() {
            tokio::time::sleep(Duration::from_millis(*wait)).await;
            // Тот же профиль и до, и после чтения: чужой аккаунт в него попасть не должен.
            let mine = || {
                allowed(&app, &profile)
                    && with(&app, |b| b.profile == profile && b.is_current(id) && !b.is_tor(id) && b.tab(id).is_some_and(|t| t.has_view && is_google(&t.url)))
            };
            if !mine() {
                return;
            }
            let Some(json) = engine::read_page(&app, id, JS).await else { continue };
            if let Ok(Some(seen)) = serde_json::from_str::<Option<Seen>>(&json) {
                // Имя уже есть, а картинка ещё грузится — подождём её.
                if seen.signed && seen.src.is_empty() && n + 1 < waits.len() {
                    continue;
                }
                if mine() {
                    apply(&app, &profile, seen).await;
                }
                return;
            }
        }
    });
}

/// Аккаунта ещё не знаем (или давно не проверяли), а вход в Google в профиле есть — узнать
/// самим, не дожидаясь, пока человек откроет страницу Google. Раз за запуск на профиль.
pub fn refresh(app: &AppHandle, again: bool) {
    static TRIED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let app = app.clone();
    let profile = with(&app, |b| b.profile.clone());
    if let Ok(mut t) = TRIED.lock() {
        if !t.get_or_insert_with(HashSet::new).insert(profile.clone()) && !again {
            return;
        }
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let fresh = load(&app, &profile).is_some_and(|a| !a.avatar.is_empty() && now() < a.at + RECHECK);
        if fresh || !allowed(&app, &profile) {
            return;
        }
        let Some(json) = engine::hidden_read(&app, &profile, HOME, JS, true).await else { return };
        if let Ok(Some(seen)) = serde_json::from_str::<Option<Seen>>(&json) {
            if allowed(&app, &profile) {
                apply(&app, &profile, seen).await;
            }
        }
    });
}

async fn apply(app: &AppHandle, profile: &str, seen: Seen) {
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
        let wait = if o.avatar.is_empty() { RETRY } else { REFRESH };
        if o.name == name && now() < o.at + wait {
            return;
        }
    }
    // Несколько страниц Google загрузились разом — картинку качает только одна.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    // Имя показываем сразу, картинку — следом: она может грузиться долго или не загрузиться вовсе.
    if old.as_ref().is_none_or(|o| o.name != name) {
        store(app, profile, Account { name: name.clone(), avatar: String::new(), at: 0 });
    }
    // Картинку открываем в хранилище того же профиля: часть адресов Google отдаёт её только вошедшим.
    let mut avatar = match src.is_empty() {
        true => String::new(),
        false => engine::hidden_read(app, profile, &src, PICTURE_JS, false)
            .await
            .and_then(|j| serde_json::from_str::<Option<String>>(&j).ok().flatten())
            .filter(|d| d.starts_with("data:image/") && d.len() < 400_000)
            .unwrap_or_default(),
    };
    BUSY.store(false, Ordering::SeqCst);
    if let Some(o) = old.filter(|o| avatar.is_empty() && o.name == name) {
        avatar = o.avatar;
    }
    store(app, profile, Account { name, avatar, at: now() });
}

/// Сохранить и показать — если показ за это время не выключили, а профиль не удалили.
fn store(app: &AppHandle, profile: &str, account: Account) {
    if !allowed(app, profile) {
        return;
    }
    if let Ok(json) = serde_json::to_vec(&account) {
        let _ = std::fs::write(file(app, profile), json);
    }
    let _ = app.emit_to(engine::UI, "account", Changed { profile: profile.into(), account: Some(account) });
}

/// Вышли из аккаунта или очистили данные сайтов.
pub fn forget(app: &AppHandle, profile: &str) {
    let _ = std::fs::remove_file(file(app, profile));
    let _ = app.emit_to(engine::UI, "account", Changed { profile: profile.into(), account: None });
}

/// Показ аккаунта выключили в настройках.
pub fn forget_all(app: &AppHandle) {
    for p in with(app, |b| b.profiles.clone()) {
        forget(app, &p.id);
    }
}

#[tauri::command]
pub async fn get_account(app: AppHandle) -> Res<Option<Account>> {
    let profile = with(&app, |b| b.profile.clone());
    Ok(load(&app, &profile))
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
        assert_eq!(picture("https://lh3.google.com/u/0/ogw/AF2=s32-c-mo"), "https://lh3.google.com/u/0/ogw/AF2=s128-c");
        assert_eq!(picture("https://lhx.sites.google.com/a"), "");
        assert_eq!(picture("https://evil.com/a.googleusercontent.com/x"), "");
        assert_eq!(picture("http://lh3.googleusercontent.com/a"), "");
        assert_eq!(picture("data:image/png;base64,AA"), "");
        assert!(is_google("https://www.google.com.ua/search?q=1") && !is_google("http://www.google.com/") && !is_google("https://example.com/"));
    }
}
