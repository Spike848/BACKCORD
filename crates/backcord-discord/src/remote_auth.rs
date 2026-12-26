//! Linking an account by QR code, through Discord's remote login gateway, as
//! the login page of Discord's web client does. BACKCORD makes an RSA key and
//! hands Discord its public half. Discord proves it can reach BACKCORD by sending
//! a nonce encrypted to the key, then gives a fingerprint, which the code
//! carries as `https://discord.com/ra/{fingerprint}`. Scanning it with the
//! phone app sends who scanned, and confirming there sends a ticket, which
//! `POST /users/@me/remote-auth/login` trades for the login, encrypted to the
//! key again. The gateway closes the connection after a couple of minutes
//! without a scan, and a new code needs a new connection.
//!
//! Discord may answer the trade with a captcha, as it does from a network or
//! device it doesn't know (a phone's hotspot, say). It spends the ticket as it
//! asks: the same ticket with the solution comes back 404, code 20042
//! ("Invalid remote authentication ticket"), as other clients found
//! (yapfast #281, RustCord #330, DiscordPhoenixPatcher #21). So the solution
//! is kept for a new code instead, and goes with its ticket, which Discord
//! checks after the captcha.

use std::{
    fmt,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use futures_util::{SinkExt, StreamExt};
use rsa::{Oaep, RsaPrivateKey, pkcs8::EncodePublicKey, rand_core::OsRng};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_tungstenite::tungstenite::{
    Message,
    client::IntoClientRequest,
    http::{HeaderValue, header},
};

use crate::{
    api::Api,
    captcha::{self, Captcha},
    client, ready, websocket,
};

const URL: &str = "wss://remote-auth-gateway.discord.gg/?v=2";
/// The key size Discord's web client uses.
const KEY_BITS: usize = 2048;
/// How long the connection may take to open.
const OPENING: Duration = Duration::from_secs(20);
/// How long past the code's time (`timeout_ms`) the connection may stay
/// before it's taken as gone, for Discord's own close to come first.
const CLOSE_SPARE: Duration = Duration::from_secs(10);
/// How long a captcha's solution waits for the next code's ticket: hCaptcha
/// takes one for two minutes after it's made, less a margin for the trade.
const SOLUTION_KEPT: Duration = Duration::from_secs(110);

/// How far linking got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The code to show, as the address the phone app scans.
    Code(String),
    /// Someone scanned it, and their app asks them to confirm.
    Scanned { name: String, avatar: String },
    /// They confirmed, and Discord wants a captcha solved first: the page
    /// with it, to open in the browser. Discord spent the ticket in asking,
    /// so once it's solved a new [`Step::Code`] follows, to scan and confirm
    /// again; its ticket goes with the solution.
    Captcha(String),
}

/// Why linking stopped without a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The gateway closed the connection, as it does a while after the code
    /// shows. A new link shows a new code.
    Expired,
    /// The person said no on their phone.
    Cancelled,
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Stopped::Expired => "The code expired.",
            Stopped::Cancelled => "Linking was cancelled on the phone.",
        })
    }
}

impl std::error::Error for Stopped {}

/// The fingerprint in the link another device's login QR code carries,
/// `https://discord.com/ra/{fingerprint}` (with or without its scheme, on
/// any of Discord's hosts), as Approve a Login takes it pasted: none for
/// any other text.
pub fn fingerprint(link: &str) -> Option<&str> {
    let link = link.trim();
    let link = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let (host, path) = link.split_once('/')?;
    let discord = matches!(
        host,
        "discord.com" | "www.discord.com" | "ptb.discord.com" | "canary.discord.com"
    );
    let rest = path.strip_prefix("ra/").filter(|_| discord)?;
    let fingerprint = rest
        .split(['?', '#', '/'])
        .next()
        .filter(|found| found.len() >= 16)?;
    fingerprint
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        .then_some(fingerprint)
}

