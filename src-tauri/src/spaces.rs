//! Профили и группы вкладок (данные, без движка).
//!
//! Профиль — своё пространство: вкладки, группы, закладки, история, закреплённые сайты и входы
//! на сайты (хранилище движка называется по номеру профиля). Настройки у профилей общие.
//! Вкладки остальных открывавшихся профилей лежат в `Browser::parked` и живут дальше: музыка
//! играет, а забытые через время усыпляет обычная экономия памяти.

use crate::core::{load, save, Bookmark, Browser, HistoryEntry, Pin, Tab};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Группа вкладок. Её вкладки всегда стоят подряд.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub color: String,
    pub collapsed: bool,
}

/// Профиль. У основного номер пустой, у остальных — 16 шестнадцатеричных знаков.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// profiles.json
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    pub list: Vec<Profile>,
    pub current: String,
}

impl Profiles {
    /// Основной есть всегда и стоит первым; чужие номера (они становятся именем папки) — прочь.
    pub fn read(root: &Path) -> Self {
        let mut p: Profiles = load(&root.join("profiles.json"));
        p.list.retain(|x| x.id.is_empty() || valid(&x.id));
        if !p.list.iter().any(|x| x.id.is_empty()) {
            p.list.insert(0, Profile::default());
        }
        p.list.sort_by_key(|x| !x.id.is_empty());
        if !p.list.iter().any(|x| x.id == p.current) {
            p.current.clear();
        }
        p
    }
}

/// Вкладки и данные профиля, который сейчас не на экране.
#[derive(Default)]
pub struct Space {
    pub tabs: Vec<Tab>,
    pub active: u32,
    pub groups: Vec<Group>,
    pub bookmarks: Vec<Bookmark>,
    pub pins: Vec<Pin>,
    pub history: Vec<HistoryEntry>,
}

fn valid(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())
}

pub fn dir_of(root: &Path, id: &str) -> PathBuf {
    if id.is_empty() { root.to_path_buf() } else { root.join("profiles").join(id) }
}

fn short(s: &str, max: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

// ---------------------------------------------------------------- профили

impl Browser {
    /// Вкладка текущего профиля (а не того, что ждёт в стороне).
    pub fn is_current(&self, id: u32) -> bool {
        self.tabs.iter().any(|t| t.id == id)
    }

    /// Профиль, которому принадлежит вкладка.
    fn profile_of(&self, tab: u32) -> &str {
        self.parked.iter().find(|(_, s)| s.tabs.iter().any(|t| t.id == tab)).map(|(id, _)| id.as_str()).unwrap_or(&self.profile)
    }

    /// Имя хранилища движка для вкладки; None — основной профиль.
    pub fn engine_profile(&self, tab: u32) -> Option<String> {
        Some(self.profile_of(tab)).filter(|p| !p.is_empty()).map(str::to_string)
    }

    pub fn profile_dir(&self, id: &str) -> PathBuf {
        dir_of(&self.root, id)
    }

    /// Вкладки всех профилей.
    pub fn all_tabs_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().chain(self.parked.values_mut().flat_map(|s| s.tabs.iter_mut()))
    }

    #[cfg_attr(mobile, allow(dead_code))]
    pub fn audible_ids(&self) -> Vec<u32> {
        self.tabs.iter().chain(self.parked.values().flat_map(|s| s.tabs.iter())).filter(|t| t.audible).map(|t| t.id).collect()
    }

    /// Ссылка, открытая фоновой страницей другого профиля, остаётся в том профиле.
    pub fn add_parked_tab(&mut self, parent: u32, url: String) {
        let id = self.next_id;
        if let Some(s) = self.parked.values_mut().find(|s| s.tabs.iter().any(|t| t.id == parent)) {
            s.tabs.push(Tab { id, title: crate::core::title_from_url(&url), url, ..Default::default() });
            self.next_id += 1;
        }
    }

    fn save_profiles(&self) {
        save(&self.root.join("profiles.json"), &Profiles { list: self.profiles.clone(), current: self.profile.clone() });
    }

    pub fn switch_profile(&mut self, id: &str) -> bool {
        if id == self.profile || !self.profiles.iter().any(|p| p.id == id) {
            return false;
        }
        self.save_session();
        let old = Space {
            tabs: std::mem::take(&mut self.tabs),
            active: self.active,
            groups: std::mem::take(&mut self.groups),
            bookmarks: std::mem::take(&mut self.bookmarks),
            pins: std::mem::take(&mut self.pins),
            history: std::mem::take(&mut self.history),
        };
        self.parked.insert(std::mem::replace(&mut self.profile, id.to_string()), old);
        self.dir = self.profile_dir(id);
        let _ = std::fs::create_dir_all(&self.dir);
        let space = match self.parked.remove(id) {
            Some(s) => s,
            None => self.read_space(),
        };
        self.put_space(space);
        self.save_session();
        self.save_profiles();
        true
    }

    /// Историю больше не сохраняем: стираем её у всех профилей, а не только у открытого.
    pub fn forget_history(&mut self) {
        self.clear_history();
        for s in self.parked.values_mut() {
            s.history.clear();
        }
        for p in &self.profiles {
            let _ = std::fs::remove_file(dir_of(&self.root, &p.id).join("history.json"));
        }
    }

    pub fn add_profile(&mut self, name: &str, color: &str) -> String {
        let id = random_id();
        self.profiles.push(Profile { id: id.clone(), name: short(name, 40), color: color.into() });
        self.save_profiles();
        id
    }

    pub fn edit_profile(&mut self, id: &str, name: &str, color: &str) {
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.name = short(name, 40);
            p.color = color.into();
        }
        self.save_profiles();
    }

    /// Удаляет профиль со всеми данными (основной — нельзя). Ответ: вкладки, чьи окна закрыть.
    pub fn delete_profile(&mut self, id: &str) -> Option<Vec<u32>> {
        if !valid(id) || !self.profiles.iter().any(|p| p.id == id) {
            return None;
        }
        if self.profile == id {
            self.switch_profile("");
        }
        let views = self.parked.remove(id).map(|s| s.tabs.iter().filter(|t| t.has_view).map(|t| t.id).collect()).unwrap_or_default();
        self.profiles.retain(|p| p.id != id);
        self.save_profiles();
        let _ = std::fs::remove_dir_all(self.profile_dir(id));
        Some(views)
    }
}

