//! Ядро браузера: вкладки, закладки, история, настройки, разбор адресной строки.
//! Ничего платформенного здесь нет — только данные и их сохранение на диск.

use serde::{Deserialize, Serialize};
use crate::spaces::{dir_of, Group, Profile, Profiles, Space};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HISTORY_LIMIT: usize = 5000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: u32,
    /// Пустая строка — стартовая страница (её рисует интерфейс, а не движок).
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub can_back: bool,
    #[serde(default)]
    pub can_forward: bool,
    /// Создано ли для вкладки окно движка.
    #[serde(skip)]
    pub has_view: bool,
    /// Вкладка Tor (Windows): свой профиль, трафик через Tor, не попадает в историю и сессию.
    #[serde(default)]
    pub tor: bool,
    /// Закреплена: стоит в начале, не закрывается, переживает перезапуск.
    #[serde(default)]
    pub pinned: bool,
    /// Цвет обводки вкладки (#rrggbb), пусто — без обводки.
    #[serde(default)]
    pub color: String,
    /// Номер группы вкладок, 0 — вне групп.
    #[serde(default)]
    pub group: u32,
    /// Сейчас играет звук.
    #[serde(default, skip_deserializing)]
    pub audible: bool,
    /// Звук вкладки выключен.
    #[serde(default)]
    pub muted: bool,
    /// На этом сайте уже играл звук: кнопка звука остаётся и в тишине (звонки в Meet и т. п.).
    #[serde(default, skip_deserializing)]
    pub had_audio: bool,
    /// Режим Tor (Android): адрес и заголовок вкладки до его включения. Туда она вернётся,
    /// когда режим выключат, — страница, открытая через Tor, сама напрямую не загрузится.
    #[serde(skip)]
    pub before_tor: Option<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub time: u64,
}

/// Сайт, закреплённый на стартовой странице.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pin {
    pub url: String,
    pub title: String,
}

/// Сервис в меню «точки» на стартовой странице.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppLink {
    /// Имя стандартного сервиса (gmail, maps…): заголовок и значок подставит интерфейс.
    pub key: String,
    pub title: String,
    pub url: String,
    /// В верхней карточке «Избранное».
    pub fav: bool,
    /// Ещё и текстовой ссылкой рядом с кнопкой меню.
    pub top: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "auto" (как в системе), "uk", "ru", "en".
    pub language: String,
    pub restore_tabs: bool,
    pub save_history: bool,
    /// Блокировщик рекламы и трекеров.
    pub block_ads: bool,
    /// Прятать и отклонять окна «мы используем cookie».
    pub block_cookie_banners: bool,
    /// Не давать сторонним сайтам ставить cookie.
    pub block_third_party_cookies: bool,
    /// Экономия памяти: фоновые вкладки «засыпают», давно забытые выгружаются.
    pub memory_saver: bool,
    /// Меньше процессов WebView2: все страницы в одном процессе, видеокарта — в главном.
    /// Применяется после перезапуска.
    pub few_processes: bool,
    /// Скачивать обновления в фоне и ставить их при закрытии (Windows).
    pub auto_update: bool,
    /// Оформление: auto | dark | light.
    pub theme: String,
    /// Цвет акцента #rrggbb; пусто — фирменный оранжевый.
    pub accent: String,
    /// Фон стартовой страницы: glow | plain | sunset | ocean | forest | night | aurora | image | desktop | live.
    pub background: String,
    /// Где вкладки (Windows): top | left | right.
    pub tabs_position: String,
    /// Логотип в начале полоски вкладок.
    pub show_logo: bool,
    /// Подсказки Google при вводе в адресную строку (набранное уходит в Google).
    pub search_suggestions: bool,
    /// Ширина панели вкладок слева/справа, CSS-пиксели.
    pub side_width: u32,
    /// Панель вкладок слева/справа — только значки.
    pub side_compact: bool,
    /// Новогоднее оформление стартовой страницы (интерфейс показывает его только в сезон).
    pub snow: bool,
    pub tree: bool,
    pub lights: bool,
    /// Найденные подарки-пасхалки: по биту на каждый из трёх (7 — найдены все).
    pub gifts: u8,
    /// Живые обои (награда за подарки, background = "live"): вид файла, например video/mp4,
    /// и номер версии — чтобы после замены файла интерфейс не показывал старый.
    pub wallpaper: String,
    pub wallpaper_ver: u32,
    /// Кнопка «плавающее окно» при наведении на видео (Windows).
    pub pip_button: bool,
    /// Меню сервисов на стартовой странице: показывать ли его и что в нём.
    /// None — человек ничего не менял, список стандартный.
    pub show_apps: bool,
    pub apps: Option<Vec<AppLink>>,
    /// Имя и аватарка аккаунта Google на стартовой странице (account.rs).
    pub show_account: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            restore_tabs: true,
            save_history: true,
            block_ads: true,
            block_cookie_banners: true,
            block_third_party_cookies: true,
            memory_saver: true,
            few_processes: true,
            auto_update: true,
            theme: "auto".into(),
            accent: String::new(),
            background: "glow".into(),
            tabs_position: "top".into(),
            show_logo: true,
            search_suggestions: true,
            side_width: 240,
            side_compact: false,
            snow: true,
            tree: true,
            lights: true,
            gifts: 0,
            wallpaper: String::new(),
            wallpaper_ver: 0,
            pip_button: true,
            show_apps: true,
            apps: None,
            show_account: true,
        }
    }
}

