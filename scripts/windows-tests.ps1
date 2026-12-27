# Runs, on Windows, the tests only Windows compiles, one at a time, each in a
# process and a temporary folder of its own. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/windows-tests.ps1
#     [-Build '~/src/backcord'] [-From FOLDER] [-Only WORD] [-Quick] [-Timeout 300]
#     [-BuildHours 3] [-Results FILE]
# -Build first builds the test programs in WSL, in the checkout at that path
# there, whose sources must be the ones to test. Without it, those in -From
# run, target\windows-tests unless given (scripts/build-windows-tests).
# -Only runs the tests whose name holds the word, -Quick leaves out those that
# need a graphics card or a reader of text. -BuildHours ends the build after
# that long and lets everything else on the PC go before it; without it the
# build takes what it takes. -Results leaves a line for each test in FILE, once
# all have run: its name, ok, failed or left out, why, and the seconds it took.
# scripts/night-tests.ps1 uses both.
# No test it runs changes the registry, opens a microphone or reads BACKCORD's
# data. Those that do, or that type or click, stay out by name of what they
# say they need. It ends only the programs its own tests started.
# It exits with 1 when a test fails, runs too long or leaves something behind,
# 2 when there's nothing to run.
param([string]$Build = '', [string]$From = '', [string]$Only = '', [switch]$Quick, [int]$Timeout = 300,
  [ValidateRange(0, 24)][double]$BuildHours = 0, [string]$Results = '')
$ErrorActionPreference = 'Stop'
$tools = Split-Path $PSScriptRoot
if (-not $From) { $From = Join-Path $tools 'target\windows-tests' }
$From = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($From)
if ($Results) {
  $Results = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Results)
  Remove-Item -LiteralPath $Results -ErrorAction SilentlyContinue
}

if ($Build) {
  # Both go into a line for bash.
  if ($Build -notmatch '^[~/\w.-]+$') { throw '-Build is a path in WSL, without spaces' }
  if ($From -match "['`"]") { throw '-From has a quote in it' }
  $there = & wsl.exe -e wslpath -a ($From -replace '\\', '/')
  if ($LASTEXITCODE -ne 0 -or -not $there) { throw "WSL has no path for $From" }
  # An old list would run old programs if the build failed.
  Remove-Item -LiteralPath (Join-Path $From 'tests.tsv') -ErrorAction SilentlyContinue
  # In WSL, where the compilers run: ending wsl.exe here would leave them at it.
  $limit = if ($BuildHours) { "timeout -k 60 $([int][math]::Ceiling($BuildHours * 3600)) nice -n 15 " } else { '' }
  & wsl.exe -e bash -lc "cd $Build && unset LK_CUSTOM_WEBRTC && ${limit}nix develop path:./nix#windows --command bash scripts/build-windows-tests '$there'"
  if ($LASTEXITCODE -ne 0) { Write-Output "the build failed ($LASTEXITCODE)"; exit 2 }
}
$list = Join-Path $From 'tests.tsv'
if (-not (Test-Path -LiteralPath $list)) {
  Write-Output "no tests in $From. Build them with -Build and the checkout's path in WSL, or with scripts/build-windows-tests there."
  exit 2
}
$tests = @(foreach ($line in Get-Content -LiteralPath $list -Encoding UTF8) {
  $program, $name, $needs = $line -split "`t"
  [pscustomobject]@{ Program = $program; Name = $name; Needs = "$needs" }
})
if ($Only) { $tests = @($tests | Where-Object { $_.Name.Contains($Only) }) }
if ($tests.Count -eq 0) { Write-Output 'no such test'; exit 2 }

$work = Join-Path ([IO.Path]::GetTempPath()) "backcord-tests-$PID"
[void](New-Item -ItemType Directory $work)
$taskkill = Join-Path $env:SystemRoot 'System32\taskkill.exe'

