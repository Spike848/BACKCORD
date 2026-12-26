//! OBS Remote Control, in Plugins: asks OBS Studio on this PC, through its
//! obs-websocket (version 5, OBS 28 and later), to start or stop recording
//! and streaming or to show another scene. Each ask opens the socket on
//! 127.0.0.1, signs in with the password set in OBS (Tools › WebSocket
//! Server Settings) and closes it again; nothing goes past this PC.

use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{
        Message, client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig,
    },
};

/// obs-websocket's port unless set otherwise.
pub const DEFAULT_PORT: u16 = 4455;
/// How long an ask may take, from connecting to the answer.
const TIMEOUT: Duration = Duration::from_secs(6);
/// The most one message of OBS's may be: each answer to what's asked is a few
/// names and numbers. Another program could be at its port.
const LARGEST: usize = 1024 * 1024;

/// What OBS is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Its version and the scene it shows, to check the connection.
    Status,
    ToggleRecord,
    ToggleStream,
    StartRecord,
    StopRecord,
    StartStream,
    StopStream,
    /// Show the scene with this name.
    Scene(String),
}

impl Ask {
    /// obs-websocket's request and its data.
    fn request(&self) -> (&'static str, Value) {
        match self {
            Ask::Status => ("GetCurrentProgramScene", json!({})),
            Ask::ToggleRecord => ("ToggleRecord", json!({})),
            Ask::ToggleStream => ("ToggleStream", json!({})),
            Ask::StartRecord => ("StartRecord", json!({})),
            Ask::StopRecord => ("StopRecord", json!({})),
            Ask::StartStream => ("StartStream", json!({})),
            Ask::StopStream => ("StopStream", json!({})),
            Ask::Scene(name) => ("SetCurrentProgramScene", json!({ "sceneName": name })),
        }
    }
}

/// obs-websocket's sign-in answer to its challenge:
/// base64(sha256(base64(sha256(password + salt)) + challenge)).
pub fn authentication(password: &str, salt: &str, challenge: &str) -> String {
    let base64 = base64::engine::general_purpose::STANDARD;
    let secret = base64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    base64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// Asks OBS at 127.0.0.1:`port`; what it answered, in English.
pub async fn ask(port: u16, password: String, ask: Ask) -> Result<String, String> {
    tokio::time::timeout(TIMEOUT, talk(port, &password, &ask))
        .await
        .unwrap_or_else(|_| Err("OBS didn't answer in time.".into()))
}

async fn talk(port: u16, password: &str, ask: &Ask) -> Result<String, String> {
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| format!("OBS isn't listening on port {port}: is its WebSocket server on?"))?;
    let mut request = format!("ws://127.0.0.1:{port}")
        .into_client_request()
        .map_err(|error| error.to_string())?;
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static("obswebsocket.json"),
    );
    let limits = WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    let (mut socket, _) = client_async_with_config(request, stream, Some(limits))
        .await
        .map_err(|error| error.to_string())?;
    let hello = next(&mut socket, 0).await?;
    let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
    if let Some(auth) = hello.get("authentication") {
        if password.is_empty() {
            return Err("OBS asks for a password: set it in the plug-in's settings.".into());
        }
        let field = |key: &str| auth.get(key).and_then(Value::as_str).unwrap_or_default();
        identify["authentication"] =
            json!(authentication(password, field("salt"), field("challenge")));
    }
    send(&mut socket, 1, identify).await?;
    next(&mut socket, 2)
        .await
        .map_err(|_| "OBS refused the password.".to_owned())?;
    let (kind, data) = ask.request();
    send(
        &mut socket,
        6,
        json!({ "requestType": kind, "requestId": "backcord", "requestData": data }),
    )
    .await?;
    let answer = next(&mut socket, 7).await?;
    let _ = socket.close(None).await;
    let status = &answer["requestStatus"];
    if status["result"].as_bool() != Some(true) {
        let comment = status["comment"].as_str().unwrap_or_default();
        return Err(if comment.is_empty() {
            format!("OBS couldn't do it (code {}).", status["code"])
        } else {
            format!("OBS couldn't do it: {comment}")
        });
    }
    let data = &answer["responseData"];
    Ok(match ask {
        Ask::Status => format!(
            "Connected. OBS shows the scene {}.",
            data["currentProgramSceneName"]
                .as_str()
                .or_else(|| data["sceneName"].as_str())
                .unwrap_or("?")
        ),
        Ask::ToggleRecord | Ask::ToggleStream => {
            if data["outputActive"].as_bool() == Some(true) {
                "Started.".to_owned()
            } else {
                "Stopped.".to_owned()
            }
        }
        Ask::StartRecord | Ask::StartStream => "Started.".to_owned(),
        Ask::StopRecord | Ask::StopStream => "Stopped.".to_owned(),
        Ask::Scene(name) => format!("OBS shows the scene {name}."),
    })
}

