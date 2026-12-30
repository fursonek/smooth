# Run from PowerShell 7. Each child emits one small panel and waits for stdin.
# Only processes started here are measured or stopped.
param([int]$Samples = 5)
$ErrorActionPreference = "Stop"
$python = (Get-Command python.exe).Source
$code = @'
from smooth_plugin import Island, serve
def view(click):
    item = Island("Ready")
    item.row("Example", chart=[0.2, 0.7, 0.5], id="row")
    return item
serve(view)
'@
foreach ($mode in "default", "no-site", "snapshot") {
    for ($n = 1; $n -le $Samples; $n++) {
        $si = [Diagnostics.ProcessStartInfo]::new($python)
        $si.WorkingDirectory = $PSScriptRoot
        $si.UseShellExecute = $false
        $si.CreateNoWindow = $true
        $si.RedirectStandardInput = $true
        $si.RedirectStandardOutput = $true
        $si.ArgumentList.Add("-B")
        if ($mode -ne "default") { $si.ArgumentList.Add("-S") }
        $si.ArgumentList.Add("-c")
        $si.ArgumentList.Add($(if ($mode -eq "snapshot") { $code.Replace("serve", "snapshot") } else { $code }))
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $p = [Diagnostics.Process]::Start($si)
        try {
            if ($mode -eq "snapshot") { $p.StandardInput.WriteLine('{}') }
            $line = $p.StandardOutput.ReadLineAsync()
            if (!$line.Wait(10000) -or !$line.Result.Contains('"Ready"')) { throw "No test frame" }
            $sw.Stop()
            if ($mode -ne "snapshot") {
                $p.Refresh()
                $private = $p.PrivateMemorySize64
                $working = $p.WorkingSet64
                $p.StandardInput.Close()
            }
            if (!$p.WaitForExit(10000) -or $p.ExitCode -ne 0) { throw "Child did not exit cleanly" }
            [pscustomobject]@{
                Mode = $mode
                FirstFrameMs = [math]::Round($sw.Elapsed.TotalMilliseconds, 1)
                ChildCpuMs = [math]::Round($p.TotalProcessorTime.TotalMilliseconds, 2)
                PrivateMiB = if ($mode -ne "snapshot") { [math]::Round($private / 1MB, 2) }
                WorkingSetMiB = if ($mode -ne "snapshot") { [math]::Round($working / 1MB, 2) }
                Exited = $p.HasExited
            }
        } finally {
            if (!$p.HasExited) { $p.Kill() }
            $p.Dispose()
        }
    }
}
