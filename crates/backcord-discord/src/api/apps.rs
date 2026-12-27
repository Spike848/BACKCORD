//! Apps: their commands, Activities, assets and the App Directory.

use super::*;

impl Api {
    /// A request of Developer Portal (`developer_tools`): `method` on `path`, with
    /// `body` for a POST or PATCH; its JSON, or `null` for none.
    /// `Discord::developer_tools_dev` checks the method and path.
    pub(crate) async fn developer_tools_dev(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        let method = Method::from_bytes(method.as_bytes()).context("not a method")?;
        let wants_body = method == Method::POST || method == Method::PATCH;
        let request = self.request(method, path);
        let request = match body {
            Some(body) => with_json(request, body),
            None if wants_body => with_json(request, &json!({})),
            None => request,
        };
        self.json_or_null(request).await
    }

    /// A read for the "channel_extras" plug-ins (Summaries, Server Hub): `path`'s
    /// JSON, as asked with GET. `Discord::channel_extras_read` checks the path.
    pub(crate) async fn channel_extras_read(&self, path: &str) -> Result<Value> {
        self.json(self.request(Method::GET, path)).await
    }

    /// The account the token belongs to.
    pub async fn me(&self) -> Result<User> {
        let body = self.json(self.request(Method::GET, "/users/@me")).await?;
        User::deserialize(&body)
            .inspect_err(|_| {
                use crate::changes::Shape;
                crate::changes::broken(
                    "/users/@me",
                    &body,
                    &[("id", Shape::Text), ("username", Shape::Text)],
                );
            })
            .context("could not understand Discord's answer")
    }

    /// Streams the games Discord detects to `file`, so no whole copy of the
    /// list sits in memory. As Discord's desktop client does, it asks the
    /// CDN, which answers without the list when `etag` is still its version.
    pub(crate) async fn detectable_games(
        &self,
        file: std::fs::File,
        etag: Option<&str>,
    ) -> Result<GameList> {
        use tokio::io::AsyncWriteExt;
        const LIMIT: u64 = 32 * 1024 * 1024;
        let mut request = self
            .http
            .now()
            .get(format!("{}/detectables/games-v1.json", crate::ready::cdn()));
        if let Some(etag) = etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let mut response = self
            .send_beside(request)
            .await
            .context("Can't reach Discord.")?;
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(GameList::Unchanged);
        }
        if !response.status().is_success() {
            return Err(Refused(response.status()).into());
        }
        let etag = response
            .headers()
            .get(header::ETAG)
            .and_then(|etag| etag.to_str().ok())
            .map(str::to_owned);
        let mut file = tokio::fs::File::from_std(file);
        let mut size = 0;
        while let Some(chunk) = self.next_chunk(&mut response).await? {
            size += chunk.len() as u64;
            if size > LIMIT {
                bail!("game catalogue exceeds 32 MiB");
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(GameList::Written(etag))
    }

    /// The application a game's Rich Presence names, for its name, as the
    /// desktop client asks when a game connects.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) async fn rpc_application(&self, id: &str) -> Result<Value> {
        let path = format!("/oauth2/applications/{id}/rpc");
        self.json(self.request(Method::GET, &path)).await
    }

