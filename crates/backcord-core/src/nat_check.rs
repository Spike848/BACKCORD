//! Network Diagnostic: what kind of NAT this PC is behind, for direct
//! connections such as a stream between two people on different networks.
//! One UDP socket asks two STUN servers (RFC 8489) what address they see
//! it at. No answer means UDP is blocked; the same address from both means
//! the router gives a socket one address whoever it talks to, which direct
//! connections need; two different ones mean a symmetric NAT, where they
//! mostly fail. The signalling side is the time a TCP connection to
//! Discord's gateway takes. Nothing of the account is sent anywhere.

use std::{
    fmt::Write,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, UdpSocket},
    time::{Duration, Instant},
};

/// The STUN servers asked, the first two that answer counting, and where
/// the signalling is tried.
pub const STUN_SERVERS: [&str; 3] = [
    "stun.l.google.com:19302",
    "stun.cloudflare.com:3478",
    "stun1.l.google.com:19302",
];
pub const SIGNALLING: &str = "gateway.discord.gg:443";
/// How long an answer is waited for, and how many times a server is asked.
const WAIT: Duration = Duration::from_millis(1200);
const TRIES: u32 = 2;

const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const COOKIE: u32 = 0x2112_A442;
const MAPPED_ADDRESS: u16 = 0x0001;
const XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// A STUN binding request with this transaction id.
pub fn request(id: [u8; 12]) -> [u8; 20] {
    let mut packet = [0; 20];
    packet[..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    packet[4..8].copy_from_slice(&COOKIE.to_be_bytes());
    packet[8..].copy_from_slice(&id);
    packet
}

/// The address a STUN server saw, from its answer to the request with
/// this transaction id; none for anything else.
pub fn mapped(answer: &[u8], id: [u8; 12]) -> Option<SocketAddr> {
    let header = answer.get(..20)?;
    if u16::from_be_bytes([header[0], header[1]]) != BINDING_SUCCESS
        || header[4..8] != COOKIE.to_be_bytes()
        || header[8..20] != id
    {
        return None;
    }
    let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
    let mut rest = answer.get(20..20 + length)?;
    let mut plain = None;
    while let Some(head) = rest.get(..4) {
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let size = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let value = rest.get(4..4 + size)?;
        match kind {
            XOR_MAPPED_ADDRESS => return address(value, Some(&header[4..20])),
            MAPPED_ADDRESS => plain = address(value, None),
            _ => {}
        }
        // Attributes are padded to four bytes.
        rest = rest.get(4 + size.div_ceil(4) * 4..).unwrap_or_default();
    }
    plain
}

/// An address attribute's address; xor is the cookie and transaction id
/// an XOR-MAPPED-ADDRESS is masked with.
fn address(value: &[u8], xor: Option<&[u8]>) -> Option<SocketAddr> {
    let mask = |at: usize| xor.map_or(0, |xor| xor[at]);
    let port = u16::from_be_bytes([value.get(2)? ^ mask(0), value.get(3)? ^ mask(1)]);
    let ip = match (value.get(1)?, value.get(4..)?) {
        (1, bytes) if bytes.len() >= 4 => {
            let mut ip = [0; 4];
            for (at, byte) in ip.iter_mut().enumerate() {
                *byte = bytes[at] ^ mask(at);
            }
            IpAddr::V4(Ipv4Addr::from(ip))
        }
        (2, bytes) if bytes.len() >= 16 => {
            let mut ip = [0; 16];
            for (at, byte) in ip.iter_mut().enumerate() {
                *byte = bytes[at] ^ mask(at);
            }
            IpAddr::V6(Ipv6Addr::from(ip))
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// What a STUN server said: the address it saw, and how long it took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub server: String,
    pub address: Option<SocketAddr>,
    pub ms: Option<u32>,
}

/// What the answers add up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No server answered.
    UdpBlocked,
    /// The address seen is this PC's own.
    Open,
    /// Every server saw the same address.
    Direct,
    /// Servers saw different addresses.
    Symmetric,
    /// Only one server answered.
    Unsure,
}

impl Verdict {
    /// The kind of NAT, and what it means for a direct connection.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Verdict::UdpBlocked => (
                "UDP blocked",
                "No STUN server answered: a firewall or the network blocks UDP, so direct connections can't be made and calls may fall back to slower routes.",
            ),
            Verdict::Open => (
                "No NAT (public address)",
                "This PC has a public address: direct connections work unless a firewall stops them.",
            ),
            Verdict::Direct => (
                "Cone NAT (one address for every destination)",
                "The router keeps one address and port whoever this PC talks to: direct connections should work.",
            ),
            Verdict::Symmetric => (
                "Symmetric NAT (an address per destination)",
                "The router gives a new port for each destination: direct connections mostly fail unless the other side has an open or cone NAT, and a relay is needed otherwise.",
            ),
            Verdict::Unsure => (
                "UDP works, NAT kind unknown",
                "Only one STUN server answered, so the kind of NAT couldn't be told. Run it again.",
            ),
        }
    }
}

