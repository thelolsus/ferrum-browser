// Ferrum: кто вошёл в Google — по кнопке аккаунта в шапке страницы (подпись и аватарка).
// Выражение: { signed: true, label, src } | { signed: false } | null (шапки нет или ещё не готова).
// Выполняется только на страницах Google из списка, ничего на них не меняет и никуда не отправляет.
(function () {
  var hosts = /^(www|myaccount|mail|drive|calendar|photos|news|translate|meet|chat|gemini|contacts|keep|play|maps)\.google\.(com|[a-z]{2,3})(\.[a-z]{2})?$/;
  if (location.protocol !== 'https:' || !hosts.test(location.hostname)) return null;
  function answer(button) {
    var img = button.querySelector('img');
    return { signed: true, label: (button.getAttribute('aria-label') || '').slice(0, 300), src: img ? img.src : '' };
  }
  // 1) Кнопка аккаунта ведёт на страницу выхода.
  var a = document.querySelector('a[href^="https://accounts.google."][href*="SignOutOptions"]');
  if (a && a.getAttribute('aria-label')) return answer(a);
  // 2) Кнопка с подписью «Google …: Имя (почта)» и аватаркой.
  var all = document.querySelectorAll('a[aria-label*="Google"], button[aria-label*="Google"], [role="button"][aria-label*="Google"]');
  for (var i = 0; i < all.length; i++) {
    if (/[:：][^]*[(（][^()]*@[^()]*[)）]/.test(all[i].getAttribute('aria-label')) && all[i].querySelector('img[src*=".googleusercontent.com/"]')) return answer(all[i]);
  }
  // Вместо кнопки аккаунта — «Войти»: из аккаунта вышли.
  if (location.hostname === 'www.google.com' && document.querySelector('a[href^="https://accounts.google.com/ServiceLogin"]')) return { signed: false };
  return null;
})()
