# Окружение для сборки Ferrum: Rust (GNU), MinGW, JDK, Android SDK/NDK.
# Подключение:  . .\env.ps1
$mingw = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue | Select-Object -First 1
$env:Path = "$env:USERPROFILE\.cargo\bin;" + $(if ($mingw) { (Join-Path $mingw.FullName 'mingw64\bin') + ';' } else { '' }) + $env:Path
$env:JAVA_HOME = 'C:\Program Files\Microsoft\jdk-17.0.21.103-hotspot'
$env:ANDROID_HOME = 'C:\Android\sdk'
$env:ANDROID_SDK_ROOT = 'C:\Android\sdk'
$ndk = Get-ChildItem 'C:\Android\sdk\ndk' -Directory -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
if ($ndk) { $env:NDK_HOME = $ndk.FullName }
# Сборочные файлы держим вне папки с "!" в имени: Java/Gradle её не переваривают.
$env:CARGO_TARGET_DIR = 'C:\Android\build\ferrum-target'
