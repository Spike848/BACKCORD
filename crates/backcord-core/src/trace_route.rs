//! A trace route to the call's voice server, as Discord's call debug panel
//! offers: Windows' `tracert` finds the routers on the way, then each is
//! pinged a few times, as mtr does, for its loss and its round trips, the
//! last, the average, the best and the worst. The commands' output is read
//! by its numbers rather than its words, so an Italian Windows reads as an
//! English one does.

use std::{fmt::Write, net::IpAddr};

/// The pings each router is sent, and how long each waits, in ms.
pub const PINGS: u32 = 5;
#[cfg(windows)]
const WAIT_MS: u32 = 1000;
/// The most routers on the way.
#[cfg(windows)]
const HOPS: u32 = 30;

/// One router on the way: its place, its address when it answered, and its
/// round trips, `tracert`'s probes and the pings after them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hop {
    pub number: u32,
    pub address: Option<String>,
    pub sent: u32,
    pub received: u32,
    pub last: Option<u32>,
    pub best: Option<u32>,
    pub worst: Option<u32>,
    /// The round trips received, added up, for the average.
    total: u64,
    /// It's been pinged, or has no address to ping.
    pub pinged: bool,
}

impl Hop {
    /// Router `number` on the way, at `address` when it answered; one
    /// that didn't has nothing to ping.
    pub fn new(number: u32, address: Option<String>) -> Self {
        Self {
            number,
            pinged: address.is_none(),
            address,
            ..Self::default()
        }
    }

    /// Takes round trips, in ms, none for each probe unanswered.
    pub fn take(&mut self, trips: &[Option<u32>]) {
        for trip in trips {
            self.sent += 1;
            let Some(trip) = *trip else { continue };
            self.received += 1;
            self.total += u64::from(trip);
            self.last = Some(trip);
            self.best = Some(self.best.map_or(trip, |best| best.min(trip)));
            self.worst = Some(self.worst.map_or(trip, |worst| worst.max(trip)));
        }
    }

    /// The share of probes unanswered, in percent.
    pub fn loss(&self) -> Option<f32> {
        (self.sent > 0).then(|| (self.sent - self.received) as f32 * 100.0 / self.sent as f32)
    }

    /// The average round trip, in ms.
    pub fn average(&self) -> Option<u32> {
        (self.received > 0).then(|| (self.total / u64::from(self.received)) as u32)
    }
}

/// How a trace goes: the routers found so far, whether they're being
/// pinged, whether it's over, and why it failed when it did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    pub host: String,
    pub hops: Vec<Hop>,
    /// The routers are found, and being pinged.
    pub pinging: bool,
    pub done: bool,
    pub error: Option<String>,
}

/// The host of a voice server's endpoint, without its port:
/// "c-mxp06-1a2b.discord.media:443" is "c-mxp06-1a2b.discord.media".
pub fn host(endpoint: &str) -> &str {
    let endpoint = endpoint.trim();
    if let Some(inner) = endpoint.strip_prefix('[') {
        return inner.split(']').next().unwrap_or(inner);
    }
    match endpoint.rsplit_once(':') {
        Some((host, port))
            if !host.contains(':')
                && !port.is_empty()
                && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        _ => endpoint,
    }
}

/// A round trip as `tracert` writes one: "12" before "ms", "<1" for under
/// a millisecond, "12ms" together; none for "*".
fn round_trip(word: &str) -> Option<u32> {
    let word = word.strip_suffix("ms").unwrap_or(word);
    let (under, digits) = match word.strip_prefix('<') {
        Some(digits) => (true, digits),
        None => (false, word),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let trip: u32 = digits.parse().ok()?;
    Some(if under { trip.saturating_sub(1) } else { trip })
}

/// An address, as `tracert -d` writes one, perhaps in brackets.
fn address(word: &str) -> Option<String> {
    let word = word.trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')' | ',' | ':'));
    let word = word.strip_suffix('.').unwrap_or(word);
    word.parse::<IpAddr>()
        .ok()
        .map(|address| address.to_string())
}

