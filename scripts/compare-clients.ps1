# What BACKCORD and another desktop client use on Windows, side by side: each
# client's whole process tree, sampled at a steady pace into a file of JSON
# lines that testing/usage_report.py reads. It only reads the system's own
# counters: it opens processes with the right to ask for those alone, and
# never reads a client's memory, files, path, command line, window title or
# traffic, nor sends it anything. A person puts both clients in the same
# state and scrolls both. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/compare-clients.ps1
#     -A BACKCORD* -B NAME|PID -State idle|chat|scroll|call|stream|long -Out FILE
#     [-Seconds 60] [-Every 5] [-OtherVersion TEXT] [-Skip NAME,NAME]
#   ... -A NAME -Start            how long a client takes to start, by hand
#   ... -SelfTest                 the tree's rules, on made-up processes
# -A and -B are a process id or a name, with * for any letters. -Skip leaves
# out what a client started that isn't its own, such as a browser. -State long
# is 12 hours, a sample each 30 seconds. Network use isn't measured: Windows
# tells it by process only to an administrator.
param(
  [string]$A = '', [string]$B = '',
  [ValidateSet('idle', 'chat', 'scroll', 'call', 'stream', 'long')][string]$State = 'idle',
  [int]$Seconds = 0, [int]$Every = 0, [string]$Out = '', [string]$OtherVersion = '',
  [string[]]$Skip = @(), [string]$Tag = '', [int]$Pair = 0, [switch]$Start, [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Globalization; using System.Linq; using System.Runtime.InteropServices; using System.Text; using System.Text.RegularExpressions;
public class Proc { public int Pid, Parent, Threads; public string Name = ""; public long Born; }
public static class Sys {
  // PROCESS_QUERY_LIMITED_INFORMATION: a process's counters, not its memory.
  const uint Limited = 0x1000;
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Entry { public uint Size, Usage, Pid; public UIntPtr Heap; public uint Module, Threads, Parent; public int Priority; public uint Flags; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Exe; }
  // PROCESS_MEMORY_COUNTERS_EX2; an older Windows fills all but the last two.
  [StructLayout(LayoutKind.Sequential)] struct Memory { public uint Size, Faults; public UIntPtr PeakSet, Set, A, B, C, D, Pagefile, PeakPagefile, Private, PrivateSet; public ulong SharedCommit; }
  [StructLayout(LayoutKind.Sequential)] struct Box { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] struct Input { public uint Size, Time; }
  delegate bool Each(IntPtr window, IntPtr extra);
  [DllImport("kernel32")] static extern IntPtr CreateToolhelp32Snapshot(uint what, uint pid);
  [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snapshot, ref Entry entry);
  [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern bool Process32NextW(IntPtr snapshot, ref Entry entry);
  [DllImport("kernel32")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("kernel32")] static extern bool GetProcessTimes(IntPtr process, out long made, out long ended, out long kernel, out long user);
  [DllImport("kernel32")] static extern bool GetProcessHandleCount(IntPtr process, out uint count);
  [DllImport("kernel32")] static extern bool K32GetProcessMemoryInfo(IntPtr process, ref Memory memory, uint size);
  [DllImport("user32")] static extern bool EnumWindows(Each each, IntPtr extra);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32")] static extern bool IsIconic(IntPtr window);
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out Box box);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] static extern bool GetLastInputInfo(ref Input input);
  [DllImport("user32")] public static extern bool SetProcessDPIAware();

  public static List<Proc> All() {
    var all = new List<Proc>(); IntPtr snapshot = CreateToolhelp32Snapshot(2, 0); if (snapshot == new IntPtr(-1)) return all;
    var entry = new Entry(); entry.Size = (uint)Marshal.SizeOf(typeof(Entry));
    for (bool more = Process32FirstW(snapshot, ref entry); more; more = Process32NextW(snapshot, ref entry)) {
      string name = entry.Exe; if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) name = name.Substring(0, name.Length - 4);
      all.Add(new Proc { Pid = (int)entry.Pid, Parent = (int)entry.Parent, Threads = (int)entry.Threads, Name = name });
    }
    CloseHandle(snapshot); return all;
  }
  // When a process began, 0 where Windows won't say.
  public static long Born(int pid) {
    IntPtr process = OpenProcess(Limited, false, pid); if (process == IntPtr.Zero) return 0;
    long made, ended, kernel, user; bool told = GetProcessTimes(process, out made, out ended, out kernel, out user); CloseHandle(process); return told ? made : 0;
  }
  public static double Cpu(int pid) {
    IntPtr process = OpenProcess(Limited, false, pid); if (process == IntPtr.Zero) return 0;
    long made, ended, kernel, user; bool told = GetProcessTimes(process, out made, out ended, out kernel, out user); CloseHandle(process); return told ? (kernel + user) / 1e7 : 0;
  }
  // A process's numbers as JSON members; none where Windows won't say.
  public static string Numbers(int pid) {
    IntPtr process = OpenProcess(Limited, false, pid); if (process == IntPtr.Zero) return null;
    try {
      long made, ended, kernel, user; uint handles; var memory = new Memory();
      if (!GetProcessTimes(process, out made, out ended, out kernel, out user) || !GetProcessHandleCount(process, out handles)) return null;
      uint whole = (uint)Marshal.SizeOf(typeof(Memory)); memory.Size = whole; bool set = K32GetProcessMemoryInfo(process, ref memory, whole);
      if (!set) { memory = new Memory(); memory.Size = whole - 16; if (!K32GetProcessMemoryInfo(process, ref memory, whole - 16)) return null; }
      return String.Format(CultureInfo.InvariantCulture, "\"cpu\":{0:F4},\"handles\":{1},\"private\":{2},\"working\":{3},\"private_working\":{4}",
        (kernel + user) / 1e7, handles, memory.Private.ToUInt64(), memory.Set.ToUInt64(), set ? memory.PrivateSet.ToUInt64().ToString() : "null");
    } finally { CloseHandle(process); }
  }
  // The largest window that shows of those processes: its size and where it
  // is, never its title.
  public static string Window(ICollection<int> pids) {
    long best = 0; string said = null; IntPtr front = GetForegroundWindow(); uint owner; GetWindowThreadProcessId(front, out owner); bool ahead = pids.Contains((int)owner);
    EnumWindows((window, extra) => {
      uint pid; Box box; GetWindowThreadProcessId(window, out pid);
      if (!pids.Contains((int)pid) || !IsWindowVisible(window) || !GetWindowRect(window, out box)) return true;
      bool minimized = IsIconic(window); long wide = box.Right - box.Left, high = box.Bottom - box.Top, area = Math.Max(1, wide * high);
      if (wide < 1 || high < 1 || (!minimized && area < 40000) || area <= best) return true;
      best = area; said = String.Format("{{\"width\":{0},\"height\":{1},\"minimized\":{2},\"front\":{3}}}", wide, high, minimized ? "true" : "false", ahead ? "true" : "false"); return true;
    }, IntPtr.Zero);
    return said;
  }
  public static double Idle() { var input = new Input(); input.Size = 8; GetLastInputInfo(ref input); return unchecked((uint)Environment.TickCount - input.Time) / 1000.0; }
  public static string Quoted(string text) {
    var said = new StringBuilder("\""); foreach (char letter in text ?? "") { if (letter == '"' || letter == '\\') said.Append('\\').Append(letter); else if (letter < ' ') said.Append(' '); else said.Append(letter); }
    return said.Append('"').ToString();
  }
}
// The graphics card's counters, by process. The English names, which the
// other languages of Windows know too.
public class Gpu : IDisposable {
  [DllImport("pdh", CharSet = CharSet.Unicode)] static extern uint PdhOpenQueryW(string source, IntPtr user, out IntPtr query);
  [DllImport("pdh", CharSet = CharSet.Unicode)] static extern uint PdhAddEnglishCounterW(IntPtr query, string path, IntPtr user, out IntPtr counter);
  [DllImport("pdh")] static extern uint PdhCollectQueryData(IntPtr query);
  [DllImport("pdh")] static extern uint PdhCloseQuery(IntPtr query);
  [DllImport("pdh", CharSet = CharSet.Unicode)] static extern uint PdhGetRawCounterArrayW(IntPtr counter, ref uint size, ref uint count, IntPtr items);
  static readonly Regex Named = new Regex(@"^pid_(\d+)_(luid_\w+?_phys_\d+)(?:_eng_(\d+)_engtype_(.*))?$");
  IntPtr query, time, dedicated, shared; public readonly bool Told;
  public Dictionary<int, SortedDictionary<string, long>> Engines; public Dictionary<int, long> Dedicated, Shared;
  public Gpu() {
    Told = PdhOpenQueryW(null, IntPtr.Zero, out query) == 0 && PdhAddEnglishCounterW(query, @"\GPU Engine(*)\Running Time", IntPtr.Zero, out time) == 0
      && PdhAddEnglishCounterW(query, @"\GPU Process Memory(*)\Dedicated Usage", IntPtr.Zero, out dedicated) == 0 && PdhAddEnglishCounterW(query, @"\GPU Process Memory(*)\Shared Usage", IntPtr.Zero, out shared) == 0;
  }
  public void Read() {
    Engines = new Dictionary<int, SortedDictionary<string, long>>(); Dedicated = new Dictionary<int, long>(); Shared = new Dictionary<int, long>();
    if (!Told || PdhCollectQueryData(query) != 0) return;
    Go(time, (pid, name, value) => {
      if (!name.Groups[4].Success) return;
      SortedDictionary<string, long> own; if (!Engines.TryGetValue(pid, out own)) Engines[pid] = own = new SortedDictionary<string, long>();
      string engine = name.Groups[4].Value + "/" + name.Groups[2].Value + "/" + name.Groups[3].Value; long had; own.TryGetValue(engine, out had); own[engine] = had + value;
    });
    Go(dedicated, (pid, name, value) => { long had; Dedicated.TryGetValue(pid, out had); Dedicated[pid] = had + value; });
    Go(shared, (pid, name, value) => { long had; Shared.TryGetValue(pid, out had); Shared[pid] = had + value; });
  }
  static void Go(IntPtr counter, Action<int, Match, long> each) {
    uint size = 0, count = 0; PdhGetRawCounterArrayW(counter, ref size, ref count, IntPtr.Zero); if (size == 0) return;
    IntPtr items = Marshal.AllocHGlobal((int)size);
    try {
      if (PdhGetRawCounterArrayW(counter, ref size, ref count, items) != 0) return;
      // PDH_RAW_COUNTER_ITEM_W: the name, then the status at 8, the value at 24.
      for (int at = 0; at < count; at++) {
        IntPtr item = IntPtr.Add(items, at * 48); if ((uint)Marshal.ReadInt32(item, 8) > 1) continue;
        Match name = Named.Match(Marshal.PtrToStringUni(Marshal.ReadIntPtr(item)) ?? ""); if (name.Success) each(int.Parse(name.Groups[1].Value), name, Marshal.ReadInt64(item, 24));
      }
    } finally { Marshal.FreeHGlobal(items); }
  }
  public void Dispose() { if (query != IntPtr.Zero) { PdhCloseQuery(query); query = IntPtr.Zero; } }
}
// One client: the processes that are it, and all they started.
public class Client {
  readonly Func<Proc, bool> root; readonly Regex[] skipped; readonly Dictionary<int, long> known = new Dictionary<int, long>();
  public static Regex Like(string name) { if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) name = name.Substring(0, name.Length - 4); return new Regex("^" + Regex.Escape(name).Replace("\\*", ".*") + "$", RegexOptions.IgnoreCase); }
  public Client(string who, string[] skip) {
    int pid; skipped = skip.Select(Like).ToArray();
    if (int.TryParse(who, out pid)) { long born = Sys.Born(pid); root = found => found.Pid == pid && born != 0 && Sys.Born(pid) == born; }
    else { Regex name = Like(who); root = found => name.IsMatch(found.Name); }
  }
  // The roots, what was theirs before though its parent ended, and all
  // theirs started. Windows gives an ended process's id to another: only one
  // begun after its parent is its child.
  public static List<Proc> Pick(List<Proc> all, Func<Proc, bool> root, Func<int, long> born, Dictionary<int, long> known, Func<Proc, bool> skip) {
    var taken = new Dictionary<int, Proc>(); var waiting = new Queue<Proc>();
    Action<Proc, long> take = (found, at) => { found.Born = at; taken[found.Pid] = found; waiting.Enqueue(found); };
    foreach (Proc found in all) {
      long before; if (skip(found)) continue;
      if (root(found)) take(found, born(found.Pid)); else if (known.TryGetValue(found.Pid, out before) && before != 0 && born(found.Pid) == before) take(found, before);
    }
    while (waiting.Count > 0) {
      Proc parent = waiting.Dequeue();
      foreach (Proc child in all) {
        if (child.Parent != parent.Pid || child.Pid == 0 || taken.ContainsKey(child.Pid) || skip(child)) continue;
        long at = born(child.Pid); if (at == 0 || parent.Born == 0 || at >= parent.Born) take(child, at);
      }
    }
    known.Clear(); foreach (Proc found in taken.Values) known[found.Pid] = found.Born;
    return taken.Values.OrderBy(found => found.Born).ToList();
  }
  public List<Proc> Tree() { return Pick(Sys.All(), root, Sys.Born, known, found => skipped.Any(name => name.IsMatch(found.Name))); }
  // A sample's own members, as JSON; none while it isn't running.
  public string Read(Gpu gpu) {
    List<Proc> tree = Tree(); if (tree.Count == 0) return null;
    var said = new List<string>(); int unread = 0;
    foreach (Proc found in tree) {
      string numbers = Sys.Numbers(found.Pid); if (numbers == null) { unread++; continue; }
      SortedDictionary<string, long> engines; long dedicated, shared; gpu.Dedicated.TryGetValue(found.Pid, out dedicated); gpu.Shared.TryGetValue(found.Pid, out shared);
      string gpus = gpu.Engines.TryGetValue(found.Pid, out engines) ? String.Join(",", engines.Where(e => e.Value > 0).Select(e => String.Format(CultureInfo.InvariantCulture, "{0}:{1:F4}", Sys.Quoted(e.Key), e.Value / 1e7))) : "";
      said.Add(String.Format(CultureInfo.InvariantCulture, "{{\"pid\":{0},\"born\":{1:F3},\"name\":{2},\"threads\":{3},{4},\"gpu\":{{{5}}},\"gpu_dedicated\":{6},\"gpu_shared\":{7}}}",
        found.Pid, (found.Born - 116444736000000000L) / 1e7, Sys.Quoted(found.Name), found.Threads, numbers, gpus, dedicated, shared));
    }
    if (said.Count == 0) return null;
    return String.Format("\"unread\":{0},\"window\":{1},\"processes\":[{2}]", unread, Sys.Window(tree.Select(found => found.Pid).ToList()) ?? "null", String.Join(",", said));
  }
  public static string SelfTest() {
    var born = new Dictionary<int, long> { { 1, 10 }, { 2, 20 }, { 3, 30 }, { 4, 5 }, { 5, 40 }, { 6, 50 } };
    Func<int, int, string, Proc> made = (pid, parent, name) => new Proc { Pid = pid, Parent = parent, Name = name };
    var all = new List<Proc> { made(1, 99, "client"), made(2, 1, "worker"), made(3, 2, "helper"), made(4, 1, "older"), made(5, 1, "browser"), made(6, 5, "page") };
    var known = new Dictionary<int, long>(); Func<Proc, bool> root = found => found.Name == "client", skip = found => found.Name == "browser"; Func<int, long> at = pid => born[pid];
    Func<List<Proc>, string> ids = tree => String.Join(" ", tree.Select(found => found.Pid));
    var wrong = new List<string>(); Action<string, string, string> same = (what, got, want) => { if (got != want) wrong.Add(what + ": " + got + ", not " + want); };
    same("the tree, without what began before its parent or is skipped", ids(Pick(all, root, at, known, skip)), "1 2 3");
    all.RemoveAt(1); same("a child whose parent ended stays", ids(Pick(all, root, at, known, skip)), "1 3");
    born[3] = 60; same("another process with an ended one's id doesn't", ids(Pick(all, root, at, known, skip)), "1");
    same("a name with a star", Like("CLIENT*.exe").IsMatch("client-perf-67") && !Like("client").IsMatch("client-2") ? "yes" : "no", "yes");
    return String.Join("\n", wrong);
  }
}
'@
[void][Sys]::SetProcessDPIAware()
if ($SelfTest) {
  $wrong = [Client]::SelfTest()
  if ($wrong) { $wrong; exit 1 }
  'The tree''s rules hold.'; exit 0
}
if (-not $A) { throw '-A says which client: a process id or a name' }
$skipped = [string[]]@($Skip | ForEach-Object { $_ -split ',' } | Where-Object { $_ })

