'use strict';
// Интерфейс Ferrum. Вся логика вкладок и данных живёт в Rust; здесь только отрисовка
// состояния, которое присылает ядро (событие "state"), и вызовы его команд.
// Тексты — через t() из i18n.js.

const TAURI = window.__TAURI__;
const invoke = TAURI ? TAURI.core.invoke : async () => null;
const listen = TAURI ? TAURI.event.listen : async () => {};
const $ = (s) => document.querySelector(s);
const isAndroid = /Android/i.test(navigator.userAgent);

let S = { tabs: [], active: 0, bookmarks: [], pins: [], settings: {}, platform: isAndroid ? 'android' : 'desktop' };
let panel = null;          // открытая панель: menu | tabs | history | bookmarks | settings | suggest | addpin
let editing = false;       // пользователь печатает в адресной строке
let suggestSel = -1;
let suggestPick = '';
let shownLang = null;      // язык, которым сейчас подписан статический интерфейс

// Быстрые варианты в окне «Закрепить сайт» (по умолчанию ничего не закреплено).
const PIN_SUGGESTIONS = [
  { url: 'https://www.youtube.com/', title: 'YouTube' },
  { url: 'https://en.wikipedia.org/', title: 'Wikipedia' },
  { url: 'https://mail.google.com/', title: 'Gmail' },
  { url: 'https://maps.google.com/', title: 'Google Maps' },
  { url: 'https://translate.google.com/', title: 'Google Translate' },
  { url: 'https://github.com/', title: 'GitHub' },
];

// ------------------------------------------------------------ иконки
const P = {
  back: '<path d="M15 18l-6-6 6-6"/>',
  forward: '<path d="M9 18l6-6-6-6"/>',
  reload: '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/>',
  stop: '<path d="M18 6L6 18M6 6l12 12"/>',
  home: '<path d="M3 10.5L12 3l9 7.5"/><path d="M5 9v11h5v-6h4v6h5V9"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  x: '<path d="M18 6L6 18M6 6l12 12"/>',
  menu: '<circle cx="12" cy="5" r="1.3"/><circle cx="12" cy="12" r="1.3"/><circle cx="12" cy="19" r="1.3"/>',
  star: '<path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z"/>',
  lock: '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
  warn: '<path d="M12 3l9.5 17h-19z"/><path d="M12 10v4M12 17.5v.01"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.7 3.8 5.7 3.8 9s-1.3 6.3-3.8 9c-2.5-2.7-3.8-5.7-3.8-9S9.5 5.7 12 3z"/>',
  history: '<path d="M3 12a9 9 0 1 0 3-6.7"/><path d="M3 4v5h5"/><path d="M12 7v5l3 2"/>',
  bookmarks: '<path d="M6 3h12v18l-6-4-6 4z"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  tabs: '<rect x="3" y="7" width="14" height="14" rx="2"/><path d="M7 3h12a2 2 0 0 1 2 2v12"/>',
  trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>',
  close: '<path d="M18 6L6 18M6 6l12 12"/>',
  exit: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="M16 17l5-5-5-5M21 12H9"/>',
  pin: '<path d="M12 17v5"/><path d="M9 3h6l-1 6 4 4H6l4-4z"/>',
  download: '<path d="M12 4v11"/><path d="M7 10l5 5 5-5"/><path d="M5 20h14"/>',
  shield: '<path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"/><path d="M9 12l2 2 4-4"/>',
  zap: '<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5v.01"/>',
  palette: '<path d="M12 3a9 9 0 1 0 0 18c1.1 0 1.7-.8 1.7-1.6 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.8-1.7 1.7-1.7H16a5 5 0 0 0 5-5C21 6.6 17 3 12 3z"/><circle cx="7.5" cy="11.5" r="1"/><circle cx="10" cy="7.5" r="1"/><circle cx="15" cy="7.5" r="1"/>',
  pause: '<path d="M9 5v14M15 5v14"/>',
  play: '<path d="M7 4l13 8-13 8z"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  external: '<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
  expand: '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
  wmin: '<path d="M5 12h14"/>',
  wmax: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
  wrestore: '<rect x="5" y="8" width="11" height="11" rx="1.5"/><path d="M8 8V6.5A1.5 1.5 0 0 1 9.5 5h8A1.5 1.5 0 0 1 19 6.5v8a1.5 1.5 0 0 1-1.5 1.5H16"/>',
  wclose: '<path d="M6 6l12 12M18 6L6 18"/>',
  volume: '<path d="M11 5L6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 5.5a9 9 0 0 1 0 13"/>',
  muted: '<path d="M11 5L6 9H3v6h3l5 4z"/><path d="M22 9l-6 6M16 9l6 6"/>',
  puzzle: '<path d="M10 4.500a2 2 0 0 1 4 0V6h4a1 1 0 0 1 1 1v4h-1.200a2 2 0 0 0 0 4H19v4a1 1 0 0 1-1 1h-4v-1.200a2 2 0 0 0-4 0V20H6a1 1 0 0 1-1-1v-4h1.200a2 2 0 0 0 0-4H5V7a1 1 0 0 1 1-1h4z"/>',
  apps: [5, 12, 19].map((y) => [5, 12, 19].map((x) => `<circle cx="${x}" cy="${y}" r="2" fill="currentColor" stroke="none"/>`).join('')).join(''),
  up: '<path d="M6 15l6-6 6 6"/>',
  down: '<path d="M6 9l6 6 6-6"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4.500 20.500c.8-4 3.800-6 7.500-6s6.700 2 7.500 6"/>',
  group: '<rect x="3" y="8" width="18" height="12" rx="2.500"/><path d="M5 8V6a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>',
  ungroup: '<path d="M5 12v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6"/><path d="M12 15V4M8 8l4-4 4 4"/>',
  pencil: '<path d="M4 20l1-4.500L16.500 4a2.100 2.100 0 0 1 3 3L8 18.500z"/><path d="M14 6.500l3 3"/>',
  check: '<path d="M5 12.500l4.500 4.500L19 7.500"/>',
  image: '<rect x="3" y="4" width="18" height="16" rx="2.500"/><circle cx="8.500" cy="9.500" r="1.600"/><path d="M4 17.500l5-5 4 4 3-3 4.500 4.500"/>',
  snow: '<path d="M12 2v20M3.3 7l17.4 10M20.7 7L3.3 17"/><path d="M9.5 3.5L12 6l2.5-2.5M9.5 20.5L12 18l2.5 2.5"/>',
  pip: '<rect x="2.5" y="4.5" width="19" height="15" rx="2"/><rect x="11.5" y="11" width="7.5" height="5.5" rx="1" fill="currentColor" stroke="none"/>',
  tor: '<path d="M12 2.5c.4 1.6 1.4 2.6 3 3.2"/><circle cx="12" cy="14" r="7.5"/><ellipse cx="12" cy="14" rx="4.6" ry="7.5"/><ellipse cx="12" cy="14" rx="1.6" ry="7.5"/>',
};
const icon = (n) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${P[n]}</svg>`;

function el(tag, attrs = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') e.className = v;
    else if (k === 'html') e.innerHTML = v;
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) e.setAttribute(k, v === true ? '' : v);
  }
  for (const kid of kids.flat()) if (kid != null) e.append(kid);
  return e;
}

// ------------------------------------------------------------ помощники
const activeTab = () => S.tabs.find((x) => x.id === S.active) || { url: '', title: '' };
const isBookmarked = (url) => S.bookmarks.some((b) => b.url === url);
const isPinned = (url) => (S.pins || []).some((p) => p.url === url);

function hostOf(url) {
  try { return new URL(url).hostname.replace(/^www\./, ''); } catch { return ''; }
}

// Адрес для показа человеку: %D0%9F... → П, xn--... остаётся как есть.
function prettyUrl(url) {
  if (!url) return '';
  try { return decodeURI(url); } catch { return url; }
}

const FAV = new Map(); // адрес значка → удалось ли загрузить: без мигания и лишних запросов
function favicon(url, label, tor) {
  const box = el('span', { class: 'fav' });
  if (!url) { box.textContent = 'Fe'; box.style.fontSize = '8px'; return box; }
  const h = hostOf(url);
  box.textContent = (label || h || '?').trim().charAt(0).toUpperCase();
  // Для вкладок Tor и сайтов .onion значок не запрашиваем: интерфейс ходит в сеть напрямую,
  // и сайт (или провайдер) увидел бы настоящий IP.
  if (!tor && /^https?:/.test(url) && !h.endsWith('.onion')) {
    const src = new URL(url).origin + '/favicon.ico';
    if (FAV.get(src) === false) return box;
    const img = new Image();
    img.referrerPolicy = 'no-referrer';
    const put = () => { box.textContent = ''; box.classList.add('img'); box.append(img); };
    if (FAV.get(src)) put();
    img.onload = () => { const ok = img.naturalWidth > 1; FAV.set(src, ok); if (ok && !img.isConnected) put(); };
    img.onerror = () => FAV.set(src, false);
    img.src = src;
  }
  return box;
}

let toastTimer;
function toast(text) {
  const box = $('#toast');
  box.textContent = text;
  box.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => box.classList.remove('show'), 2200);
}

// Кнопка, которая просит нажать второй раз для подтверждения.
function armed(btn, label, action) {
  btn.addEventListener('click', () => {
    if (btn.classList.contains('armed')) { action(); return; }
    const old = btn.textContent;
    btn.classList.add('armed');
    btn.textContent = label;
    setTimeout(() => { btn.classList.remove('armed'); btn.textContent = old; }, 3000);
  });
  return btn;
}

const call = (cmd, args) => invoke(cmd, args).catch((e) => { console.error(cmd, e); toast(String(e)); });

// ------------------------------------------------------------ действия
function go(input) {
  if (!input || !input.trim()) return;
  hidePanel();
  editing = false;
  $('#url').blur();
  call('navigate', { input });
}
const newTab = (input) => {
  hidePanel();
  if (!input) $('#url').value = '';
  call('new_tab', { input: input || null });
  if (!input && !isAndroid) focusAddress();
};
const closeTab = (id) => {
  const tab = S.tabs.find((x) => x.id === id);
  if (tab && tab.pinned) { toast(t('pinnedNoClose')); return; }
  if (id === S.active) leaveAddress();
  call('close_tab', { id });
};
// Недописанный текст в адресной строке относится к прежней вкладке.
const leaveAddress = () => { editing = false; $('#url').blur(); };
const activateTab = (id) => { hidePanel(); leaveAddress(); call('activate_tab', { id }); };

// ------------------------------------------------------------ плавающее окно для видео
async function togglePip() {
  if (isAndroid) return;
  closePanel();
  if (!activeTab().url) { toast(t('pipNoVideo')); return; }
  const r = await call('toggle_pip');
  if (r === 'novideo') toast(t('pipNoVideo'));
  else if (r === 'error' || (r && r.startsWith('err:'))) toast(t('pipFail') + (r.length > 4 ? ': ' + r.slice(4) : ''));
}

// ------------------------------------------------------------ Tor
// Windows: отдельные вкладки Tor; Android: режим Tor для всего браузера.
let TOR = { state: 'off' };
const torActive = () => (isAndroid ? !!S.torMode : !!activeTab().tor);
const newTorTab = () => {
  hidePanel();
  $('#url').value = '';
  call('new_tor_tab', { input: null });
  focusAddress();
};
async function toggleTorMode() {
  const on = !S.torMode;
  closePanel();
  await call('set_tor_mode', { on });
  toast(on ? t('torOn') : t('torOff'));
}
function torText() {
  if (TOR.state === 'starting') return t('torConnecting', TOR.percent || 0);
  if (TOR.state === 'failed') return t('torFailed');
  return TOR.state === 'ready' ? t('torReady') : 'Tor';
}
function onTor(st) {
  const was = TOR.state;
  TOR = st || { state: 'off' };
  if (TOR.state === 'ready' && was === 'starting') toast(t('torReady'));
  if (TOR.state === 'failed' && was !== 'failed') toast(t('torFailed') + (TOR.error ? ': ' + TOR.error : ''));
  renderTor();
}
function renderTor() {
  const on = torActive();
  document.body.classList.toggle('tor', on);
  const b = $('#torbadge');
  b.hidden = !on;
  if (on) {
    b.className = 'tor-' + TOR.state;
    b.innerHTML = icon('tor');
    // На телефоне места мало: когда всё подключено, хватает луковицы.
    if (!isAndroid || TOR.state !== 'ready') b.append(el('span', {}, TOR.state === 'ready' ? 'Tor' : torText()));
    b.title = torText();
  }
  const info = $('#torinfo');
  info.hidden = !on;
  if (on) info.replaceChildren(
    el('div', { class: 'tor-head', html: icon('tor') }, el('b', {}, isAndroid ? t('torMode') : t('torTabTitle')), el('span', { class: 'tor-st tor-' + TOR.state }, torText())),
    el('div', { class: 'u' }, isAndroid ? t('torModeText') : t('torTabSub')));
}

function focusAddress() {
  // В полном экране панели с адресом нет — печатаем в поиск на стартовой странице.
  setTimeout(() => { const u = $(document.body.classList.contains('fullscreen') ? '#startinput' : '#url'); u.focus(); u.select(); }, 30);
}

async function toggleBookmark() {
  if (!activeTab().url) return;
  const added = await call('toggle_bookmark', {});
  toast(added ? t('added') : t('removed'));
}

async function togglePin() {
  const tab = activeTab();
  if (!tab.url) return;
  if (isPinned(tab.url)) { await call('remove_pin', { url: tab.url }); toast(t('unpinned')); }
  else { await call('add_pin', { input: null, title: null }); toast(t('pinned')); }
}

// ------------------------------------------------------------ обновления
// При каждом запуске смотрим последний выпуск на GitHub; если он новее — предлагаем обновиться.
const UPDATE_REPO = 'thelolsus/ferrum-browser';
let update = null;         // { version, notes, asset, zip }
let appVersion = '';

function newer(a, b) {
  const pa = a.split('.').map(Number), pb = b.split('.').map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] || 0) - (pb[i] || 0);
    if (d) return d > 0;
  }
  return false;
}

// Автообновление: на установленном Windows новая версия скачивается в фоне и ставится молча,
// когда Ferrum закрывают; в панели появляется кнопка «Оновити» — перезапустить сразу.
// Без установки (zip) и на Android APK/zip скачивает сам человек: кнопка открывает окно с описанием.
async function checkUpdate(manual) {
  try {
    if (!appVersion) appVersion = TAURI ? await TAURI.app.getVersion() : '0.0.0';
    const r = await fetch(`https://api.github.com/repos/${UPDATE_REPO}/releases/latest`,
      { headers: { Accept: 'application/vnd.github+json' }, cache: 'no-store' });
    if (!r.ok) throw new Error('HTTP ' + r.status);
    const rel = await r.json();
    const version = String(rel.tag_name || '').replace(/^v/, '');
    const find = (end) => (rel.assets || []).find((a) => a.name.endsWith(end));
    const asset = find(isAndroid ? '.apk' : '-setup.exe');
    if (!version || !asset || !newer(version, appVersion)) {
      if (manual) toast(t('upToDate', appVersion));
      return;
    }
    const zip = find('-portable.zip');
    update = { version, notes: rel.body || '', asset: asset.browser_download_url, zip: zip && zip.browser_download_url, ready: false };
    if (!isAndroid && S.settings.autoUpdate !== false) {
      update.ready = await invoke('download_update', { url: update.asset }).catch((e) => { console.warn('download', e); return false; });
    }
    showUpdateButton();
    if (manual && !update.ready) showPanel('update');
    else if (manual) toast(t('updateReady', update.version));
  } catch (e) {
    console.warn('update check', e);
    if (manual) toast(t('updateFailed'));
  }
}

