// Ferrum: прячет рекламные блоки и пропускает рекламу в YouTube.
(function () {
  if (window.__ferrumCosmetic) return;
  window.__ferrumCosmetic = true;

  var css = [
    // .adsbygoogle не прячем: сайты проверяют этот блок, чтобы заметить блокировщик.
    '[id^="google_ads_iframe"]', '[id^="div-gpt-ad"]',
    '[data-google-query-id]', 'iframe[src*="doubleclick.net"]', 'iframe[src*="googlesyndication.com"]',
    'iframe[id^="google_ads"]', 'amp-ad', 'amp-embed[type="taboola"]', '[id^="taboola-"]',
    '.trc_related_container', '.OUTBRAIN', '.ob-widget', '[data-widget-src*="outbrain"]', '.mgbox',
    '[id^="adfox_"]', '[id^="yandex_rtb"]', '[id^="yandex_ad"]', '[id^="admixer"]',
    // YouTube (компьютер и мобильный сайт)
    'ytd-ad-slot-renderer', 'ytd-in-feed-ad-layout-renderer', 'ytd-promoted-sparkles-web-renderer',
    'ytd-promoted-video-renderer', 'ytd-display-ad-renderer', 'ytd-banner-promo-renderer',
    'ytd-statement-banner-renderer', '#masthead-ad', '#player-ads', 'ytd-merch-shelf-renderer',
    'ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"]',
    '.ytp-ad-overlay-container', '.ytp-ad-image-overlay', '.ytp-featured-product',
    'ytm-promoted-sparkles-web-renderer', 'ytm-companion-slot', 'ytm-companion-ad-renderer',
    'ad-slot-renderer', 'ytm-promoted-video-renderer', 'ytd-enforcement-message-view-model',
    'tp-yt-paper-dialog:has(ytd-enforcement-message-view-model)'
  ].join(',\n') + ' { display: none !important; }';

  function addStyle() {
    var root = document.head || document.documentElement;
    if (!root) return false;
    var s = document.createElement('style');
    s.setAttribute('data-ferrum', 'ads');
    s.textContent = css;
    root.appendChild(s);
    return true;
  }
  if (!addStyle()) document.addEventListener('DOMContentLoaded', addStyle, { once: true });

  // --- YouTube: реклама пропускается сразу. Как только плеер помечен «реклама» (класс
  // ad-showing) или рекламный ролик узнал свою длину, он проматывается в конец без звука,
  // а «Пропустить» нажимается сам. Картинку рекламы прячем, чтобы её не было видно и на миг.
  if (!/(^|\.)youtube\.com$/.test(location.hostname) || window.top !== window) return;
  var adCss = '.ad-showing video, .ad-interrupting video, .ad-showing .ytp-ad-player-overlay-layout,' +
    '.ad-showing .ytp-ad-module, .ad-showing .video-ads { opacity: 0 !important; }';
  function addAdStyle() {
    var root = document.head || document.documentElement;
    if (!root) return false;
    var st = document.createElement('style');
    st.setAttribute('data-ferrum', 'yt-ads');
    st.textContent = adCss;
    root.appendChild(st);
    return true;
  }
  if (!addAdStyle()) document.addEventListener('DOMContentLoaded', addAdStyle, { once: true });

  var SKIP = '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, ' +
    '.ytp-ad-skip-button-slot button, .ytp-ad-skip-button-container button, [id^="skip-button"] button';
  var inAd = false, savedMuted = false, savedRate = 1;
  var lastWall = null, wallAt = 0, userAt = 0;
  ['pointerdown', 'keydown'].forEach(function (ev) {
    document.addEventListener(ev, function (e) { if (e.isTrusted) userAt = Date.now(); }, true);
  });

  function adShowing() {
    return document.querySelector('.ad-showing, .ad-interrupting');
  }
  function kick() {
    var showing = adShowing();
    var video = document.querySelector('#movie_player video, video.html5-main-video, video');
    var skip = document.querySelectorAll(SKIP);
    for (var i = 0; i < skip.length; i++) skip[i].click();
    // Класс «реклама» может на миг задержаться после неё: перематываем, только если на экране
    // интерфейс рекламы или ролик короткий, чтобы не промотать само видео.
    var adUi = document.querySelector('.ytp-ad-player-overlay-layout, .ytp-ad-player-overlay, ' +
      '.ytp-ad-text, .ytp-ad-preview-container, .video-ads.ytp-ad-module > *');
    if (showing && video && (adUi || video.duration < 120)) {
      if (!inAd) { inAd = true; savedMuted = video.muted; savedRate = video.playbackRate || 1; }
      video.muted = true;
      video.playbackRate = 16;
      // Перематываем только по уже загруженному: YouTube догружает ролик кусками (MSE),
      // и прыжок дальше загруженного (например, сразу в конец) намертво вешает плеер —
      // бесконечная загрузка. Остаток рекламы проскакивает на скорости 16×.
      var end = 0;
      for (var b = 0; b < video.buffered.length; b++) {
        if (video.buffered.start(b) <= video.currentTime + 0.5) end = Math.max(end, video.buffered.end(b));
      }
      if (end > 0 && video.currentTime < end - 0.3) {
        video.currentTime = end - 0.1;
      } else if (end > 0 && video.currentTime > end + 0.5 && video.readyState < 3) {
        video.currentTime = end - 0.1; // уже застряли за загруженным — возвращаемся
      }
      if (video.paused) video.play().catch(function () {});
    } else if (inAd) {
      inAd = false;
      if (video) { video.muted = savedMuted; video.playbackRate = savedRate; }
    }
    // Окно «блокировщики рекламы запрещены» прячется стилями; продолжаем видео, если оно встало.
    // Только сразу после появления окна и пока человек сам ничего не нажал: скрытое окно остаётся
    // на странице, и иначе видео нельзя было бы поставить на паузу.
    var wall = document.querySelector('ytd-enforcement-message-view-model');
    if (wall !== lastWall) { lastWall = wall; wallAt = wall ? Date.now() : 0; }
    if (wall && Date.now() - wallAt < 3000 && userAt < wallAt && video && video.paused && !showing) {
      video.play().catch(function () {});
    }
  }

  // Мгновенная реакция: на смену класса плеера (ad-showing) и на события самого ролика.
  var watched = null;
  var mo = new MutationObserver(kick);
  function watchPlayer() {
    var p = document.getElementById('movie_player') || document.querySelector('.html5-video-player');
    if (p && p !== watched) {
      mo.disconnect();
      mo.observe(p, { attributes: true, attributeFilter: ['class'] });
      watched = p;
      kick();
    }
  }
  ['loadedmetadata', 'durationchange', 'playing', 'timeupdate'].forEach(function (ev) {
    document.addEventListener(ev, function (e) {
      if (e.target && e.target.tagName === 'VIDEO' && (inAd || adShowing())) kick();
    }, true);
  });
  watchPlayer();
  setInterval(function () { watchPlayer(); kick(); }, 250);
})();