# From a client's first process to its first window that shows, then to the
# end of its work: 3 seconds in a row under 2% of a core.
if ($Start) {
  $client = New-Object Client $A, $skipped
  if ($client.Tree().Count) { throw "$A runs already: quit it first" }
  "Start $A by hand. Waiting."
  while (-not ($tree = $client.Tree()).Count) { Start-Sleep -Milliseconds 50 }
  $born = [DateTime]::FromFileTimeUtc($tree[0].Born); $shown = $null; $quiet = 0; $last = $null; $clock = [Diagnostics.Stopwatch]::StartNew()
  while ($quiet -lt 3 -and $clock.Elapsed.TotalSeconds -lt 180) {
    $tree = $client.Tree(); if (-not $tree.Count) { throw "$A ended" }
    if (-not $shown -and [Sys]::Window([int[]]@($tree | ForEach-Object { $_.Pid }))) { $shown = [DateTime]::UtcNow }
    if (-not $last -or $clock.Elapsed.TotalSeconds - $last[0] -ge 1) {
      $cpu = 0.0; foreach ($one in $tree) { $cpu += [Sys]::Cpu($one.Pid) }
      $now = $clock.Elapsed.TotalSeconds
      if ($last -and $shown) { if (($cpu - $last[1]) / ($now - $last[0]) -lt 0.02) { $quiet++ } else { $quiet = 0 } }
      $last = @($now, $cpu)
    }
    Start-Sleep -Milliseconds 50
  }
  $said = if ($shown) { '{0:N0} ms' -f ($shown - $born).TotalMilliseconds } else { 'none in 3 minutes' }
  "first window: $said (to 50 ms or so)"
  if ($quiet -ge 3) { 'at rest: {0:N1} s, {1:N1} s of processor time' -f (([DateTime]::UtcNow - $born).TotalSeconds - 3), $last[1] } else { 'at rest: not within 3 minutes' }
  exit 0
}