function showUpdateButton() {
  const b = $('#updatebtn');
  if (!update) { b.hidden = true; return; }
  b.hidden = false;
  b.innerHTML = icon('download');
  b.append(el('span', {}, t('updatePill')));
  b.title = update.ready ? t('updateReady', update.version) : t('updateAvailable', update.version);
}

async function onUpdateButton() {
  if (!update) return;
  if (update.ready) {
    toast(t('updating'));
    await invoke('restart_to_update').catch((e) => toast(t('updateFailed') + ': ' + e));
  } else {
    togglePanel('update');
  }
}

async function installUpdate() {
  if (!update) return;
  if (isAndroid) {
    closePanel();
    toast(t('updateApk'));
    call('new_tab', { input: update.asset });
    return;
  }
  if (update.ready) { onUpdateButton(); return; }
  toast(t('updating'));
  const ok = await invoke('download_update', { url: update.asset }).catch((e) => { toast(t('updateFailed') + ': ' + e); return null; });
  if (ok === true) { update.ready = true; onUpdateButton(); }
  else if (ok === false) {          // запущен из zip — установщик не нужен
    closePanel();
    toast(t('updateZip'));
    call('new_tab', { input: update.zip || `https://github.com/${UPDATE_REPO}/releases/latest` });
  }
}

