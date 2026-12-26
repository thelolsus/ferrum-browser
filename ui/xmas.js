'use strict';
// Новогоднее оформление стартовой страницы и три спрятанных подарка
// (награда за них — живые обои, live.js). Снег — в snow.js. Функции вызывает app.js (он же даёт S, el, t, call, icon…).

const ALL_GIFTS = 7;
// Сезон: с 1 декабря по 15 января. Найденная награда остаётся и после него.
function xmasSeason(d = new Date()) {
  return d.getMonth() === 11 || (d.getMonth() === 0 && d.getDate() <= 15);
}
const giftCount = () => [0, 1, 2].filter((n) => (S.settings.gifts || 0) & (1 << n)).length;

const GIFT_SVG = '<svg viewBox="0 0 32 32"><rect x="4" y="13" width="24" height="16" rx="2.5" fill="#d8352f"/>' +
  '<rect x="2.5" y="9" width="27" height="6.5" rx="2" fill="#ef4c43"/><rect x="13.5" y="9" width="5" height="20" fill="#ffd24a"/>' +
  '<path d="M16 9C12 9 7.500 7.500 8.500 4.500S15 4 16 9C17 4 22.500 1.500 23.500 4.500S20 9 16 9z" fill="none" stroke="#ffd24a" stroke-width="2.200" stroke-linejoin="round"/></svg>';

// Мягкое сияние каждого цвета — градиенты для ламп и шаров.
const glows = (id, colors) => colors.map((c, i) => `<radialGradient id="${id}${i}"><stop offset=".15" stop-color="${c}" stop-opacity=".6"/><stop offset="1" stop-color="${c}" stop-opacity="0"/></radialGradient>`).join('');

// Ёлка: три яруса с волнистым краем, на ветках лежит снег. Ствол уходит в сугроб.
function treeSvg() {
  const colors = ['#ff5a4f', '#ffd24a', '#4fc3ff', '#ff7ad1'];
  const tier = ([top, base, half, waves]) => {
    const step = (half * 2) / waves, sag = (x) => base + 11 * (1 - ((x - 100) / half) ** 2);
    let edge = '';
    for (let i = 0; i < waves; i++) {
      const a = 100 + half - step * i, b = a - step;
      edge += `Q${(a + b) / 2} ${sag((a + b) / 2) + 11} ${b} ${sag(b)}`;
    }
    const start = `${100 + half} ${sag(100 + half)}`, mid = top + (base - top) * 0.62;
    const body = `M100 ${top}Q${100 + half * 0.36} ${mid} ${start}${edge}Q${100 - half * 0.36} ${mid} 100 ${top}z`;
    const bead = (y, w) => `M${100 - w} ${y}Q100 ${y + 17} ${100 + w} ${y - 5}`;
    return `<path d="${body}" fill="url(#xgreen)"/><path d="${body}" fill="url(#xshade)"/>` +
      `<path d="${bead(top + (base - top) * 0.66, half * 0.5)}" fill="none" stroke="#ffe3a1" stroke-width="2.4" stroke-linecap="round" stroke-dasharray=".1 5.4"/>` +
      `<path d="M${start}${edge}" transform="translate(0 -4)" fill="none" stroke="#f6faff" stroke-width="6.500" stroke-linecap="round" stroke-linejoin="round"/>`;
  };
  const balls = [[104, 60, 0], [84, 88, 1], [116, 92, 2], [70, 134, 3], [101, 128, 0], [131, 137, 1], [54, 184, 2], [84, 178, 3], [117, 182, 0], [147, 187, 2]];
  return '<svg viewBox="0 0 200 250"><defs>' +
    '<linearGradient id="xgreen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#37a871"/><stop offset="1" stop-color="#0e5a38"/></linearGradient>' +
    '<linearGradient id="xshade" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#fff" stop-opacity=".14"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#001a10" stop-opacity=".32"/></linearGradient>' +
    '<radialGradient id="xglow"><stop offset="0" stop-color="#ffd86b" stop-opacity=".75"/><stop offset="1" stop-color="#ffd86b" stop-opacity="0"/></radialGradient>' + glows('xball', colors) + '</defs>' +
    '<rect x="89" y="200" width="22" height="50" rx="4" fill="#6d4124"/><rect x="89" y="200" width="8" height="50" fill="#85532f"/>' +
    [[96, 196, 78, 7], [58, 142, 58, 5], [24, 92, 39, 4]].map(tier).join('') +
    balls.map(([x, y, c]) => `<circle cx="${x}" cy="${y}" r="5.800" fill="${colors[c]}"/><circle cx="${x}" cy="${y}" r="5.800" fill="#000" opacity=".38"/>`).join('') +
    '<path d="M100 5l5.600 13.600 14.600 1.100-11.200 9.500 3.500 14.300L100 35.800 87.500 43.500 91 29.200 79.800 19.700l14.600-1.100z" fill="#ffd24a" stroke="#ffeeb0" stroke-width="1.200" stroke-linejoin="round"/></svg>' +
    // Горящие шары двумя группами и сияние звезды — отдельными слоями поверх.
    [0, 1].map((n) => `<svg class="blink b${n}" viewBox="0 0 200 250">` + balls.filter((_, i) => i % 2 === n).map(([x, y, c]) =>
      `<circle cx="${x}" cy="${y}" r="14" fill="url(#xball${c})"/><circle cx="${x}" cy="${y}" r="5.800" fill="${colors[c]}"/><circle cx="${x - 1.8}" cy="${y - 2}" r="1.600" fill="#fff" opacity=".8"/>`).join('') + '</svg>').join('') +
    '<svg class="blink halo" viewBox="0 0 200 250"><circle cx="100" cy="23" r="27" fill="url(#xglow)"/></svg>';
}

