# Публикация Ferrum на GitHub: README и исходники в репозитории, файлы сборки в Releases.
# Сначала соберите: build.ps1. Затем: powershell -ExecutionPolicy Bypass -File release.ps1
param(
    [string]$Repo = 'thelolsus/ferrum-browser'
)
# Continue: в PowerShell 5.1 stderr от gh иначе обрывает скрипт; ошибки ловим по $LASTEXITCODE.
$ErrorActionPreference = 'Continue'
$src = $PSScriptRoot
$gh = 'C:\Program Files\GitHub CLI\gh.exe'
$utf8 = New-Object Text.UTF8Encoding $false

$version = (Get-Content "$src\src-tauri\tauri.conf.json" -Raw -Encoding UTF8 | ConvertFrom-Json).version
$tag = "v$version"
$files = @("Ferrum-$version-setup.exe", "Ferrum-$version-portable.zip", "Ferrum-$version.apk") | ForEach-Object { "$src\dist\$_" }
foreach ($f in $files) { if (-not (Test-Path $f)) { throw "Нет файла $f — сначала build.ps1" } }
$notesFile = "$src\release\notes-$version.md"
if (-not (Test-Path $notesFile)) { throw "Нет описания выпуска $notesFile" }

# --- репозиторий (создаётся один раз)
& $gh repo view $Repo --json name *> $null
if ($LASTEXITCODE -ne 0) {
    & $gh repo create $Repo --public --description 'Ferrum — Rust browser for Windows & Android: Google search, ad blocker, cookie-banner blocker' --homepage "https://github.com/$Repo/releases/latest"
    if ($LASTEXITCODE -ne 0) { throw 'Не удалось создать репозиторий' }
}

# --- README
$readme = [IO.File]::ReadAllText("$src\release\README.md", [Text.Encoding]::UTF8).Replace('__REPO__', $Repo).Replace('__VERSION__', $version)
$b64 = [Convert]::ToBase64String($utf8.GetBytes($readme))
$sha = & $gh api "repos/$Repo/contents/README.md" --jq .sha 2>$null
if ($LASTEXITCODE -eq 0 -and $sha) {
    & $gh api -X PUT "repos/$Repo/contents/README.md" -f message="README $version" -f content=$b64 -f sha=$sha | Out-Null
} else {
    & $gh api -X PUT "repos/$Repo/contents/README.md" -f message="README $version" -f content=$b64 | Out-Null
}
if ($LASTEXITCODE -ne 0) { throw 'Не удалось записать README' }

# --- выпуск
& $gh release view $tag --repo $Repo *> $null
if ($LASTEXITCODE -eq 0) {
    & $gh release upload $tag @files --repo $Repo --clobber
} else {
    & $gh release create $tag @files --repo $Repo --title "Ferrum $version" --notes-file $notesFile --latest
}
if ($LASTEXITCODE -ne 0) { throw 'Публикация не удалась' }

# --- исходники (main); README в ней — тот же, что выше
& "$src\source-publish.ps1" -Repo $Repo -Message "Ferrum $version"
Write-Output "Готово: https://github.com/$Repo/releases/latest"
