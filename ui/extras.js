'use strict';
// Перенос данных из других браузеров и расширения Chrome. Вызывает app.js.

// ------------------------------------------------------------ перенос
let importSel = '';
const importWhat = { tabs: true, bookmarks: true, history: true };

// Файл закладок .html умеет сохранять любой браузер; им же пользуется Android.
function pickBookmarksFile() {
  const input = el('input', { type: 'file', accept: '.html,.htm,text/html' });
  input.onchange = async () => {
    const f = input.files && input.files[0];
    if (!f) return;
    const doc = new DOMParser().parseFromString(await f.text(), 'text/html');
    const list = [...doc.querySelectorAll('a[href]')].filter((a) => /^https?:/i.test(a.getAttribute('href')))
      .map((a) => ({ url: a.href, title: a.textContent.trim() }));
    const n = list.length ? await call('import_bookmarks', { list }) : 0;
    toast(list.length ? t('importDoneFile', n || 0) : t('importEmpty'));
  };
  input.click();
}

async function importPanel(box) {
  box.onclick = null;
  const fileRow = el('div', { class: 'gcard' }, el('div', { class: 'setting' },
    el('span', { class: 'txt' }, el('div', {}, t('importFile')), el('div', { class: 'u' }, t('importFileSub'))),
    el('button', { class: 'btn', onclick: pickBookmarksFile }, t('importFileBtn'))));
  const body = el('div', { class: 'importbody' }, isAndroid ? null : el('div', { class: 'empty' }, t('importLook')));
  box.replaceChildren(el('div', { class: 'sheet narrow' }, el('h2', {}, t('importTitle')), body, fileRow));
  if (isAndroid) return;
  const list = (await invoke('import_sources').catch(() => [])) || [];
  if (panel !== 'import' || !body.isConnected) return;
  if (!list.length) { body.replaceChildren(el('div', { class: 'empty' }, t('importNone'))); return; }
  if (!list.some((x) => x.id === importSel)) importSel = list[0].id;

  const run = async (cur, btn) => {
    const ask = { id: cur.id };
    for (const k of Object.keys(importWhat)) ask[k] = importWhat[k] && cur[k] > 0;
    if (!ask.tabs && !ask.bookmarks && !ask.history) { toast(t('importPick')); return; }
    btn.disabled = true;
    btn.textContent = t('importing');
    const r = await invoke('import_run', ask).catch((e) => { toast(t('importErr', cur.browser) + ' (' + e + ')'); return null; });
    btn.disabled = false;
    btn.textContent = t('importGo');
    if (r) toast(t('importDone', r.tabs, r.bookmarks, r.history));
  };
  const draw = () => {
    const cur = list.find((x) => x.id === importSel);
    const rows = list.map((x) => el('label', { class: 'setting pick' },
      el('input', { type: 'radio', name: 'imp', checked: x.id === importSel, onchange: () => { importSel = x.id; draw(); } }),
      el('span', { class: 'txt' }, el('div', {}, x.browser + (x.profile ? ' — ' + x.profile : '')),
        el('div', { class: 'u' }, t('importCounts', x.tabs, x.bookmarks, x.history)))));
    const what = (key, title) => {
      const n = cur[key];
      const inp = el('input', { type: 'checkbox', checked: importWhat[key] && n > 0, disabled: !n });
      inp.addEventListener('change', () => { importWhat[key] = inp.checked; });
      return el('label', { class: 'setting' + (n ? '' : ' off') },
        el('span', { class: 'txt' }, title + ' · ' + n), el('span', { class: 'switch' }, inp, el('span')));
    };
    const btn = el('button', { class: 'btn accent', onclick: () => run(cur, btn) }, t('importGo'));
    body.replaceChildren(
      el('div', { class: 'gcard' }, rows),
      el('div', { class: 'gtitle' }, el('span', {}, t('importWhat'))),
      el('div', { class: 'gcard' }, what('tabs', t('importTabs')), what('bookmarks', t('bookmarks')), what('history', t('history'))),
      el('div', { class: 'actions' }, btn),
      el('div', { class: 'importnote' }, t('importNote')));
  };
  draw();
}

// ------------------------------------------------------------ расширения
let EXT = [];
const isAndroidUi = /Android/i.test(navigator.userAgent); // этот файл загружается раньше app.js
let extReady = null; // подготовленное к установке — ждёт согласия
const STORE_URL = 'https://chromewebstore.google.com/category/extensions';