    /// What an application's OAuth2 access token may do, and whose it is,
    /// as an RPC client's AUTHENTICATE asks: `GET /oauth2/@me` with the
    /// token instead of the account's.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) async fn oauth_me(&self, access_token: &str) -> Result<Value> {
        // Sent on its own: a 401 here refuses the application's token,
        // never the account's login, which `execute` would stop on.
        let request = self
            .unsigned(Method::GET, "/oauth2/@me")
            .header(header::AUTHORIZATION, format!("Bearer {access_token}"));
        let response = self.send_beside(request).await?;
        let status = response.status();
        let body = noted_bytes(response, self.stall).await?;
        anyhow::ensure!(status.is_success(), "Discord refused the token: {status}");
        understand("/oauth2/@me", &body)
    }

    /// A Rich Presence invite in a DM, as Discord's client sends one: an
    /// `activity` of `kind` 1 (JOIN), inviting to the game this session
    /// plays, 3 (LISTEN), inviting to listen along on Spotify, which names
    /// no application, or 5 (JOIN_REQUEST), asking to be invited to the party
    /// the other plays in; it names this gateway session and the party.
    pub(crate) async fn send_activity_invite(
        &self,
        channel: &str,
        kind: u8,
        application: Option<&str>,
        session: &str,
        party: Option<&str>,
    ) -> Result<()> {
        let path = format!("/channels/{}/messages", encode(channel));
        let mut body = json!({
            "content": "",
            "tts": false,
            "activity": {"type": kind, "session_id": session, "party_id": party},
        });
        if let Some(application) = application {
            body["application_id"] = json!(application);
        }
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// The App Directory's categories, as the client lists them; see
    /// [`crate::app_directory`].
    pub async fn directory_categories(&self) -> Result<Value> {
        self.json(self.request(
            Method::GET,
            "/application-directory-static/categories?locale=en-US",
        ))
        .await
    }

    /// A SKU's published listing in its app's store.
    pub async fn published_listing(&self, sku: &str) -> Result<Value> {
        let path = format!("/store/published-listings/skus/{}", encode(sku));
        self.json(self.request(Method::GET, &path)).await
    }

    /// One of a server's Server Insights lists
    /// (`/guilds/{id}/analytics/{path}`), `query` its days and interval;
    /// see [`crate::insights`].
    pub async fn guild_analytics(&self, guild: &str, path: &str, query: &str) -> Result<Value> {
        let path = format!("/guilds/{}/analytics/{path}?{query}", encode(guild));
        self.json(self.request(Method::GET, &path)).await
    }

    /// A page of the App Directory's search, by words, in a category or
    /// all: `{results: [{type, data}], num_pages, ...}`.
    pub async fn directory_search(
        &self,
        query: &str,
        category: Option<u64>,
        page: u32,
    ) -> Result<Value> {
        let path = {
            let mut query_string = url::form_urlencoded::Serializer::new(String::new());
            query_string
                .append_pair("query", query)
                .append_pair("page", &page.max(1).to_string())
                .append_pair("page_size", &crate::app_directory::PAGE_SIZE.to_string())
                .append_pair("locale", "en-US");
            if let Some(category) = category {
                query_string.append_pair("category_id", &category.to_string());
            }
            format!(
                "/application-directory-static/search?{}",
                query_string.finish()
            )
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// An app's entry in the App Directory, with its install settings.
    pub async fn directory_application(&self, application: &str) -> Result<Value> {
        let path = format!(
            "/application-directory-static/applications/{}?locale=en-US",
            encode(application)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The Activities Discord offers (its shelf), for a server or none:
    /// `{activities: [{application_id, ...}], applications: [{id, name, icon,
    /// description}], ...}`.
    pub async fn activity_shelf(&self, guild: Option<&str>) -> Result<Value> {
        let path = match guild {
            Some(guild) => format!("/activities/shelf?guild_id={}", encode(guild)),
            None => "/activities/shelf".to_owned(),
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// Starts an application's Activity in a voice channel, or joins the one
    /// going on there, for this account's gateway session: Discord answers
    /// with nothing and tells of the instance on the gateway.
    pub async fn launch_activity(
        &self,
        channel: &str,
        application: &str,
        session: &str,
    ) -> Result<()> {
        let path = format!("/activities/{}/{}", encode(channel), encode(application));
        self.empty(with_json(
            self.request(Method::POST, &path),
            &json!({"session_id": session}),
        ))
        .await
    }

    /// Leaves an Activity's instance at `location` (`gc-...` or `pc-...`).
    pub async fn leave_activity(
        &self,
        application: &str,
        location: &str,
        instance: &str,
        session: &str,
    ) -> Result<()> {
        let path = format!(
            "/applications/{}/activities/{}/instances/{}/leave",
            encode(application),
            encode(location),
            encode(instance)
        );
        self.json_or_null(with_json(
            self.request(Method::POST, &path),
            &json!({"session_id": session}),
        ))
        .await
        .map(drop)
    }

    /// Authorizes an Activity's application for `scopes`, as its consent
    /// does: the address Discord sends back carries the code.
    pub async fn authorize_activity(
        &self,
        application: &str,
        scopes: &str,
        state: Option<&str>,
        challenge: Option<(&str, &str)>,
        context: &Value,
        install: &Value,
    ) -> Result<Value> {
        let mut path = format!(
            "/oauth2/authorize?client_id={}&response_type=code&scope={}",
            encode(application),
            encode(scopes)
        );
        if let Some(state) = state {
            path.push_str("&state=");
            path.push_str(&encode(state));
        }
        if let Some((challenge, method)) = challenge {
            path.push_str("&code_challenge=");
            path.push_str(&encode(challenge));
            path.push_str("&code_challenge_method=");
            path.push_str(&encode(method));
        }
        self.json(with_json(self.request(Method::POST, &path), &{
            let mut body = json!({"authorize": true, "location_context": context});
            // How it's installed (for the account, or in a server), as
            // `applications.commands` wants one or the other.
            if let (Some(body), Some(install)) = (body.as_object_mut(), install.as_object()) {
                body.extend(install.clone());
            }
            body
        }))
        .await
    }

    /// What an Activity's OAuth2 access token is for: `{application,
    /// scopes, expires, user}`, asked with that token, not the account's.
    ///
    /// Sent straight, past the account's refusals: Discord refusing an
    /// Activity's token says nothing of the account's login, so it mustn't
    /// stop the account's requests.
    pub async fn activity_token_owner(&self, access_token: &str) -> Result<Value> {
        let request = self
            .unsigned(Method::GET, "/oauth2/@me")
            .header(header::AUTHORIZATION, format!("Bearer {access_token}"));
        let response = self
            .send_beside(request)
            .await
            .context("Can't reach Discord.")?;
        let status = response.status();
        let body = body(response, self.stall).await;
        if !status.is_success() {
            bail!(
                "Discord didn't take the Activity's token ({status}): {}",
                body["message"].as_str().unwrap_or_default()
            );
        }
        Ok(body)
    }

    /// Discord's media proxy's names for images a game's Rich Presence gives
    /// by address, as the desktop client asks for them.
    pub(crate) async fn rpc_external_assets(&self, id: &str, urls: &[&str]) -> Result<Value> {
        let path = format!("/applications/{id}/external-assets");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({"urls": urls}),
        ))
        .await
    }

    /// The links behind someone's Rich Presence buttons, which presences
    /// don't carry: asked as one is pressed, as Discord's client does.
    pub(crate) async fn activity_button(
        &self,
        user: &str,
        session: &str,
        application: &str,
        at: usize,
    ) -> Result<Option<String>> {
        let path = format!(
            "/users/{}/sessions/{}/activities/{}/metadata",
            encode(user),
            encode(session),
            encode(application)
        );
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["button_urls"][at].as_str().map(str::to_owned))
    }

    /// The secret that joins `user`'s game, which their session `session`
    /// plays as `application`, as a Rich Presence invite they sent in
    /// `channel` as `message` lets: Get Activity Secret with the JOIN
    /// action type (1).
    pub(crate) async fn activity_secret(
        &self,
        user: &str,
        session: &str,
        application: &str,
        channel: &str,
        message: &str,
    ) -> Result<String> {
        let path = format!(
            "/users/{}/sessions/{}/activities/{}/1?channel_id={}&message_id={}",
            encode(user),
            encode(session),
            encode(application),
            encode(channel),
            encode(message)
        );
        let answer = self.json(self.request(Method::GET, &path)).await?;
        answer["secret"]
            .as_str()
            .filter(|secret| !secret.is_empty())
            .map(str::to_owned)
            .context("Discord gave no secret")
    }

    /// The images an application uploaded, by name, for its Rich Presence.
    pub(crate) async fn rpc_assets(&self, id: &str) -> Result<Value> {
        let path = format!("/oauth2/applications/{id}/assets");
        self.json(self.request(Method::GET, &path)).await
    }

    /// The signed-in account uses a bot's message component, submits its
    /// modal, runs an app's command or asks for an autocomplete's choices.
    /// Discord acknowledges this request before the app responds over the
    /// gateway; a successful HTTP response alone is not the app's result.
    /// Files go uploaded first, named in the body's `data.attachments`.
    ///
    /// After a 429 it goes again once, as Discord's client sends commands
    /// and forms again, only with `again`: the client drops a click or an
    /// autocomplete that was limited.
    pub async fn interact(&self, body: &Value, again: bool) -> Result<()> {
        let request = with_json(self.request(Method::POST, "/interactions"), body);
        self.send_request(request, again).await.map(drop)
    }

    /// Applications' public objects, with their names and icons, as the
    /// client fetches them for activities: `[{id, name, icon, ...}]`.
    pub async fn public_applications(&self, ids: &[&str]) -> Result<Value> {
        let query: Vec<_> = ids
            .iter()
            .map(|id| format!("application_ids={id}"))
            .collect();
        let path = format!("/applications/public?{}", query.join("&"));
        self.json(self.request(Method::GET, &path)).await
    }

    /// The apps' commands under `resource`, `guilds/{id}`, `channels/{id}`
    /// or `users/@me`: `{applications, application_commands, version}`, or
    /// None while Discord is still building it and answers 202, as its
    /// client then asks again a while later. See [`crate::commands`].
    pub async fn command_index(&self, resource: &str) -> Result<Option<Value>> {
        let path = format!("/{resource}/application-command-index");
        let response = self.execute(self.request(Method::GET, &path)).await?;
        if response.status() == StatusCode::ACCEPTED {
            return Ok(None);
        }
        understood(response, self.stall).await.map(Some)
    }

    /// The message that each of up to 25 message requests is waiting with,
    /// as Discord's requests list shows it: `[{channel_id, message_preview}]`.
    pub async fn request_previews(&self, channels: &[String]) -> Result<Value> {
        let query: Vec<_> = channels
            .iter()
            .map(|channel| format!("channel_ids={channel}"))
            .collect();
        let path = format!(
            "/users/@me/message-requests/supplemental-data?{}",
            query.join("&")
        );
        self.json(self.request(Method::GET, &path)).await
    }
}

/// What asking for the games Discord detects found.
pub(crate) enum GameList {
    /// The list is as the version asked with.
    Unchanged,
    /// A new list went to the file, with its version.
    Written(Option<String>),
}