// ---------------------------------------------------------------- группы

impl Browser {
    /// Приводит группы в порядок: вкладки группы стоят подряд, пустых групп нет,
    /// закреплённые вкладки в группы не входят.
    pub fn tidy_groups(&mut self) {
        let known: Vec<u32> = self.groups.iter().map(|g| g.id).collect();
        for t in &mut self.tabs {
            if t.pinned || !known.contains(&t.group) {
                t.group = 0;
            }
        }
        let mut rest = std::mem::take(&mut self.tabs);
        while !rest.is_empty() {
            let t = rest.remove(0);
            let g = t.group;
            self.tabs.push(t);
            if g != 0 {
                let (own, other): (Vec<Tab>, Vec<Tab>) = rest.into_iter().partition(|x| x.group == g);
                self.tabs.extend(own);
                rest = other;
            }
        }
        let tabs = &self.tabs;
        self.groups.retain(|g| tabs.iter().any(|t| t.group == g.id));
    }

    fn folded(&self, group: u32) -> bool {
        group != 0 && self.groups.iter().any(|g| g.id == group && g.collapsed)
    }

    /// Вкладку открыли — свёрнутая группа, в которой она лежит, раскрывается.
    pub fn reveal(&mut self, id: u32) {
        let group = self.tabs.iter().find(|t| t.id == id).map(|t| t.group).unwrap_or(0);
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == group) {
            g.collapsed = false;
        }
    }

    /// Собрать вкладки в группу: новую (group = None) или уже существующую.
    pub fn group_tabs(&mut self, ids: &[u32], group: Option<u32>, name: &str, color: &str) -> Option<u32> {
        if !self.tabs.iter().any(|t| ids.contains(&t.id) && !t.pinned) {
            return None;
        }
        let id = match group {
            Some(g) => self.groups.iter().find(|x| x.id == g)?.id,
            None => {
                let id = self.next_id;
                self.next_id += 1;
                self.groups.push(Group { id, name: short(name, 40), color: color.into(), collapsed: false });
                id
            }
        };
        // Добавленные встают в конец группы.
        let (mut moved, mut rest): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(|t| group.is_some() && ids.contains(&t.id) && !t.pinned && t.group != id);
        for t in moved.iter_mut().chain(rest.iter_mut().filter(|t| ids.contains(&t.id))) {
            t.group = id;
        }
        let at = rest.iter().rposition(|t| t.group == id).map(|i| i + 1).unwrap_or(rest.len());
        rest.splice(at..at, moved);
        self.tabs = rest;
        self.tidy_groups();
        Some(id)
    }

    /// Вкладка выходит из группы и встаёт сразу за ней.
    pub fn ungroup_tab(&mut self, id: u32) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id && t.group != 0) else { return };
        let mut t = self.tabs.remove(i);
        let end = self.tabs.iter().rposition(|x| x.group == t.group).map(|e| e + 1).unwrap_or(i);
        t.group = 0;
        self.tabs.insert(end, t);
        self.tidy_groups();
    }

    /// Расформировать группу: вкладки остаются.
    pub fn dissolve_group(&mut self, id: u32) {
        self.groups.retain(|g| g.id != id);
        self.tidy_groups();
    }

    pub fn edit_group(&mut self, id: u32, name: &str, color: &str) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
            g.name = short(name, 40);
            g.color = color.into();
        }
    }

    /// Свернуть или развернуть. Если открытая вкладка прячется — открываем ближайшую видимую.
    pub fn collapse_group(&mut self, id: u32, on: bool) {
        if on && self.tabs.iter().any(|t| t.id == self.active && t.group == id) {
            let seen = |t: &&Tab| t.group != id && !self.folded(t.group);
            let last = self.tabs.iter().rposition(|t| t.group == id).unwrap_or(0);
            let next = self.tabs[last..].iter().find(seen).or_else(|| self.tabs[..last].iter().rev().find(seen)).map(|t| t.id);
            match next {
                Some(n) => self.active = n,
                None => {
                    self.add_tab(String::new());
                }
            }
        }
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
            g.collapsed = on;
        }
    }

    /// Закрыть группу вместе с вкладками. Ответ: вкладки, чьи окна закрыть.
    pub fn close_group(&mut self, id: u32) -> Vec<u32> {
        let all: Vec<(u32, bool)> = self.tabs.iter().filter(|t| t.group == id && id != 0).map(|t| (t.id, t.has_view)).collect();
        for (t, _) in &all {
            self.remove_tab(*t);
        }
        all.into_iter().filter(|x| x.1).map(|x| x.0).collect()
    }

    /// Перетащить группу целиком: `to` — место среди остальных вкладок.
    pub fn move_group(&mut self, id: u32, to: usize) {
        let (own, mut rest): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut self.tabs).into_iter().partition(|t| t.group == id && id != 0);
        let mut to = to.clamp(rest.iter().filter(|t| t.pinned).count(), rest.len());
        // Внутрь чужой группы не встаём — только за неё.
        while to > 0 && to < rest.len() && rest[to].group != 0 && rest[to].group == rest[to - 1].group {
            to += 1;
        }
        rest.splice(to..to, own);
        self.tabs = rest;
        self.tidy_groups();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(tag: &str) -> (Browser, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ferrum-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Browser::load(dir.clone()), dir)
    }
    fn order(b: &Browser) -> Vec<u32> {
        b.tabs.iter().map(|t| t.id).collect()
    }

    #[test]
    fn groups() {
        let (mut b, dir) = browser("groups");
        let t: Vec<u32> = std::iter::once(b.active).chain((0..5).map(|i| b.add_tab(format!("https://s{i}.com/")))).collect();
        // Вкладки собираются рядом, на месте первой.
        let g = b.group_tabs(&[t[1], t[4]], None, "  Работа  дома ", "#112233").unwrap();
        assert_eq!(b.groups[0].name, "Работа дома");
        assert_eq!(order(&b), vec![t[0], t[1], t[4], t[2], t[3], t[5]]);
        // Добавление в существующую — в её конец.
        b.group_tabs(&[t[0]], Some(g), "", "");
        assert_eq!(order(&b), vec![t[1], t[4], t[0], t[2], t[3], t[5]]);
        b.ungroup_tab(t[1]);
        assert_eq!(order(&b), vec![t[4], t[0], t[1], t[2], t[3], t[5]]);
        // Сворачивание прячет открытую вкладку — открывается соседняя видимая.
        b.active = t[0];
        b.collapse_group(g, true);
        assert_eq!(b.active, t[1]);
        b.reveal(t[4]);
        assert!(!b.groups[0].collapsed);
        // Перенос группы не разрывает другую.
        let h = b.group_tabs(&[t[2], t[3]], None, "B", "").unwrap();
        b.move_group(g, 2);
        assert_eq!(order(&b), vec![t[1], t[2], t[3], t[4], t[0], t[5]]);
        // Перетаскивание вкладки в группу и из неё.
        b.move_tab(t[5], 1, h);
        assert_eq!(order(&b), vec![t[1], t[5], t[2], t[3], t[4], t[0]]);
        assert_eq!(b.tab(t[5]).unwrap().group, h);
        // Закреплённая из группы выходит; пустая группа исчезает.
        b.set_pinned(t[4], true);
        b.set_pinned(t[0], true);
        assert_eq!(b.groups.len(), 1);
        // Группа переживает перезапуск, номера раздаются заново.
        b.collapse_group(h, true);
        b.save_session();
        let r = Browser::load(dir.clone());
        assert_eq!((r.groups.len(), r.groups[0].name.as_str(), r.groups[0].collapsed), (1, "B", true));
        assert_eq!(r.tabs.iter().filter(|x| x.group == r.groups[0].id).count(), 3);
        assert_eq!(b.close_group(h).len(), 0);
        assert!(b.groups.is_empty() && b.tabs.len() == 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn collapsing_everything_opens_new_tab() {
        let (mut b, dir) = browser("fold");
        let g = b.group_tabs(&[b.active], None, "A", "").unwrap();
        b.collapse_group(g, true);
        assert_eq!(b.tabs.len(), 2);
        assert_eq!(b.active_tab().unwrap().group, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn profiles() {
        let (mut b, dir) = browser("profiles");
        let main_tab = b.add_tab("https://main.com/".into());
        b.tab_mut(main_tab).unwrap().has_view = true;
        b.toggle_bookmark("https://main.com/", "");
        let work = b.add_profile("Работа", "#3d8bff");
        assert!(valid(&work) && b.switch_profile(&work) && !b.switch_profile(&work) && !b.switch_profile("нет"));
        // В новом профиле пусто, но вкладки прежнего живы и знают свой профиль.
        assert!(b.bookmarks.is_empty() && b.tabs.len() == 1 && b.tabs[0].url.is_empty());
        assert!(!b.is_current(main_tab) && b.tab(main_tab).unwrap().has_view);
        assert_eq!((b.engine_profile(main_tab), b.engine_profile(b.active)), (None, Some(work.clone())));
        b.add_parked_tab(main_tab, "https://popup.com/".into());
        let w = b.add_tab("https://work.com/".into());
        b.record_visit("https://work.com/", "W");
        assert!(b.switch_profile(""));
        assert!(b.is_current(main_tab) && b.bookmarks.len() == 1 && b.history.is_empty());
        assert!(b.tabs.iter().any(|t| t.url == "https://popup.com/"));
        // После перезапуска открыт тот же профиль, данные не смешались.
        b.switch_profile(&work);
        let mut r = Browser::load(dir.clone());
        assert_eq!((r.profile.as_str(), r.profiles.len()), (work.as_str(), 2));
        assert!(r.tabs.iter().any(|t| t.url == "https://work.com/") && r.history.len() == 1 && r.bookmarks.is_empty());
        // Выключили историю — она стирается и у профиля, который сейчас не открыт.
        b.switch_profile("");
        b.record_visit("https://main.com/", "M");
        let files = [dir.join("history.json"), dir.join("profiles").join(&work).join("history.json")];
        assert!(files.iter().all(|f| f.exists()));
        b.set_settings(crate::core::Settings { save_history: false, ..b.settings.clone() });
        assert!(!files.iter().any(|f| f.exists()) && b.history.is_empty());
        b.switch_profile(&work);
        assert!(b.history.is_empty());
        // Удаление: окна закрыть, папку стереть, открыть основной.
        b.tab_mut(w).unwrap().has_view = true;
        assert_eq!(b.delete_profile(&work), Some(vec![w]));
        assert!(b.profile.is_empty() && !dir.join("profiles").join(&work).exists() && b.delete_profile("").is_none());
        assert!(r.delete_profile("../..").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