function updatePanel(box) {
  box.onclick = null;
  const btn = el('button', { class: 'btn accent', onclick: () => { btn.disabled = true; btn.textContent = t('updating'); installUpdate().finally(() => { if (panel === 'update' && !update.ready) renderPanel(); }); } },
    update.ready ? t('restartUpdate') : t('updateNow'));
  const notes = update.notes.trim();
  box.replaceChildren(el('div', { class: 'sheet narrow' },
    el('h2', {}, t('updateTitle', update.version)),
    el('div', { class: 'u', style: 'margin:0 4px 14px' }, `${appVersion} → ${update.version}. ${t('updateText')}`),
    notes ? el('div', { class: 'u', style: 'margin:0 4px 4px;font-weight:600' }, t('whatsNew')) : null,
    notes ? el('div', { class: 'notes' }, notes.replace(/\*\*|`/g, '')) : null,
    el('div', { class: 'actions' }, btn, el('button', { class: 'btn', onclick: closePanel }, t('later')))));
}
// ------------------------------------------------------------ окно без рамки, полный экран
let WIN = { maximized: false, fullscreen: false };

function onWindowState(st) {
  WIN = st || WIN;
  document.body.classList.toggle('maximized', !!WIN.maximized);
  const b = document.querySelector('#winctl [data-a="maximize"]');
  if (b) { b.innerHTML = icon(WIN.maximized ? 'wrestore' : 'wmax'); b.title = t(WIN.maximized ? 'restore' : 'maximize'); }
  if (!WIN.fullscreen && document.body.classList.contains('fullscreen')) {
    document.body.classList.remove('fullscreen');
    requestAnimationFrame(pushViewport);
  }
}

// Сайт развернул видео на весь экран: окно — на весь монитор, вкладки и панель прячем.
// Если до этого уже был F11, после выхода из видео он остаётся.
let pageFs = false, pageFsTab = 0;
function onPageFullscreen(on) {
  if (isAndroid) return;
  const fs = document.body.classList.contains('fullscreen');
  if (on && !fs) { pageFs = true; pageFsTab = S.active; toggleFullscreen(); }
  else if (!on && pageFs) { pageFs = false; if (fs) toggleFullscreen(); }
}

async function toggleFullscreen() {
  if (isAndroid) return;
  const on = !document.body.classList.contains('fullscreen');
  if (!on) pageFs = false;
  if (on) closePanel();
  document.body.classList.toggle('fullscreen', on);
  await call('set_fullscreen', { on });
  requestAnimationFrame(pushViewport);
  if (!on) call('set_overlay', { open: false });
}

// Перетаскивание окна за пустое место полоски вкладок (или панели, когда вкладки сбоку),
// двойной щелчок — развернуть; верхняя кромка — изменить высоту.
function wireWindow() {
  if (isAndroid) return;
  for (const b of document.querySelectorAll('#winctl button')) {
    const a = b.dataset.a;
    b.innerHTML = icon(a === 'minimize' ? 'wmin' : a === 'close' ? 'wclose' : 'wmax');
    b.onclick = () => call('window_ctl', { action: a });
  }
  const dragTargets = new Set([$('#tabstrip'), $('#tabs'), $('#toolbar')]);
  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || WIN.fullscreen) return;
    if (!WIN.maximized && e.clientY <= 4) {
      e.preventDefault();
      call('window_ctl', { action: 'resize_top' });
      return;
    }
    if (!dragTargets.has(e.target)) return;
    if (e.target === $('#toolbar') && !sideTabs()) return;
    e.preventDefault();
    call('window_ctl', { action: e.detail === 2 ? 'maximize' : 'drag' });
  }, true);
  document.addEventListener('mousemove', (e) => {
    document.body.classList.toggle('edge-n', !WIN.maximized && !WIN.fullscreen && e.clientY <= 4);
  });
  call('window_ctl', { action: 'state' });
}

// Соседняя вкладка; свёрнутые группы пропускаем.
function stepTab(by) {
  const seen = S.tabs.filter((x) => x.id === S.active || !(groupOf(x) && groupOf(x).collapsed));
  const next = seen[(seen.findIndex((x) => x.id === S.active) + by + seen.length) % seen.length];
  if (next) activateTab(next.id);
}

// Горячие клавиши — и из интерфейса, и со страницы (ядро присылает событие "shortcut").
function runShortcut(name) {
  switch (name) {
    case 'fullscreen': toggleFullscreen(); break;
    case 'newtab': newTab(); break;
    case 'newtortab': newTorTab(); break;
    case 'pip': togglePip(); break;
    case 'alltabs': togglePanel('alltabs'); break;
    case 'closetab': closeTab(S.active); break;
    case 'address':
      if (document.body.classList.contains('fullscreen')) toggleFullscreen();
      hidePanel(); call('set_overlay', { open: false }); focusAddress(); break;
    case 'bookmark': toggleBookmark(); break;
    case 'history': togglePanel('history'); break;
    case 'bookmarks': togglePanel('bookmarks'); break;
    case 'downloads': togglePanel('downloads'); break;
    case 'nexttab': stepTab(1); break;
    case 'prevtab': stepTab(-1); break;
  }
}

// ------------------------------------------------------------ оформление
// Фоны стартовой страницы: и для самой страницы, и для образцов в настройках.
const BACKGROUNDS = {
  glow: 'radial-gradient(900px 420px at 50% -8%, var(--accent-soft), transparent 70%), radial-gradient(600px 300px at 85% 110%, color-mix(in srgb, var(--accent-2) 8%, transparent), transparent 70%), var(--bg)',
  plain: 'var(--bg)',
  sunset: 'linear-gradient(135deg, #ff7e5f, #feb47b 50%, #ff6a88)',
  ocean: 'linear-gradient(135deg, #1a2a6c, #2b5876 45%, #4e4376)',
  forest: 'linear-gradient(135deg, #0f3d2e, #134e5e 40%, #71b280)',
  night: 'linear-gradient(160deg, #0f2027, #203a43 50%, #2c5364)',
  aurora: 'linear-gradient(140deg, #120c2c, #2a1b5e 35%, #1a7f8e 70%, #6ee7b7)',
};
const ACCENTS = ['#ff7a3d', '#3d8bff', '#22b573', '#9b5cff', '#ff4d8d', '#e5484d', '#14b8a6', '#f5b400'];
let BGIMG = '';
// Фон «как на рабочем столе»: метка нынешних обоев Windows (пусто — картинки нет).
let DESK = '';
const deskUrl = () => `http://wall.localhost/desktop?v=${DESK}`;
async function checkDesk() {
  if (isAndroid) return;
  const v = (await invoke('desktop_wallpaper').catch(() => null)) || '';
  if (v === DESK) return;
  DESK = v;
  if (S.settings && S.settings.background === 'desktop') applyLook(true);
}
let lookKey = '';

const sideTabs = () => !isAndroid && (document.body.classList.contains('tabs-left') || document.body.classList.contains('tabs-right'));

function hexToRgb(hex) {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function mixHex(hex, to, k) {
  const a = hexToRgb(hex), b = hexToRgb(to);
  return '#' + a.map((v, i) => Math.round(v + (b[i] - v) * k).toString(16).padStart(2, '0')).join('');
}

function applyLook(force) {
  const s = S.settings || {};
  const key = JSON.stringify([s.theme, s.accent, s.background, s.tabsPosition, s.showLogo, s.sideWidth, s.sideCompact, BGIMG.length, DESK, s.wallpaperVer, s.gifts]);
  if (key === lookKey && !force) return;
  lookKey = key;
  const root = document.documentElement;
  const dark = s.theme === 'dark' || (s.theme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches);
  root.classList.toggle('dark', dark);
  root.classList.toggle('light', !dark);
  if (s.accent && /^#[0-9a-f]{6}$/i.test(s.accent)) {
    const [r, g, b] = hexToRgb(s.accent);
    root.style.setProperty('--accent', s.accent);
    root.style.setProperty('--accent-2', mixHex(s.accent, '#ffffff', 0.35));
    root.style.setProperty('--accent-soft', `rgba(${r}, ${g}, ${b}, .15)`);
  } else {
    for (const p of ['--accent', '--accent-2', '--accent-soft']) root.style.removeProperty(p);
  }
  const live = liveOn();
  const bg = BACKGROUNDS[s.background] || (s.background === 'image' && BGIMG) || (s.background === 'desktop' && DESK) ? s.background : 'glow';
  const start = $('#start');
  const pic = bg === 'image' ? BGIMG : bg === 'desktop' ? deskUrl() : '';
  start.style.background = pic ? `#000 url("${pic}") center / cover no-repeat` : BACKGROUNDS[bg];
  start.classList.toggle('colored', live || !['glow', 'plain'].includes(bg));
  if (!isAndroid) {
    document.body.classList.toggle('tabs-left', s.tabsPosition === 'left');
    document.body.classList.toggle('tabs-right', s.tabsPosition === 'right');
    $('#brandlogo').hidden = s.showLogo === false;
    root.style.setProperty('--side-w', Math.min(480, Math.max(160, s.sideWidth || 240)) + 'px');
    document.body.classList.toggle('side-compact', !!s.sideCompact);
  }
  requestAnimationFrame(pushViewport);
}

// Выбор картинки с диска: уменьшаем до maxW и отдаём data:-адресом (хранит его ядро).
function pickImage(maxW, done) {
  const input = el('input', { type: 'file', accept: 'image/*' });
  input.onchange = () => {
    const file = input.files && input.files[0];
    if (!file) return;
    const img = new Image();
    img.onload = async () => {
      const k = Math.min(1, maxW / img.naturalWidth);
      const c = document.createElement('canvas');
      c.width = Math.round(img.naturalWidth * k);
      c.height = Math.round(img.naturalHeight * k);
      c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
      const data = c.toDataURL('image/jpeg', 0.86);
      URL.revokeObjectURL(img.src);
      done(data);
    };
    img.onerror = () => toast(t('bgImageErr'));
    img.src = URL.createObjectURL(file);
  };
  input.click();
}
const pickBackgroundImage = (done) => pickImage(2560, async (data) => {
  await call('set_background', { data });
  BGIMG = data;
  done();
});

// ------------------------------------------------------------ загрузки
let DL = [];
let dlCount = 0;

function fmtSize(n) {
  const u = t('units');
  if (!(n >= 0)) return '?';
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return (i ? n.toFixed(n < 10 ? 1 : 0) : n) + ' ' + u[i];
}
function fmtTime(s) {
  if (!isFinite(s) || s <= 0) return '';
  if (s < 60) return Math.ceil(s) + ' ' + t('sec');
  if (s < 3600) return Math.ceil(s / 60) + ' ' + t('min');
  return (s / 3600).toFixed(1) + ' ' + t('hour');
}
const dlActive = (d) => d.state === 'progress' || d.state === 'paused';
const dlPct = (d) => (d.total > 0 ? Math.min(100, Math.floor((d.received * 100) / d.total)) : d.state === 'done' ? 100 : 0);

function onDownloads(list) {
  DL = list || [];
  const b = $('#dlbtn');
  b.hidden = DL.length === 0;
  const act = DL.filter(dlActive);
  b.classList.toggle('active', act.length > 0);
  const total = act.reduce((a, d) => a + Math.max(0, d.total), 0);
  const got = act.reduce((a, d) => a + d.received, 0);
  b.style.setProperty('--p', total > 0 ? Math.floor((got * 100) / total) : 8);
  if (DL.length > dlCount && dlCount >= 0) { b.classList.remove('flash'); void b.offsetWidth; b.classList.add('flash'); }
  dlCount = DL.length;
  if (panel === 'downloads') renderDownloadList();
}

function dlRow(d) {
  const pct = dlPct(d);
  const ext = (d.name.match(/\.([a-z0-9]{1,5})$/i) || [, 'file'])[1];
  let meta;
  if (d.state === 'progress') {
    const left = d.speed > 0 && d.total > 0 ? fmtTime((d.total - d.received) / d.speed) : '';
    meta = [d.total > 0 ? pct + '%' : null, d.speed > 0 ? fmtSize(d.speed) + t('perSec') : null,
      fmtSize(d.received) + ' / ' + (d.total > 0 ? fmtSize(d.total) : '?'), left ? t('timeLeft', left) : null].filter(Boolean).join(' · ');
  } else if (d.state === 'paused') {
    meta = t('dlPaused') + ' · ' + (d.total > 0 ? pct + '% · ' : '') + fmtSize(d.received) + ' / ' + (d.total > 0 ? fmtSize(d.total) : '?');
  } else if (d.state === 'done') {
    meta = [fmtSize(d.total > 0 ? d.total : d.received), hostOf(d.url),
      new Date((d.finished || d.started) * 1000).toLocaleString(LOCALES[LANG], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })].filter(Boolean).join(' · ');
  } else {
    meta = (d.state === 'canceled' ? t('dlCanceled') : t('dlFailed')) + (hostOf(d.url) ? ' · ' + hostOf(d.url) : '');
  }
  const act = (ic, title, action) => el('button', { class: 'icon small', title, html: icon(ic),
    onclick: (e) => { e.stopPropagation(); call('download_action', { id: d.id, action }); } });
  const btns = [];
  if (d.state === 'progress' && !isAndroid) btns.push(act('pause', t('pause'), 'pause'));
  if (d.state === 'paused') btns.push(act('play', t('resume'), 'resume'));
  if (dlActive(d)) btns.push(act('x', t('cancel'), 'cancel'));
  if (d.state === 'done') { btns.push(act('external', t('open'), 'open')); btns.push(act('folder', t('showFolder'), 'show')); }
  if (d.state === 'failed' || d.state === 'canceled') {
    btns.push(el('button', { class: 'icon small', title: t('retry'), html: icon('reload'), onclick: (e) => { e.stopPropagation(); if (d.tor) { hidePanel(); call('new_tor_tab', { input: d.url }); } else newTab(d.url); } }));
  }
  if (!dlActive(d)) btns.push(act('trash', t('remove'), 'remove'));
  return el('div', { class: 'dl ' + d.state, title: d.path || d.url,
    ondblclick: () => { if (d.state === 'done') call('download_action', { id: d.id, action: 'open' }); } },
    el('span', { class: 'ext' }, ext.slice(0, 4)),
    el('div', { class: 'dlmain' },
      el('div', { class: 't' }, d.name),
      dlActive(d) ? el('div', { class: 'bar' + (d.total > 0 ? '' : ' unknown') }, el('i', { style: `width:${d.total > 0 ? pct : 30}%` })) : null,
      el('div', { class: 'u' }, meta)),
    el('div', { class: 'dlbtns' }, btns));
}

function renderDownloadList() {
  const box = $('#dllist');
  if (!box) return;
  const q = ($('#dlsearch').value || '').trim().toLowerCase();
  const items = DL.slice().reverse().filter((d) => !q || d.name.toLowerCase().includes(q));
  box.replaceChildren(...(items.length ? items.map(dlRow) : [el('div', { class: 'empty' }, t('dlEmpty'))]));
}

function downloadsPanel(box) {
  box.onclick = null;
  const input = el('input', { id: 'dlsearch', class: 'search', placeholder: t('dlSearch'), type: 'text' });
  input.addEventListener('input', renderDownloadList);
  const clear = el('button', { class: 'btn', onclick: () => call('clear_downloads') }, t('clearList'));
  box.replaceChildren(el('div', { class: 'sheet' },
    el('h2', {}, el('span', { class: 'grow' }, t('downloads')), clear),
    input, el('div', { id: 'dllist', class: 'list' })));
  renderDownloadList();
  if (!isAndroid) input.focus();
}

// ------------------------------------------------------------ щит у адресной строки
function switchRow(s, save, key, title, sub, note) {
  const inp = el('input', { type: 'checkbox', checked: !!s[key] });
  inp.addEventListener('change', () => { s[key] = inp.checked; save(); if (note) toast(typeof note === 'string' ? t(note) : t('filtersNote')); });
  return el('label', { class: 'setting' },
    el('span', { class: 'txt' }, el('div', {}, title), sub ? el('div', { class: 'u' }, sub) : null),
    el('span', { class: 'switch' }, inp, el('span')));
}

function shieldPanel(box) {
  const s = { ...S.settings };
  const save = () => call('set_settings', { settings: s });
  const pop = el('div', { class: 'menu-list shield-pop' },
    el('div', { class: 'pop-head', html: icon('shield') },
      el('div', {}, el('b', {}, t('shieldTitle')), el('div', { class: 'u' }, t('shieldSub'))), hiddenGift(1)),
    switchRow(s, save, 'blockAds', t('blockAds'), t('blockAdsSub')),
    switchRow(s, save, 'blockCookieBanners', t('blockBanners'), t('blockBannersSub')),
    switchRow(s, save, 'blockThirdPartyCookies', t('block3p'), t('block3pSub')),
    el('hr'),
    el('button', { class: 'row', html: icon('settings'), onclick: () => showPanel('settings') }, el('span', { class: 'txt' }, t('allSettings'))));
  box.replaceChildren(pop);
  box.onclick = (e) => { if (e.target === box) closePanel(); };
  const b = $('#shieldbtn').getBoundingClientRect();
  const p = box.getBoundingClientRect();
  pop.style.right = Math.max(8, Math.round(p.right - b.right - 6)) + 'px';
}

// ------------------------------------------------------------ панели
function showPanel(name) {
  const was = panel;
  closeApps();
  panel = name;
  $('#panel').hidden = false;
  renderPanel();
  if (!was) call('set_overlay', { open: true, hasFocus: document.hasFocus() });
}
// Только прячет панель в интерфейсе (ядро само снимет оверлей при навигации).
function hidePanel() {
  if (!panel) return;
  panel = null;
  panelShown = '';
  extReady = null;
  suggestSel = -1;
  $('#panel').hidden = true;
  $('#panel').replaceChildren();
}
function closePanel() {
  if (!panel) return;
  hidePanel();
  call('set_overlay', { open: false });
}
const togglePanel = (name) => (panel === name ? closePanel() : showPanel(name));

// Что влияет на содержимое панели: пока это не изменилось, панель не перерисовываем, иначе
// любая загрузка страницы закрывала бы открытый список и сбивала ползунок в настройках.
let panelShown = '', panelKey = '';
function panelState() {
  if (['settings', 'shield', 'reward'].includes(panel)) return JSON.stringify([panel, S.settings]);
  return JSON.stringify([panel, S.settings, S.bookmarks, S.pins, S.active, S.torMode,
    S.tabs.map((x) => [x.id, x.url, x.title, x.pinned, x.muted, x.color, x.group]), S.groups, S.profile, update && [update.version, update.ready]]);
}
function renderPanel() {
  const box = $('#panel');
  box.className = (panel || '') + (panelShown === panel ? ' still' : '');
  panelShown = panel;
  panelKey = panelState();
  const fn = {
    menu: menuPanel, tabs: tabsPanel, history: historyPanel, bookmarks: bookmarksPanel,
    settings: settingsPanel, suggest: suggestPanel, addpin: addPinPanel, update: updatePanel,
    downloads: downloadsPanel, shield: shieldPanel, tabmenu: tabMenuPanel, reward: rewardPanel,
    alltabs: allTabsPanel, groupmenu: groupMenuPanel, profile: profilePanel, profedit: profEditPanel,
    import: importPanel, ext: extPanel, extadd: extAddPanel, extmenu: extMenuPanel,
  }[panel];
  if (fn) fn(box);
}

function menuPanel(box) {
  const tab = activeTab();
  const kb = (k) => (isAndroid ? '' : k);
  const item = (ic, text, fn, kbd) =>
    el('button', { class: 'row', onclick: fn, html: icon(ic) }, el('span', { class: 'txt' }, text), kbd ? el('span', { class: 'kbd' }, kbd) : null);
  const list = el('div', { class: 'menu-list' },
    isAndroid ? el('button', { class: 'row prof-row', onclick: () => showPanel('profile') }, profAvatar(curProfile(), ACC), el('span', { class: 'txt' }, profLabel(curProfile(), ACC)), el('span', { class: 'fold', html: icon('forward') })) : null,
    isAndroid ? el('hr') : null,
    item('plus', t('newTab'), () => newTab(), kb('Ctrl+T')),
    isAndroid
      ? el('button', { class: 'row tor-row' + (S.torMode ? ' on' : ''), onclick: toggleTorMode, html: icon('tor') },
          el('span', { class: 'txt' }, t('torMode')), el('span', { class: 'switch' }, el('input', { type: 'checkbox', checked: !!S.torMode, tabindex: -1 }), el('span')))
      : item('tor', t('newTorTab'), newTorTab, 'Ctrl+Shift+N'),
    isAndroid ? item('forward', t('forwardItem'), () => { closePanel(); call('go_forward'); }) : null,
    isAndroid ? item('reload', t('reloadItem'), () => { closePanel(); call('reload'); }) : null,
    tab.url ? item('star', isBookmarked(tab.url) ? t('removeBookmark') : t('addBookmark'), () => { closePanel(); toggleBookmark(); }, kb('Ctrl+D')) : null,
    tab.url ? item('pin', isPinned(tab.url) ? t('unpinPage') : t('pinPage'), () => { closePanel(); togglePin(); }) : null,
    el('hr'),
    isAndroid ? null : item('tabs', t('allTabs'), () => showPanel('alltabs'), 'Ctrl+Shift+A'),
    item('bookmarks', t('bookmarks'), () => showPanel('bookmarks'), kb('Ctrl+B')),
    item('history', t('history'), () => showPanel('history'), kb('Ctrl+H')),
    item('download', t('downloads'), () => showPanel('downloads'), kb('Ctrl+J')),
    isAndroid ? null : item('puzzle', t('extTitle'), () => showPanel('ext')),
    item('settings', t('settings'), () => showPanel('settings')),
    isAndroid ? null : item('expand', t('fullscreen'), () => { closePanel(); toggleFullscreen(); }, 'F11'),
    isAndroid || !tab.url ? null : item('pip', t('pip'), togglePip, 'Alt+P'),
    update ? item('download', update.ready ? t('restartUpdate') : t('updateAvailable', update.version), () => { closePanel(); onUpdateButton(); }) : null,
    el('hr'),
    item('close', t('closeTab'), () => { closePanel(); closeTab(S.active); }, kb('Ctrl+W')),
    isAndroid ? null : item('exit', t('exit'), () => call('exit_app')),
  );
  box.replaceChildren(list);
  box.onclick = (e) => { if (e.target === box) closePanel(); };
}

// Меню вкладки (правый щелчок): звук, закрепление, цвет обводки, закрыть.
const TAB_COLORS = ['#ff7a3d', '#f5b400', '#22b573', '#14b8a6', '#3d8bff', '#9b5cff', '#ff4d8d', '#e5484d'];
let tabMenu = null; // { id, x, y }
function openTabMenu(id, x, y) {
  tabMenu = { id, x, y };
  showPanel('tabmenu');
}
function tabMenuPanel(box) {
  const tab = S.tabs.find((x) => x.id === (tabMenu && tabMenu.id));
  if (!tab) { closePanel(); return; }
  const item = (ic, text, fn) => el('button', { class: 'row', onclick: fn, html: icon(ic) }, el('span', { class: 'txt' }, text));
  const setColor = (c) => { call('set_tab_color', { id: tab.id, color: c }); };
  const colors = el('div', { class: 'swatches tabcolors' },
    el('button', { class: 'swatch none' + (!tab.color ? ' on' : ''), title: '—', onclick: () => setColor('') }),
    TAB_COLORS.map((c) => el('button', { class: 'swatch' + (tab.color === c ? ' on' : ''), style: 'background:' + c, title: c, onclick: () => setColor(c) })));
  const custom = el('input', { type: 'color', class: 'swatch custom', title: t('customColor'), value: tab.color || TAB_COLORS[0] });
  custom.addEventListener('change', () => setColor(custom.value));
  colors.append(custom);
  const pop = el('div', { class: 'menu-list tab-pop' },
    tab.url ? item('reload', t('reloadTab'), () => { closePanel(); if (tab.id !== S.active) activateTab(tab.id); else call('reload'); }) : null,
    isAndroid ? null : item(tab.muted ? 'volume' : 'muted', tab.muted ? t('unmute') : t('mute'), () => { closePanel(); call('mute_tab', { id: tab.id, muted: !tab.muted }); }),
    isAndroid || !tab.url ? null : item('pip', t('pip'), async () => {
      closePanel();
      if (tab.id !== S.active) await call('activate_tab', { id: tab.id });
      togglePip();
    }),
    item('pin', tab.pinned ? t('unpinTab') : t('pinTab'), () => { closePanel(); call('pin_tab', { id: tab.id, on: !tab.pinned }); }),
    groupRows(tab, item),
    el('hr'),
    el('div', { class: 'pop-label' }, t('tabColor')),
    colors,
    el('hr'),
    tab.pinned ? null : item('close', t('closeTab'), () => { closePanel(); closeTab(tab.id); }));
  box.replaceChildren(pop);
  box.onclick = (e) => { if (e.target === box) closePanel(); };
  popAt(box, pop, tabMenu.x, tabMenu.y);
}

function tabsPanel(box) {
  box.onclick = null;
  const grid = el('div', { class: 'grid' });
  let inGroup = 0;
  for (const tab of S.tabs) {
    const g = groupOf(tab);
    if (g && g.id !== inGroup) grid.append(el('div', { class: 'groupline', style: groupStyle(g),
      onclick: () => call('collapse_group', { id: g.id, on: !g.collapsed }),
      oncontextmenu: (e) => { e.preventDefault(); openGroupMenu(g.id, e.clientX, e.clientY); } },
      el('span', { class: 'gdot' }), el('b', {}, groupTitle(g)), el('span', { class: 'u' }, t('groupCount', S.tabs.filter((x) => x.group === g.id).length)),
      el('span', { class: 'grow' }), el('button', { class: 'icon', html: icon('pencil'), onclick: (e) => { e.stopPropagation(); openGroupMenu(g.id, e.clientX, e.clientY); } }),
      el('span', { class: 'fold', html: icon(g.collapsed ? 'down' : 'up') })));
    else if (!g && inGroup) grid.append(el('div', { class: 'groupend' }));
    inGroup = g ? g.id : 0;
    if (g && g.collapsed) continue;
    grid.append(el('div', { class: 'card' + (tab.id === S.active ? ' active' : '') + (tab.pinned ? ' pinned' : '') + (g ? ' in' : ''),
        style: (tab.color ? '--tc:' + tab.color + ';' : '') + (g ? groupStyle(g) : '') || null,
        onclick: () => activateTab(tab.id),
        oncontextmenu: (e) => { e.preventDefault(); openTabMenu(tab.id, e.clientX, e.clientY); } },
      el('div', { style: 'display:flex;gap:8px;align-items:center' }, favicon(tab.url, tab.title),
        tab.pinned ? el('span', { class: 'pinmark', html: icon('pin') }) : null),
      el('div', { class: 't' }, tab.title || (tab.url ? hostOf(tab.url) : t('newTab'))),
      el('div', { class: 'u' }, tab.url ? hostOf(tab.url) : t('startPage')),
      tab.pinned ? null : el('button', { class: 'icon x', html: icon('x'), onclick: (e) => { e.stopPropagation(); closeTab(tab.id); } })));
  }
  box.replaceChildren(el('div', { class: 'sheet' },
    el('h2', {}, el('span', { class: 'grow' }, t('tabsTitle', S.tabs.length)),
      el('button', { class: 'btn accent', onclick: () => newTab() }, t('newShort'))),
    grid));
}

function groupByDay(items) {
  const fmt = new Intl.DateTimeFormat(LOCALES[LANG], { day: 'numeric', month: 'long', year: 'numeric' });
  const today = fmt.format(new Date());
  const yest = fmt.format(new Date(Date.now() - 864e5));
  const out = [];
  let last = null;
  for (const h of items) {
    const d = fmt.format(new Date(h.time * 1000));
    if (d !== last) {
      out.push({ day: d === today ? t('today') : d === yest ? t('yesterday') : d });
      last = d;
    }
    out.push(h);
  }
  return out;
}

function historyPanel(box) {
  box.onclick = null;
  const list = el('div', { class: 'list' });
  const input = el('input', { class: 'search', placeholder: t('historySearch'), type: 'text' });
  const load = async () => {
    const items = (await call('get_history', { query: input.value, limit: 400 })) || [];
    if (panel !== 'history') return;
    if (!items.length) { list.replaceChildren(el('div', { class: 'empty' }, t('historyEmpty'))); return; }
    list.replaceChildren(...groupByDay(items).map((h) => h.day
      ? el('div', { class: 'day' }, h.day)
      : el('button', { class: 'row', onclick: () => go(h.url) },
          favicon(h.url, h.title),
          el('span', { class: 'txt' }, el('span', { class: 't' }, h.title || h.url), el('span', { class: 'u' }, prettyUrl(h.url))),
          el('span', { class: 'time' }, new Date(h.time * 1000).toLocaleTimeString(LOCALES[LANG], { hour: '2-digit', minute: '2-digit' })))));
  };
  input.addEventListener('input', load);
  const clear = armed(el('button', { class: 'btn danger' }, t('clear')), t('sure'), async () => {
    await call('clear_history');
    toast(t('historyCleared'));
    load();
  });
  box.replaceChildren(el('div', { class: 'sheet' }, el('h2', {}, el('span', { class: 'grow' }, t('history')), clear), input, list));
  load();
  if (!isAndroid) input.focus();
}

function bookmarksPanel(box) {
  box.onclick = null;
  const rows = S.bookmarks.slice().reverse().map((b) =>
    el('div', { class: 'row', onclick: () => go(b.url) },
      favicon(b.url, b.title),
      el('span', { class: 'txt' }, el('span', { class: 't' }, b.title), el('span', { class: 'u' }, prettyUrl(b.url))),
      el('button', { class: 'icon', title: t('delete'), html: icon('trash'), onclick: (e) => { e.stopPropagation(); call('remove_bookmark', { url: b.url }); } })));
  box.replaceChildren(el('div', { class: 'sheet' },
    el('h2', {}, t('bookmarks')),
    rows.length ? el('div', { class: 'list' }, rows) : el('div', { class: 'empty' }, t('bookmarksEmpty'))));
}

function addPinPanel(box) {
  box.onclick = null;
  const name = el('input', { class: 'search', type: 'text', placeholder: t('siteName'), spellcheck: 'false' });
  const addr = el('input', { class: 'search', type: 'text', placeholder: t('siteAddress'), spellcheck: 'false', autocapitalize: 'off', inputmode: 'url' });
  const save = async () => {
    if (!addr.value.trim()) { addr.focus(); return; }
    await call('add_pin', { input: addr.value.trim(), title: name.value.trim() || null });
    closePanel();
    toast(t('pinned'));
  };
  const form = el('form', { autocomplete: 'off', onsubmit: (e) => { e.preventDefault(); save(); } },
    addr, name,
    el('div', { class: 'actions' },
      el('button', { class: 'btn accent', type: 'submit' }, t('save')),
      el('button', { class: 'btn', type: 'button', onclick: closePanel }, t('cancel'))));
  const chips = PIN_SUGGESTIONS.filter((s) => !isPinned(s.url)).map((s) =>
    el('button', { class: 'chip', type: 'button', onclick: async () => { await call('add_pin', { input: s.url, title: s.title }); toast(t('pinned')); renderPanel(); } },
      favicon(s.url, s.title), s.title));
  box.replaceChildren(el('div', { class: 'sheet narrow' },
    el('h2', {}, t('addSiteTitle')),
    form,
    chips.length ? el('div', { class: 'u', style: 'margin:18px 4px 8px' }, t('suggestions')) : null,
    chips.length ? el('div', { class: 'chips' }, chips) : null));
  setTimeout(() => addr.focus(), 30);
}

// Боковая панель вкладок: ползунок ширины и «только значки».
function sideRows(s, relook) {
  const range = el('input', { type: 'range', class: 'range', min: 160, max: 480, step: 10, value: s.sideWidth || 240, disabled: !!s.sideCompact });
  const val = el('span', { class: 'u rangeval' }, (s.sideWidth || 240) + ' px');
  range.addEventListener('input', () => {
    val.textContent = range.value + ' px';
    document.documentElement.style.setProperty('--side-w', range.value + 'px');
  });
  range.addEventListener('change', () => { s.sideWidth = +range.value; relook(); });
  const inp = el('input', { type: 'checkbox', checked: !!s.sideCompact });
  inp.addEventListener('change', () => { s.sideCompact = inp.checked; relook(); renderPanel(); });
  return [
    el('div', { class: 'setting' }, el('span', { class: 'txt' }, t('sideWidth')), el('span', { class: 'rangebox' }, range, val)),
    el('label', { class: 'setting' },
      el('span', { class: 'txt' }, el('div', {}, t('sideCompact')), el('div', { class: 'u' }, t('sideCompactSub'))),
      el('span', { class: 'switch' }, inp, el('span'))),
  ];
}

function settingsPanel(box) {
  box.onclick = null;
  const s = { ...S.settings };
  const save = () => call('set_settings', { settings: s });
  const langs = [['auto', t('langAuto')], ['uk', 'Українська'], ['en', 'English'], ['ru', 'Русский']];
  const select = el('select', { class: 'select' }, langs.map(([v, n]) => el('option', { value: v, selected: (s.language || 'auto') === v }, n)));
  select.addEventListener('change', () => { s.language = select.value; save(); });
  const sw = (key, title, sub, note) => {
    const inp = el('input', { type: 'checkbox', checked: s[key] !== false && !!s[key] });
    inp.addEventListener('change', () => { s[key] = inp.checked; save(); if (note) toast(typeof note === 'string' ? t(note) : t('filtersNote')); });
    return el('label', { class: 'setting' },
      el('span', { class: 'txt' }, el('div', {}, title), sub ? el('div', { class: 'u' }, sub) : null),
      el('span', { class: 'switch' }, inp, el('span')));
  };
  const group = (ic, title, ...rows) => el('section', { class: 'group' },
    el('div', { class: 'gtitle', html: icon(ic) }, el('span', {}, title)),
    el('div', { class: 'gcard' }, rows));
  const wipe = armed(el('button', { class: 'btn danger' }, t('clear')), t('sureShort'), async () => {
    await call('clear_data');
    toast(t('dataCleared'));
  });
  const desk = (x) => (isAndroid ? null : x);
  const relook = () => { S.settings = { ...S.settings, ...s }; applyLook(true); save(); };
  const selectRow = (title, key, opts) => {
    const sel = el('select', { class: 'select' }, opts.map(([v, n]) => el('option', { value: v, selected: (s[key] || opts[0][0]) === v }, n)));
    sel.addEventListener('change', () => { s[key] = sel.value; relook(); });
    return el('div', { class: 'setting' }, el('span', { class: 'txt' }, title), sel);
  };
  const swatches = el('div', { class: 'swatches' },
    ACCENTS.map((c, i) => el('button', {
      class: 'swatch' + (((s.accent || ACCENTS[0]).toLowerCase() === c) ? ' on' : ''), style: 'background:' + c, title: c,
      onclick: () => { s.accent = i === 0 ? '' : c; relook(); renderPanel(); },
    })));
  const custom = el('input', { type: 'color', class: 'swatch custom', title: t('customColor'), value: s.accent || ACCENTS[0] });
  custom.addEventListener('change', () => { s.accent = custom.value; relook(); renderPanel(); });
  swatches.append(custom);
  const bgNames = { glow: 'bgGlow', plain: 'bgPlain', sunset: 'bgSunset', ocean: 'bgOcean', forest: 'bgForest', night: 'bgNight', aurora: 'bgAurora' };
  const curBg = s.background || 'glow';
  const bgs = el('div', { class: 'bgs' },
    Object.keys(BACKGROUNDS).map((k) => el('button', { class: 'bgthumb' + (curBg === k ? ' on' : ''), onclick: () => { s.background = k; relook(); renderPanel(); } },
      el('span', { class: 'prev', style: 'background:' + BACKGROUNDS[k] }), el('span', {}, t(bgNames[k])))),
    el('button', { class: 'bgthumb' + (curBg === 'image' ? ' on' : ''), onclick: () => pickBackgroundImage(() => { s.background = 'image'; relook(); renderPanel(); }) },
      el('span', { class: 'prev img', style: BGIMG ? 'background:#000 url("' + BGIMG + '") center / cover' : '', html: BGIMG ? '' : icon('plus') }), el('span', {}, t('bgImage'))),
    isAndroid ? null : el('button', { class: 'bgthumb' + (curBg === 'desktop' ? ' on' : ''), onclick: async () => {
      await checkDesk();
      if (!DESK) { toast(t('bgDesktopNone')); return; }
      s.background = 'desktop';
      relook();
      renderPanel();
    } },
    el('span', { class: 'prev img', style: DESK ? `background:#000 url("${deskUrl()}") center / cover` : '', html: DESK ? '' : icon('image') }), el('span', {}, t('bgDesktop'))),
    liveThumb(curBg, () => { s.background = 'live'; relook(); renderPanel(); }));
  const seg = el('div', { class: 'seg' },
    [['left', 'tabsLeft'], ['top', 'tabsTop'], ['right', 'tabsRight']].map(([v, n]) =>
      el('button', { class: (s.tabsPosition || 'top') === v ? 'on' : '', onclick: () => { s.tabsPosition = v; relook(); renderPanel(); } }, t(n))));
  box.replaceChildren(el('div', { class: 'sheet settings' },
    el('h2', {}, t('settings')),
    group('globe', t('secGeneral'),
      el('div', { class: 'setting' }, el('span', { class: 'txt' }, t('language')), select),
      desk(sw('pipButton', t('pipButton'), t('pipButtonSub'), true)),
      sw('searchSuggestions', t('searchSuggest'), t('searchSuggestSub')),
      desk(sw('autoUpdate', t('autoUpdate'), t('autoUpdateSub')))),
    group('palette', t('secLook'),
      selectRow(t('theme'), 'theme', [['auto', t('themeAuto')], ['dark', t('themeDark')], ['light', t('themeLight')]]),
      el('div', { class: 'setting col' }, el('span', { class: 'txt' }, t('accentColor')), swatches),
      el('div', { class: 'setting col' }, el('span', { class: 'txt' }, t('startBg')), bgs),
      desk(el('div', { class: 'setting' }, el('span', { class: 'txt' }, t('tabsPos')), seg)),
      desk((s.tabsPosition === 'left' || s.tabsPosition === 'right') ? sideRows(s, relook) : null),
      sw('showApps', t('showApps'), t('showAppsSub')),
      sw('showAccount', t('showAccount'), t('showAccountSub')),
      desk(sw('showLogo', t('showLogo'), t('showLogoSub')))),
    xmasSettings(sw, group),
    group('shield', t('secProtection'),
      sw('blockAds', t('blockAds'), t('blockAdsSub'), true),
      sw('blockCookieBanners', t('blockBanners'), t('blockBannersSub'), true),
      sw('blockThirdPartyCookies', t('block3p'), t('block3pSub'), true)),
    isAndroid ? null : group('zap', t('secPerformance'),
      sw('memorySaver', t('memorySaver'), t('memorySaverSub')),
      sw('fewProcesses', t('fewProcesses'), t('fewProcessesSub'), 'restartNote')),
    group('tabs', t('secData'),
      el('div', { class: 'setting' },
        el('span', { class: 'txt' }, el('div', {}, t('importTitle')), el('div', { class: 'u' }, isAndroid ? t('importFileSub') : t('importSub'))),
        el('button', { class: 'btn', onclick: () => showPanel('import') }, t('importOpen'))),
      sw('restoreTabs', t('restoreTabs'), t('restoreTabsSub')),
      sw('saveHistory', t('saveHistory'), t('saveHistorySub')),
      el('div', { class: 'setting' },
        el('span', { class: 'txt' }, el('div', {}, t('siteData')), el('div', { class: 'u' }, t('siteDataSub'))),
        wipe)),
    group('info', t('secAbout'),
      el('div', { class: 'setting about' },
        el('span', { class: 'mark small' }),
        el('span', { class: 'txt' },
          el('div', {}, el('b', {}, 'Ferrum ' + appVersion)),
          el('div', { class: 'u' }, t('about', isAndroid ? 'Android System WebView (Chromium)' : 'Microsoft Edge WebView2 (Chromium)'))),
        el('button', { class: 'btn', onclick: () => checkUpdate(true) }, t('checkUpdates')))),
    hiddenGift(2)));
}
// Подсказки Google: кэш по тексту запроса, чтобы Backspace не дёргал сеть заново.
// Пока ответ в пути, показываем прошлые варианты, которые ещё подходят: список не прыгает.
const googleCache = new Map();
const googlePending = new Set();
let googleLast = [];
function googleSuggest(q) {
  // В Tor подсказки не запрашиваем: запрос к Google ушёл бы мимо Tor, с настоящего IP.
  if (!q || S.settings.searchSuggestions === false || looksLikeUrl(q) || torActive()) return [];
  const ql = q.toLowerCase();
  const key = LANG + '\n' + ql;
  if (googleCache.has(key)) return (googleLast = googleCache.get(key));
  if (!googlePending.has(key)) {
    googlePending.add(key);
    const ask = () => invoke('search_suggest', { query: q, lang: LANG });
    // Не ответил — пробуем ещё раз; неудачу не запоминаем.
    ask().catch(() => new Promise((r) => setTimeout(r, 400)).then(ask)).catch(() => null).then((list) => {
      googlePending.delete(key);
      if (!list) return;
      googleCache.set(key, list);
      if (googleCache.size > 300) googleCache.delete(googleCache.keys().next().value);
      if (panel === 'suggest' && $('#url').value.trim() === q) renderPanel();
    });
  }
  return googleLast.filter((s) => s.toLowerCase().startsWith(ql));
}
// «youtube.com», «localhost:3000», «https://…» — это адрес, а не поисковый запрос.
const looksLikeUrl = (q) => /^[a-z][\w+.-]*:\/\//i.test(q) || (!/\s/.test(q) && /^[^.\s]+(\.[^.\s]+)+(\/.*)?$|^localhost(:\d+)?/i.test(q));

// Как в Chrome: набранное — обычным, дописанное Google — жирным.
function suggestTitle(s, ql) {
  if (!ql || !s.toLowerCase().startsWith(ql)) return el('span', { class: 't' }, s);
  return el('span', { class: 't sg' }, s.slice(0, ql.length), el('b', {}, s.slice(ql.length)));
}

async function suggestPanel(box) {
  box.onclick = null;
  const q = $('#url').value.trim();
  const ql = q.toLowerCase();
  const local = [];
  for (const b of S.bookmarks) {
    if (!q || b.url.toLowerCase().includes(ql) || b.title.toLowerCase().includes(ql)) local.push({ kind: 'bookmark', ...b });
  }
  const hist = (await invoke('get_history', { query: q, limit: 12 }).catch(() => [])) || [];
  if (panel !== 'suggest' || $('#url').value.trim() !== q) return;
  for (const h of hist) if (!local.some((i) => i.url === h.url)) local.push({ kind: 'history', ...h });
  // Порядок как в Chrome: «искать …», пара совпадений из закладок/истории,
  // варианты Google, потом остальная история.
  const google = googleSuggest(q)
    .filter((s) => s.toLowerCase() !== ql)
    .slice(0, 6)
    .map((s) => ({ kind: 'suggest', url: s, title: s }));
  const items = [];
  if (q) items.push({ kind: 'search', url: looksLikeUrl(q) ? 'https://www.google.com/search?q=' + encodeURIComponent(q) : q, title: t('search', q) });
  items.push(...local.slice(0, 3), ...google, ...local.slice(3));
  const shown = items.slice(0, 14);
  box._items = shown;
  // Варианты Google приходят позже и сдвигают список: выбранная строка остаётся выбранной.
  if (suggestSel >= 0 && suggestPick) {
    const at = shown.findIndex((it) => it.kind + it.url === suggestPick);
    if (at >= 0) suggestSel = at;
  }
  if (suggestSel >= shown.length) suggestSel = shown.length - 1;
  const rows = shown.map((it, i) => el('button', {
    class: 'row' + (i === suggestSel ? ' sel' : ''),
    onpointerdown: (e) => e.preventDefault(),
    onclick: () => go(it.url),
    html: it.kind === 'search' || it.kind === 'suggest' ? icon('search') : it.kind === 'bookmark' ? icon('star') : '',
  }, it.kind === 'history' ? favicon(it.url, it.title) : null,
    el('span', { class: 'txt' },
      it.kind === 'suggest' ? suggestTitle(it.title, ql) : el('span', { class: 't' }, it.title || it.url),
      it.kind === 'search' || it.kind === 'suggest' ? null : el('span', { class: 'u' }, prettyUrl(it.url)))));
  box.replaceChildren(el('div', { class: 'sheet' }, rows.length ? el('div', { class: 'list' }, rows) : el('div', { class: 'empty' }, t('typeHint'))));
}

// ------------------------------------------------------------ отрисовка
// Перетаскивание вкладки мышью: пока тянем, полоску не перерисовываем.
let drag = null; // { id, el, startX, startY, moved }
let lastActive = 0;

function tabEl(tab) {
  const cls = ['tab'];
  if (tab.id === S.active) cls.push('active');
  if (tab.pinned) cls.push('pinned');
  if (tab.tor) cls.push('tor');
  if (tab.audible && !tab.muted) cls.push('audible');
  if (tab.color) cls.push('colored');
  const g = groupOf(tab);
  if (g) cls.push('grouped');
  // Кнопка звука остаётся и в тишине, если на сайте уже был звук (звонок в Meet молчит, пока все молчат).
  const sound = (tab.audible || tab.muted || tab.hadAudio) && !isAndroid
    ? el('button', { class: 'snd' + (tab.muted ? ' muted' : tab.audible ? '' : ' idle'), title: tab.muted ? t('unmute') : t('mute'), html: icon(tab.muted ? 'muted' : 'volume'),
        onmousedown: (e) => e.stopPropagation(),
        onclick: (e) => { e.stopPropagation(); call('mute_tab', { id: tab.id, muted: !tab.muted }); } })
    : null;
  const title = tab.title || (tab.url ? hostOf(tab.url) : (tab.tor ? t('torTabTitle') : t('newTab')));
  return el('div', {
    class: cls.join(' '), role: 'tab', title, 'data-id': tab.id,
    style: (tab.color ? '--tc:' + tab.color + ';' : '') + (g ? groupStyle(g) : '') || null,
    onmousedown: (e) => {
      if (e.button === 1) { e.preventDefault(); closeTab(tab.id); return; }
      if (e.button === 0) drag = { id: tab.id, el: e.currentTarget, startX: e.clientX, startY: e.clientY, moved: false };
    },
    onclick: () => { if (!drag || !drag.moved) activateTab(tab.id); },
    oncontextmenu: (e) => { e.preventDefault(); openTabMenu(tab.id, e.clientX, e.clientY); },
  },
  tab.loading ? el('span', { class: 'spin' }) : (tab.tor && !tab.url ? el('span', { class: 'fav torfav', html: icon('tor') }) : favicon(tab.url, tab.title, tab.tor)),
  tab.tor && tab.url ? el('span', { class: 'tormark', html: icon('tor') }) : null,
  el('span', { class: 'title' }, title),
  sound,
  tab.pinned
    ? el('span', { class: 'pinmark', title: t('unpinTab'), html: icon('pin'), onmousedown: (e) => e.stopPropagation(),
        onclick: (e) => { e.stopPropagation(); call('pin_tab', { id: tab.id, on: false }); } })
    : el('button', { class: 'x', title: t('closeKey'), html: icon('x'), onmousedown: (e) => e.stopPropagation(),
        onclick: (e) => { e.stopPropagation(); closeTab(tab.id); } }));
}

// Элемент вкладки создаём заново, только если в ней что-то поменялось: события о ходе загрузки
// приходят десятками, и нажатие попадало бы на уже удалённый элемент, а значки мигали бы.
const tabCache = new Map();
function renderTabs() {
  $('#tabcount span').textContent = S.tabs.length > 99 ? ':D' : S.tabs.length;
  if (drag) return;
  const box = $('#tabs');
  const els = [];
  const cached = (id, key, make) => {
    const old = tabCache.get(id);
    if (old && old.key === key) { old.el.hidden = false; return old.el; }
    const e = make();
    tabCache.set(id, { key, el: e });
    return e;
  };
  let inGroup = 0;
  for (const tab of S.tabs) {
    // Перед первой вкладкой группы — её ярлык; вкладки свёрнутой группы не показываем.
    const g = groupOf(tab);
    if (g && g.id !== inGroup) els.push(cached('g' + g.id, groupKey(g), () => groupEl(g)));
    inGroup = g ? g.id : 0;
    if (g && g.collapsed) continue;
    let origin = '';
    try { origin = new URL(tab.url).origin; } catch { /* стартовая страница */ }
    const key = JSON.stringify([tab.id === S.active, tab.pinned, tab.tor, tab.audible, tab.muted, tab.hadAudio, tab.color,
      tab.title, origin, !!tab.url, tab.loading, LANG, g && g.color, tab.group]);
    els.push(cached(tab.id, key, () => tabEl(tab)));
  }
  for (const id of tabCache.keys()) if (!els.includes(tabCache.get(id).el)) tabCache.delete(id);
  if (els.length !== box.children.length || els.some((e, i) => box.children[i] !== e)) box.replaceChildren(...els);
  // Новая активная вкладка всегда видна, даже если полоска прокручена.
  if (S.active !== lastActive) {
    lastActive = S.active;
    const a = box.querySelector('.tab.active');
    if (a) requestAnimationFrame(() => a.scrollIntoView({ block: 'nearest', inline: 'nearest' }));
  }
  updateOverflow();
}

function wireTabDrag() {
  const box = $('#tabs');
  // Колесо мыши прокручивает полоску вкладок сверху вбок.
  box.addEventListener('wheel', (e) => {
    if (sideTabs() || box.scrollWidth <= box.clientWidth) return;
    e.preventDefault();
    box.scrollLeft += Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
  }, { passive: false });
  document.addEventListener('mousemove', (e) => {
    if (!drag || drag.done) return;
    // Кнопку отпустили над страницей (её события интерфейс не видит) — заканчиваем здесь.
    if (!(e.buttons & 1)) { finishDrag(); return; }
    const side = sideTabs();
    const d = side ? e.clientY - drag.startY : e.clientX - drag.startX;
    if (!drag.moved) {
      if (Math.abs(d) < 6) return;
      drag.moved = true;
      drag.el.classList.add('dragging');
      // Тянем группу — её вкладки на это время складываются в ярлык.
      if (drag.group) for (const n of box.children) if (n.dataset.id && stripTab(n)?.group === drag.group) n.hidden = true;
      document.body.classList.add('dragging-tab');
    }
    // Ставим вкладку перед первой соседкой, чей центр дальше курсора.
    const pos = side ? e.clientY : e.clientX;
    const others = dragNeighbours(box, drag);
    let before = null;
    for (const n of others) {
      const r = n.getBoundingClientRect();
      if (pos < (side ? r.top + r.height / 2 : r.left + r.width / 2)) { before = n; break; }
    }
    if (before) { if (drag.el.nextSibling !== before) box.insertBefore(drag.el, before); }
    else if (others.length) {
      const last = drag.group ? box.lastElementChild : others[others.length - 1];
      if (last !== drag.el && last.nextSibling !== drag.el) last.after(drag.el);
    }
    // У края полоски — прокручиваем.
    const r = box.getBoundingClientRect();
    if (!side) {
      if (e.clientX < r.left + 30) box.scrollLeft -= 12;
      else if (e.clientX > r.right - 30) box.scrollLeft += 12;
    }
  });
  document.addEventListener('mouseup', finishDrag);
  window.addEventListener('blur', finishDrag);
}

function finishDrag() {
  if (!drag || drag.done) return;
  const d = drag;
  d.done = true;
  if (!d.moved) { drag = null; setTimeout(renderTabs, 0); return; } // сначала сработает click
  // drag остаётся до ответа ядра: click после перетаскивания не активирует вкладку,
  // а полоска не «прыгает» обратно к старому порядку.
  d.el.classList.remove('dragging');
  document.body.classList.remove('dragging-tab');
  const to = dropIndex(d);
  const sent = d.group ? call('move_group', { id: d.group, to }) : call('move_tab', { id: d.id, to, group: dropGroup(d) });
  sent.then(() => { drag = null; renderTabs(); });
}

// Ширина боковой панели вкладок: тянуть за край; уже ~100 px — «только значки».
function wireSideGrip() {
  const grip = $('#sidegrip');
  if (!grip) return;
  grip.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || !sideTabs()) return;
    e.preventDefault();
    e.stopPropagation();
    const left = document.body.classList.contains('tabs-left');
    let w = $('#tabstrip').getBoundingClientRect().width;
    document.body.classList.add('resizing-side');
    // Страница — отдельное окно движка: над ней интерфейс не получает движения мыши.
    // Пока тянем, прячем её (как под меню), а потом возвращаем.
    const hid = !panel;
    if (hid) call('set_overlay', { open: true, hasFocus: true });
    const move = (ev) => {
      w = left ? ev.clientX : window.innerWidth - ev.clientX;
      const compact = w < 110;
      document.body.classList.toggle('side-compact', compact);
      if (!compact) document.documentElement.style.setProperty('--side-w', Math.round(Math.min(480, Math.max(160, w))) + 'px');
    };
    const up = () => {
      document.removeEventListener('mousemove', move);
      document.removeEventListener('mouseup', up);
      document.body.classList.remove('resizing-side');
      if (hid && !panel) call('set_overlay', { open: false });
      const compact = w < 110;
      const s = { ...S.settings, sideCompact: compact };
      if (!compact) s.sideWidth = Math.round(Math.min(480, Math.max(160, w)));
      S.settings = s;
      call('set_settings', { settings: s });
    };
    document.addEventListener('mousemove', move);
    document.addEventListener('mouseup', up);
  });
}

// Часы и приветствие на стартовой странице.
function tickClock() {
  const now = new Date();
  $('#clock').textContent = now.toLocaleTimeString(LOCALES[LANG], { hour: '2-digit', minute: '2-digit' });
  const h = now.getHours();
  $('#greet').textContent = t(h < 5 ? 'greetNight' : h < 12 ? 'greetMorning' : h < 18 ? 'greetDay' : h < 23 ? 'greetEvening' : 'greetNight') +
    (accFirst() ? ', ' + accFirst() : '') + ' · ' + now.toLocaleDateString(LOCALES[LANG], { weekday: 'long', day: 'numeric', month: 'long' });
}
// Закреплённые сайты на стартовой: по умолчанию пусто, плитка «+» добавляет.
function renderDial() {
  const pins = S.pins || [];
  const tiles = pins.map((p) => el('div', { class: 'tile', title: prettyUrl(p.url), onclick: () => go(p.url) },
    appIcon({ url: p.url, title: p.title }),
    el('span', { class: 'name' }, p.title || hostOf(p.url)),
    el('button', { class: 'unpin', title: t('unpin'), html: icon('x'),
      onclick: (e) => { e.stopPropagation(); call('remove_pin', { url: p.url }); } })));
  tiles.push(el('div', { class: 'tile add', title: t('addSite'), onclick: () => showPanel('addpin') },
    el('span', { class: 'fav plus', html: icon('plus') }),
    el('span', { class: 'name' }, t('addSite'))));
  $('#dial').replaceChildren(...tiles);
}

// Подписи из index.html (меняются при смене языка).
function applyStaticText() {
  $('#url').placeholder = t('addressPlaceholder');
  $('#startinput').placeholder = t('startPlaceholder');
  $('#newtab').title = t('newTabKey');
  $('#back').title = t('back');
  $('#forward').title = t('forward');
  $('#home').title = t('home');
  $('#menubtn').title = t('menu');
  $('#tabcount').title = t('tabs');
  $('#star').title = t('bookmarkKey');
  showUpdateButton();
  tickClock();
  $('#shieldbtn').title = t('shieldTitle');
  $('#dlbtn').title = t('downloads') + (isAndroid ? '' : ' (Ctrl+J)');
  $('#pipbtn').title = t('pip') + ' (Alt+P)';
  $('#extbtn').title = t('extTitle');
  $('#tabsmore').title = t('allTabs') + ' (Ctrl+Shift+A)';
  $('#extinstall').textContent = t('extInstallHere');
  $('#newtab').dataset.label = t('newTab');
  for (const b of document.querySelectorAll('#winctl button')) {
    b.title = t(b.dataset.a === 'minimize' ? 'minimize' : b.dataset.a === 'close' ? 'closeWin' : (WIN.maximized ? 'restore' : 'maximize'));
  }
}

function render() {
  if (shownLang !== (S.settings.language || 'auto')) {
    shownLang = S.settings.language || 'auto';
    setLang(shownLang);
    applyStaticText();
  }
  applyLook();
  const tab = activeTab();
  renderTabs();
  const st = S.settings || {};
  const shield = $('#shieldbtn');
  shield.classList.toggle('on', !!(st.blockAds || st.blockCookieBanners || st.blockThirdPartyCookies));
  shield.classList.toggle('off', !st.blockAds);
  const url = $('#url');
  if (!editing && document.activeElement !== url) url.value = prettyUrl(tab.url);

  const badge = $('#sitebadge');
  const kind = !tab.url ? 'search' : tab.url.startsWith('https:') ? 'lock' : tab.url.startsWith('http:') ? 'warn' : 'globe';
  badge.className = 'badge' + (kind === 'lock' ? ' secure' : kind === 'warn' ? ' insecure' : '');
  badge.innerHTML = icon(kind);
  badge.title = kind === 'lock' ? t('secure') : kind === 'warn' ? t('insecure') : '';

  // Кнопка плавающего окна — на сайтах, где играет (или играло) видео со звуком.
  $('#pipbtn').hidden = isAndroid || !tab.url || !(tab.audible || tab.hadAudio);

  $('#extinstall').hidden = isAndroid || !!tab.tor || !isStorePage(tab.url);

  const star = $('#star');
  star.hidden = !tab.url;
  star.classList.toggle('on', isBookmarked(tab.url));

  $('#reload').innerHTML = icon(tab.loading ? 'stop' : 'reload');
  $('#reload').title = tab.loading ? t('stop') : t('reload');
  $('#back').disabled = !tab.url;
  $('#forward').disabled = !tab.url;

  const bar = $('#progress');
  bar.classList.toggle('on', !!tab.loading);
  bar.firstElementChild.style.width = (tab.loading ? Math.max(8, tab.progress || 30) : 100) + '%';

  renderTor();
  $('#start').hidden = !!tab.url;
  $('#blank').hidden = !tab.url;
  if (!tab.url) renderDial();
  renderXmas();
  renderApps();
  renderProfile();
  if (panel === 'alltabs') renderAllTabs();
  if (panel && !['suggest', 'history', 'addpin', 'update', 'downloads', 'import', 'ext', 'extadd', 'extmenu', 'alltabs', 'groupmenu', 'profile', 'profedit'].includes(panel) && panelState() !== panelKey) renderPanel();
  // Вкладку с видео на весь экран закрыли или сменили — возвращаем обычное окно.
  if (pageFs && (S.active !== pageFsTab || !tab.url)) {
    pageFs = false;
    if (document.body.classList.contains('fullscreen')) toggleFullscreen();
  }
}

// ------------------------------------------------------------ события
function measure() {
  const top = Math.round($('#chrome').getBoundingClientRect().bottom);
  let left = 0, right = 0;
  if (sideTabs() && !document.body.classList.contains('fullscreen')) {
    const w = Math.round($('#tabstrip').getBoundingClientRect().width);
    if (document.body.classList.contains('tabs-left')) left = w; else right = w;
  }
  const css = document.documentElement.style;
  css.setProperty('--top', top + 'px');
  css.setProperty('--left', left + 'px');
  css.setProperty('--right', right + 'px');
  return { top, left, right };
}

function pushViewport() {
  const m = measure();
  call('set_viewport', { top: m.top, bottom: 0, left: m.left, right: m.right });
}

function wire() {
  $('#newtab').innerHTML = icon('plus');
  $('#back').innerHTML = icon('back');
  $('#forward').innerHTML = icon('forward');
  $('#home').innerHTML = icon('home');
  $('#menubtn').innerHTML = icon('menu');
  $('#star').innerHTML = icon('star');
  $('#shieldbtn').innerHTML = icon('shield');
  $('#dlbtn').innerHTML = icon('download');
  $('#brandlogo').title = 'Ferrum';

  $('#newtab').onclick = () => newTab();
  $('#back').onclick = () => call('go_back');
  $('#forward').onclick = () => call('go_forward');
  $('#reload').onclick = () => call(activeTab().loading ? 'stop' : 'reload');
  $('#home').onclick = () => { hidePanel(); call('go_home'); };
  $('#menubtn').onclick = () => togglePanel('menu');
  $('#tabcount').onclick = () => togglePanel('tabs');
  $('#star').onclick = toggleBookmark;
  $('#shieldbtn').onclick = () => togglePanel('shield');
  $('#dlbtn').onclick = () => togglePanel('downloads');
  wireWindow();
  if (!isAndroid) { wireTabDrag(); wireSideGrip(); }
  // Только состояние: выключать отсюда нельзя — значок легко задеть, целясь в адрес.
  $('#torbadge').onclick = () => toast(torText());
  $('#pipbtn').innerHTML = icon('pip');
  $('#pipbtn').onclick = togglePip;
  $('#profbtn').onclick = () => togglePanel('profile');
  wireOverflow();
  $('#extbtn').innerHTML = icon('puzzle');
  $('#extbtn').onclick = () => togglePanel('extmenu');
  $('#extinstall').onclick = () => prepareExt({ source: activeTab().url, file: null });
  $('#updatebtn').onclick = onUpdateButton;
  $('#startsearch').prepend(el('span', { class: 'sicon', html: icon('search') }));
  setInterval(tickClock, 15000);

  const url = $('#url');
  $('#addr').addEventListener('submit', (e) => {
    e.preventDefault();
    const items = $('#panel')._items;
    if (panel === 'suggest' && suggestSel >= 0 && items && items[suggestSel]) go(items[suggestSel].url);
    else go(url.value);
  });
  // Когда открываются подсказки, ядро прячет страницу под ними, и окно на ~10 мс теряет фокус.
  // Вернувшийся фокус не должен выделять набранное: иначе следующая буква его сотрёт.
  // Если за эти мгновения успела прийти буква, текст уже другой: тогда курсор в конец,
  // а не на старое место (иначе «how» превращается в «hwo»).
  let blurAt = -1e9, blurSel = null, blurVal = '', caretToEnd = false;
  url.addEventListener('focus', () => {
    editing = true;
    if (caretToEnd) {
      caretToEnd = false;
      url.setSelectionRange(url.value.length, url.value.length);
    } else if (performance.now() - blurAt < 400 && blurSel) {
      if (url.value === blurVal) url.setSelectionRange(blurSel[0], blurSel[1]);
      else url.setSelectionRange(url.value.length, url.value.length);
    } else setTimeout(() => url.select(), 0);
    if (isAndroid) showPanel('suggest');
  });
  url.addEventListener('blur', () => {
    blurAt = performance.now();
    blurSel = [url.selectionStart, url.selectionEnd];
    blurVal = url.value;
  });
  url.addEventListener('input', () => {
    suggestSel = -1;
    if (url.value.trim() || isAndroid) showPanel('suggest');
    else if (panel === 'suggest') closePanel();
  });
  url.addEventListener('blur', () => {
    editing = false;
    setTimeout(() => {
      if (panel === 'suggest' && document.activeElement !== url) closePanel();
      if (document.activeElement !== url) url.value = prettyUrl(activeTab().url);
    }, 120);
  });
  url.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      url.value = prettyUrl(activeTab().url);
      closePanel();
      url.blur();
    } else if (panel === 'suggest' && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      const n = ($('#panel')._items || []).length;
      if (!n) return;
      suggestSel = e.key === 'ArrowDown' ? (suggestSel + 1) % n : (suggestSel <= 0 ? n - 1 : suggestSel - 1);
      const it = $('#panel')._items[suggestSel];
      suggestPick = it.kind + it.url;
      $('#panel').querySelectorAll('.row').forEach((r, i) => r.classList.toggle('sel', i === suggestSel));
    }
  });

  $('#startsearch').addEventListener('submit', (e) => {
    e.preventDefault();
    const v = $('#startinput').value;
    $('#startinput').value = '';
    $('#startinput').blur();
    go(v);
  });
  // Как в Chrome: начатый на стартовой странице ввод уходит в адресную строку,
  // там же и подсказки. Курсор — в конец, чтобы следующая буква ничего не стёрла.
  if (!isAndroid) $('#startinput').addEventListener('input', () => {
    const si = $('#startinput');
    const v = si.value;
    if (!v || document.body.classList.contains('fullscreen')) return;
    si.value = '';
    url.value = v;
    caretToEnd = true;
    url.focus();
    suggestSel = -1;
    showPanel('suggest');
  });

  document.addEventListener('keydown', (e) => {
    // Кириллическая раскладка: вместо «t» приходит «е» — тогда смотрим на саму клавишу.
    const k = /^[a-z]$/i.test(e.key) || !/^Key[A-Z]$/.test(e.code) ? e.key.toLowerCase() : e.code[3].toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    if (ctrl && e.shiftKey && k === 'n' && !isAndroid) { e.preventDefault(); newTorTab(); }
    else if (ctrl && e.shiftKey && k === 'a' && !isAndroid) { e.preventDefault(); togglePanel('alltabs'); }
    else if (e.altKey && !ctrl && e.code === 'KeyP' && !isAndroid) { e.preventDefault(); togglePip(); }
    else if (ctrl && k === 't') { e.preventDefault(); newTab(); }
    else if (ctrl && k === 'w') { e.preventDefault(); closeTab(S.active); }
    else if ((ctrl && k === 'l') || e.key === 'F6') { e.preventDefault(); hidePanel(); call('set_overlay', { open: false }); focusAddress(); }
    else if (ctrl && k === 'd') { e.preventDefault(); toggleBookmark(); }
    else if (ctrl && k === 'h') { e.preventDefault(); togglePanel('history'); }
    else if (ctrl && k === 'b') { e.preventDefault(); togglePanel('bookmarks'); }
    else if ((ctrl && k === 'r') || e.key === 'F5') { e.preventDefault(); call('reload'); }
    else if (e.key === 'F11') { e.preventDefault(); toggleFullscreen(); }
    else if (ctrl && k === 'j') { e.preventDefault(); togglePanel('downloads'); }
    else if (e.key === 'Escape' && document.body.classList.contains('fullscreen') && !panel) { e.preventDefault(); toggleFullscreen(); }
    else if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); call('go_back'); }
    else if (e.altKey && e.key === 'ArrowRight') { e.preventDefault(); call('go_forward'); }
    else if (ctrl && e.key === 'Tab') { e.preventDefault(); stepTab(e.shiftKey ? -1 : 1); }
    else if (e.key === 'Escape' && panel && panel !== 'suggest') { e.preventDefault(); closePanel(); }
    // Печать, сохранение и код страницы относились бы к самому интерфейсу Ferrum.
    else if (ctrl && ['p', 's', 'u'].includes(k)) e.preventDefault();
  });

  // Меню движка на интерфейсе («Обновить», «Сохранить как») — только в полях ввода.
  if (!isAndroid) document.addEventListener('contextmenu', (e) => { if (!e.target.closest('input, textarea')) e.preventDefault(); });

  const ro = new ResizeObserver(pushViewport);
  ro.observe($('#chrome'));
  ro.observe($('#tabstrip'));
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => applyLook(true));
}

