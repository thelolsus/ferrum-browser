'use strict';
// Снег на стартовой странице. Сугроб внизу — настоящая «куча»: хлопья ложатся на него,
// он растёт, осыпается с крутых мест, его можно разгребать мышью или пальцем.
// Хранится высота снега в столбиках шириной CELL. Вызывает xmas.js.

const CELL = 4;
const PLOW = 24;          // радиус «лопаты» под курсором
const STEEP = CELL * 0.62; // круче — снег осыпается
const RIDGE = 34;         // высота валика, который собирается перед курсором
const BACK_H = 260;       // высота холста дальнего сугроба (он за ёлкой и подарком)
const snow = {
  raf: 0, timer: 0, last: 0, t: 0, acc: 0, n: 0, canvas: null, back: null, w: 0, h: 0,
  hs: new Float32Array(0), // высота снега в каждом столбике
  flakes: [], bits: [], stars: [],
  mean: 0, mouse: null, busy: 0, pale: null, art: null,
};
// Выше не растёт: чем ближе к пределу, тем меньше прибавляет каждая снежинка.
const snowCap = () => Math.min(96, Math.max(44, snow.h * 0.13));

function snowStart() {
  if (snow.raf || !snow.canvas) return;
  snow.last = performance.now();
  snow.raf = requestAnimationFrame(snowFrame);
}
function snowStop() {
  cancelAnimationFrame(snow.raf);
  clearTimeout(snow.timer);
  snow.raf = 0;
  snow.mouse = null;
}

// Высота снега в точке x (между столбиками — плавно).
function snowAt(x) {
  const n = snow.hs.length;
  if (!n) return 0;
  const p = Math.min(n - 1, Math.max(0, x / CELL)), i = Math.floor(p);
  return snow.hs[i] + ((snow.hs[Math.min(n - 1, i + 1)] - snow.hs[i]) * (p - i));
}

// Сколько снега уже лежит, когда страницу открыли впервые.
function firstSnow(x, w) {
  const hill = (at, wide, high) => high * Math.exp(-(((x - at) / wide) ** 2));
  return 18 + 7 * Math.sin(x / 210) + 5 * Math.sin(x / 83 + 1.3) + 2 * Math.sin(x / 31 + 0.6) +
    hill(w * 0.86, 150, 14) + hill(0, 130, 10) + hill(w * 0.36, 120, 6);
}

function snowSize(w, h) {
  if (w === snow.w && h === snow.h) return;
  const n = Math.ceil(w / CELL) + 2, old = snow.hs;
  if (n !== old.length) {
    snow.hs = Float32Array.from({ length: n }, (_, i) => (i < old.length ? old[i] : firstSnow(i * CELL, w)));
  }
  // Окно изменили — хлопья остаются на своих местах относительно него.
  if (snow.w) for (const f of snow.flakes) { f.x *= w / snow.w; f.y *= h / snow.h; }
  snow.w = w;
  snow.h = h;
  snow.stars = Array.from({ length: Math.round(w / 34) }, () => ({ x: Math.random() * w, d: 3 + Math.random() * 40, p: Math.random() * 6.3, s: 0.6 + Math.random() * 1.4 }));
}

function pile(x, amount) {
  const i = Math.round(x / CELL), n = snow.hs.length;
  [1, 4, 6, 4, 1].forEach((k, j) => {
    const at = i + j - 2;
    if (at >= 0 && at < n) snow.hs[at] += (amount * k) / 16 / CELL;
  });
}

