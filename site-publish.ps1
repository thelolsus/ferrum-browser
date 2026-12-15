# Обновление сайта https://thelolsus.github.io/ferrum-browser/ из папки site/:
#   powershell -ExecutionPolicy Bypass -File site-publish.ps1
# Publishes site/ to the gh-pages branch of the repo via the GitHub git-data API (no local git needed).
param([string]$Repo = 'thelolsus/ferrum-browser', [string]$Site = (Join-Path $PSScriptRoot 'site'))
$ErrorActionPreference = 'Continue'   # gh writes 404s to stderr; errors are checked via $LASTEXITCODE
$gh = 'C:\Program Files\GitHub CLI\gh.exe'
$tmp = Join-Path $env:TEMP 'ferrum-pages'
New-Item -ItemType Directory -Force $tmp | Out-Null
$utf8 = New-Object Text.UTF8Encoding $false

function Invoke-Gh([string]$method, [string]$path, $body) {
    $f = Join-Path $tmp 'body.json'
    [IO.File]::WriteAllText($f, ($body | ConvertTo-Json -Depth 10 -Compress), $utf8)
    $out = & $gh api -X $method "repos/$Repo/$path" --input $f
    if ($LASTEXITCODE -ne 0) { throw "gh api $method $path failed: $out" }
    return ($out | ConvertFrom-Json)
}

$entries = @()
$files = @(Get-ChildItem $Site -File)
foreach ($f in $files) {
    $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($f.FullName))
    $blob = Invoke-Gh POST 'git/blobs' @{ content = $b64; encoding = 'base64' }
    $entries += @{ path = $f.Name; mode = '100644'; type = 'blob'; sha = $blob.sha }
    "blob $($f.Name) $($blob.sha)"
}
$nj = Invoke-Gh POST 'git/blobs' @{ content = ''; encoding = 'utf-8' }
$entries += @{ path = '.nojekyll'; mode = '100644'; type = 'blob'; sha = $nj.sha }

$tree = Invoke-Gh POST 'git/trees' @{ tree = $entries }
$parents = @()
$cur = & $gh api "repos/$Repo/git/ref/heads/gh-pages" --jq .object.sha 2>$null
if ($LASTEXITCODE -eq 0 -and $cur) { $parents = @($cur) }
$msg = "Site`n`nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
$commit = Invoke-Gh POST 'git/commits' @{ message = $msg; tree = $tree.sha; parents = $parents }
if ($parents.Count) { Invoke-Gh PATCH 'git/refs/heads/gh-pages' @{ sha = $commit.sha; force = $false } | Out-Null }
else { Invoke-Gh POST 'git/refs' @{ ref = 'refs/heads/gh-pages'; sha = $commit.sha } | Out-Null }
"commit $($commit.sha)"

# GitHub turns Pages on by itself when gh-pages appears; enable explicitly only if it didn't.
& $gh api "repos/$Repo/pages" --jq .html_url 2>$null
if ($LASTEXITCODE -ne 0) {
    & $gh api -X POST "repos/$Repo/pages" -f "source[branch]=gh-pages" -f "source[path]=/" --jq .html_url
}
