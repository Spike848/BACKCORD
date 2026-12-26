# Whether a running BACKCORD grows over many hours: watches one process by its
# id for a chosen time and says in the end which of its numbers went on
# growing: memory, graphics memory, handles, threads, GDI and USER objects,
# processor use, bytes written. It only reads the counters Windows keeps of
# that one process: it starts nothing, ends nothing, sends nothing. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/long-run.ps1 -Id PID
#     [-Hours 8] [-Every 30] [-Settle 15] [-Out samples.jsonl]
#   ... -Read samples.jsonl [-Settle 15]   judges a watch already made, or cut short
#   ... -SelfTest                          its rules, on made-up numbers
#
# The rule: the first -Settle minutes are left out and the rest is cut into
# twelve windows, each with the middle of its samples (for the processor and
# the bytes written, its rate). The rise is the middle of the slopes between
# every two windows (Theil and Sen), times the hours watched, so neither the
# first and last samples nor a spike decide it. A number GREW when its rise is
# over its margin, most pairs of windows go up (Mann and Kendall, z of 2.33 or
# more) and the second half still rises by a quarter of the whole; or when the
# second half alone does all that, for what starts late. One that rose and
# then stopped has levelled off, which a cache does as it fills.
# -Margin 'private_mb=20,handles=60' changes margins. It exits with 1 when a
# number grew, 2 when it can't tell or something went wrong, 0 otherwise.
# scripts/weight-history.ps1 compares builds; some of its functions are used here.
param(
  [int]$Id = 0, [ValidateRange(0.01, 240)][double]$Hours = 8, [ValidateRange(1, 600)][int]$Every = 30,
  [ValidateRange(0, 600)][double]$Settle = 15, [string]$Out = '', [string]$Read = '',
  [string[]]$Margin = @(), [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture
$plain = New-Object Text.UTF8Encoding $false
$windows = 12; $least = 5; $sure = 2.33; $hint = 1.0

# weight-history.ps1 measures as it runs, so only these are taken from it,
# as they're written there.
$wanted = 'Get-Quantile', 'Read-Counters', 'Get-Allowed', 'Format-Number'
$problems = $null; $tokens = $null
$beside = [Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'weight-history.ps1'), [ref]$tokens, [ref]$problems)
$taken = @($beside.EndBlock.Statements | Where-Object { $_ -is [Management.Automation.Language.FunctionDefinitionAst] -and $_.Name -in $wanted })
if ($problems -or $taken.Count -ne $wanted.Count) { "Can't tell: weight-history.ps1 lacks one of $($wanted -join ', ')"; exit 2 }
. ([scriptblock]::Create(($taken | ForEach-Object { $_.Extent.Text }) -join ([string][char]10)))

# Each number watched, and how much it may rise over the whole watch: Least or
# Share of where it began, whichever is more. Rate: a count that only goes up,
# judged by how much goes by in a second, times Times.
$metrics = @(
  [pscustomobject]@{ Name = 'private_mb'; Label = 'Private memory'; Unit = 'MB'; Least = 8.0; Share = 0.03; Digits = 1; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'working_mb'; Label = 'Working set'; Unit = 'MB'; Least = 15.0; Share = 0.10; Digits = 1; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'gpu_mb'; Label = 'Graphics memory'; Unit = 'MB'; Least = 4.0; Share = 0.05; Digits = 1; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'handles'; Label = 'Handles'; Unit = ''; Least = 30.0; Share = 0.05; Digits = 0; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'threads'; Label = 'Threads'; Unit = ''; Least = 4.0; Share = 0.0; Digits = 0; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'gdi'; Label = 'GDI objects'; Unit = ''; Least = 10.0; Share = 0.10; Digits = 0; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'user'; Label = 'USER objects'; Unit = ''; Least = 10.0; Share = 0.10; Digits = 0; Rate = ''; Times = 1.0 }
  [pscustomobject]@{ Name = 'cpu'; Label = 'Processor, of one core'; Unit = '%'; Least = 0.5; Share = 0.25; Digits = 2; Rate = 'cpu_s'; Times = 100.0 }
  [pscustomobject]@{ Name = 'write_kb'; Label = 'Written a second'; Unit = 'KB'; Least = 5.0; Share = 0.50; Digits = 2; Rate = 'written_mb'; Times = 1024.0 }
)

# The middle of the slopes between every two points, and how surely they go
# one way: z, over 0 for up.
function Get-Trend([double[]]$X, [double[]]$Y) {
  $slopes = New-Object Collections.Generic.List[double]; $sum = 0; $count = $Y.Count
  for ($i = 0; $i -lt $count; $i++) {
    for ($j = $i + 1; $j -lt $count; $j++) {
      if ($X[$j] -gt $X[$i]) { $slopes.Add(($Y[$j] - $Y[$i]) / ($X[$j] - $X[$i])) }
      $sum += [math]::Sign($Y[$j] - $Y[$i])
    }
  }
  $varies = $count * ($count - 1) * (2 * $count + 5)
  foreach ($tie in @($Y | Group-Object | Where-Object Count -gt 1)) { $varies -= $tie.Count * ($tie.Count - 1) * (2 * $tie.Count + 5) }
  $z = if ($varies -gt 0) { ($sum - [math]::Sign($sum)) / [math]::Sqrt($varies / 18.0) } else { 0.0 }
  [pscustomobject]@{ Slope = $(if ($slopes.Count) { Get-Quantile $slopes.ToArray() 0.5 } else { 0.0 }); Z = $z }
}

# The samples cut into windows of as many each, with the hour in the middle of
# each and its value; nothing when there are too few that tell the number.
function Get-Windows([object[]]$Samples, $Metric) {
  $field = if ($Metric.Rate) { $Metric.Rate } else { $Metric.Name }
  $told = @($Samples | Where-Object { $null -ne $_.$field })
  if ($told.Count -lt $windows * $least) { return }
  for ($window = 0; $window -lt $windows; $window++) {
    $from = [int][math]::Floor($told.Count * $window / $windows); $to = [int][math]::Floor($told.Count * ($window + 1) / $windows) - 1
    $part = $told[$from..$to]
    # Of a count, the middle of what each two samples say: a burst weighs little.
    $values = if ($Metric.Rate) {
      for ($i = 1; $i -lt $part.Count; $i++) {
        $passed = $part[$i].at - $part[$i - 1].at
        if ($passed -gt 0) { ($part[$i].$field - $part[$i - 1].$field) / $passed * $Metric.Times }
      }
    } else { $part | ForEach-Object { $_.$field } }
    [pscustomobject]@{ At = (Get-Quantile @($part | ForEach-Object { $_.at }) 0.5) / 3600; Value = Get-Quantile @($values) 0.5 }
  }
}

# What became of one number: grew, levelled, steady (one that only goes up and
# down too), unsure (it rose over its margin, but too unevenly) or untold.
function Get-Verdict([object[]]$Samples, $Metric) {
  $cut = @(Get-Windows $Samples $Metric)
  if (-not $cut) { return [pscustomobject]@{ Metric = $Metric; First = $null; Last = $null; Hourly = 0.0; Rise = 0.0; Allowed = 0.0; Verdict = 'untold' } }
  $x = @($cut | ForEach-Object At); $y = @($cut | ForEach-Object Value); $half = [int]($windows / 2)
  $whole = Get-Trend $x $y; $late = Get-Trend $x[$half..($windows - 1)] $y[$half..($windows - 1)]
  $rise = $whole.Slope * ($x[-1] - $x[0]); $lateRise = $late.Slope * ($x[-1] - $x[$half])
  $allowed = Get-Allowed $Metric $y[0]
  $verdict = if ($lateRise -gt $allowed -and $late.Z -ge $sure) { 'grew' }
    elseif ($rise -gt $allowed -and $whole.Z -ge $sure) { if ($lateRise -ge $rise / 4) { 'grew' } else { 'levelled' } }
    elseif (($rise -gt $allowed -and $whole.Z -ge $hint) -or ($lateRise -gt $allowed -and $late.Z -ge $hint)) { 'unsure' } else { 'steady' }
  if ($verdict -eq 'grew' -and $lateRise -gt $rise) { $rise = $lateRise; $hourly = $late.Slope } else { $hourly = $whole.Slope }
  [pscustomobject]@{ Metric = $Metric; First = $y[0]; Last = $y[-1]; Hourly = $hourly; Rise = $rise; Allowed = $allowed; Verdict = $verdict }
}
function Get-Verdicts([object[]]$Samples) {
  $from = $Samples[0].at + $Settle * 60; $kept = @($Samples | Where-Object { $_.at -ge $from })
  foreach ($metric in $metrics) { Get-Verdict $kept $metric }
}
function Get-ExitCode([object[]]$Judged) {
  if (@($Judged | Where-Object Verdict -eq 'grew').Count) { return 1 }
  # Graphics memory may go untold: some drivers say nothing.
  if (@($Judged | Where-Object { $_.Verdict -eq 'unsure' -or ($_.Verdict -eq 'untold' -and $_.Metric.Name -ne 'gpu_mb') }).Count) { return 2 }
  0
}

function Write-Report([object[]]$Samples, [object[]]$Judged) {
  $hours = ($Samples[-1].at - $Samples[0].at) / 3600
  'Watched {0} hours in {1} samples; the first {2} minutes are left out.' -f $hours.ToString('N2', $invariant), $Samples.Count, $Settle.ToString($invariant)
  $steps = @(for ($i = 1; $i -lt $Samples.Count; $i++) { $Samples[$i].at - $Samples[$i - 1].at })
  if ($steps) {
    $usual = Get-Quantile $steps 0.5; $gaps = @($steps | Where-Object { $_ -gt 5 * $usual }).Count
    if ($gaps) { "$gaps gaps between samples: the computer slept or was very busy." }
  }
  $words = @{ grew = 'GREW'; levelled = 'rose, then levelled off'; steady = 'steady'; unsure = "can't tell: too uneven"; untold = 'not told, or too few samples' }
  $Judged | ForEach-Object {
    $told = $_.Verdict -ne 'untold'; $sign = if ($_.Hourly -gt 0) { '+' } else { '' }
    [pscustomobject]@{
      Number = $_.Metric.Label
      Began = if ($told) { Format-Number $_.First $_.Metric } else { '-' }
      Ended = if ($told) { Format-Number $_.Last $_.Metric } else { '-' }
      Hourly = if ($told) { $sign + $_.Hourly.ToString('N2', $invariant) } else { '-' }
      Margin = if ($told) { '+' + (Format-Number $_.Allowed $_.Metric) } else { '-' }
      Verdict = $words[$_.Verdict]
    }
  } | Format-Table -AutoSize | Out-String -Width 200 | ForEach-Object { $_.Trim(); '' }
  $grew = @($Judged | Where-Object Verdict -eq 'grew' | ForEach-Object { $_.Metric.Label })
  $unsure = @($Judged | Where-Object Verdict -eq 'unsure' | ForEach-Object { $_.Metric.Label })
  if ($grew) { "Grew all along: $($grew -join ', ')." }
  if ($unsure) { "Can't tell: $($unsure -join ', '). Watch longer, with BACKCORD left alone." }
  if ((Get-ExitCode $Judged) -eq 0) { 'Nothing told grew all along.' }
}

# What Read-Counters leaves out. The handle may only ask about the process;
# open to the end, it also keeps Windows from giving its id to another.
$native = @'
using System; using System.Runtime.InteropServices;
public static class LongRun {
  [StructLayout(LayoutKind.Sequential)] public struct Io { public ulong Reads, Writes, Others, ReadBytes, WriteBytes, OtherBytes; }
  [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr OpenProcess(uint access, bool inherit, int id);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
  [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GetProcessIoCounters(IntPtr process, out Io counters);
  [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint which);
}
'@
function Read-Sample($Process, $Clock, [IntPtr]$Handle) {
  $sample = Read-Counters $Process $Clock
  $io = New-Object LongRun+Io; $written = $null
  if ([LongRun]::GetProcessIoCounters($Handle, [ref]$io)) { $written = $io.WriteBytes / 1MB }
  $sample | Add-Member written_mb $written
  $sample | Add-Member gdi ([int][LongRun]::GetGuiResources($Handle, 0))
  $sample | Add-Member user ([int][LongRun]::GetGuiResources($Handle, 1))
  $sample
}
function Watch-Process([string]$Path) {
  Add-Type -TypeDefinition $native
  $process = Get-Process -Id $Id
  $handle = [LongRun]::OpenProcess(0x0400, $false, $Id)
  if ($handle -eq [IntPtr]::Zero) { throw "Windows doesn't let process $Id be read" }
  try {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $turns = [int][math]::Ceiling($Hours * 3600 / $Every)
    for ($i = 0; $i -le $turns; $i++) {
      $wait = $i * $Every - $clock.Elapsed.TotalSeconds; if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
      $sample = try { Read-Sample $process $clock $handle } catch { Write-Warning "stopped early: $($_.Exception.Message)"; break }
      [IO.File]::AppendAllText($Path, ($sample | ConvertTo-Json -Compress) + [char]10, $plain)
      $sample
    }
  } finally { [void][LongRun]::CloseHandle($handle) }
}
function Read-Samples([string]$Path) {
  $number = 0
  foreach ($line in [IO.File]::ReadAllLines($Path)) {
    $number++; if (-not $line.Trim()) { continue }
    $sample = try { $line | ConvertFrom-Json } catch { $null }
    if ($sample -and $null -ne $sample.at) { $sample } else { Write-Warning "line $number can't be read: left out" }
  }
}

function Set-Margins([string[]]$Said) {
  foreach ($one in @($Said | ForEach-Object { $_ -split ',' } | Where-Object { $_.Trim() })) {
    $name, $value = $one.Trim() -split '=', 2; $metric = $metrics | Where-Object Name -eq $name; $number = 0.0
    if (-not $metric -or -not [double]::TryParse($value, [Globalization.NumberStyles]::Float, $invariant, [ref]$number) -or $number -lt 0) {
      throw "-Margin takes NAME=NUMBER, with a point: NAME is one of $(($metrics | ForEach-Object Name) -join ', ')"
    }
    $metric.Least = $number; $metric.Share = 0.0
  }
}

# Made-up watches of eight hours, a sample a minute: no process is read, and
# only a file of its own is written.
function Test-Rules {
  $wrong = New-Object Collections.Generic.List[string]
  $same = { param($what, $got, $want) if ("$got" -ne "$want") { $wrong.Add("$($what): $got, not $want") } }
  $random = New-Object Random 7
  # Memory by the hour, the processor's share by the hour, and the noise.
  $made = { param([scriptblock]$Memory, [double]$Noise = 1.0, [scriptblock]$Cpu = { 0.4 })
    $spent = 0.0
    for ($i = 0; $i -le 480; $i++) {
      $hour = $i / 60.0; $spent += (& $Cpu $hour) / 100 * 60
      [pscustomobject]@{
        at = $i * 60.0; cpu_s = $spent; private_mb = (& $Memory $hour) + ($random.NextDouble() - 0.5) * 2 * $Noise; working_mb = 240.0
        gpu_mb = $null; handles = 700 + $i % 3; threads = 40; written_mb = $i * 0.01; gdi = 30; user = 25
      }
    } }
  $judge = { param($samples, $of = 'private_mb') @(Get-Verdicts @($samples) | Where-Object { $_.Metric.Name -eq $of })[0].Verdict }
  $flat = @(& $made { 200.0 })
  & $same 'flat' (& $judge $flat) 'steady'
  & $same 'flat, the exit code' (Get-ExitCode @(Get-Verdicts $flat)) 0
  & $same 'the graphics memory not told' (& $judge $flat 'gpu_mb') 'untold'
  & $same 'the processor, flat' (& $judge $flat 'cpu') 'steady'
  & $same 'the writes, flat' (& $judge $flat 'write_kb') 'steady'
  $leak = @(& $made { param($hour) 200.0 + 3 * $hour } 4.0)
  & $same 'a slow leak under noise' (& $judge $leak) 'grew'
  & $same 'a slow leak, the exit code' (Get-ExitCode @(Get-Verdicts $leak)) 1
  $hourly = @(Get-Verdicts $leak)[0].Hourly
  & $same 'a slow leak, by the hour' ([math]::Abs($hourly - 3) -lt 0.4) $true
  & $same 'a leak in steps' (& $judge @(& $made { param($hour) 200.0 + 10 * [math]::Floor($hour / 1.5) })) 'grew'
  & $same 'one that starts late' (& $judge @(& $made { param($hour) 200.0 + 12 * [math]::Max(0, $hour - 4.5) })) 'grew'
  & $same 'under the margin' (& $judge @(& $made { param($hour) 200.0 + 0.5 * $hour })) 'steady'
  & $same 'a cache that fills' (& $judge @(& $made { param($hour) 200.0 + 40 * (1 - [math]::Exp(-0.5 * $hour)) })) 'levelled'
  & $same 'the start alone' (& $judge @(& $made { param($hour) if ($hour -lt 0.2) { 120.0 } else { 200.0 } })) 'steady'
  & $same 'up and down' (& $judge @(& $made { param($hour) 200.0 + 15 * [math]::Sin($hour * 5) })) 'steady'
  & $same 'shrinking' (& $judge @(& $made { param($hour) 240.0 - 4 * $hour })) 'steady'
  $spike = @(& $made { 200.0 }); foreach ($i in 470..480) { $spike[$i].private_mb = 900.0 }
  & $same 'a spike at the end, which first against last takes for a leak' (& $judge $spike) 'steady'
  $handles = @(& $made { 200.0 }); for ($i = 0; $i -lt $handles.Count; $i++) { $handles[$i].handles += [int]($i / 5) }
  & $same 'handles never closed' (& $judge $handles 'handles') 'grew'
  $objects = @(& $made { 200.0 }); for ($i = 0; $i -lt $objects.Count; $i++) { $objects[$i].gdi += [int]($i / 15) }
  & $same 'GDI objects never freed' (& $judge $objects 'gdi') 'grew'
  $busier = @(& $made { 200.0 } 1.0 { param($hour) 0.4 + 0.3 * $hour })
  & $same 'the processor, busier by the hour' (& $judge $busier 'cpu') 'grew'
  $writes = @(& $made { 200.0 }); for ($i = 0; $i -lt $writes.Count; $i++) { $writes[$i].written_mb = $i * $i * 0.005 }
  & $same 'writes, more by the hour' (& $judge $writes 'write_kb') 'grew'
  & $same 'mostly up, but unevenly' (& $judge @(& $made { param($hour) 200.0 + 2 * $hour + 18 * [math]::Sin($hour * 5) })) 'unsure'
  $uneven = Get-ExitCode @([pscustomobject]@{ Verdict = 'unsure'; Metric = $metrics[0] })
  & $same 'uneven, the exit code' $uneven 2
  & $same 'too short' (& $judge $flat[0..40]) 'untold'
  & $same 'too short, the exit code' (Get-ExitCode @(Get-Verdicts $flat[0..40])) 2
  $trend = Get-Trend @(0, 1, 2, 3, 4) @(1, 3, 5, 7, 900)
  & $same 'the slope, with one far off' $trend.Slope 2
  $file = [IO.Path]::GetTempFileName()
  try {
    foreach ($sample in $leak) { [IO.File]::AppendAllText($file, ($sample | ConvertTo-Json -Compress) + [char]10, $plain) }
    [IO.File]::AppendAllText($file, '{"at":1,"cp', $plain)
    $read = @(Read-Samples $file 3>$null)
    & $same 'the file, with its last line cut short' $read.Count $leak.Count
    & $same 'the file, judged' (& $judge $read) 'grew'
  } finally { Remove-Item -LiteralPath $file }
  $said = (Write-Report $leak @(Get-Verdicts $leak)) -join ' '
  & $same 'the report names it' ($said -match 'Grew all along: Private memory\.') $true
  $wrong
}

try {
  if ($SelfTest) {
    $Settle = 15; $wrong = @(Test-Rules); if ($wrong) { $wrong; exit 1 }
    'The rules hold.'; exit 0
  }
  Set-Margins $Margin
  $place = $ExecutionContext.SessionState.Path
  if ($Read) { $samples = @(Read-Samples $place.GetUnresolvedProviderPathFromPSPath($Read)) }
  elseif ($Id) {
    if (-not $Out) { $Out = Join-Path ([IO.Path]::GetTempPath()) ('backcord-long-run-' + [DateTime]::Now.ToString('yyyyMMdd-HHmmss', $invariant) + '.jsonl') }
    $Out = $place.GetUnresolvedProviderPathFromPSPath($Out)
    if (Test-Path -LiteralPath $Out) { throw "$Out is there already: name another file with -Out" }
    if (($Hours * 60 - $Settle) * 60 / $Every -lt $windows * $least) { throw "too short to judge: $($windows * $least) samples are needed after the first $Settle minutes" }
    Write-Host "Watching process $Id for $($Hours.ToString($invariant)) hours. Samples: $Out"
    $samples = @(Watch-Process $Out)
  } else { throw 'give a process with -Id, or a file with -Read' }
  if ($samples.Count -lt 2) { throw 'too few samples' }
  $judged = @(Get-Verdicts $samples)
  Write-Report $samples $judged
  exit (Get-ExitCode $judged)
} catch {
  # Not 1, which says a number grew.
  "Can't tell: $($_.Exception.Message)"; exit 2
}
