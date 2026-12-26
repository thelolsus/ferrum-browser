'use strict';
// Меню сервисов в углу стартовой страницы (кнопка с точками, как в Chrome) и ссылки рядом с ней.
// Всё можно менять: добавить свой сайт, переименовать, убрать, переставить. Вызывает app.js.
// Список хранится в settings.apps; пока его не трогали (null) — стандартный, на языке интерфейса.

const DEFAULT_APPS = [
  ['account', 'https://myaccount.google.com/', 'avatar_square_blue', 1], ['search', 'https://www.google.com/', 'googleg', 1], ['maps', 'https://maps.google.com/', 'maps', 1],
  ['youtube', 'https://www.youtube.com/', 'youtube', 1], ['gemini', 'https://gemini.google.com/', 'gemini', 1], ['news', 'https://news.google.com/', 'news', 1],
  ['gmail', 'https://mail.google.com/', 'gmail_2020q4', 1, 1], ['meet', 'https://meet.google.com/', 'meet_2020q4', 1], ['chat', 'https://chat.google.com/', 'chat_2020q4', 1],
  ['drive', 'https://drive.google.com/', 'drive_2020q4'], ['calendar', 'https://calendar.google.com/', 'calendar_2020q4'], ['photos', 'https://photos.google.com/', 'photos'],
  ['translate', 'https://translate.google.com/', 'translate'], ['docs', 'https://docs.google.com/document/', 'docs_2020q4'], ['sheets', 'https://docs.google.com/spreadsheets/', 'sheets_2020q4'],
  ['slides', 'https://docs.google.com/presentation/', 'slides_2020q4'], ['keep', 'https://keep.google.com/', 'keep_2020q4'], ['contacts', 'https://contacts.google.com/', 'contacts_2022'],
  ['play', 'https://play.google.com/', 'play_prism'], ['images', 'https://www.google.com/imghp', '', 0, 1],
];
const APP_ICONS = new Map(DEFAULT_APPS.filter((a) => a[2]).map((a) => [a[1], `https://ssl.gstatic.com/images/branding/product/2x/${a[2]}_48dp.png`]));
const APP_BRANDS = { youtube: 'YouTube', gemini: 'Gemini', gmail: 'Gmail', meet: 'Meet', keep: 'Keep', play: 'Google Play' };

const appList = () => (S.settings.apps || DEFAULT_APPS.map(([key, url, , fav, top]) => ({ key, url, title: '', fav: !!fav, top: !!top })));
const appName = (a) => a.title || (a.key === 'account' && accName()) || (a.key ? APP_BRANDS[a.key] || t('app_' + a.key) : hostOf(a.url));

// ------------------------------------------------------------ аккаунт Google
// Имя и аватарка приходят из шапки страниц Google, где человек вошёл (ядро, account.rs).
let ACC = null; // { name, avatar }
async function loadAccount() {
  ACC = await invoke('get_account').catch(() => null);
}
async function onAccount(fresh) {
  if (!fresh) ACC = null;
  else {
    const here = () => fresh.profile === (S.profile || '');
    let avatar = '';
    if (fresh.src) {
      avatar = await fetch(fresh.src, { referrerPolicy: 'no-referrer', credentials: 'omit' }).then((r) => (r.ok ? r.blob() : null))
        .then((b) => (b && b.type.startsWith('image/') && b.size < 250000 ? readBase64(b).then((d) => `data:${b.type};base64,${d}`) : '')).catch(() => '');
    }
    // Картинка не скачалась — пока оставляем прежнюю того же человека.
    if (!avatar && here() && ACC && ACC.name === fresh.name) avatar = ACC.avatar;
    invoke('save_account', { profile: fresh.profile, name: fresh.name, avatar }).catch(() => {});
    if (!here()) return; // пока качали картинку, открыли другой профиль
    ACC = { name: fresh.name, avatar };
  }
  tickClock();
  renderApps(true);
  renderProfile();
}
const accName = () => (ACC && S.settings && S.settings.showAccount !== false ? ACC.name : '');
const accFirst = () => { const n = accName().split(' ')[0]; return n.length <= 18 ? n : ''; };
const accPic = (cls) => (ACC && ACC.avatar && S.settings.showAccount !== false ? el('img', { class: cls, src: ACC.avatar, alt: '', draggable: 'false' }) : null);

let appsOpen = false;   // меню на экране
let appsEdit = false;   // включён карандаш
let appForm = null;     // что редактируем: { at: номер или -1 для нового }
let appDrag = null;

async function saveApps(list) {
  S.settings = { ...S.settings, apps: list };
  renderApps(true);
  await call('set_settings', { settings: S.settings });
}

