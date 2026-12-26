# Ferrum — заметки разработчика

Страница для пользователей — [README.md](README.md). Здесь — как устроен и как собирается Ferrum.
Лицензия: GPL-3.0-or-later ([LICENSE](LICENSE)).

Ядро браузера (вкладки, история, закладки, настройки, разбор адресной строки, сохранение
сеанса) написано на Rust на базе Tauri 2. Страницы рисует системный движок на Chromium:

| | Windows | Android |
|---|---|---|
| Движок страниц | Microsoft Edge WebView2 | Android System WebView |
| Вкладка | отдельный WebView2 в окне | отдельный `WebView` |
| Интерфейс | `ui/` (HTML/CSS/JS) | тот же `ui/` |

Поэтому сайты работают так же, как в Edge и Chrome: YouTube, вход в аккаунты, видео,
загрузки.

## Возможности

- вкладки (на Windows — полоска сверху, на Android — список карточек), `target=_blank` и
  `window.open` открываются новой вкладкой, всплывающие окна входа остаются окнами;
- адресная строка: адрес, домен без `https://`, `localhost:3000`, путь к файлу или поисковый
  запрос; подсказки из закладок и истории (стрелки ↑↓);
- поиск только через Google;
- язык интерфейса: українська, English, русский (по умолчанию — как в системе);
- стартовая страница с закреплёнными сайтами: по умолчанию пусто, «+» добавляет сайт
  (есть быстрые варианты: YouTube, Wikipedia (en), Gmail, Google Maps…), пункт меню
  «Закрепить на стартовой» добавляет текущую страницу, × на плитке убирает;
- закладки, история с поиском по дням;
- блокировщик рекламы и трекеров: 155 доменов рекламы и слежки (`src-tauri/filters/ad-domains.txt`),
  правила по адресу, скрытие рекламных блоков, автопропуск рекламы в YouTube;
- окна «мы используем cookie»: сам нажимает «Отклонить» у популярных платформ (OneTrust,
  Cookiebot, Didomi, Usercentrics, Quantcast, Google/YouTube…) или прячет окно;
- блокировка сторонних cookie: на Android — запрет сторонних cookie в WebView, на Windows —
  строгая защита от отслеживания WebView2 (режет cookie и запросы трекеров);
- настройки: всё перечисленное включается и выключается, восстановление вкладок,
  отключение истории, очистка cookies и кэша;
- экономия памяти (Windows, включена по умолчанию): фоновая вкладка сразу получает низкий
  приоритет памяти WebView2, через 5 минут замораживается (`TrySuspend`), через час выгружается
  и загружается заново при открытии; вкладки со звуком WebView2 не замораживает.
  Режим «Меньше процессов» (по умолчанию включён, после перезапуска): `--renderer-process-limit=1`.
  `--disable-site-isolation-trials` не добавлять: с ним проверка Cloudflare крутится по кругу (0.5.1);
  `--in-process-gpu` тоже нельзя: WebGPU не получает видеокарту (0.4.1), `--single-process` — страницы не рисуются.
  Для проверки: `FERRUM_SLEEP_TEST=1` сокращает сроки до 20 с и 60 с; `FERRUM_PROFILE=папка` запускает
  отдельный экземпляр со своими данными рядом с уже открытым Ferrum;
- автообновление: при каждом запуске проверяет последний выпуск на GitHub (`thelolsus/ferrum-browser`).
  Установленный Windows-Ferrum скачивает установщик в фоне и ставит его молча (`/S /UPDATE`) при закрытии;
  кнопка «Оновити» в панели — поставить сразу (`/P /R /UPDATE`, потом Ferrum откроется снова).
  Версия из zip и Android: кнопка открывает окно и скачивает zip/APK. Отключается в настройках;
- окно без рамки (Windows): `decorations(false)`, вкладки в самом верху, свои кнопки окна
  (`window_ctl`: minimize / maximize / close / drag / resize_top). Края и низ тянет тень tao,
  верхнюю кромку (4 px) интерфейс передаёт в `start_resize_dragging(North)`. Логотип у вкладок
  отключается (`showLogo`). F11 / Esc — `set_fullscreen`; клавиши со страницы ловит
  `AcceleratorKeyPressed` и шлёт интерфейсу событие `shortcut`;
- щит у адресной строки: быстрые переключатели трёх блокировщиков;
- оформление: `theme` (auto/dark/light → класс на `<html>`), `accent` (свой цвет → CSS-переменные),
  `background` (пресеты или своё фото, хранится в `background.txt` как data-URL), `tabsPosition`
  (top/left/right; при боковых вкладках `set_viewport` получает left/right);
- загрузки (`src-tauri/src/downloads.rs`, `downloads.json`): на Windows WebView2 `DownloadStarting`
  с `SetHandled(true)` + события `BytesReceived`/`StateChanged`, пауза/продолжение/отмена через
  `ICoreWebView2DownloadOperation`; на Android Kotlin опрашивает DownloadManager раз в 0,7 с.
  Скорость — сглаженная (EMA). Вкладка, открытая только ради файла, закрывается; WebView закрытой
  вкладки живёт скрытым, пока её загрузка не закончится;
- сеанс сохраняется: вкладки открываются заново после перезапуска;
- Windows: если WebView2 нет, браузер предлагает скачать и установить его (с сайта Microsoft),
  а не закрывается молча; горячие клавиши Ctrl+T/W/L/D/H/B/J, Ctrl+Tab, F5, F11, Alt+←/→, масштаб Ctrl+колесо,
  загрузки, повторный запуск `Ferrum.exe https://адрес` открывает вкладку в уже открытом окне;
