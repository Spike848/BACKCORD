//! This account's login, security, connections, privacy and saved settings.

use super::*;

/// This account's changes to the settings' `status` on their way.
#[derive(Default)]
pub(super) struct StatusWrites {
    pending: std::sync::Mutex<PendingStatus>,
    /// Held through each PATCH, so they go one at a time.
    sending: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct PendingStatus {
    /// `status` with this session's changes, and the snapshot's it started
    /// from: once Discord sends other settings, changes start from those.
    status: Option<Vec<u8>>,
    seen: Option<Arc<[u8]>>,
    /// What the last PATCH that went through carried.
    sent: Option<Vec<u8>>,
    /// Changes made and not yet sent or refused.
    writing: usize,
}

impl StatusWrites {
    fn lock(&self) -> std::sync::MutexGuard<'_, PendingStatus> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Discord {
    /// Does `work`, and when Discord holds it back for two-factor
    /// authentication, asks the person with [`Live::MfaRequired`] and does
    /// it again once they confirm, as Discord's client does. Cancelling
    /// fails it. `work` may send several requests; each carries the token.
    pub async fn stepping_up<T, F, Work>(&self, mut work: Work) -> Result<T>
    where
        Work: FnMut() -> F,
        F: std::future::Future<Output = Result<T>>,
    {
        let mut token = None;
        loop {
            let result = match token.take() {
                Some(token) => mfa::with_token(token, work()).await,
                None => work().await,
            };
            let error = match result {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            let Some(required) = error.downcast_ref::<mfa::Required>() else {
                return Err(error);
            };
            let (id, answered) = self
                .mfa
                .ask(required.ticket.clone(), required.webauthn.clone());
            let _ = self.live.send(Live::MfaRequired {
                id,
                methods: required.methods.clone(),
            });
            crate::unsent::asking();
            let _waits = mfa::Waits {
                prompts: &self.mfa,
                live: &self.live,
                id,
            };
            match answered.await {
                Ok(mfa::Answer::Token(confirmed)) => token = Some(confirmed),
                Ok(mfa::Answer::Cancelled) | Err(_) => return Err(mfa::Cancelled.into()),
            }
        }
    }

    /// Confirms a prompt of [`Live::MfaRequired`] with a code, password or
    /// backup code, or with a passkey, which Windows asks for here (`data`
    /// unused); the request waiting on it goes again. A confirmation
    /// Discord refuses fails here and leaves the prompt open.
    pub async fn finish_mfa(&self, id: u64, method: mfa::Method, data: &str) -> Result<()> {
        let ticket = self
            .mfa
            .ticket(id)
            .context("That confirmation is no longer waiting.")?;
        let signed;
        let data = if method == mfa::Method::Webauthn {
            let options = self
                .mfa
                .webauthn(id)
                .context("Discord didn't offer a passkey for this.")?;
            signed = crate::webauthn::sign(&options).await?;
            signed.as_str()
        } else {
            data
        };
        let token = self.api.finish_mfa(&ticket, method, data).await?;
        self.mfa.answer(id, mfa::Answer::Token(token));
        Ok(())
    }

    /// Has Discord text a code for a prompt; the phone number it went to,
    /// partly hidden, comes back.
    pub async fn send_mfa_sms(&self, id: u64) -> Result<String> {
        let ticket = self
            .mfa
            .ticket(id)
            .context("That confirmation is no longer waiting.")?;
        self.api.send_mfa_sms(&ticket).await
    }

    /// Gives up on a prompt; the request waiting on it fails.
    pub fn cancel_mfa(&self, id: u64) {
        self.mfa.answer(id, mfa::Answer::Cancelled);
    }

    /// Ends this login's session on Discord; the token stops working.
    pub async fn logout(&self) -> Result<()> {
        self.api.logout().await
    }

    /// The devices signed in to this account, as Discord's Devices settings
    /// list them.
    pub async fn devices(&self) -> Result<Vec<crate::security::Device>> {
        Ok(crate::security::devices(&self.api.auth_sessions().await?))
    }

    /// Signs devices out of this account by their sessions' hashes. Discord
    /// may hold it back for two-factor authentication: see
    /// [`Self::stepping_up`].
    pub async fn log_out_devices(&self, hashes: &[String]) -> Result<()> {
        self.api.logout_sessions(hashes).await
    }

    /// Whether another account has the username `username`.
    pub async fn username_taken(&self, username: &str) -> Result<bool> {
        self.api.username_taken(username).await
    }

    /// Changes this account's username, confirmed by its password.
    pub async fn change_username(&self, username: &str, password: &str) -> Result<()> {
        let body = json!({"username": username, "password": password});
        let answer = self.api.modify_account(&body).await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Changes this account's password. Discord ends every login and gives
    /// this one a new one, which BACKCORD keeps in their place.
    pub async fn change_password(&self, current: &str, new: &str) -> Result<()> {
        let body = json!({"password": current, "new_password": new});
        let answer = self.api.modify_account(&body).await?;
        if !self.take_login(&answer).await {
            bail!("Discord changed the password but gave no new login. Link your account again.");
        }
        Ok(())
    }

    /// Changes this account's email address, confirmed by its password and,
    /// when the old address was verified, the token its emailed code gave.
    pub async fn change_email(
        &self,
        email: &str,
        password: &str,
        email_token: Option<&str>,
    ) -> Result<()> {
        let mut body = json!({"email": email, "password": password});
        if let Some(token) = email_token {
            body["email_token"] = json!(token);
        }
        let answer = self.api.modify_account(&body).await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Has Discord email a code to this account's verified address, to
    /// change it.
    pub async fn send_email_code(&self) -> Result<()> {
        self.api.email_change_challenge().await
    }

    /// Trades the code Discord emailed for the token that changes the
    /// address.
    pub async fn verify_email_code(&self, code: &str) -> Result<String> {
        self.api.verify_email_code(code).await
    }

    /// Checks the password before two-factor authentication's setup goes
    /// on to the secret, as Discord's client does.
    pub async fn check_totp_password(&self, password: &str) -> Result<()> {
        match self.api.enable_totp(&json!({"password": password})).await {
            Err(error) if api::code(&error) == Some(crate::security::PASSWORD_CHECKED) => Ok(()),
            Err(error) => Err(error),
            // Discord turned it on without a secret, which it doesn't do.
            Ok(_) => bail!("Discord didn't ask for the authenticator app's code."),
        }
    }

    /// Turns two-factor authentication on with the authenticator app given
    /// `secret`, confirmed by a code from it; the backup codes come back,
    /// and the new login Discord gives is kept.
    pub async fn enable_totp(
        &self,
        password: &str,
        secret: &str,
        code: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let body = json!({"password": password, "secret": secret, "code": code});
        let answer = self.api.enable_totp(&body).await?;
        self.take_login(&answer).await;
        Ok(crate::security::backup_codes(&answer))
    }

    /// Turns two-factor authentication off; Discord asks to confirm it with
    /// two-factor authentication first ([`Self::stepping_up`]).
    pub async fn disable_totp(&self) -> Result<()> {
        let answer = self.api.disable_totp().await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Has Discord email the key that shows the backup codes, once the
    /// password is right; the nonce that shows them comes back.
    pub async fn backup_codes_challenge(&self, password: &str) -> Result<String> {
        self.api.backup_codes_challenge(password).await
    }

    /// The backup codes, with the emailed key and the nonce.
    pub async fn backup_codes(
        &self,
        key: &str,
        nonce: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let answer = self.api.backup_codes(key, nonce).await?;
        Ok(crate::security::backup_codes(&answer))
    }

    /// What Discord's account settings read of the account, with its
    /// security keys; keys Discord won't list are none.
    pub async fn account_info(
        &self,
    ) -> Result<(
        crate::security::AccountInfo,
        Vec<crate::security::SecurityKey>,
    )> {
        let (user, keys) = tokio::join!(self.api.current_user(), self.api.webauthn_credentials());
        let keys = keys.map_or_else(
            |error| {
                tracing::debug!(%error, "Discord didn't list the security keys");
                vec![]
            },
            |keys| crate::security::security_keys(&keys),
        );
        Ok((crate::security::account_info(&user?), keys))
    }

    /// Renames a security key, 1 to 32 characters. Discord may hold it
    /// back for two-factor authentication: see [`Self::stepping_up`].
    pub async fn rename_security_key(&self, id: &str, name: &str) -> Result<()> {
        self.api.rename_webauthn_credential(id, name).await
    }

    /// Finds the login another device's QR code started, by the
    /// fingerprint in its link; the handshake token that answers it.
    pub async fn remote_login(&self, fingerprint: &str) -> Result<String> {
        self.api.remote_auth_session(fingerprint).await
    }

    /// Approves the login a handshake token stands for, signing the other
    /// device in, or turns it down.
    pub async fn answer_remote_login(&self, handshake: &str, approve: bool) -> Result<()> {
        self.api.remote_auth_answer(handshake, approve).await
    }

    /// Starts adding a passkey or security key: Discord's ticket and the
    /// options [`crate::webauthn::register`] makes it for. Discord may hold
    /// it back for two-factor authentication: see [`Self::stepping_up`].
    pub async fn start_security_key(&self) -> Result<(String, String)> {
        self.api.start_webauthn_credential().await
    }

    /// Adds the passkey made for `ticket`, named `name`. A first one turns
    /// two-factor authentication on: its backup codes come back, and the
    /// new login Discord gives is kept.
    pub async fn finish_security_key(
        &self,
        name: &str,
        ticket: &str,
        credential: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let answer = self
            .api
            .finish_webauthn_credential(name, ticket, credential)
            .await?;
        self.take_login(&answer).await;
        Ok(crate::security::backup_codes(&answer))
    }

    /// Removes a security key. Discord may hold it back for two-factor
    /// authentication: see [`Self::stepping_up`].
    pub async fn remove_security_key(&self, id: &str) -> Result<()> {
        self.api.delete_webauthn_credential(id).await
    }

    /// Has Discord text a code to `phone`, the first step of adding it.
    pub async fn send_phone_code(&self, phone: &str) -> Result<()> {
        let body = json!({"phone": phone, "change_phone_reason": "user_settings_update"});
        self.api.add_phone(&body).await
    }

    /// Trades the code texted to `phone` for the token that adds it.
    pub async fn verify_phone(&self, phone: &str, code: &str) -> Result<String> {
        self.api.verify_phone(phone, code).await
    }

    /// Adds the phone number the token stands for, confirmed by the
    /// password.
    pub async fn add_phone(&self, token: &str, password: &str) -> Result<()> {
        let body = json!({
            "phone_token": token,
            "password": password,
            "change_phone_reason": "user_settings_update",
        });
        self.api.add_phone(&body).await
    }

    /// Removes the account's phone number. Discord may hold it back for
    /// two-factor authentication.
    pub async fn remove_phone(&self, password: &str) -> Result<()> {
        self.api.remove_phone(password).await
    }

    /// Turns codes texted to the phone on or off for two-factor
    /// authentication. Discord may hold it back for it.
    pub async fn set_sms_mfa(&self, on: bool, password: &str) -> Result<()> {
        self.api.sms_mfa(on, password).await
    }

    /// Disables the account, or with `delete` deletes it; Discord ends
    /// every login. It may hold it back for two-factor authentication.
    pub async fn remove_account(&self, delete: bool, password: &str) -> Result<()> {
        self.api.remove_account(delete, password).await
    }

    /// Has Discord send the link that verifies the email again.
    pub async fn resend_verification(&self) -> Result<()> {
        self.api.resend_verification().await
    }

    /// Agrees again to Discord's Terms of Service and Privacy Policy, as
    /// the `AGREEMENTS` required action asks.
    pub async fn accept_agreements(&self) -> Result<()> {
        self.api.accept_agreements().await
    }

    /// The account's connections to other services.
    pub async fn connections(&self) -> Result<Vec<crate::connections::Connection>> {
        Ok(crate::connections::connections(
            &self.api.connections().await?,
        ))
    }

    /// Turns one of a connection's choices on or off; the connection as
    /// Discord changed it comes back.
    pub async fn change_connection(
        &self,
        kind: &str,
        id: &str,
        setting: crate::connections::Setting,
        on: bool,
    ) -> Result<crate::connections::Connection> {
        let answer = self
            .api
            .change_connection(kind, id, &setting.body(on))
            .await?;
        crate::connections::connection(&answer).context("Discord's answer had no connection")
    }

    /// Unlinks a connection.
    pub async fn disconnect(&self, kind: &str, id: &str) -> Result<()> {
        self.api.delete_connection(kind, id).await
    }

    /// The page on a service that links an account of it to this one,
    /// `handle`'s where the service needs to know whose.
    pub async fn connect_page(&self, kind: &str, handle: Option<&str>) -> Result<String> {
        self.api.authorize_connection(kind, handle).await
    }

    /// Links a domain, or gives the proof to put on it first.
    pub async fn link_domain(&self, domain: &str) -> Result<Option<String>> {
        match self.api.link_domain(domain).await {
            Ok(()) => Ok(None),
            Err(error) => match error.downcast_ref::<crate::api::Unproved>() {
                Some(crate::api::Unproved(proof)) => Ok(Some(proof.clone())),
                None => Err(error),
            },
        }
    }

    /// Joins the server of a connection's integration.
    pub async fn join_integration(&self, id: &str) -> Result<()> {
        self.api.join_integration(id).await
    }

    /// The applications this account authorized.
    pub async fn authorized_apps(&self) -> Result<Vec<crate::connections::Authorization>> {
        Ok(crate::connections::authorizations(
            &self.api.oauth_tokens().await?,
        ))
    }

    /// The account's latest data request, if it made one.
    pub async fn harvest(&self) -> Result<Option<crate::data_privacy::Harvest>> {
        Ok(crate::data_privacy::harvest(&self.api.harvest().await?))
    }

    /// Asks for a copy of the account's data: the kinds chosen from
    /// [`crate::data_privacy::BACKENDS`], all of them when every one is.
    pub async fn request_harvest(&self, backends: &[&str]) -> Result<crate::data_privacy::Harvest> {
        let body = crate::data_privacy::harvest_body(backends);
        let answer = self.api.request_harvest(&body).await?;
        crate::data_privacy::harvest(&answer).context("Discord's answer had no data request")
    }

    /// The consents to use the account's data.
    pub async fn consents(&self) -> Result<crate::data_privacy::Consents> {
        Ok(crate::data_privacy::consents(&self.api.consents().await?))
    }

    /// Grants or revokes the consent to personalize Discord
    /// (`personalization`) or to improve it (`usage_statistics`).
    pub async fn set_consent(
        &self,
        consent: &str,
        on: bool,
    ) -> Result<crate::data_privacy::Consents> {
        let answer = self.api.set_consent(consent, on).await?;
        Ok(crate::data_privacy::consents(&answer))
    }

    /// The kinds of email the account takes.
    pub async fn email_settings(&self) -> Result<crate::data_privacy::EmailSettings> {
        Ok(crate::data_privacy::email_settings(
            &self.api.email_settings().await?,
        ))
    }

    /// Turns a kind of email on or off.
    pub async fn set_email_category(
        &self,
        category: &str,
        on: bool,
    ) -> Result<crate::data_privacy::EmailSettings> {
        let answer = self.api.set_email_category(category, on).await?;
        Ok(crate::data_privacy::email_settings(&answer))
    }

    /// The report menu of a kind (see [`crate::reporting::KINDS`]), as Discord
    /// sent it.
    pub async fn report_menu(&self, kind: &str) -> Result<Value> {
        anyhow::ensure!(
            crate::reporting::KINDS.contains(&kind),
            "no report menu for {kind}"
        );
        self.api.report_menu(kind).await
    }

    /// Posts a report to the menu's `postback_url`, if it names the report
    /// endpoint of the menu's type; Discord's answer has the report's id.
    pub async fn submit_report(
        &self,
        postback_url: &str,
        kind: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = crate::reporting::postback_path(postback_url, kind)
            .context("the report menu's postback isn't Discord's report endpoint")?;
        self.api.submit_report(&path, body).await
    }

    /// Family Center's links and the week's activity.
    pub async fn family_center(&self) -> Result<crate::family_center::Overview> {
        Ok(crate::family_center::overview(
            &self.api.family_center().await?,
        ))
    }

    /// The code a parent links this teen's account with.
    pub async fn family_link_code(&self) -> Result<crate::family_center::Code> {
        crate::family_center::code(&self.api.family_link_code().await?)
            .context("Discord's answer had no code")
    }

    /// Changes a Family Center link, or asks for one.
    pub async fn change_family_link(&self, change: &crate::family_center::Change) -> Result<()> {
        self.api.change_family_link(change).await
    }

    /// The account's standing and violations.
    pub async fn safety_hub(&self) -> Result<crate::safety_hub::SafetyHub> {
        Ok(crate::safety_hub::safety_hub(&self.api.safety_hub().await?))
    }

    /// Asks Discord to review a violation.
    pub async fn request_review(&self, violation: &str, signal: u8, note: &str) -> Result<()> {
        self.api.request_review(violation, signal, note).await
    }

    /// The page that confirms the account's age with Discord's partner.
    pub async fn verify_age(&self) -> Result<String> {
        self.api.verify_age().await
    }

    /// Sets or clears the custom status, everywhere this account is signed
    /// in, and shows it from this session. The change is made as this is
    /// called, so changes go in the order they were asked for.
    pub fn set_custom_status(
        &self,
        custom: Option<CustomStatus>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        self.change_status_settings(
            move |current| settings::write_custom(current, custom.as_ref(), now_ms()),
            |now| Request::CustomStatus(now.custom.flatten()),
        )
    }

    /// Sets the status, `online`, `idle`, `dnd` or `invisible`, everywhere
    /// this account is signed in, and shows it from this session.
    pub fn set_status(&self, status: &str) -> impl Future<Output = Result<()>> + Send + 'static {
        self.set_status_until(status, None)
    }

    /// Sets the status until `until`, in Unix milliseconds, as Discord's
    /// "For 1 Hour" and the like do, after which it goes back to online;
    /// with none, until it's changed.
    pub fn set_status_until(
        &self,
        status: &str,
        until: Option<u64>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let status = status.to_owned();
        self.change_status_settings(
            move |current| settings::write_status_until(current, &status, until, now_ms()),
            move |now| Request::Status(now.status.unwrap_or_else(|| "online".into()), until),
        )
    }

    /// Makes a change to the privacy and safety settings, everywhere this
    /// account is signed in; Discord's settings update brings it back.
    pub async fn set_privacy(&self, change: crate::privacy::Change) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&crate::privacy::write(&current, &change))
            .await
    }

    /// Asks the linked Spotify's player to play, pause, skip or like, for
    /// BACKCORD's own player.
    pub fn spotify(&self, control: crate::SpotifyControl) {
        let _ = self.spotify_controls.send(control);
    }

    /// Shares the game this account plays, everywhere it's signed in, or
    /// stops sharing it. Stopping ends game detection and Rich Presence.
    pub fn set_show_game(&self, shown: bool) -> impl Future<Output = Result<()>> + Send + 'static {
        self.change_status_settings(
            move |current| settings::write_show_game(current, shown),
            move |now| Request::ShowGame(now.show_game.unwrap_or(shown)),
        )
    }

