'use strict';
// Группы вкладок, счётчики спрятанных вкладок и список всех вкладок. Вызывает app.js.

// ------------------------------------------------------------ группы
const groupOf = (tab) => (tab && tab.group ? (S.groups || []).find((g) => g.id === tab.group) : null);
const groupTitle = (g) => g.name || t('groupNoName');
// Чёрный или белый текст — смотря какой читается на цвете группы.
function inkOn(hex) {
  const [r, g, b] = hexToRgb(hex);
  return r * 0.299 + g * 0.587 + b * 0.114 > 165 ? '#1b1512' : '#ffffff';
}
const groupStyle = (g) => { const c = g.color || TAB_COLORS[4]; return `--gc:${c};--gt:${inkOn(c)}`; };
// Новой группе — цвет, которого ещё нет у других.
const freeGroupColor = () => [4, 2, 5, 1, 6, 3, 0, 7].map((i) => TAB_COLORS[i]).find((c) => !(S.groups || []).some((g) => g.color === c)) || TAB_COLORS[4];

// Ярлык группы в полоске: щелчок — свернуть или развернуть, правый — меню, тянуть — вся группа.
function groupEl(g) {
  const mine = S.tabs.filter((x) => x.group === g.id);
  const loud = g.collapsed && mine.some((x) => x.audible && !x.muted);
  return el('div', {
    class: 'tabgroup' + (g.collapsed ? ' folded' : '') + (g.name ? '' : ' blank'), role: 'button', 'data-g': g.id, style: groupStyle(g),
    title: groupTitle(g) + ' · ' + t('groupCount', mine.length),
    onmousedown: (e) => { if (e.button === 0) drag = { group: g.id, el: e.currentTarget, startX: e.clientX, startY: e.clientY, moved: false }; },
    onclick: () => { if (!drag || !drag.moved) call('collapse_group', { id: g.id, on: !g.collapsed }); },
    oncontextmenu: (e) => { e.preventDefault(); openGroupMenu(g.id, e.clientX, e.clientY); },
  },
  el('span', { class: 'gname' }, g.name),
  loud ? el('span', { class: 'gloud', html: icon('volume') }) : null,
  g.collapsed ? el('span', { class: 'gcount' }, String(mine.length)) : null);
}
const groupKey = (g) => {
  const mine = S.tabs.filter((x) => x.group === g.id);
  return JSON.stringify([g, mine.length, g.collapsed && mine.some((x) => x.audible && !x.muted), LANG]);
};

// Строки о группах в меню вкладки.
function groupRows(tab, item) {
  if (tab.pinned) return [];
  const own = groupOf(tab);
  return [
    el('hr'),
    own ? item('ungroup', t('groupLeave', groupTitle(own)), () => { closePanel(); call('ungroup_tab', { id: tab.id }); }) : null,
    ...(S.groups || []).filter((g) => g !== own).map((g) => el('button', { class: 'row', onclick: () => {
      closePanel();
      call('group_tabs', { ids: [tab.id], group: g.id, name: '', color: '' });
    } }, el('span', { class: 'gdot', style: groupStyle(g) }), el('span', { class: 'txt' }, t('groupJoin', groupTitle(g))))),
    item('group', t('groupNew'), () => createGroup([tab.id], tabMenu.x, tabMenu.y)),
  ];
}

async function createGroup(ids, x, y) {
  const id = await call('group_tabs', { ids, group: null, name: '', color: freeGroupColor() });
  if (id) openGroupMenu(id, x, y, true);
}