/// Links an account: tells `step` what to show as it goes, and returns the
/// login once the person confirms on their phone. Errors are [`Stopped`]
/// when the code expired or the person said no.
///
/// Discord spends a ticket it answers with a captcha: traded again with the
/// solution, it's refused as invalid (20042), so the solution waits for a
/// new code instead, whose ticket goes with it. Each captcha asks for one
/// more scan, up to [`captcha::TRIES`] of them.
pub async fn link(mut step: impl FnMut(Step)) -> Result<String> {
    // One client for the whole link, whose connection to the API is open
    // by the time a ticket comes: the trade goes at once.
    let api = Api::anonymous()?;
    api.learn_build_number().await;
    let mut solved: Option<Solved> = None;
    for shown in 0..=captcha::TRIES {
        match code(&api, solved.take(), shown < captcha::TRIES, &mut step).await? {
            Ended::Login(login) => return Ok(login),
            Ended::Captcha(next) => {
                tracing::info!(
                    "Discord spent the QR code's ticket on a captcha; a new code takes its solution"
                );
                solved = Some(next);
            }
        }
    }
    bail!("Discord didn't take the captcha. Try again.")
}

/// A captcha solved for a ticket Discord already spent, for the next code's.
struct Solved {
    captcha: Captcha,
    solution: String,
    at: Instant,
}

impl Solved {
    /// What the next trade carries: nothing once hCaptcha no longer takes
    /// the solution, when Discord would only ask again.
    fn fresh(&self) -> Option<(&Captcha, &str)> {
        (self.at.elapsed() < SOLUTION_KEPT).then_some((&self.captcha, self.solution.as_str()))
    }
}

/// How one code ended, short of an error.
enum Ended {
    Login(String),
    /// Discord asked for a captcha for its ticket, and this is the solution,
    /// for the next code's.
    Captcha(Solved),
}