/// A line of `tracert`'s output about a router: its number, its probes'
/// round trips, and its address when it answered. Other lines (the
/// heading, the end) are none.
pub fn parse_hop(line: &str) -> Option<(u32, Vec<Option<u32>>, Option<String>)> {
    let mut words = line.split_whitespace();
    let number: u32 = words.next()?.parse().ok()?;
    let (mut probes, mut found) = (Vec::new(), None);
    let mut words = words.peekable();
    while let Some(word) = words.next() {
        if word == "*" {
            probes.push(None);
        } else if let Some(trip) = round_trip(word) {
            // "12 ms", or "12ms" in one.
            if word.ends_with("ms") || words.peek() == Some(&"ms") {
                if !word.ends_with("ms") {
                    words.next();
                }
                probes.push(Some(trip));
            } else if let Some(at) = address(word) {
                found = Some(at);
                break;
            }
        } else if let Some(at) = address(word) {
            found = Some(at);
            break;
        } else {
            // Words, such as "Request timed out.": nothing more to read.
            break;
        }
    }
    (!probes.is_empty() || found.is_some()).then_some((number, probes, found))
}

/// The round trips in `ping`'s replies, in ms: a reply has its time as
/// "=12ms" or "<1ms" ("time=" in English, "durata=" in Italian), which the
/// summary's "= 12ms" doesn't. Replies missing were lost.
pub fn parse_ping(output: &str) -> Vec<u32> {
    output
        .lines()
        .filter_map(|line| {
            let bytes = line.as_bytes();
            let mut at = 0;
            while let Some(found) = line[at..].find("ms") {
                let end = at + found;
                let start = line[..end]
                    .rfind(|c: char| !c.is_ascii_digit())
                    .map_or(0, |before| before + 1);
                if start < end && start > 0 && matches!(bytes[start - 1], b'=' | b'<') {
                    let trip: u32 = line[start..end].parse().ok()?;
                    return Some(if bytes[start - 1] == b'<' {
                        trip.saturating_sub(1)
                    } else {
                        trip
                    });
                }
                at = end + 2;
            }
            None
        })
        .collect()
}

/// The trace as text, for the clipboard: a line for each router, as mtr's
/// report lists them.
pub fn report(trace: &Trace) -> String {
    let mut text = format!("Trace route to {}\n", trace.host);
    let _ = writeln!(
        text,
        "{:>3}  {:<39} {:>6} {:>4} {:>6} {:>6} {:>6} {:>6}",
        "Hop", "Address", "Loss", "Sent", "Last", "Avg", "Best", "Worst"
    );
    let ms = |trip: Option<u32>| trip.map_or_else(|| "-".to_owned(), |trip| trip.to_string());
    for hop in &trace.hops {
        let _ = writeln!(
            text,
            "{:>3}  {:<39} {:>6} {:>4} {:>6} {:>6} {:>6} {:>6}",
            hop.number,
            hop.address.as_deref().unwrap_or("???"),
            hop.loss()
                .map_or_else(|| "-".to_owned(), |loss| format!("{loss:.0}%")),
            hop.sent,
            ms(hop.last),
            ms(hop.average()),
            ms(hop.best),
            ms(hop.worst),
        );
    }
    if let Some(error) = &trace.error {
        text.push_str(error);
        text.push('\n');
    }
    text
}

/// Traces the route to `host`, telling `progress` the trace each time it
/// learns more, the last time done. It takes a minute or so: run it off the
/// UI's thread. Not while a proxy or tunnel is on: `tracert` and `ping` go
/// around it.
pub fn run(host: &str, mut progress: impl FnMut(&Trace)) {
    let mut trace = Trace {
        host: host.to_owned(),
        ..Trace::default()
    };
    let traced = around_proxy(crate::discord::proxied())
        .and_then(|()| target(host, crate::discord::encrypted_dns()))
        .and_then(|target| trace_with(&mut trace, &target, &mut progress));
    if let Err(error) = traced {
        trace.error = Some(error);
    }
    trace.done = true;
    progress(&trace);
}

/// Why the route isn't traced, if so.
fn around_proxy(proxied: bool) -> Result<(), String> {
    if proxied {
        return Err(
            "This check goes straight to the network, not through your proxy or tunnel, so it wasn't run."
                .to_owned(),
        );
    }
    Ok(())
}

/// What `tracert` is given for `host`: with the encrypted DNS its address,
/// as `tracert` would ask the network's DNS for a name.
fn target(host: &str, encrypted_dns: bool) -> Result<String, String> {
    if !encrypted_dns {
        return Ok(host.to_owned());
    }
    crate::discord::addresses(host)
        .ok()
        .and_then(|found| found.first().map(|address| address.to_string()))
        .ok_or_else(|| format!("The encrypted DNS knows no address for {host}."))
}

