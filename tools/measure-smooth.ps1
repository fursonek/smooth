param(
    [Parameter(Mandatory)]
    [string]$Exe,

    [ValidateRange(1, 600)]
    [int]$Seconds = 60
)

$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$oldHome = $env:SMOOTH_HOME
$oldTest = $env:SMOOTH_TEST
$tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$sampleHome = Join-Path $tempRoot ('smooth-perf-' + [guid]::NewGuid())
$env:SMOOTH_HOME = $sampleHome
$env:SMOOTH_TEST = '1'
$process = $null

try {
    $startup = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $Exe -ArgumentList '--try' -PassThru
    do {
        if ($process.HasExited) { throw "Smooth exited at startup with code $($process.ExitCode)." }
        if ($startup.Elapsed.TotalSeconds -gt 10) { throw 'No Smooth window appeared within 10 seconds.' }
        $process.Refresh()
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 10
    } while ($true)
    $startup.Stop()

    Start-Sleep -Seconds 5
    $process.Refresh()
    $before = $process.TotalProcessorTime
    $sample = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $Seconds
    $process.Refresh()
    $cpu = ($process.TotalProcessorTime - $before).TotalMilliseconds
    $sample.Stop()
    if ($process.HasExited) {
        throw 'Smooth exited before the sample completed.'
    }

    [pscustomobject]@{
        startup_to_window_ms = [math]::Round($startup.Elapsed.TotalMilliseconds, 1)
        private_memory_mib = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
        idle_cpu_pct_one_core = [math]::Round(100 * $cpu / $sample.Elapsed.TotalMilliseconds, 3)
    } | ConvertTo-Json
} finally {
    try {
        if ($process -and -not $process.HasExited) {
            $quit = Start-Process -FilePath $Exe -ArgumentList '--quit' -PassThru
            if (-not $quit.WaitForExit(12000) -or -not $process.WaitForExit(2000)) {
                if (-not $process.HasExited) { $process.Kill() }
                $process.WaitForExit()
            }
        }
    } finally {
        $env:SMOOTH_HOME = $oldHome
        $env:SMOOTH_TEST = $oldTest
        if (Test-Path -LiteralPath $sampleHome) {
            $resolved = (Resolve-Path -LiteralPath $sampleHome).Path
            if ($resolved -eq $sampleHome -and (Split-Path -Parent $resolved) -eq $tempRoot.TrimEnd('\')) {
                Remove-Item -LiteralPath $resolved -Recurse -Force
            }
        }
    }
}
