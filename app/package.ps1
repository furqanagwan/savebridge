<#
Builds a release of Savebridge: dist\Savebridge-<version>-windows-x64.zip

It holds everything a user needs: the app, the converter, and the Python that runs
it (the official embeddable build). To use it, unzip it and start Savebridge.exe.

Needs Rust and Visual Studio's C++ tools. Capcom saves from another account also
need the helper that native\build.cmd builds; without it the script says so.
#>
param(
    # Use the app that cargo has already built.
    [switch] $SkipBuild
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# From https://www.python.org/ftp/python/3.14.11/windows-3.14.11.json
$python = 'https://www.python.org/ftp/python/3.14.11/python-3.14.11-embeddable-amd64.zip'
$pythonHash = '516a66eb4ac3e0ae7d3ec16ae637f7857b4e7e50bfd7655a66a3c483cfbc8c47'

$app = $PSScriptRoot
$root = Split-Path $app
$dist = Join-Path $root 'dist'
$out = Join-Path $dist 'Savebridge'
$converter = Join-Path $out 'converter'

function Assert-Success([string] $what) { if ($LASTEXITCODE) { throw "$what failed ($LASTEXITCODE)" } }

if (-not $SkipBuild) {
    Push-Location $app
    try { cargo build --release --locked; Assert-Success 'cargo build' } finally { Pop-Location }
}
$version = [regex]::Match((Get-Content "$app\Cargo.toml" -Raw), '(?m)^version = "(.+)"').Groups[1].Value

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item $converter -ItemType Directory -Force | Out-Null
Copy-Item "$app\target\release\Savebridge.exe", "$root\LICENSE", "$root\THIRD_PARTY_NOTICES.md" $out
if ((& rustc -vV) -match '^host: .*-gnu') {
    # Rust's usual MSVC build has the WebView2 loader inside the app. This one needs it next to it.
    Get-ChildItem "$app\target\release\build" -Recurse -Filter WebView2Loader.dll |
        Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1 | Copy-Item -Destination $out
}

$zip = Join-Path $dist (Split-Path $python -Leaf)
if (-not (Test-Path $zip)) { Invoke-WebRequest $python -OutFile $zip -UseBasicParsing }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
if ($hash -ne $pythonHash) { Remove-Item $zip; throw "The Python download has the wrong SHA-256: $hash" }
Expand-Archive $zip $converter

# Only what is in the repository, plus the helper if it was built. Halo's decoder has another
# license (GPL), so it is never part of a release.
Push-Location $root
try { $files = git ls-files savebridge; Assert-Success 'git ls-files' } finally { Pop-Location }
foreach ($file in $files) {
    $target = Join-Path $converter $file
    New-Item (Split-Path $target) -ItemType Directory -Force | Out-Null
    Copy-Item (Join-Path $root $file) $target
}
$helper = 'savebridge\_native\dsss_find.dll'
if (Test-Path "$root\$helper") {
    New-Item "$converter\savebridge\_native" -ItemType Directory -Force | Out-Null
    Copy-Item "$root\$helper" "$converter\$helper"
} else {
    Write-Warning "$helper is missing, so this release can't open Capcom saves from other accounts. Run native\build.cmd first."
}

& "$converter\python.exe" "$app\licenses.py" "$out\LICENSES-LIBRARIES.txt"
Assert-Success 'licenses.py'

# Compiled now, so that the first start is as fast as the next, also from a read-only folder.
& "$converter\python.exe" -m compileall -q --invalidation-mode unchecked-hash "$converter\savebridge"
Assert-Success 'compileall'
$games = & "$converter\python.exe" -X utf8 -m savebridge games --json | ConvertFrom-Json
Assert-Success 'The packaged converter'

$release = Join-Path $dist "Savebridge-$version-windows-x64.zip"
if (Test-Path $release) { Remove-Item $release }
Compress-Archive $out $release
"{0} ({1:n1} MB), {2} games" -f $release, ((Get-Item $release).Length / 1MB), $games.Count