/// One of Windows' own programs, such as `ping.exe`, to run quietly.
#[cfg(windows)]
fn command(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    /// No console window flashes up for it.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new(crate::system_program::system(program));
    command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

#[cfg(windows)]
fn trace_with(
    trace: &mut Trace,
    target: &str,
    progress: &mut impl FnMut(&Trace),
) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    let (hops, wait) = (HOPS.to_string(), WAIT_MS.to_string());
    let mut tracert = command("tracert.exe")
        .args(["-d", "-h", hops.as_str(), "-w", wait.as_str(), target])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Couldn't run tracert: {error}"))?;
    let output = tracert.stdout.take().ok_or("tracert gave no output")?;
    // Its words are in the console's code page; only its numbers are read.
    for line in BufReader::new(output).split(b'\n') {
        let Ok(line) = line else { break };
        let Some((number, probes, address)) = parse_hop(&String::from_utf8_lossy(&line)) else {
            continue;
        };
        let mut hop = Hop::new(number, address);
        hop.take(&probes);
        trace.hops.push(hop);
        progress(trace);
    }
    let _ = tracert.wait();
    if trace.hops.is_empty() {
        return Err(format!("tracert found no route to {}.", trace.host));
    }
    // Every router at once, each told as its pings come back.
    trace.pinging = true;
    progress(trace);
    let (told, answers) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        for (index, hop) in trace.hops.iter().enumerate() {
            let Some(address) = hop.address.clone() else {
                continue;
            };
            let told = told.clone();
            let wait = wait.as_str();
            scope.spawn(move || {
                let count = PINGS.to_string();
                let trips = command("ping.exe")
                    .args(["-n", count.as_str(), "-w", wait, address.as_str()])
                    .output()
                    .map(|output| parse_ping(&String::from_utf8_lossy(&output.stdout)))
                    .unwrap_or_default();
                let _ = told.send((index, trips));
            });
        }
        drop(told);
        for (index, trips) in answers {
            let hop = &mut trace.hops[index];
            let mut taken: Vec<Option<u32>> = trips.iter().copied().map(Some).collect();
            taken.resize(PINGS as usize, None);
            hop.take(&taken);
            hop.pinged = true;
            progress(trace);
        }
    });
    Ok(())
}

