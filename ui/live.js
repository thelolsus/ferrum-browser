'use strict';
// Живые обои стартовой страницы (гифка или видео) — награда за три подарка.
// Файл хранит ядро, показываем его по адресу http://wall.localhost/. Вызывает app.js и xmas.js.

const LIVE_TYPES = ['image/gif', 'image/webp', 'image/apng', 'image/png', 'image/avif', 'video/mp4', 'video/webm', 'video/quicktime'];
const LIVE_MAX = 150 * 1024 * 1024;
const liveWon = () => (S.settings.gifts || 0) === ALL_GIFTS;
const liveOn = () => S.settings.background === 'live' && !!S.settings.wallpaper && liveWon();
const liveUrl = () => `http://wall.localhost/${S.settings.wallpaperVer || 0}?t=${encodeURIComponent(S.settings.wallpaper)}`;

// Обои живут, только пока стартовая страница на экране: гифка и видео не тратят силы зря.
let liveKey = '';
function renderLive() {
  const start = $('#start');
  const key = liveOn() && !start.hidden ? liveUrl() : '';
  if (key === liveKey) return;
  liveKey = key;
  const old = $('#livebg');
  if (old) {
    const v = old.querySelector('video');
    if (v) { v.pause(); v.removeAttribute('src'); v.load(); }
    old.remove();
  }
  if (!key) return;
  let m;
  if (S.settings.wallpaper.startsWith('video/')) {
    m = el('video', { loop: true, playsinline: true, disablepictureinpicture: true });
    m.muted = true;
    m.autoplay = true;
  } else m = new Image();
  m.addEventListener('error', () => { if (liveKey === key) toast(t('liveErr')); });
  m.src = key;
  start.prepend(el('div', { id: 'livebg' }, m));
  if (m.play) m.play().catch(() => {});
}

const readBase64 = (blob) => new Promise((ok, no) => {
  const r = new FileReader();
  r.onload = () => ok(r.result.slice(r.result.indexOf(',') + 1));
  r.onerror = () => no(r.error);
  r.readAsDataURL(blob);
});

// Файл передаём ядру кусками: видео бывает большим.
async function setLive(f) {
  if (!LIVE_TYPES.includes(f.type) || !f.size) { toast(t('liveErr')); return false; }
  if (f.size > LIVE_MAX) { toast(t('liveBig')); return false; }
  const step = 1536 * 1024;
  try {
    for (let at = 0; at < f.size; at += step) {
      toast(t('liveLoad', Math.round((at / f.size) * 100)));
      await invoke('wallpaper_chunk', { data: await readBase64(f.slice(at, at + step)), first: at === 0 });
    }
    await invoke('wallpaper_done');
  } catch (e) { toast(t('liveErr') + ': ' + e); return false; }
  S.settings = { ...S.settings, background: 'live', wallpaper: f.type, wallpaperVer: (S.settings.wallpaperVer || 0) + 1 };
  await call('set_settings', { settings: S.settings });
  toast(t('liveDone'));
  return true;
}

function pickLive(done) {
  const input = el('input', { type: 'file', accept: 'image/gif,image/webp,image/apng,video/mp4,video/webm,.gif,.mp4,.webm,.mov' });
  input.onchange = async () => {
    const f = input.files && input.files[0];
    if (f && await setLive(f) && done) done();
  };
  input.click();
}

// Плитка «Живые обои» в списке фонов: до награды — закрыта.
function liveThumb(cur, use) {
  const won = liveWon();
  if (!won && !xmasSeason()) return null;
  return el('button', { class: 'bgthumb live' + (cur === 'live' ? ' on' : '') + (won ? '' : ' locked'),
    onclick: () => {
      if (!won) toast(t('liveLocked'));
      else if (S.settings.wallpaper && cur !== 'live') use(); // вернуть уже выбранные
      else pickLive(() => { if (panel === 'settings') renderPanel(); });
    } },
  el('span', { class: 'prev', html: won ? icon('play') : GIFT_SVG }), el('span', {}, t('bgLive')));
}

function rewardPanel(box) {
  box.onclick = null;
  box.replaceChildren(el('div', { class: 'sheet narrow reward' },
    el('div', { class: 'biggift', html: GIFT_SVG }),
    el('h2', {}, t('rewardTitle')),
    el('p', { class: 'u' }, t('rewardText')),
    el('div', { class: 'actions' },
      el('button', { class: 'btn accent', onclick: () => pickLive(() => { closePanel(); if (activeTab().url) newTab(); }) }, t('livePick')),
      el('button', { class: 'btn', onclick: closePanel }, t('rewardLater')))));
}
