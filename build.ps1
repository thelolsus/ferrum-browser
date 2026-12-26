# Сборка Ferrum.
#   powershell -ExecutionPolicy Bypass -File build.ps1            # Windows-установщик и APK
#   powershell -ExecutionPolicy Bypass -File build.ps1 -Windows   # только Windows
#   powershell -ExecutionPolicy Bypass -File build.ps1 -Android   # только Android
# Готовые файлы складываются в папку dist рядом со скриптом.
param(
    [switch]$Windows,
    [switch]$Android,
    [switch]$DebugBuild,
    [string]$AndroidTarget = 'aarch64'   # aarch64 = почти все телефоны; можно 'aarch64 armv7 x86_64'
)
# Не 'Stop': в Windows PowerShell 5.1 любой вывод в stderr от cargo/gradle иначе становится исключением.
$ErrorActionPreference = 'Continue'
if (-not $Windows -and -not $Android) { $Windows = $true; $Android = $true }

$src = Split-Path -Parent $MyInvocation.MyCommand.Path
. "$src\env.ps1"
# Собираем из копии: "!" в пути "MY MODS!" ломает Java/Gradle и NSIS.
$build = 'C:\Android\build\ferrum'
$dist = Join-Path $src 'dist'
New-Item -ItemType Directory -Force $build, $dist | Out-Null

robocopy $src $build /E /XD dist gen target .git /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "Не удалось скопировать исходники в $build" }
Set-Location "$build\src-tauri"
# Интерфейс вшивается в программу при компиляции lib.rs. Если файл из ui/ поменяли, пока шла прошлая
# сборка, cargo считает его уже учтённым — поэтому lib.rs всегда помечаем изменённым.
(Get-Item src\lib.rs).LastWriteTime = Get-Date
$version = (Get-Content tauri.conf.json -Raw | ConvertFrom-Json).version

function Invoke-Checked([string]$what, [scriptblock]$cmd) {
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$what — ошибка (код $LASTEXITCODE)" }
}

# Android нужна библиотека cdylib, а MinGW-линковщик Windows не может собрать её
# (слишком много экспортов), поэтому для Windows оставляем только rlib.
function Set-CrateTypes([string]$types) {
    $toml = [IO.File]::ReadAllText((Resolve-Path 'Cargo.toml'))
    $toml = $toml -replace 'crate-type = \[[^\]]*\]', "crate-type = [$types]"
    [IO.File]::WriteAllText((Resolve-Path 'Cargo.toml'), $toml)
}

# ---------------------------------------------------------------- Windows
if ($Windows) {
    Write-Output "=== Windows ==="
    Set-CrateTypes '"rlib"'
    $flags = @('tauri', 'build')
    if ($DebugBuild) { $flags += '--debug' }
    Invoke-Checked 'Сборка Windows' { cargo @flags }
    $mode = if ($DebugBuild) { 'debug' } else { 'release' }
    $out = Join-Path $env:CARGO_TARGET_DIR $mode
    # Переносная версия: exe работает только вместе с WebView2Loader.dll рядом.
    $portable = Join-Path $dist 'Ferrum-portable'
    New-Item -ItemType Directory -Force $portable | Out-Null
    # Файл занят запущенным Ferrum — остановиться: иначе в архив молча попадёт прошлая версия.
    Copy-Item "$out\Ferrum.exe", "$out\WebView2Loader.dll" $portable -Force -ErrorAction Stop
    Remove-Item "$dist\Ferrum.exe" -ErrorAction SilentlyContinue
    # Один архив, чтобы exe и DLL не разошлись по разным папкам.
    Compress-Archive -Path "$portable\*" -DestinationPath "$dist\Ferrum-$version-portable.zip" -Force -ErrorAction Stop
    $setup = Get-ChildItem "$out\bundle\nsis\*.exe" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1
    if ($setup) { Copy-Item $setup.FullName "$dist\Ferrum-$version-setup.exe" -Force -ErrorAction Stop }
    Write-Output "Windows готово: $dist"
}

