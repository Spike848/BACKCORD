//! MCP Server (`settings/pages/outside_services_page.rs`): a Model Context Protocol
//! server on 127.0.0.1 for an AI agent on this PC, over MCP's HTTP
//! transport (a JSON-RPC request a POST to `/mcp`, its answer as JSON).
//! Every request must carry the secret token as `Authorization: Bearer`.
//! Its tools read what the window already has (servers, channels, DMs,
//! the conversation open and its loaded messages) and act as the person
//! would: open a channel, send a message. Nothing goes anywhere but the
//! program that asked.

use std::sync::{Arc, Mutex};

use backcord_core::application::{Action, AppState};
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// Its port unless set otherwise.
pub const PORT: u16 = 7272;
/// The largest request taken, and how long the window has to answer one.
const LARGEST: usize = 1024 * 1024;
const WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// The MCP revision spoken when the client names none BACKCORD knows.
const PROTOCOL: &str = "2025-03-26";
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The most messages read_messages and search_messages give.
const MOST_MESSAGES: usize = 200;

/// A request waiting for the window's answer.
#[derive(Clone)]
pub struct Ask {
    pub request: Value,
    reply: Arc<Mutex<Option<oneshot::Sender<Option<Value>>>>>,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("mcp::Ask")
    }
}

impl Ask {
    fn new(request: Value) -> (Self, oneshot::Receiver<Option<Value>>) {
        let (reply, answer) = oneshot::channel();
        (
            Self {
                request,
                reply: Arc::new(Mutex::new(Some(reply))),
            },
            answer,
        )
    }

    /// Whether the agent still waits: past [`WAIT`] it was told of a failure
    /// and may ask again, so what it asked isn't done any more.
    pub fn waits(&self) -> bool {
        self.reply
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|reply| !reply.is_closed())
    }

    /// Answers it: a JSON-RPC response, or none for a notification.
    pub fn answer(&self, answer: Option<Value>) {
        let reply = self
            .reply
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(reply) = reply {
            reply.send(answer).ok();
        }
    }
}

/// The listener on 127.0.0.1:`port`: each request with `token` goes to
/// the window, whose answer goes back.
pub fn listen(port: u16, token: String) -> impl iced::futures::Stream<Item = Ask> {
    iced::stream::channel(16, async move |out| {
        // Tried until it opens: with a new token, the listener before may
        // still hold the port as this one starts.
        let mut told = false;
        let listener = loop {
            match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => break listener,
                Err(error) if !told => {
                    tracing::warn!(%error, port, "the MCP server couldn't listen yet");
                    told = true;
                }
                Err(_) => {}
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        };
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    tokio::spawn(connection(stream, token.clone(), out.clone()));
                }
                // One connection that failed, or too many open for now: the
                // next ones are still taken.
                Err(error) => {
                    tracing::warn!(%error, "the MCP server couldn't take a connection");
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            }
        }
    })
}

/// What a request's head says that matters here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub length: usize,
    pub bearer: Option<String>,
    pub origin: Option<String>,
}

/// Reads a request's head, the lines before its empty one.
pub fn head(text: &str) -> Option<Head> {
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let mut head = Head {
        method: first.next()?.to_owned(),
        path: first.next()?.to_owned(),
        ..Default::default()
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => head.length = value.parse().ok()?,
            "authorization" => {
                head.bearer = value
                    .strip_prefix("Bearer ")
                    .or_else(|| value.strip_prefix("bearer "))
                    .map(|token| token.trim().to_owned());
            }
            "origin" => head.origin = Some(value.to_owned()),
            _ => {}
        }
    }
    Some(head)
}

/// Whether a page of `origin` may ask: only one served from this PC, so a
/// site open in a browser can't reach the server through it.
pub fn local_origin(origin: &str) -> bool {
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or(origin);
    let host = host.split(['/', ':']).next().unwrap_or_default();
    matches!(host, "localhost" | "127.0.0.1")
}

/// Whether two secrets are the same, compared without stopping early.
fn same(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0u8, |differs, (a, b)| differs | (a ^ b))
            == 0
}

