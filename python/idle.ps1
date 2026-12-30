# PowerShell 7, after `cargo build -p smooth-platform --example plugin_cost --locked`.
param([Parameter(Mandatory)][string]$HostExe, [int]$Seconds = 5)
$ErrorActionPreference = 'Stop'
$hostPath = (Resolve-Path $HostExe).Path
$python = (Get-Command python.exe).Source
$root = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString()))
$native = Join-Path $root 'native.exe'
$code = @'
import os, sys
sys.path.insert(0, sys.argv[1])
from smooth_plugin import Island, serve
def view(click):
    item = Island(str(os.getpid()))
    item.row("Example", chart=[0.2, 0.7, 0.5], id="row")
    return item
serve(view)
'@
function Read-Reply($p) {
    $line = $p.StandardOutput.ReadLineAsync()
    if (!$line.Wait(15000) -or !$line.Result) { throw 'No benchmark reply' }
    $line.Result
}
function Measure-Idle($mode, $count) {
    $dir = New-Item -ItemType Directory -Path (Join-Path $root "$mode-$count")
    $si = [Diagnostics.ProcessStartInfo]::new($hostPath)
    $si.WorkingDirectory = $dir.FullName
    $si.UseShellExecute = $false
    $si.CreateNoWindow = $true
    $si.RedirectStandardInput = $true
    $si.RedirectStandardOutput = $true
    $si.ArgumentList.Add("$count")
    if ($mode -eq "Python") {
        foreach ($arg in $python, "-B", "-S", "-c", $code, $PSScriptRoot) { $si.ArgumentList.Add($arg) }
    } else {
        $si.ArgumentList.Add($native)
    }
    $p = [Diagnostics.Process]::Start($si)
    $children = @()
    try {
        for ($i = 0; $i -lt $count; $i++) {
            $children += [Diagnostics.Process]::GetProcessById([int](Read-Reply $p))
        }
        if ((Read-Reply $p) -ne 'ready') { throw 'Invalid handshake' }
        $group = @($p) + $children
        $before = ($group.TotalProcessorTime.TotalMilliseconds | Measure-Object -Sum).Sum
        if ($p.WaitForExit(1000 * $Seconds)) { throw 'Host exited early' }
        foreach ($proc in $group) { $proc.Refresh() }
        $after = ($group.TotalProcessorTime.TotalMilliseconds | Measure-Object -Sum).Sum
        $childBytes = ($children | Measure-Object PrivateMemorySize64 -Sum).Sum
        [pscustomobject]@{
            Mode = $mode
            Count = $count
            HostPrivateMiB = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
            ChildPrivateMiB = [math]::Round($childBytes / 1MB, 2)
            IdleSeconds = $Seconds
            GroupCpuMs = [math]::Round($after - $before, 2)
        }
        $p.StandardInput.Close()
        if (!$p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw "Host failed" }
        foreach ($child in $children) {
            if (!$child.WaitForExit(5000)) { throw "Plugin still running after shutdown" }
        }
    } finally {
        if (!$p.HasExited) { $p.Kill($true) }
        foreach ($child in $children) { $child.Dispose() }
        $p.Dispose()
    }
}
try {
    rustc -O (Join-Path $PSScriptRoot 'native.rs') -o $native
    if ($LASTEXITCODE) { throw 'Cannot build native example' }
    Measure-Idle 'None' 0
    foreach ($mode in 'Rust', 'Python') {
        foreach ($count in 1, 5) { Measure-Idle $mode $count }
    }
} finally {
    Remove-Item -LiteralPath $root.FullName -Recurse -Force
}
