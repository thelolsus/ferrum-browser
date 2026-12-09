# Ferrum

Швидкий браузер для **Windows** і **Android**, ядро якого написане на Rust (Tauri 2).
Сторінки показує Chromium (Microsoft Edge WebView2 на Windows, Android System WebView на Android),
тож YouTube, акаунти, відео й завантаження працюють як у Chrome.

## Завантажити

Остання версія: **[Releases → latest](https://github.com/thelolsus/ferrum-browser/releases/latest)**

| Файл | Для чого |
|---|---|
| `Ferrum-0.2.0-setup.exe` | Windows 10/11 — інсталятор (без прав адміністратора) |
| `Ferrum-0.2.0-portable.zip` | Windows без встановлення: розпакувати **всю** папку й запустити `Ferrum.exe` |
| `Ferrum-0.2.0.apk` | Android 7+ |

## Що вміє

- 🔎 пошук лише через **Google**;
- 🌐 інтерфейс **українською**, англійською або російською (за замовчуванням — як у системі);
- 🛡️ **блокувальник реклами й трекерів**, пропуск реклами в YouTube;
- 🍪 автоматично **відхиляє вікна «Ми використовуємо cookie»** (OneTrust, Cookiebot, Didomi, Usercentrics, Google…);
- 🚫 блокування **сторонніх cookie** (на Windows — сувора протидія стеженню WebView2);
- 📌 закріплені сайти на стартовій сторінці — спочатку порожньо, додаєте самі через «+»;
- вкладки, закладки, історія з пошуком, відновлення вкладок після перезапуску;
- Windows: гарячі клавіші (Ctrl+T/W/L/D/H/B, Ctrl+Tab, F5, Alt+←/→), Ferrum можна зробити браузером за замовчуванням;
- Android: системна кнопка «Назад», завантаження, вибір файлів, відео на весь екран, Ferrum можна обрати браузером за замовчуванням.

Усі блокувальники вмикаються й вимикаються в **Налаштуваннях**.

## Встановлення

**Windows.** Запустіть `setup.exe`. Програма не підписана сертифікатом, тому Windows може показати
«Windows захистив ваш ПК» → **Докладніше** → **Виконати однаково**. Якщо на комп'ютері немає
Microsoft Edge WebView2, інсталятор (або сам Ferrum під час запуску) запропонує його встановити.

**Android.** Завантажте `.apk` на телефон, відкрийте його й дозвольте встановлення з цього джерела.
Оновлення ставиться поверх старої версії, дані зберігаються.

---

*Ferrum — Rust browser for Windows & Android: Google search, ad blocker, cookie-banner blocker,
third-party cookie blocking, UI in Ukrainian / English / Russian. Downloads are in Releases.*
