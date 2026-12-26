//! RPC's WebSocket server on 127.0.0.1, the first free port of 6463 to
//! 6472, as Discord's client serves it: discord.com's pages open invites,
//! templates and channels here ("Open in app"), and an application's own
//! sites, which it names in its `rpc_origins`, talk to it as a program does
//! once they authenticated (`session::stranger`).
//! See https://docs.discord.food/topics/rpc#websocket-transport.

use std::net::Ipv4Addr;

use anyhow::Result;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
        protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
    },
};

use super::{
    Incoming, MAX_PACKET, Shared, Transport, WAIT, application,
    session::{Access, Session},
    snowflake,
};

const PORTS: std::ops::RangeInclusive<u16> = 6463..=6472;

const INVALID_CLIENTID: u16 = 4000;
const INVALID_ORIGIN: u16 = 4001;
const INVALID_VERSION: u16 = 4004;
const INVALID_ENCODING: u16 = 4005;

pub(super) struct Web {
    listener: TcpListener,
    port: u16,
}

impl Web {
    /// The first free port; tests name theirs with
    /// `BACKCORD_DISCORD_RPC_PORT`, and take none without it.
    pub(super) async fn bind() -> Option<Self> {
        let ports: Vec<u16> = match std::env::var("BACKCORD_DISCORD_RPC_PORT") {
            Ok(port) => vec![port.parse().ok()?],
            Err(_) if crate::client::test_server().is_some() => return None,
            Err(_) => PORTS.collect(),
        };
        for port in ports {
            if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                tracing::info!(port, "Discord RPC listening on 127.0.0.1");
                crate::rpc_access::set_web_port(port, true);
                return Some(Self { listener, port });
            }
        }
        tracing::warn!("ports 6463-6472 are taken; no WebSocket RPC");
        None
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        crate::rpc_access::set_web_port(self.port, false);
    }
}

/// The next client, from this computer, and the port it came to.
pub(super) async fn accept(web: &mut Option<Web>) -> (TcpStream, u16) {
    let Some(web) = web else {
        return std::future::pending().await;
    };
    loop {
        match web.listener.accept().await {
            Ok((stream, peer)) if peer.ip().is_loopback() => return (stream, web.port),
            Ok(_) => {}
            // Out of descriptors, say: wait rather than end RPC for good.
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
        }
    }
}

/// What the client's opening request said.
#[derive(Default)]
struct Asked {
    version: Option<String>,
    client: Option<String>,
    encoding: Option<String>,
    origin: Option<String>,
}

impl Asked {
    fn of(request: &Request) -> Self {
        let mut asked = Self {
            origin: request
                .headers()
                .get("origin")
                .and_then(|origin| origin.to_str().ok())
                .map(str::to_owned),
            ..Self::default()
        };
        let query = request.uri().query().unwrap_or_default();
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            let field = match key.as_ref() {
                "v" => &mut asked.version,
                "client_id" => &mut asked.client,
                "encoding" => &mut asked.encoding,
                _ => continue,
            };
            *field = Some(value.into_owned());
        }
        asked
    }
}

/// Whether a page is one of Discord's own: `discord.com`, `discordapp.com`
/// or one of their subdomains, over https.
pub(super) fn discord_origin(origin: &str) -> bool {
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    url.scheme() == "https"
        && url.port().is_none()
        && url.path() == "/"
        && ["discord.com", "discordapp.com"]
            .iter()
            .any(|own| host == *own || host.strip_suffix(own).is_some_and(|sub| sub.ends_with('.')))
}

/// Whether an application lets a page of this origin talk to it.
fn listed_origin(application: &Value, origin: &str) -> bool {
    application["rpc_origins"]
        .as_array()
        .is_some_and(|origins| origins.iter().any(|listed| listed == origin))
}

async fn close(mut socket: WebSocketStream<TcpStream>, code: u16, reason: &str) -> Result<()> {
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: reason.into(),
    };
    let _ = tokio::time::timeout(WAIT, socket.close(Some(frame))).await;
    Ok(())
}

