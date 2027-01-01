# Offline tests use inert bytes. No program is installed in a real profile or started.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) "smooth-test-$([guid]::NewGuid())"
$folder = Join-Path $root 'addons\example'
New-Item -ItemType Directory -Path "$folder\bin","$folder\data" | Out-Null
$program = "$folder\bin\Sample.exe"
$manifest = "$folder\manifest.toml"
$payload = "$root\sample.bin"
$tool = Join-Path $PSScriptRoot 'companion.ps1'
$opts = @{ ProfilePath=$root; Id='example'; Executable='Sample.exe' }
$utf = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText($manifest,"name='Sample'`nrepository='demo/example'`nversion='1.0.0'",$utf)
[IO.File]::WriteAllText("$manifest.sha256",(Get-FileHash $manifest).Hash,$utf)
[IO.File]::WriteAllText("$root\addons.json",'{"items":{"example":{"enabled":false}}}',$utf)
[IO.File]::WriteAllText($payload,'a sample',$utf)
[IO.File]::WriteAllText("$folder\data\example.json",'preserve me',$utf)
$expected = (Get-FileHash $payload).Hash
$manifestDigest = (Get-FileHash $manifest).Hash

# A test double for the two GitHub CLI calls made by the update command.
function gh {
    $global:LASTEXITCODE = 0
    if ($args[1] -eq 'view') {
        $base = 'https://github.com/demo/example/releases/download/v1.0.0'
        return @{ tagName='v1.0.0'; assets=@(
            @{name='example.toml';size=60;digest="sha256:$manifestDigest";url="$base/example.toml"},
            @{name='Sample.exe';size=8;digest="sha256:$expected";url="$base/Sample.exe"}
        ) } | ConvertTo-Json -Depth 4
    }
    if ($args[1] -ne 'download') { throw 'Unexpected command' }
    Copy-Item -LiteralPath $payload -Destination $args[-1]
}
function Assert-Rejection([scriptblock]$Operation,[string]$Message) {
    try { & $Operation | Out-Null } catch {
        if ($_.Exception.Message -like "*$Message*") { return }
        throw
    }
    throw "Expected rejection for $Message"
}
$update = { & $tool @opts -Action Update -Repository demo/example -Asset Sample.exe }
& $update | Out-Null
& $update | Out-Null
$status = & $tool @opts -Action Status
if ($status.SHA256 -ne $expected -or $status.ProcessIds.Count -ne 0) { throw 'Unexpected state' }
Assert-Rejection { & $tool @opts -Action Start } 'Enable this add-on'
foreach ($text in 'sample 2','sample 3') {
    [IO.File]::WriteAllText($payload,$text,$utf)
    $expected = (Get-FileHash $payload).Hash
    & $update | Out-Null
}
[IO.File]::AppendAllText("$program.previous",'changed')
Assert-Rejection { & $tool @opts -Action Rollback } 'SHA-256 mismatch'
if ((Get-FileHash $program).Hash -ne $expected) { throw 'Rollback replaced a valid EXE with damaged bytes' }
[IO.File]::WriteAllText("$program.previous",'sample 2',$utf)
$expected = (Get-FileHash "$program.previous").Hash
$restored = & $tool @opts -Action Rollback
if ($restored.SHA256 -ne $expected -or (Test-Path -LiteralPath "$program.previous")) { throw 'Rollback failed' }
[IO.File]::AppendAllText($payload,'changed')
Assert-Rejection $update 'Release checksum mismatch'
if ((Get-FileHash $program).Hash -ne $expected -or [IO.File]::ReadAllText("$folder\data\example.json") -ne 'preserve me') { throw 'Update damaged the installed version' }
$manifestDigest = '0'*64
Assert-Rejection $update 'matching manifest'
[IO.File]::AppendAllText($program,'changed')
Assert-Rejection { & $tool @opts -Action Status } 'SHA-256 mismatch'
"Companion checks passed in $root"
