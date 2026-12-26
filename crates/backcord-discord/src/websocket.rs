//! Opening WebSockets to Discord: linking, the gateway and voice. They trust
//! the certificates the system trusts, as HTTPS requests do, so a CA added
//! for a reverse proxy works for both.

use std::sync::{Arc, OnceLock};

use rustls::ClientConfig;
use rustls_platform_verifier::ConfigVerifierExt;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{
        self,
        client::IntoClientRequest,
        error::TlsError,
        handshake::client::{Request, Response},
        protocol::WebSocketConfig,
    },
};

use crate::net::{self, Stream};

/// An open WebSocket, whichever way it went: the gateway's, voice's,
/// Spotify's dealer and linking's.
pub(crate) type Socket = WebSocketStream<MaybeTlsStream<Stream>>;

/// The most one message of the main gateway may be, compressed: READY, a few
/// MiB on an account in many servers, is the largest.
pub(crate) const GATEWAY_MESSAGE: usize = 64 * 1024 * 1024;
/// The most one of a call's or a stream's signalling may be: the largest
/// carries the encryption keys of everyone in it.
pub(crate) const VOICE_MESSAGE: usize = 8 * 1024 * 1024;
/// The most one of Spotify's may be, which tells the player's whole state.
pub(crate) const SPOTIFY_MESSAGE: usize = 8 * 1024 * 1024;
/// The most one of linking's by QR code may be: a key or a few names.
pub(crate) const LINKING_MESSAGE: usize = 1024 * 1024;

/// Opens a WebSocket to `request`: through the proxy and the encrypted DNS
/// Security set, when it set either. A message over `largest` bytes ends it
/// with an error.
pub(crate) async fn connect(
    request: impl IntoClientRequest + Unpin,
    largest: usize,
) -> tungstenite::Result<(Socket, Response)> {
    // A proxy or tunnel that is on and can't be used: never straight.
    net::tunnel_opened().await;
    net::open_network().map_err(tungstenite::Error::Io)?;
    let config = config().map_err(TlsError::Rustls)?;
    let request = request.into_client_request()?;
    // The request firewall's exact lists name `ws` and `wss` addresses too.
    if crate::firewall::hooked()
        && let Ok(url) = url::Url::parse(&request.uri().to_string())
        && !crate::firewall::check_socket(&url)
    {
        return Err(tungstenite::Error::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            crate::firewall::BLOCKED,
        )));
    }
    open(request, net::proxy().as_deref(), config, largest).await
}

/// Opens `request`'s WebSocket through `proxy`, if any, with `config`'s
/// TLS to an `https://` proxy and to the host, for messages of up to
/// `largest` bytes.
async fn open(
    request: Request,
    proxy: Option<&str>,
    config: Arc<ClientConfig>,
    largest: usize,
) -> tungstenite::Result<(Socket, Response)> {
    let host = request
        .uri()
        .host()
        .ok_or(tungstenite::Error::Url(
            tungstenite::error::UrlError::NoHostName,
        ))?
        .to_owned();
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(match request.uri().scheme_str() {
            Some("ws") => 80,
            _ => 443,
        });
    // `connect_any` turns Nagle's algorithm off, as browsers and Discord's
    // client have it: a small message (a heartbeat, a speaking flag) leaves
    // at once, not held until the server acknowledges the last, which
    // Windows' delayed acknowledgements can make wait up to 200 ms and
    // showed as ping.
    let stream = match proxy {
        Some(proxy) => net::through(proxy, &host, port, config.clone()).await,
        None => net::connect_any(&host, port).await.map(Stream::Plain),
    }
    .map_err(tungstenite::Error::Io)?;
    // A message may come in frames; none is longer than the message, nor than
    // tungstenite's own limit of 16 MiB.
    let limits = WebSocketConfig::default();
    let frame = limits
        .max_frame_size
        .map_or(largest, |most| most.min(largest));
    let limits = limits
        .max_message_size(Some(largest))
        .max_frame_size(Some(frame));
    client_async_tls_with_config(
        request,
        stream,
        Some(limits),
        Some(Connector::Rustls(config)),
    )
    .await
}