    /// Moves a server or a folder, by its id, before another (or last), as
    /// dragging it on Discord's server list does: shown at once, then kept
    /// in the account's settings, everywhere it's signed in.
    pub fn move_server(
        &self,
        moved: &str,
        before: Option<&str>,
        into: Option<&str>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let change = match into {
            // Dropped onto a server or folder: into a folder.
            Some(target) => settings::ListChange::Join {
                moved: moved.to_owned(),
                target: target.to_owned(),
                new_id: new_folder_id(),
            },
            None => settings::ListChange::Move {
                moved: moved.to_owned(),
                before: before.map(str::to_owned),
            },
        };
        self.change_server_list(change);
        std::future::ready(Ok(()))
    }

    /// Names and colours a folder of the server list, by its id, as
    /// Discord's Folder Settings does: no name, or no colour for Discord's
    /// default. Shown at once, then kept in the account's settings,
    /// everywhere it's signed in, with the moves.
    pub fn set_folder(
        &self,
        folder: &str,
        name: Option<&str>,
        color: Option<u32>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        self.change_server_list(settings::ListChange::Folder {
            folder: folder.to_owned(),
            name: name.map(str::to_owned),
            color,
        });
        std::future::ready(Ok(()))
    }

    /// Has the session make `change` to the server list it holds, not to
    /// the last snapshot's, which another change may not have reached yet.
    /// Changes close together go to Discord as one, the last.
    fn change_server_list(&self, change: settings::ListChange) {
        let _ = self.requests.send(Request::ServerList {
            change,
            saves: self.server_lists.clone(),
        });
    }

