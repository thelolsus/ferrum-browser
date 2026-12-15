// Ferrum: сайты не должны замечать блокировщик рекламы.
// 1) Заглушки рекламных API (AdSense, Google Publisher Tag, FuckAdBlock/BlockAdBlock):
//    сайт видит, что «реклама загрузилась», и не показывает окно «выключите блокировщик».
// 2) Если такое окно всё же появилось — убираем его и возвращаем прокрутку страницы.
(function () {
  if (window.__ferrumAntiAdblock) return;
  window.__ferrumAntiAdblock = true;
  var noop = function () {};

  // --- AdSense: (adsbygoogle = window.adsbygoogle || []).push({})
  try {
    var ads = [];
    ads.loaded = true;
    ads.push = function () { return 0; };
    if (!window.adsbygoogle || !window.adsbygoogle.loaded) window.adsbygoogle = ads;
  } catch (e) {}

  // --- Google Publisher Tag: googletag.cmd.push(fn) выполняется сразу, методы ничего не делают.
  try {
    var slot = {};
    ['addService', 'clearCategoryExclusions', 'clearTargeting', 'defineSizeMapping', 'setCategoryExclusion',
      'setClickUrl', 'setCollapseEmptyDiv', 'setConfig', 'setForceSafeFrame', 'setSafeFrameConfig',
      'setTargeting', 'updateTargetingFromMap'].forEach(function (m) { slot[m] = function () { return slot; }; });
    slot.getAdUnitPath = function () { return ''; };
    slot.getSlotElementId = function () { return ''; };
    slot.getTargeting = function () { return []; };
    slot.getTargetingKeys = function () { return []; };
    slot.getResponseInformation = function () { return null; };
    var pubads = {};
    ['addEventListener', 'removeEventListener', 'clear', 'clearCategoryExclusions', 'clearTagForChildDirectedTreatment',
      'clearTargeting', 'collapseEmptyDivs', 'defineOutOfPagePassback', 'definePassback', 'disableInitialLoad',
      'display', 'enableAsyncRendering', 'enableLazyLoad', 'enableSingleRequest', 'enableSyncRendering',
      'enableVideoAds', 'refresh', 'set', 'setCategoryExclusion', 'setCentering', 'setCookieOptions',
      'setForceSafeFrame', 'setLocation', 'setPrivacySettings', 'setPublisherProvidedId', 'setRequestNonPersonalizedAds',
      'setSafeFrameConfig', 'setTagForChildDirectedTreatment', 'setTargeting', 'setVideoContent', 'updateCorrelator'
    ].forEach(function (m) { pubads[m] = function () { return pubads; }; });
    pubads.get = function () { return null; };
    pubads.getAttributeKeys = function () { return []; };
    pubads.getSlots = function () { return []; };
    pubads.getTargeting = function () { return []; };
    pubads.getTargetingKeys = function () { return []; };
    pubads.isInitialLoadDisabled = function () { return false; };
    var sizeMapping = { addSize: function () { return sizeMapping; }, build: function () { return []; } };
    var run = function (fn) { try { if (typeof fn === 'function') fn(); } catch (e) {} return 1; };
    var gt = window.googletag || {};
    var queued = Array.isArray(gt.cmd) ? gt.cmd.slice() : [];
    gt.apiReady = true;
    gt.pubadsReady = true;
    gt.cmd = { push: function () { for (var i = 0; i < arguments.length; i++) run(arguments[i]); return 1; } };
    gt.pubads = function () { return pubads; };
    gt.defineSlot = function () { return slot; };
    gt.defineOutOfPageSlot = function () { return slot; };
    gt.sizeMapping = function () { return sizeMapping; };
    gt.companionAds = function () { return { addEventListener: noop, setRefreshUnfilledSlots: noop }; };
    gt.content = function () { return { addEventListener: noop, setContent: noop }; };
    gt.enableServices = noop;
    gt.display = noop;
    gt.destroySlots = function () { return true; };
    gt.disablePublisherConsole = noop;
    gt.openConsole = noop;
    gt.setAdIframeTitle = noop;
    gt.setConfig = noop;
    gt.getVersion = function () { return '2'; };
    window.googletag = gt;
    queued.forEach(run);
  } catch (e) {}

  // --- FuckAdBlock / BlockAdBlock и похожие: «блокировщик не найден».
  try {
    var Fab = function () {};
    Fab.prototype.check = function () { return true; };
    Fab.prototype.clearEvent = noop;
    Fab.prototype.emitEvent = function () { return this; };
    Fab.prototype.on = function (detected, fn) { if (!detected && typeof fn === 'function') setTimeout(fn, 1); return this; };
    Fab.prototype.onDetected = function () { return this; };
    Fab.prototype.onNotDetected = function (fn) { if (typeof fn === 'function') setTimeout(fn, 1); return this; };
    Fab.prototype.setOption = function () { return this; };
    Fab.prototype.options = { set: noop, get: noop };
    var fab = new Fab();
    ['FuckAdBlock', 'BlockAdBlock', 'SniffAdBlock'].forEach(function (n) {
      Object.defineProperty(window, n, { get: function () { return Fab; }, set: noop, configurable: true });
    });
    ['fuckAdBlock', 'blockAdBlock', 'sniffAdBlock'].forEach(function (n) {
      Object.defineProperty(window, n, { get: function () { return fab; }, set: noop, configurable: true });
    });
    window.canRunAds = true;
    window.isAdBlockActive = false;
  } catch (e) {}

  // --- Окна «у вас блокировщик рекламы, выключите его».
  var RE = /\bad\s?-?block|ad blocker|adblocker|disable your ad|whitelist (our|this)|turn off your ad|werbeblocker|bloqueador de anuncios|bloqueur de pub|blokad[ęa] reklam|блокировщик(а|ом|и)? рекламы|блокувальник(а|ом|и)? реклам|відключіть блокувальник|отключите блокировщик|блокировщик|блокувальник/i;

  function bigOverlay(el, cs) {
    if (cs.position !== 'fixed' && cs.position !== 'absolute' && cs.position !== 'sticky') return false;
    var r = el.getBoundingClientRect();
    return r.width * r.height > 0.15 * innerWidth * innerHeight || parseInt(cs.zIndex, 10) > 999;
  }

  function unlockScroll() {
    [document.documentElement, document.body].forEach(function (n) {
      if (!n) return;
      var cs = getComputedStyle(n);
      if (cs.overflow === 'hidden' || cs.overflowY === 'hidden') n.style.setProperty('overflow', 'auto', 'important');
      if (n === document.body && cs.position === 'fixed') n.style.setProperty('position', 'static', 'important');
    });
    // Некоторые сайты размывают страницу под окном.
    var kids = document.body ? document.body.children : [];
    for (var i = 0; i < kids.length; i++) {
      var f = getComputedStyle(kids[i]).filter;
      if (f && f.indexOf('blur') >= 0) kids[i].style.setProperty('filter', 'none', 'important');
    }
  }

  // Пустые полупрозрачные «подложки» на весь экран, оставшиеся от окна.
  function removeBackdrops() {
    var kids = document.body ? document.body.children : [];
    for (var i = kids.length - 1; i >= 0; i--) {
      var el = kids[i], cs = getComputedStyle(el);
      if (cs.position !== 'fixed' || (el.innerText || '').trim()) continue;
      var r = el.getBoundingClientRect();
      if (r.width >= innerWidth * 0.9 && r.height >= innerHeight * 0.9 && parseInt(cs.zIndex, 10) > 100) el.remove();
    }
  }

  function scan() {
    if (!document.body) return;
    var list = document.querySelectorAll('body > *, body > * > *, [role="dialog"], [aria-modal="true"], dialog[open], .fc-ab-root');
    var removed = false;
    for (var i = 0; i < list.length; i++) {
      var el = list[i];
      if (!el.isConnected || el.tagName === 'SCRIPT' || el.tagName === 'STYLE') continue;
      var cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden') continue;
      var dialogish = el.matches('[role="dialog"], [aria-modal="true"], dialog, .fc-ab-root');
      if (!dialogish && !bigOverlay(el, cs)) continue;
      var text = (el.innerText || '').slice(0, 2000);
      if (text.length > 1500 || !RE.test(text)) continue;
      el.remove();
      removed = true;
    }
    if (removed) { removeBackdrops(); unlockScroll(); }
  }

  var pending = false;
  function later() {
    if (pending) return;
    pending = true;
    setTimeout(function () { pending = false; scan(); }, 150);
  }
  function start() {
    scan();
    new MutationObserver(later).observe(document.body || document.documentElement, { childList: true });
    var n = 0;
    var t = setInterval(function () { scan(); if (++n > 30) clearInterval(t); }, 1000);
  }
  if (document.body) start();
  else document.addEventListener('DOMContentLoaded', start, { once: true });
})();
