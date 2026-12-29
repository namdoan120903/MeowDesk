$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
    $output = Join-Path $PSScriptRoot 'target/release'
    Compress-Archive -LiteralPath "$output/meodesk.exe" -DestinationPath "$output/MeowDesk-Windows-x64.zip" -Force
} finally {
    Pop-Location
}