// Открыта ли страница расширения в магазине: тогда в адресной строке — кнопка «Установить».
const STORE_RE = /^https:\/\/(chromewebstore\.google\.com\/detail|chrome\.google\.com\/webstore\/detail|microsoftedge\.microsoft\.com\/addons\/detail)\/(.*\/)?[a-p]{32}\b/;
const isStorePage = (url) => STORE_RE.test(url || '');

async function loadExt() {
  if (isAndroid) return;
  EXT = (await invoke('ext_list').catch((e) => { console.warn('ext', e); return []; })) || [];
  $('#extbtn').hidden = !EXT.length;
}

async function prepareExt(args) {
  const mine = (extReady = { wait: true });
  showPanel('extadd');
  const r = await invoke('ext_prepare', args).catch((e) => ({ error: String(e) }));
  if (extReady !== mine) return; // окно закрыли, не дождавшись
  extReady = r;
  if (panel === 'extadd') renderPanel();
}

const extError = (e) => ({ 'bad link': t('extBadLink'), 'download failed': t('extNoLoad'), theme: t('extTheme'), 'too big': t('extBig') }[e] || t('extFail') + ': ' + e);
const extIcon = (x) => (x.icon ? el('img', { class: 'exticon', src: x.icon, alt: '' }) : el('span', { class: 'exticon none', html: icon('puzzle') }));

// Что расширение сможет делать — словами, самое важное сверху.
const EXT_KNOWN = { tabs: 'extTabs', history: 'extHistory', bookmarks: 'extBookmarks', cookies: 'extCookies', downloads: 'extDownloads',
  clipboardRead: 'extClipboard', proxy: 'extProxy', debugger: 'extDebugger', nativeMessaging: 'extNative', management: 'extManagement',
  geolocation: 'extGeo', privacy: 'extPrivacy' };