// Осыпание: где перепад соседних столбиков слишком велик, снег съезжает вниз. Потом острые
// кочки и вершины округляются, а большие сугробы остаются. Шаги — по времени, не по кадрам.
let bend = new Float32Array(0);
function settle(dt) {
  const hs = snow.hs, n = hs.length;
  snow.acc = Math.min(8, snow.acc + dt * 120);
  for (; snow.acc >= 1; snow.acc--) {
    const flip = Math.floor(snow.acc) % 2;
    for (let k = 0; k < n - 1; k++) {
      const i = flip ? n - 2 - k : k;
      const d = hs[i] - hs[i + 1];
      const m = d > STEEP ? (d - STEEP) * 0.35 : d < -STEEP ? (d + STEEP) * 0.35 : d * (0.002 + 0.02 * (d / STEEP) ** 2);
      hs[i] -= m;
      hs[i + 1] += m;
    }
    if (bend.length !== n) bend = new Float32Array(n);
    for (let i = 1; i < n - 1; i++) bend[i] = hs[i - 1] - 2 * hs[i] + hs[i + 1];
    for (let i = 1; i < n - 1; i++) hs[i] = Math.max(0, hs[i] - 0.05 * (bend[i - 1] - 2 * bend[i] + bend[i + 1]));
  }
}

// Сдвинуть снег от столбика `from` в сторону `dir`. Перед курсором собирается валик не выше
// RIDGE над обычным уровнем; что не поместилось — тонким слоем расходится по сугробу дальше
// (его форма сохраняется), а совсем лишнее рассыпается — снегопад потом восполнит.
function shove(from, dir, amount) {
  const hs = snow.hs, n = hs.length, near = 26, far = 130;
  for (let k = 0; k < near && amount > 0.5; k++) {
    const i = from + dir * k;
    if (i < 0 || i >= n) return;
    const room = Math.max(0, snow.mean + RIDGE * (1 - (k / near) ** 2) - hs[i]) * CELL;
    const put = Math.min(room, k < 9 ? amount / (9 - k) : amount * 0.5);
    hs[i] += put / CELL;
    amount -= put;
  }
  if (amount < 0.5) return;
  for (let k = 0; k < far; k++) {
    const i = from + dir * (k + 4);
    if (i < 0 || i >= n) return;
    hs[i] = Math.max(hs[i], Math.min(snow.mean + RIDGE, hs[i] + (amount * 2 * (1 - k / far)) / far / CELL));
  }
}

// «Лопата»: вынимает снег под кругом у курсора; часть сдвигает вперёд, часть подбрасывает.
function plow(x, y, vx, vy) {
  const hs = snow.hs, n = hs.length;
  const a = Math.max(0, Math.ceil((x - PLOW) / CELL)), b = Math.min(n - 1, Math.floor((x + PLOW) / CELL));
  let taken = 0;
  for (let i = a; i <= b; i++) {
    const dx = i * CELL - x;
    const keep = Math.max(0, snow.h - (y + Math.sqrt(Math.max(0, PLOW * PLOW - dx * dx))));
    if (hs[i] > keep) { taken += (hs[i] - keep) * CELL; hs[i] = keep; }
  }
  if (taken < 1) return;
  const top = snow.h - snowAt(x);
  let fly = taken * Math.min(0.6, Math.hypot(vx, vy) / 1300);
  let push = taken - fly;
  while (fly > 0 && snow.bits.length < 260) {
    const v = Math.min(fly, 10 + Math.random() * 30);
    snow.bits.push({ x: x + (Math.random() - 0.5) * PLOW * 1.6, y: Math.min(top, y) - Math.random() * 8, v, r: 0.8 + Math.sqrt(v) / 3.2,
      vx: vx * (0.25 + Math.random() * 0.35) + (Math.random() - 0.5) * 130, vy: Math.max(-330, Math.min(0, vy) * 0.2 - 60 - Math.random() * 190) });
    fly -= v;
  }
  push += Math.max(0, fly);
  // Сдвинутый снег ложится валиком перед «лопатой» (или по обе стороны, если нажали сверху).
  const right = Math.abs(vx) < 60 ? 0.5 : vx > 0 ? 1 : 0;
  shove(b + 1, 1, push * right);
  shove(a - 1, -1, push * (1 - right));
}

