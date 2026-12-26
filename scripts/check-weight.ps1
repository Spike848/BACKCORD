# Whether a Windows build of BACKCORD is heavier than the one before it: starts
# the two in turn on the local preview, which needs no account and no
# network, each time in a new folder and at the same window size, behind the
# other windows, samples each with scripts/compare-clients.ps1, and has
# testing/usage_report.py --gate say. It ends only what it started. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/check-weight.ps1
#     -New NEW.exe -Base OLD.exe [-Pairs 5] [-Settle 45] [-Seconds 30]
# It exits with 1 when the new build is heavier, 2 when it can't tell. Give
# one build as both to see how much a build differs from itself: it must
# pass. Use the PC for nothing else meanwhile: 5 pairs take about 13 minutes.
param([Parameter(Mandatory)][string]$New, [Parameter(Mandatory)][string]$Base,
  [int]$Pairs = 5, [int]$Settle = 45, [int]$Seconds = 30, [int]$Width = 1500, [int]$Height = 1000, [string]$Out = '')
$ErrorActionPreference = 'Stop'
if ($Pairs -lt 3) { throw '-Pairs is 3 at least' }
$builds = @{ new = (Resolve-Path -LiteralPath $New).ProviderPath; base = (Resolve-Path -LiteralPath $Base).ProviderPath }
$work = Join-Path ([IO.Path]::GetTempPath()) "backcord-weight-$PID"
New-Item -ItemType Directory $work | Out-Null
if (-not $Out) { $Out = Join-Path $work 'samples.jsonl' }
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
if (Test-Path -LiteralPath $Out) { throw "$Out is there already: samples of another day would count" }
$tools = Split-Path $PSScriptRoot
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Place {
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
  [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
}
'@
function Stop-Build($Process) {
  if ($Process.HasExited) { return }
  # With what it started, by the id of the process started here. What
  # taskkill says of one that ended by itself is no error of this script.
  $ErrorActionPreference = 'Continue'
  & "$env:SystemRoot\System32\taskkill.exe" /PID $Process.Id /T /F 2>&1 | Out-Null
  [void]$Process.WaitForExit(10000)
}
function Measure-Build([string]$Tag, [int]$Pair) {
  $folder = Join-Path $work "$Tag-$Pair"; New-Item -ItemType Directory $folder | Out-Null
  $start = New-Object Diagnostics.ProcessStartInfo $builds[$Tag]
  $start.Arguments = "--preview --data-dir `"$folder`""; $start.UseShellExecute = $false
  # Nothing of this PC's own in it: no game found, no program let in.
  $start.EnvironmentVariables['BACKCORD_DISCORD_RPC'] = '0'; $start.EnvironmentVariables['BACKCORD_DISCORD_GAME_DETECTION'] = '0'
  $front = [Place]::GetForegroundWindow(); $process = [Diagnostics.Process]::Start($start)
  try {
    for ($i = 0; $i -lt 120; $i++) {
      Start-Sleep -Milliseconds 250; $process.Refresh()
      if ($process.HasExited) { throw "the $Tag build ended with $($process.ExitCode)" }
      if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
    }
    if ($process.MainWindowHandle -eq [IntPtr]::Zero) { throw "the $Tag build showed no window in 30 s" }
    Start-Sleep 2; $process.Refresh()
    # SWP_NOZORDER, SWP_NOACTIVATE and SWP_SHOWWINDOW.
    [void][Place]::SetWindowPos($process.MainWindowHandle, [IntPtr]::Zero, 40, 40, $Width, $Height, 0x54)
    [void][Place]::SetForegroundWindow($front)
    Start-Sleep $Settle
    & "$PSScriptRoot\compare-clients.ps1" -A $process.Id -State idle -Seconds $Seconds -Every 5 -Out $Out -Tag $Tag -Pair $Pair | Out-Null
  } finally { Stop-Build $process }
}
$plain = New-Object Text.UTF8Encoding $false
foreach ($tag in 'new', 'base') {
  $line = '{{"kind":"build","tag":"{0}","bytes":{1}}}' -f $tag, (Get-Item -LiteralPath $builds[$tag]).Length
  [IO.File]::AppendAllText($Out, $line + [Environment]::NewLine, $plain)
}
try {
  for ($pair = 1; $pair -le $Pairs; $pair++) {
    # Each goes first in turn, so what warms up helps neither.
    $order = if ($pair % 2) { 'base', 'new' } else { 'new', 'base' }
    foreach ($tag in $order) { "pair $pair of ${Pairs}: $tag"; Measure-Build $tag $pair }
  }
} finally {
  Get-ChildItem -LiteralPath $work -Directory | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}
"samples: $Out"
# Windows' own python.exe may only open the Store: one that runs, or WSL's.
$report = Join-Path $tools 'testing\usage_report.py'
foreach ($python in 'python', 'py') {
  if (-not (Get-Command $python -ErrorAction SilentlyContinue)) { continue }
  $ran = try { & $python -c 'print(1)' 2>$null } catch { '' }
  if ("$ran" -eq '1') { & $python $report --gate $Out; exit $LASTEXITCODE }
}
if (Get-Command wsl.exe -ErrorAction SilentlyContinue) {
  $paths = foreach ($path in $report, $Out) { & wsl.exe -e wslpath -a ($path -replace '\\', '/') }
  & wsl.exe -e python3 $paths[0] --gate $paths[1]; exit $LASTEXITCODE
}
"No Python here: read them with testing/usage_report.py --gate $Out"
exit 2