/// The one TLS setup every socket shares: on Linux, making it reads and parses
/// the system's certificates. Without one, every reconnect would.
pub(crate) fn config() -> Result<Arc<ClientConfig>, rustls::Error> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config.clone());
    }
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = Arc::new(ClientConfig::with_platform_verifier()?);
    Ok(CONFIG.get_or_init(|| config).clone())
}

/// For the tests of what else speaks TLS: a server with the certificate
/// below.
#[cfg(test)]
pub(crate) use tests::server as test_server;

#[cfg(test)]
mod tests {
    use base64::Engine;
    use futures_util::{SinkExt, StreamExt};
    use rustls::{
        RootCertStore, ServerConfig,
        pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    };
    use std::time::Duration;

    use tokio::{
        io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
        net::TcpListener,
        sync::oneshot,
        time::timeout,
    };
    use tokio_rustls::TlsAcceptor;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    /// A self-signed certificate for `localhost` and 127.0.0.1, with its
    /// key (P-256, PKCS #8), both DER in base64: the proxy's and the host's.
    const CERTIFICATE: &str = "MIIBvzCCAWWgAwIBAgIUaWtUjRMlNsCITwh3sxv/2IflQ3IwCgYIKoZIzj0EAwIwFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIxMzA1MDkyNFoYDzIxMjYxMTE5MDUwOTI0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAQzD/8j8PJd7i7rQxoPAocIDYWDVlO1OP7+z3gEkF462XOq6O/tEjBZ6vF7y7BKiEJl75CFqWS4X6iE8rbWbH0Qo4GSMIGPMB0GA1UdDgQWBBTf3ldwBmj+elPYmSAsYkO+SyZtEjAfBgNVHSMEGDAWgBTf3ldwBmj+elPYmSAsYkO+SyZtEjAaBgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMCB4AwEwYDVR0lBAwwCgYIKwYBBQUHAwEwCgYIKoZIzj0EAwIDSAAwRQIhAL4/BcexZipKjqJliYHDQ3JgW+Y/sUe4kx9bEI4HWiOAAiBjQ+WTN8Hsa3qNZHEs83CTg/js+8QsNCss36JSzNl/qg==";
    const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgEPTxOw7B2/G5FiCJpxcDa4LH8Qh0IcW5TkcHUkpqFXuhRANCAAQzD/8j8PJd7i7rQxoPAocIDYWDVlO1OP7+z3gEkF462XOq6O/tEjBZ6vF7y7BKiEJl75CFqWS4X6iE8rbWbH0Q";