// ------------------------------------------------------------ мышь и палец
function snowPointer(cx, cy, press) {
  if (!snow.raf || !snow.canvas || panel) { snow.mouse = null; return; }
  const r = snow.canvas.getBoundingClientRect();
  const now = performance.now(), x = cx - r.left, y = cy - r.top, m = snow.mouse;
  if (!m || now - m.at > 120 || press) snow.mouse = { x, y, vx: 0, vy: 0, at: now };
  else {
    const dt = Math.max(0.004, (now - m.at) / 1000), lim = (v) => Math.max(-2400, Math.min(2400, v));
    const vx = lim((x - m.x) / dt), vy = lim((y - m.y) / dt);
    // Быстрое движение проходим по шагам, чтобы не перепрыгивать через снег.
    if (Math.max(y, m.y) + PLOW > snow.h - 160) {
      const steps = Math.min(40, Math.ceil(Math.hypot(x - m.x, y - m.y) / 10));
      for (let i = 1; i <= steps; i++) plow(m.x + ((x - m.x) * i) / steps, m.y + ((y - m.y) * i) / steps, vx, vy);
    }
    snow.mouse = { x, y, vx, vy, at: now };
  }
  // Щелчок по снегу — всплеск.
  if (press && y > snow.h - snowAt(x) - 6) plow(x, y, 0, -900);
  if (y > snow.h - 170) snow.busy = now + 1500;
}
document.addEventListener('mousemove', (e) => snowPointer(e.clientX, e.clientY, false), { passive: true });
document.addEventListener('mousedown', (e) => snowPointer(e.clientX, e.clientY, true), { passive: true });
for (const ev of ['touchstart', 'touchmove']) {
  document.addEventListener(ev, (e) => { const p = e.touches[0]; if (p) snowPointer(p.clientX, p.clientY, ev === 'touchstart'); }, { passive: true });
}

// ------------------------------------------------------------ рисование
function snowArt(pale) {
  const make = (draw) => { const c = document.createElement('canvas'); c.width = c.height = 48; const g = c.getContext('2d'); g.translate(24, 24); draw(g); return c; };
  const rgb = pale ? '126,163,208' : '255,255,255';
  const soft = make((g) => {
    const f = g.createRadialGradient(0, 0, 0, 0, 0, 23);
    f.addColorStop(0, `rgba(${rgb},1)`);
    f.addColorStop(0.45, `rgba(${rgb},.85)`);
    f.addColorStop(1, `rgba(${rgb},0)`);
    g.fillStyle = f;
    g.fillRect(-24, -24, 48, 48);
  });
  const star = make((g) => {
    g.strokeStyle = `rgb(${rgb})`;
    g.lineWidth = 2.4;
    g.lineCap = 'round';
    for (let i = 0; i < 6; i++) {
      g.beginPath();
      g.moveTo(0, 0); g.lineTo(0, -20);
      g.moveTo(0, -12); g.lineTo(-6, -18);
      g.moveTo(0, -12); g.lineTo(6, -18);
      g.stroke();
      g.rotate(Math.PI / 3);
    }
  });
  return { soft, star };
}

function newFlake(top) {
  // Крупных мало, мелких (дальних) много.
  const r = 1.2 + Math.random() ** 2.2 * 4;
  return { x: Math.random() * snow.w, y: top ? -8 - Math.random() * 30 : Math.random() * snow.h, r, p: Math.random() * 6.3, a: Math.random() * 6.3, gx: 0, gy: 0 };
}

function hillPath(g, height) {
  const n = snow.hs.length, h = snow.h;
  g.beginPath();
  g.moveTo(-CELL, h + 2);
  g.lineTo(-CELL, h - height(0));
  for (let i = 0; i < n - 1; i++) {
    const y1 = h - height(i), y2 = h - height(i + 1);
    g.quadraticCurveTo(i * CELL, y1, (i + 0.5) * CELL, (y1 + y2) / 2);
  }
  g.lineTo(n * CELL, h - height(n - 1));
}

// Холст под размер элемента с учётом масштаба экрана; начало координат — как у переднего.
function snowCtx(c, w, h, top) {
  const k = devicePixelRatio || 1;
  if (c.width !== Math.round(w * k) || c.height !== Math.round(h * k)) {
    c.width = Math.round(w * k);
    c.height = Math.round(h * k);
  }
  const g = c.getContext('2d');
  g.setTransform(k, 0, 0, k, 0, -top * k);
  g.clearRect(0, top, w, h);
  return g;
}

