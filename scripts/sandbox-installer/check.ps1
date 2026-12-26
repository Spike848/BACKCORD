# Checks BACKCORD's Windows installer inside Windows Sandbox: a clean install,
# an update over an older version, a damaged install, an update cut off
# halfway, and what uninstalling leaves. prepare.ps1 makes the sandbox's
# folder and .wsb file, which starts this. It installs, breaks and uninstalls
# BACKCORD, so anywhere but in the sandbox prepare.ps1 made it refuses before
# doing anything. The report goes to C:\results\report.txt.
$ErrorActionPreference = 'Continue'
$inSandbox = $env:USERNAME -eq 'WDAGUtilityAccount' -and $PSScriptRoot -eq 'C:\check' -and
  (Test-Path -LiteralPath 'C:\results') -and (Test-Path -LiteralPath 'C:\check\new-setup.exe')
if (-not $inSandbox) {
  Write-Host 'This runs only in the Windows Sandbox that prepare.ps1 sets up. Nothing was done.'
  exit 2
}
$app = "$env:LOCALAPPDATA\Programs\BACKCORD"
$company = "$env:LOCALAPPDATA\Spike848"
if ((Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $company)) {
  Write-Host 'BACKCORD is already here, so this is no fresh sandbox. Nothing was done.'
  exit 2
}

$exe = "$app\backcord.exe"
$uninstaller = "$app\unins000.exe"
$data = "$company\BACKCORD\data"
$new = 'C:\check\new-setup.exe'
$old = 'C:\check\old-setup.exe'
$downloads = Join-Path ([IO.Path]::GetTempPath()) 'backcord-update'
$installedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{19FF8D53-8D7E-4E66-91BB-E2F5BE307E9A}_is1'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$discordKey = 'HKCU:\Software\Classes\discord'
$keptLinksKey = 'HKCU:\Software\BACKCORD\DiscordProtocol'
$desktopIcon = Join-Path ([Environment]::GetFolderPath('Desktop')) 'BACKCORD.lnk'
$startIcon = Join-Path ([Environment]::GetFolderPath('Programs')) 'BACKCORD.lnk'
$otherApp = '"C:\Other\Discord.exe" --url -- "%1"'
$report = 'C:\results\report.txt'
$script:failed = 0
Set-Content -LiteralPath $report -Encoding UTF8 -Value "BACKCORD installer check, $(Get-Date -Format s), Windows $([Environment]::OSVersion.Version)"