    fn certificate() -> CertificateDer<'static> {
        CertificateDer::from(
            base64::engine::general_purpose::STANDARD
                .decode(CERTIFICATE)
                .unwrap(),
        )
    }

    /// The client's TLS, trusting only the test certificate.
    fn client() -> Arc<ClientConfig> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut roots = RootCertStore::empty();
        roots.add(certificate()).unwrap();
        Arc::new(
            ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    }

    pub(crate) fn server() -> TlsAcceptor {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let key = base64::engine::general_purpose::STANDARD
            .decode(KEY)
            .unwrap();
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
            )
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    /// A `wss://` server that echoes one message.
    async fn echo() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let stream = server().accept(stream).await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            if let Some(Ok(message)) = socket.next().await {
                socket.send(message).await.unwrap();
            }
        });
        port
    }

    /// An HTTP proxy, in TLS when `tls`, that answers one CONNECT with
    /// `answer` and, for a 200, tunnels it to 127.0.0.1. It hands back
    /// the request it read.
    async fn proxy(tls: bool, answer: &'static str) -> (u16, oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (asked, read) = oneshot::channel();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            if tls {
                let stream = server().accept(stream).await.unwrap();
                tunnel(stream, answer, asked).await;
            } else {
                tunnel(stream, answer, asked).await;
            }
        });
        (port, read)
    }

    async fn tunnel(
        mut stream: impl AsyncRead + AsyncWrite + Unpin,
        answer: &str,
        asked: oneshot::Sender<String>,
    ) {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            head.push(byte[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let target: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|target| target.rsplit(':').next())
            .and_then(|port| port.parse().ok())
            .unwrap();
        let _ = asked.send(head);
        stream.write_all(answer.as_bytes()).await.unwrap();
        if answer.contains(" 200 ") {
            let mut host = tokio::net::TcpStream::connect(("127.0.0.1", target))
                .await
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut host).await;
        }
    }

    const OPENED: &str = "HTTP/1.1 200 Connection established\r\n\r\n";

    /// Opens `wss://localhost:{port}/` through `proxy`, trusting the test
    /// certificate.
    async fn open_echo(port: u16, proxy: &str) -> tungstenite::Result<(Socket, Response)> {
        let request = format!("wss://localhost:{port}/")
            .into_client_request()
            .unwrap();
        timeout(WAIT, open(request, Some(proxy), client(), GATEWAY_MESSAGE))
            .await
            .expect("the WebSocket opens or fails in time")
    }

    async fn echoes(socket: &mut Socket) {
        socket.send(Message::text("hi")).await.unwrap();
        let answer = timeout(WAIT, socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(answer, Message::text("hi"));
    }

    #[tokio::test]
    async fn a_websocket_goes_through_an_https_proxy() {
        let target = echo().await;
        let (port, asked) = proxy(true, OPENED).await;
        let (mut socket, _) = open_echo(target, &format!("https://me:p%40ss@localhost:{port}"))
            .await
            .unwrap();
        echoes(&mut socket).await;
        let asked = asked.await.unwrap();
        assert!(asked.starts_with(&format!("CONNECT localhost:{target} HTTP/1.1\r\n")));
        let token = base64::engine::general_purpose::STANDARD.encode("me:p@ss");
        assert!(asked.contains(&format!("Proxy-Authorization: Basic {token}\r\n")));
        // Discord's TLS, inside the proxy's.
        let MaybeTlsStream::Rustls(host) = socket.get_ref() else {
            panic!("no TLS to the host");
        };
        assert!(matches!(host.get_ref().0, Stream::Tls(_)));
    }

    #[tokio::test]
    async fn a_message_over_the_limit_ends_the_websocket() {
        for (largest, taken) in [(16, true), (15, false)] {
            let request = format!("wss://127.0.0.1:{}/", echo().await)
                .into_client_request()
                .unwrap();
            let (mut socket, _) = timeout(WAIT, open(request, None, client(), largest))
                .await
                .unwrap()
                .unwrap();
            let sent = Message::text("a".repeat(16));
            socket.send(sent.clone()).await.unwrap();
            match timeout(WAIT, socket.next()).await.unwrap().unwrap() {
                Ok(answer) => assert!(taken && answer == sent),
                Err(tungstenite::Error::Capacity(_)) => assert!(!taken),
                Err(error) => panic!("{error}"),
            }
        }
    }

    #[tokio::test]
    async fn a_websocket_goes_through_a_plain_http_proxy() {
        let target = echo().await;
        let (port, asked) = proxy(false, OPENED).await;
        let (mut socket, _) = open_echo(target, &format!("http://127.0.0.1:{port}"))
            .await
            .unwrap();
        echoes(&mut socket).await;
        assert!(!asked.await.unwrap().contains("Proxy-Authorization"));
        let MaybeTlsStream::Rustls(host) = socket.get_ref() else {
            panic!("no TLS to the host");
        };
        assert!(matches!(host.get_ref().0, Stream::Plain(_)));
    }

    #[tokio::test]
    async fn a_proxy_that_refuses_says_why() {
        let failure = |result: tungstenite::Result<(Socket, Response)>| match result {
            Err(tungstenite::Error::Io(error)) => error.to_string(),
            Err(error) => panic!("not an I/O error: {error}"),
            Ok(_) => panic!("the proxy let it through"),
        };
        let (port, _asked) = proxy(
            true,
            "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic\r\n\r\n",
        )
        .await;
        let error = failure(open_echo(443, &format!("https://localhost:{port}")).await);
        assert!(
            error.contains("asks for a name and password (407)"),
            "{error}"
        );
        let (port, _asked) = proxy(true, "HTTP/1.1 407 No\r\n\r\n").await;
        let error = failure(open_echo(443, &format!("https://me:no@localhost:{port}")).await);
        assert!(
            error.contains("refused the name and password (407)"),
            "{error}"
        );
        let (port, _asked) = proxy(true, "HTTP/1.1 403 Forbidden\r\n\r\n").await;
        let error = failure(open_echo(443, &format!("https://localhost:{port}")).await);
        assert!(
            error.contains("refused the connection (403 Forbidden)"),
            "{error}"
        );
    }
}
