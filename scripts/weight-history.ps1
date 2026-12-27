# How heavy each build was, kept from one build to the next: measures a running
# BACKCORD by its process id, adds a line to a history file, and says which
# number got worse than the build before it. scripts/check-weight.ps1 starts
# two builds in turn and is the surer judge of those two; this needs only the
# new one, and its chart shows what grows a little at a time. It reads the counters
# Windows keeps of that one process and the size of its program's file. It starts nothing,
# ends nothing and sends nothing. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/weight-history.ps1
#     -Id PID -Build 1.9.9 [-State idle] [-Samples 12] [-Every 5] [-Log backcord.log]
#   ... [-Build NAME] [-Base NAME] [-Chart weight.html]   reads the history alone
#   ... -SelfTest                                         its rules, on made-up numbers
# Measure a build again under the same -Build name, and its runs count as one:
# the middle of them. -State only says what the person has put it in, and
# builds are compared in the same state alone. -Margin 'cpu=2,private_mb=12'
# changes what counts as worse. It exits with 1 when a number got worse, 2 when
# it can't tell or something went wrong, 0 otherwise.
param(
  [int]$Id = 0, [string]$Build = '', [string]$Base = '',
  [ValidateSet('idle', 'chat', 'scroll', 'call', 'stream')][string]$State = 'idle',
  [ValidateRange(5, 1000)][int]$Samples = 12, [ValidateRange(1, 60)][int]$Every = 5,
  [string]$Log = '', [string]$History = '', [string]$Chart = '', [string[]]$Margin = @(), [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture
$plain = New-Object Text.UTF8Encoding $false

# What is kept of a run, and what counts as worse: more than Least and more
# than Share of what it was, whichever is more. The first guesses of
# testing/usage_report.py where it has one.
$metrics = @(
  [pscustomobject]@{ Name = 'private_mb'; Label = 'Private memory'; Unit = 'MB'; Least = 8.0; Share = 0.03; Digits = 1 }
  [pscustomobject]@{ Name = 'working_mb'; Label = 'Working set'; Unit = 'MB'; Least = 15.0; Share = 0.10; Digits = 1 }
  [pscustomobject]@{ Name = 'cpu'; Label = 'Processor, of one core'; Unit = '%'; Least = 1.0; Share = 0.0; Digits = 2 }
  [pscustomobject]@{ Name = 'gpu_mb'; Label = 'Graphics memory'; Unit = 'MB'; Least = 4.0; Share = 0.0; Digits = 1 }
  [pscustomobject]@{ Name = 'handles'; Label = 'Handles'; Unit = ''; Least = 0.0; Share = 0.15; Digits = 0 }
  [pscustomobject]@{ Name = 'threads'; Label = 'Threads'; Unit = ''; Least = 4.0; Share = 0.0; Digits = 0 }
  [pscustomobject]@{ Name = 'exe_mb'; Label = 'Program file'; Unit = 'MB'; Least = 0.0; Share = 0.02; Digits = 2 }
  [pscustomobject]@{ Name = 'start_ms'; Label = 'Start to first frame'; Unit = 'ms'; Least = 100.0; Share = 0.20; Digits = 0 }
)

# The value a share of the way through the sorted ones, between two if need be.
function Get-Quantile([double[]]$Values, [double]$Share) {
  $sorted = @($Values | Sort-Object); $at = ($sorted.Count - 1) * $Share
  $under = [int][math]::Floor($at); $over = [int][math]::Ceiling($at)
  $sorted[$under] + ($sorted[$over] - $sorted[$under]) * ($at - $under)
}
# The middle of the values and the half of them around it; nothing for none.
function Get-Spread([double[]]$Values) {
  if (-not $Values.Count) { return $null }
  [pscustomobject]@{
    mid = [math]::Round((Get-Quantile $Values 0.5), 3)
    low = [math]::Round((Get-Quantile $Values 0.25), 3)
    high = [math]::Round((Get-Quantile $Values 0.75), 3)
  }
}

# One reading of the process: nothing of any other.
function Read-Counters($Process, $Clock) {
  $Process.Refresh(); if ($Process.HasExited) { throw 'the process ended while it was measured' }
  # The class's names are the same in every language of Windows. A card whose
  # driver tells nothing leaves it out. The card's own memory alone, as in
  # testing/usage_report.py.
  $gpu = $null
  foreach ($one in @(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -Filter "Name LIKE 'pid[_]$($Process.Id)[_]%'" -ErrorAction SilentlyContinue)) {
    $gpu = [double]$gpu + [double]$one.DedicatedUsage / 1MB
  }
  [pscustomobject]@{
    at = $Clock.Elapsed.TotalSeconds; cpu_s = $Process.TotalProcessorTime.TotalSeconds
    private_mb = $Process.PrivateMemorySize64 / 1MB; working_mb = $Process.WorkingSet64 / 1MB
    gpu_mb = $gpu; handles = $Process.HandleCount; threads = $Process.Threads.Count
  }
}
# A run from its readings, the first of which only starts the processor's count.
function New-Run([string]$Name, [string]$In, [object[]]$Readings, $ExeMb, $StartMs) {
  $cpu = @(for ($i = 1; $i -lt $Readings.Count; $i++) {
    ($Readings[$i].cpu_s - $Readings[$i - 1].cpu_s) / ($Readings[$i].at - $Readings[$i - 1].at) * 100
  })
  $run = [ordered]@{ v = 1; at = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mmZ', $invariant); build = $Name; state = $In; samples = $cpu.Count }
  foreach ($metric in 'private_mb', 'working_mb', 'gpu_mb', 'handles', 'threads') {
    $run[$metric] = Get-Spread @($Readings | Select-Object -Skip 1 | ForEach-Object { $_.$metric } | Where-Object { $null -ne $_ })
  }
  $run['cpu'] = Get-Spread $cpu
  $run['exe_mb'] = if ($null -ne $ExeMb) { Get-Spread @($ExeMb) }
  $run['start_ms'] = if ($null -ne $StartMs) { Get-Spread @($StartMs) }
  [pscustomobject]$run
}
# The first frame's milliseconds in the last startup line that has them.
function Read-Start([string[]]$Lines) {
  $said = $null
  foreach ($line in $Lines) { if ($line -match 'startup: settings .*\| first frame (\d+)') { $said = [double]$Matches[1] } }
  $said
}
function Measure-Process {
  $process = Get-Process -Id $Id; $born = $process.StartTime
  $exe = (Get-CimInstance Win32_Process -Filter "ProcessId=$Id" -Property ExecutablePath).ExecutablePath
  $size = if ($exe) { (Get-Item -LiteralPath $exe).Length / 1MB }
  $start = $null
  if ($Log) {
    if ((Get-Item -LiteralPath $Log).LastWriteTime -lt $born) { throw "$Log is older than the process: it isn't its log" }
    $start = Read-Start @(Select-String -LiteralPath $Log -Pattern 'startup: settings ' | ForEach-Object { $_.Line })
  }
  Write-Host "Reading process $Id for $($Samples * $Every) seconds."
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $readings = @(Read-Counters $process $clock)
  for ($i = 1; $i -le $Samples; $i++) {
    $wait = $i * $Every - $clock.Elapsed.TotalSeconds; if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
    $readings += Read-Counters $process $clock
  }
  New-Run $Build $State $readings $size $start
}

function Add-Run([string]$Path, $Run) { [IO.File]::AppendAllText($Path, ($Run | ConvertTo-Json -Compress -Depth 4) + "`n", $plain) }
function Read-History([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { return }
  $number = 0
  foreach ($line in [IO.File]::ReadAllLines($Path)) {
    $number++; if (-not $line.Trim()) { continue }
    $run = try { $line | ConvertFrom-Json } catch { $null }
    if ($run -and $run.v -eq 1 -and $run.build -and $run.state) { $run } else { Write-Warning "line $number of the history can't be read: left out" }
  }
}
# The builds measured in a state, in the order each was first measured, with
# the middle of its runs. From three runs on, how much the runs differ is the
# spread; before that, all that their samples covered.
function Get-Builds([object[]]$Runs, [string]$In) {
  foreach ($group in @($Runs | Where-Object { $_.state -eq $In } | Group-Object build | Sort-Object { [array]::IndexOf($Runs, $_.Group[0]) })) {
    $made = [ordered]@{ build = $group.Name; runs = $group.Count; at = $group.Group[-1].at }
    foreach ($metric in $metrics) {
      $told = @($group.Group | ForEach-Object { $_.($metric.Name) } | Where-Object { $null -ne $_ })
      $spread = Get-Spread @($told | ForEach-Object { $_.mid })
      if ($told.Count -in 1, 2) {
        $spread.low = ($told | Measure-Object low -Minimum).Minimum; $spread.high = ($told | Measure-Object high -Maximum).Maximum
      }
      $made[$metric.Name] = $spread
    }
    [pscustomobject]$made
  }
}
function Get-Allowed($Metric, [double]$Was) { [math]::Max($Metric.Least, $Was * $Metric.Share) }
# Each number of the new build against the base's: worse, better, same,
# unsure (more than the margin, but the two overlap, or either spreads wider
# than the margin) or untold.
function Compare-Builds($New, $Old) {
  foreach ($metric in $metrics) {
    $now = $New.($metric.Name); $was = $Old.($metric.Name); $verdict = 'untold'; $change = 0.0; $allowed = 0.0
    if ($null -ne $now -and $null -ne $was) {
      $change = $now.mid - $was.mid; $allowed = Get-Allowed $metric $was.mid
      $wide = [math]::Max($now.high - $now.low, $was.high - $was.low) -gt $allowed
      $verdict = if ($change -gt $allowed) { if ($now.low -gt $was.high) { 'worse' } else { 'unsure' } }
        elseif ($change -lt -$allowed -and $now.high -lt $was.low) { 'better' }
        elseif ($wide) { 'unsure' } else { 'same' }
    }
    [pscustomobject]@{ Metric = $metric; Now = $now; Was = $was; Change = $change; Allowed = $allowed; Verdict = $verdict }
  }
}
function Get-ExitCode([object[]]$Compared) {
  if (@($Compared | Where-Object Verdict -eq 'worse').Count) { 1 } elseif (@($Compared | Where-Object Verdict -eq 'unsure').Count) { 2 } else { 0 }
}
function Format-Number([double]$Value, $Metric) { ($Value.ToString("N$($Metric.Digits)", $invariant) + ' ' + $Metric.Unit).Trim() }
function Format-Verdict($One) {
  $by = Format-Number ([math]::Abs($One.Change)) $One.Metric
  switch ($One.Verdict) {
    'worse' { "WORSE by $by" }
    'better' { "better by $by" }
    'same' { 'within the margin' }
    'unsure' { "can't tell: too uneven" }
    default { 'not measured in both' }
  }
}

function Write-Report([object[]]$Builds, $New, $Old, [object[]]$Compared, [string]$In) {
  "Builds measured, state ${In}:"
  $Builds | Select-Object -Last 12 | ForEach-Object {
    $row = [ordered]@{ Build = $_.build; Runs = $_.runs }
    foreach ($metric in $metrics) {
      $one = $_.($metric.Name); $row[(($metric.Name -replace '_.*') + $(if ($metric.Unit) { " $($metric.Unit)" }))] = if ($null -ne $one) { $one.mid.ToString("N$($metric.Digits)", $invariant) } else { '-' }
    }
    [pscustomobject]$row
  } | Format-Table -AutoSize | Out-String -Width 200 | ForEach-Object { $_.Trim(); '' }
  if (-not $Old) { "$($New.build) is the first of its state: nothing to compare it with."; return }
  "$($New.build) against $($Old.build):"
  $Compared | ForEach-Object {
    [pscustomobject]@{
      Number = $_.Metric.Label
      Was = if ($null -ne $_.Was) { Format-Number $_.Was.mid $_.Metric } else { '-' }
      Now = if ($null -ne $_.Now) { Format-Number $_.Now.mid $_.Metric } else { '-' }
      Margin = if ($_.Verdict -ne 'untold') { '+' + (Format-Number $_.Allowed $_.Metric) } else { '-' }
      Verdict = Format-Verdict $_
    }
  } | Format-Table -AutoSize | Out-String -Width 200 | ForEach-Object { $_.Trim(); '' }
  $worse = @($Compared | Where-Object Verdict -eq 'worse' | ForEach-Object { $_.Metric.Label })
  $unsure = @($Compared | Where-Object Verdict -eq 'unsure' | ForEach-Object { $_.Metric.Label })
  if ($worse) { "Got worse: $($worse -join ', ')." }
  if ($unsure) { "Can't tell: $($unsure -join ', '). Measure both builds again, three runs each." }
  if (-not $worse -and -not $unsure) { 'Nothing measured in both got worse by more than its margin.' }
}

# Clean steps for an axis: 1, 2 or 5 times a power of ten.
function Get-Step([double]$Span) {
  $power = [math]::Pow(10, [math]::Floor([math]::Log10($Span / 3)))
  foreach ($times in 1, 2, 5) { if ($power * $times -ge $Span / 3) { return $power * $times } }
  $power * 10
}
function Get-Place([double]$Value) { $Value.ToString('0.#', $invariant) }
# One number over the builds: its middle as a line, the spread as a wash.
function New-Panel([object[]]$Builds, $Metric, $One) {
  $told = @(for ($i = 0; $i -lt $Builds.Count; $i++) { $spread = $Builds[$i].($Metric.Name); if ($null -ne $spread) { [pscustomobject]@{ At = $i; Build = $Builds[$i]; Spread = $spread } } })
  if (-not $told) { return }
  $least = ($told | ForEach-Object { $_.Spread.low } | Measure-Object -Minimum).Minimum
  $most = ($told | ForEach-Object { $_.Spread.high } | Measure-Object -Maximum).Maximum
  # Four margins high at least, so noise doesn't look like a change.
  $room = [math]::Max(4 * (Get-Allowed $Metric $most), ($most - $least) * 1.3); if ($room -le 0) { $room = 1.0 }
  $bottom = [math]::Max(0, ($least + $most - $room) / 2); $step = Get-Step $room; $bottom = [math]::Floor($bottom / $step) * $step
  $top = [math]::Ceiling([math]::Max($bottom + $room, $most) / $step) * $step
  $left = 52; $right = 290; $high = 14; $low = 130
  $x = { param($at) if ($Builds.Count -eq 1) { ($left + $right) / 2 } else { $left + 8 + ($right - $left - 16) * $at / ($Builds.Count - 1) } }
  $y = { param($value) $low - ($low - $high) * ($value - $bottom) / ($top - $bottom) }
  $encode = { param($text) [Net.WebUtility]::HtmlEncode($text) }
  $digits = [int][math]::Max(0, -[math]::Floor([math]::Log10($step)))
  $svg = New-Object Text.StringBuilder
  for ($line = 0; $bottom + $line * $step -le $top + $step / 1000; $line++) {
    $value = $bottom + $line * $step; $place = & $y $value
    [void]$svg.Append(('<line class="{0}" x1="{1}" x2="{2}" y1="{3}" y2="{3}"/><text class="tick" x="{4}" y="{5}" text-anchor="end">{6}</text>' -f $(if ($line) { 'grid' } else { 'base' }), $left, $right, (Get-Place $place), ($left - 6), (Get-Place ($place + 4)), $value.ToString("N$digits", $invariant)))
  }
  $points = @($told | ForEach-Object { (Get-Place (& $x $_.At)) + ',' + (Get-Place (& $y $_.Spread.mid)) })
  $over = @($told | ForEach-Object { (Get-Place (& $x $_.At)) + ',' + (Get-Place (& $y $_.Spread.high)) })
  $under = @($told | ForEach-Object { (Get-Place (& $x $_.At)) + ',' + (Get-Place (& $y $_.Spread.low)) }); [array]::Reverse($under)
  [void]$svg.Append("<polygon class=""wash"" points=""$(($over + $under) -join ' ')""/><polyline class=""line"" points=""$($points -join ' ')""/>")
  foreach ($point in $told) {
    $px = Get-Place (& $x $point.At); $py = Get-Place (& $y $point.Spread.mid)
    $tip = & $encode ('{0}: {1} (half of it from {2} to {3})' -f $point.Build.build, (Format-Number $point.Spread.mid $Metric), (Format-Number $point.Spread.low $Metric), (Format-Number $point.Spread.high $Metric))
    [void]$svg.Append("<circle class=""dot"" cx=""$px"" cy=""$py"" r=""4""/><circle class=""hit"" cx=""$px"" cy=""$py"" r=""12"" tabindex=""0"" role=""img"" aria-label=""$tip"" data-tip=""$tip""/>")
  }
  $ends = "<text class=""tick"" x=""$left"" y=""150"">$(& $encode $Builds[0].build)</text>"
  if ($Builds.Count -gt 1) { $ends += "<text class=""tick"" x=""$right"" y=""150"" text-anchor=""end"">$(& $encode $Builds[-1].build)</text>" }
  $mark = @{ worse = '&#9650; '; better = '&#9660; '; unsure = '? ' }[[string]$One.Verdict]
  $said = if ($One) { $mark + (& $encode (Format-Verdict $One)) } else { '' }
  "<figure><figcaption><b>$(& $encode $Metric.Label)</b><strong>$(Format-Number $told[-1].Spread.mid $Metric)</strong><small>$said</small></figcaption><svg viewBox=""0 0 300 156"" role=""group"" aria-label=""$(& $encode $Metric.Label)"">$svg$ends</svg></figure>"
}
function New-Chart([object[]]$Builds, $New, $Old, [object[]]$Compared, [string]$In) {
  $shown = @($Builds | Select-Object -Last 30)
  $panels = foreach ($metric in $metrics) { New-Panel $shown $metric ($Compared | Where-Object { $_.Metric.Name -eq $metric.Name }) }
  $heads = ($metrics | ForEach-Object { '<th>' + $_.Label + $(if ($_.Unit) { ', ' + $_.Unit }) + '</th>' }) -join ''
  $rows = foreach ($one in $shown) {
    $cells = ($metrics | ForEach-Object { $spread = $one.($_.Name); '<td>' + $(if ($null -ne $spread) { $spread.mid.ToString("N$($_.Digits)", $invariant) } else { '-' }) + '</td>' }) -join ''
    "<tr><th>$([Net.WebUtility]::HtmlEncode($one.build))</th><td>$($one.runs)</td>$cells</tr>"
  }
  $against = if ($Old) { "$($New.build) against $($Old.build)" } else { "$($New.build), the first" }
  $style = @'
:root{color-scheme:light dark;--page:#f9f9f9;--surface:#fff;--ink:#191919;--soft:#666;--grid:#e7e7e7;--base:#c2c2c2;--series:#257de0}
@media(prefers-color-scheme:dark){:root{--page:#0b0b0b;--surface:#191919;--ink:#efefef;--soft:#9c9c9c;--grid:#303030;--base:#474747;--series:#338ced}}
body{margin:0;padding:24px;background:var(--page);color:var(--ink);font:14px system-ui,"Segoe UI",sans-serif}
h1{font-size:20px;margin:0}p{color:var(--soft);margin:4px 0 20px}
main{display:grid;grid-template-columns:repeat(auto-fill,minmax(290px,1fr));gap:12px}
figure,.table{margin:0;padding:14px;background:var(--surface);border-radius:8px}
figcaption{display:grid;grid-template-columns:1fr auto;gap:2px 8px}small{grid-column:1/-1;color:var(--soft);min-height:18px}
svg{display:block;width:100%}.grid,.base{stroke:var(--grid)}.base{stroke:var(--base)}
.tick{fill:var(--soft);font-size:10px;font-variant-numeric:tabular-nums}.wash{fill:var(--series);opacity:.1}
.line{fill:none;stroke:var(--series);stroke-width:2;stroke-linejoin:round;stroke-linecap:round}
.dot{fill:var(--series);stroke:var(--surface);stroke-width:2}.hit{fill:transparent;outline:none}.hit:focus{stroke:var(--ink)}
.table{margin-top:12px;overflow-x:auto}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
th,td{padding:6px 8px;text-align:right;border-top:1px solid var(--grid);font-weight:400}thead th{border:0;color:var(--soft)}th:first-child{text-align:left}
#tip{position:fixed;display:none;max-width:260px;padding:6px 9px;border-radius:6px;background:var(--ink);color:var(--surface);pointer-events:none}
'@
  $script = @'
const tip=document.getElementById('tip');
for(const hit of document.querySelectorAll('.hit')){
const show=()=>{const at=hit.getBoundingClientRect();tip.textContent=hit.dataset.tip;tip.style.display='block';
tip.style.left=Math.max(4,Math.min(at.left,innerWidth-tip.offsetWidth-4))+'px';tip.style.top=(at.top>tip.offsetHeight+8?at.top-tip.offsetHeight-4:at.bottom+4)+'px'};
const hide=()=>{tip.style.display='none'};
hit.onmouseenter=hit.onfocus=show;hit.onmouseleave=hit.onblur=hide}
'@
  @"
<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>BACKCORD: weight of each build</title><style>
$style</style></head><body><h1>Weight of each build</h1><p>State: $In. $([Net.WebUtility]::HtmlEncode($against)). The line is the middle of the samples, the wash around it the half of them nearest it. An axis need not start at 0.</p>
<main>$($panels -join "`n")</main>
<div class="table"><table><thead><tr><th>Build</th><th>Runs</th>$heads</tr></thead><tbody>$($rows -join "`n")</tbody></table></div>
<div id="tip" role="status"></div><script>
$script</script></body></html>
"@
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

# Made-up readings: no process is read, and only a file of its own is written.
function Test-Rules {
  $wrong = New-Object Collections.Generic.List[string]
  $same = { param($what, $got, $want) if ("$got" -ne "$want") { $wrong.Add("${what}: $got, not $want") } }
  $readings = { param($memory, $noise)
    for ($i = 0; $i -le 12; $i++) {
      $off = (($i % 5) - 2) * $noise
      [pscustomobject]@{ at = $i * 5.0; cpu_s = $i * 0.02; private_mb = $memory + $off; working_mb = $memory + 40.0; gpu_mb = 60.0; handles = 500; threads = 30 }
    } }
  $made = { param($name, $memory, $noise, $exe = 50.0, $in = 'idle') New-Run $name $in @(& $readings $memory $noise) $exe 180.0 }
  $judge = { param($runs, $of = 'private_mb') $all = @(Get-Builds $runs 'idle'); @(Compare-Builds $all[-1] $all[-2] | Where-Object { $_.Metric.Name -eq $of })[0].Verdict }
  $old = & $made 'a' 200.0 0.5
  & $same 'the middle' $old.private_mb.mid 200
  & $same 'the processor, of one core' $old.cpu.mid 0.4
  & $same 'more than the margin' (& $judge @($old, (& $made 'b' 215.0 0.5))) 'worse'
  & $same 'less than the margin' (& $judge @($old, (& $made 'b' 206.0 0.5))) 'same'
  & $same 'much less' (& $judge @($old, (& $made 'b' 180.0 0.5))) 'better'
  & $same 'uneven samples' (& $judge @($old, (& $made 'b' 215.0 20.0))) 'unsure'
  & $same 'a larger program' (& $judge @($old, (& $made 'b' 200.0 0.5 52.0)) 'exe_mb') 'worse'
  & $same 'not told' (& $judge @($old, (& $made 'b' 200.0 0.5 $null)) 'exe_mb') 'untold'
  $spike = @(& $readings 200.0 0.5); $spike[6].private_mb = 900.0
  & $same 'one sample far off' (& $judge @($old, (New-Run 'b' 'idle' $spike 50.0 180.0))) 'same'
  $runs = @($old, (& $made 'b' 200.0 0.5), (& $made 'b' 260.0 0.5), (& $made 'b' 201.0 0.5))
  & $same 'one run far off of three' (& $judge $runs) 'unsure'
  & $same 'the order, with the old one measured again' ((@(Get-Builds ($runs + $old) 'idle') | ForEach-Object { "$($_.build)$($_.runs)" }) -join ' ') 'a2 b3'
  & $same 'another state' @(Get-Builds @($old, (& $made 'b' 200.0 0.5 50.0 'call')) 'idle').Count 1
  & $same 'the exit code' (Get-ExitCode @([pscustomobject]@{ Verdict = 'unsure' }, [pscustomobject]@{ Verdict = 'worse' })) 1
  & $same 'the first frame' (Read-Start @('x startup: settings 60 ms | window 120 | first frame 180 | presented 190 | session restored 150 | chat shown 240', 'x startup: window 9 ms | cached snapshot shown 1 | y')) 180
  $file = [IO.Path]::GetTempFileName()
  try {
    Add-Run $file $old; Add-Run $file (& $made 'b' 215.5 0.5); [IO.File]::AppendAllText($file, '{"v":1,"bui', $plain)
    $read = @(Read-History $file 3>$null)
    & $same 'the file, with its last line cut short' (($read | ForEach-Object { "$($_.build) $($_.private_mb.mid.ToString($invariant))" }) -join ', ') 'a 200, b 215.5'
    & $same 'the file, judged' (& $judge $read) 'worse'
    $all = @(Get-Builds $read 'idle'); $page = New-Chart $all $all[1] $all[0] @(Compare-Builds $all[1] $all[0]) 'idle'
    & $same 'the panels' ([regex]::Matches($page, '<figure>').Count) $metrics.Count
  } finally { Remove-Item -LiteralPath $file }
  $wrong
}

try {
  if ($SelfTest) {
    $wrong = @(Test-Rules); if ($wrong) { $wrong; exit 1 }
    'The rules hold.'; exit 0
  }
  Set-Margins $Margin
  if (-not $History) { $History = Join-Path (Split-Path $PSScriptRoot) 'docs\measurements\weight-history.jsonl' }
  $History = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($History)
  if ($Id) {
    if ($Build -notmatch '^[\w.+-]{1,40}$') { throw '-Build names the build measured: up to 40 letters, digits, points, + and -' }
    Add-Run $History (Measure-Process)
  }
  $runs = @(Read-History $History)
  if (-not $runs) { throw "no build in $History yet: measure one with -Id and -Build" }
  if (-not $PSBoundParameters.ContainsKey('State')) { if (-not $Id) { $State = $runs[-1].state } }
  $builds = @(Get-Builds $runs $State); if (-not $builds) { throw "no build measured in the state $State" }
  if (-not $Build) { $Build = $builds[-1].build }
  $names = @($builds | ForEach-Object build); $at = [array]::IndexOf($names, $Build)
  if ($at -lt 0) { throw "$Build wasn't measured in the state $State" }
  $old = $null
  if ($Base) { $from = [array]::IndexOf($names, $Base); if ($from -lt 0 -or $from -eq $at) { throw "$Base isn't another build measured in the state $State" }; $old = $builds[$from] }
  elseif ($at -gt 0) { $old = $builds[$at - 1] }
  $new = $builds[$at]; $compared = @(if ($old) { Compare-Builds $new $old })
  Write-Report $builds $new $old $compared $State
  if ($Chart) {
    $Chart = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Chart)
    [IO.File]::WriteAllText($Chart, (New-Chart $builds $new $old $compared $State), $plain); "Chart: $Chart"
  }
  exit (Get-ExitCode $compared)
} catch {
  # Not 1, which says a number got worse.
  "Can't tell: $($_.Exception.Message)"; exit 2
}
