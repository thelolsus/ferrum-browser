// Ferrum: кнопка «плавающее окно» на видео. Навели мышь на ролик — сверху по центру появляется
// значок, нажали — видео уходит в окно поверх всех окон, ещё раз — возвращается.
// Нажатие происходит на самой странице, поэтому браузер разрешает Picture-in-Picture
// и во встроенных плеерах (фреймах).
(function () {
  if (window.__ferrumPip || !document.pictureInPictureEnabled) return;
  window.__ferrumPip = true;
  var LABEL = { uk: 'Плаваюче вікно', ru: 'Плавающее окно', en: 'Floating window' };
  var label = LABEL[(navigator.language || 'en').slice(0, 2)] || LABEL.en;
  var host = null, btn = null, video = null, hideTimer = 0, last = 0;

  // Без innerHTML и <style>: YouTube и другие сайты запрещают их правилами безопасности (CSP).
  function build() {
    host = document.createElement('div');
    var root = host.attachShadow({ mode: 'closed' });
    var hs = host.style;
    hs.setProperty('all', 'initial', 'important');
    hs.setProperty('position', 'fixed', 'important');
    hs.setProperty('z-index', '2147483647', 'important');
    hs.setProperty('display', 'none', 'important');
    btn = document.createElement('button');
    btn.type = 'button';
    btn.title = label;
    btn.setAttribute('aria-label', label);
    btn.style.cssText = 'all:initial;display:grid;place-items:center;width:46px;height:36px;border-radius:12px;' +
      'background:rgba(20,18,16,.78);color:#fff;cursor:pointer;box-shadow:0 2px 12px rgba(0,0,0,.4);transition:background .15s';
    var NS = 'http://www.w3.org/2000/svg';
    var svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('width', '24');
    svg.setAttribute('height', '24');
    [[2.5, 4.5, 19, 15, 2, 'none', 'currentColor'], [11.5, 11, 7.5, 5.5, 1, 'currentColor', 'none']].forEach(function (r) {
      var e = document.createElementNS(NS, 'rect');
      ['x', 'y', 'width', 'height', 'rx', 'fill', 'stroke'].forEach(function (n, i) { e.setAttribute(n, r[i]); });
      e.setAttribute('stroke-width', '2');
      svg.appendChild(e);
    });
    btn.appendChild(svg);
    btn.addEventListener('mouseenter', function () { btn.style.background = '#e8662a'; });
    btn.addEventListener('mouseleave', function () { btn.style.background = 'rgba(20,18,16,.78)'; });
    btn.addEventListener('click', toggle);
    // Плеер под кнопкой не должен принять нажатие за паузу или двойной щелчок.
    ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'dblclick'].forEach(function (ev) {
      host.addEventListener(ev, function (e) { e.stopPropagation(); });
    });
    root.appendChild(btn);
  }

  function toggle(e) {
    if (!e.isTrusted || !video) return;
    e.preventDefault();
    var v = video;
    if (document.pictureInPictureElement === v) {
      document.exitPictureInPicture().catch(function () {});
    } else {
      v.removeAttribute('disablepictureinpicture');
      v.requestPictureInPicture().catch(function () {});
    }
    hide();
  }

  function hide() {
    clearTimeout(hideTimer);
    if (host) host.style.setProperty('display', 'none', 'important');
    video = null;
  }

  function suitable(v, r) {
    if (r.width < 300 || r.height < 160 || v.readyState < 1) return false;
    // Не ролики: немые фоновые заставки и превью на YouTube.
    if (v.loop && v.muted && !v.controls) return false;
    return !v.closest('ytd-video-preview, #inline-preview-player');
  }

  function find(x, y) {
    var list = document.querySelectorAll('video'), best = null, area = 0;
    for (var i = 0; i < list.length; i++) {
      var r = list[i].getBoundingClientRect();
      if (x < r.left || x > r.right || y < r.top || y > r.bottom || !suitable(list[i], r)) continue;
      if (r.width * r.height > area) { area = r.width * r.height; best = list[i]; }
    }
    return best;
  }

  document.addEventListener('mousemove', function (e) {
    if (host && e.target === host) { clearTimeout(hideTimer); return; }
    var now = Date.now();
    if (now - last < 80) return;
    last = now;
    var v = document.fullscreenElement ? null : find(e.clientX, e.clientY);
    if (!v) { if (video) hide(); return; }
    if (!host) build();
    if (!host.isConnected) document.documentElement.appendChild(host);
    video = v;
    var r = v.getBoundingClientRect();
    host.style.setProperty('left', Math.round(r.left + r.width / 2 - 23) + 'px', 'important');
    host.style.setProperty('top', Math.round(Math.max(r.top, 0) + 12) + 'px', 'important');
    host.style.setProperty('display', 'block', 'important');
    clearTimeout(hideTimer);
    hideTimer = setTimeout(hide, 2500);
  }, true);
  document.documentElement && document.addEventListener('mouseleave', hide);
  document.addEventListener('fullscreenchange', hide);
  window.addEventListener('scroll', hide, true);
})();
