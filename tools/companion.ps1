# Run this tool yourself. Smooth never runs it or interprets a command from a manifest.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Status','Update','Rollback','Start','Stop','Restart')][string]$Action,
    [Parameter(Mandatory)][ValidatePattern('^[a-z0-9_-]{1,40}\z')][string]$Id,
    [Parameter(Mandatory)][ValidatePattern('^[a-z0-9_-]{1,64}\.exe\z')][string]$Executable,
    [ValidatePattern('^[a-z0-9][a-z0-9_-]{0,38}/[a-z0-9_-][a-z0-9._-]{0,99}\z')][string]$Repository,
    [ValidatePattern('^[a-z0-9_-][a-z0-9._-]{0,119}\.(exe|zip)\z')][string]$Asset,
    [string]$ProfilePath = $(if ($env:SMOOTH_HOME) { $env:SMOOTH_HOME } else { Join-Path $env:LOCALAPPDATA 'Smooth' }),
    [switch]$Demo
)
$ErrorActionPreference = 'Stop'
if ($Id -cnotmatch '^[a-z0-9_-]{1,40}\z' -or @($Id,$Executable.Split('.')[0]) -match '^(con|nul|aux|prn|com\d|lpt\d)$') { throw 'Invalid provider or executable name' }
if (![IO.Path]::IsPathRooted($ProfilePath)) { throw 'Use an absolute profile path' }
$root = (Get-Item -LiteralPath $ProfilePath).FullName
$addons = Join-Path $root 'addons'
$folder = Join-Path $addons $Id
$bin = Join-Path $folder 'bin'
$exe = Join-Path $bin $Executable
$manifest = Join-Path $folder 'manifest.toml'
$utf = [Text.UTF8Encoding]::new($false)
$limit = 64MB

