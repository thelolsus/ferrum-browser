'use strict';
// Новогоднее оформление стартовой страницы и три спрятанных подарка
// (награда за них — живые обои, live.js). Функции вызывает app.js (он же даёт S, el, t, call, icon…).

const ALL_GIFTS = 7;
// Сезон: с 1 декабря по 15 января. Найденная награда остаётся и после него.
function xmasSeason(d = new Date()) {
  return d.getMonth() === 11 || (d.getMonth() === 0 && d.getDate() <= 15);
}
const giftCount = () => [0, 1, 2].filter((n) => (S.settings.gifts || 0) & (1 << n)).length;

const GIFT_SVG = '<svg viewBox="0 0 32 32"><rect x="4" y="13" width="24" height="16" rx="2.5" fill="#d8352f"/>' +
  '<rect x="2.5" y="9" width="27" height="6.5" rx="2" fill="#ef4c43"/><rect x="13.5" y="9" width="5" height="20" fill="#ffd24a"/>' +
  '<path d="M16 9C12 9 7.500 7.500 8.500 4.500S15 4 16 9C17 4 22.500 1.500 23.500 4.500S20 9 16 9z" fill="none" stroke="#ffd24a" stroke-width="2.200" stroke-linejoin="round"/></svg>';

function treeSvg() {
  const balls = [[100, 62, 0], [80, 92, 1], [118, 100, 2], [66, 132, 3], [100, 138, 0], [136, 140, 1],
    [52, 178, 2], [86, 184, 3], [120, 180, 0], [150, 186, 2]];
  const colors = ['#ff5a4f', '#ffd24a', '#4fc3ff', '#ff7ad1'];
  return '<svg viewBox="0 0 200 250">' +
    '<ellipse cx="100" cy="238" rx="74" ry="9" fill="#000" opacity=".14"/>' +
    '<rect x="89" y="200" width="22" height="38" rx="4" fill="#7a4a28"/>' +
    '<path d="M100 112L172 208Q100 224 28 208z" fill="#14683f"/>' +
    '<path d="M100 72L156 156Q100 170 44 156z" fill="#1a7d4c"/>' +
    '<path d="M100 28L140 104Q100 116 60 104z" fill="#22935a"/>' +
    '<path d="M60 104Q100 116 140 104l-7-13Q100 102 67 91z M44 156Q100 170 156 156l-9-13Q100 156 53 143z M28 208Q100 224 172 208l-10-13Q100 210 38 195z" fill="#fff" opacity=".2"/>' +
    '<path class="star" d="M100 6l5.600 13.600 14.600 1.100-11.200 9.500 3.500 14.300L100 36.800 87.500 44.500 91 30.200 79.800 20.700l14.600-1.100z" fill="#ffd24a"/>' +
    balls.map(([x, y, c], i) => `<circle class="ball" style="animation-delay:${(i * 0.37) % 2}s" cx="${x}" cy="${y}" r="5.500" fill="${colors[c]}"/>`).join('') + '</svg>';
}

function lightsSvg() {
  const colors = ['#ff5a4f', '#ffd24a', '#45d483', '#4fc3ff', '#ff7ad1'];
  const one = (i) => '<svg viewBox="0 0 160 46"><path d="M0 4Q80 34 160 4" fill="none" stroke="#3d6b4f" stroke-width="2"/>' +
    [[20, 11], [60, 18], [100, 18], [140, 11]].map(([x, y], j) => {
      const c = colors[(i * 4 + j) % colors.length];
      return `<ellipse class="bulb" style="color:${c};animation-delay:${((i * 4 + j) % 3) * 0.6}s" cx="${x}" cy="${y + 8}" rx="4.500" ry="7" fill="${c}"/>`;
    }).join('') + '</svg>';
  return Array.from({ length: 25 }, (_, i) => one(i)).join('');
}

// ------------------------------------------------------------ снег
// Рисуем ~30 кадров в секунду и только пока стартовая страница на экране.
const snow = { raf: 0, last: 0, flakes: [], canvas: null };
function snowStop() {
  cancelAnimationFrame(snow.raf);
  snow.raf = 0;
}
function snowFrame(now) {
  snow.raf = requestAnimationFrame(snowFrame);
  if (now - snow.last < 32) return;
  const dt = Math.min(0.1, (now - snow.last) / 1000);
  snow.last = now;
  const c = snow.canvas, k = devicePixelRatio || 1;
  const w = c.clientWidth, h = c.clientHeight;
  if (!w || !h) return;
  if (c.width !== Math.round(w * k) || c.height !== Math.round(h * k)) {
    c.width = Math.round(w * k);
    c.height = Math.round(h * k);
  }
  const want = Math.min(130, Math.round((w * h) / 9000));
  while (snow.flakes.length < want) snow.flakes.push({ x: Math.random(), y: Math.random(), r: 1 + Math.random() * 2.4, p: Math.random() * 6.3 });
  snow.flakes.length = want;
  const g = c.getContext('2d');
  g.setTransform(k, 0, 0, k, 0, 0);
  g.clearRect(0, 0, w, h);
  // На светлом фоне белый снег не виден — делаем его голубоватым.
  const pale = document.documentElement.classList.contains('light') && !$('#start').classList.contains('colored');
  g.fillStyle = pale ? '#9dbbdd' : '#ffffff';
  for (const f of snow.flakes) {
    f.y += ((14 + f.r * 13) * dt) / h;
    f.p += dt * 0.8;
    f.x += (Math.sin(f.p) * 9 * dt) / w;
    if (f.y > 1.02) { f.y = -0.02; f.x = Math.random(); }
    g.globalAlpha = 0.35 + f.r * 0.17;
    g.beginPath();
    g.arc(f.x * w, f.y * h, f.r, 0, 6.3);
    g.fill();
  }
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
    box.replaceChildren(...[
      on.lights ? el('div', { class: 'lights', html: lightsSvg() }) : null,
      on.tree ? el('div', { class: 'xtree', html: treeSvg() }) : null,
      hiddenGift(0),
      on.snow ? el('div', { class: 'drift' }) : null,
      snow.canvas,
    ].filter(Boolean));
  }
  box.hidden = !(on.snow || on.tree || on.lights || gift);
  const visible = on.snow && !$('#start').hidden;
  if (visible && !snow.raf) { snow.last = performance.now(); snow.raf = requestAnimationFrame(snowFrame); }
  else if (!visible) snowStop();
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
