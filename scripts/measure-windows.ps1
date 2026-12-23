# What a running BACKCORD (or any program) uses on Windows: the processor time
# of each thread over a while, by its name and the module it started in, and
# its private memory by kind. The share of a core counts the processor's
# cycles; Windows' own times count whole 15.6 ms ticks, which a thread that
# works a moment at a time can miss. Wakes/s is how often a thread was given
# the processor, which is what timers cost at rest. The log's last startup:
# lines come first, from -Log or BACKCORD's own folder. It only reads. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/measure-windows.ps1 [-Id PID | -Name BACKCORD*] [-Seconds 20] [-Log backcord.log]
param([int]$Id = 0, [string]$Name = 'BACKCORD*', [int]$Seconds = 20, [string]$Log = "$env:LOCALAPPDATA\Spike848\BACKCORD\data\backcord.log")
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Linq; using System.Runtime.InteropServices;
public static class Measure {
  [StructLayout(LayoutKind.Sequential)] struct Region { public ulong Base, Allocation; public uint First, Pad; public ulong Size; public uint State, Protect, Type, Pad2; }
  [DllImport("kernel32")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
  [DllImport("kernel32")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("kernel32")] static extern int GetThreadDescription(IntPtr thread, out IntPtr text);
  [DllImport("kernel32")] static extern IntPtr LocalFree(IntPtr memory);
  [DllImport("kernel32")] static extern bool GetThreadTimes(IntPtr thread, out long made, out long ended, out long kernel, out long user);
  [DllImport("kernel32")] static extern bool QueryThreadCycleTime(IntPtr thread, out ulong cycles);
  [DllImport("kernel32")] static extern IntPtr GetCurrentThread();
  [DllImport("ntdll")] static extern int NtQueryInformationThread(IntPtr thread, int what, out IntPtr value, int length, IntPtr returned);
  [DllImport("kernel32")] static extern UIntPtr VirtualQueryEx(IntPtr process, UIntPtr at, out Region region, UIntPtr size);
  public static double CyclesPerSecond() {
    ulong before, after; var clock = System.Diagnostics.Stopwatch.StartNew(); QueryThreadCycleTime(GetCurrentThread(), out before);
    while (clock.ElapsedMilliseconds < 400) { }
    double seconds = clock.Elapsed.TotalSeconds; QueryThreadCycleTime(GetCurrentThread(), out after); return (after - before) / seconds;
  }
  public static ulong Start(uint id) {
    IntPtr thread = OpenThread(0x0040, false, id); if (thread == IntPtr.Zero) return 0;
    IntPtr start; int status = NtQueryInformationThread(thread, 9, out start, IntPtr.Size, IntPtr.Zero); CloseHandle(thread);
    return status == 0 ? (ulong)start.ToInt64() : 0;
  }
  public static string Thread(uint id, out double ms, out ulong cycles) {
    ms = 0; cycles = 0; IntPtr thread = OpenThread(0x0800, false, id); if (thread == IntPtr.Zero) return "(gone)";
    string name = ""; IntPtr text; if (GetThreadDescription(thread, out text) >= 0) { name = Marshal.PtrToStringUni(text); LocalFree(text); }
    long made, ended, kernel, user; if (GetThreadTimes(thread, out made, out ended, out kernel, out user)) ms = (kernel + user) / 1e4;
    QueryThreadCycleTime(thread, out cycles); CloseHandle(thread); return name == "" ? "(unnamed)" : name;
  }
  public static string Memory(int id) {
    IntPtr process = OpenProcess(0x0400, false, id); if (process == IntPtr.Zero) return "memory: no access";
    ulong at = 0, combined = 0, plain = 0; Region region; var sizes = new Dictionary<ulong, ulong>();
    while (VirtualQueryEx(process, (UIntPtr)at, out region, (UIntPtr)48) != UIntPtr.Zero) {
      if (region.State == 0x1000 && region.Type == 0x20000) {
        if ((region.Protect & 0x400) != 0) { combined += region.Size; ulong had; sizes.TryGetValue(region.Allocation, out had); sizes[region.Allocation] = had + region.Size; }
        else plain += region.Size;
      }
      ulong next = region.Base + region.Size; if (next <= at) break; at = next;
    }
    CloseHandle(process);
    return String.Format("private: {0} MB heap and stacks, {1} MB write-combined (the graphics driver's and renderer's uploads: {2})", plain >> 20, combined >> 20,
      String.Join(", ", sizes.Values.GroupBy(s => s >> 20).OrderByDescending(g => g.Key).Take(8).Select(g => g.Count() + "x" + g.Key + " MB")));
  }
}
'@
$processes = if ($Id) { Get-Process -Id $Id } else { Get-Process -Name $Name }
function Read-Threads($process) {
  $process.Refresh(); $read = @{}
  foreach ($thread in $process.Threads) { $ms = 0.0; $cycles = [uint64]0; $name = [Measure]::Thread([uint32]$thread.Id, [ref]$ms, [ref]$cycles); $read[$thread.Id] = @($name, $ms, $cycles) }
  $read
}
function Find-Module($modules, [uint64]$at) {
  foreach ($module in $modules) {
    $base = [uint64]$module.BaseAddress.ToInt64()
    if ($at -ge $base -and $at -lt $base + $module.ModuleMemorySize) { return $module.ModuleName }
  }
  '?'
}
# How many times each thread was switched to, by its id. The class's names are
# the same in every language of Windows, unlike the performance counters'.
function Read-Wakes($process) {
  $read = @{}
  Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess=$($process.Id)" -ErrorAction SilentlyContinue |
    ForEach-Object { $read[[int]$_.IDThread] = [double]$_.ContextSwitchesPersec }
  $read
}
if (Test-Path -LiteralPath $Log) { Select-String -LiteralPath $Log -Pattern 'startup: ' | Select-Object -Last 2 | ForEach-Object { $_.Line } }
$rate = [Measure]::CyclesPerSecond()
$wakes = @{}; $clock = @{}
foreach ($process in $processes) { $wakes[$process.Id] = Read-Wakes $process; $clock[$process.Id] = [Diagnostics.Stopwatch]::StartNew() }
$before = @{}; foreach ($process in $processes) { $before[$process.Id] = Read-Threads $process }
Start-Sleep $Seconds
foreach ($process in $processes) {
  $after = Read-Threads $process; $was = $before[$process.Id]; $modules = $process.Modules
  $woke = Read-Wakes $process; $had = $wakes[$process.Id]; $took = $clock[$process.Id].Elapsed.TotalSeconds; $perSecond = @{}; $all = 0.0
  foreach ($thread in $woke.Keys) {
    $since = if ($had.ContainsKey($thread)) { $had[$thread] } else { 0 }
    $perSecond[$thread] = [math]::Round(($woke[$thread] - $since) / $took, 1); $all += ($woke[$thread] - $since) / $took
  }
  '{0} {1}: working set {2:N0} MB, private {3:N0} MB, {4} threads' -f $process.ProcessName, $process.Id, ($process.WorkingSet64 / 1MB), ($process.PrivateMemorySize64 / 1MB), $after.Count
  [Measure]::Memory($process.Id)
  if ($woke.Count) { 'wakes: {0:N1} a second, all threads' -f $all } else { 'wakes: Windows gave none' }
  $after.GetEnumerator() | ForEach-Object {
    $start = if ($was.ContainsKey($_.Key)) { $was[$_.Key][2] } else { 0 }
    [pscustomobject]@{ 'Core %' = [math]::Round(($_.Value[2] - $start) / $rate / $Seconds * 100, 2); 'Wakes/s' = $perSecond[[int]$_.Key]; 'Total s' = [math]::Round($_.Value[1] / 1000, 1); Thread = $_.Value[0]; Id = $_.Key }
  } | Sort-Object 'Core %', 'Total s' -Descending | Select-Object -First 16 |
    Select-Object 'Core %', 'Wakes/s', 'Total s', Thread, @{ Name = 'Started in'; Expression = { Find-Module $modules ([Measure]::Start([uint32]$_.Id)) } } | Format-Table -AutoSize | Out-String
}
