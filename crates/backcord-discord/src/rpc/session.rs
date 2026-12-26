//! One RPC client's commands, over IPC or WebSocket: Rich Presence and
//! its invites for any application, the links of discord.com's own pages,
//! and the call for an application the person authorized. Commands and
//! payloads: https://docs.discord.food/topics/rpc.

use std::sync::Arc;

use anyhow::{Context as _, ensure};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};

use super::{
    Assets, Incoming, KEPT_IMAGES, Shared, Transport, WAIT, asset_lookup, external_lookup,
    normalize, snowflake, stream_deck, voice, web_address,
};

/// Stream Deck: how long the servers' soundboard sounds are waited for.
const SOUNDS_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
use crate::{
    rpc_access::{self, Inviter},
    service::{Live, RpcAsk, RpcVoice, Snapshot},
};

/// What a client may ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// One of discord.com's pages: only to open its links here.
    Browser,
    /// A program on this computer, or a site its application names, which
    /// may little until it authenticated ([`stranger`]).
    App,
}

/// Why a command failed, with RPC's error code.
pub(super) struct Refusal {
    code: u32,
    message: String,
}

impl Refusal {
    fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<anyhow::Error> for Refusal {
    fn from(error: anyhow::Error) -> Self {
        Self::new(4000, error.to_string())
    }
}

/// Whether a client is a web page that isn't Discord's and hasn't
/// authenticated: any application can name any site in its `rpc_origins`,
/// so it isn't told whose account this is, nor who asks to join its game,
/// and sets no activity.
fn stranger(page: Option<&str>, authenticated: bool) -> bool {
    !authenticated && page.is_some_and(|page| !super::web::discord_origin(page))
}

/// The user READY names: the account's, or for a [`stranger`] nobody's, of
/// the same shape, so a page that reads it goes on.
fn ready_user(stranger: bool, id: Option<&str>, name: Option<&str>) -> Value {
    let (id, name) = if stranger {
        (Some("0"), Some("user"))
    } else {
        (id, name)
    };
    json!({"id": id, "username": name, "discriminator": "0", "avatar": null, "bot": false})
}

const INVALID_COMMAND: u32 = 4002;
const INVALID_EVENT: u32 = 4004;
const INVALID_GUILD: u32 = 4003;
const INVALID_CHANNEL: u32 = 4005;
const INVALID_PERMISSIONS: u32 = 4006;
const INVALID_CLIENTID: u32 = 4007;
const INVALID_TOKEN: u32 = 4009;
const INVALID_USER: u32 = 4010;
const INVALID_INVITE: u32 = 4011;
const INVALID_GUILD_TEMPLATE: u32 = 4017;
const OAUTH2_ERROR: u32 = 5000;
/// What a program hears when BACKCORD drops a question unanswered.
const CLOSED: &str = "The question was closed";
const SELECT_CHANNEL_TIMED_OUT: u32 = 5001;
const SELECT_VOICE_FORCE_REQUIRED: u32 = 5003;
const NO_ELIGIBLE_ACTIVITY: u32 = 5006;

/// The scopes that let an application read the call, and change it.
const VOICE_READ: [&str; 2] = ["rpc", "rpc.voice.read"];
const VOICE_WRITE: [&str; 2] = ["rpc", "rpc.voice.write"];

type Answer = oneshot::Receiver<Result<String, String>>;

pub(super) struct Session {
    context: Shared,
    id: u64,
    access: Access,
    /// The application, by its id, and its name.
    client: Option<String>,
    name: String,
    /// The web page it is, by its origin; none for a program.
    page: Option<String>,
    /// Whether it authenticated, and what its token allows.
    authenticated: bool,
    scopes: Vec<String>,
    assets: Option<Assets>,
    images: Assets,
    /// The game's party, and whether others may join it.
    party: Option<String>,
    joinable: bool,
    /// The events subscribed to, with the channel some name.
    subscribed: Vec<(String, Option<String>)>,
    /// The call as last told, to tell only what changed.
    seen: voice::Seen,
    /// Events of the call found while subscribing to another, not sent yet.
    pending: Vec<Value>,
    live: Option<broadcast::Receiver<Live>>,
    /// The join secrets of invites accepted in the window, while subscribed
    /// to ACTIVITY_JOIN.
    joins: Option<mpsc::UnboundedReceiver<String>>,
    /// An authorization waiting for the person, with its command's nonce.
    authorizing: Option<(Value, Answer)>,
    /// An invite waiting for the person to let the application send them:
    /// its command's nonce and whom it's for.
    inviting: Option<(Value, Answer)>,
}

impl Session {
    pub(super) fn new(
        context: Shared,
        id: u64,
        access: Access,
        client: Option<String>,
        name: String,
        page: Option<String>,
    ) -> Self {
        Self {
            context,
            id,
            access,
            client,
            name,
            page,
            authenticated: false,
            scopes: Vec::new(),
            assets: None,
            images: Assets::new(),
            party: None,
            joinable: false,
            subscribed: Vec::new(),
            seen: voice::Seen::default(),
            pending: Vec::new(),
            live: None,
            joins: None,
            authorizing: None,
            inviting: None,
        }
    }