// Дальний сугроб — глубина: повторяет ближний, но плавнее и темнее.
function drawFar(g) {
  const { hs, h, pale } = snow, n = hs.length, at = (i) => hs[Math.min(n - 1, Math.max(0, i))];
  hillPath(g, (i) => Math.min(BACK_H - 12, (at(i + 9) + at(i + 24) + at(i - 14) + at(i - 32)) * 0.25 + 12 + 5 * Math.sin(i / 23)));
  g.lineTo(n * CELL, h + 2);
  g.closePath();
  const f = g.createLinearGradient(0, h - 90, 0, h);
  f.addColorStop(0, pale ? '#c9dbf0' : '#6f86b0');
  f.addColorStop(1, pale ? '#b4cbe8' : '#4d6189');
  g.fillStyle = f;
  g.fill();
}

function drawHill(g) {
  const { hs, w, h, pale } = snow, n = hs.length;
  let high = 0;
  for (let i = 0; i < n; i++) if (hs[i] > high) high = hs[i];
  hillPath(g, (i) => hs[i]);
  g.lineTo(n * CELL, h + 2);
  g.closePath();
  const f = g.createLinearGradient(0, h - high, 0, h);
  f.addColorStop(0, pale ? '#ffffff' : '#fbfdff');
  f.addColorStop(0.5, pale ? '#e9f1fb' : '#dde8f7');
  f.addColorStop(1, pale ? '#c3d7ef' : '#a9bfdf');
  g.fillStyle = f;
  g.fill();
  // Светлая кромка сверху и мягкая тень под ней.
  g.save();
  g.clip();
  g.translate(0, 5);
  hillPath(g, (i) => hs[i]);
  g.strokeStyle = 'rgba(120,150,200,.16)';
  g.lineWidth = 7;
  g.stroke();
  g.restore();
  hillPath(g, (i) => hs[i]);
  g.strokeStyle = pale ? 'rgba(120,158,205,.45)' : 'rgba(255,255,255,.9)';
  g.lineWidth = pale ? 1 : 1.5;
  g.stroke();
  // Искры.
  g.fillStyle = pale ? '#8fb4e2' : '#ffffff';
  for (const s of snow.stars) {
    const a = Math.sin(snow.t * s.s + s.p) ** 9, y = h - snowAt(s.x) + s.d;
    if (a < 0.08 || y > h - 1 || s.x > w) continue;
    const k = 0.8 + a * 1.9;
    g.globalAlpha = a;
    g.beginPath();
    g.moveTo(s.x, y - k * 2); g.lineTo(s.x + k * 0.5, y - k * 0.5); g.lineTo(s.x + k * 2, y); g.lineTo(s.x + k * 0.5, y + k * 0.5);
    g.lineTo(s.x, y + k * 2); g.lineTo(s.x - k * 0.5, y + k * 0.5); g.lineTo(s.x - k * 2, y); g.lineTo(s.x - k * 0.5, y - k * 0.5);
    g.fill();
  }
  g.globalAlpha = 1;
}

