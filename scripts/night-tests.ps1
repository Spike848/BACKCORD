# Runs scripts/windows-tests.ps1 unattended, as at night, and says what changed
# since the last run: which tests broke, which work again. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/night-tests.ps1
#     [-Build '~/src/backcord'] [-BuildHours 3] [-Quick] [-Idle 20] [-Room 30]
#     [-Keep 30] [-From FOLDER] [-Folder FOLDER]
#     [-Weigh NEW.exe -Accepted FILE]
#   ... -SelfTest    its rules, on made-up results
# It makes no scheduled task: docs/windows-beta.md has the command to give one.
# -Build builds the tests first in the checkout at that path in WSL, as it is:
# nothing is copied there, and the report says how it differs from this one.
# Before anything it looks once, and doesn't run when another night's run is on,
# the PC is on its battery, someone used the mouse or keyboard in the last -Idle
# minutes (0 doesn't ask), a disk it needs has less than -Room GB free, or cargo
# already builds in WSL. While it runs, the PC doesn't go to sleep by itself.
# -Weigh then has scripts/check-weight.ps1 say whether that build is heavier or
# slower to start than the last accepted one, which FILE names: 16 minutes or
# more of windows behind the others, unless someone is back at the PC.
# Each run leaves a folder in -Folder, target\night unless given: report.txt,
# output.log, results.log and, with -Weigh, weight.log; latest.txt there is the last report. The last
# -Keep runs stay. Nothing is sent anywhere.
# It exits with 0 when all passed, 1 when a test failed or the build is heavier or
# slower, 2 when it can't tell, as after a failed build, and 3 when it didn't run for one of the reasons above.
param([string]$Build = '', [ValidateRange(0.01, 24)][double]$BuildHours = 3, [switch]$Quick,
  [ValidateRange(0, 1440)][int]$Idle = 20, [ValidateRange(0, 10000)][int]$Room = 30,
  [ValidateRange(2, 1000)][int]$Keep = 30, [string]$From = '', [string]$Folder = '',
  [string]$Weigh = '', [string]$Accepted = '', [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$plain = New-Object Text.UTF8Encoding $false
$invariant = [Globalization.CultureInfo]::InvariantCulture
$named = '^\d{4}-\d{2}-\d{2}-\d{6}$'

# A run's results, by the test's name, from the lines windows-tests.ps1 left.
function Read-Results([string[]]$Lines) {
  $found = @{}
  foreach ($line in $Lines) {
    $name, $how, $why, $null = $line -split "`t"
    if ($name -and $how) { $found[$name] = [pscustomobject]@{ How = $how; Why = "$why" } }
  }
  $found
}

# What changed from one run to the next: the names in each heading.
function Compare-Results([hashtable]$Before, [hashtable]$Now) {
  $broke = @(); $still = @(); $fixed = @(); $new = @(); $out = @()
  foreach ($name in @($Now.Keys | Sort-Object)) {
    $was = if ($Before.ContainsKey($name)) { $Before[$name].How } else { '' }
    switch ($Now[$name].How) {
      'failed' { if ($was -eq 'failed') { $still += $name } else { $broke += $name } }
      'ok' { if ($was -eq 'failed') { $fixed += $name } }
      default { $out += $name }
    }
    if (-not $was) { $new += $name }
  }
  $gone = @($Before.Keys | Where-Object { -not $Now.ContainsKey($_) } | Sort-Object)
  [pscustomobject]@{ Broke = $broke; Still = $still; Fixed = $fixed; New = $new; Gone = $gone; Out = $out }
}

# The runs to delete: all but the last ones, and never the last that finished,
# which the next is compared with.
function Get-Old([string[]]$Runs, [string[]]$Finished, [int]$Kept) {
  $sorted = @($Runs | Where-Object { $_ -match $named } | Sort-Object -Descending)
  $last = @($Finished | Sort-Object -Descending | Select-Object -First 1)
  @($sorted | Select-Object -Skip $Kept | Where-Object { $last -notcontains $_ })
}

function Format-Names([string]$Heading, [string[]]$Names, [hashtable]$Why) {
  if (-not $Names) { return }
  "${Heading}:"
  foreach ($name in $Names) {
    if ($Why -and $Why[$name].Why) { "  ${name}: $($Why[$name].Why)" } else { "  $name" }
  }
  ''
}

# The exit code of the tests and of the weighing together: what failed first,
# then what can't be told.
function Join-Codes([int]$Tests, [int]$Weight) {
  if ($Tests -eq 1 -or $Weight -eq 1) { 1 } elseif ($Tests) { $Tests } elseif ($Weight) { 2 } else { 0 }
}

# What check-weight.ps1 found, without its progress and its table.
function Get-WeightLines([string[]]$Lines) {
  @($Lines | Where-Object { $_ -cmatch "^(HEAVIER|SLOWER|Warning|CAN'T TELL|Not heavier|First frame|On the preview|Once more|Twice in a row|It wasn't found|against )" })
}

if ($SelfTest) {
  $wrong = 0
  function Test-Same([string]$What, $Got, $Wanted) {
    if ("$Got" -cne "$Wanted") { $script:wrong++; "WRONG  ${What}: '$Got', not '$Wanted'" } else { "ok     $What" }
  }
  $before = Read-Results @("a`tok`t`t0.1", "b`tfailed`tfailed (101)`t0.2", "c`tfailed`tran long`t9.0", "d`tok`t`t0.1", "e`tleft out`ttypes`t0", '')
  $now = Read-Results @("a`tfailed`tfailed (101)`t0.1", "b`tok`t`t0.2", "c`tfailed`tran long`t9.0", "e`tleft out`ttypes`t0", "f`tok`t`t0.1", "g`tfailed`tdid not run`t0.1")
  $told = Compare-Results $before $now
  Test-Same 'a test that broke, and a new one that fails' $told.Broke 'a g'
  Test-Same 'one that still fails' $told.Still 'c'
  Test-Same 'one that works again' $told.Fixed 'b'
  Test-Same 'the new ones' $told.New 'f g'
  Test-Same 'one that is gone' $told.Gone 'd'
  Test-Same 'one left out' $told.Out 'e'
  Test-Same 'why it failed' $now['a'].Why 'failed (101)'
  $first = Compare-Results @{} $now
  Test-Same 'a first run breaks what fails' $first.Broke 'a c g'
  $runs = '2026-12-01-030000', '2026-12-02-030000', '2026-12-03-030000', '2026-12-04-030000', 'kept by hand'
  Test-Same 'the oldest go' (Get-Old $runs @($runs[3]) 2) '2026-12-02-030000 2026-12-01-030000'
  Test-Same 'the last that finished stays' (Get-Old $runs @($runs[0], $runs[1]) 2) '2026-12-01-030000'
  Test-Same 'few runs all stay' (Get-Old $runs @() 9) ''
  Test-Same 'nothing under an empty heading' (Format-Names 'Broke' @() $now) ''
  Test-Same 'a heading and why' (Format-Names 'Broke' @('a') $now) 'Broke:   a: failed (101) '
  Test-Same 'both codes' ((@(0, 0), @(0, 1), @(0, 2), @(1, 0), @(1, 2), @(2, 1), @(2, 0), @(101, 0) | ForEach-Object { Join-Codes $_[0] $_[1] }) -join ' ') '0 1 2 1 1 1 2 101'
  $weighed = 'against a.exe', 'pair 1 of 5: base', 'private     new   170 MB', 'HEAVIER: private: 182 MB', "Once more, for private alone.", 'samples: x', 'Twice in a row: private.'
  Test-Same 'what the weighing found' ((Get-WeightLines $weighed) -join '|') 'against a.exe|HEAVIER: private: 182 MB|Once more, for private alone.|Twice in a row: private.'
  if ($wrong) { "$wrong wrong"; exit 1 }
  exit 0
}

$repository = Split-Path $PSScriptRoot
$paths = $ExecutionContext.SessionState.Path
if (-not $From) { $From = Join-Path $repository 'target\windows-tests' }
if (-not $Folder) { $Folder = Join-Path $repository 'target\night' }
$From = $paths.GetUnresolvedProviderPathFromPSPath($From)
$Folder = $paths.GetUnresolvedProviderPathFromPSPath($Folder)
if ([bool]$Weigh -ne [bool]$Accepted) { throw '-Weigh and -Accepted go together' }
if ($Weigh) {
  $Weigh = $paths.GetUnresolvedProviderPathFromPSPath($Weigh)
  $Accepted = $paths.GetUnresolvedProviderPathFromPSPath($Accepted)
}
if ($Build -and $Build -notmatch '^[~/\w.-]+$') { throw '-Build is a path in WSL, without spaces' }
[void](New-Item -ItemType Directory -Force $Folder)
$latest = Join-Path $Folder 'latest.txt'

# Held open while a run is on: Windows lets go of it however the run ends.
try { $lock = [IO.File]::Open((Join-Path $Folder 'lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
catch [IO.IOException] { "NOT RUN: another night's run is on"; exit 3 }

Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Night {
  [StructLayout(LayoutKind.Sequential)] struct Input { public uint Size, Time; }
  [StructLayout(LayoutKind.Sequential)] struct Power { public byte Plugged, Battery, Percent, Saving; public uint Left, Full; }
  [DllImport("user32")] static extern bool GetLastInputInfo(ref Input input);
  [DllImport("kernel32")] static extern bool GetSystemPowerStatus(out Power power);
  [DllImport("kernel32")] static extern uint SetThreadExecutionState(uint state);
  public static double IdleMinutes() {
    var input = new Input(); input.Size = 8;
    if (!GetLastInputInfo(ref input)) return double.MaxValue;
    return unchecked((uint)Environment.TickCount - input.Time) / 60000.0;
  }
  public static bool OnBattery() { Power power; return GetSystemPowerStatus(out power) && power.Plugged == 0; }
  // ES_CONTINUOUS, with ES_SYSTEM_REQUIRED while awake.
  public static void StayAwake(bool awake) { SetThreadExecutionState(awake ? 0x80000001u : 0x80000000u); }
}
'@

# Why it shouldn't run now, looked at once.
function Get-Refusal {
  if ([Night]::OnBattery()) { return 'the PC runs on its battery' }
  if ($Idle -and [Night]::IdleMinutes() -lt $Idle) { return "someone used the PC in the last $Idle minutes" }
  $places = @($repository, $Folder, $From, [IO.Path]::GetTempPath())
  if ($Build) {
    # Where the default distribution's disk is, as WSL keeps it.
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss'
    $id = (Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue).DefaultDistribution
    if ($id) { $places += "$((Get-ItemProperty -LiteralPath "$key\$id" -ErrorAction SilentlyContinue).BasePath)" }
  }
  $disks = $places | ForEach-Object { $_ -replace '^\\\\\?\\', '' } | Where-Object { $_ -match '^[A-Za-z]:' } |
    ForEach-Object { $_.Substring(0, 1).ToUpperInvariant() } | Sort-Object -Unique
  foreach ($disk in $disks) {
    $free = [math]::Floor((New-Object IO.DriveInfo $disk).AvailableFreeSpace / 1GB)
    if ($free -lt $Room) { return "${disk}: has $free GB free, of the $Room it wants" }
  }
  if ($Build) {
    & wsl.exe -e pgrep -x 'cargo|rustc' | Out-Null
    if ($LASTEXITCODE -eq 0) { return 'cargo already builds in WSL' }
  }
  ''
}

# The commit here, and how the copy in WSL differs.
function Get-Sources {
  $git = Get-Command git.exe -ErrorAction SilentlyContinue
  if (-not $git) { return "Which sources: unknown, there's no git here" }
  $ErrorActionPreference = 'Continue'
  $commit = & $git.Source -C $repository rev-parse --short HEAD 2>$null
  if ($LASTEXITCODE -ne 0) { return 'Which sources: unknown, this is no checkout' }
  $changes = @(& $git.Source -C $repository status --porcelain 2>$null).Count
  "Here: commit $commit, with $changes files changed since"
  if (-not $Build) { return }
  $names = Join-Path $Folder 'names'
  try {
    # To a file as it comes: the names are apart by zeros.
    $listing = Start-Process $git.Source -ArgumentList 'ls-files -z --cached --others --exclude-standard' -WorkingDirectory $repository -RedirectStandardOutput $names -NoNewWindow -Wait -PassThru
    $here = & wsl.exe -e wslpath -a ($repository -replace '\\', '/')
    $list = & wsl.exe -e wslpath -a ($names -replace '\\', '/')
    if ($listing.ExitCode -ne 0 -or -not $here -or -not $list -or "$here$list".Contains("'")) { $said = @() }
    else { $said = @(& wsl.exe -e bash -c "python3 '$here/scripts/windows_tests.py' compare '$list' '$here' $Build" 2>$null) }
  } finally { Remove-Item -LiteralPath $names -ErrorAction SilentlyContinue }
  # Its last line says that it went through them all.
  if ($said.Count -eq 0 -or $said[-1] -ne 'compared') { return "Tested: $Build in WSL; how it differs couldn't be told" }
  $apart = @($said | Select-Object -SkipLast 1)
  if (-not $apart) { return "Tested: $Build in WSL, the same as here" }
  "Tested: $Build in WSL, NOT the same as here: $($apart.Count) files differ"
  $apart | Select-Object -First 20 | ForEach-Object { "  $($_ -replace "`t", ': ')" }
  if ($apart.Count -gt 20) { "  and $($apart.Count - 20) more" }
}

$code = 2
try {
  $refusal = Get-Refusal
  if ($refusal) {
    $line = "NOT RUN: $refusal"
    [IO.File]::WriteAllText($latest, "$line`r`n$((Get-Date).ToString('yyyy-MM-dd HH:mm', $invariant))`r`n", $plain)
    $line; $code = 3
  } else {
    [Night]::StayAwake($true)
    $began = Get-Date
    $run = Join-Path $Folder $began.ToString('yyyy-MM-dd-HHmmss', $invariant)
    [void](New-Item -ItemType Directory $run)
    $sources = @(Get-Sources)
    $results = Join-Path $run 'results.tsv'; $output = Join-Path $run 'output.log'
    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'windows-tests.ps1'),
      '-From', $From, '-Results', $results)
    if ($Build) { $arguments += '-Build', $Build, '-BuildHours', $BuildHours.ToString($invariant) }
    if ($Quick) { $arguments += '-Quick' }
    # What cargo says of its progress comes as errors, and is none. Its empty
    # lines come under the error's own name.
    $ErrorActionPreference = 'Continue'
    & (Get-Process -Id $PID).Path $arguments 2>&1 | ForEach-Object { "$_" -replace '^System\.Management\.Automation\.RemoteException$', '' } | Out-File -LiteralPath $output -Encoding utf8
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    $took = '{0:0} minutes' -f ((Get-Date) - $began).TotalMinutes

    $said = Join-Path $From 'results.log'
    if ((Test-Path -LiteralPath $said) -and (Get-Item -LiteralPath $said).LastWriteTime -ge $began) {
      Copy-Item -LiteralPath $said -Destination $run
    }
    $report = @()
    if (-not (Test-Path -LiteralPath $results)) {
      # Cut short, or never begun: whatever it exited with, that's no answer.
      $code = 2
      $lines = @(Get-Content -LiteralPath $output -Encoding UTF8 | Where-Object { $_.Trim() })
      $built = $lines | Where-Object { $_ -match '^the build failed \((\d+)\)$' } | Select-Object -Last 1
      $why = if (-not $built) { 'the tests did not finish' }
      elseif ($built -match '\((124|137)\)') { "the build took more than $BuildHours hours" }
      else { $built }
      $report += "NOT RUN: $why", ''
      $report += $sources
      $report += '', "The end of output.log, after ${took}:"
      $report += $lines | Select-Object -Last 15 | ForEach-Object { "  $_" }
    } else {
      $now = Read-Results (Get-Content -LiteralPath $results -Encoding UTF8)
      $last = Get-ChildItem -LiteralPath $Folder -Directory |
        Where-Object { $_.Name -match $named -and $_.FullName -ne $run -and (Test-Path -LiteralPath (Join-Path $_.FullName 'results.tsv')) } |
        Sort-Object Name | Select-Object -Last 1
      $before = @{}
      if ($last) { $before = Read-Results (Get-Content -LiteralPath (Join-Path $last.FullName 'results.tsv') -Encoding UTF8) }
      $told = Compare-Results $before $now
      $failed = $told.Broke.Count + $told.Still.Count
      $passed = $now.Count - $failed - $told.Out.Count
      $word = if ($failed) { 'FAILED' } elseif ($passed) { 'PASSED' } else { 'NOT RUN' }
      $report += "${word}: $passed passed, $failed failed, $($told.Out.Count) left out, in $took", ''
      $report += $sources
      $report += if ($last) { "Compared with $($last.Name)" } else { 'The first run: nothing to compare it with' }
      $report += ''
      $report += Format-Names $(if ($last) { 'Fails now, and not last time' } else { 'Fails' }) $told.Broke $now
      $report += Format-Names 'Still fails' $told.Still $now
      $report += Format-Names 'Works again' $told.Fixed $null
      if ($last) {
        $report += Format-Names 'New' $told.New $null
        $report += Format-Names 'No longer there' $told.Gone $null
      }
      $report += Format-Names 'Left out' $told.Out $now
    }
    if ($Weigh) {
      $weight = Join-Path $run 'weight.log'
      $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-weight.ps1'),
        '-New', $Weigh, '-Accepted', $Accepted, '-Idle', $Idle, '-Out', (Join-Path $run 'weight.jsonl'))
      $ErrorActionPreference = 'Continue'
      & (Get-Process -Id $PID).Path $arguments 2>&1 | ForEach-Object { "$_" } | Out-File -LiteralPath $weight -Encoding utf8
      $code = Join-Codes $code $LASTEXITCODE
      $ErrorActionPreference = 'Stop'
      $report += '', "The weight of $(Split-Path $Weigh -Leaf):"
      $report += Get-WeightLines (Get-Content -LiteralPath $weight -Encoding UTF8) | ForEach-Object { "  $_" }
    }
    $text = ($report -join "`r`n").TrimEnd() + "`r`n"
    [IO.File]::WriteAllText((Join-Path $run 'report.txt'), $text, $plain)
    [IO.File]::WriteAllText($latest, $text, $plain)
    $text

    $runs = @(Get-ChildItem -LiteralPath $Folder -Directory | Where-Object { $_.Name -match $named })
    $finished = @($runs | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'results.tsv') } | ForEach-Object Name)
    foreach ($old in Get-Old @($runs | ForEach-Object Name) $finished $Keep) {
      Remove-Item -LiteralPath (Join-Path $Folder $old) -Recurse -Force -ErrorAction SilentlyContinue
    }
  }
} finally {
  [Night]::StayAwake($false)
  $lock.Dispose()
}
exit $code