/// Shows one code until it gives a login or Discord's captcha spends its
/// ticket. `solved` goes with its ticket; with `ask` false, a captcha isn't
/// shown again.
async fn code(
    api: &Api,
    solved: Option<Solved>,
    ask: bool,
    step: &mut impl FnMut(Step),
) -> Result<Ended> {
    let key = tokio::task::spawn_blocking(|| RsaPrivateKey::new(&mut OsRng, KEY_BITS))
        .await?
        .context("could not make a key to link with")?;
    let public = key
        .to_public_key()
        .to_public_key_der()
        .context("could not encode the key to link with")?;
    let url = match client::test_server() {
        Some(server) => {
            let server = server
                .replacen("https://", "wss://", 1)
                .replacen("http://", "ws://", 1);
            format!("{server}/remote-auth/?v=2")
        }
        None => URL.to_owned(),
    };
    let mut request = url.into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_str(&client::user_agent())?,
    );
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://discord.com"),
    );
    let opening = websocket::connect(request, websocket::LINKING_MESSAGE);
    let (mut socket, _) = tokio::time::timeout(OPENING, opening)
        .await
        .context("Can't reach Discord's login service.")?
        .context("Can't reach Discord's login service.")?;
    // The code carries the key's fingerprint: one that isn't wasn't made
    // for this key, and the login it would give couldn't be read.
    let fingerprint = URL_SAFE_NO_PAD.encode(Sha256::digest(public.as_bytes()));
    let mut heartbeat = tokio::time::interval(Duration::from_secs(40));
    heartbeat.tick().await;
    // A heartbeat unanswered by the next one: the connection is gone
    // without a word (a network that dropped), as Discord's client tells.
    let mut unanswered = false;
    // Past the time Discord gives the code (`timeout_ms`), with a little
    // spare, the code is over even if no close came.
    let deadline = tokio::time::sleep(Duration::from_secs(600));
    tokio::pin!(deadline);
    loop {
        let message = tokio::select! {
            _ = heartbeat.tick() => {
                if std::mem::replace(&mut unanswered, true) {
                    tracing::warn!("Discord's login service stopped answering the QR code's heartbeats");
                    return Err(Stopped::Expired.into());
                }
                socket.send(text(json!({"op": "heartbeat"}))).await?;
                continue;
            }
            () = &mut deadline => {
                tracing::warn!("the QR code's time ran out without Discord closing it");
                return Err(Stopped::Expired.into());
            }
            message = socket.next() => message,
        };
        let message = match message {
            Some(Ok(Message::Text(message))) => message,
            Some(Ok(Message::Close(frame))) => {
                tracing::warn!(
                    ?frame,
                    "Discord's login service closed the QR code's connection"
                );
                return Err(Stopped::Expired.into());
            }
            None => {
                tracing::warn!("Discord's login service ended the QR code's connection");
                return Err(Stopped::Expired.into());
            }
            Some(Ok(_)) => continue,
            Some(Err(error)) => {
                tracing::warn!(%error, "Discord's login service dropped the connection");
                return Err(Stopped::Expired.into());
            }
        };
        let message: Value = serde_json::from_str(&message)
            .context("could not understand Discord's login service")?;
        let op = message["op"].as_str().unwrap_or_default();
        tracing::info!(op, "Discord's login service");
        match op {
            "heartbeat_ack" => unanswered = false,
            "hello" => {
                if let Some(interval) = message["heartbeat_interval"].as_u64() {
                    let interval = Duration::from_millis(interval.max(1_000));
                    heartbeat =
                        tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
                }
                if let Some(timeout) = message["timeout_ms"].as_u64() {
                    let spare = Duration::from_millis(timeout.max(1_000)) + CLOSE_SPARE;
                    deadline.as_mut().reset(tokio::time::Instant::now() + spare);
                }
                let init =
                    json!({"op": "init", "encoded_public_key": STANDARD.encode(public.as_bytes())});
                socket.send(text(init)).await?;
            }
            "nonce_proof" => {
                let nonce = decrypt(&key, &message["encrypted_nonce"])?;
                let proof = URL_SAFE_NO_PAD.encode(Sha256::digest(&nonce));
                socket
                    .send(text(json!({"op": "nonce_proof", "proof": proof})))
                    .await?;
            }
            "pending_remote_init" => {
                let sent = message["fingerprint"]
                    .as_str()
                    .context("Discord's login service sent no code")?;
                if sent != fingerprint {
                    tracing::warn!("Discord's login service sent a code for another key");
                    return Err(Stopped::Expired.into());
                }
                step(Step::Code(format!("https://discord.com/ra/{fingerprint}")));
            }
            "pending_ticket" => {
                let payload = decrypt(&key, &message["encrypted_user_payload"])?;
                step(scanned(&String::from_utf8_lossy(&payload)));
            }
            "pending_login" => {
                let ticket = message["ticket"]
                    .as_str()
                    .context("Discord's login service sent no ticket")?;
                let carried = solved.as_ref().and_then(|solved| {
                    let fresh = solved.fresh();
                    if fresh.is_none() {
                        tracing::info!("the captcha's solution is too old to send with the ticket");
                    }
                    fresh
                });
                // Once: Discord takes a ticket once, whatever it answers.
                let traded = api.remote_auth_login(ticket, carried).await;
                let _ = socket.close(None).await;
                let error = match traded {
                    Ok(encrypted) => {
                        return login(&key, &Value::String(encrypted)).map(Ended::Login);
                    }
                    Err(error) => error,
                };
                let Some(captcha) = error.downcast_ref::<Captcha>().cloned() else {
                    return Err(error);
                };
                if !ask {
                    bail!("Discord didn't take the captcha. Try again.");
                }
                let page = captcha::Page::serve(&captcha).await?;
                step(Step::Captcha(page.url.clone()));
                let solution = page.solution().await?;
                return Ok(Ended::Captcha(Solved {
                    captcha,
                    solution,
                    at: Instant::now(),
                }));
            }
            // The first version of the protocol sent the login itself.
            "pending_finish" => {
                let _ = socket.close(None).await;
                return login(&key, &message["encrypted_token"]).map(Ended::Login);
            }
            "cancel" => return Err(Stopped::Cancelled.into()),
            _ => {}
        }
    }
}

