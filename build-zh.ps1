# Build a portable Windows binary without embedding the builder's home or source directory.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $flags = @()
    if ($previousFlags) { $flags += $previousFlags }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split '\s+' | Where-Object { $_ } }
    if ($env:USERPROFILE) { $flags += "--remap-path-prefix=$env:USERPROFILE=/user" }
    if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$env:CARGO_HOME=/cargo" }
    $flags += "--remap-path-prefix=$PSScriptRoot=/smooth"
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --release --locked -p smooth-shell
    if ($LASTEXITCODE -ne 0) { throw 'Smooth build failed.' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