    pub(super) async fn run(mut self, mut transport: impl Transport) -> anyhow::Result<()> {
        let user = {
            let snapshot = self.context.snapshots.borrow();
            ensure!(
                snapshot.status == crate::service::Status::Online,
                "Discord is not connected"
            );
            ready_user(
                self.stranger(),
                snapshot.user_id.as_deref(),
                snapshot.account.as_ref().map(|a| a.name.as_str()),
            )
        };
        transport
            .send(&json!({"cmd":"DISPATCH", "evt":"READY", "nonce":null,
                "data":{"v":1,"config":{"cdn_host":"cdn.discordapp.com","api_endpoint":"//discord.com/api","environment":"production"},"user":user}}))
            .await?;
        let connected = rpc_access::Connected::new(self.name.clone(), self.page.clone());
        let mut snapshots = self.context.snapshots.clone();
        let mut voice = self.context.bridge.voice.subscribe();
        loop {
            let watching = self.watches_voice();
            let out: Vec<Value> = tokio::select! {
                // Settings' Disconnect.
                () = connected.cut() => return Ok(()),
                incoming = transport.next() => match incoming? {
                    Incoming::Closed => return Ok(()),
                    Incoming::Nothing => continue,
                    Incoming::Ping(payload) => {
                        transport.pong(&payload).await?;
                        continue;
                    }
                    Incoming::Command(payload) => {
                        let packet: Value = serde_json::from_slice(&payload)?;
                        drop(payload);
                        let answer = self.command(&packet).await;
                        let mut out = std::mem::take(&mut self.pending);
                        out.extend(answer);
                        out
                    }
                },
                result = snapshots.changed(), if watching => {
                    result?;
                    self.voice_events(&snapshots, &voice)
                }
                result = voice.changed(), if watching => {
                    result?;
                    self.voice_events(&snapshots, &voice)
                }
                event = next_live(&mut self.live) => self.join_request(&event).into_iter().collect(),
                Some(secret) = next_join(&mut self.joins) => vec![
                    json!({"cmd":"DISPATCH","evt":"ACTIVITY_JOIN","nonce":null,"data":{"secret":secret}}),
                ],
                (nonce, answer) = answered(&mut self.authorizing) => {
                    self.authorizing = None;
                    vec![match answer {
                        Ok(code) => json!({"cmd":"AUTHORIZE","nonce":nonce,"evt":null,"data":{"code":code}}),
                        Err(message) => json!({"cmd":"AUTHORIZE","nonce":nonce,"evt":"ERROR",
                            "data":{"code":OAUTH2_ERROR,"message":message}}),
                    }]
                }
                (asked, answer) = answered(&mut self.inviting) => {
                    self.inviting = None;
                    let result = match answer {
                        Ok(_) => self.send_invite(asked["user_id"].as_str().unwrap_or_default()).await,
                        Err(message) => Err(Refusal::new(INVALID_PERMISSIONS, message)),
                    };
                    vec![reply("SEND_ACTIVITY_JOIN_INVITE", &asked["nonce"], result)]
                }
            };
            for value in &out {
                transport.send(value).await?;
            }
        }
    }

    fn watches_voice(&self) -> bool {
        self.subscribed
            .iter()
            .any(|(event, _)| !event.starts_with("ACTIVITY_"))
    }

    fn voice_events(
        &mut self,
        snapshots: &tokio::sync::watch::Receiver<Arc<Snapshot>>,
        voice: &tokio::sync::watch::Receiver<RpcVoice>,
    ) -> Vec<Value> {
        let snapshot = snapshots.borrow().clone();
        let call = voice.borrow().clone();
        self.seen.changes(&snapshot, &call, &self.subscribed)
    }