function Say([string]$line) {
  Write-Host $line
  Add-Content -LiteralPath $report -Encoding UTF8 -Value $line
}
function Check([string]$what, [bool]$ok) {
  if ($ok) { Say "  ok    $what" } else { $script:failed++; Say "  FAIL  $what" }
}
# Runs a program and returns its exit code, or 'timeout' after ending it.
function Invoke-Program([string]$program, [string]$line, [int]$seconds = 300) {
  try {
    if ($line) { $process = Start-Process -FilePath $program -ArgumentList $line -PassThru -ErrorAction Stop }
    else { $process = Start-Process -FilePath $program -PassThru -ErrorAction Stop }
  } catch { return "didn't start: $($_.Exception.Message)" }
  # Without a handle held, Windows PowerShell forgets the exit code.
  $null = $process.Handle
  if (-not $process.WaitForExit($seconds * 1000)) {
    & taskkill.exe /F /T /PID $process.Id 2>&1 | Out-Null
    return 'timeout'
  }
  return $process.ExitCode
}
function Wait-Until([scriptblock]$done, [int]$seconds) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  while ($clock.Elapsed.TotalSeconds -lt $seconds) {
    if (& $done) { return $true }
    Start-Sleep -Milliseconds 300
  }
  return [bool](& $done)
}
function Get-Sum([string]$path) {
  if (Test-Path -LiteralPath $path) { return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }
  return ''
}
function Get-Value([string]$key, [string]$name) {
  $item = Get-Item -LiteralPath $key -ErrorAction SilentlyContinue
  if ($item) { return $item.GetValue($name, $null, 'DoNotExpandEnvironmentNames') }
  return $null
}
# As Update and restart runs it (windows_command in src/update/install.rs).
function Install([string]$setup, [string]$more = '') {
  $code = Invoke-Program $setup ("/SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS $more".Trim())
  Check "Setup ends well (exit code $code)" ($code -eq 0)
}
function Test-Installed([string]$sum) {
  Check 'the program is there, whole' ((Get-Sum $exe) -eq $sum)
  Check 'its uninstaller is there' (Test-Path -LiteralPath $uninstaller)
  Check 'Windows lists it among the installed apps' (Test-Path -LiteralPath $installedKey)
  Check 'the Start menu has it' (Test-Path -LiteralPath $startIcon)
  Check 'backcord:// links open it' ("$(Get-Value 'HKCU:\Software\Classes\backcord\shell\open\command' '')" -like "*$exe*--open-link*")
  Check "nothing of a Setup cut off halfway is left" (-not (Get-ChildItem -LiteralPath $app -Force -Filter 'is-*.tmp'))
  $code = Invoke-Program $exe '--smoke-test' 120
  Check "it starts (--smoke-test, exit code $code)" ($code -eq 0)
}
# Uninstalls, and looks for anything left. The first uninstaller process ends
# before its copy in the temporary folder is done, so this waits for that.
function Uninstall([bool]$deleteData) {
  $line = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
  if ($deleteData) { $line += ' /DELETEDATA=1' }
  $code = Invoke-Program $uninstaller $line
  Check "the uninstaller ends well (exit code $code)" ($code -eq 0)
  $gone = Wait-Until { -not (Test-Path -LiteralPath $app) -and -not (Test-Path -LiteralPath $installedKey) } 60
  Check "the program's folder and its entry are gone" $gone
  if (-not $gone) { Get-ChildItem -LiteralPath $app -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object { Say "        left: $($_.FullName)" } }
  # The copy goes on to its last step, the data.
  $null = Wait-Until { -not (Get-Process -Name '_un*', '_iu*', 'unins*' -ErrorAction SilentlyContinue) } 60
  Check 'nothing of it runs' (-not (Get-Process -Name 'backcord' -ErrorAction SilentlyContinue))
  Check 'the shortcuts are gone' (-not (Test-Path -LiteralPath $startIcon) -and -not (Test-Path -LiteralPath $desktopIcon))
  Check "it doesn't start at sign-in" ($null -eq (Get-Value $runKey 'BACKCORD'))
  foreach ($key in 'Software\Classes\backcord', 'Software\BACKCORD', 'Software\Classes\AppUserModelId\io.github.spike848.BACKCORD') {
    Check "HKCU\$key is gone" (-not (Test-Path -LiteralPath "HKCU:\$key"))
  }
  Check 'the downloaded updates are gone' (-not (Test-Path -LiteralPath $downloads))
  if ($deleteData) { Check 'the data is gone, as asked' (-not (Test-Path -LiteralPath $company)) }
  else { Check 'the data is kept' (Test-Path -LiteralPath "$data\keep-me.txt") }
}
function Add-Data {
  New-Item -ItemType Directory -Force -Path $data, $downloads | Out-Null
  Set-Content -LiteralPath "$data\keep-me.txt" -Value 'kept'
  Set-Content -LiteralPath "$downloads\BACKCORD-0.0.0-windows-x64-setup.log" -Value 'an old log'
}
# discord:// links opened another app, and BACKCORD claims them.
function Add-DiscordClaim {
  New-Item -Force -Path "$discordKey\shell\open\command", $keptLinksKey | Out-Null
  Set-ItemProperty -LiteralPath $discordKey -Name 'URL Protocol' -Value ''
  Set-Item -LiteralPath "$discordKey\shell\open\command" -Value ('"' + $exe + '" --open-link "%1"')
  Set-ItemProperty -LiteralPath $keptLinksKey -Name 'HadCommand' -Value '1'
  Set-ItemProperty -LiteralPath $keptLinksKey -Name 'PreviousCommand' -Value $otherApp
  Set-ItemProperty -LiteralPath $keptLinksKey -Name 'HadUrlProtocol' -Value '1'
}
function Test-DiscordGivenBack {
  Check 'discord:// links open the app that had them' ((Get-Value "$discordKey\shell\open\command" '') -eq $otherApp)
}

Say ''
Say '1. A clean install, then uninstalling with the data kept'
Install $new
$newSum = Get-Sum $exe
Test-Installed $newSum
Check 'a silent install adds no desktop shortcut' (-not (Test-Path -LiteralPath $desktopIcon))
Check "a silent install doesn't start it at sign-in" ($null -eq (Get-Value $runKey 'BACKCORD'))
Add-Data
Add-DiscordClaim
Uninstall $false
Test-DiscordGivenBack