function extRights(x) {
  const all = x.hosts.some((h) => /^(<all_urls>|(\*|https?):\/\/\*\/.*)$/.test(h));
  const sites = [...new Set(x.hosts.map((h) => h.replace(/^[^:]+:\/\//, '').replace(/\/.*$/, '').replace(/^\*\./, '')))];
  const out = [];
  if (all) out.push(['warn', t('extAllSites')]);
  else if (sites.length) out.push(['globe', t('extSites', sites.slice(0, 6).join(', ') + (sites.length > 6 ? '…' : ''))]);
  for (const p of x.permissions) {
    if (EXT_KNOWN[p]) out.push([['debugger', 'nativeMessaging', 'proxy', 'cookies'].includes(p) ? 'warn' : 'info', t(EXT_KNOWN[p])]);
  }
  return out;
}

function extAddPanel(box) {
  box.onclick = null;
  const x = extReady || {};
  const back = () => { extReady = null; showPanel('ext'); };
  let body;
  if (x.wait) body = [el('div', { class: 'empty' }, el('span', { class: 'spin big' }), t('extLoading'))];
  else if (!x.id) {
    body = [el('div', { class: 'empty' }, extError(x.error || '')),
      el('div', { class: 'actions center' }, el('button', { class: 'btn', onclick: back }, t('goBack')))];
  } else {
    const rights = extRights(x);
    const ok = el('button', { class: 'btn accent', onclick: async () => {
      ok.disabled = true;
      ok.textContent = t('extInstalling');
      const err = await invoke('ext_install', { id: x.id }).then(() => '', (e) => String(e) || 'error');
      await loadExt();
      toast(err ? extError(err) : t('extInstalled', x.name));
      back();
    } }, EXT.some((e) => e.id === x.id) ? t('extReinstall') : t('extInstall'));
    body = [
      el('div', { class: 'exthead' }, extIcon(x), el('div', {}, el('h2', {}, x.name), el('div', { class: 'u' }, t('version') + ' ' + x.version))),
      x.description ? el('p', { class: 'u' }, x.description) : null,
      el('div', { class: 'gtitle' }, el('span', {}, t('extRights'))),
      el('div', { class: 'gcard' }, rights.length
        ? rights.map(([ic, s]) => el('div', { class: 'setting right ' + ic, html: icon(ic) }, el('span', { class: 'txt' }, s)))
        : el('div', { class: 'setting' }, el('span', { class: 'txt' }, t('extNoRights')))),
      el('div', { class: 'actions' }, ok, el('button', { class: 'btn', onclick: back }, t('cancel')))];
  }
  box.replaceChildren(el('div', { class: 'sheet narrow' }, body));
}

// Окошко расширения появляется под панелью; страница настроек — обычной вкладкой.
let extPopup = false;
async function openExt(x, options) {
  // Сначала страница возвращается на место, потом окошко — иначе она отберёт у него фокус.
  hidePanel();
  await call('set_overlay', { open: false });
  extPopup = !options && !!x.popup;
  await call('ext_open', { id: x.id, options: !extPopup });
}
if (!isAndroidUi) document.addEventListener('pointerdown', () => { if (extPopup) { extPopup = false; invoke('ext_close').catch(() => {}); } }, true);

// Меню под кнопкой-пазлом: включённые расширения, как в Chrome.
function extMenuPanel(box) {
  const on = EXT.filter((x) => x.enabled);
  box.replaceChildren(el('div', { class: 'menu-list ext-pop' },
    el('div', { class: 'pop-label' }, t('extTitle')),
    on.map((x) => el('button', { class: 'row', disabled: !x.popup && !x.options, onclick: () => openExt(x) }, extIcon(x), el('span', { class: 'txt' }, x.name))),
    on.length ? null : el('div', { class: 'u', style: 'padding:6px 12px 10px' }, t('extAllOff')),
    el('hr'),
    el('button', { class: 'row', html: icon('settings'), onclick: () => showPanel('ext') }, el('span', { class: 'txt' }, t('extManage')))));
  box.onclick = (e) => { if (e.target === box) closePanel(); };
}

function extRow(x) {
  const inp = el('input', { type: 'checkbox', checked: x.enabled });
  inp.addEventListener('change', async () => { await call('ext_enable', { id: x.id, on: inp.checked }); await loadExt(); });
  const del = armed(el('button', { class: 'btn danger' }, t('delete')), t('sureShort'), async () => {
    await call('ext_remove', { id: x.id });
    await loadExt();
    if (panel === 'ext') renderPanel();
  });
  return el('div', { class: 'setting ext' }, extIcon(x),
    el('span', { class: 'txt' }, el('div', {}, x.name + ' ', el('span', { class: 'u' }, x.version)), el('div', { class: 'u clip' }, x.description)),
    x.popup ? el('button', { class: 'icon small', title: t('open'), html: icon('external'), onclick: () => openExt(x) }) : null,
    x.options ? el('button', { class: 'icon small', title: t('settings'), html: icon('settings'), onclick: () => openExt(x, true) }) : null,
    del, el('label', { class: 'switch' }, inp, el('span')));
}

function extPanel(box) {
  box.onclick = null;
  const link = el('input', { class: 'search', type: 'text', spellcheck: 'false', placeholder: t('extLinkHint') });
  const form = el('form', { class: 'extform', autocomplete: 'off',
    onsubmit: (e) => { e.preventDefault(); if (link.value.trim()) prepareExt({ source: link.value.trim(), file: null }); } },
  link, el('button', { class: 'btn accent', type: 'submit' }, t('extAdd')));
  const fromFile = () => {
    const input = el('input', { type: 'file', accept: '.crx,.zip' });
    input.onchange = async () => {
      const f = input.files && input.files[0];
      if (f) prepareExt({ source: '', file: await readBase64(f) });
    };
    input.click();
  };
  const upd = el('button', { class: 'btn', onclick: async () => {
    upd.disabled = true;
    upd.textContent = t('extChecking');
    const r = await call('ext_update');
    upd.disabled = false;
    upd.textContent = t('extUpdate');
    if (r) toast(r.updated.length ? t('extUpdated', r.updated.join(', ')) : r.asks.length ? t('extAsks', r.asks.join(', ')) : t('extFresh'));
  } }, t('extUpdate'));
  box.replaceChildren(el('div', { class: 'sheet' },
    el('h2', {}, el('span', { class: 'grow' }, t('extTitle')), EXT.length ? upd : null),
    form,
    el('div', { class: 'actions exttools' },
      el('button', { class: 'btn', onclick: () => newTab(STORE_URL) }, t('extStore')),
      el('button', { class: 'btn', onclick: fromFile }, t('extFile'))),
    EXT.length ? el('div', { class: 'gcard' }, EXT.map(extRow)) : el('div', { class: 'empty' }, t('extEmpty')),
    el('div', { class: 'importnote' }, t('extNote'))));
}
