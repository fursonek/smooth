# Build locally with icons from this PC's installed apps, if available.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previousCli = $env:SMOOTH_AGY_EXE
try {
    $dir = Join-Path $PSScriptRoot 'crates\shell\assets\providers'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    if (Get-Command Get-AppxPackage -ErrorAction SilentlyContinue) {
        $app = Get-AppxPackage -Name 'OpenAI.Codex' | Select-Object -First 1
        if ($app) {
            $base = Join-Path $app.InstallLocation 'assets\Square44x44Logo.targetsize-256_altform-'
            foreach ($theme in 'dark','light') {
                $suffix = if ($theme -eq 'dark') { 'unplated' } else { 'lightunplated' }
                $png = "$base$suffix.png"
                if (Test-Path -LiteralPath $png) {
                    Copy-Item -LiteralPath $png -Destination (Join-Path $dir "codex-$theme.png")
                }
            }
        }
    }
    $icon = Join-Path $env:LOCALAPPDATA 'Programs\antigravity\resources\app.asar.unpacked\icon.ico'
    if (Test-Path -LiteralPath $icon) {
        # ICO stores large frames as PNGs. Keep the largest PNG without re-encoding.
        $bytes = [IO.File]::ReadAllBytes($icon)
        $best = 0
        for ($i = 6; $i -lt 6 + 16 * [BitConverter]::ToUInt16($bytes,4) -and $i + 16 -le $bytes.Length; $i += 16) {
            $length = [long][BitConverter]::ToUInt32($bytes,$i+8)
            $offset = [long][BitConverter]::ToUInt32($bytes,$i+12)
            if ($length -lt 8 -or $offset + $length -gt $bytes.Length) { continue }
            $size = if ($bytes[$i]) { $bytes[$i] } else { 256 }
            if ($size -gt $best -and [BitConverter]::ToString($bytes,$offset,8) -eq '89-50-4E-47-0D-0A-1A-0A') {
                $best = $size
                $frame = $bytes[$offset..($offset+$length-1)]
            }
        }
        if ($best) { [IO.File]::WriteAllBytes((Join-Path $dir 'antigravity.png'),$frame) }
    }
    if (!$previousCli) {
        $agy = Get-Command agy.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($agy) { $env:SMOOTH_AGY_EXE = $agy.Source }
        else { Write-Warning 'Missing agy.exe. Antigravity quota will be unavailable.' }
    }
    cargo build --locked --release -p smooth-shell
    if ($LASTEXITCODE -ne 0) { throw 'Smooth build failed.' }
} finally {
    $env:SMOOTH_AGY_EXE = $previousCli
    Pop-Location
}
