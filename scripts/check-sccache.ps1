$ErrorActionPreference = 'Stop'

function Get-RustCacheHits {
    $Stats = & sccache --show-stats --stats-format=json
    if ($LASTEXITCODE -ne 0) { throw 'sccache statistics are unavailable.' }
    return [int]($Stats | ConvertFrom-Json).stats.cache_hits.counts.Rust
}

$Probe = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("crosswinds-cache-" + [Guid]::NewGuid()))).FullName
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $Manifest = Join-Path $Probe 'Cargo.toml'
    @'
[package]
name = "crosswinds-cache-probe"
version = "0.1.0"
edition = "2024"

[lib]
path = "lib.rs"
'@ | Set-Content -LiteralPath $Manifest -Encoding UTF8
    'pub fn cache_probe() -> u8 { 17 }' | Set-Content -LiteralPath (Join-Path $Probe 'lib.rs') -Encoding UTF8

    $InitialHits = Get-RustCacheHits
    $Before = $InitialHits
    foreach ($Pass in @('first', 'second')) {
        & cargo build --offline --manifest-path $Manifest --target-dir (Join-Path $Probe $Pass)
        if ($LASTEXITCODE -ne 0) { throw "Cache probe build $Pass failed." }
        $Hits = Get-RustCacheHits
        $HasIncremental = [bool](Get-ChildItem -LiteralPath (Join-Path $Probe 'first/debug/incremental') -Directory -ErrorAction SilentlyContinue)
        if ($Pass -eq 'first' -and !$HasIncremental -and $Hits -le $InitialHits) {
            throw 'The first build did not use incremental compilation or hit the cache.'
        }
        if ($Pass -eq 'first') {
            $Before = $Hits
        } elseif ($Hits -le $Before) {
            throw 'The second build completed without a Rust cache hit.'
        }
    }
    Write-Output "Incremental Rust cache hits increased from $Before to $Hits across two fresh build directories."
} finally {
    Pop-Location
    Remove-Item -LiteralPath $Probe -Recurse -Force
}