async fn respond(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    use tokio::io::AsyncWriteExt;
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(answer.as_bytes()).await.ok();
    stream.shutdown().await.ok();
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// One request: read, checked, handed to the window, answered.
async fn connection(
    mut stream: tokio::net::TcpStream,
    token: String,
    mut out: iced::futures::channel::mpsc::Sender<Ask>,
) {
    use iced::futures::SinkExt;
    use tokio::io::AsyncReadExt;
    let read = async {
        let mut bytes: Vec<u8> = Vec::new();
        let mut buffer = [0u8; 8192];
        let (split, head) = loop {
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 || bytes.len() + count > LARGEST {
                return None;
            }
            bytes.extend_from_slice(&buffer[..count]);
            if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                break (at + 4, head(&String::from_utf8_lossy(&bytes[..at]))?);
            }
        };
        if head.length > LARGEST {
            return None;
        }
        while bytes.len() < split + head.length {
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 {
                return None;
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        Some((head, bytes.split_off(split)))
    };
    let Ok(Some((head, body))) = tokio::time::timeout(WAIT, read).await else {
        return;
    };
    if head
        .origin
        .as_deref()
        .is_some_and(|origin| !local_origin(origin))
    {
        return respond(&mut stream, "403 Forbidden", "{}").await;
    }
    if !head
        .bearer
        .as_deref()
        .is_some_and(|given| same(given, &token))
    {
        return respond(&mut stream, "401 Unauthorized", "{}").await;
    }
    if head.method != "POST" {
        return respond(&mut stream, "405 Method Not Allowed", "{}").await;
    }
    let Ok(request) = serde_json::from_slice::<Value>(&body[..head.length.min(body.len())]) else {
        let error = rpc_error(Value::Null, -32700, "Parse error");
        return respond(&mut stream, "400 Bad Request", &error.to_string()).await;
    };
    let (ask, answer) = Ask::new(request);
    if out.send(ask).await.is_err() {
        return;
    }
    match tokio::time::timeout(WAIT, answer).await {
        Ok(Ok(Some(answer))) => respond(&mut stream, "200 OK", &answer.to_string()).await,
        Ok(Ok(None)) => respond(&mut stream, "202 Accepted", "").await,
        _ => respond(&mut stream, "503 Service Unavailable", "{}").await,
    }
}

/// The tools, as tools/list gives them.
fn tools() -> Value {
    let tool = |name: &str, about: &str, properties: Value, required: &[&str]| {
        json!({"name": name, "description": about,
            "inputSchema": {"type": "object", "properties": properties, "required": required}})
    };
    let text = |about: &str| json!({"type": "string", "description": about});
    json!([
        tool(
            "list_servers",
            "The account's servers: id, name and how many channels.",
            json!({}),
            &[]
        ),
        tool(
            "list_channels",
            "A server's channels: id, name, category, whether it is a voice channel, unread and mention counts.",
            json!({"server_id": text("A server's id from list_servers.")}),
            &["server_id"],
        ),
        tool(
            "list_dms",
            "The direct messages and group DMs: id, name, unread and mention counts.",
            json!({}),
            &[]
        ),
        tool(
            "current_channel",
            "The conversation open in the window, or null.",
            json!({}),
            &[]
        ),
        tool(
            "open_channel",
            "Opens a channel or DM in the window, as clicking it does. Its messages load a moment later.",
            json!({"channel_id": text("An id from list_channels or list_dms.")}),
            &["channel_id"],
        ),
        tool(
            "read_messages",
            "The latest loaded messages of the conversation open in the window, oldest first.",
            json!({"limit": {"type": "integer", "description": "How many, 50 unless given, 200 at most."}}),
            &[],
        ),
        tool(
            "search_messages",
            "The loaded messages of the conversation open whose text or author contains the words, whatever their case.",
            json!({"query": text("The words to find.")}),
            &["query"],
        ),
        tool(
            "send_message",
            "Sends a message as the person, to the conversation open or to the one named.",
            json!({"content": text("The message, as typed."),
                "channel_id": text("Where; the conversation open when left out.")}),
            &["content"],
        ),
    ])
}

fn room(room: &backcord_core::chat::ChatRoom) -> Value {
    json!({"id": room.id, "name": room.name, "category": room.category, "voice": room.voice,
        "direct": room.direct, "unread": room.unread, "mentions": room.mentions})
}

fn message(message: &backcord_core::chat::ChatMessage) -> Value {
    json!({"id": message.item, "author": message.author, "text": message.body,
        "timestamp_ms": message.timestamp.saturating_mul(1000), "own": message.own, "edited": message.edited,
        "bot": message.bot, "attachments": message.attachments.len()})
}

/// Runs a tool: what it says, or why it couldn't, and what it does.
fn call(state: &AppState, name: &str, args: &Value) -> (Result<Value, String>, Vec<Action>) {
    let said = |key: &str| {
        args[key]
            .as_str()
            .map(str::trim)
            .filter(|said| !said.is_empty())
    };
    let shown = || {
        state
            .messages
            .iter()
            .filter(|message| !message.deleted && message.notice.is_none())
    };
    let done = |value: Value| (Ok(value), Vec::new());
    let failed = |why: &str| (Err(why.to_owned()), Vec::new());
    match name {
        "list_servers" => done(Value::Array(
            state
                .servers
                .iter()
                .map(|server| json!({"id": server.id, "name": server.name, "channels": server.channels.len()}))
                .collect(),
        )),
        "list_channels" => {
            let Some(server) = said("server_id")
                .and_then(|id| state.servers.iter().find(|server| server.id == id))
            else {
                return failed("No server has that id; see list_servers.");
            };
            done(Value::Array(
                state
                    .rooms
                    .iter()
                    .filter(|room| server.channels.contains(&room.id))
                    .map(|listed| room(listed))
                    .collect(),
            ))
        }
        "list_dms" => done(Value::Array(
            state
                .rooms
                .iter()
                .filter(|room| room.direct)
                .map(|listed| room(listed))
                .collect(),
        )),
        "current_channel" => done(
            state
                .selected
                .as_deref()
                .and_then(|id| state.rooms.iter().find(|room| room.id == id))
                .map_or(Value::Null, |open| room(open)),
        ),
        "open_channel" => {
            let Some(found) =
                said("channel_id").and_then(|id| state.rooms.iter().find(|room| room.id == id))
            else {
                return failed("No channel or DM has that id; see list_channels and list_dms.");
            };
            (
                Ok(json!({"opening": room(found)})),
                vec![Action::Open(found.id.clone())],
            )
        }
        "read_messages" => {
            let limit = args["limit"]
                .as_u64()
                .map_or(50, |limit| limit as usize)
                .clamp(1, MOST_MESSAGES);
            let all: Vec<Value> = shown().map(|shown| message(shown)).collect();
            let from = all.len().saturating_sub(limit);
            done(json!({"channel_id": state.selected, "messages": all[from..]}))
        }
        "search_messages" => {
            let Some(query) = said("query") else {
                return failed("query is required.");
            };
            let query = query.to_lowercase();
            let found: Vec<Value> = shown()
                .filter(|message| {
                    message.body.to_lowercase().contains(&query)
                        || message.author.to_lowercase().contains(&query)
                })
                .map(|found| message(found))
                .collect();
            let from = found.len().saturating_sub(MOST_MESSAGES);
            done(json!({"channel_id": state.selected, "messages": found[from..]}))
        }
        "send_message" => {
            let Some(content) = said("content") else {
                return failed("content is required.");
            };
            let target = match said("channel_id") {
                Some(id) => state.rooms.iter().find(|room| room.id == id).map(|room| room.id.clone()),
                None => state.selected.clone(),
            };
            let Some(target) = target else {
                return failed("No conversation is open, and no channel has that id.");
            };
            // A Discord channel that isn't open gets it straight from
            // Discord; what can't go now says why. Discord answers after
            // this does, so it's said to be sending, not sent.
            if let Some(why) = state.send_refusal(&target) {
                return failed(why);
            }
            (
                Ok(json!({"channel_id": target, "status": "sending",
                    "note": "Discord answers after this: a message it refuses shows in BACKCORD as one that failed to send."})),
                vec![Action::ReplyFromNotification {
                    room: target,
                    text: content.to_owned(),
                }],
            )
        }
        _ => failed("No such tool; see tools/list."),
    }
}

/// A tools/call request's answer as a tool that failed, saying `why`: what
/// the window refused after [`answer`] made its own.
pub fn refused(request: &Value, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": request["id"].clone(),
        "result": {"content": [{"type": "text", "text": why}], "isError": true}})
}