// Гирлянда: провод с погасшими лампочками и три слоя горящих, которые мигают по очереди.
const LIGHTS_W = 160 * 25;
function lightsSvg() {
  const colors = ['#ff5a4f', '#ffd24a', '#45d483', '#4fc3ff', '#ff7ad1'];
  const at = [[20, 11], [60, 18], [100, 18], [140, 11]];
  const bulbs = Array.from({ length: LIGHTS_W / 40 }, (_, i) => ({ x: Math.floor(i / 4) * 160 + at[i % 4][0], y: at[i % 4][1], c: colors[i % 5], k: i % 5, n: i % 3 }));
  const shape = ({ x, y }) => `M${x - 3} ${y + 3}C${x - 7} ${y + 10} ${x - 3} ${y + 16} ${x} ${y + 18}C${x + 3} ${y + 16} ${x + 7} ${y + 10} ${x + 3} ${y + 3}z`;
  const svg = (cls, body) => `<svg class="${cls}" viewBox="0 0 ${LIGHTS_W} 46">${body}</svg>`;
  return svg('', `<defs>${glows('xlamp', colors)}</defs>` + Array.from({ length: LIGHTS_W / 160 }, (_, i) => `<path d="M${i * 160} 4q80 30 160 0" fill="none" stroke="#3d6b4f" stroke-width="2"/>`).join('') +
      bulbs.map((b) => `<rect x="${b.x - 2.4}" y="${b.y - 2}" width="4.800" height="5" rx="1.200" fill="#2f5540"/><path d="${shape(b)}" fill="${b.c}" opacity=".38"/>`).join('')) +
    [0, 1, 2].map((n) => svg('blink b' + n, bulbs.filter((b) => b.n === n).map((b) =>
      `<circle cx="${b.x}" cy="${b.y + 10}" r="17" fill="url(#xlamp${b.k})"/>` +
      `<path d="${shape(b)}" fill="${b.c}"/><ellipse cx="${b.x - 1.6}" cy="${b.y + 8}" rx="1.100" ry="2.600" fill="#fff" opacity=".7"/>`).join(''))).join('');
}