if (-not $Out) { throw '-Out says which file the samples go to' }
$long = $State -eq 'long'
if ($Seconds -le 0) { $Seconds = if ($long) { 43200 } else { 60 } }
if ($Every -le 0) { $Every = if ($long) { 30 } else { 5 } }
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$plain = New-Object Text.UTF8Encoding $false
function Add-Line([string]$Line) { [IO.File]::AppendAllText($Out, $Line + [Environment]::NewLine, $plain) }
function Read-Clock { [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:F3}', ([DateTime]::UtcNow - [DateTime]'1970-01-01').TotalSeconds) }

$clients = [ordered]@{ A = New-Object Client $A, $skipped }
if ($B) { $clients.B = New-Object Client $B, $skipped }
foreach ($key in $clients.Keys) { if (-not $clients[$key].Tree().Count) { throw "$(if ($key -eq 'A') { $A } else { $B }) isn't running" } }
$gpu = New-Object Gpu
$told = '"state":{0},"tag":{1},"pair":{2}' -f [Sys]::Quoted($State), [Sys]::Quoted($Tag), $Pair
Add-Line ('{{"kind":"run","t":{0},{1},"every":{2},"cores":{3},"windows":{4},"gpu":{5},"network":"not measured","names":{{"A":{6},"B":{7}}},"other_version":{8}}}' -f (Read-Clock), $told, $Every, [Environment]::ProcessorCount,
  [Sys]::Quoted([Environment]::OSVersion.Version.ToString()), $gpu.Told.ToString().ToLowerInvariant(), [Sys]::Quoted($A), [Sys]::Quoted($B), [Sys]::Quoted($OtherVersion))
$clock = [Diagnostics.Stopwatch]::StartNew(); $count = 0; $next = 0.0
try {
  while ($true) {
    $gpu.Read(); $at = Read-Clock; $idle = [Sys]::Idle().ToString('F1', [Globalization.CultureInfo]::InvariantCulture)
    foreach ($key in $clients.Keys) {
      $read = $clients[$key].Read($gpu)
      if ($read) { Add-Line ('{{"kind":"sample","t":{0},"client":"{1}",{2},"input_idle":{3},{4}}}' -f $at, $key, $told, $idle, $read) }
      else { Add-Line ('{{"kind":"gone","t":{0},"client":"{1}",{2}}}' -f $at, $key, $told) }
    }
    $count++; $next += $Every
    if ($next -gt $Seconds) { break }
    # After the PC slept, on from now rather than all it missed at once.
    if ($clock.Elapsed.TotalSeconds -gt $next + $Every) { $next = $clock.Elapsed.TotalSeconds }
    $wait = $next - $clock.Elapsed.TotalSeconds; if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
  }
} finally { $gpu.Dispose() }
"$count samples in $Out. Network: not measured. Read them with: python testing/usage_report.py $Out"