#[cfg(not(windows))]
fn trace_with(
    _trace: &mut Trace,
    _target: &str,
    _progress: &mut impl FnMut(&Trace),
) -> Result<(), String> {
    Err("Trace route is only available on Windows.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACERT_ENGLISH: &str = "
Tracing route to c-mxp06-1a2b.discord.media [66.22.243.10]
over a maximum of 30 hops:

  1    <1 ms    <1 ms    <1 ms  192.168.1.1
  2     7 ms     6 ms     *     10.0.0.1
  3     *        *        *     Request timed out.
  4    12 ms    11 ms    13 ms  66.22.243.10

Trace complete.
";

    const TRACERT_ITALIAN: &str = "
Traccia instradamento verso c-mxp06-1a2b.discord.media [66.22.243.10]
su un massimo di 30 punti di passaggio:

  1    <1 ms    <1 ms    <1 ms  192.168.1.1
  2     *        *        *     Richiesta scaduta.
  3    14 ms    12 ms    12 ms  2001:db8::1
  4    10.0.0.9  segnala: Rete di destinazione non raggiungibile.

Traccia completata.
";

    #[test]
    fn reads_tracerts_routers_in_english() {
        let hops: Vec<_> = TRACERT_ENGLISH.lines().filter_map(parse_hop).collect();
        assert_eq!(
            hops,
            [
                (
                    1,
                    vec![Some(0), Some(0), Some(0)],
                    Some("192.168.1.1".to_owned())
                ),
                (2, vec![Some(7), Some(6), None], Some("10.0.0.1".to_owned())),
                (3, vec![None, None, None], None),
                (
                    4,
                    vec![Some(12), Some(11), Some(13)],
                    Some("66.22.243.10".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn reads_tracerts_routers_in_italian() {
        let hops: Vec<_> = TRACERT_ITALIAN.lines().filter_map(parse_hop).collect();
        assert_eq!(hops.len(), 4, "{hops:?}");
        assert_eq!(hops[1], (2, vec![None, None, None], None));
        assert_eq!(
            hops[2],
            (
                3,
                vec![Some(14), Some(12), Some(12)],
                Some("2001:db8::1".to_owned())
            )
        );
        assert_eq!(hops[3], (4, vec![], Some("10.0.0.9".to_owned())));
    }

    #[test]
    fn reads_pings_replies_in_english_and_italian() {
        let english = "
Pinging 10.0.0.1 with 32 bytes of data:
Reply from 10.0.0.1: bytes=32 time=12ms TTL=57
Reply from 10.0.0.1: bytes=32 time<1ms TTL=57
Request timed out.
Reply from 10.0.0.1: bytes=32 time=130ms TTL=57

Ping statistics for 10.0.0.1:
    Packets: Sent = 4, Received = 3, Lost = 1 (25% loss),
Approximate round trip times in milli-seconds:
    Minimum = 0ms, Maximum = 130ms, Average = 47ms
";
        assert_eq!(parse_ping(english), [12, 0, 130]);
        let italian = "
Esecuzione di Ping 10.0.0.1 con 32 byte di dati:
Risposta da 10.0.0.1: byte=32 durata=9ms TTL=57
Risposta da 10.0.0.1: byte=32 durata<1ms TTL=57
Richiesta scaduta.
Risposta da 10.0.0.1: Host di destinazione non raggiungibile.

Statistiche Ping per 10.0.0.1:
    Pacchetti: Trasmessi = 4, Ricevuti = 3,
    Persi = 1 (25% persi),
Tempo approssimativo percorsi andata/ritorno in millisecondi:
    Minimo = 0ms, Massimo =  9ms, Medio =  4ms
";
        assert_eq!(parse_ping(italian), [9, 0]);
    }

    #[test]
    fn a_hop_adds_up_its_round_trips() {
        let mut hop = Hop::default();
        assert_eq!((hop.loss(), hop.average()), (None, None));
        hop.take(&[Some(10), None, Some(30), Some(20)]);
        assert_eq!(hop.loss(), Some(25.0));
        assert_eq!(hop.average(), Some(20));
        assert_eq!(
            (hop.last, hop.best, hop.worst),
            (Some(20), Some(10), Some(30))
        );
    }

    #[test]
    fn a_trace_keeps_to_the_proxy_and_the_encrypted_dns() {
        assert!(around_proxy(true).is_err());
        assert!(around_proxy(false).is_ok());
        // The system's program looks a name up only without an encrypted DNS.
        assert_eq!(target("voice.example", false).unwrap(), "voice.example");
        assert_eq!(target("127.0.0.1", true).unwrap(), "127.0.0.1");
    }

    #[test]
    fn the_host_is_the_endpoint_without_its_port() {
        assert_eq!(
            host("c-mxp06-1a2b.discord.media:443"),
            "c-mxp06-1a2b.discord.media"
        );
        assert_eq!(
            host("c-mxp06-1a2b.discord.media"),
            "c-mxp06-1a2b.discord.media"
        );
        assert_eq!(host("66.22.243.10:50001"), "66.22.243.10");
        assert_eq!(host("[2001:db8::1]:443"), "2001:db8::1");
        assert_eq!(host("2001:db8::1"), "2001:db8::1");
    }

    #[test]
    fn the_report_lists_each_router() {
        let mut hop = Hop {
            number: 1,
            address: Some("192.168.1.1".into()),
            ..Hop::default()
        };
        hop.take(&[Some(1), Some(3)]);
        let trace = Trace {
            host: "example".into(),
            hops: vec![
                hop,
                Hop {
                    number: 2,
                    ..Hop::default()
                },
            ],
            done: true,
            ..Trace::default()
        };
        let report = report(&trace);
        assert!(report.starts_with("Trace route to example\n"), "{report}");
        assert!(report.contains("192.168.1.1"), "{report}");
        assert!(report.contains("0%"), "{report}");
        assert!(report.contains("???"), "{report}");
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_it_says_it_isnt_available() {
        let mut said = Vec::new();
        run("example", |trace| said.push(trace.clone()));
        let last = said.last().expect("told once");
        assert!(last.done);
        assert!(
            last.error
                .as_deref()
                .is_some_and(|error| error.contains("only available on Windows"))
        );
    }
}