let groupMenu = null; // { id, x, y, fresh }
function openGroupMenu(id, x, y, fresh) {
  groupMenu = { id, x, y, fresh: !!fresh, tries: 0 };
  showPanel('groupmenu');
}
function groupMenuPanel(box) {
  const m = groupMenu, g = m && (S.groups || []).find((x) => x.id === m.id);
  if (!g) {
    // Только что созданная: её состояние может прийти на миг позже ответа.
    if (m && m.fresh && m.tries++ < 10) setTimeout(() => { if (panel === 'groupmenu' && groupMenu === m) groupMenuPanel(box); }, 40);
    else closePanel();
    return;
  }
  let color = g.color, timer = 0;
  const name = el('input', { class: 'search', type: 'text', placeholder: t('groupName'), value: g.name, maxlength: 40, spellcheck: 'false' });
  const save = () => { clearTimeout(timer); timer = 0; return call('edit_group', { id: g.id, name: name.value.trim(), color }); };
  const done = async () => { await save(); closePanel(); };
  name.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(save, 300); });
  const item = (ic, text, fn, cls) => el('button', { class: 'row' + (cls || ''), type: 'button', html: icon(ic), onclick: fn }, el('span', { class: 'txt' }, text));
  const act = (fn) => async () => { if (timer) await save(); closePanel(); fn(); };
  const pop = el('form', { class: 'menu-list tab-pop group-pop', autocomplete: 'off', onsubmit: (e) => { e.preventDefault(); done(); } },
    name,
    g.name ? null : el('div', { class: 'chips' }, t('groupNames').map((n) => el('button', { class: 'chip', type: 'button', onclick: () => { name.value = n; done(); } }, n))),
    el('div', { class: 'swatches tabcolors' }, TAB_COLORS.map((c) => el('button', { type: 'button', class: 'swatch' + (color === c ? ' on' : ''), style: 'background:' + c, title: c, onclick: (e) => {
      color = c;
      for (const s of e.currentTarget.parentElement.children) s.classList.toggle('on', s === e.currentTarget);
      save();
    } }))),
    el('hr'),
    item('plus', t('groupNewTab'), act(() => { $('#url').value = ''; call('new_tab_in_group', { group: g.id }); if (!isAndroid) focusAddress(); })),
    item('ungroup', t('groupDissolve'), act(() => call('remove_group', { id: g.id, close: false }))),
    item('close', t('groupClose', S.tabs.filter((x) => x.group === g.id).length), act(() => call('remove_group', { id: g.id, close: true })), ' danger'));
  box.replaceChildren(pop);
  box.onclick = (e) => { if (e.target === box) act(() => {})(); };
  popAt(box, pop, m.x, m.y);
  if (!isAndroid || m.fresh) setTimeout(() => name.focus(), 30);
}

// Меню у курсора, не вылезая за окно.
function popAt(box, pop, x, y) {
  const p = box.getBoundingClientRect();
  pop.style.right = 'auto';
  pop.style.left = Math.max(6, Math.min(x - p.left, p.width - pop.offsetWidth - 6)) + 'px';
  pop.style.top = Math.max(6, Math.min(y - p.top, p.height - pop.offsetHeight - 6)) + 'px';
}

// ------------------------------------------------------------ перетаскивание: куда попало
const stripTab = (n) => S.tabs.find((x) => x.id === +n.dataset.id);
// Соседи, между которыми можно встать. Группа целиком в чужую группу не встаёт.
function dragNeighbours(box, d) {
  const nodes = [...box.children].filter((n) => n !== d.el && !n.hidden);
  if (d.group) return nodes.filter((n) => n.dataset.g || (!stripTab(n)?.group && !stripTab(n)?.pinned));
  const pinned = !!S.tabs.find((x) => x.id === d.id)?.pinned;
  return nodes.filter((n) => (n.dataset.g ? !pinned : !!stripTab(n)?.pinned === pinned));
}
// Место среди остальных вкладок: перед первой стоящей дальше.
function dropIndex(d) {
  const rest = S.tabs.filter((x) => (d.group ? x.group !== d.group : x.id !== d.id));
  for (let n = d.el.nextElementSibling; n; n = n.nextElementSibling) {
    const i = n.dataset.g ? rest.findIndex((x) => x.group === +n.dataset.g) : rest.findIndex((x) => x.id === +n.dataset.id);
    if (i >= 0) return i;
  }
  return rest.length;
}
// В какую группу попала вкладка: между двумя её вкладками, сразу за ярлыком или на краю своей.
function dropGroup(d) {
  const prev = d.el.previousElementSibling, next = d.el.nextElementSibling;
  const own = S.tabs.find((x) => x.id === d.id)?.group || 0;
  const after = next && next.dataset.id ? stripTab(next)?.group || 0 : 0;
  if (!prev) return 0;
  if (prev.dataset.g) return prev.classList.contains('folded') ? 0 : +prev.dataset.g;
  const before = stripTab(prev)?.group || 0;
  return before && (before === after || before === own) ? before : 0;
}

