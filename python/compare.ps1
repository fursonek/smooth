# PowerShell 7. Same five callbacks, same cadence, one or five interpreters.
param([ValidateRange(10,3600)][int]$Seconds = 65)
$ErrorActionPreference = 'Stop'
$python = (Get-Command python.exe).Source
$keys = 'cpu','ram','disk','timer','clock'
$period = @{cpu=1;ram=2;disk=60;timer=1;clock=1}
$outDir = Join-Path $PSScriptRoot '../out'
New-Item -ItemType Directory -Force $outDir | Out-Null
function Start-Monitor {
    $si = [Diagnostics.ProcessStartInfo]::new($python)
    $si.WorkingDirectory = $PSScriptRoot
    $si.UseShellExecute = $false
    $si.CreateNoWindow = $true
    $si.RedirectStandardInput = $true
    $si.RedirectStandardOutput = $true
    $si.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($a in '-B','-S','monitor.py') { $si.ArgumentList.Add($a) }
    [Diagnostics.Process]::Start($si)
}
function Request($p,$event) {
    $p.StandardInput.WriteLine(($event | ConvertTo-Json -Compress))
    $read = $p.StandardOutput.ReadLineAsync()
    if (!$read.Wait(5000) -or !$read.Result) { throw "No response from PID $($p.Id)" }
    $answer = $read.Result | ConvertFrom-Json -AsHashtable
    foreach ($face in $answer.updates.Values) {
        if ($face.text -eq '!') { throw ($face | ConvertTo-Json -Depth 6) }
    }
    $answer.updates
}
function Memory($processes) {
    foreach ($p in $processes) { $p.Refresh() }
    ($processes | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
}
function Cpu($processes) {
    ($processes | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
}
$shared = Start-Monitor
$single = @{}
try {
    foreach ($key in $keys) { $single[$key] = Start-Monitor }
    $latest = Request $shared @{update=$keys}
    if ($latest.Count -ne 5 -or $latest.clock.panel[1].sub -ne "PID $($shared.Id)") { throw "Invalid shared response" }
    foreach ($key in $keys) { $null = Request $single[$key] @{update=@($key)} }
    foreach ($p in $shared,$single.timer) {
        $null = Request $p @{island='timer';click='toggle'}
    }
    $a = @()
    $b = @()
    $cpu1 = Cpu $shared
    $cpu5 = Cpu $single.Values
    $clock = [Diagnostics.Stopwatch]::StartNew()
    for ($i = 1; $i -le $Seconds; $i++) {
        # Pace actual measurements by wall time; process startup is excluded.
        $delay = 1000 * $i - $clock.ElapsedMilliseconds
        if ($delay -gt 0 -and $shared.WaitForExit([int]$delay)) { throw "Shared plugin exited" }
        $due = @($keys | Where-Object { $i % $period[$_] -eq 0 })
        $reply = Request $shared @{update=$due}
        if ($reply.Count -ne $due.Count) { throw "Missing island" }
        foreach ($key in $due) {
            $latest[$key] = $reply[$key]
            $null = Request $single[$key] @{update=@($key)}
        }
        $a += Memory $shared
        $b += Memory $single.Values
    }
    $end1 = Cpu $shared
    $end5 = Cpu $single.Values
    $elapsed = $clock.Elapsed.TotalSeconds
    foreach ($row in @(@(1,$a,($end1-$cpu1)),@(5,$b,($end5-$cpu5)))) {
        $stats = $row[1] | Measure-Object -Average -Minimum -Maximum
        [pscustomobject]@{
            Processes=$row[0]; Seconds=[math]::Round($elapsed,2)
            MeanMiB=[math]::Round($stats.Average,2); MinMiB=[math]::Round($stats.Minimum,2)
            MaxMiB=[math]::Round($stats.Maximum,2); CpuMs=[math]::Round($row[2],2)
        }
    }
    if ($latest.cpu.panel[0].chart.Count -ne [Math]::Min(60,$Seconds)) { throw "CPU history length" }
    if ($latest.timer.text -eq '00:00') { throw "Timer failed" }
    $latest | ConvertTo-Json -Depth 10 -Compress | Set-Content (Join-Path $outDir 'monitor-replies.json') -Encoding utf8
    $paused = Request $shared @{island='cpu';click='pause'}
    if ($paused.Count -ne 1 -or $paused.cpu.panel[2].id -ne 'pause') { throw "Click routing" }
    $cleared = Request $shared @{island='cpu';click='clear'}
    if ($cleared.cpu.panel[0].chart) { throw "Clear failed" }
    $again = Request $shared @{update=@('timer','clock')}
    if ($again.timer.text -eq '00:00' -or $again.clock.panel[1].sub -ne "PID $($shared.Id)") { throw "Shared state lost" }
} finally {
    foreach ($p in @($shared) + @($single.Values)) {
        $p.StandardInput.Close()
        if (!$p.WaitForExit(5000)) { $p.Kill() }
        $p.Dispose()
    }
}