/// The answer to a JSON-RPC request, none for a notification, and what
/// the window is to do for it.
pub fn answer(state: &AppState, request: &Value) -> (Option<Value>, Vec<Action>) {
    let id = request["id"].clone();
    let method = request["method"].as_str().unwrap_or_default();
    if request.get("id").is_none() || id.is_null() {
        // A notification, such as notifications/initialized: nothing to say.
        return (None, Vec::new());
    }
    let result = |result: Value| Some(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    match method {
        "initialize" => {
            let asked = request["params"]["protocolVersion"]
                .as_str()
                .unwrap_or_default();
            let version = if PROTOCOLS.contains(&asked) {
                asked
            } else {
                PROTOCOL
            };
            (
                result(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "BACKCORD", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Tools over the Discord account open in BACKCORD on this PC. read_messages and search_messages see the conversation open in the window: use open_channel first to read another.",
                })),
                Vec::new(),
            )
        }
        "ping" => (result(json!({})), Vec::new()),
        "tools/list" => (result(json!({"tools": tools()})), Vec::new()),
        "tools/call" => {
            let params = &request["params"];
            let (said, acts) = call(
                state,
                params["name"].as_str().unwrap_or_default(),
                &params["arguments"],
            );
            let (text, failed) = match said {
                Ok(value) => (value.to_string(), false),
                Err(why) => (why, true),
            };
            (
                result(json!({"content": [{"type": "text", "text": text}], "isError": failed})),
                acts,
            )
        }
        _ => (
            Some(rpc_error(id.clone(), -32601, "Method not found")),
            Vec::new(),
        ),
    }
}

