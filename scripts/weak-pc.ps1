# How a Windows build of BACKCORD does on a weak PC, as near as this one can
# imitate it: starts it on the local preview, which needs no account and no
# network, in three ways in turn: as it is; on -Cores of this PC's slowest cores,
# one thread of each; and on those drawing on the processor, as with no graphics
# card. Each in a new folder, at one window size, behind the other windows. Then
# testing/usage_report.py --states says each one's first frame, processor and
# memory at rest. It ends only what it started. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/weak-pc.ps1 -Exe BACKCORD.exe
#     [-Cores 4] [-Runs 5] [-Starts 5] [-Settle 45] [-Seconds 30] [-Idle 0]
#   ... -SelfTest    its rules; starts one command prompt with no window
# What isn't imitated: 8 GB of memory, which BACKCORD alone never fills, so its
# memory is only told; a slow disk; and the count of processors, which programs
# still read as all of this PC's, so BACKCORD may start more threads than on a true
# weak PC. -Starts 0 leaves the first frame out. -Idle MINUTES stops when someone
# used the PC in the last so many. It judges no build: it exits with 0 when all was
# measured, 2 when not. Use the PC for nothing else meanwhile: about 22 minutes.
param([string]$Exe = '', [ValidateRange(1, 64)][int]$Cores = 4, [ValidateRange(1, 100)][int]$Runs = 5,
  [ValidateRange(0, 100)][int]$Starts = 5, [int]$Settle = 45, [int]$Seconds = 30, [int]$Width = 1500, [int]$Height = 1000,
  [ValidateRange(0, 1440)][int]$Idle = 0, [string]$Out = '', [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$plain = New-Object Text.UTF8Encoding $false
try { . "$PSScriptRoot\weight-runs.ps1" } catch { "CAN'T TELL: $($_.Exception.Message)"; exit 2 }

Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.ComponentModel; using System.Runtime.InteropServices;
public class Processor { public int Group, Index, Core, Speed; }
public static class Processors {
  [DllImport("kernel32", SetLastError = true)] static extern bool GetSystemCpuSetInformation(IntPtr sets, uint size, out uint needed, IntPtr process, uint flags);
  // Each logical processor. A higher EfficiencyClass is a faster, thirstier core.
  public static List<Processor> All() {
    uint size; GetSystemCpuSetInformation(IntPtr.Zero, 0, out size, IntPtr.Zero, 0);
    var all = new List<Processor>(); IntPtr sets = Marshal.AllocHGlobal((int)size + 1);
    try {
      if (!GetSystemCpuSetInformation(sets, size, out size, IntPtr.Zero, 0)) throw new Win32Exception();
      // SYSTEM_CPU_SET_INFORMATION: its size, its type (0 is a CPU set), the id
      // at 8, the group at 12, then a byte each: the processor at 14, its core
      // at 15, its efficiency class at 18.
      for (int at = 0, length; at < size; at += length) {
        IntPtr one = IntPtr.Add(sets, at); length = Marshal.ReadInt32(one); if (length <= 0) break;
        if (Marshal.ReadInt32(one, 4) != 0) continue;
        all.Add(new Processor { Group = Marshal.ReadInt16(one, 12), Index = Marshal.ReadByte(one, 14), Core = Marshal.ReadByte(one, 15), Speed = Marshal.ReadByte(one, 18) });
      }
    } finally { Marshal.FreeHGlobal(sets); }
    return all;
  }
}
'@
# One logical processor of each of the slowest cores. An affinity reaches one
# group, so only the first counts.
function Get-Slowest([object[]]$All, [int]$Count) {
  $cores = @($All | Where-Object { $_.Group -eq 0 } | Group-Object Core | ForEach-Object { $_.Group | Sort-Object Index | Select-Object -First 1 })
  if ($cores.Count -lt $Count) { throw "this PC has $($cores.Count) cores, not $Count" }
  @($cores | Sort-Object Speed, Index | Select-Object -First $Count)
}
function Get-Mask([object[]]$Chosen) {
  $mask = [long]0; foreach ($one in $Chosen) { $mask = $mask -bor ([long]1 -shl $one.Index) }
  $mask
}

if ($SelfTest) {
  $wrong = 0
  function Test-Same([string]$What, $Got, $Wanted) {
    if ("$Got" -cne "$Wanted") { $script:wrong++; "WRONG  ${What}: '$Got', not '$Wanted'" } else { "ok     $What" }
  }
  # Two fast cores of two threads, then four slow ones; and four of two threads.
  $made = { param($index, $core, $speed, $group) [pscustomobject]@{ Index = $index; Core = $core; Speed = $speed; Group = $group } }
  $mixed = @((& $made 0 0 1 0), (& $made 1 0 1 0), (& $made 2 2 1 0), (& $made 3 2 1 0)) + @(4..7 | ForEach-Object { & $made $_ $_ 0 0 })
  Test-Same 'the slow cores' ((Get-Slowest $mixed 4 | ForEach-Object Index) -join ' ') '4 5 6 7'
  Test-Same 'then one thread of a fast one' ((Get-Slowest $mixed 5 | ForEach-Object Index) -join ' ') '4 5 6 7 0'
  Test-Same 'their mask' (Get-Mask (Get-Slowest $mixed 4)) 240
  $alike = @(0..7 | ForEach-Object { & $made $_ ([int][math]::Floor($_ / 2)) 0 0 })
  Test-Same 'no two threads of one core' ((Get-Slowest $alike 4 | ForEach-Object Index) -join ' ') '0 2 4 6'
  Test-Same 'not of another group' $(try { Get-Slowest @(0..3 | ForEach-Object { & $made $_ $_ 0 1 }) 1 } catch { $_.Exception.Message }) 'this PC has 0 cores, not 1'
  Test-Same 'the highest processor' ('{0:x}' -f (Get-Mask @((& $made 63 63 0 0)))) '8000000000000000'
  $here = [Processors]::All()
  Test-Same 'as many processors here as Windows counts' @($here | Where-Object { $_.Group -eq 0 }).Count ([Environment]::ProcessorCount)
  $mask = Get-Mask (Get-Slowest $here 1); $own = [Diagnostics.Process]::GetCurrentProcess(); $before = [long]$own.ProcessorAffinity
  $start = New-Object Diagnostics.ProcessStartInfo "$env:SystemRoot\System32\cmd.exe"
  $start.Arguments = '/d /k'; $start.UseShellExecute = $false; $start.CreateNoWindow = $true; $start.RedirectStandardInput = $true; $start.RedirectStandardOutput = $true
  $process = Start-Bound $start $mask
  try { Test-Same 'a program started has the processors chosen' ([long]$process.ProcessorAffinity) $mask } finally { Stop-Build $process }
  $own.Refresh(); Test-Same 'and this one has its own back' ([long]$own.ProcessorAffinity) $before
  if ($wrong) { "$wrong wrong"; exit 1 }
  exit 0
}

$work = ''; $code = 2
try {
  if (-not $Exe) { throw '-Exe says which build to measure' }
  $program = (Resolve-Path -LiteralPath $Exe).ProviderPath
  $chosen = Get-Slowest ([Processors]::All()) $Cores; $mask = Get-Mask $chosen
  $builds = @{ free = $program; cores = $program; weak = $program }
  $masks.cores = $mask; $masks.weak = $mask; $extra.weak = '--renderer software'
  "few cores: processors $(($chosen | ForEach-Object Index) -join ', '), of $([Environment]::ProcessorCount)"
  # Before any window: sizes are the screen's own pixels, as the samples' are.
  [void][Place]::SetProcessDPIAware()
  $folder = Join-Path ([IO.Path]::GetTempPath()) "backcord-weak-$PID"
  New-Item -ItemType Directory $folder | Out-Null; $work = $folder
  if (-not $Out) { $Out = Join-Path $work 'samples.jsonl' }
  $Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
  if (Test-Path -LiteralPath $Out) { throw "$Out is there already: samples of another day would count" }
  Measure-All @('free', 'cores', 'weak') $Runs $Starts $Out
  "samples: $Out"
  $said = Invoke-Report $Out '--states'; $said.Lines
  $code = if ($said.Code) { 2 } else { 0 }
} catch {
  "CAN'T TELL: $($_.Exception.Message)"
} finally {
  if ($work) {
    Get-ChildItem -LiteralPath $work -Directory | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    if (-not (Get-ChildItem -LiteralPath $work)) { Remove-Item -LiteralPath $work }
  }
}
exit $code