    /// A command's answer; none for an authorization, or an application's
    /// first invite, answered once the person decides.
    async fn command(&mut self, packet: &Value) -> Option<Value> {
        let cmd = packet["cmd"].as_str().unwrap_or_default();
        let nonce = &packet["nonce"];
        let args = &packet["args"];
        let result = match (self.access, cmd) {
            (Access::Browser, "INVITE_BROWSER") => self.invite_browser(args).await,
            (Access::Browser, "GUILD_TEMPLATE_BROWSER") => self.template_browser(args).await,
            (Access::Browser, "DEEP_LINK") => self.deep_link(args),
            (Access::Browser, _) => Err(Refusal::new(
                INVALID_PERMISSIONS,
                format!("{cmd} isn't allowed from this page"),
            )),
            (Access::App, "SET_ACTIVITY") => match self.known() {
                Ok(()) => self.set_activity(args).await,
                Err(refusal) => Err(refusal),
            },
            (Access::App, "AUTHORIZE") => match self.authorize(args) {
                Ok(answer) => {
                    self.authorizing = Some((nonce.clone(), answer));
                    return None;
                }
                Err(refusal) => Err(refusal),
            },
            (Access::App, "AUTHENTICATE") => self.authenticate(args).await,
            (Access::App, "SUBSCRIBE") => self.subscribe(&packet["evt"], args, true),
            (Access::App, "UNSUBSCRIBE") => self.subscribe(&packet["evt"], args, false),
            (Access::App, "GET_SELECTED_VOICE_CHANNEL") => self.may(&VOICE_READ).map(|()| {
                let snapshot = self.context.snapshots.borrow().clone();
                voice::own_channel(&snapshot)
                    .and_then(|channel| voice::channel(&snapshot, channel))
                    .unwrap_or(Value::Null)
            }),
            (Access::App, "GET_CHANNEL") => self.may(&["rpc"]).and_then(|()| {
                let snapshot = self.context.snapshots.borrow().clone();
                args["channel_id"]
                    .as_str()
                    .and_then(|channel| voice::channel(&snapshot, channel))
                    .ok_or_else(|| Refusal::new(INVALID_CHANNEL, "Invalid channel id"))
            }),
            (Access::App, "SELECT_VOICE_CHANNEL") => self.select_voice(args).await,
            (Access::App, "GET_VOICE_SETTINGS") => self
                .may(&VOICE_READ)
                .map(|()| voice::settings(&self.context.bridge.voice.borrow())),
            (Access::App, "SET_VOICE_SETTINGS") => self.set_voice(args),
            (Access::App, "SEND_ACTIVITY_JOIN_INVITE") => match self.invite(args, nonce).await {
                Ok(true) => Ok(Value::Null),
                Ok(false) => return None,
                Err(refusal) => Err(refusal),
            },
            (Access::App, "CLOSE_ACTIVITY_JOIN_REQUEST") => args["user_id"]
                .as_str()
                .filter(|user| snowflake(user))
                .map(|_| Value::Null)
                .ok_or_else(|| Refusal::new(INVALID_USER, "Invalid user id")),
            // Stream Deck: what Elgato's plugin asks besides.
            (Access::App, "GET_GUILDS") if stream_deck::on() => self
                .may(&["rpc"])
                .map(|()| stream_deck::guilds(&self.context.snapshots.borrow())),
            (Access::App, "GET_GUILD") if stream_deck::on() => self.may(&["rpc"]).and_then(|()| {
                args["guild_id"]
                    .as_str()
                    .and_then(|guild| {
                        stream_deck::guild_of(&self.context.snapshots.borrow(), guild)
                    })
                    .ok_or_else(|| Refusal::new(INVALID_GUILD, "Invalid guild id"))
            }),
            (Access::App, "GET_CHANNELS") if stream_deck::on() => {
                self.may(&["rpc"]).and_then(|()| {
                    args["guild_id"]
                        .as_str()
                        .and_then(|guild| {
                            stream_deck::channels(&self.context.snapshots.borrow(), guild)
                        })
                        .ok_or_else(|| Refusal::new(INVALID_GUILD, "Invalid guild id"))
                })
            }
            (Access::App, "SELECT_TEXT_CHANNEL") if stream_deck::on() => self.select_text(args),
            (Access::App, "GET_SOUNDBOARD_SOUNDS") if stream_deck::on() => self.deck_sounds().await,
            (Access::App, "PLAY_SOUNDBOARD_SOUND") if stream_deck::on() => {
                self.deck_play(args).await
            }
            _ => Err(Refusal::new(
                INVALID_COMMAND,
                format!("BACKCORD doesn't support {cmd}"),
            )),
        };
        Some(reply(cmd, nonce, result))
    }

