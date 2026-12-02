$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust is not installed. Get it from https://rustup.rs (choose the default MSVC toolchain), then run this again.'
}

# The version lives in Cargo.toml; the app and the installer both use it.
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

Write-Host "Building HyperShade $version (release)..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
Write-Host 'Built: target\release\HyperShade.exe' -ForegroundColor Green

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    $p = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
    if (Test-Path $p) { $iscc = $p }
}
if ($iscc) {
    & $iscc "/DMyAppVersion=$version" 'installer\HyperShade.iss'
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed ($LASTEXITCODE)" }
    Write-Host "Installer: dist\HyperShade-Setup-$version.exe" -ForegroundColor Green
} else {
    Write-Host 'Inno Setup 6 not found - skipped the installer. HyperShade.exe runs on its own; add backends to a Backends folder next to it.' -ForegroundColor Yellow
}
