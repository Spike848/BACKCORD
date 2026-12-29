# Whether a Windows build of BACKCORD is heavier or slower to start than the one
# before it: starts the two in turn on the local preview, which needs no account
# and no network, each time in a new folder and at the same window size, behind
# the other windows, samples each with scripts/compare-clients.ps1, then starts
# each some more times for its first frame alone, and has
# testing/usage_report.py --gate say. It ends only what it started. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/check-weight.ps1
#     -New NEW.exe -Base OLD.exe [-Pairs 5] [-Settle 45] [-Seconds 30]
#     [-Starts 15] [-Idle 0]
#   ... -New NEW.exe -Accepted FILE            against the last accepted build
#   ... -New NEW.exe -Accepted FILE -Accept [-Fixed]   accepts it, measures nothing
#   ... -SelfTest                              its rules, on made-up numbers
# A run whose window isn't -Width by -Height is thrown away and done again, three
# times at most. A build found heavier or slower is measured once more, for those
# numbers alone, and only what fails twice counts. FILE has the name and SHA-256 of
# the last accepted build, which the new one is judged against, and of an older
# one, which only warns, at twice the margin: growth under the margin at each
# build shows there. Both programs are looked for beside NEW.exe, then beside
# FILE. Only -Accept writes it; -Fixed makes the new build the older one too.
# -Starts 0 leaves the first frame out. -Idle MINUTES stops when someone used the
# PC in the last so many.
# It exits with 1 when the new build is heavier or slower, 2 when it can't tell.
# Give one build as both to see how much a build differs from itself: it must
# pass. Use the PC for nothing else meanwhile: it takes about 16 minutes, with an
# older build half as much again, and up to as much once more after a failure.
param([string]$New = '', [string]$Base = '', [string]$Accepted = '', [switch]$Accept, [switch]$Fixed,
  [int]$Pairs = 5, [int]$Settle = 45, [int]$Seconds = 30, [int]$Width = 1500, [int]$Height = 1000,
  [int]$Starts = 15, [ValidateRange(0, 1440)][int]$Idle = 0, [string]$Out = '', [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$plain = New-Object Text.UTF8Encoding $false
try { . "$PSScriptRoot\weight-runs.ps1" } catch { "CAN'T TELL: $($_.Exception.Message)"; exit 2 }

# The numbers the report says the new build failed by.
function Get-Failed([string[]]$Lines) {
  @($Lines | ForEach-Object { if ($_ -match '^(?:HEAVIER|SLOWER): (\w+):') { $Matches[1] } })
}
function Get-Sum([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Read-Accepted([string]$Path) {
  $told = [IO.File]::ReadAllText($Path) | ConvertFrom-Json
  foreach ($one in $told.last, $told.fixed) {
    if ("$($one.name)" -notmatch '^[^\\/:*?"<>|]+$' -or "$($one.sha256)" -notmatch '^[0-9a-f]{64}$') { throw "$Path doesn't name two builds" }
  }
  $told
}
# The first acceptance has no older build yet: it's that one too.
function Write-Accepted([string]$Path, [string]$Program, [bool]$Both) {
  $one = [ordered]@{ name = Split-Path $Program -Leaf; sha256 = Get-Sum $Program }
  $older = if ($Both -or -not (Test-Path -LiteralPath $Path)) { $one } else { (Read-Accepted $Path).fixed }
  [IO.File]::WriteAllText($Path, ([ordered]@{ last = $one; fixed = $older } | ConvertTo-Json) + [Environment]::NewLine, $plain)
}
# An accepted build's program, the same to the byte.
function Find-Build($One, [string[]]$Folders) {
  foreach ($folder in $Folders) {
    $path = Join-Path $folder $One.name
    if ((Test-Path -LiteralPath $path -PathType Leaf) -and (Get-Sum $path) -eq $One.sha256) { return $path }
  }
  throw "the accepted build $($One.name) isn't in $($Folders -join ' or '), or is another by that name"
}

if ($SelfTest) {
  $wrong = 0
  function Test-Same([string]$What, $Got, $Wanted) {
    if ("$Got" -cne "$Wanted") { $script:wrong++; "WRONG  ${What}: '$Got', not '$Wanted'" } else { "ok     $What" }
  }
  Test-Same 'two in turn' ((1..3 | ForEach-Object { (Get-Order 'base', 'new' $_) -join ' ' }) -join ', ') 'base new, new base, base new'
  Test-Same 'three in turn' ((1..3 | ForEach-Object { (Get-Order 'base', 'new', 'fixed' $_) -join ' ' }) -join ', ') 'base new fixed, new fixed base, fixed base new'
  $made = { param($wide, $high) '{"kind":"sample","window":{"width":' + $wide + ',"height":' + $high + '}}' }
  $good = & $made 1500 1000
  Test-Same 'a run at its size' (Get-WrongSizes @('{"kind":"run"}', $good, $good, '') 1500 1000) ''
  Test-Same 'one that changed' (Get-WrongSizes @($good, (& $made 1418 978)) 1500 1000) '1418x978'
  Test-Same 'one that stayed' (Get-WrongSizes @((& $made 1120 760), (& $made 1120 760)) 1500 1000) '1120x760'
  Test-Same 'one with no window' (Get-WrongSizes @('{"kind":"sample","window":null}') 1500 1000) 'no window'
  Test-Same 'one with no sample' (Get-WrongSizes @('{"kind":"gone"}') 1500 1000) 'no sample'
  $line = '2026-12-29T03:00:00Z  INFO backcord_discord::startup: startup: settings 82 ms | fonts 40 | graphics 328 | window 340 | first frame 397 | presented 409 | session restored - | chat shown -'
  Test-Same 'a start' (Format-Start 'new' 3 (Read-Start @('another line', $line))) '{"kind":"start","tag":"new","pair":3,"first_frame":397,"graphics":328,"settings":82}'
  Test-Same 'a start on the processor' (Format-Start 'new' 3 (Read-Start @($line -replace 'graphics 328', 'graphics -'))) '{"kind":"start","tag":"new","pair":3,"first_frame":397,"graphics":null,"settings":82}'
  Test-Same 'a start with no line' (Format-Start 'base' 0 (Read-Start @('startup: window 9 ms | cached snapshot shown 1'))) '{"kind":"start","tag":"base","pair":0,"first_frame":null,"graphics":null,"settings":null}'
  Test-Same 'what failed' (Get-Failed @('private  new 1 MB', 'HEAVIER: private: 9 MB, was 1 MB', 'Warning: handles: 9', 'SLOWER: first_frame: 9 ms')) 'private first_frame'
  $folder = Join-Path ([IO.Path]::GetTempPath()) "backcord-weight-test-$PID"; [void](New-Item -ItemType Directory $folder)
  try {
    $file = Join-Path $folder 'accepted.json'; $programs = 'one', 'two' | ForEach-Object { Join-Path $folder "$_.exe" }
    foreach ($program in $programs) { [IO.File]::WriteAllText($program, $program, $plain) }
    Write-Accepted $file $programs[0] $false; $told = Read-Accepted $file
    Test-Same 'the first accepted is the older one too' "$($told.last.name) $($told.fixed.name)" 'one.exe one.exe'
    Write-Accepted $file $programs[1] $false; $told = Read-Accepted $file
    Test-Same 'the older one stays' "$($told.last.name) $($told.fixed.name)" 'two.exe one.exe'
    Test-Same 'its program' (Find-Build $told.last @("$folder-none", $folder)) $programs[1]
    [IO.File]::WriteAllText($programs[1], 'built again', $plain)
    Test-Same 'another by that name' $(try { Find-Build $told.last @($folder) } catch { 'refused' }) 'refused'
    Write-Accepted $file $programs[1] $true; $told = Read-Accepted $file
    Test-Same 'until told' "$($told.last.name) $($told.fixed.name)" 'two.exe two.exe'
  } finally { Remove-Item -LiteralPath $folder -Recurse -Force }
  if ($wrong) { "$wrong wrong"; exit 1 }
  exit 0
}

$work = ''; $code = 2
try {
  if (-not $New) { throw '-New says which build to judge' }
  if ($Pairs -lt 3) { throw '-Pairs is 3 at least' }
  if ($Starts -and $Starts -lt 9) { throw '-Starts is 9 at least, or 0 for none' }
  $builds = @{ new = (Resolve-Path -LiteralPath $New).ProviderPath }
  if ($Accepted) { $Accepted = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Accepted) }
  if ($Accept) {
    if (-not $Accepted) { throw '-Accept wants the file, with -Accepted' }
    Write-Accepted $Accepted $builds.new $Fixed
    "Accepted: $(Split-Path $builds.new -Leaf), in $Accepted. Nothing was measured."
    exit 0
  }
  if ([bool]$Base -eq [bool]$Accepted) { throw 'one of -Base and -Accepted says what to judge it against' }
  $tags = 'base', 'new'
  if ($Base) { $builds.base = (Resolve-Path -LiteralPath $Base).ProviderPath }
  else {
    $told = Read-Accepted $Accepted; $folders = @((Split-Path $builds.new), (Split-Path $Accepted) | Select-Object -Unique)
    $builds.base = Find-Build $told.last $folders
    if ($told.fixed.sha256 -ne $told.last.sha256) { $builds.fixed = Find-Build $told.fixed $folders; $tags += 'fixed' }
    "against $($told.last.name)$(if ($builds.fixed) { ", and the older $($told.fixed.name)" })"
  }
  # Before any window: sizes are the screen's own pixels, as the samples' are.
  [void][Place]::SetProcessDPIAware()
  $folder = Join-Path ([IO.Path]::GetTempPath()) "backcord-weight-$PID"
  New-Item -ItemType Directory $folder | Out-Null; $work = $folder
  if (-not $Out) { $Out = Join-Path $work 'samples.jsonl' }
  $Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
  $second = [IO.Path]::ChangeExtension($Out, '.again.jsonl')
  foreach ($file in $Out, $second) { if (Test-Path -LiteralPath $file) { throw "$file is there already: samples of another day would count" } }
  Measure-All $tags $Pairs $Starts $Out
  "samples: $Out"
  $said = Invoke-Report $Out '--gate'; $said.Lines
  $failed = @(Get-Failed $said.Lines)
  # Python itself ends with 1 when it breaks: that's no answer.
  $code = if ($said.Code -eq 1 -and -not $failed) { 2 } else { $said.Code }
  if ($failed) {
    # An answer only once the same is found twice.
    $code = 2
    "Once more, for $($failed -join ', ') alone."
    $runs = if (@($failed | Where-Object { $_ -ne 'first_frame' })) { $Pairs } else { 0 }
    $times = if ($failed -contains 'first_frame') { $Starts } else { 0 }
    Measure-All @('base', 'new') $runs $times $second
    "samples: $second"
    $said = Invoke-Report $second '--gate' @('--only', ($failed -join ',')); $said.Lines
    $code = if ($said.Code -eq 1 -and -not (Get-Failed $said.Lines)) { 2 } else { $said.Code }
    if ($code -eq 1) { "Twice in a row: $(@(Get-Failed $said.Lines) -join ', ')." } elseif ($code -eq 0) { "It wasn't found again: it passes." }
  }
} catch {
  # Not 1, which says that the new build is heavier.
  "CAN'T TELL: $($_.Exception.Message)"; $code = 2
} finally {
  if ($work) {
    Get-ChildItem -LiteralPath $work -Directory | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    if (-not (Get-ChildItem -LiteralPath $work)) { Remove-Item -LiteralPath $work }
  }
}
exit $code