    fn stranger(&self) -> bool {
        stranger(self.page.as_deref(), self.authenticated)
    }

    /// Refuses a [`stranger`].
    fn known(&self) -> Result<(), Refusal> {
        if self.stranger() {
            return Err(Refusal::new(
                INVALID_PERMISSIONS,
                "A web page must authenticate first",
            ));
        }
        Ok(())
    }

    /// Whether the client authenticated with one of these scopes.
    fn may(&self, any: &[&str]) -> Result<(), Refusal> {
        if self
            .scopes
            .iter()
            .any(|scope| any.contains(&scope.as_str()))
        {
            Ok(())
        } else {
            Err(Refusal::new(
                INVALID_PERMISSIONS,
                "Not authenticated or invalid scope",
            ))
        }
    }

    fn online(&self) -> Result<(), Refusal> {
        if self.context.snapshots.borrow().status == crate::service::Status::Online {
            Ok(())
        } else {
            Err(Refusal::new(4000, "Discord is not connected"))
        }
    }

    async fn invite_browser(&self, args: &Value) -> Result<Value, Refusal> {
        self.online()?;
        let code = args["code"]
            .as_str()
            .filter(|code| crate::invite::valid(code))
            .ok_or_else(|| Refusal::new(INVALID_INVITE, "Invalid invite id"))?;
        let invite = tokio::time::timeout(WAIT, self.context.api.resolve_invite(code, None))
            .await
            .map_err(|_| Refusal::new(INVALID_INVITE, "Invalid invite id"))?
            .map_err(|_| Refusal::new(INVALID_INVITE, "Invalid invite id"))?;
        self.context.bridge.ask(RpcAsk::OpenLink(format!(
            "https://discord.com/invite/{code}"
        )));
        Ok(json!({"invite": invite, "code": code}))
    }

    async fn template_browser(&self, args: &Value) -> Result<Value, Refusal> {
        self.online()?;
        let code = args["code"]
            .as_str()
            .filter(|code| crate::guild_template::code(code))
            .ok_or_else(|| Refusal::new(INVALID_GUILD_TEMPLATE, "Invalid guild template id"))?;
        let template = tokio::time::timeout(WAIT, self.context.api.guild_template(code))
            .await
            .map_err(|_| Refusal::new(INVALID_GUILD_TEMPLATE, "Invalid guild template id"))?
            .map_err(|_| Refusal::new(INVALID_GUILD_TEMPLATE, "Invalid guild template id"))?;
        self.context.bridge.ask(RpcAsk::OpenLink(format!(
            "https://discord.com/template/{code}"
        )));
        Ok(json!({"guildTemplate": template, "code": code}))
    }

    /// A channel or message on discord.com, opened here; other deep links
    /// are for Discord's own screens.
    fn deep_link(&self, args: &Value) -> Result<Value, Refusal> {
        self.online()?;
        let params = &args["params"];
        let id = |key: &str| params[key].as_str().filter(|id| snowflake(id));
        let link = match (args["type"].as_str(), id("channelId")) {
            (Some("CHANNEL"), Some(channel)) => {
                let guild = id("guildId").unwrap_or("@me");
                match id("messageId") {
                    Some(message) => {
                        format!("https://discord.com/channels/{guild}/{channel}/{message}")
                    }
                    None => format!("https://discord.com/channels/{guild}/{channel}"),
                }
            }
            _ => {
                return Err(Refusal::new(4000, "BACKCORD opens only channel deep links"));
            }
        };
        self.context.bridge.ask(RpcAsk::OpenLink(link));
        Ok(Value::Null)
    }