impl Settings {
    /// Меняется ли от этих настроек то, как создаются вкладки (фильтры, cookie).
    pub fn filters_differ(&self, other: &Settings) -> bool {
        self.block_ads != other.block_ads
            || self.block_cookie_banners != other.block_cookie_banners
            || self.block_third_party_cookies != other.block_third_party_cookies
            || self.pip_button != other.pip_button
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Session {
    tabs: Vec<Tab>,
    active: u32,
    #[serde(default)]
    groups: Vec<Group>,
}

/// То, что получает интерфейс при каждом изменении.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Растёт с каждым снимком. Снимки из разных потоков доходят до интерфейса не по порядку:
    /// без номера старый «страница грузится» ложился поверх нового «загрузилась».
    pub rev: u64,
    pub tabs: Vec<Tab>,
    pub active: u32,
    pub bookmarks: Vec<Bookmark>,
    pub pins: Vec<Pin>,
    pub settings: Settings,
    pub platform: &'static str,
    /// Android: весь браузер ходит через Tor.
    pub tor_mode: bool,
    pub groups: Vec<Group>,
    pub profiles: Vec<Profile>,
    /// Номер открытого профиля (пусто — основной).
    pub profile: String,
}

pub struct Browser {
    pub tabs: Vec<Tab>,
    pub active: u32,
    pub groups: Vec<Group>,
    pub(crate) next_id: u32,
    pub bookmarks: Vec<Bookmark>,
    pub pins: Vec<Pin>,
    pub history: Vec<HistoryEntry>,
    pub settings: Settings,
    /// Открыто ли меню/список вкладок поверх страницы.
    pub overlay: bool,
    /// Отступы области страницы от верха и низа окна, в CSS-пикселях.
    pub top: f64,
    pub bottom: f64,
    /// Боковые отступы страницы (вкладки слева/справа), в CSS-пикселях.
    pub left: f64,
    pub right: f64,
    /// Android: весь трафик через Tor (не сохраняется — после перезапуска выключен).
    pub tor_mode: bool,
    pub profiles: Vec<Profile>,
    pub profile: String,
    /// Вкладки и данные остальных профилей, которые открывали в этом запуске.
    pub(crate) parked: BTreeMap<String, Space>,
    /// Папка браузера и папка открытого профиля (у основного они совпадают).
    pub(crate) root: PathBuf,
    pub(crate) dir: PathBuf,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn load<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save<T: Serialize>(path: &Path, value: &T) {
    if let Ok(json) = serde_json::to_string(value) {
        // Пишем во временный файл и переименовываем, чтобы не получить обрезанный JSON.
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

impl Browser {
    pub fn load(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        let p = Profiles::read(&root);
        let mut b = Self {
            tabs: Vec::new(),
            active: 0,
            groups: Vec::new(),
            next_id: 1,
            bookmarks: Vec::new(),
            pins: Vec::new(),
            history: Vec::new(),
            settings: load(&root.join("settings.json")),
            overlay: false,
            top: 0.0,
            bottom: 0.0,
            left: 0.0,
            right: 0.0,
            tor_mode: false,
            profiles: p.list,
            dir: dir_of(&root, &p.current),
            profile: p.current,
            parked: BTreeMap::new(),
            root,
        };
        let _ = fs::create_dir_all(&b.dir);
        let space = b.read_space();
        b.put_space(space);
        b
    }

    /// Читает с диска данные открытого профиля.
    pub(crate) fn read_space(&mut self) -> Space {
        let dir = &self.dir;
        let mut out = Space {
            bookmarks: load(&dir.join("bookmarks.json")),
            pins: load(&dir.join("pins.json")),
            history: if self.settings.save_history { load(&dir.join("history.json")) } else { Vec::new() },
            ..Default::default()
        };
        // Закреплённые вкладки возвращаются всегда, остальные — если включено восстановление.
        let mut session: Session = load(&dir.join("session.json"));
        session.tabs.retain(|t| !t.tor && (self.settings.restore_tabs || t.pinned));
        // Номера при запуске раздаются заново — запоминаем, какая вкладка была открыта
        // и какая группа под каким номером теперь.
        let mut renumber: BTreeMap<u32, u32> = BTreeMap::new();
        for mut g in session.groups {
            renumber.insert(g.id, self.next_id);
            g.id = self.next_id;
            self.next_id += 1;
            out.groups.push(g);
        }
        for mut t in session.tabs {
            if t.id == session.active {
                out.active = self.next_id;
            }
            t.id = self.next_id;
            self.next_id += 1;
            t.group = renumber.get(&t.group).copied().unwrap_or(0);
            t.loading = false;
            t.progress = 0;
            t.has_view = false;
            t.audible = false;
            out.tabs.push(t);
        }
        out
    }

    /// Делает данные профиля текущими.
    pub(crate) fn put_space(&mut self, s: Space) {
        (self.tabs, self.active, self.groups) = (s.tabs, s.active, s.groups);
        (self.bookmarks, self.pins, self.history) = (s.bookmarks, s.pins, s.history);
        self.tabs.sort_by_key(|t| !t.pinned);
        self.tidy_groups();
        if !self.is_current(self.active) {
            self.active = self.tabs.last().map(|t| t.id).unwrap_or(0);
        }
        if self.tabs.is_empty() {
            self.add_tab(String::new());
        }
        self.reveal(self.active);
    }

    /// Папка открытого профиля: вкладки, закладки, история, расширения, аккаунт.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Общая папка браузера: настройки, загрузки, обои, Tor.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn snapshot(&self) -> Snapshot {
        static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Snapshot {
            // Состояние под блокировкой, поэтому номера идут в том же порядке, что и изменения.
            rev: REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            tabs: self.tabs.clone(),
            active: self.active,
            bookmarks: self.bookmarks.clone(),
            pins: self.pins.clone(),
            settings: self.settings.clone(),
            platform: if cfg!(target_os = "android") { "android" } else { "desktop" },
            tor_mode: self.tor_mode,
            groups: self.groups.clone(),
            profiles: self.profiles.clone(),
            profile: self.profile.clone(),
        }
    }

    /// Идёт ли вкладка через Tor (своя Tor-вкладка или режим Tor на Android).
    pub fn is_tor(&self, id: u32) -> bool {
        self.tor_mode || self.tab(id).map(|t| t.tor).unwrap_or(false)
    }

    /// Вкладка любого профиля: события движка приходят и от тех, что ждут в стороне.
    pub fn tab(&self, id: u32) -> Option<&Tab> {
        self.tabs.iter().chain(self.parked.values().flat_map(|s| s.tabs.iter())).find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.all_tabs_mut().find(|t| t.id == id)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tab(self.active)
    }

    /// Должна ли сейчас быть видна страница активной вкладки (а не интерфейс).
    pub fn content_visible(&self) -> bool {
        !self.overlay && self.active_tab().map(|t| !t.url.is_empty()).unwrap_or(false)
    }

    pub fn add_tab(&mut self, url: String) -> u32 {
        self.add_tab_ex(url, false)
    }

    pub fn add_tab_ex(&mut self, url: String, tor: bool) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let title = if url.is_empty() { String::new() } else { title_from_url(&url) };
        self.tabs.push(Tab {
            id,
            url,
            title,
            tor,
            ..Default::default()
        });
        self.active = id;
        id
    }

    /// Режим Tor включили: запоминаем, что было открыто до него.
    #[cfg_attr(desktop, allow(dead_code))]
    pub fn enter_tor_mode(&mut self) {
        self.tor_mode = true;
        for t in &mut self.tabs {
            t.before_tor = Some((t.url.clone(), t.title.clone()));
        }
    }

    /// Режим Tor выключили: страницы, открытые через Tor, убираем — вкладка возвращается на
    /// прежний адрес или закрывается. Ответ: вкладки, чьё окно движка надо закрыть.
    #[cfg_attr(desktop, allow(dead_code))]
    pub fn leave_tor_mode(&mut self) -> Vec<u32> {
        self.tor_mode = false;
        let mut gone = Vec::new();
        for id in self.tabs.iter().filter(|t| t.tor).map(|t| t.id).collect::<Vec<_>>() {
            let Some(t) = self.tab_mut(id) else { continue };
            if t.has_view {
                gone.push(id);
            }
            match t.before_tor.take() {
                Some((url, title)) => {
                    (t.url, t.title) = (url, title);
                    (t.tor, t.has_view, t.loading) = (false, false, false);
                }
                None => {
                    self.remove_tab(id);
                }
            }
        }
        for t in &mut self.tabs {
            t.before_tor = None;
        }
        gone
    }

    /// Закрепить / открепить: закреплённые стоят в начале полоски.
    pub fn set_pinned(&mut self, id: u32, on: bool) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
        let mut t = self.tabs.remove(idx);
        t.pinned = on;
        let pinned = self.tabs.iter().filter(|t| t.pinned).count();
        self.tabs.insert(pinned, t);
        self.tidy_groups();
    }