Say ''
Say '2. Uninstalling while BACKCORD runs, with the data deleted'
Install $new
Add-Data
Start-Process -FilePath $exe -ArgumentList '--preview'
Check 'the preview runs' (Wait-Until { [bool](Get-Process -Name 'backcord' -ErrorAction SilentlyContinue) } 30)
Start-Sleep -Seconds 5
Uninstall $true

Say ''
Say '3. A damaged install'
Install $new
Remove-Item -LiteralPath $exe -Force
Say '  with its program missing, Setup again:'
Install $new
Test-Installed $newSum
Set-Content -LiteralPath $exe -Value 'cut short'
Say '  with its program broken, Setup again:'
Install $new
Test-Installed $newSum
Remove-Item -LiteralPath $uninstaller, "$app\unins000.dat" -Force
Say '  with its uninstaller missing, Setup again:'
Install $new
Test-Installed $newSum
Add-Data
Add-DiscordClaim
Remove-Item -LiteralPath $exe -Force
Say '  with its program missing, uninstalled:'
Uninstall $false
Test-DiscordGivenBack
Install $new
Add-Data
Set-Content -LiteralPath $exe -Value 'cut short'
Say '  with its program broken, uninstalled with the data deleted:'
Uninstall $true

if (Test-Path -LiteralPath $old) {
  Say ''
  Say '4. An update over an older version'
  Install $old '/TASKS="desktopicon"'
  $oldSum = Get-Sum $exe
  $oldVersion = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
  Add-Data
  Check 'the older version differs from the new one' ($oldSum -ne $newSum)
  Check 'the desktop shortcut asked for is there' (Test-Path -LiteralPath $desktopIcon)
  Remove-Item -LiteralPath $desktopIcon -Force -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force -Path "$app\licenses\gone-1.0.0" | Out-Null
  Set-Content -LiteralPath "$app\licenses\gone-1.0.0\LICENSE" -Value 'of a library the new version lacks'
  Set-Content -LiteralPath "$app\is-ABCDE.tmp" -Value 'half a file'
  $signIn = '"' + $exe + '" --background'
  Set-ItemProperty -LiteralPath $runKey -Name 'BACKCORD' -Value $signIn
  Install $new
  Test-Installed $newSum
  Say "        from $oldVersion to $((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion)"
  Check 'the data is as it was' (Test-Path -LiteralPath "$data\keep-me.txt")
  Check 'starting at sign-in is as it was' ((Get-Value $runKey 'BACKCORD') -eq $signIn)
  Check "the desktop shortcut that was deleted doesn't come back" (-not (Test-Path -LiteralPath $desktopIcon))
  Check "the older version's notices are gone" (-not (Test-Path -LiteralPath "$app\licenses\gone-1.0.0"))
  Uninstall $true

  Say ''
  Say '5. An update cut off halfway'
  foreach ($wait in 300, 1000, 2000, 4000, 8000) {
    Install $old
    Add-Data
    $setup = Start-Process -FilePath $new -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS' -PassThru
    $null = $setup.Handle
    Start-Sleep -Milliseconds $wait
    $ran = $setup.HasExited
    & taskkill.exe /F /T /PID $setup.Id 2>&1 | Out-Null
    Start-Sleep -Seconds 1
    $sum = Get-Sum $exe
    $which = if ($sum -eq $newSum) { 'the new one' } elseif ($sum -eq $oldSum) { 'the old one' } elseif ($sum) { 'half of one' } else { 'none' }
    Say "  ended after $wait ms$(if ($ran) { ' (it was done already)' }): the program there is $which"
    Check 'the program there is a whole one' ($sum -eq $newSum -or $sum -eq $oldSum)
    Check 'the data is as it was' (Test-Path -LiteralPath "$data\keep-me.txt")
    Say '  Setup again:'
    Install $new
    Test-Installed $newSum
    Uninstall $true
  }
} else {
  Say ''
  Say '4 and 5 (updates) skipped: prepare.ps1 was given no -Old installer.'
}

Say ''
if ($script:failed) { Say "$($script:failed) checks failed." } else { Say 'Every check passed.' }
Say 'Not checked here: the pages and questions of Setup and the uninstaller, SmartScreen, and an update through BACKCORD itself.'