    /// Sets the Favorites, in order, as Discord's Favorites server arranges
    /// them: shown at once, then kept in the account's settings, everywhere
    /// it's signed in, the rest of the Favorites' settings as they came.
    /// Changes close together go to Discord as one, the last.
    pub fn set_favorites(&self, items: Vec<crate::favorites::Favorite>) {
        let favorites = crate::favorites::Favorites {
            items,
            rest: self.snapshots.borrow().favorites.rest.clone(),
        };
        if *self.snapshots.borrow().favorites == favorites {
            return;
        }
        let _ = self.requests.send(Request::Favorites(favorites.clone()));
        self.favorite_lists.send_replace(Some(favorites));
    }

    /// Changes the settings' `status` with `change`, then has the session
    /// show `then` of them. As Discord's client does, the change starts from
    /// the settings Discord last sent, not from a request for them, and
    /// joins those still on their way: each PATCH carries the whole `status`
    /// as it now stands, since Discord resets what a write of it leaves out,
    /// so however the writes are ordered the last carries every change.
    fn change_status_settings(
        &self,
        change: impl FnOnce(&[u8]) -> Vec<u8>,
        then: impl FnOnce(settings::StatusSettings) -> Request + Send + 'static,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let changed = {
            let sent = self.snapshots.borrow().status_settings.clone();
            let mut pending = self.status_writes.lock();
            // Discord's settings start it, unless this session's changes
            // are still on their way or newer than what Discord last sent:
            // told by whether it sent them anew, since another device may
            // have put them back just as they were.
            let same = match (&pending.seen, &sent) {
                (Some(seen), Some(sent)) => Arc::ptr_eq(seen, sent),
                (None, None) => true,
                _ => false,
            };
            if pending.writing == 0 && (pending.status.is_none() || !same) {
                pending.status = sent.as_deref().map(<[u8]>::to_vec);
                pending.seen = sent;
                // Another device changed them since the last PATCH: the same
                // change again is to go, not be taken for one already there.
                if pending.sent != pending.status {
                    pending.sent = None;
                }
            }
            match pending.status.as_deref().map(change) {
                Some(status) => {
                    pending.status = Some(status);
                    pending.writing += 1;
                    Ok(())
                }
                None => Err(anyhow!("Discord hasn't sent this account's settings yet")),
            }
        };
        let (api, writes, requests) = (
            self.api.clone(),
            self.status_writes.clone(),
            self.requests.clone(),
        );
        async move {
            changed?;
            let _turn = writes.sending.lock().await;
            let (status, unsent) = {
                let pending = writes.lock();
                let status = pending.status.clone().unwrap_or_default();
                let unsent = pending.sent.as_ref() != Some(&status);
                (status, unsent)
            };
            // One before it sent this change with its own.
            let result = if unsent {
                api.set_user_settings(&settings::encode_status(&status))
                    .await
            } else {
                Ok(())
            };
            {
                let mut pending = writes.lock();
                pending.writing -= 1;
                match &result {
                    Ok(()) => pending.sent = Some(status.clone()),
                    // What didn't go through starts from Discord's again.
                    Err(_) if pending.writing == 0 => {
                        pending.status = None;
                        pending.sent = None;
                    }
                    Err(_) => {}
                }
            }
            result?;
            let _ = requests.send(then(settings::read(&settings::encode_status(&status))));
            Ok(())
        }
    }

    /// Tells the session nobody has used BACKCORD since `since`, in Unix
    /// milliseconds, or `None` once someone does. As in the web client, the
    /// session then goes AFK after the account's AFK timeout, so Discord
    /// sends notifications to the phone, and shows idle after 10 minutes
    /// if `show_idle`. Only this session's presence changes, not the status
    /// setting.
    pub fn set_inactive(&self, since: Option<u64>, show_idle: bool) {
        let _ = self.requests.send(Request::Inactive(since, show_idle));
    }
}
