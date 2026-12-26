//! Voice Relay (the "call_tools" plug-ins): a call's UDP sound and video sent
//! through a SOCKS5 proxy's UDP relay (RFC 1928's UDP ASSOCIATE) where a
//! network blocks Discord's voice servers. The relay's own SOCKS5 server,
//! or the proxy Security sets (VLESS Tunnel's Xray among them, whose SOCKS5
//! door relays UDP), carries the datagrams; the call's code sends and
//! receives on a socket as it always does, connected to a small pump on
//! this PC that wraps each datagram in SOCKS5's header and unwraps the
//! answers. Address discovery goes through the relay too, so Discord sends
//! to the relay's public address. When the relay can't be set up, or the
//! voice server doesn't answer through it, the call connects directly
//! unless "relay only" was asked.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Mutex, RwLock},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
    task::JoinHandle,
    time::timeout,
};

/// Whether calls go through the relay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Straight to Discord's voice servers, as Discord's clients go.
    #[default]
    Off,
    /// Through the relay, straight when it fails.
    Fallback,
    /// Through the relay only: a call that can't go through it fails.
    Only,
}

/// The mode, and the SOCKS5 server for voice (none: the proxy's).
static SETTING: RwLock<(Mode, Option<String>)> = RwLock::new((Mode::Off, None));
/// What the last call's connection did, for Settings to show.
#[cfg(not(test))]
static LAST: Mutex<Last> = Mutex::new(Last::NONE);
#[cfg(test)]
thread_local! {
    /// Each test's own: they run side by side, and one's call wrote over
    /// what another had just read.
    static LAST: Mutex<Last> = const { Mutex::new(Last::NONE) };
}

/// What the calls' connections did with the relay.
struct Last {
    /// The last one's, in a sentence.
    said: Option<String>,
    /// One went straight as the relay failed, since [`set`].
    straight: bool,
}

impl Last {
    const NONE: Self = Self {
        said: None,
        straight: false,
    };
}

/// How long the relay has to be set up and answer address discovery
/// before a call with a fallback goes straight.
const RELAY_TIME: Duration = Duration::from_secs(6);
/// How long address discovery waits for each answer through the relay.
const RELAY_DISCOVERY_WAIT: Duration = Duration::from_millis(800);

/// Sets how calls from now on connect: `server` is a SOCKS5 address
/// (`socks5://name:password@host:port` or `host:port`); empty or none
/// takes Security's proxy when it's a SOCKS5 one.
pub fn set(mode: Mode, server: Option<String>) {
    let server = server
        .map(|server| server.trim().to_owned())
        .filter(|server| !server.is_empty());
    *SETTING
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = (mode, server);
    with_last(|last| last.straight = false);
}