#[expect(
    clippy::result_large_err,
    reason = "tungstenite's handshake callback returns its error response by value"
)]
pub(super) async fn connection(
    stream: TcpStream,
    _port: u16,
    context: Shared,
    session_id: u64,
) -> Result<()> {
    let mut asked = Asked::default();
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_PACKET))
        .max_frame_size(Some(MAX_PACKET));
    let socket = tokio::time::timeout(
        WAIT,
        tokio_tungstenite::accept_hdr_async_with_config(
            stream,
            |request: &Request, response: Response| {
                asked = Asked::of(request);
                Ok(response)
            },
            Some(config),
        ),
    )
    .await??;
    if asked.version.as_deref() != Some("1") {
        return close(socket, INVALID_VERSION, "Invalid Version").await;
    }
    if asked
        .encoding
        .as_deref()
        .is_some_and(|encoding| encoding != "json")
    {
        return close(socket, INVALID_ENCODING, "Invalid Encoding").await;
    }
    let client = asked.client.filter(|client| snowflake(client));
    // Settings may keep discord.com's pages from opening links here; a
    // site an application names, Discord's own too, still talks to it.
    let from_discord =
        crate::own_activity::discord_pages() && asked.origin.as_deref().is_some_and(discord_origin);
    // Discord's own pages without an application may only open what they
    // link to.
    let browser = (Access::Browser, "Discord".to_owned());
    let (access, name) = match &client {
        None if from_discord => browser,
        None => return close(socket, INVALID_CLIENTID, "Invalid Client ID").await,
        Some(id) => {
            let Ok(found) = application(&context, id, asked.origin.is_some()).await else {
                return close(socket, INVALID_CLIENTID, "Invalid Client ID").await;
            };
            // A page must be one its application names, as Streamkit's
            // is; a program, which sends no origin, is as one on IPC.
            match asked.origin.as_deref() {
                Some(origin) if listed_origin(&found, origin) => {}
                Some(_) if from_discord => {
                    return Session::new(
                        context,
                        session_id,
                        browser.0,
                        None,
                        browser.1,
                        asked.origin,
                    )
                    .run(Socket(socket))
                    .await;
                }
                Some(_) => return close(socket, INVALID_ORIGIN, "Invalid Origin").await,
                None => {}
            }
            (
                Access::App,
                found["name"].as_str().unwrap_or_default().to_owned(),
            )
        }
    };
    Session::new(context, session_id, access, client, name, asked.origin)
        .run(Socket(socket))
        .await
}

struct Socket(WebSocketStream<TcpStream>);

impl Transport for Socket {
    async fn next(&mut self) -> Result<Incoming> {
        loop {
            return Ok(match self.0.next().await {
                None | Some(Ok(Message::Close(_))) => Incoming::Closed,
                Some(Err(error)) => return Err(error.into()),
                Some(Ok(Message::Text(text))) => Incoming::Command(text.as_bytes().to_vec()),
                Some(Ok(Message::Binary(_))) => anyhow::bail!("RPC takes JSON as text"),
                Some(Ok(_)) => continue,
            });
        }
    }

    async fn send(&mut self, value: &Value) -> Result<()> {
        let text = serde_json::to_string(value)?;
        tokio::time::timeout(WAIT, self.0.send(Message::text(text))).await??;
        Ok(())
    }

    async fn pong(&mut self, _: &[u8]) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discords_own_pages_count_as_discord() {
        for own in [
            "https://discord.com",
            "https://ptb.discord.com",
            "https://canary.discord.com",
            "https://discordapp.com",
        ] {
            assert!(discord_origin(own), "{own}");
        }
        for other in [
            "http://discord.com",
            "https://discord.com.evil.example",
            "https://evildiscord.com",
            "https://discord.com:8443",
            "https://streamkit.discord.co",
            "null",
            "",
        ] {
            assert!(!discord_origin(other), "{other}");
        }
    }

    #[test]
    fn a_page_must_be_one_its_application_names() {
        let application = serde_json::json!({"rpc_origins": ["https://streamkit.discord.com"]});
        assert!(listed_origin(&application, "https://streamkit.discord.com"));
        assert!(!listed_origin(&application, "https://example.com"));
        assert!(!listed_origin(
            &serde_json::json!({}),
            "https://example.com"
        ));
    }
}
