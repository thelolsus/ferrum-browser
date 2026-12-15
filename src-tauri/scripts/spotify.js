// Ferrum: реклама в веб-плеере Spotify. Она звучит внутри самого плеера, поэтому блокировка
// адресов её не ловит. Плеер помечает рекламный ролик — на это время выключаем звук,
// а рекламные блоки на странице прячем. Сам ролик не проматываем: Spotify следит за этим
// и может ограничить аккаунт.
(function () {
  if (location.hostname !== 'open.spotify.com' || window.__ferrumSpotify) return;
  window.__ferrumSpotify = true;

  var css = '[data-testid="scroll-card-ad"], [data-testid*="leaderboard" i], [class*="leaderboard" i], ' +
    '[data-testid*="hpto" i], [class*="home-ads-container"], [class*="desktop-now-playing-view-ads"], ' +
    '[class*="sax-ad"], [id*="leaderboard-ad"] { display: none !important; }';
  (function add() {
    var root = document.head || document.documentElement;
    if (!root) { document.addEventListener('DOMContentLoaded', add, { once: true }); return; }
    var s = document.createElement('style');
    s.textContent = css;
    root.appendChild(s);
  })();

  // Плеер создаёт <audio>/<video> вне страницы — запоминаем их, когда они начинают играть.
  var media = new Set(), ours = new Set();
  var play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    media.add(this);
    var r = play.apply(this, arguments);
    tick();
    return r;
  };

  function isAd() {
    return !!document.querySelector('[data-testid="context-item-info-ad-title"], ' +
      '[data-testid="context-item-info-ad-subtitle"], [data-testid="ad-countdown-timer"]');
  }

  function tick() {
    var ad = isAd();
    document.querySelectorAll('audio, video').forEach(function (m) { media.add(m); });
    media.forEach(function (m) {
      if (ad && !m.muted) { m.muted = true; ours.add(m); }
      // Возвращаем звук только тем, у кого выключили сами.
      else if (!ad && ours.has(m)) { ours.delete(m); m.muted = false; }
    });
  }
  setInterval(tick, 250);
})();
