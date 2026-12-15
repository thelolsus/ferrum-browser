# Исходники Ferrum → ветка main репозитория одним коммитом (через GitHub API, git не нужен).
#   powershell -ExecutionPolicy Bypass -File source-publish.ps1
# Вызывается и из release.ps1. Ветка повторяет папку проекта: удалённое здесь удаляется и там.
# README.md репозитория — страница для пользователей из release/README.md.
param([string]$Repo = 'thelolsus/ferrum-browser', [string]$Message = '')
$ErrorActionPreference = 'Continue'   # gh пишет 404 в stderr; ошибки проверяем по $LASTEXITCODE
$src = $PSScriptRoot
$gh = 'C:\Program Files\GitHub CLI\gh.exe'
$utf8 = New-Object Text.UTF8Encoding $false
$tmp = Join-Path $env:TEMP 'ferrum-source-publish'
New-Item -ItemType Directory -Force $tmp | Out-Null

# Не выкладываем: сборки, сгенерированное Tauri, служебное. Ключ подписи APK лежит вне проекта.
$skip = '^(dist|src-tauri[\\/](target|gen)|\.git|\.claude)([\\/]|$)'
$skipFiles = '(\.jks|\.keystore|\.properties|\.env|\.pfx|\.p12)$'

function Invoke-Gh([string]$method, [string]$path, $body) {
    $f = Join-Path $tmp 'body.json'
    [IO.File]::WriteAllText($f, ($body | ConvertTo-Json -Depth 10 -Compress), $utf8)
    $out = & $gh api -X $method "repos/$Repo/$path" --input $f
    if ($LASTEXITCODE -ne 0) { throw "gh api $method ${path}: $out" }
    return ($out | ConvertFrom-Json)
}
function Add-Blob([byte[]]$bytes, [string]$path) {
    $blob = Invoke-Gh POST 'git/blobs' @{ content = [Convert]::ToBase64String($bytes); encoding = 'base64' }
    @{ path = $path; mode = '100644'; type = 'blob'; sha = $blob.sha }
}

$version = (Get-Content "$src\src-tauri\tauri.conf.json" -Raw -Encoding UTF8 | ConvertFrom-Json).version
$entries = @()
Get-ChildItem $src -Recurse -File | ForEach-Object {
    $rel = $_.FullName.Substring($src.Length + 1)
    if ($rel -match $skip -or $rel -match $skipFiles -or $rel -eq 'README.md') { return }
    $entries += Add-Blob ([IO.File]::ReadAllBytes($_.FullName)) ($rel -replace '\\', '/')
}
$readme = [IO.File]::ReadAllText("$src\release\README.md", [Text.Encoding]::UTF8).Replace('__REPO__', $Repo).Replace('__VERSION__', $version)
$entries += Add-Blob $utf8.GetBytes($readme) 'README.md'
"files: $($entries.Count)"

$tree = Invoke-Gh POST 'git/trees' @{ tree = $entries }
$head = & $gh api "repos/$Repo/git/ref/heads/main" --jq .object.sha
if ($LASTEXITCODE -ne 0) { throw 'no main branch' }
$headTree = & $gh api "repos/$Repo/git/commits/$head" --jq .tree.sha
if ($headTree -eq $tree.sha) { 'no changes'; return }

# Автор — от имени аккаунта, но без настоящей почты (адрес noreply GitHub).
$me = & $gh api user | ConvertFrom-Json
$author = @{ name = $me.login; email = "$($me.id)+$($me.login)@users.noreply.github.com" }
if (-not $Message) { $Message = "Ferrum $version — source" }
$commit = Invoke-Gh POST 'git/commits' @{
    message = "$Message`n`nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
    tree = $tree.sha; parents = @($head); author = $author; committer = $author
}
Invoke-Gh PATCH 'git/refs/heads/main' @{ sha = $commit.sha; force = $false } | Out-Null
"commit $($commit.sha)"