    /// Перетаскивание: вкладка встаёт на место `to` (индекс в итоговом списке).
    /// Закреплённые и обычные не перемешиваются. `group` — в какую группу попала (0 — ни в какую).
    pub fn move_tab(&mut self, id: u32, to: usize, group: u32) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
        let mut t = self.tabs.remove(idx);
        t.group = group;
        let pinned = self.tabs.iter().filter(|t| t.pinned).count();
        let to = if t.pinned { to.min(pinned) } else { to.clamp(pinned, self.tabs.len()) };
        self.tabs.insert(to, t);
        self.tidy_groups();
    }

    /// Убирает вкладку и возвращает id новой активной (если активная поменялась).
    pub fn remove_tab(&mut self, id: u32) -> Option<u32> {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            for s in self.parked.values_mut() {
                s.tabs.retain(|t| t.id != id);
            }
            return None;
        };
        let group = self.tabs.remove(idx).group;
        if self.tabs.is_empty() {
            self.groups.clear();
            self.add_tab(String::new());
            return Some(self.active);
        }
        if self.active == id {
            // Сначала соседка по группе, потом просто следующая.
            let near = [Some(idx), idx.checked_sub(1)];
            let mate = near.iter().flatten().find(|i| group != 0 && self.tabs.get(**i).is_some_and(|t| t.group == group));
            let next = self.tabs[mate.copied().unwrap_or(idx.min(self.tabs.len() - 1))].id;
            self.active = next;
            self.tidy_groups();
            self.reveal(next);
            return Some(next);
        }
        self.tidy_groups();
        None
    }

    // ---------------------------------------------------- перенос из других браузеров

    /// Добавляет закладки, которых ещё нет; возвращает, сколько добавлено.
    pub fn import_bookmarks(&mut self, list: Vec<Bookmark>) -> usize {
        let mut have: HashSet<String> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
        let before = self.bookmarks.len();
        for mut b in list {
            if !is_web_url(&b.url) || !have.insert(b.url.clone()) {
                continue;
            }
            if b.title.trim().is_empty() {
                b.title = title_from_url(&b.url);
            }
            self.bookmarks.push(b);
        }
        self.save_bookmarks();
        self.bookmarks.len() - before
    }

    /// Открывает адреса фоновыми вкладками: страница загрузится, когда вкладку выберут.
    #[cfg_attr(mobile, allow(dead_code))]
    pub fn import_tabs(&mut self, list: Vec<(String, String)>) -> usize {
        let mut have: HashSet<String> = self.tabs.iter().map(|t| t.url.clone()).collect();
        let before = self.tabs.len();
        for (url, title) in list {
            if !is_web_url(&url) || !have.insert(url.clone()) {
                continue;
            }
            let title = if title.trim().is_empty() { title_from_url(&url) } else { title };
            self.tabs.push(Tab { id: self.next_id, url, title, ..Default::default() });
            self.next_id += 1;
        }
        self.save_session();
        self.tabs.len() - before
    }

    /// Вливает чужую историю в свою по времени; одинаковые адреса — с последним посещением.
    #[cfg_attr(mobile, allow(dead_code))]
    pub fn import_history(&mut self, list: Vec<HistoryEntry>) -> usize {
        if !self.settings.save_history || list.is_empty() {
            return 0;
        }
        let have: HashSet<String> = self.history.iter().map(|h| h.url.clone()).collect();
        let mut all = std::mem::take(&mut self.history);
        all.extend(list);
        all.sort_by_key(|h| std::cmp::Reverse(h.time));
        let mut seen = HashSet::new();
        all.retain(|h| seen.insert(h.url.clone()));
        all.truncate(HISTORY_LIMIT);
        all.reverse();
        self.history = all;
        self.save_history();
        self.history.iter().filter(|h| !have.contains(&h.url)).count()
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        if let Some(i) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(i);
            self.save_bookmarks();
            false
        } else {
            let title = if title.is_empty() { title_from_url(url) } else { title.to_string() };
            self.bookmarks.push(Bookmark { url: url.to_string(), title });
            self.save_bookmarks();
            true
        }
    }

    pub fn remove_bookmark(&mut self, url: &str) {
        self.bookmarks.retain(|b| b.url != url);
        self.save_bookmarks();
    }

    /// Закрепляет сайт на стартовой странице (или переименовывает уже закреплённый).
    pub fn add_pin(&mut self, url: &str, title: &str) {
        if url.is_empty() {
            return;
        }
        let title = if title.trim().is_empty() { title_from_url(url) } else { title.trim().to_string() };
        if let Some(p) = self.pins.iter_mut().find(|p| p.url == url) {
            p.title = title;
        } else {
            self.pins.push(Pin { url: url.to_string(), title });
        }
        save(&self.dir.join("pins.json"), &self.pins);
    }

    pub fn remove_pin(&mut self, url: &str) {
        self.pins.retain(|p| p.url != url);
        save(&self.dir.join("pins.json"), &self.pins);
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        if !self.settings.save_history || !is_web_url(url) {
            return;
        }
        let title = if title.is_empty() { title_from_url(url) } else { title.to_string() };
        // Повторное посещение поднимает запись наверх вместо дубля.
        if let Some(last) = self.history.last_mut() {
            if last.url == url {
                last.title = title;
                last.time = now();
                self.save_history();
                return;
            }
        }
        self.history.retain(|h| h.url != url);
        self.history.push(HistoryEntry { url: url.to_string(), title, time: now() });
        if self.history.len() > HISTORY_LIMIT {
            let extra = self.history.len() - HISTORY_LIMIT;
            self.history.drain(..extra);
        }
        self.save_history();
    }

    /// Обновляет заголовок уже записанного в историю адреса.
    pub fn update_history_title(&mut self, url: &str, title: &str) {
        if title.is_empty() {
            return;
        }
        if let Some(h) = self.history.iter_mut().rev().find(|h| h.url == url) {
            if h.title != title {
                h.title = title.to_string();
                self.save_history();
            }
        }
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        let q = query.trim().to_lowercase();
        self.history
            .iter()
            .rev()
            .filter(|h| {
                q.is_empty() || h.url.to_lowercase().contains(&q) || h.title.to_lowercase().contains(&q)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.save_history();
    }

    pub fn set_settings(&mut self, s: Settings) {
        self.settings = s;
        if !self.settings.save_history {
            self.forget_history();
        }
        save(&self.root.join("settings.json"), &self.settings);
        self.save_session();
    }

    pub fn save_session(&self) {
        // Вкладки Tor на диск не попадают; закреплённые — всегда.
        let restore = self.settings.restore_tabs;
        let session = Session {
            tabs: self
                .tabs
                .iter()
                .filter(|t| restore || t.pinned)
                .filter_map(|t| match (&t.before_tor, t.tor) {
                    (_, false) => Some(t.clone()),
                    (Some((url, title)), true) if !url.is_empty() => {
                        Some(Tab { url: url.clone(), title: title.clone(), tor: false, ..t.clone() })
                    }
                    _ => None,
                })
                .collect(),
            active: self.active,
            groups: self.groups.clone(),
        };
        save(&self.dir.join("session.json"), &session);
    }

    fn save_bookmarks(&self) {
        save(&self.dir.join("bookmarks.json"), &self.bookmarks);
    }

    fn save_history(&self) {
        save(&self.dir.join("history.json"), &self.history);
    }
}

pub fn is_web_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Короткое имя сайта для вкладки, пока страница не сообщила свой заголовок.
pub fn title_from_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_else(|| url.to_string())
}