type Socket = tokio_tungstenite::WebSocketStream<TcpStream>;

async fn send(socket: &mut Socket, op: u8, data: Value) -> Result<(), String> {
    socket
        .send(Message::text(json!({ "op": op, "d": data }).to_string()))
        .await
        .map_err(|error| error.to_string())
}

/// The next message with the opcode `op`, its data; one that closes the
/// socket is an error.
async fn next(socket: &mut Socket, op: u64) -> Result<Value, String> {
    while let Some(message) = socket.next().await {
        match message.map_err(|error| error.to_string())? {
            Message::Text(text) => {
                let value: Value =
                    serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
                if value["op"].as_u64() == Some(op) {
                    return Ok(value["d"].clone());
                }
            }
            Message::Close(frame) => {
                let why = frame
                    .map(|frame| frame.reason.to_string())
                    .unwrap_or_default();
                return Err(if why.is_empty() {
                    "OBS closed the connection.".into()
                } else {
                    format!("OBS closed the connection: {why}")
                });
            }
            _ => {}
        }
    }
    Err("OBS closed the connection.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_in_as_obs_websocket_documents() {
        assert_eq!(
            authentication(
                "supersecretpassword",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
            ),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// OBS at a free port, which greets with `hello` and answers what's asked
    /// with the scene "Game".
    #[expect(
        clippy::result_large_err,
        reason = "the size of tungstenite's callback"
    )]
    async fn fake_obs(hello: String) -> u16 {
        use tokio_tungstenite::{
            accept_hdr_async,
            tungstenite::handshake::server::{Request, Response},
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_hdr_async(stream, |_: &Request, mut answer: Response| {
                answer.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    HeaderValue::from_static("obswebsocket.json"),
                );
                Ok(answer)
            })
            .await
            .unwrap();
            let scene = json!({"op": 7, "d": {
                "requestStatus": {"result": true},
                "responseData": {"currentProgramSceneName": "Game"},
            }});
            for answer in [
                hello,
                json!({"op": 2, "d": {}}).to_string(),
                scene.to_string(),
            ] {
                // Whoever asked goes when it takes no more.
                if socket.send(Message::text(answer)).await.is_err() {
                    return;
                }
                if !matches!(socket.next().await, Some(Ok(_))) {
                    return;
                }
            }
        });
        port
    }

    #[tokio::test]
    async fn obs_answers_and_one_without_end_is_left() {
        let hello = json!({"op": 0, "d": {"rpcVersion": 1}}).to_string();
        let port = fake_obs(hello).await;
        assert_eq!(
            ask(port, String::new(), Ask::Status).await,
            Ok("Connected. OBS shows the scene Game.".to_owned())
        );

        let port = fake_obs("x".repeat(LARGEST + 1)).await;
        let error = ask(port, String::new(), Ask::Status).await.unwrap_err();
        assert!(error.contains("too long"), "{error}");
    }

    #[test]
    fn a_scene_asks_for_its_name() {
        let (kind, data) = Ask::Scene("Game".into()).request();
        assert_eq!(kind, "SetCurrentProgramScene");
        assert_eq!(data["sceneName"], "Game");
    }
}
