# What scripts/check-weight.ps1 and scripts/weak-pc.ps1 share: starting a build on
# the preview, behind the other windows and at one size, sampling it, timing its
# starts, and handing the lines to testing/usage_report.py. Not run by itself: they
# take it in with a dot, and it reads their $builds (the program for each tag),
# $work (a folder), $plain (UTF-8), $Width, $Height, $Settle, $Seconds and $Idle.

# For a tag, more arguments for its program, and the logical processors it may run
# on, a bit each; all of them without.
$extra = @{}; $masks = @{}

# Which build goes first in turn, so what warms up helps none.
function Get-Order([string[]]$Tags, [int]$Pair) {
  for ($i = 0; $i -lt $Tags.Count; $i++) { $Tags[($i + $Pair - 1) % $Tags.Count] }
}
# The sizes a run's window had, but the one asked for; empty for a good run.
function Get-WrongSizes([string[]]$Lines, [int]$Wide, [int]$High) {
  $samples = @($Lines | Where-Object { $_ } | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.kind -eq 'sample' })
  if (-not $samples) { return 'no sample' }
  $samples | ForEach-Object { if ($_.window) { "$($_.window.width)x$($_.window.height)" } else { 'no window' } } |
    Where-Object { $_ -ne "${Wide}x$High" } | Sort-Object -Unique
}
# A start's steps, from the line BACKCORD's log has of them; nothing without it.
function Read-Start([string[]]$Lines) {
  foreach ($line in $Lines) {
    if ($line -match 'startup: settings (\d+|-) ms \|.* graphics (\d+|-) \|.* first frame (\d+) ') {
      return [pscustomobject]@{ Settings = $Matches[1]; Graphics = $Matches[2]; Frame = $Matches[3] }
    }
  }
}
function Format-Start([string]$Tag, [int]$Pair, $Start) {
  $say = { param($value) if ("$value" -match '^\d+$') { "$value" } else { 'null' } }
  '{{"kind":"start","tag":"{0}","pair":{1},"first_frame":{2},"graphics":{3},"settings":{4}}}' -f $Tag, $Pair, (& $say $Start.Frame), (& $say $Start.Graphics), (& $say $Start.Settings)
}
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Place {
  [StructLayout(LayoutKind.Sequential)] struct Box { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] struct Input { public uint Size, Time; }
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
  [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
  [DllImport("user32")] public static extern bool SetProcessDPIAware();
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out Box box);
  [DllImport("user32")] static extern bool GetLastInputInfo(ref Input input);
  public static string Size(IntPtr window) { Box box; return GetWindowRect(window, out box) ? (box.Right - box.Left) + "x" + (box.Bottom - box.Top) : ""; }
  public static double IdleMinutes() {
    var input = new Input(); input.Size = 8;
    return GetLastInputInfo(ref input) ? unchecked((uint)Environment.TickCount - input.Time) / 60000.0 : double.MaxValue;
  }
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
# Starts a program on the processors of a mask, all of them without one. It has
# them from its first moment, as what a process starts inherits its own; this
# one, which measures, has them only for that long.
function Start-Bound($Start, $Mask) {
  if (-not $Mask) { return [Diagnostics.Process]::Start($Start) }
  $own = [Diagnostics.Process]::GetCurrentProcess(); $before = $own.ProcessorAffinity
  try {
    $own.ProcessorAffinity = [IntPtr][long]$Mask
    $process = [Diagnostics.Process]::Start($Start)
  } finally { $own.ProcessorAffinity = $before }
  if ([long]$process.ProcessorAffinity -ne $Mask) { Stop-Build $process; throw "the program didn't stay on the processors chosen" }
  $process
}
function Start-Build([string]$Tag, [string]$Folder) {
  if ($Idle -and [Place]::IdleMinutes() -lt $Idle) { throw "someone used the PC in the last $Idle minutes" }
  New-Item -ItemType Directory $Folder | Out-Null
  $start = New-Object Diagnostics.ProcessStartInfo $builds[$Tag]
  $start.Arguments = "--preview --data-dir `"$Folder`" $($extra[$Tag])".Trim(); $start.UseShellExecute = $false
  # Nothing of this PC's own in it: no game found, no program let in.
  $start.EnvironmentVariables['BACKCORD_DISCORD_RPC'] = '0'; $start.EnvironmentVariables['BACKCORD_DISCORD_GAME_DETECTION'] = '0'
  Start-Bound $start $masks[$Tag]
}
function Wait-Window($Process, [string]$Tag) {
  for ($i = 0; $i -lt 120; $i++) {
    Start-Sleep -Milliseconds 250; $Process.Refresh()
    if ($Process.HasExited) { throw "the $Tag build ended with $($Process.ExitCode)" }
    if ($Process.MainWindowHandle -ne [IntPtr]::Zero) { return }
  }
  throw "the $Tag build showed no window in 30 s"
}
# One run's lines: at another size than asked for, it doesn't count.
function Measure-Build([string]$Tag, [int]$Pair, [string]$Into) {
  $why = ''
  foreach ($try in 1..3) {
    $folder = Join-Path $work "$Tag-$Pair-$try"; $own = "$folder.jsonl"
    $front = [Place]::GetForegroundWindow(); $process = Start-Build $Tag $folder
    try {
      Wait-Window $process $Tag
      Start-Sleep 2
      foreach ($again in 1..3) {
        $process.Refresh()
        # SWP_NOZORDER, SWP_NOACTIVATE and SWP_SHOWWINDOW.
        [void][Place]::SetWindowPos($process.MainWindowHandle, [IntPtr]::Zero, 40, 40, $Width, $Height, 0x54)
        Start-Sleep -Milliseconds 500
        if ([Place]::Size($process.MainWindowHandle) -eq "${Width}x$Height") { break }
      }
      [void][Place]::SetForegroundWindow($front)
      Start-Sleep $Settle
      $process.Refresh(); $why = [Place]::Size($process.MainWindowHandle)
      if ($why -eq "${Width}x$Height") {
        & "$PSScriptRoot\compare-clients.ps1" -A $process.Id -State idle -Seconds $Seconds -Every 5 -Out $own -Tag $Tag -Pair $Pair | Out-Null
        $lines = [IO.File]::ReadAllLines($own)
        $why = @(Get-WrongSizes $lines $Width $Height) -join ', '
        if (-not $why) { [IO.File]::AppendAllLines($Into, $lines, $plain); return }
      }
    } finally { Stop-Build $process }
    "  thrown away: its window was $why, not ${Width}x$Height"
  }
  throw "the $Tag build's window didn't stay at ${Width}x$Height in three runs: $why"
}
# One start's line, null where the build's log has none of the preview's.
function Measure-Start([string]$Tag, [int]$Number, [string]$Into) {
  $folder = Join-Path $work "$Tag-start-$Number"; $log = Join-Path $folder 'backcord.log'
  $front = [Place]::GetForegroundWindow(); $process = Start-Build $Tag $folder; $told = $null
  $clock = [Diagnostics.Stopwatch]::StartNew()
  try {
    Wait-Window $process $Tag
    [void][Place]::SetForegroundWindow($front)
    while ($clock.Elapsed.TotalSeconds -lt 4 -or (-not $told -and $clock.Elapsed.TotalSeconds -lt 15)) {
      Start-Sleep -Milliseconds 250
      if (-not $told -and (Test-Path -LiteralPath $log)) { $told = Read-Start @(Get-Content -LiteralPath $log -Encoding UTF8) }
    }
  } finally { Stop-Build $process }
  Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
  [IO.File]::AppendAllText($Into, (Format-Start $Tag $Number $told) + [Environment]::NewLine, $plain)
  if (-not $told) { $script:silent = $Tag }
}
# All the runs and starts of the builds named, into one file.
function Measure-All([string[]]$Tags, [int]$Runs, [int]$Times, [string]$Into) {
  foreach ($tag in $Tags) {
    $line = '{{"kind":"build","tag":"{0}","bytes":{1}}}' -f $tag, (Get-Item -LiteralPath $builds[$tag]).Length
    [IO.File]::AppendAllText($Into, $line + [Environment]::NewLine, $plain)
  }
  for ($pair = 1; $pair -le $Runs; $pair++) {
    foreach ($tag in Get-Order $Tags $pair) { "pair $pair of ${Runs}: $tag"; Measure-Build $tag $pair $Into }
  }
  if (-not $Times) { return }
  # One more than asked for: the report leaves each build's first one out.
  "$Times starts of each, for the first frame"
  $left = $Tags
  for ($number = 0; $number -le $Times; $number++) {
    foreach ($tag in Get-Order $left ($number + 1)) {
      $script:silent = ''; Measure-Start $tag $number $Into
      if (-not $script:silent) { continue }
      # A build from before the preview's line was written never says it.
      "  the $tag build's log doesn't say when its first frame came"
      if ($tag -ne 'fixed') { return }
      $left = @($left | Where-Object { $_ -ne 'fixed' })
    }
  }
}
# What testing/usage_report.py says of a file, and its exit code. Windows' own
# python.exe may only open the Store: one that runs, or WSL's.
function Invoke-Report([string]$File, [string]$How, [string[]]$More = @()) {
  $report = Join-Path (Split-Path $PSScriptRoot) 'testing\usage_report.py'
  foreach ($python in 'python', 'py') {
    if (-not (Get-Command $python -ErrorAction SilentlyContinue)) { continue }
    $ran = try { & $python -c 'print(1)' 2>$null } catch { '' }
    if ("$ran" -eq '1') { $lines = @(& $python $report $How $File $More); return [pscustomobject]@{ Code = $LASTEXITCODE; Lines = $lines } }
  }
  if (Get-Command wsl.exe -ErrorAction SilentlyContinue) {
    $paths = foreach ($path in $report, $File) { & wsl.exe -e wslpath -a ($path -replace '\\', '/') }
    $lines = @(& wsl.exe -e python3 $paths[0] $How $paths[1] $More); return [pscustomobject]@{ Code = $LASTEXITCODE; Lines = $lines }
  }
  [pscustomobject]@{ Code = 2; Lines = @("No Python here: read them with testing/usage_report.py $How $File") }
}
