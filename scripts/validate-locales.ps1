[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\target\debug\smooth.exe'),
    [string]$OutputDirectory = (Join-Path ([IO.Path]::GetTempPath()) ('smooth-locale-validation-' + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)

$ErrorActionPreference = 'Stop'

$exePath = (Resolve-Path -LiteralPath $Executable -ErrorAction Stop).Path
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$i18nPath = Join-Path $repoRoot 'crates\core\src\i18n.rs'
$catalogDirectory = Join-Path $repoRoot 'crates\core\src\lang'
$i18nSource = Get-Content -LiteralPath $i18nPath -Raw
$localeList = [regex]::Match($i18nSource, 'languages!\((?<codes>[^)]*)\)')
if (-not $localeList.Success) {
    throw "Could not read the registered locale list from $i18nPath"
}

$locales = @([regex]::Matches($localeList.Groups['codes'].Value, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
$catalogs = @(Get-ChildItem -LiteralPath $catalogDirectory -Filter '*.txt' | ForEach-Object { $_.BaseName })
$missingCatalogs = @($locales | Where-Object { $_ -notin $catalogs })
$unregisteredCatalogs = @($catalogs | Where-Object { $_ -notin $locales })
if ($missingCatalogs.Count -or $unregisteredCatalogs.Count) {
    throw "Locale/catalog mismatch. Missing catalogs: $($missingCatalogs -join ', '); unregistered catalogs: $($unregisteredCatalogs -join ', ')"
}

$views = @(
    'home', 'month', 'notes', 'quick', 'wifi', 'bluetooth', 'sound', 'power',
    'start', 'start-list', 'start-details', 'start-system', 'start-system-details', 'menu-app-layout', 'menu-app-filter', 'search', 'clips', 'weather', 'menu-language', 'welcome0', 'pill-timer',
    'settings-general', 'settings-look', 'settings-bar', 'settings-home', 'settings-search',
    'settings-alerts', 'settings-keys', 'settings-ai', 'settings-feeds', 'settings-privacy',
    'settings-profiles', 'settings-screens', 'settings-about'
)
$lightViews = @('home', 'quick', 'settings-general')
$longClipboardExample = 'The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk. The boat leaves from the second pier.'
$null = New-Item -ItemType Directory -Path $OutputDirectory -Force
$results = [System.Collections.Generic.List[object]]::new()
$failures = [System.Collections.Generic.List[string]]::new()

foreach ($locale in $locales) {
    foreach ($view in $views) {
        foreach ($theme in @('dark', 'light')) {
            if ($theme -eq 'light' -and $view -notin $lightViews) {
                continue
            }

            $imagePath = Join-Path $OutputDirectory "$view-$locale-$theme.png"
            $renderArgs = @('--render', $view, $imagePath, $locale)
            if ($theme -eq 'light') {
                $renderArgs += 'light'
            }

            $output = @(& $exePath @renderArgs 2>&1 | ForEach-Object { "$_" })
            $exitCode = $LASTEXITCODE
            $clipped = @($output | Where-Object { $_ -match '^does not fit: ' } | ForEach-Object { $_ -replace '^does not fit: ', '' })
            $unexpectedClipped = @($clipped | Where-Object { $_ -ne $longClipboardExample -or $view -ne 'clips' })
            $otherOutput = @($output | Where-Object { $_ -notmatch '^does not fit: ' })
            $results.Add([pscustomobject]@{
                Locale                = $locale
                View                  = $view
                Theme                 = $theme
                ExitCode              = $exitCode
                ClippedText           = $clipped -join ' | '
                UnexpectedClippedText = $unexpectedClipped -join ' | '
                Output                = $otherOutput -join ' | '
                Image                 = $imagePath
            })

            if ($exitCode -ne 0) {
                $failures.Add("$locale/$view/$theme exited $exitCode`: $($otherOutput -join ' | ')")
            }
            if ($unexpectedClipped.Count) {
                $failures.Add("$locale/$view/$theme has unexpected clipped text: $($unexpectedClipped -join ' | ')")
            }
        }
    }
}

$reportPath = Join-Path $OutputDirectory 'locale-render-report.csv'
$results | Export-Csv -LiteralPath $reportPath -Encoding utf8

$renderCount = $results.Count
$clippedCount = @($results | Where-Object { $_.UnexpectedClippedText }).Count
$expectedCount = @($results | Where-Object { $_.ClippedText -and -not $_.UnexpectedClippedText }).Count
Write-Output "Rendered $renderCount locale/view/theme combinations; $expectedCount known example clips, $clippedCount unexpected clips."
Write-Output "Images and report: $OutputDirectory"

if ($failures.Count) {
    throw "$($failures.Count) localization validation failure(s). See $reportPath"
}
