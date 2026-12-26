param([switch]$UseExistingBuild)
$ErrorActionPreference="Stop"
Set-Location "$PSScriptRoot\.."
if (!$UseExistingBuild) {
    cargo build --release --locked -p smooth-shell
    if ($LASTEXITCODE) { throw "Build failed" }
}
$version = & .\target\release\smooth.exe --version | Out-String
if ($LASTEXITCODE -or $version.Trim() -ne "Smooth 0.8.7") { throw "Expected Smooth 0.8.7, got $version" }
New-Item -ItemType Directory -Force out | Out-Null
Compress-Archive -Path crates,Cargo.toml,Cargo.lock,LICENSE,README.md -DestinationPath out/source.zip -Force

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=[IO.Compression.ZipFile]::Open("$PWD\out\source.zip","Update")
try {
    foreach ($name in "Setup.cs","build.ps1") {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$PWD\setup\$name","setup/$name") | Out-Null
    }
} finally { $zip.Dispose() }
& "$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 /optimize+ /win32icon:crates/shell/res/smooth.ico /win32manifest:crates/shell/res/smooth.manifest /resource:target/release/smooth.exe,smooth.exe /resource:out/source.zip,source.zip /out:out/Smooth-Setup-0.8.7.exe .\setup\Setup.cs
if ($LASTEXITCODE) { throw "Packaging failed" }
