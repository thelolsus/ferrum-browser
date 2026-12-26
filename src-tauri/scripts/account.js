// Ferrum: кто вошёл в Google — по кнопке аккаунта в шапке страницы (подпись и аватарка).
// Выражение: { signed: true, label, src } | { signed: false } | null (шапки нет или ещё не готова).
// Ничего на странице не меняет и никуда не отправляет.
(function () {
  var host = location.hostname;
  if (location.protocol !== 'https:' || !/(^|\.)google\.(com|[a-z]{2,3})(\.[a-z]{2})?$/.test(host)) return null;
  // Здесь страницы делают сами люди — подделать шапку мог бы кто угодно.
  if (/^(sites|script)\./.test(host)) return null;
  var mail = /[(（]\s*[^()\s]+@[^()\s]+\s*[)）]/;
  function label(e) {
    var own = e.getAttribute('aria-label') || e.getAttribute('title') || '';
    var kid = e.querySelector('[aria-label*="@"], [title*="@"]');
    return mail.test(own) || !kid ? own : kid.getAttribute('aria-label') || kid.getAttribute('title') || '';
  }
  function picture(e) {
    var imgs = e.querySelectorAll('img');
    for (var i = 0; i < imgs.length; i++) if (/^https:/.test(imgs[i].currentSrc || imgs[i].src)) return imgs[i].currentSrc || imgs[i].src;
    var all = [e].concat([].slice.call(e.querySelectorAll('*')));
    for (var j = 0; j < all.length; j++) {
      var m = /url\("?(https:[^")]+)/.exec(getComputedStyle(all[j]).backgroundImage || '');
      if (m) return m[1];
    }
    return '';
  }
  // 1) Ссылка кнопки ведёт на страницу выхода. 2) Кнопка с подписью ровно вида «… Google …: Имя (почта)»
  // (строго — чтобы не принять за неё, например, письмо от Google в почте).
  var strict = /^[^:：]*Google[^:：]*[:：][^:：]+[(（]\s*[^()\s]+@[^()\s]+\s*[)）]\s*$/;
  var found = [].slice.call(document.querySelectorAll('a[href*="SignOutOptions"]'))
    .concat([].slice.call(document.querySelectorAll('a[aria-label*="@"], button[aria-label*="@"], [role="button"][aria-label*="@"]'))
      .filter(function (e) { return strict.test(e.getAttribute('aria-label')); }));
  for (var k = 0; k < found.length; k++) {
    var text = label(found[k]);
    if (/[:：]/.test(text)) return { signed: true, label: text.slice(0, 300), src: picture(found[k]) };
  }
  // Вместо кнопки аккаунта — «Войти»: из аккаунта вышли.
  if (host === 'www.google.com' && document.readyState === 'complete' && !found.length &&
      document.querySelector('a[href^="https://accounts.google.com/ServiceLogin"]')) return { signed: false };
  return null;
})()