/// How calls connect, as [`set`] last had it.
pub fn current() -> (Mode, Option<String>) {
    SETTING
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// What [`set`] last set, as words a stream's worker is started with.
pub(crate) fn setting() -> (&'static str, Option<String>) {
    let (mode, server) = current();
    let mode = match mode {
        Mode::Off => "off",
        Mode::Fallback => "fallback",
        Mode::Only => "only",
    };
    (mode, server)
}

/// Sets what [`setting`] gave.
pub(crate) fn set_from(mode: &str, server: Option<String>) {
    let mode = match mode {
        "fallback" => Mode::Fallback,
        "only" => Mode::Only,
        _ => Mode::Off,
    };
    set(mode, server);
}

/// What the last call's connection did with the relay, in a sentence.
pub fn last() -> Option<String> {
    with_last(|last| last.said.clone())
}

/// Whether a call's sound and video, or a stream's, go straight to
/// Discord's voice servers: with the relay off, with no server to go
/// through, or once it failed and one went straight.
pub fn direct() -> bool {
    let (mode, server) = current();
    goes_straight(mode, server_for(server).is_some(), went_straight())
}

fn goes_straight(mode: Mode, server: bool, failed: bool) -> bool {
    match mode {
        Mode::Off => true,
        Mode::Fallback => !server || failed,
        Mode::Only => false,
    }
}

/// Whether one went straight as the relay failed, since [`set`].
pub fn went_straight() -> bool {
    with_last(|last| last.straight)
}

/// A stream's worker, a process of its own, went straight; whether that's
/// news here.
pub fn stream_went_straight() -> bool {
    with_last(|last| !std::mem::replace(&mut last.straight, true))
}

#[cfg(not(test))]
fn with_last<T>(read: impl FnOnce(&mut Last) -> T) -> T {
    read(&mut LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

#[cfg(test)]
fn with_last<T>(read: impl FnOnce(&mut Last) -> T) -> T {
    LAST.with(|last| read(&mut last.lock().unwrap_or_else(|poisoned| poisoned.into_inner())))
}

fn note(what: String) {
    tracing::info!(what, "Voice Relay");
    with_last(|last| last.said = Some(what));
}

/// The SOCKS5 server to relay through: the relay's own, or the proxy when
/// it's a SOCKS5 one.
fn server_for(own: Option<String>) -> Option<String> {
    own.or_else(|| {
        crate::net::proxy().filter(|proxy| {
            let proxy = proxy.trim().to_ascii_lowercase();
            proxy.starts_with("socks5://") || proxy.starts_with("socks5h://")
        })
    })
}

/// The mode and the SOCKS5 server calls go through, if they go through one;
/// an error when "relay only" has no server to go through.
fn wanted() -> Result<Option<(Mode, String)>> {
    let (mode, server) = current();
    if mode == Mode::Off {
        return Ok(None);
    }
    match server_for(server) {
        Some(server) => Ok(Some((mode, server))),
        None if mode == Mode::Only => {
            note(
                "Voice Relay has no SOCKS5 server and relays only: the call didn't connect.".into(),
            );
            bail!("Voice Relay: no SOCKS5 server to relay through")
        }
        None => {
            note("Voice Relay has no SOCKS5 server: the call went straight.".into());
            Ok(None)
        }
    }
}

/// A SOCKS5 server's host, port, and name and password if any.
pub type Server = (String, u16, Option<(String, String)>);

/// The SOCKS5 server an address names.
pub fn parse_server(server: &str) -> Result<Server> {
    let server = server.trim();
    let written = if server.contains("://") {
        server.to_owned()
    } else {
        format!("socks5://{server}")
    };
    let url = url::Url::parse(&written).map_err(|error| anyhow!("not an address: {error}"))?;
    if !matches!(url.scheme(), "socks5" | "socks5h") {
        bail!("only a SOCKS5 server relays UDP");
    }
    let host = url
        .host_str()
        .filter(|host| !host.is_empty())
        .context("the address has no host")?
        .trim_matches(['[', ']'])
        .to_owned();
    let port = url.port().unwrap_or(1080);
    let user = (!url.username().is_empty()).then(|| {
        (
            crate::net::percent_decode(url.username()),
            crate::net::percent_decode(url.password().unwrap_or_default()),
        )
    });
    Ok((host, port, user))
}

/// The pump of a relayed call, which stops when the call's connection ends.
pub(crate) struct Relay {
    pump: JoinHandle<()>,
}

impl Relay {
    /// Whether the pump has stopped: the call's socket then reaches nobody,
    /// so the call must connect again, with a new socket.
    pub(crate) fn ended(&self) -> bool {
        self.pump.is_finished()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.pump.abort();
    }
}

/// A call's UDP socket, connected to the voice server at `ip` and `port`,
/// through the relay when one is set and works, and the address
/// discovery's answer through it.
pub(crate) async fn connect(
    ip: IpAddr,
    port: u16,
    ssrc: u32,
) -> Result<(UdpSocket, Option<Relay>, (IpAddr, u16))> {
    connect_with(wanted()?, ip, port, ssrc).await
}

/// [`connect`] with the relay given.
async fn connect_with(
    wanted: Option<(Mode, String)>,
    ip: IpAddr,
    port: u16,
    ssrc: u32,
) -> Result<(UdpSocket, Option<Relay>, (IpAddr, u16))> {
    // UDP asks no client that would refuse: never with the network closed.
    crate::net::open_network()?;
    if let Some((mode, server)) = wanted {
        let voice = SocketAddr::new(ip, port);
        let relayed = async {
            let (udp, relay, through) = open(&server, voice).await?;
            let found =
                crate::voice_connection::discover_waiting(&udp, ssrc, RELAY_DISCOVERY_WAIT).await?;
            anyhow::Ok((udp, relay, through, found))
        };
        match timeout(RELAY_TIME, relayed).await {
            Ok(Ok((udp, relay, through, found))) => {
                note(format!(
                    "The last call went through the relay at {through}."
                ));
                return Ok((udp, Some(relay), found));
            }
            Ok(Err(error)) if mode == Mode::Only => {
                note(format!(
                    "The relay failed and the call didn't connect: {error:#}"
                ));
                return Err(error.context("Voice Relay"));
            }
            Err(_) if mode == Mode::Only => {
                note("The relay didn't answer in time and the call didn't connect.".into());
                bail!("Voice Relay: the relay didn't answer in time");
            }
            Ok(Err(error)) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Voice Relay failed; going straight"
                );
                note(format!(
                    "The relay failed ({error:#}); the last call went straight."
                ));
            }
            Err(_) => {
                note("The relay didn't answer in time; the last call went straight.".into());
            }
        }
        with_last(|last| last.straight = true);
    }
    let udp = UdpSocket::bind(if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await?;
    udp.connect((ip, port)).await?;
    let found = crate::voice_connection::discover(&udp, ssrc).await?;
    Ok((udp, None, found))
}

/// Asks the SOCKS5 `server` for a UDP relay and starts the pump to
/// `voice`: the socket the call uses, the pump, and the relay's address.
async fn open(server: &str, voice: SocketAddr) -> Result<(UdpSocket, Relay, SocketAddr)> {
    let (host, port, user) = parse_server(server)?;
    let mut control = crate::net::connect_any(&host, port)
        .await
        .with_context(|| format!("couldn't reach the SOCKS5 server {host}:{port}"))?;
    crate::net::socks5_sign_in(&mut control, user.as_ref()).await?;
    // UDP ASSOCIATE, from any address and port: the relay takes the first
    // datagram's.
    control.write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    let bound = associated(&mut control).await?;
    // A relay answering "any address" listens where the server is.
    let relay = if bound.ip().is_unspecified() {
        SocketAddr::new(control.peer_addr()?.ip(), bound.port())
    } else {
        bound
    };
    let outer = UdpSocket::bind(if relay.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .await?;
    outer.connect(relay).await?;
    let shim = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    udp.connect(shim.local_addr()?).await?;
    shim.connect(udp.local_addr()?).await?;
    let pump = tokio::spawn(pump(control, shim, outer, voice));
    Ok((udp, Relay { pump }, relay))
}

/// The server's answer to UDP ASSOCIATE: where its relay listens.
async fn associated(control: &mut TcpStream) -> Result<SocketAddr> {
    let mut head = [0u8; 4];
    control.read_exact(&mut head).await?;
    if head[0] != 5 {
        bail!("the SOCKS5 server answered strangely");
    }
    if head[1] != 0 {
        bail!(
            "the SOCKS5 server refused to relay UDP (code {}{})",
            head[1],
            if head[1] == 7 {
                ": it doesn't relay UDP"
            } else {
                ""
            }
        );
    }
    let ip = match head[3] {
        1 => {
            let mut octets = [0u8; 4];
            control.read_exact(&mut octets).await?;
            IpAddr::V4(Ipv4Addr::from(octets))
        }
        4 => {
            let mut octets = [0u8; 16];
            control.read_exact(&mut octets).await?;
            IpAddr::V6(Ipv6Addr::from(octets))
        }
        _ => bail!("the SOCKS5 server named its relay in a way BACKCORD doesn't read"),
    };
    let mut port = [0u8; 2];
    control.read_exact(&mut port).await?;
    Ok(SocketAddr::new(ip, u16::from_be_bytes(port)))
}

/// SOCKS5's header before a datagram for `to`.
pub(crate) fn header(to: SocketAddr) -> Vec<u8> {
    let mut header = vec![0, 0, 0];
    match to.ip() {
        IpAddr::V4(ip) => {
            header.push(1);
            header.extend(ip.octets());
        }
        IpAddr::V6(ip) => {
            header.push(4);
            header.extend(ip.octets());
        }
    }
    header.extend(to.port().to_be_bytes());
    header
}

/// The datagram inside a relayed one, without its header; none for a
/// fragment or a header BACKCORD doesn't read.
pub(crate) fn unwrapped(packet: &[u8]) -> Option<&[u8]> {
    let (&[_, _, fragment, kind], rest) = packet.split_first_chunk::<4>()?;
    if fragment != 0 {
        return None;
    }
    let address = match kind {
        1 => 4,
        4 => 16,
        3 => usize::from(*rest.first()?) + 1,
        _ => return None,
    };
    rest.get(address + 2..)
}

/// Carries datagrams between the call's socket (on `shim`) and the relay
/// (`outer`) until the SOCKS5 server closes the control connection, which
/// ends its relay, or the call drops the pump.
async fn pump(mut control: TcpStream, shim: UdpSocket, outer: UdpSocket, voice: SocketAddr) {
    let header = header(voice);
    let mut wrapped = Vec::with_capacity(header.len() + 2048);
    wrapped.extend_from_slice(&header);
    let mut going = vec![0u8; 2048];
    let mut coming = vec![0u8; 2048 + 32];
    let mut control_byte = [0u8; 1];
    loop {
        tokio::select! {
            sent = shim.recv(&mut going) => match sent {
                Ok(length) => {
                    wrapped.truncate(header.len());
                    wrapped.extend_from_slice(&going[..length]);
                    if let Err(error) = outer.send(&wrapped).await
                        && !crate::voice_connection::passing(&error)
                    {
                        tracing::warn!(%error, "Voice Relay: sending to the relay failed");
                        break;
                    }
                }
                Err(error) if crate::voice_connection::passing(&error) => {}
                Err(error) => {
                    tracing::warn!(%error, "Voice Relay: the call's socket failed");
                    break;
                }
            },
            came = outer.recv(&mut coming) => match came {
                Ok(length) => {
                    if let Some(datagram) = unwrapped(&coming[..length])
                        && let Err(error) = shim.send(datagram).await
                        && !crate::voice_connection::passing(&error)
                    {
                        break;
                    }
                }
                Err(error) if crate::voice_connection::passing(&error) => {}
                Err(error) => {
                    tracing::warn!(%error, "Voice Relay: the relay's socket failed");
                    break;
                }
            },
            closed = control.read(&mut control_byte) => {
                if matches!(closed, Ok(0) | Err(_)) {
                    tracing::warn!("Voice Relay: the SOCKS5 server ended the relay");
                    note("The SOCKS5 server ended the relay during the call.".into());
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn relay_only_without_a_server_refuses_the_call() {
        if crate::net::proxy().is_some() {
            return;
        }
        set(Mode::Only, Some("  ".into()));
        assert!(wanted().is_err());
        set(Mode::Fallback, None);
        assert!(wanted().unwrap().is_none());
        set(Mode::Off, None);
        assert!(wanted().unwrap().is_none());
    }

    #[test]
    fn only_a_relay_that_works_keeps_calls_from_going_straight() {
        for (mode, server, failed, straight) in [
            (Mode::Off, true, false, true),
            (Mode::Fallback, true, false, false),
            (Mode::Fallback, false, false, true),
            (Mode::Fallback, true, true, true),
            (Mode::Only, true, false, false),
            // It connects nowhere, never straight.
            (Mode::Only, false, true, false),
        ] {
            assert_eq!(
                goes_straight(mode, server, failed),
                straight,
                "{mode:?}, server {server}, failed {failed}"
            );
        }
        assert!(stream_went_straight(), "news");
        assert!(went_straight());
        assert!(!stream_went_straight(), "known");
    }

    #[test]
    fn reads_socks5_servers() {
        assert_eq!(
            parse_server("127.0.0.1:10808").unwrap(),
            ("127.0.0.1".into(), 10808, None)
        );
        assert_eq!(
            parse_server("socks5://me:p%40ss@relay.example:1081").unwrap(),
            (
                "relay.example".into(),
                1081,
                Some(("me".into(), "p@ss".into()))
            )
        );
        assert_eq!(parse_server("socks5://[::1]").unwrap().1, 1080);
        assert!(parse_server("http://proxy.example:8080").is_err());
        assert!(parse_server("").is_err());
    }

    #[test]
    fn wraps_and_unwraps_datagrams() {
        let to: SocketAddr = "203.0.113.5:50000".parse().unwrap();
        let mut packet = header(to);
        assert_eq!(packet, [0, 0, 0, 1, 203, 0, 113, 5, 0xc3, 0x50]);
        packet.extend_from_slice(b"voice");
        assert_eq!(unwrapped(&packet), Some(&b"voice"[..]));
        let six = header("[2001:db8::1]:9".parse().unwrap());
        assert_eq!(six.len(), 4 + 16 + 2);
        assert_eq!(unwrapped(&six), Some(&b""[..]));
        // A fragment, a name and a short packet.
        let mut fragment = packet.clone();
        fragment[2] = 1;
        assert_eq!(unwrapped(&fragment), None);
        let named = [0, 0, 0, 3, 3, b'a', b'b', b'c', 0, 80, b'x'];
        assert_eq!(unwrapped(&named), Some(&b"x"[..]));
        assert_eq!(unwrapped(&[0, 0, 0]), None);
        assert_eq!(unwrapped(&[0, 0, 0, 1, 1]), None);
    }

    /// A SOCKS5 server on this machine relaying UDP, as Xray's SOCKS5
    /// door does, or refusing to (`refuse`); its address.
    async fn socks_server(refuse: bool) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut control, _) = listener.accept().await.unwrap();
            let mut hello = [0u8; 3];
            control.read_exact(&mut hello).await.unwrap();
            control.write_all(&[5, 0]).await.unwrap();
            let mut ask = [0u8; 10];
            control.read_exact(&mut ask).await.unwrap();
            assert_eq!(ask[1], 3, "UDP ASSOCIATE");
            if refuse {
                control
                    .write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
                return;
            }
            let relay = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let port = relay.local_addr().unwrap().port().to_be_bytes();
            // "Any address": the client takes the server's.
            control
                .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, port[0], port[1]])
                .await
                .unwrap();
            let mut packet = [0u8; 2048];
            let mut client = None;
            loop {
                let (length, from) = relay.recv_from(&mut packet).await.unwrap();
                // The first datagram is the client's.
                let client = *client.get_or_insert(from);
                if from == client {
                    assert_eq!(packet[..4], [0, 0, 0, 1], "a datagram for an IPv4 address");
                    let to = SocketAddr::new(
                        IpAddr::V4(Ipv4Addr::new(packet[4], packet[5], packet[6], packet[7])),
                        u16::from_be_bytes([packet[8], packet[9]]),
                    );
                    let _ = relay.send_to(&packet[10..length], to).await;
                } else {
                    let mut wrapped = header(from);
                    wrapped.extend_from_slice(&packet[..length]);
                    let _ = relay.send_to(&wrapped, client).await;
                }
            }
        });
        address
    }

    /// A voice server that answers address discovery with the address it
    /// saw the ask come from.
    async fn voice_server() -> SocketAddr {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        tokio::spawn(async move {
            let mut packet = [0u8; 2048];
            loop {
                let (length, from) = server.recv_from(&mut packet).await.unwrap();
                if length != 74 {
                    // Anything else is echoed, as a stand-in for voice.
                    let _ = server.send_to(&packet[..length], from).await;
                    continue;
                }
                let mut answer = [0u8; 74];
                answer[..8].copy_from_slice(&[0, 2, 0, 70, 0, 0, 0, 7]);
                let seen = from.ip().to_string();
                answer[8..8 + seen.len()].copy_from_slice(seen.as_bytes());
                answer[72..].copy_from_slice(&from.port().to_be_bytes());
                let _ = server.send_to(&answer, from).await;
            }
        });
        address
    }

    #[tokio::test]
    async fn a_call_goes_through_the_relay_and_falls_back_without_it() {
        let voice = voice_server().await;
        let IpAddr::V4(ip) = voice.ip() else {
            unreachable!()
        };
        let server = socks_server(false).await;
        let through = |mode, server: SocketAddr| Some((mode, server.to_string()));
        let (udp, relay, (_, port)) = connect_with(
            through(Mode::Fallback, server),
            IpAddr::V4(ip),
            voice.port(),
            7,
        )
        .await
        .unwrap();
        assert!(relay.is_some(), "through the relay");
        // The voice server saw the relay's socket, not the call's.
        assert_ne!(port, udp.local_addr().unwrap().port());
        udp.send(b"hello").await.unwrap();
        let mut echoed = [0u8; 16];
        let length = timeout(Duration::from_secs(2), udp.recv(&mut echoed))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&echoed[..length], b"hello");
        assert!(last().unwrap().contains("through the relay"));
        assert!(!went_straight());

        // A server that won't relay UDP: straight, or no call at all.
        let refusing = socks_server(true).await;
        let (_, relay, _) = connect_with(
            through(Mode::Fallback, refusing),
            IpAddr::V4(ip),
            voice.port(),
            7,
        )
        .await
        .unwrap();
        assert!(relay.is_none(), "straight");
        assert!(last().unwrap().contains("went straight"));
        assert!(went_straight());
        let refusing = socks_server(true).await;
        assert!(
            connect_with(
                through(Mode::Only, refusing),
                IpAddr::V4(ip),
                voice.port(),
                7
            )
            .await
            .is_err()
        );
    }
}