/// The check's findings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The socket's own address, as the system routes to the first server.
    pub local: Option<SocketAddr>,
    pub seen: Vec<Seen>,
    pub verdict: Verdict,
    /// The router kept the socket's own port.
    pub port_kept: bool,
    /// How long a TCP connection to the signalling took, or why it failed.
    pub signalling: Result<u32, String>,
}

/// What seen and the socket's own address add up to.
pub fn verdict(local: Option<SocketAddr>, seen: &[Seen]) -> Verdict {
    let mut addresses = seen.iter().filter_map(|seen| seen.address);
    let Some(first) = addresses.next() else {
        return Verdict::UdpBlocked;
    };
    let Some(second) = addresses.next() else {
        return if local.is_some_and(|local| local == first) {
            Verdict::Open
        } else {
            Verdict::Unsure
        };
    };
    if first != second {
        Verdict::Symmetric
    } else if local.is_some_and(|local| local.ip() == first.ip()) {
        Verdict::Open
    } else {
        Verdict::Direct
    }
}

/// Asks server from socket what address it sees.
fn ask(socket: &UdpSocket, server: SocketAddr, wait: Duration) -> Option<(SocketAddr, u32)> {
    let mut id = [0; 12];
    getrandom(&mut id);
    let mut answer = [0; 512];
    for _ in 0..TRIES {
        let asked = Instant::now();
        socket.send_to(&request(id), server).ok()?;
        while let Some(left) = wait
            .checked_sub(asked.elapsed())
            .filter(|left| !left.is_zero())
        {
            socket.set_read_timeout(Some(left)).ok()?;
            match socket.recv_from(&mut answer) {
                Ok((size, from)) if from == server => {
                    if let Some(address) = mapped(&answer[..size], id) {
                        return Some((address, asked.elapsed().as_millis() as u32));
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    None
}

/// Twelve bytes no one else would guess, for a transaction id.
fn getrandom(id: &mut [u8; 12]) {
    use std::hash::{BuildHasher, Hasher};
    for chunk in id.chunks_mut(8) {
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
            .to_ne_bytes();
        chunk.copy_from_slice(&random[..chunk.len()]);
    }
}

/// The check over these STUN servers and this signalling host, each a
/// name and port: it blocks while it waits, a few seconds at most.
pub fn check(servers: &[&str], signalling: &str, wait: Duration) -> Report {
    let resolve = |host: &str| -> Option<SocketAddr> {
        let (name, port) = host.rsplit_once(':')?;
        let port = port.parse().ok()?;
        // Over Security's encrypted DNS, when set.
        let mut found = crate::discord::addresses(name).ok()?.into_iter();
        found
            .find(IpAddr::is_ipv4)
            .map(|ip| SocketAddr::new(ip, port))
    };
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok();
    let mut local = None;
    let mut seen: Vec<Seen> = Vec::new();
    for server in servers {
        // Two answers tell the kind of NAT; the rest are spares.
        if seen.iter().filter(|seen| seen.address.is_some()).count() >= 2 {
            break;
        }
        let answer = socket
            .as_ref()
            .zip(resolve(server))
            .and_then(|(socket, at)| {
                if local.is_none() {
                    local = own_address(socket, at);
                }
                ask(socket, at, wait)
            });
        seen.push(Seen {
            server: (*server).to_owned(),
            address: answer.map(|(address, _)| address),
            ms: answer.map(|(_, ms)| ms),
        });
    }
    let verdict = verdict(local, &seen);
    let port_kept = local.is_some_and(|local| {
        seen.iter()
            .filter_map(|seen| seen.address)
            .all(|address| address.port() == local.port())
    }) && verdict != Verdict::UdpBlocked;
    let signalling = match resolve(signalling) {
        None => Err("its name couldn't be resolved".to_owned()),
        Some(at) => {
            let asked = Instant::now();
            TcpStream::connect_timeout(&at, wait * 3)
                .map(|_| asked.elapsed().as_millis() as u32)
                .map_err(|error| error.to_string())
        }
    };
    Report {
        local,
        seen,
        verdict,
        port_kept,
        signalling,
    }
}

/// socket's own address on the way to at: its port, and the address
/// the system would send from, found without sending anything.
fn own_address(socket: &UdpSocket, at: SocketAddr) -> Option<SocketAddr> {
    let port = socket.local_addr().ok()?.port();
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    route.connect(at).ok()?;
    Some(SocketAddr::new(route.local_addr().ok()?.ip(), port))
}

/// The check over [`STUN_SERVERS`] and [`SIGNALLING`], off the async threads.
/// Not while a proxy or tunnel is on: it reaches Discord and the servers
/// straight.
pub async fn run() -> Result<Report, String> {
    if crate::discord::proxied() {
        return Err(
            "This check goes straight to the network, not through your proxy or tunnel, so it wasn't run."
                .to_owned(),
        );
    }
    tokio::task::spawn_blocking(|| check(&STUN_SERVERS, SIGNALLING, WAIT))
        .await
        .map_err(|_| "The check stopped before it ended.".to_owned())
}

impl Report {
    /// The findings as text, to paste in a bug report. With hide, the
    /// addresses' last parts are left out.
    pub fn text(&self, hide: bool) -> String {
        let shown = |address: SocketAddr| -> String {
            match (hide, address.ip()) {
                (true, IpAddr::V4(ip)) => {
                    let [a, b, ..] = ip.octets();
                    format!("{a}.{b}.x.x:{}", address.port())
                }
                (true, IpAddr::V6(_)) => format!("[hidden]:{}", address.port()),
                (false, _) => address.to_string(),
            }
        };
        let (kind, meaning) = self.verdict.words();
        let mut text = String::from("BACKCORD network diagnostic\n");
        let _ = writeln!(text, "NAT: {kind}");
        let _ = writeln!(text, "{meaning}");
        let _ = writeln!(
            text,
            "Local address: {}",
            self.local.map_or_else(|| "unknown".to_owned(), shown)
        );
        for seen in &self.seen {
            let _ = match (seen.address, seen.ms) {
                (Some(address), Some(ms)) => writeln!(
                    text,
                    "STUN {}: seen as {} in {ms} ms",
                    seen.server,
                    shown(address)
                ),
                _ => writeln!(text, "STUN {}: no answer", seen.server),
            };
        }
        if self.verdict != Verdict::UdpBlocked {
            let _ = writeln!(
                text,
                "Port kept by the router: {}",
                if self.port_kept { "yes" } else { "no" }
            );
        }
        let _ = match &self.signalling {
            Ok(ms) => writeln!(text, "Signalling ({SIGNALLING}, TCP): reached in {ms} ms"),
            Err(error) => writeln!(text, "Signalling ({SIGNALLING}, TCP): failed, {error}"),
        };
        text.trim_end().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

    /// A binding success saying address, XORed as RFC 8489 has it.
    fn success(id: [u8; 12], address: SocketAddr) -> Vec<u8> {
        let IpAddr::V4(ip) = address.ip() else {
            panic!("IPv4 only");
        };
        let mut packet = Vec::new();
        packet.extend(BINDING_SUCCESS.to_be_bytes());
        packet.extend(12u16.to_be_bytes());
        packet.extend(COOKIE.to_be_bytes());
        packet.extend(id);
        packet.extend(XOR_MAPPED_ADDRESS.to_be_bytes());
        packet.extend(8u16.to_be_bytes());
        packet.extend([0, 1]);
        packet.extend((address.port() ^ (COOKIE >> 16) as u16).to_be_bytes());
        packet.extend((u32::from(ip) ^ COOKIE).to_be_bytes());
        packet
    }

    /// A STUN server on this PC that answers one request, saying the
    /// asker's address with lie added to its port.
    fn server(lie: u16) -> (String, std::thread::JoinHandle<()>) {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let at = socket.local_addr().expect("an address").to_string();
        let thread = std::thread::spawn(move || {
            let mut asked = [0; 64];
            let Ok((size, from)) = socket.recv_from(&mut asked) else {
                return;
            };
            assert_eq!(size, 20);
            let id: [u8; 12] = asked[8..20].try_into().expect("an id");
            let said = SocketAddr::new(from.ip(), from.port().wrapping_add(lie));
            socket.send_to(&success(id, said), from).expect("sent");
        });
        (at, thread)
    }

    #[test]
    fn a_request_is_asked_and_its_answer_read() {
        let asked = request(ID);
        assert_eq!(asked[..8], [0, 1, 0, 0, 0x21, 0x12, 0xA4, 0x42]);
        assert_eq!(asked[8..], ID);
        let address: SocketAddr = "203.0.113.7:40123".parse().expect("an address");
        let answer = success(ID, address);
        assert_eq!(mapped(&answer, ID), Some(address));
        assert_eq!(mapped(&answer, [0; 12]), None, "another request's");
        assert_eq!(mapped(&answer[..24], ID), None, "cut short");
        // An older server's plain MAPPED-ADDRESS, after an attribute
        // that isn't known and is padded.
        let mut plain = Vec::new();
        plain.extend(BINDING_SUCCESS.to_be_bytes());
        plain.extend(20u16.to_be_bytes());
        plain.extend(COOKIE.to_be_bytes());
        plain.extend(ID);
        plain.extend([0x80, 0x22, 0, 2, b'h', b'i', 0, 0]);
        plain.extend([0, 1, 0, 8, 0, 1, 0x9C, 0xBB, 203, 0, 113, 7]);
        assert_eq!(mapped(&plain, ID), Some(address));
    }

    #[test]
    fn the_answers_tell_the_kind_of_nat() {
        let at = |address: &str| Seen {
            server: "s".into(),
            address: address.parse().ok(),
            ms: Some(1),
        };
        let local: Option<SocketAddr> = "192.168.1.5:5000".parse().ok();
        assert_eq!(verdict(local, &[at(""), at("")]), Verdict::UdpBlocked);
        assert_eq!(
            verdict(local, &[at("203.0.113.7:6000"), at("203.0.113.7:6000")]),
            Verdict::Direct
        );
        assert_eq!(
            verdict(local, &[at("203.0.113.7:6000"), at("203.0.113.7:6001")]),
            Verdict::Symmetric
        );
        assert_eq!(
            verdict(local, &[at("192.168.1.5:5000"), at("192.168.1.5:5000")]),
            Verdict::Open
        );
        assert_eq!(
            verdict(local, &[at("203.0.113.7:6000"), at("")]),
            Verdict::Unsure
        );
    }

    /// The real servers, over the network: run it alone, with
    /// `cargo test -p backcord-core nat_check -- --ignored --nocapture`.
    #[test]
    #[ignore = "asks public STUN servers"]
    fn the_real_servers_answer() {
        let report = check(&STUN_SERVERS, SIGNALLING, WAIT);
        println!("{}", report.text(true));
        assert_ne!(report.verdict, Verdict::UdpBlocked);
        assert!(report.signalling.is_ok());
    }

    #[test]
    fn the_check_asks_the_servers_and_writes_its_report() {
        // Two servers that see this PC as it is: no NAT between them.
        let (first, one) = server(0);
        let (second, two) = server(0);
        let report = check(
            &[&first, &second, "127.0.0.1:9"],
            &first,
            Duration::from_millis(800),
        );
        one.join().expect("the first server");
        two.join().expect("the second server");
        assert_eq!(report.verdict, Verdict::Open);
        assert_eq!(report.seen.len(), 2, "the spare isn't asked");
        assert!(report.port_kept);
        // The signalling host there is a UDP socket: TCP is refused.
        assert!(report.signalling.is_err());
        let text = report.text(true);
        assert!(text.contains("NAT: No NAT (public address)"), "{text}");
        assert!(text.contains("seen as 127.0.x.x:"), "{text}");
        assert!(!text.contains("seen as 127.0.0.1"), "{text}");
        assert!(report.text(false).contains("127.0.0.1"));

        // A server that sees another port: a symmetric NAT.
        let (first, one) = server(0);
        let (second, two) = server(1);
        let report = check(&[&first, &second], &first, Duration::from_millis(800));
        one.join().expect("the first server");
        two.join().expect("the second server");
        assert_eq!(report.verdict, Verdict::Symmetric);
        assert!(!report.port_kept);

        // No one answers: UDP is blocked.
        let silent = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        let at = silent.local_addr().expect("an address").to_string();
        let report = check(&[&at], &at, Duration::from_millis(60));
        assert_eq!(report.verdict, Verdict::UdpBlocked);
        assert!(report.text(false).contains("no answer"));
    }
}