// ------------------------------------------------------------ спрятанные вкладки
// По краям полоски — сколько вкладок не видно с этой стороны; щелчок прокручивает туда.
let overflowRaf = 0;
function updateOverflow() {
  if (isAndroid || overflowRaf) return;
  overflowRaf = requestAnimationFrame(() => {
    overflowRaf = 0;
    const box = $('#tabs'), strip = $('#tabstrip'), side = sideTabs();
    const r = box.getBoundingClientRect(), s = strip.getBoundingClientRect();
    const lost = [[], []];
    for (const n of box.querySelectorAll('.tab')) {
      const c = n.getBoundingClientRect(), mid = side ? c.top + c.height / 2 : c.left + c.width / 2;
      if (mid < (side ? r.top : r.left)) lost[0].push(n); else if (mid > (side ? r.bottom : r.right)) lost[1].push(n);
    }
    ['#moreA', '#moreB'].forEach((id, k) => {
      const b = $(id), n = lost[k].length;
      b.hidden = !n;
      if (!n) return;
      b.innerHTML = icon(side ? (k ? 'down' : 'up') : (k ? 'forward' : 'back'));
      b.append(el('span', {}, String(n)));
      b.title = t('moreTabs', n);
      b.classList.toggle('loud', lost[k].some((x) => x.classList.contains('audible')));
      if (side) {
        b.style.cssText = k ? `left:50%;right:auto;top:auto;bottom:${Math.round(s.bottom - r.bottom + 4)}px` : `left:50%;right:auto;bottom:auto;top:${Math.round(r.top - s.top + 4)}px`;
      } else {
        b.style.cssText = k ? `left:auto;right:${Math.round(s.right - r.right)}px` : `left:${Math.round(r.left - s.left)}px;right:auto`;
      }
    });
    // Кнопка со списком: когда вкладки не помещаются, свёрнуты в группы или их просто много.
    const all = $('#tabsmore'), folded = (S.groups || []).some((g) => g.collapsed);
    const hide = !(lost[0].length || lost[1].length || folded || S.tabs.length >= 8);
    if (all.hidden !== hide) {
      // Кнопка заняла место в полоске — открытая вкладка не должна из-за этого обрезаться.
      all.hidden = hide;
      const now = box.querySelector('.tab.active');
      if (now) now.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      updateOverflow();
    }
    all.querySelector('span').textContent = S.tabs.length;
  });
}
function wireOverflow() {
  if (isAndroid) return;
  const box = $('#tabs');
  box.addEventListener('scroll', updateOverflow, { passive: true });
  new ResizeObserver(updateOverflow).observe(box);
  const page = (k) => () => {
    const side = sideTabs(), by = (side ? box.clientHeight : box.clientWidth) * 0.8 * (k ? 1 : -1);
    box.scrollBy({ [side ? 'top' : 'left']: by, behavior: 'smooth' });
  };
  $('#moreA').onclick = page(0);
  $('#moreB').onclick = page(1);
  $('#tabsmore').innerHTML = '<span></span>' + icon('down');
  $('#tabsmore').onclick = () => togglePanel('alltabs');
}

// ------------------------------------------------------------ все вкладки
let allSel = 0, allShown = [];
function allTabsPanel(box) {
  box.onclick = null;
  allSel = 0;
  const input = el('input', { id: 'atsearch', class: 'search', placeholder: t('allTabsSearch'), type: 'text', spellcheck: 'false' });
  input.addEventListener('input', () => { allSel = 0; renderAllTabs(); });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && allShown[allSel]) { e.preventDefault(); activateTab(allShown[allSel].id); }
    else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && allShown.length) {
      e.preventDefault();
      allSel = (allSel + (e.key === 'ArrowDown' ? 1 : allShown.length - 1)) % allShown.length;
      renderAllTabs();
      const s = $('#atlist .sel');
      if (s) s.scrollIntoView({ block: 'nearest' });
    }
  });
  box.replaceChildren(el('div', { class: 'sheet' },
    el('h2', { id: 'attitle' }), input, el('div', { id: 'atlist', class: 'list' })));
  renderAllTabs();
  input.focus();
}
function renderAllTabs() {
  const list = $('#atlist');
  if (!list) return;
  const q = $('#atsearch').value.trim().toLowerCase();
  $('#attitle').textContent = t('tabsTitle', S.tabs.length);
  const match = (x) => !q || [x.title, x.url, groupOf(x) && groupOf(x).name].some((s) => (s || '').toLowerCase().includes(q));
  allShown = S.tabs.filter(match);
  if (allSel >= allShown.length) allSel = Math.max(0, allShown.length - 1);
  const rows = [];
  let last = 0;
  allShown.forEach((tab, i) => {
    const g = groupOf(tab);
    if (g && g.id !== last) rows.push(el('div', { class: 'gline', style: groupStyle(g) }, el('span', { class: 'gdot' }), groupTitle(g)));
    last = g ? g.id : 0;
    rows.push(el('div', { class: 'row attab' + (i === allSel ? ' sel' : '') + (tab.id === S.active ? ' now' : '') + (g ? ' in' : ''), role: 'button', style: g ? groupStyle(g) : null,
      onclick: () => activateTab(tab.id), oncontextmenu: (e) => { e.preventDefault(); openTabMenu(tab.id, e.clientX, e.clientY); } },
    favicon(tab.url, tab.title, tab.tor),
    el('span', { class: 'txt' }, el('span', { class: 't' }, tab.title || (tab.url ? hostOf(tab.url) : t('newTab'))), el('span', { class: 'u' }, tab.url ? hostOf(tab.url) : t('startPage'))),
    tab.audible && !tab.muted ? el('span', { class: 'gloud', html: icon('volume') }) : null,
    tab.pinned ? el('span', { class: 'pinmark', html: icon('pin') })
      : el('button', { class: 'icon', title: t('closeTab'), html: icon('x'), onclick: (e) => { e.stopPropagation(); closeTab(tab.id); } })));
  });
  list.replaceChildren(...(rows.length ? rows : [el('div', { class: 'empty' }, t('allTabsNone'))]));
}