/// Поиск всегда через Google.
pub fn search_url(query: &str) -> String {
    let q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    format!("https://www.google.com/search?q={q}")
}

fn is_ipv4(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok()
}

/// Похоже ли начало строки на адрес сайта (example.com, localhost:3000, 10.0.0.1/x).
fn looks_like_host(s: &str) -> bool {
    let hostport = s.split(['/', '?', '#']).next().unwrap_or("");
    let host = match hostport.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        Some(_) => return false,
        None => hostport,
    };
    if host.eq_ignore_ascii_case("localhost") || is_ipv4(host) {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    let tld_ok = tld.chars().count() >= 2 && tld.chars().all(|c| c.is_alphabetic());
    let chars_ok = host.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.');
    tld_ok && chars_ok
}

/// Превращает ввод в адресной строке в URL: адрес как есть, домен — с https://, остальное — поиск.
pub fn resolve_input(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    // Путь к файлу Windows: C:\папка\файл.html
    let b = s.as_bytes();
    if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        if let Ok(u) = url::Url::from_file_path(s) {
            return Some(u.to_string());
        }
    }
    if !s.contains(char::is_whitespace) {
        if let Ok(u) = url::Url::parse(s) {
            if matches!(u.scheme(), "http" | "https" | "file" | "about" | "data" | "ftp" | "view-source")
            {
                return Some(u.to_string());
            }
        }
        if looks_like_host(s) {
            let host = s.split([':', '/', '?', '#']).next().unwrap_or("");
            let scheme = if host.eq_ignore_ascii_case("localhost") || is_ipv4(host) { "http" } else { "https" };
            if let Ok(u) = url::Url::parse(&format!("{scheme}://{s}")) {
                return Some(u.to_string());
            }
        }
    }
    Some(search_url(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_input() {
        let g = |s| resolve_input(s).unwrap();
        assert_eq!(g("example.com"), "https://example.com/");
        assert_eq!(g("https://rust-lang.org/learn"), "https://rust-lang.org/learn");
        assert_eq!(g("localhost:3000"), "http://localhost:3000/");
        assert_eq!(g("192.168.0.1/admin"), "http://192.168.0.1/admin");
        assert_eq!(g("сайт.рф"), "https://xn--80aswg.xn--p1ai/");
        assert_eq!(g("как сделать браузер"), "https://www.google.com/search?q=%D0%BA%D0%B0%D0%BA+%D1%81%D0%B4%D0%B5%D0%BB%D0%B0%D1%82%D1%8C+%D0%B1%D1%80%D0%B0%D1%83%D0%B7%D0%B5%D1%80");
        assert_eq!(g("rust"), "https://www.google.com/search?q=rust");
        assert_eq!(g("file.txt version 2"), "https://www.google.com/search?q=file.txt+version+2");
        assert!(resolve_input("   ").is_none());
    }

    #[test]
    fn tabs_lifecycle() {
        let dir = std::env::temp_dir().join(format!("ferrum-test-{}", std::process::id()));
        let mut b = Browser::load(dir.clone());
        assert_eq!(b.tabs.len(), 1);
        let first = b.snapshot().rev;
        assert!(b.snapshot().rev > first, "снимок без порядка: старый ляжет поверх нового");
        let first = b.active;
        let second = b.add_tab("https://example.com/".into());
        assert_eq!(b.active, second);
        assert!(b.content_visible());
        assert_eq!(b.remove_tab(second), Some(first));
        assert!(!b.content_visible());
        assert_eq!(b.remove_tab(first), Some(b.active));
        assert_eq!(b.tabs.len(), 1);
        assert!(b.toggle_bookmark("https://a.b/", ""));
        assert!(b.is_bookmarked("https://a.b/"));
        assert!(!b.toggle_bookmark("https://a.b/", ""));
        assert!(b.pins.is_empty(), "по умолчанию закреплённых сайтов нет");
        b.add_pin("https://youtube.com/", "");
        b.add_pin("https://youtube.com/", "YT");
        assert_eq!(b.pins.len(), 1);
        assert_eq!(b.pins[0].title, "YT");
        b.remove_pin("https://youtube.com/");
        assert!(b.pins.is_empty());
        b.record_visit("https://a.b/", "A");
        b.record_visit("https://c.d/", "C");
        b.record_visit("https://a.b/", "A2");
        let h = b.search_history("", 10);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].title, "A2");
        let _ = fs::remove_dir_all(dir);
    }
}
