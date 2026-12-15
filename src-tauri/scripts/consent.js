// Ferrum: окна «мы используем cookie». Сначала пытаемся нажать «Отклонить», иначе просто прячем.
(function () {
  if (window.__ferrumConsent) return;
  window.__ferrumConsent = true;

  // Известные платформы согласия (CMP).
  var banners = [
    '#onetrust-banner-sdk', '#onetrust-consent-sdk', '.onetrust-pc-dark-filter',
    '#CybotCookiebotDialog', '#CybotCookiebotDialogBodyUnderlay', '#usercentrics-root',
    '#usercentrics-cmp-ui', '#didomi-host', '#qc-cmp2-container', '.qc-cmp2-container',
    '#truste-consent-track', '.truste_box_overlay', '[id^="sp_message_container_"]',
    '.fc-consent-root', '#cmpbox', '#cmpbox2', '#cmpwrapper', '.cc-window', '.cc-banner',
    '#cookie-law-info-bar', '.cli-modal-backdrop', '.cky-consent-container', '.cky-overlay',
    '#gdpr-cookie-message', '#moove_gdpr_cookie_info_bar', '.cmplz-cookiebanner',
    '#BorlabsCookieBox', '#iubenda-cs-banner', '.klaro', '#cookiescript_injected',
    '.osano-cm-window', '#cookie-notice', '#cookie-banner', '#cookieBanner', '#cookie-consent',
    '.cookie-consent', '.cookie-banner', '.cookies-banner', '#cookies-banner',
    'ytd-consent-bump-v2-lightbox', 'tp-yt-iron-overlay-backdrop.opened'
  ];
  // Кнопки «Отклонить» / «Только необходимые» у этих платформ.
  var rejectButtons = [
    '#onetrust-reject-all-handler', '#CybotCookiebotDialogBodyButtonDecline',
    '#didomi-notice-disagree-button', '.didomi-continue-without-agreeing',
    '[data-testid="uc-deny-all-button"]', '.qc-cmp2-summary-buttons button[mode="secondary"]',
    '.fc-cta-do-not-consent', '.cky-btn-reject', '.cmplz-deny', '#truste-consent-required',
    '.osano-cm-denyAll', '.iubenda-cs-reject-btn', '#cookie_action_close_header_reject',
    '.cc-deny', '.sp_choice_type_REJECT_ALL'
  ];
  var rejectText = /^\s*(reject( all)?|decline( all)?|deny( all)?|refuse( all)?|only (necessary|essential)|necessary only|use necessary cookies only|continue without (accepting|agreeing)|відхилити( все)?|відмовитися|лише необхідні|тільки необхідні|отклонить( все)?|только необходимые|alle ablehnen|ablehnen|tout refuser|refuser|rechazar todo|rifiuta tutto|odrzuć wszystkie)\s*$/i;
  // Только явное упоминание cookie: иначе «Отклонить» нажималось бы и в обычных окнах
  // с условиями или доступом к аккаунту, где просто есть слова «политика конфиденциальности».
  var cookieWords = /cookie|куки|кукі|gdpr/i;

  var css = banners.join(',\n') + ' { display: none !important; }';
  function addStyle() {
    var root = document.head || document.documentElement;
    if (!root) return false;
    var s = document.createElement('style');
    s.setAttribute('data-ferrum', 'consent');
    s.textContent = css;
    root.appendChild(s);
    return true;
  }
  if (!addStyle()) document.addEventListener('DOMContentLoaded', addStyle, { once: true });

  function visible(el) {
    if (!el || !el.getClientRects().length) return false;
    var st = getComputedStyle(el);
    return st.visibility !== 'hidden' && st.display !== 'none';
  }

  // Ищем и в теневом DOM Usercentrics (кнопки у него спрятаны там).
  function queryDeep(selector) {
    var out = Array.prototype.slice.call(document.querySelectorAll(selector));
    var uc = document.querySelector('#usercentrics-root, #usercentrics-cmp-ui');
    if (uc && uc.shadowRoot) out = out.concat(Array.prototype.slice.call(uc.shadowRoot.querySelectorAll(selector)));
    return out;
  }

  var clicked = false;
  function tryReject() {
    if (clicked || !document.body) return;
    // 1) кнопки известных платформ
    for (var i = 0; i < rejectButtons.length; i++) {
      var found = queryDeep(rejectButtons[i]);
      for (var j = 0; j < found.length; j++) {
        if (found[j].offsetParent !== null || found[j].getClientRects().length) { found[j].click(); clicked = true; unlock(); return; }
      }
    }
    // 2) страницы согласия Google/YouTube и любые окна со словом cookie: кнопка с текстом «Отклонить»
    var buttons = document.querySelectorAll('button, [role="button"], a.button, input[type="button"], input[type="submit"]');
    for (var k = 0; k < buttons.length; k++) {
      var b = buttons[k];
      var text = (b.innerText || b.value || b.getAttribute('aria-label') || '').trim();
      if (!text || text.length > 60 || !rejectText.test(text) || !visible(b)) continue;
      var box = b.closest('[role="dialog"], dialog, form, [class*="cookie" i], [id*="cookie" i], [class*="consent" i], [id*="consent" i], [class*="gdpr" i]');
      var isConsentPage = /^consent\.(google|youtube)\./.test(location.hostname);
      if (isConsentPage || (box && cookieWords.test(box.innerText || ''))) { b.click(); clicked = true; unlock(); return; }
    }
  }

  // Некоторые окна блокируют прокрутку страницы — возвращаем её.
  function unlock() {
    ['didomi-popup-open', 'sp-message-open', 'qc-cmp-ui-showing', 'cmp-open', 'no-scroll', 'modal-open'].forEach(function (c) {
      document.documentElement.classList.remove(c);
      if (document.body) document.body.classList.remove(c);
    });
    if (document.body && getComputedStyle(document.body).overflow === 'hidden') document.body.style.setProperty('overflow', 'auto', 'important');
    if (getComputedStyle(document.documentElement).overflow === 'hidden') document.documentElement.style.setProperty('overflow', 'auto', 'important');
  }

  function start() {
    tryReject();
    var known = document.querySelector(banners.join(','));
    if (known) unlock();
    var pending = false;
    var obs = new MutationObserver(function () {
      if (pending || clicked) return;
      pending = true;
      setTimeout(function () {
        pending = false;
        tryReject();
        if (document.querySelector(banners.join(','))) unlock();
      }, 400);
    });
    obs.observe(document.documentElement, { childList: true, subtree: true });
    // Окна появляются в первые секунды; дальше не тратим ресурсы.
    setTimeout(function () { obs.disconnect(); }, 20000);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();
})();