/// A new secret token.
pub fn new_token() -> String {
    backcord_core::browser_share::new_key()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an agent stopped waiting for isn't done: it may ask again.
    #[test]
    fn an_ask_given_up_on_no_longer_waits() {
        let (ask, answer) = Ask::new(Value::Null);
        assert!(ask.waits());
        drop(answer);
        assert!(!ask.waits());
    }

    #[test]
    fn a_requests_head_is_read() {
        let read = head(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:7272\r\ncontent-length: 12\r\nAuthorization: Bearer abc \r\nOrigin: http://localhost:3000",
        )
        .expect("a head");
        assert_eq!(read.method, "POST");
        assert_eq!(read.path, "/mcp");
        assert_eq!(read.length, 12);
        assert_eq!(read.bearer.as_deref(), Some("abc"));
        assert!(local_origin(read.origin.as_deref().unwrap()));
        assert!(local_origin("http://127.0.0.1"));
        assert!(!local_origin("https://evil.example"));
        assert!(!local_origin("http://localhost.evil.example"));
        assert_eq!(head("POST /mcp HTTP/1.1\r\nContent-Length: x"), None);
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "ab"));
        assert_ne!(new_token(), new_token());
        assert_eq!(new_token().len(), 32);
    }

    #[test]
    fn a_messages_time_is_given_in_milliseconds() {
        let said = backcord_core::chat::ChatMessage {
            timestamp: 1_765_000_000,
            ..Default::default()
        };
        assert_eq!(message(&said)["timestamp_ms"], 1_765_000_000_000_u64);
    }

    #[test]
    fn the_protocols_first_steps_are_answered() {
        let state = AppState::default();
        let ask = |request: Value| answer(&state, &request).0;
        let hello = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2024-11-05"}}))
        .expect("an answer");
        assert_eq!(hello["id"], 1);
        assert_eq!(hello["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(hello["result"]["serverInfo"]["name"], "BACKCORD");
        let hello = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "1999-01-01"}}))
        .expect("an answer");
        assert_eq!(hello["result"]["protocolVersion"], PROTOCOL);
        assert_eq!(
            ask(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})),
            None
        );
        let listed =
            ask(json!({"jsonrpc": "2.0", "id": "a", "method": "tools/list"})).expect("an answer");
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(
            names,
            [
                "list_servers",
                "list_channels",
                "list_dms",
                "current_channel",
                "open_channel",
                "read_messages",
                "search_messages",
                "send_message"
            ]
        );
        let unknown =
            ask(json!({"jsonrpc": "2.0", "id": 2, "method": "resources/list"})).expect("an answer");
        assert_eq!(unknown["error"]["code"], -32601);
    }

    /// A request over the wire: turned away without the token, answered
    /// with it.
    #[test]
    fn a_request_needs_the_token_and_gets_the_windows_answer() {
        use iced::futures::StreamExt;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a port");
            let port = listener.local_addr().expect("its address").port();
            let (out, mut asks) = iced::futures::channel::mpsc::channel::<Ask>(4);
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(connection(stream, "secret-token-0123".into(), out.clone()));
                }
            });
            tokio::spawn(async move {
                while let Some(ask) = asks.next().await {
                    let (answer, _) = answer(&AppState::default(), &ask.request);
                    ask.answer(answer);
                }
            });
            let post = |token: &'static str| async move {
                let body = r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#;
                let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                    .await
                    .expect("it listens");
                let request = format!(
                    "POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(request.as_bytes()).await.expect("sent");
                let mut answer = String::new();
                stream.read_to_string(&mut answer).await.expect("answered");
                answer
            };
            let refused = post("wrong").await;
            assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
            let answered = post("secret-token-0123").await;
            assert!(answered.starts_with("HTTP/1.1 200 OK"), "{answered}");
            assert!(answered.ends_with(r#"{"id":7,"jsonrpc":"2.0","result":{}}"#), "{answered}");
        });
    }
}