    async fn set_activity(&mut self, args: &Value) -> Result<Value, Refusal> {
        let client = self.client.clone().unwrap_or_default();
        let result = async {
            ensure!(
                args["pid"].as_u64().is_some_and(|pid| pid > 0),
                "pid must be a positive integer"
            );
            ensure!(
                args.get("activity").is_some(),
                "activity is required (null clears it)"
            );
            if args["activity"].is_null() {
                return Ok(None);
            }
            let pictures = &args["activity"]["assets"];
            let (shown, keys): (Vec<&str>, Vec<&str>) = ["large_image", "small_image"]
                .iter()
                .filter_map(|key| pictures[key].as_str())
                .partition(|image| web_address(image, 512));
            let addresses: Vec<&str> = shown
                .iter()
                .copied()
                .filter(|address| !self.images.contains_key(*address))
                .collect();
            if self.assets.is_none() && !keys.is_empty() {
                let response =
                    tokio::time::timeout(WAIT, self.context.api.rpc_assets(&client)).await??;
                self.assets = Some(asset_lookup(&response)?);
            }
            if !addresses.is_empty() {
                // As the desktop client does, Discord's media proxy takes them.
                let response = tokio::time::timeout(
                    WAIT,
                    self.context.api.rpc_external_assets(&client, &addresses),
                )
                .await??;
                // Full, the others go: those this activity shows, already
                // kept and so not asked again, stay.
                if self.images.len() + addresses.len() > KEPT_IMAGES {
                    self.images
                        .retain(|address, _| shown.contains(&address.as_str()));
                }
                self.images.extend(external_lookup(&response)?);
            }
            normalize(
                &args["activity"],
                &client,
                &self.name,
                self.assets.as_ref(),
                &self.images,
            )
            .map(|value| Some(Arc::new(value)))
        }
        .await?;
        self.party = result
            .as_ref()
            .and_then(|activity| activity["party"]["id"].as_str())
            .map(str::to_owned);
        self.joinable = result
            .as_ref()
            .is_some_and(|activity| activity["secrets"]["join"].is_string());
        // Bound queued updates even when games publish very frequently.
        self.context
            .updates
            .send((self.id, result.clone()))
            .await
            .context("Discord RPC stopped")?;
        Ok(result.map_or(Value::Null, |value| (*value).clone()))
    }