// Системная кнопка «Назад» на Android, когда странице уже некуда возвращаться.
function onBack() {
  if (appsBack()) return;
  if (panel) { closePanel(); $('#url').blur(); return; }
  if (activeTab().url) call('go_home');
  else call('exit_app');
}

async function start() {
  document.body.classList.add(isAndroid ? 'android' : 'desktop');
  setLang('auto');
  applyStaticText();
  wire();
  // Снимки могут прийти не по порядку: устаревший пропускаем.
  await listen('state', (e) => { if (e.payload.rev < S.rev) return; S = e.payload; render(); });
  await listen('back', onBack);
  await listen('shortcut', (e) => runShortcut(e.payload));
  await listen('window', (e) => onWindowState(e.payload));
  await listen('pagefullscreen', (e) => onPageFullscreen(!!e.payload));
  await listen('downloads', (e) => onDownloads(e.payload));
  await listen('tor', (e) => onTor(e.payload));
  await listen('account', (e) => onAccount(e.payload));
  await listen('hidepanel', hidePanel); // ядро само открыло вкладку (ссылка из другой программы)
  TOR = (await invoke('tor_status').catch(() => null)) || TOR;
  const snap = await call('init', { top: measure().top, bottom: 0 });
  if (snap && !(snap.rev < S.rev)) S = snap;
  if (S.settings && S.settings.background === 'image') BGIMG = (await invoke('get_background').catch(() => '')) || '';
  await checkDesk();
  // Обои сменили, пока Ferrum был в стороне, — подхватываем, когда к нему вернулись.
  window.addEventListener('focus', checkDesk);
  loadExt();
  await loadAccount();
  render();
  tickClock();
  pushViewport();
  dlCount = -1;
  onDownloads((await invoke('get_downloads').catch(() => [])) || []);
  if (!activeTab().url && !isAndroid) focusAddress();
  if (TAURI) appVersion = await TAURI.app.getVersion().catch(() => '');
  setTimeout(() => checkUpdate(false), 2500);
}

start();