- Android: системная кнопка «Назад», загрузки через «Загрузки» Android, выбор файлов на
  сайтах, видео на весь экран, ссылки `tel:`/`mailto:`/`intent:` в приложения, Ferrum можно
  выбрать браузером по умолчанию.

Страницы (WebView2) создаём, показываем и закрываем строго по одной — под `views()` в `lib.rs`,
в том числе служебные (`hidden_read`, `profile_view`): иначе две команды создают одну вкладку дважды.
Главный поток этот замок не берёт.
Изредка WebView2 отдаёт страницу, которая не отвечает ни на что; wry ждал её вечно в главном потоке —
окно живёт, а сайты не открываются до перезапуска. Поэтому у нас своя копия wry (`src-tauri/vendor/wry`,
пометки `Ferrum:`): новую страницу проверяем и, если молчит две секунды, создаём заново.
Снимки состояния нумеруются (`Snapshot.rev`): они приходят в интерфейс не по порядку, старый пропускаем.

Сайты во вкладках не имеют доступа к командам браузера: разрешения Tauri выданы только
веб-представлению интерфейса.

## Устройство

```
ui/                       интерфейс (одинаковый на обеих платформах)
src-tauri/src/core.rs     вкладки, история, закладки, закреплённые сайты, настройки (+ тесты)
src-tauri/src/adblock.rs  блокировщик: домены, правила адресов, скрипты страниц (+ тесты)
src-tauri/scripts/        скрипты, встраиваемые в страницы: cosmetic.js (реклама, YouTube), consent.js (окна cookie),
                          antiadblock.js (сайты не замечают блокировщик), spotify.js (звук рекламы Spotify),
                          pip.js (кнопка плавающего окна на видео)
src-tauri/src/tor.rs      встроенный Tor (arti) и локальный прокси SOCKS5/HTTP к нему
src-tauri/src/extensions.rs  Windows: расширения Chrome (пакет .crx из магазина, права, профиль сайтов)
src-tauri/src/import.rs   Windows: перенос вкладок, закладок, истории из других браузеров
src-tauri/src/wallpaper.rs  живые обои стартовой страницы (схема wall://)
ui/xmas.js, ui/live.js, ui/extras.js  новогоднее оформление, живые обои, перенос и расширения
ui/snow.js                снег: сугроб — массив высот столбиков (осыпание, «лопата» под курсором), холст
src-tauri/src/spaces.rs   профили (свои вкладки, история, входы; остальные ждут в Browser::parked) и группы вкладок (+ тесты)
ui/profiles.js, ui/groups.js  кнопка и меню профилей; группы, счётчики спрятанных вкладок, список всех вкладок
src-tauri/src/account.rs  имя и аватарка аккаунта Google из шапки страниц Google (scripts/account.js), account.json
ui/apps.js                меню сервисов в углу стартовой страницы (settings.apps, null — стандартный список)
src-tauri/src/win.rs      Windows: проверка и установка WebView2, окна ошибок, открыть файл / показать в папке
src-tauri/src/downloads.rs  история загрузок, прогресс и скорость
src-tauri/windows/hooks.nsh  установщик: регистрация Ferrum как браузера Windows
ui/i18n.js                переводы интерфейса
src-tauri/src/lib.rs      команды для интерфейса и обработка событий движка
src-tauri/src/desktop.rs  Windows: WebView2 на каждую вкладку
src-tauri/src/mobile.rs   Android: мост к Kotlin-модулю
src-tauri/android-plugin/BrowserPlugin.kt   Android: WebView на каждую вкладку
build.ps1                 сборка; env.ps1 — пути к инструментам
```

## Сборка

Нужны: Rust (`stable-x86_64-pc-windows-gnu`, цели `aarch64-linux-android` и др.), MinGW
(WinLibs), `cargo install tauri-cli`, JDK 17, Android SDK в `C:\Android\sdk` с NDK.

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1            # всё
powershell -ExecutionPolicy Bypass -File build.ps1 -Windows   # Ferrum.exe + установщик
powershell -ExecutionPolicy Bypass -File build.ps1 -Android   # APK
```

Готовые файлы попадают в `dist/`: `Ferrum-<версия>-setup.exe` (установщик для Windows:
украинский/английский/русский, ставится без прав администратора, внутри — загрузчик WebView2,
регистрирует Ferrum в «Приложениях по умолчанию»), `Ferrum-<версия>-portable.zip` (без
установки; `Ferrum.exe` работает только вместе с `WebView2Loader.dll` рядом) и `Ferrum-<версия>.apk`. Сборка идёт из копии в `C:\Android\build\ferrum`, потому что
`!` в пути `MY MODS!` ломает Gradle и NSIS. APK подписывается ключом
`C:\Android\keys\ferrum-release.jks` (создаётся при первой сборке, пароль лежит рядом в
`ferrum-release.properties`). Если ключ потерять, установленный Ferrum нельзя будет обновить —
только удалить и поставить заново.

Публикация на GitHub: `release.ps1` после `build.ps1` — README, файлы в Releases и исходники
(`source-publish.ps1`; без `dist/` и сгенерированных папок).
Описание выпуска — `release/notes-<версия>.md`, текст страницы репозитория — `release/README.md`.

Тесты: `cargo test --lib` в `src-tauri` (через `. .\env.ps1`). С тулчейном GNU на Windows сначала оставьте
в `Cargo.toml` только `crate-type = ["rlib"]` (так же делает `build.ps1`), иначе не соберётся cdylib.