// Значок: у сервисов Google — их собственный, крупный; у остальных — с самого сайта.
// Во вкладке Tor (Windows) интерфейс ходит в сеть напрямую, поэтому там — только буква.
const appIconOk = new Map();
function appIcon(a) {
  const quiet = torActive() && !isAndroid;
  if (a.key === 'account') { const pic = accPic('ava'); if (pic) return el('span', { class: 'fav big' }, pic); }
  if (a.key === 'images') return el('span', { class: 'fav glyph', html: icon('image') });
  const src = APP_ICONS.get(a.url);
  if (!src || appIconOk.get(src) === false || (quiet && !appIconOk.get(src))) return favicon(a.url, appName(a), quiet);
  const box = el('span', { class: 'fav big' });
  const img = el('img', { alt: '', referrerpolicy: 'no-referrer', draggable: 'false' });
  img.onload = () => appIconOk.set(src, true);
  img.onerror = () => { appIconOk.set(src, false); box.replaceWith(favicon(a.url, appName(a), quiet)); };
  img.src = src;
  box.append(img);
  return box;
}

// ------------------------------------------------------------ угол стартовой страницы
let quickKey = '';
function renderApps(force) {
  const show = S.settings.showApps !== false;
  const box = $('#quick');
  if ($('#start').hidden || !show) closeApps();
  $('#start').classList.toggle('hasquick', show);
  box.hidden = !show;
  if (!show) return;
  const list = appList();
  const key = JSON.stringify([list, LANG, accName(), !!accPic('')]);
  if (key !== quickKey || force) {
    quickKey = key;
    box.replaceChildren(
      ...list.filter((a) => a.top).map((a) => el('button', { type: 'button', class: 'qlink', title: prettyUrl(a.url), onclick: (e) => openApp(a, e), onauxclick: (e) => openApp(a, e) }, appName(a))),
      el('button', { type: 'button', id: 'appsbtn', class: 'icon', title: t('appsTitle'), 'aria-haspopup': 'true', 'aria-expanded': String(appsOpen), html: icon('apps'),
        onclick: () => (appsOpen ? closeApps() : openApps()) }),
      ...(accPic('') ? [el('button', { type: 'button', id: 'accbtn', title: accName(), onclick: () => showPanel('profile') }, accPic('ava'))] : []));
    if (appsOpen) drawApps();
  }
}

// Щелчок — здесь же, колесом или с Ctrl — в новой вкладке.
function openApp(a, e) {
  if (e.type === 'auxclick' && e.button !== 1) return;
  e.preventDefault();
  closeApps();
  if (e.button === 1 || e.ctrlKey || e.metaKey) newTab(a.url);
  else go(a.url);
}

// ------------------------------------------------------------ меню
function openApps() {
  appsOpen = true;
  appsEdit = false;
  appForm = null;
  $('#appsbtn').setAttribute('aria-expanded', 'true');
  drawApps();
}
function closeApps() {
  if (!appsOpen) return;
  appsOpen = false;
  appsEdit = false;
  appForm = null;
  appDrag = null;
  $('#apps').hidden = true;
  $('#apps').replaceChildren();
  const b = $('#appsbtn');
  if (b) b.setAttribute('aria-expanded', 'false');
}
// Esc и «Назад»: из формы — в редактирование, оттуда — в меню, потом закрыть.
function appsBack() {
  if (!appsOpen) return false;
  if (appForm) appForm = null;
  else if (appsEdit) appsEdit = false;
  else { closeApps(); return true; }
  drawApps();
  return true;
}

function placeApps() {
  const r = $('#appsbtn').getBoundingClientRect();
  const top = Math.max(r.bottom, 0) + 8;
  const box = $('#apps');
  box.style.top = top + 'px';
  box.style.right = Math.max(8, Math.round(window.innerWidth - r.right - 4)) + 'px';
  box.style.maxHeight = Math.max(220, window.innerHeight - top - 14) + 'px';
}
window.addEventListener('resize', () => { if (appsOpen) placeApps(); });

function drawApps() {
  const box = $('#apps');
  const scroll = box.querySelector('.appscroll');
  const at = scroll ? scroll.scrollTop : 0;
  box.hidden = false;
  placeApps();
  box.classList.toggle('edit', appsEdit);
  box.replaceChildren(...(appForm ? appFormView() : appsView()));
  const now = box.querySelector('.appscroll');
  if (now) now.scrollTop = at;
}

