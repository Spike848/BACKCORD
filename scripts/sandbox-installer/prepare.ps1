# Gets the check of BACKCORD's Windows installer ready for Windows Sandbox: a
# new folder with copies of the installers, check.ps1 and a .wsb file. It runs
# no installer and starts nothing: opening the .wsb, by hand, does. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/sandbox-installer/prepare.ps1 -New SETUP.exe [-Old OLDER-SETUP.exe] [-Output FOLDER]
# Without -Old, what needs an older version is skipped. See docs/packaging.md.
param(
  [Parameter(Mandatory = $true)][string]$New,
  [string]$Old = '',
  [string]$Output = (Join-Path ([IO.Path]::GetTempPath()) ('backcord-installer-check-' + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)
$ErrorActionPreference = 'Stop'
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $Output) { throw "$Output is already there; name a folder that isn't." }
foreach ($setup in @($New, $Old) | Where-Object { $_ }) {
  if (-not (Test-Path -LiteralPath $setup -PathType Leaf)) { throw "There's no $setup." }
}
$check = Join-Path $Output 'check'
$results = Join-Path $Output 'results'
New-Item -ItemType Directory -Path $check, $results | Out-Null
Copy-Item -LiteralPath $New -Destination (Join-Path $check 'new-setup.exe')
if ($Old) { Copy-Item -LiteralPath $Old -Destination (Join-Path $check 'old-setup.exe') }
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'check.ps1') -Destination $check
$config = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'installer.wsb.in'))
$config = $config.Replace('@CHECK@', [Security.SecurityElement]::Escape($check)).Replace('@RESULTS@', [Security.SecurityElement]::Escape($results))
$file = Join-Path $Output 'installer.wsb'
[IO.File]::WriteAllText($file, $config, (New-Object Text.UTF8Encoding $false))
foreach ($setup in Get-ChildItem -LiteralPath $check -Filter '*-setup.exe') {
  '{0}  {1}' -f (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $setup.Name
}
if (-not (Test-Path -LiteralPath (Join-Path $env:windir 'System32\WindowsSandbox.exe'))) {
  'Windows Sandbox is off on this PC: turn it on in "Turn Windows features on or off" (Windows Pro or Enterprise).'
}
"Open $file to run the check in Windows Sandbox."
"Its report will be $(Join-Path $results 'report.txt')."