function snowMove(dt, now) {
  const { hs, w, h, mouse } = snow;
  const wind = Math.sin(snow.t * 0.13) * 13 + Math.sin(snow.t * 0.047 + 1) * 9;
  let sum = 0;
  for (let i = 0; i < hs.length; i++) sum += hs[i];
  snow.mean = sum / (hs.length || 1);
  const room = Math.max(0, 1 - snow.mean / snowCap());

  const want = Math.min(170, Math.round((w * h) / 7500));
  while (snow.flakes.length < want) snow.flakes.push(newFlake(false));
  snow.flakes.length = want;
  for (let i = 0; i < snow.flakes.length; i++) {
    const f = snow.flakes[i];
    // Быстрый курсор поднимает ветер вокруг себя.
    if (mouse && now - mouse.at < 90) {
      const dx = f.x - mouse.x, dy = f.y - mouse.y, d = dx * dx + dy * dy;
      if (d < 12000) { const k = (1 - d / 12000) * dt * 5; f.gx += mouse.vx * k * 0.5; f.gy += mouse.vy * k * 0.5; }
    }
    f.gx *= 1 - 1.8 * dt;
    f.gy *= 1 - 1.8 * dt;
    f.p += dt * 0.9;
    f.a += dt * (0.3 + f.r * 0.12);
    f.x += (wind * (0.4 + f.r * 0.22) + Math.sin(f.p) * 11 + f.gx) * dt;
    f.y += (15 + f.r * 13 + f.gy) * dt;
    if (f.x < -12) f.x = w + 10; else if (f.x > w + 12) f.x = -10;
    if (f.y > h - snowAt(f.x) + 1) {
      pile(f.x, f.r * f.r * 9 * room);
      snow.flakes[i] = newFlake(true);
    }
  }

  for (let i = snow.bits.length - 1; i >= 0; i--) {
    const b = snow.bits[i];
    b.vy += 820 * dt;
    b.vx *= 1 - 1.1 * dt;
    b.x += b.vx * dt;
    b.y += b.vy * dt;
    if (b.vy > 0 && b.y > h - snowAt(b.x)) { pile(b.x, b.v); snow.bits.splice(i, 1); }
    else if (b.x < -20 || b.x > w + 20) snow.bits.splice(i, 1);
  }
  settle(dt);
}

// Обычно хватает ~30 кадров в секунду: между ними спим по таймеру, а не будим движок на каждый
// кадр монитора. Пока снег разгребают — плавно, на полной частоте.
function snowFrame(now) {
  const lively = now < snow.busy || snow.bits.length > 0;
  if (lively) snow.raf = requestAnimationFrame(snowFrame);
  else snow.timer = setTimeout(() => { snow.raf = requestAnimationFrame(snowFrame); }, 26);
  const dt = Math.min(0.06, Math.max(0, now - snow.last) / 1000);
  snow.last = now;
  snow.t += dt;
  const c = snow.canvas, k = devicePixelRatio || 1;
  const w = c.clientWidth, h = c.clientHeight;
  if (!w || !h) return;
  const resized = w !== snow.w || h !== snow.h || snow.back.width === 300;
  snowSize(w, h);
  // На светлом фоне белый снег не виден — делаем его голубоватым.
  const pale = document.documentElement.classList.contains('light') && !$('#start').classList.contains('colored');
  if (pale !== snow.pale) { snow.pale = pale; snow.art = snowArt(pale); snow.n = 0; }
  snowMove(dt, now);

  // Дальний сугроб меняется медленно — перерисовываем его изредка.
  if (lively || resized || snow.n++ % 20 === 0) drawFar(snowCtx(snow.back, w, BACK_H, h - BACK_H));
  const g = snowCtx(c, w, h, 0);
  for (const f of snow.flakes) {
    g.globalAlpha = Math.min(1, 0.3 + f.r * 0.17);
    if (f.r > 3.8) {
      const s = f.r * 3.3;
      g.translate(f.x, f.y);
      g.rotate(f.a);
      g.drawImage(snow.art.star, -s / 2, -s / 2, s, s);
      g.setTransform(k, 0, 0, k, 0, 0);
    } else {
      const s = f.r * 2.6;
      g.drawImage(snow.art.soft, f.x - s / 2, f.y - s / 2, s, s);
    }
  }
  g.globalAlpha = 1;
  drawHill(g);
  g.fillStyle = pale ? '#dbe8f7' : '#f4f8ff';
  for (const b of snow.bits) {
    g.beginPath();
    g.arc(b.x, b.y, b.r, 0, 6.3);
    g.fill();
  }

  // Подарок лежит в сугробе: поднимается со снегом и опускается, если его откопать.
  const gift = $('#xmas .gift0');
  if (gift) gift.style.transform = `translateY(${-Math.round(Math.max(0, snowAt(gift.offsetLeft + 17) - 20))}px)`;
}