function appsView() {
  const list = appList();
  const tile = (a, i) => el('button', { type: 'button', class: 'app', 'data-i': i, title: appsEdit ? t('appsEditOne') : prettyUrl(a.url),
    onclick: (e) => { if (!appsEdit) openApp(a, e); else if (!appDrag) { appForm = { at: i }; drawApps(); } },
    onauxclick: (e) => { if (!appsEdit) openApp(a, e); },
    onpointerdown: (e) => { if (appsEdit) startAppDrag(e); } },
  appIcon(a), el('span', { class: 'name' }, appName(a)),
  appsEdit ? el('span', { class: 'del', title: t('appsRemove'), html: icon('x'), onpointerdown: (e) => e.stopPropagation(),
    onclick: (e) => { e.stopPropagation(); saveApps(list.filter((_, j) => j !== i)); } }) : null);
  const grid = (fav) => el('div', { class: 'appgrid', 'data-fav': fav ? 1 : 0 }, list.map((a, i) => (!!a.fav === fav ? tile(a, i) : null)));
  const more = list.some((a) => !a.fav);
  const add = el('button', { type: 'button', class: 'app add', onclick: () => { appForm = { at: -1 }; drawApps(); } },
    el('span', { class: 'fav plus', html: icon('plus') }), el('span', { class: 'name' }, t('appsAdd')));
  const moreGrid = grid(false);
  if (appsEdit) moreGrid.append(add);
  const pencil = el('button', { type: 'button', class: 'icon small' + (appsEdit ? ' on' : ''), title: appsEdit ? t('appsDone') : t('appsEdit'), html: icon(appsEdit ? 'check' : 'pencil'),
    onclick: () => { appsEdit = !appsEdit; drawApps(); } });
  return [
    el('div', { class: 'appscroll' },
      el('div', { class: 'appcard' },
        el('div', { class: 'apphead' }, el('b', {}, t('appsFav')), pencil),
        appsEdit ? el('div', { class: 'u apphint' }, t('appsHint')) : null,
        grid(true)),
      more || appsEdit ? moreGrid : null),
    appsEdit ? el('div', { class: 'appfoot' },
      S.settings.apps ? armed(el('button', { type: 'button', class: 'btn' }, t('appsReset')), t('sureShort'), () => saveApps(null)) : el('span'),
      el('button', { type: 'button', class: 'btn accent', onclick: () => { appsEdit = false; drawApps(); } }, t('appsDone'))) : null,
  ].filter(Boolean);
}