function Assert-PlainPath([string]$Path, [bool]$Directory) {
    $item = Get-Item -Force -LiteralPath $Path
    if ($item.PSIsContainer -ne $Directory -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected file type or link at $Path"
    }
}
foreach ($dir in $root,$addons,$folder,$bin,(Join-Path $folder 'data')) { Assert-PlainPath $dir $true }
function Get-VerifiedHash([string]$Path, [long]$Maximum) {
    Assert-PlainPath $Path $false
    Assert-PlainPath "$Path.sha256" $false
    if ((Get-Item -LiteralPath $Path).Length -gt $Maximum -or (Get-Item -LiteralPath "$Path.sha256").Length -gt 80) { throw "Size limit exceeded for $Path" }
    $actual = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
    if ($actual -ne [IO.File]::ReadAllText("$Path.sha256").Trim()) { throw "SHA-256 mismatch for $Path" }
    return $actual
}
function Get-Companion {
    Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($Executable)) -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe }
}
function Read-ZipEntry($Archive, [string]$Name, [long]$Maximum) {
    $matchesInZip = @($Archive.Entries | Where-Object { $_.FullName.Replace('\','/') -ceq $Name })
    if ($matchesInZip.Count -ne 1 -or $matchesInZip[0].Length -lt 1 -or $matchesInZip[0].Length -gt $Maximum) { throw "Missing, duplicate or oversized $Name" }
    $stream = $matchesInZip[0].Open()
    $output = [IO.MemoryStream]::new()
    try {
        $buffer = [byte[]]::new(65536)
        while (($n = $stream.Read($buffer,0,$buffer.Length)) -gt 0) {
            if ($output.Length + $n -gt $Maximum) { throw "Oversized $Name" }
            $output.Write($buffer,0,$n)
        }
        return ,$output.ToArray()
    } finally { $stream.Dispose(); $output.Dispose() }
}
function Set-CompanionFile([string]$Source, [string]$Digest, [switch]$Rollback) {
    if ((Get-FileHash -LiteralPath $Source).Hash -ne $Digest) { throw 'Companion checksum mismatch' }
    if (Get-Companion) { throw 'Stop the running companion first' }
    $side = "$exe.sha256"
    $old = [IO.File]::Exists($exe)
    $backup = "$exe.previous"
    if ($old -or [IO.File]::Exists($side)) {
        if ((Get-VerifiedHash $exe $limit) -eq $Digest) { return }
    }
    if ($Rollback) {
        if (!$old) { throw 'No installed companion' }
        $backup = Join-Path $bin ([Guid]::NewGuid().ToString('N'))
    } else {
        if ((Test-Path -LiteralPath $backup) -or (Test-Path -LiteralPath "$backup.sha256")) {
            [void](Get-VerifiedHash $backup $limit)
        }
        [IO.File]::WriteAllText("$Source.sha256",$Digest.ToLowerInvariant(),$utf)
    }
    if ($old) {
        [IO.File]::Replace($Source,$exe,$backup)
        try { [IO.File]::Replace("$Source.sha256",$side,"$backup.sha256") }
        catch { [IO.File]::Replace($backup,$exe,$Source); throw }
    } else {
        [IO.File]::Move($Source,$exe)
        try { [IO.File]::Move("$Source.sha256",$side) }
        catch { [IO.File]::Move($exe,$Source); throw }
    }
    [void](Get-VerifiedHash $exe $limit)
    if ($Rollback) {
        [IO.File]::Delete($backup)
        [IO.File]::Delete("$backup.sha256")
    }
}
function Update-Companion {
    if (!$Repository -or !$Asset) { throw 'Supply the trusted GitHub repository and exact release asset name' }
    if (Get-Companion) { throw 'Stop the running companion first' }
    $release = gh release view -R "github.com/$Repository" --json tagName,isDraft,isPrerelease,assets | ConvertFrom-Json
    if ($LASTEXITCODE -or !$release -or $release.isDraft -or $release.isPrerelease -or $release.tagName -cnotmatch '^v?\d+\.\d+\.\d+\z') { throw 'Expected a stable GitHub release' }
    function Get-AssetHash([string]$Name) {
        $entry = @($release.assets | Where-Object { $_.name -ceq $Name })
        if ($entry.Count -ne 1 -or $entry[0].size -lt 1 -or $entry[0].size -gt $limit -or
            $entry[0].url -cne "https://github.com/$Repository/releases/download/$($release.tagName)/$Name" -or
            $entry[0].digest -notmatch '^sha256:[0-9a-f]{64}\z') { throw "Invalid release asset $Name" }
        return $entry[0].digest.Substring(7)
    }
    if ((Get-AssetHash "$Id.toml") -ne $manifestHash) { throw 'Install or update the matching manifest in Smooth first' }
    $digest = Get-AssetHash $Asset
    $stage = Join-Path $bin ([Guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $stage)
    $download = Join-Path $stage 'download'
    $source = Join-Path $stage 'candidate'
    try {
        gh release download $release.tagName -R "github.com/$Repository" --pattern $Asset --output $download
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $download).Hash -ne $digest) { throw 'Release checksum mismatch' }
        if ($Asset.EndsWith('.zip')) {
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            $archive = [IO.Compression.ZipFile]::OpenRead($download)
            try {
                # Read only two named entries. No archive path is extracted.
                $entry = "$Id/bin/$Executable"
                [IO.File]::WriteAllBytes($source,(Read-ZipEntry $archive $entry $limit))
                $digest = $utf.GetString((Read-ZipEntry $archive "$entry.sha256" 80)).Trim()
            } finally { $archive.Dispose() }
        } elseif ($Asset -ceq $Executable) {
            [IO.File]::Move($download,$source)
        } else { throw 'The EXE asset must match the requested file name' }
        if ((Get-VerifiedHash $manifest 16KB) -ne $manifestHash) { throw 'Manifest changed during the download' }
        Set-CompanionFile $source $digest
    } finally {
        foreach ($file in $download,$source,"$source.sha256") {
            if ([IO.File]::Exists($file)) { [IO.File]::Delete($file) }
        }
        [IO.Directory]::Delete($stage)
    }
}
$manifestHash = Get-VerifiedHash $manifest 16KB
if ($Action -eq 'Update') { Update-Companion }
if ($Action -eq 'Rollback') {
    $previous = "$exe.previous"
    Set-CompanionFile $previous (Get-VerifiedHash $previous $limit) -Rollback
}
$exeHash = Get-VerifiedHash $exe $limit
$oldHome = $env:SMOOTH_HOME
try {
    $env:SMOOTH_HOME = $root
    $current = @(Get-Companion)
    if ($Action -in 'Stop','Restart' -and $current.Count) {
        foreach ($proc in $current) {
            $info = Get-CimInstance Win32_Process -Filter "ProcessId=$($proc.Id)"
            if ($info.ExecutablePath -ne $exe -or $info.CommandLine -notmatch '(?:^|\s)--listen(?:\s|$)') { throw 'Close the standalone window first' }
        }
        $stop = Start-Process -FilePath $exe -ArgumentList '--stop' -WindowStyle Hidden -WorkingDirectory $bin -PassThru
        if (!$stop.WaitForExit(10000) -or $stop.ExitCode) { throw 'Stop request failed' }
        foreach ($proc in $current) { if (!$proc.WaitForExit(15000)) { throw 'Companion is still running' } }
    }
    if ($Action -in 'Start','Restart') {
        if ((Get-VerifiedHash $exe $limit) -ne $exeHash -or (Get-VerifiedHash $manifest 16KB) -ne $manifestHash) { throw 'Files changed before start' }
        if (Get-Companion) { throw 'Already running' }
        $prefs = [IO.File]::ReadAllText((Join-Path $root 'addons.json')) | ConvertFrom-Json
        if ($prefs.items.$Id.enabled -isnot [bool] -or !$prefs.items.$Id.enabled) { throw 'Enable this add-on in Smooth first' }
        $flags = if ($Demo) { '--listen','--demo' } else { '--listen' }
        $proc = Start-Process -FilePath $exe -ArgumentList $flags -WindowStyle Hidden -WorkingDirectory $bin -PassThru
        if ($proc.WaitForExit(750)) { throw "Listener exited with code $($proc.ExitCode)" }
    }
    [pscustomobject]@{ Addon=$Id; Executable=$exe; SHA256=$exeHash; ProcessIds=@(Get-Companion | ForEach-Object { $_.Id }) }
} finally { $env:SMOOTH_HOME = $oldHome }