# Runs a test program, and says how it ended and what it wrote.
function Invoke-Program([string]$Program, [string]$Arguments, [string]$Folder) {
  $start = New-Object Diagnostics.ProcessStartInfo $Program
  $start.Arguments = $Arguments; $start.WorkingDirectory = $Folder
  # The whole program's is built without a console: only pipes bring its words.
  $start.UseShellExecute = $false; $start.CreateNoWindow = $true
  $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
  $start.StandardOutputEncoding = [Text.Encoding]::UTF8; $start.StandardErrorEncoding = [Text.Encoding]::UTF8
  # Nothing set for BACKCORD here reaches a test: no sound device, no server.
  foreach ($name in @($start.EnvironmentVariables.Keys)) {
    if ($name -like 'BACKCORD_*') { $start.EnvironmentVariables.Remove($name) }
  }
  foreach ($name in 'TEMP', 'TMP') { $start.EnvironmentVariables[$name] = $Folder }
  $since = Get-Date
  $process = [Diagnostics.Process]::Start($start)
  $said = $process.StandardOutput.ReadToEndAsync(); $wrong = $process.StandardError.ReadToEndAsync()
  $ended = $process.WaitForExit($Timeout * 1000)
  if (-not $ended) {
    # What taskkill says of one that ended by itself is no error of this script.
    $ErrorActionPreference = 'Continue'
    & $taskkill /PID $process.Id /T /F 2>&1 | Out-Null
    [void]$process.WaitForExit(10000)
  }
  # A program it left running may hold the pipes open.
  $text = foreach ($task in $said, $wrong) { if ($task.Wait(5000)) { $task.Result } }
  [pscustomobject]@{
    Ended = $ended; Id = $process.Id; Since = $since
    Code = if ($process.HasExited) { $process.ExitCode } else { -1 }; Text = $text -join "`n"
  }
}

$log = New-Object Text.StringBuilder
$lines = New-Object Text.StringBuilder
$passed = 0; $failed = 0; $out = 0; $at = 0; $known = @{}
try {
  foreach ($test in $tests) {
    # Of the ignored ones, only these are for a person's own account.
    if ($test.Needs -and ($Quick -or $test.Needs -notmatch '^needs a (graphics card|Windows with a language) ?')) {
      $out++; Write-Output "left out  $($test.Name): $($test.Needs)"
      [void]$lines.AppendLine("$($test.Name)`tleft out`t$($test.Needs)`t0"); continue
    }
    $program = Join-Path $From $test.Program
    if (-not $known.ContainsKey($program)) {
      $listed = Invoke-Program $program '--list' $work
      $known[$program] = @($listed.Text -split '\r?\n' | Where-Object { $_.EndsWith(': test') } | ForEach-Object { $_.Substring(0, $_.Length - 6) })
      if ($known[$program].Count -eq 0) { throw "$program lists no tests (it ended with $($listed.Code)): $($listed.Text)" }
    }
    $why = ''; $text = ''; $took = [Diagnostics.Stopwatch]::StartNew()
    if ($known[$program] -notcontains $test.Name) {
      $why = 'is not in the program: build them again'
    } else {
      $folder = Join-Path $work (++$at); [void](New-Item -ItemType Directory $folder)
      $run = Invoke-Program $program "--exact $($test.Name) --include-ignored --nocapture" $folder
      $text = $run.Text
      if (-not $run.Ended) { $why = "ran for more than $Timeout s" }
      elseif ($run.Code -ne 0) { $why = "failed ($($run.Code))" }
      elseif ($text -notmatch 'test result: ok\. 1 passed') { $why = 'did not run' }
      # An id is used again: only what started after the test did is its own.
      # Windows ends a console's own host a moment after its program.
      $left = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($run.Id)" |
          Where-Object { $_.CreationDate -ge $run.Since -and $_.Name -ne 'conhost.exe' })
      foreach ($process in $left) { Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue }
      if ($left -and -not $why) { $why = "left running: $(($left | ForEach-Object Name) -join ', ')" }
      $files = @(Get-ChildItem -LiteralPath $folder -Force)
      if ($files -and -not $why) { $why = "left files: $(($files | ForEach-Object Name) -join ', ')" }
    }
    [void]$log.AppendLine("=== $($test.Name) $why").AppendLine($text)
    $seconds = $took.Elapsed.TotalSeconds.ToString('0.0', [Globalization.CultureInfo]::InvariantCulture)
    [void]$lines.AppendLine("$($test.Name)`t$(if ($why) { 'failed' } else { 'ok' })`t$why`t$seconds")
    if ($why) {
      $failed++; Write-Output "FAILED    $($test.Name): $why"
      ($text -split '\r?\n' | Where-Object { $_.Trim() } | Select-Object -Last 15) | ForEach-Object { "            $_" }
    } else {
      $passed++; Write-Output ('ok        {0} ({1:n1} s)' -f $test.Name, $took.Elapsed.TotalSeconds)
    }
  }
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
  $file = Join-Path $From 'results.log'
  [IO.File]::WriteAllText($file, $log.ToString(), (New-Object Text.UTF8Encoding $false))
}
if ($Results) { [IO.File]::WriteAllText($Results, $lines.ToString(), (New-Object Text.UTF8Encoding $false)) }
Write-Output "$passed passed, $failed failed, $out left out. What each said: $file"
if ($failed) { exit 1 }
if (-not $passed) { exit 2 }
exit 0