// ------------------------------------------------------------ оформление стартовой страницы
let xmasKey = '';
function renderXmas() {
  renderLive();
  const s = S.settings || {};
  const box = $('#xmas');
  const season = xmasSeason();
  const gift = season && !((s.gifts || 0) & 1);
  const on = { snow: season && s.snow !== false, tree: season && s.tree !== false, lights: season && s.lights !== false };
  const key = JSON.stringify([on, gift]);
  if (key !== xmasKey) {
    xmasKey = key;
    snowStop();
    snow.canvas = on.snow ? el('canvas', { class: 'snow' }) : null;
    snow.back = on.snow ? el('canvas', { class: 'snowback', style: `height:${BACK_H}px` }) : null;
    box.replaceChildren(...[
      on.snow ? el('div', { class: 'sky' }) : null,
      snow.back,
      on.lights ? el('div', { class: 'lights', html: lightsSvg() }) : null,
      on.tree ? el('div', { class: 'xtree', html: treeSvg() }) : null,
      hiddenGift(0),
      snow.canvas,
    ].filter(Boolean));
  }
  box.hidden = !(on.snow || on.tree || on.lights || gift);
  $('#start').classList.toggle('lit', on.lights);
  if (on.snow && !$('#start').hidden) snowStart(); else snowStop();
}

// ------------------------------------------------------------ подарки
// 0 — в углу стартовой страницы, 1 — в окне щита, 2 — в самом низу настроек.
function hiddenGift(n) {
  if (!xmasSeason() || (S.settings.gifts || 0) & (1 << n)) return null;
  return el('button', { type: 'button', class: 'gift gift' + n, html: GIFT_SVG, tabindex: -1, onclick: (e) => foundGift(n, e) });
}

async function foundGift(n, e) {
  e.preventDefault();
  e.stopPropagation();
  const gifts = (S.settings.gifts || 0) | (1 << n);
  if (gifts === S.settings.gifts) return;
  const r = e.currentTarget.getBoundingClientRect();
  confetti(r.left + r.width / 2, r.top + r.height / 2);
  e.currentTarget.remove();
  S.settings = { ...S.settings, gifts };
  const count = giftCount();
  await call('set_settings', { settings: S.settings });
  toast(t('giftFound', count));
  if (gifts === ALL_GIFTS) setTimeout(() => showPanel('reward'), 900);
}

function confetti(x, y) {
  const colors = ['#ff5a4f', '#ffd24a', '#45d483', '#4fc3ff', '#ff7ad1'];
  for (let i = 0; i < 36; i++) {
    const p = el('i', { class: 'confetti', style: `left:${x}px;top:${y}px;background:${colors[i % 5]}` });
    document.body.append(p);
    const a = Math.random() * 6.3, d = 60 + Math.random() * 150;
    p.animate([
      { transform: 'translate(0,0) rotate(0)', opacity: 1 },
      { transform: `translate(${Math.cos(a) * d}px,${Math.sin(a) * d - 60}px) rotate(${a * 200}deg)`, opacity: 1, offset: 0.6 },
      { transform: `translate(${Math.cos(a) * d * 1.2}px,${Math.sin(a) * d + 90}px) rotate(${a * 320}deg)`, opacity: 0 },
    ], { duration: 1100 + Math.random() * 500, easing: 'cubic-bezier(.15,.7,.4,1)' }).onfinish = () => p.remove();
  }
}

// Раздел настроек — только в сезон.
function xmasSettings(sw, group) {
  if (!xmasSeason()) return null;
  return group('snow', t('xmasTitle'),
    sw('snow', t('xmasSnow'), t('xmasSub')), sw('tree', t('xmasTree'), t('xmasSub')), sw('lights', t('xmasLights'), t('xmasSub')),
    el('div', { class: 'setting' }, el('span', { class: 'txt' },
      el('div', {}, t('gifts', giftCount())), el('div', { class: 'u' }, liveWon() ? t('giftsWon') : t('giftsSub')))));
}