# ---------------------------------------------------------------- Android
if ($Android) {
    Write-Output "=== Android ==="
    # Без фонового демона Gradle: он держит открытым вывод (сборка с перенаправлением в лог
    # «зависает» после готового APK) и потом висит в памяти на ~350 МБ.
    $env:GRADLE_OPTS = '-Dorg.gradle.daemon=false'
    Set-CrateTypes '"staticlib", "cdylib", "rlib"'
    $gen = 'gen\android'
    if (-not (Test-Path "$gen\app\build.gradle.kts")) {
        Invoke-Checked 'tauri android init' { cargo tauri android init --ci }
    }
    Invoke-Checked 'Иконки' { cargo tauri icon icons\source.png }

    # Kotlin-модуль вкладок
    $pkg = "$gen\app\src\main\java\dev\ferrum\browser"
    New-Item -ItemType Directory -Force $pkg | Out-Null
    Copy-Item 'android-plugin\BrowserPlugin.kt' $pkg -Force
    # R8 не должен вырезать класс, который Rust находит по имени.
    Set-Content "$gen\app\ferrum-rules.pro" "-keep class dev.ferrum.browser.** { *; }" -Encoding ascii

    # Ключ подписи (создаётся один раз; без него нельзя будет обновлять приложение).
    $ks = 'C:\Android\keys\ferrum-release.jks'
    $props = 'C:\Android\keys\ferrum-release.properties'
    if (-not (Test-Path $ks)) {
        New-Item -ItemType Directory -Force (Split-Path $ks) | Out-Null
        $chars = [char[]]'abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789'
        $pw = -join (1..24 | ForEach-Object { $chars | Get-Random })
        & "$env:JAVA_HOME\bin\keytool.exe" -genkeypair -keystore $ks -alias ferrum -keyalg RSA -keysize 2048 `
            -validity 10000 -storepass $pw -keypass $pw -dname 'CN=Ferrum Browser' 2>$null
        if ($LASTEXITCODE -ne 0) { throw 'Не удалось создать ключ подписи' }
        Set-Content $props @("storeFile=$($ks -replace '\\','/')", "password=$pw", "keyAlias=ferrum") -Encoding ascii
        Write-Output "Создан ключ подписи $ks (пароль в $props). Не теряйте его!"
    }

    # Подпись релиза и разрешение http-сайтов во вкладках.
    $gradleFile = "$gen\app\build.gradle.kts"
    $gradle = [IO.File]::ReadAllText((Resolve-Path $gradleFile))
    $gradle = $gradle -replace 'manifestPlaceholders\["usesCleartextTraffic"\] = "false"', 'manifestPlaceholders["usesCleartextTraffic"] = "true"'
    if ($gradle -notmatch 'ferrum-release') {
        $signing = @"
    signingConfigs {
        create("release") {
            val p = Properties().apply { file("$($props -replace '\\','/')").inputStream().use { load(it) } }
            storeFile = file(p.getProperty("storeFile"))
            storePassword = p.getProperty("password")
            keyAlias = p.getProperty("keyAlias")
            keyPassword = p.getProperty("password")
        }
    }
    buildTypes {
"@
        $gradle = ([regex]'(?m)^    buildTypes \{\r?\n').Replace($gradle, $signing + "`n", 1)
        $gradle = ([regex]'getByName\("release"\) \{').Replace($gradle, "getByName(`"release`") {`n            signingConfig = signingConfigs.getByName(`"release`")", 1)
        if ($gradle -notmatch 'import java.util.Properties') { $gradle = "import java.util.Properties`n" + $gradle }
    }
    [IO.File]::WriteAllText((Resolve-Path $gradleFile), $gradle)

    # Ferrum можно выбрать браузером по умолчанию: открываем http/https-ссылки других приложений.
    $manifestFile = Resolve-Path "$gen\app\src\main\AndroidManifest.xml"
    $manifest = [IO.File]::ReadAllText($manifestFile)
    if ($manifest -notmatch 'android.intent.action.VIEW') {
        $view = @"
            </intent-filter>
            <intent-filter>
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="http" />
                <data android:scheme="https" />
            </intent-filter>
"@
        $manifest = ([regex]'[ \t]*</intent-filter>\r?\n').Replace($manifest, $view, 1)
        [IO.File]::WriteAllText($manifestFile, $manifest)
    }

    $flags = @('tauri', 'android', 'build', '--apk', '--target') + ($AndroidTarget -split ' ')
    if ($DebugBuild) { $flags += '--debug' }
    Invoke-Checked 'Сборка Android' { cargo @flags }
    $mode = if ($DebugBuild) { 'debug' } else { 'release' }
    $apk = Get-ChildItem "$gen\app\build\outputs\apk" -Recurse -Filter "*$mode*.apk" | Sort-Object LastWriteTime | Select-Object -Last 1
    if (-not $apk) { throw 'APK не найден' }
    Copy-Item $apk.FullName "$dist\Ferrum-$version.apk" -Force -ErrorAction Stop
    Write-Output "Android готово: $dist\Ferrum-$version.apk"
}