// Адрес, как его ввёл человек → полный. Только сайты: http и https.
function siteUrl(text) {
  let s = text.trim();
  if (!s || /\s/.test(s)) return '';
  if (!/^[a-z][\w+.-]*:\/\//i.test(s)) s = (/^(localhost|\d+(\.\d+){3})(:|\/|$)/i.test(s) ? 'http://' : 'https://') + s;
  try {
    const u = new URL(s);
    return /^https?:$/.test(u.protocol) && (u.hostname.includes('.') || u.hostname === 'localhost') ? u.href : '';
  } catch { return ''; }
}

function appFormView() {
  const list = appList();
  const isNew = appForm.at < 0;
  const a = isNew ? { key: '', title: '', url: '', fav: true, top: false } : list[appForm.at];
  const name = el('input', { class: 'search', type: 'text', placeholder: t('siteName'), value: isNew ? '' : appName(a), spellcheck: 'false', maxlength: 40 });
  const addr = el('input', { class: 'search', type: 'text', placeholder: t('siteAddress'), value: a.url, spellcheck: 'false', autocapitalize: 'off', inputmode: 'url' });
  const flag = (on, title) => { const i = el('input', { type: 'checkbox', checked: !!on }); return [i, el('label', { class: 'setting' }, el('span', { class: 'txt' }, title), el('span', { class: 'switch' }, i, el('span')))]; };
  const [fav, favRow] = flag(a.fav, t('appsInFav'));
  const [top, topRow] = flag(a.top, t('appsOnTop'));
  const back = () => { appForm = null; drawApps(); };
  const save = () => {
    const url = siteUrl(addr.value);
    if (!url) { toast(t('appsBadUrl')); addr.focus(); return; }
    const title = name.value.trim();
    // Своё имя у стандартного сервиса не меняли — пусть и дальше переводится вместе с языком.
    const same = !isNew && a.key && a.url === url && title === appName({ ...a, title: '' });
    const next = { key: a.url === url ? a.key || '' : '', title: same ? '' : title, url, fav: fav.checked, top: top.checked };
    appForm = null;
    saveApps(isNew ? [...list, next] : list.map((x, i) => (i === appForm_at ? next : x)));
  };
  const appForm_at = appForm.at;
  setTimeout(() => { if (!isAndroid || isNew) (isNew ? addr : name).focus(); }, 30);
  return [el('form', { class: 'appform', autocomplete: 'off', onsubmit: (e) => { e.preventDefault(); save(); } },
    el('div', { class: 'apphead' }, el('button', { type: 'button', class: 'icon small', title: t('goBack'), html: icon('back'), onclick: back }), el('b', {}, isNew ? t('appsNew') : t('appsEditOne'))),
    ...(isNew ? [addr, name] : [name, addr]),
    el('div', { class: 'gcard' }, favRow, topRow),
    el('div', { class: 'actions' },
      el('button', { type: 'submit', class: 'btn accent' }, t('save')),
      isNew ? el('button', { type: 'button', class: 'btn', onclick: back }, t('cancel'))
        : el('button', { type: 'button', class: 'btn danger', onclick: () => { appForm = null; saveApps(list.filter((_, i) => i !== appForm_at)); } }, t('appsRemove'))))];
}

// ------------------------------------------------------------ перетаскивание
// Мышью — сразу, пальцем — после короткого удержания, чтобы список можно было прокручивать.
function startAppDrag(e) {
  if (e.button !== 0) return;
  const src = e.currentTarget;
  const d = { src, id: e.pointerId, x: e.clientX, y: e.clientY, px: e.clientX, py: e.clientY, ghost: null, timer: 0, ready: e.pointerType === 'mouse' };
  const begin = () => {
    const r = src.getBoundingClientRect();
    d.ox = d.x - r.left;
    d.oy = d.y - r.top;
    d.ghost = src.cloneNode(true);
    d.ghost.classList.add('ghost');
    d.ghost.style.width = r.width + 'px';
    document.body.append(d.ghost);
    src.classList.add('hole');
    appDrag = d;
    d.scroll = setInterval(edge, 16);
    place();
  };
  const place = () => {
    d.ghost.style.transform = `translate(${d.px - d.ox}px, ${d.py - d.oy}px) scale(1.06)`;
    const over = document.elementFromPoint(d.px, d.py);
    const grid = over && over.closest('#apps .appgrid');
    if (!grid) return;
    const to = over.closest('.app');
    if (to === src) return;
    if (to && !to.classList.contains('add')) {
      const r = to.getBoundingClientRect();
      const before = src.parentElement !== grid ? d.px < r.left + r.width / 2
        : !!(src.compareDocumentPosition(to) & Node.DOCUMENT_POSITION_PRECEDING);
      grid.insertBefore(src, before ? to : to.nextSibling);
    } else if (src.parentElement !== grid || to) grid.insertBefore(src, grid.querySelector('.add'));
  };
  // У края меню список сам прокручивается.
  const edge = () => {
    const box = $('#apps .appscroll');
    if (!box) return;
    const r = box.getBoundingClientRect(), v = d.py < r.top + 34 ? -7 : d.py > r.bottom - 34 ? 7 : 0;
    if (v) { box.scrollTop += v; place(); }
  };
  const move = (ev) => {
    if (ev.pointerId !== d.id) return;
    d.px = ev.clientX;
    d.py = ev.clientY;
    if (d.ghost) { place(); return; }
    if (Math.hypot(d.px - d.x, d.py - d.y) < 7) return;
    if (d.ready) begin(); else end(ev);
  };
  const hold = (ev) => { if (d.ghost) ev.preventDefault(); }; // пока тащим пальцем — не прокручивать
  const end = (ev) => {
    if (ev.pointerId !== d.id) return;
    clearTimeout(d.timer);
    clearInterval(d.scroll);
    document.removeEventListener('pointermove', move);
    document.removeEventListener('pointerup', end);
    document.removeEventListener('pointercancel', end);
    document.removeEventListener('touchmove', hold);
    if (!d.ghost) return;
    d.ghost.remove();
    src.classList.remove('hole');
    const list = appList();
    const next = [];
    for (const g of document.querySelectorAll('#apps .appgrid')) {
      for (const n of g.querySelectorAll('.app[data-i]')) next.push({ ...list[+n.dataset.i], fav: g.dataset.fav === '1' });
    }
    // click после отпускания ещё придёт на плитку — он не должен открыть форму.
    setTimeout(() => { appDrag = null; if (next.length === list.length) saveApps(next); }, 0);
  };
  document.addEventListener('pointermove', move);
  document.addEventListener('pointerup', end);
  document.addEventListener('pointercancel', end);
  document.addEventListener('touchmove', hold, { passive: false });
  if (!d.ready) d.timer = setTimeout(() => { d.x = d.px; d.y = d.py; begin(); }, 260);
}

// Щелчок мимо меню закрывает его; Esc — шаг назад.
document.addEventListener('pointerdown', (e) => { if (appsOpen && !e.target.closest('#apps, #appsbtn')) closeApps(); }, true);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && appsOpen) { e.preventDefault(); e.stopPropagation(); appsBack(); }
}, true);
