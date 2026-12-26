'use strict';
// Профили, как в Chrome: у каждого свои входы на сайты, вкладки, закладки и история.
// Кнопка с аватаркой справа от адреса (на телефоне — в меню). Вызывает app.js.

let PROF = []; // список с аккаунтами: { id, name, color, account, tabs }
const curProfile = () => (S.profiles || []).find((p) => p.id === (S.profile || '')) || { id: '', name: '', color: '' };
const accountShown = () => S.settings.showAccount !== false;

// «Захар (Работа)», как в Chrome: имя из Google и название профиля.
function profLabel(p, acc) {
  const own = p.name || (p.id ? t('profNoName') : t('profMain'));
  return acc && acc.name && accountShown() ? (p.name ? `${acc.name} (${p.name})` : acc.name) : own;
}
function profAvatar(p, acc) {
  if (acc && acc.avatar && accountShown()) return el('img', { class: 'ava', src: acc.avatar, alt: '', draggable: 'false' });
  const c = p.color || TAB_COLORS[0];
  return el('span', { class: 'ava letter', style: `background:${c};color:${inkOn(c)}` }, profLabel(p, acc).trim().charAt(0).toUpperCase());
}

let profKey = '', profShown = null;
function renderProfile() {
  const p = curProfile();
  // Переключили профиль: у него свой аккаунт и свои расширения.
  if (profShown !== null && profShown !== p.id) {
    ACC = null;
    loadAccount().then(() => { tickClock(); renderApps(true); renderProfile(); });
    loadExt();
  }
  profShown = p.id;
  const b = $('#profbtn');
  if (!b) return;
  const key = JSON.stringify([p, ACC && ACC.name, ACC && ACC.avatar.length, accountShown(), LANG]);
  if (key === profKey) return;
  profKey = key;
  b.replaceChildren(profAvatar(p, ACC));
  b.title = t('profTitle') + ': ' + profLabel(p, ACC);
}

const profError = (e) => ({ 'tor mode': t('profTor'), unsupported: t('profNoSupport') }[e] || String(e));
async function switchProfile(id) {
  hidePanel();
  $('#url').blur();
  await invoke('switch_profile', { id }).catch((e) => { call('set_overlay', { open: false }); toast(profError(e)); });
}

function profilePanel(box, loaded) {
  const p = curProfile();
  const item = (ic, text, fn) => el('button', { class: 'row', onclick: fn, html: icon(ic) }, el('span', { class: 'txt' }, text));
  const others = (S.profiles || []).filter((x) => x.id !== p.id);
  const info = (x) => PROF.find((y) => y.id === x.id) || {};
  const signed = !!(ACC && ACC.name);
  const pop = el('div', { class: 'menu-list prof-pop' },
    el('div', { class: 'prof-head' }, profAvatar(p, ACC),
      el('div', { class: 'txt' }, el('b', {}, signed && accountShown() ? ACC.name : profLabel(p, null)),
        el('div', { class: 'u' }, signed && accountShown() ? p.name || t('profMain') : t('profHint')))),
    item('user', signed ? t('profManage') : t('profSignIn'), () => newTab(signed ? 'https://myaccount.google.com/' : 'https://accounts.google.com/')),
    item('pencil', t('profEdit'), () => openProfEdit(p)),
    el('hr'),
    others.length ? el('div', { class: 'pop-label' }, t('profOthers')) : null,
    others.map((x) => el('button', { class: 'row', onclick: () => switchProfile(x.id) },
      profAvatar(x, info(x).account), el('span', { class: 'txt' }, profLabel(x, info(x).account)),
      info(x).tabs ? el('span', { class: 'kbd' }, t('groupCount', info(x).tabs)) : null)),
    item('plus', t('profAdd'), () => openProfEdit(null)));
  box.replaceChildren(pop);
  box.onclick = (e) => { if (e.target === box) closePanel(); };
  const b = $('#profbtn');
  if (b && b.offsetWidth) pop.style.right = Math.max(8, Math.round(box.getBoundingClientRect().right - b.getBoundingClientRect().right - 4)) + 'px';
  if (!loaded) invoke('list_profiles').then((l) => { PROF = l || []; if (panel === 'profile') profilePanel(box, true); }).catch(() => {});
}

// ------------------------------------------------------------ создать или изменить
let profEdit = null; // null — новый
function openProfEdit(p) {
  profEdit = p;
  showPanel('profedit');
}
function profEditPanel(box) {
  box.onclick = null;
  const p = profEdit;
  const used = (S.profiles || []).map((x) => x.color);
  let color = (p && p.color) || TAB_COLORS.find((c) => !used.includes(c) && c !== TAB_COLORS[0]) || TAB_COLORS[4];
  const name = el('input', { class: 'search', type: 'text', placeholder: t('profName'), value: p ? p.name : '', maxlength: 40, spellcheck: 'false' });
  const save = async () => {
    const title = name.value.trim();
    if (!title && (!p || p.id)) { name.focus(); toast(t('profNeedName')); return; }
    if (p) {
      await call('edit_profile', { id: p.id, name: title, color });
      closePanel();
      return;
    }
    hidePanel();
    await invoke('new_profile', { name: title, color }).then(() => toast(t('profCreated')), (e) => { call('set_overlay', { open: false }); toast(profError(e)); });
  };
  const swatches = el('div', { class: 'swatches' }, TAB_COLORS.map((c) => el('button', { type: 'button', class: 'swatch' + (c === color ? ' on' : ''), style: 'background:' + c, title: c,
    onclick: (e) => { color = c; for (const s of swatches.children) s.classList.toggle('on', s === e.currentTarget); } })));
  const del = p && p.id ? armed(el('button', { class: 'btn danger', type: 'button' }, t('profDelete')), t('sureShort'), async () => {
    hidePanel();
    await call('delete_profile', { id: p.id });
    toast(t('profDeleted'));
  }) : null;
  box.replaceChildren(el('div', { class: 'sheet narrow' },
    el('h2', {}, p ? t('profEdit') : t('profAdd')),
    el('form', { autocomplete: 'off', onsubmit: (e) => { e.preventDefault(); save(); } }, name,
      p ? null : el('div', { class: 'chips' }, t('profNames').map((n) => el('button', { class: 'chip', type: 'button', onclick: () => { name.value = n; name.focus(); } }, n))),
      el('div', { class: 'profcolors' }, swatches),
      el('div', { class: 'actions' },
        el('button', { class: 'btn accent', type: 'submit' }, p ? t('save') : t('profCreate')),
        el('button', { class: 'btn', type: 'button', onclick: closePanel }, t('cancel')), el('span', { class: 'grow' }), del)),
    el('div', { class: 'importnote' }, p && p.id ? t('profDeleteNote') : t('profNote'))));
  setTimeout(() => name.focus(), 30);
}