    /// Asks the person to authorize the application, in the dialog of an
    /// authorization link; the code comes once they decide.
    fn authorize(&self, args: &Value) -> Result<Answer, Refusal> {
        if self.authorizing.is_some() {
            return Err(Refusal::new(
                OAUTH2_ERROR,
                "An authorization is already open",
            ));
        }
        self.online()?;
        let client = self.client.as_deref().unwrap_or_default();
        if args["client_id"].as_str() != Some(client) {
            return Err(Refusal::new(INVALID_CLIENTID, "Invalid client id"));
        }
        let scopes: Vec<&str> = args["scopes"]
            .as_array()
            .map(|scopes| scopes.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if scopes.is_empty() {
            return Err(Refusal::new(4000, "scopes are required"));
        }
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("client_id", client);
        query.append_pair(
            "response_type",
            args["response_type"].as_str().unwrap_or("code"),
        );
        for key in ["redirect_uri", "code_challenge", "code_challenge_method"] {
            if let Some(value) = args[key].as_str() {
                query.append_pair(key, value);
            }
        }
        query.append_pair("scope", &scopes.join(" "));
        for key in ["state", "nonce"] {
            if let Some(value) = args[key].as_str() {
                query.append_pair(key, value);
            }
        }
        let query = query.finish();
        if crate::oauth::Request::parse(&query).is_none() {
            return Err(Refusal::new(
                OAUTH2_ERROR,
                "BACKCORD can't show this authorization",
            ));
        }
        if !rpc_access::count_question(client, std::time::Instant::now()) {
            return Err(Refusal::new(
                OAUTH2_ERROR,
                "Too many authorizations; try again in a minute",
            ));
        }
        self.context
            .bridge
            .authorize(query)
            .ok_or_else(|| Refusal::new(OAUTH2_ERROR, "Too many authorizations are open"))
    }

    /// Checks an access token the person gave this application, for this
    /// account, and keeps its scopes.
    async fn authenticate(&mut self, args: &Value) -> Result<Value, Refusal> {
        let invalid = || Refusal::new(INVALID_TOKEN, "Invalid access token");
        let token = args["access_token"]
            .as_str()
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 256
                    && token.bytes().all(|b| b.is_ascii_graphic())
            })
            .ok_or_else(invalid)?;
        self.online()?;
        let mut answer = tokio::time::timeout(WAIT, self.context.api.oauth_me(token))
            .await
            .map_err(|_| invalid())?
            .map_err(|_| invalid())?;
        let me = self.context.snapshots.borrow().user_id.clone();
        if answer["application"]["id"].as_str() != self.client.as_deref()
            || me.is_none()
            || answer["user"]["id"].as_str() != me.as_deref()
        {
            return Err(invalid());
        }
        self.authenticated = true;
        self.scopes = answer["scopes"]
            .as_array()
            .map(|scopes| {
                scopes
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        answer["access_token"] = json!(token);
        Ok(answer)
    }

    fn subscribe(&mut self, event: &Value, args: &Value, on: bool) -> Result<Value, Refusal> {
        let event = event.as_str().unwrap_or_default();
        let channel = args["channel_id"].as_str().filter(|id| snowflake(id));
        let needs_channel = matches!(
            event,
            "VOICE_STATE_CREATE"
                | "VOICE_STATE_UPDATE"
                | "VOICE_STATE_DELETE"
                | "SPEAKING_START"
                | "SPEAKING_STOP"
        );
        match event {
            _ if needs_channel => self.may(&VOICE_READ)?,
            "VOICE_SETTINGS_UPDATE" => self.may(&VOICE_READ)?,
            "VOICE_CHANNEL_SELECT" => self.may(&["rpc"])?,
            // Leaving them needs nothing.
            "ACTIVITY_JOIN" | "ACTIVITY_SPECTATE" | "ACTIVITY_JOIN_REQUEST" if on => {
                self.known()?;
            }
            "ACTIVITY_JOIN" | "ACTIVITY_SPECTATE" | "ACTIVITY_JOIN_REQUEST" => {}
            _ => {
                return Err(Refusal::new(
                    INVALID_EVENT,
                    format!("BACKCORD doesn't send {event}"),
                ));
            }
        }
        if needs_channel && channel.is_none() {
            return Err(Refusal::new(INVALID_CHANNEL, "Invalid channel id"));
        }
        let entry = (event.to_owned(), channel.map(str::to_owned));
        self.subscribed.retain(|other| *other != entry);
        if on {
            if self.subscribed.len() >= 32 {
                return Err(Refusal::new(4000, "Too many subscriptions"));
            }
            let snapshot = self.context.snapshots.borrow().clone();
            let call = self.context.bridge.voice.borrow().clone();
            // What changed for the events subscribed to before goes out
            // first: taking the call as it is now would lose it.
            let missed = self.seen.changes(&snapshot, &call, &self.subscribed);
            self.pending.extend(missed);
            self.subscribed.push(entry);
            // Only changes from now on are told.
            self.seen.changes(&snapshot, &call, &self.subscribed);
        }
        let wants_requests = self
            .subscribed
            .iter()
            .any(|(event, _)| event == "ACTIVITY_JOIN_REQUEST");
        if wants_requests && self.live.is_none() {
            self.live = Some(self.context.bridge.live());
        } else if !wants_requests {
            self.live = None;
        }
        // A game that wants to be joined gets the secrets of its invites
        // accepted in the window.
        let wants_joins = self
            .subscribed
            .iter()
            .any(|(event, _)| event == "ACTIVITY_JOIN");
        match &self.client {
            Some(client) if wants_joins && self.joins.is_none() => {
                self.joins = Some(self.context.bridge.joiner(client));
            }
            _ if !wants_joins => self.joins = None,
            _ => {}
        }
        Ok(json!({"evt": event}))
    }

    async fn select_voice(&self, args: &Value) -> Result<Value, Refusal> {
        self.may(&["rpc"])?;
        self.online()?;
        let snapshot = self.context.snapshots.borrow().clone();
        let Some(channel) = args["channel_id"].as_str() else {
            self.context.bridge.ask(RpcAsk::SelectVoice {
                guild: None,
                channel: None,
            });
            return Ok(Value::Null);
        };
        let guild = voice::guild(&snapshot, channel)
            .ok_or_else(|| Refusal::new(INVALID_CHANNEL, "Invalid channel id"))?;
        match voice::own_channel(&snapshot) {
            Some(current) if current == channel => {
                return Ok(voice::channel(&snapshot, channel).unwrap_or(Value::Null));
            }
            Some(_) if args["force"] != true => {
                return Err(Refusal::new(
                    SELECT_VOICE_FORCE_REQUIRED,
                    "User is already joined to a voice channel",
                ));
            }
            _ => {}
        }
        self.context.bridge.ask(RpcAsk::SelectVoice {
            guild,
            channel: Some(channel.to_owned()),
        });
        let wait = args["timeout"].as_u64().unwrap_or(10).clamp(1, 60);
        let mut snapshots = self.context.snapshots.clone();
        let joined = tokio::time::timeout(std::time::Duration::from_secs(wait), async {
            loop {
                let snapshot = snapshots.borrow_and_update().clone();
                if voice::own_channel(&snapshot) == Some(channel) {
                    return voice::channel(&snapshot, channel);
                }
                if snapshots.changed().await.is_err() {
                    return None;
                }
            }
        })
        .await;
        match joined {
            Ok(Some(channel)) => Ok(channel),
            _ => Err(Refusal::new(
                SELECT_CHANNEL_TIMED_OUT,
                "Request to select voice channel timed out",
            )),
        }
    }

    /// Stream Deck: opens a text channel or a DM in the window; with no
    /// channel, nothing changes.
    fn select_text(&self, args: &Value) -> Result<Value, Refusal> {
        self.may(&["rpc"])?;
        self.online()?;
        let Some(channel) = args["channel_id"].as_str() else {
            return Ok(Value::Null);
        };
        let snapshot = self.context.snapshots.borrow().clone();
        let (link, channel) = stream_deck::text_channel(&snapshot, channel)
            .ok_or_else(|| Refusal::new(INVALID_CHANNEL, "Invalid channel id"))?;
        self.context.bridge.ask(RpcAsk::OpenLink(link));
        Ok(channel)
    }

    /// Stream Deck: Discord's own soundboard sounds and those of the
    /// account's servers, which the gateway is asked for and given a
    /// moment to answer.
    async fn deck_sounds(&self) -> Result<Value, Refusal> {
        self.may(&["rpc"])?;
        self.online()?;
        let guilds: Vec<String> = self
            .context
            .snapshots
            .borrow()
            .servers
            .iter()
            .filter(|server| !server.server.unavailable)
            .map(|server| server.id.clone())
            .collect();
        let mut live = self.context.bridge.live();
        let mut sounds: Vec<Value> =
            tokio::time::timeout(WAIT, self.context.api.default_soundboard_sounds())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default()
                .iter()
                .map(stream_deck::sound)
                .collect();
        let mut waiting = guilds.len();
        if self.context.bridge.request_soundboard(guilds) {
            let _ = tokio::time::timeout(SOUNDS_WAIT, async {
                while waiting > 0 {
                    match live.recv().await {
                        Ok(Live::SoundboardSounds { sounds: listed, .. }) => {
                            sounds.extend(listed.iter().map(stream_deck::sound));
                            waiting -= 1;
                        }
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            })
            .await;
        }
        Ok(Value::Array(sounds))
    }

    /// Stream Deck: plays a soundboard sound in the call this account is in.
    async fn deck_play(&self, args: &Value) -> Result<Value, Refusal> {
        self.may(&["rpc"])?;
        self.online()?;
        let sound =
            stream_deck::asked_sound(args).ok_or_else(|| Refusal::new(4000, "Invalid sound id"))?;
        let channel = {
            let snapshot = self.context.snapshots.borrow();
            voice::own_channel(&snapshot).map(str::to_owned)
        }
        .ok_or_else(|| Refusal::new(INVALID_CHANNEL, "Not in a voice channel"))?;
        tokio::time::timeout(
            WAIT,
            self.context.api.send_soundboard_sound(&channel, &sound),
        )
        .await
        .context("Discord took too long")??;
        Ok(Value::Null)
    }

    /// Mutes or deafens the call; BACKCORD's other voice settings stay its own.
    fn set_voice(&self, args: &Value) -> Result<Value, Refusal> {
        self.may(&VOICE_WRITE)?;
        let mut call = self.context.bridge.voice.borrow().clone();
        if let Some(deaf) = args["deaf"].as_bool()
            && deaf != call.deaf
        {
            self.context.bridge.ask(RpcAsk::Deafen(deaf));
            call.deaf = deaf;
        }
        if let Some(mute) = args["mute"].as_bool()
            && mute != call.mute
        {
            self.context.bridge.ask(RpcAsk::Mute(mute));
            call.mute = mute;
        }
        Ok(voice::settings(&call))
    }

    /// Sends someone a Rich Presence invite to the game this client set,
    /// once the person let its application: true when it's sent, false
    /// while they're asked. A web page never sends one.
    async fn invite(&mut self, args: &Value, nonce: &Value) -> Result<bool, Refusal> {
        if self.page.is_some() {
            return Err(Refusal::new(
                INVALID_PERMISSIONS,
                "A web page can't send invites",
            ));
        }
        let user = args["user_id"]
            .as_str()
            .filter(|user| snowflake(user))
            .ok_or_else(|| Refusal::new(INVALID_USER, "Invalid user id"))?;
        if !self.joinable {
            return Err(Refusal::new(
                NO_ELIGIBLE_ACTIVITY,
                "The activity has no join secret",
            ));
        }
        self.online()?;
        let client = self.client.clone().unwrap_or_default();
        match rpc_access::inviter(&client) {
            Inviter::Allowed => self.send_invite(user).await.map(|_| true),
            Inviter::Refused => Err(Refusal::new(
                INVALID_PERMISSIONS,
                "The invites weren't allowed in BACKCORD",
            )),
            Inviter::Unasked if self.inviting.is_some() => Err(Refusal::new(
                INVALID_PERMISSIONS,
                "BACKCORD is already asking about the invites",
            )),
            Inviter::Unasked => {
                let answer = self
                    .context
                    .bridge
                    .may_invite(client, self.name.clone())
                    .ok_or_else(|| Refusal::new(4000, "Too many questions are open"))?;
                self.inviting = Some((json!({"nonce": nonce, "user_id": user}), answer));
                Ok(false)
            }
        }
    }

    /// Sends the invite the person's answer lets go, a few a minute.
    async fn send_invite(&self, user: &str) -> Result<Value, Refusal> {
        let client = self.client.as_deref().unwrap_or_default();
        if !rpc_access::count_invite(client, std::time::Instant::now()) {
            return Err(Refusal::new(
                4000,
                "Too many invites; try again in a minute",
            ));
        }
        let session = self
            .context
            .bridge
            .session()
            .await
            .ok_or_else(|| Refusal::new(4000, "Discord is not connected"))?;
        let api = &self.context.api;
        tokio::time::timeout(WAIT, async {
            let channel = api.open_dm(user).await?;
            api.send_activity_invite(&channel, 1, Some(client), &session, self.party.as_deref())
                .await
        })
        .await
        .context("Discord took too long")??;
        Ok(Value::Null)
    }

    /// ACTIVITY_JOIN_REQUEST for someone asking to join this client's game.
    fn join_request(&self, event: &Live) -> Option<Value> {
        let Live::Created(message) = event else {
            return None;
        };
        let me = self.context.snapshots.borrow().user_id.clone();
        (message.activity == Some(5)
            && message.application_id.is_some()
            && message.application_id == self.client
            && me.as_deref() != Some(message.author_id.as_str()))
        .then(|| {
            json!({"cmd":"DISPATCH","evt":"ACTIVITY_JOIN_REQUEST","nonce":null,"data":{
                "user":{"id":message.author_id,"username":message.author,"discriminator":"0","avatar":null},
                "type":"JOIN_REQUEST","channel_id":message.channel_id,"message_id":message.id}})
        })
    }
}

/// A command's answer, or its error.
fn reply(cmd: &str, nonce: &Value, result: Result<Value, Refusal>) -> Value {
    match result {
        Ok(data) => json!({"cmd":cmd,"nonce":nonce,"evt":null,"data":data}),
        Err(Refusal { code, message }) => json!({"cmd":cmd,"nonce":nonce,"evt":"ERROR",
            "data":{"code":code,"message":message}}),
    }
}

/// The next gateway event, while the client wants them.
async fn next_live(live: &mut Option<broadcast::Receiver<Live>>) -> Live {
    let Some(receiver) = live else {
        return std::future::pending().await;
    };
    loop {
        match receiver.recv().await {
            Ok(event) => return event,
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => return std::future::pending().await,
        }
    }
}

/// The next join secret for the client's game, while it wants them; none
/// once the bridge is gone.
async fn next_join(joins: &mut Option<mpsc::UnboundedReceiver<String>>) -> Option<String> {
    match joins {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

/// The person's answer to the question waiting, with its nonce.
async fn answered(waiting: &mut Option<(Value, Answer)>) -> (Value, Result<String, String>) {
    let Some((nonce, answer)) = waiting else {
        return std::future::pending().await;
    };
    let answer = answer.await.unwrap_or_else(|_| Err(CLOSED.to_owned()));
    (nonce.clone(), answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_site_that_hasnt_authenticated_is_a_stranger() {
        assert!(stranger(Some("https://fixture.example"), false));
        assert!(stranger(Some("https://discord.com.evil.example"), false));
        assert!(!stranger(Some("https://fixture.example"), true));
        assert!(!stranger(Some("https://streamkit.discord.com"), false));
        assert!(!stranger(None, false), "a program");
    }

    #[test]
    fn a_stranger_is_told_of_nobody_in_the_same_shape() {
        let told = ready_user(false, Some("42"), Some("alice"));
        assert_eq!(told["id"], "42");
        assert_eq!(told["username"], "alice");
        let nobody = ready_user(true, Some("42"), Some("alice"));
        assert!(!nobody.to_string().contains("42"), "{nobody}");
        assert!(!nobody.to_string().contains("alice"), "{nobody}");
        let keys = |user: &Value| -> Vec<String> {
            user.as_object().expect("a user").keys().cloned().collect()
        };
        assert_eq!(keys(&nobody), keys(&told));
        assert!(nobody["id"].is_string() && nobody["username"].is_string());
    }
}