fn text(value: Value) -> Message {
    Message::Text(value.to_string().into())
}

/// Something Discord encrypted to the key, from base64.
fn decrypt(key: &RsaPrivateKey, encrypted: &Value) -> Result<Vec<u8>> {
    let encrypted = STANDARD
        .decode(
            encrypted
                .as_str()
                .context("Discord's login service sent nothing to read")?,
        )
        .context("could not read Discord's login service")?;
    key.decrypt(Oaep::new::<Sha256>(), &encrypted)
        .map_err(|_| anyhow!("could not read what Discord's login service sent"))
}

fn login(key: &RsaPrivateKey, encrypted: &Value) -> Result<String> {
    let token = String::from_utf8(decrypt(key, encrypted)?)
        .context("Discord's login service sent a login BACKCORD can't read")?;
    if token.is_empty() || token.contains(char::is_whitespace) {
        bail!("Discord's login service sent a login BACKCORD can't read");
    }
    Ok(token)
}

/// Who scanned, from `id:discriminator:avatar:username`.
fn scanned(payload: &str) -> Step {
    let mut parts = payload.splitn(4, ':');
    let id = parts.next().unwrap_or_default();
    let _discriminator = parts.next();
    let avatar = parts.next().filter(|hash| !hash.is_empty() && *hash != "0");
    let name = parts.next().unwrap_or_default().to_owned();
    Step::Scanned {
        name,
        avatar: ready::avatar(id, avatar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_link_gives_its_fingerprint() {
        let print = "AbCdEf0123456789_-xyzQRS";
        for link in [
            format!("https://discord.com/ra/{print}"),
            format!("  discord.com/ra/{print}/ "),
            format!("http://canary.discord.com/ra/{print}?utm=x"),
        ] {
            assert_eq!(fingerprint(&link), Some(print), "{link}");
        }
        for link in [
            format!("https://evil.example/ra/{print}"),
            format!("https://discord.com/invite/{print}"),
            "https://discord.com/ra/short".to_owned(),
            format!("https://discord.com/ra/{print}!"),
            print.to_owned(),
        ] {
            assert_eq!(fingerprint(&link), None, "{link}");
        }
    }

    #[test]
    fn reads_who_scanned() {
        assert_eq!(
            scanned("1400000000000000001:0:alice1:alice"),
            Step::Scanned {
                name: "alice".into(),
                avatar: ready::avatar("1400000000000000001", Some("alice1")),
            }
        );
        let Step::Scanned { avatar, .. } = scanned("1400000000000000001:0::bob:by") else {
            unreachable!()
        };
        assert_eq!(avatar, ready::avatar("1400000000000000001", None));
    }

    #[test]
    fn a_solved_captcha_goes_with_the_next_ticket_only_while_hcaptcha_takes_it() {
        let captcha = Captcha {
            sitekey: "site".into(),
            rqdata: None,
            rqtoken: Some("token".into()),
            session_id: None,
        };
        let solved = Solved {
            captcha: captcha.clone(),
            solution: "solved".into(),
            at: Instant::now(),
        };
        assert_eq!(solved.fresh(), Some((&captcha, "solved")));
        let Some(made) = Instant::now().checked_sub(SOLUTION_KEPT + Duration::from_secs(1)) else {
            return;
        };
        let stale = Solved { at: made, ..solved };
        assert_eq!(stale.fresh(), None);
    }

    #[test]
    fn decrypts_what_discord_encrypted_to_the_key() {
        let key = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
        let sealed = key
            .to_public_key()
            .encrypt(&mut OsRng, Oaep::new::<Sha256>(), b"backcord-token")
            .unwrap();
        let sealed = Value::String(STANDARD.encode(sealed));
        assert_eq!(login(&key, &sealed).unwrap(), "backcord-token");
        assert!(decrypt(&key, &Value::String("not base64!".into())).is_err());
    }
}
