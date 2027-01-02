//! This account's security, privacy, connections and saved settings.

use super::*;

impl Api {
    /// Joins HypeSquad Online in a house (1 Bravery, 2 Brilliance, 3
    /// Balance), or leaves it for none. USER_UPDATE follows with the
    /// account's new flags.
    pub async fn set_hypesquad(&self, house: Option<u8>) -> Result<()> {
        match house {
            Some(house) => {
                self.empty(with_json(
                    self.request(Method::POST, "/hypesquad/online"),
                    &json!({"house_id": house}),
                ))
                .await
            }
            None => {
                self.empty(self.request(Method::DELETE, "/hypesquad/online"))
                    .await
            }
        }
    }

    /// The devices signed in to this account, as Discord's Devices settings
    /// list them.
    pub async fn auth_sessions(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/auth/sessions")).await
    }

    /// Signs devices out of this account by their sessions' hashes, as
    /// Discord's Devices settings do; Discord may hold it back for
    /// two-factor authentication.
    pub async fn logout_sessions(&self, hashes: &[String]) -> Result<()> {
        let body = json!({"session_id_hashes": hashes});
        self.empty(with_json(
            self.request(Method::POST, "/auth/sessions/logout"),
            &body,
        ))
        .await
    }

    /// Whether another account has the username `username`, as Discord's
    /// client asks while a new one is written.
    pub async fn username_taken(&self, username: &str) -> Result<bool> {
        let body = json!({"username": username});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/pomelo-attempt"),
                &body,
            ))
            .await?;
        Ok(answer["taken"].as_bool().unwrap_or(false))
    }

    /// Changes the account itself (`PATCH /users/@me`): its username, email
    /// or password, each with the current password. Discord answers with
    /// the user and, for a new password, the login that takes the old
    /// one's place.
    pub async fn modify_account(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::PATCH, "/users/@me"), body))
            .await
    }

    /// Has Discord email a code to the account's verified address, the
    /// first step of changing it.
    pub async fn email_change_challenge(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/email"),
            &json!({}),
        ))
        .await
    }

    /// Trades the code Discord emailed for the token that changes the
    /// address.
    pub async fn verify_email_code(&self, code: &str) -> Result<String> {
        let body = json!({"code": code});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/email/verify-code"),
                &body,
            ))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no token for the code")
    }

    /// Turns two-factor authentication on with an authenticator app: with
    /// the password alone Discord checks it, refusing with
    /// [`crate::security::PASSWORD_CHECKED`] when it's right; with the
    /// secret and a code from the app it turns it on, answering with a new
    /// login and the backup codes.
    pub async fn enable_totp(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/totp/enable"),
            body,
        ))
        .await
    }

    /// Turns two-factor authentication off, which Discord confirms with it
    /// first; Discord answers with a new login.
    pub async fn disable_totp(&self) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/totp/disable"),
            &json!({}),
        ))
        .await
    }

    /// Has Discord email a key that shows the backup codes, once the
    /// password is right; the nonce that shows them comes back.
    pub async fn backup_codes_challenge(&self, password: &str) -> Result<String> {
        let body = json!({"password": password});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/auth/verify/view-backup-codes-challenge"),
                &body,
            ))
            .await?;
        answer["nonce"]
            .as_str()
            .map(str::to_owned)
            .context("Discord didn't start showing the backup codes")
    }

    /// The backup codes, with the key Discord emailed and the nonce of
    /// [`Self::backup_codes_challenge`].
    pub async fn backup_codes(&self, key: &str, nonce: &str) -> Result<Value> {
        let body = json!({"key": key, "nonce": nonce, "regenerate": false});
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/codes-verification"),
            &body,
        ))
        .await
    }

    /// The servers this account is in, as partial servers with their
    /// features.
    pub async fn own_guilds(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/guilds"))
            .await
    }

    /// The account as Discord's account settings read it: with its email,
    /// phone, age group and two-factor methods.
    pub async fn current_user(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me")).await
    }

    /// The account's security keys and passkeys.
    pub async fn webauthn_credentials(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/mfa/webauthn/credentials"))
            .await
    }

    /// Starts adding a passkey or security key, as Register a Security Key
    /// does: `POST /users/@me/mfa/webauthn/credentials` with no parameters
    /// gives the ticket and the creation options (a JSON string) the
    /// authenticator makes it for; see [`crate::webauthn::register`].
    pub async fn start_webauthn_credential(&self) -> Result<(String, String)> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/mfa/webauthn/credentials"),
                &json!({}),
            ))
            .await?;
        match (answer["ticket"].as_str(), answer["challenge"].as_str()) {
            (Some(ticket), Some(challenge)) => Ok((ticket.to_owned(), challenge.to_owned())),
            _ => Err(anyhow!("Discord didn't start adding a passkey.")),
        }
    }

    /// Adds the passkey the authenticator made for the ticket's options,
    /// named 1 to 32 characters: `{id, type, name, backup_codes}`, the
    /// backup codes when it turned two-factor authentication on.
    pub async fn finish_webauthn_credential(
        &self,
        name: &str,
        ticket: &str,
        credential: &str,
    ) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/webauthn/credentials"),
            &json!({"name": name, "ticket": ticket, "credential": credential}),
        ))
        .await
    }

    /// Renames a security key, as its Options' Rename does: 1 to 32
    /// characters.
    pub async fn rename_webauthn_credential(&self, id: &str, name: &str) -> Result<()> {
        let path = format!("/users/@me/mfa/webauthn/credentials/{}", encode(id));
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({ "name": name }),
        ))
        .await
        .map(drop)
    }

    /// `POST /users/@me/remote-auth`: the login another device's QR code
    /// started, by the fingerprint its link carries; the handshake token
    /// that approves or cancels it.
    pub async fn remote_auth_session(&self, fingerprint: &str) -> Result<String> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/remote-auth"),
                &json!({ "fingerprint": fingerprint }),
            ))
            .await?;
        answer["handshake_token"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord found no login for that link."))
    }

    /// Approves the login a handshake token stands for, which signs the
    /// other device in (`/finish`, with a token that doesn't expire, as
    /// Discord's apps ask), or turns it down (`/cancel`).
    pub async fn remote_auth_answer(&self, handshake: &str, approve: bool) -> Result<()> {
        let (path, body) = if approve {
            (
                "/users/@me/remote-auth/finish",
                json!({ "handshake_token": handshake, "temporary_token": false }),
            )
        } else {
            (
                "/users/@me/remote-auth/cancel",
                json!({ "handshake_token": handshake }),
            )
        };
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Removes a security key; Discord may hold it back for two-factor
    /// authentication.
    pub async fn delete_webauthn_credential(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/mfa/webauthn/credentials/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// `POST /users/@me/phone`: with `phone` Discord texts it a code; with
    /// the `phone_token` that code gave and the password it adds the number.
    pub async fn add_phone(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::POST, "/users/@me/phone"),
            body,
        ))
        .await
    }

    /// Trades the code Discord texted `phone` for the token that adds it.
    pub async fn verify_phone(&self, phone: &str, code: &str) -> Result<String> {
        let body = json!({"phone": phone, "code": code});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/phone-verifications/verify"),
                &body,
            ))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no token for the code")
    }

    /// Removes the account's phone number, confirmed by the password.
    pub async fn remove_phone(&self, password: &str) -> Result<()> {
        let body = json!({"password": password, "change_phone_reason": "user_settings_update"});
        self.empty(with_json(
            self.request(Method::DELETE, "/users/@me/phone"),
            &body,
        ))
        .await
    }

    /// Turns codes texted to the phone on or off as a way to confirm
    /// two-factor authentication.
    pub async fn sms_mfa(&self, on: bool, password: &str) -> Result<()> {
        let path = if on {
            "/users/@me/mfa/sms/enable"
        } else {
            "/users/@me/mfa/sms/disable"
        };
        let body = json!({"password": password});
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Disables the account, or with `delete` marks it for deletion; either
    /// ends every login.
    pub async fn remove_account(&self, delete: bool, password: &str) -> Result<()> {
        let path = if delete {
            "/users/@me/delete"
        } else {
            "/users/@me/disable"
        };
        let body = json!({"password": password});
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Agrees again to Discord's Terms of Service and Privacy Policy, as
    /// the `AGREEMENTS` required action asks after they change: `PATCH
    /// /users/@me/agreements`. Discord ends the action with
    /// USER_REQUIRED_ACTION_UPDATE.
    pub async fn accept_agreements(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PATCH, "/users/@me/agreements"),
            &json!({"terms": true, "privacy": true}),
        ))
        .await
    }

    /// Has Discord send the link that verifies the account's email again.
    pub async fn resend_verification(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::POST, "/auth/verify/resend"),
            &json!({}),
        ))
        .await
    }

    /// The account's latest data request, or none (204).
    pub async fn harvest(&self) -> Result<Value> {
        self.json_or_null(self.request(Method::GET, "/users/@me/harvest"))
            .await
    }

    /// Asks for a copy of the account's data, which Discord emails once
    /// it's ready. Discord answers with the harvest.
    pub async fn request_harvest(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/harvest"),
            body,
        ))
        .await
    }

    /// The consents to use the account's data.
    pub async fn consents(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/consent"))
            .await
    }

    /// Grants or revokes one consent (`personalization`); Discord answers
    /// with the consents.
    pub async fn set_consent(&self, consent: &str, on: bool) -> Result<Value> {
        let body = if on {
            json!({"grant": [consent], "revoke": []})
        } else {
            json!({"grant": [], "revoke": [consent]})
        };
        self.json(with_json(
            self.request(Method::POST, "/users/@me/consent"),
            &body,
        ))
        .await
    }

    /// The kinds of email the account takes.
    pub async fn email_settings(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/email-settings"))
            .await
    }

    /// Turns a kind of email on or off; Discord answers with all the
    /// email settings.
    pub async fn set_email_category(&self, category: &str, on: bool) -> Result<Value> {
        let body = json!({"settings": {"categories": {category: on}}});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/email-settings"),
            &body,
        ))
        .await
    }

    /// The report menu of a kind (`message` or `user`): Discord's tree of
    /// questions for a report.
    pub async fn report_menu(&self, kind: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/reporting/menu/{kind}")))
            .await
    }

    /// Posts a finished report to `path`, the menu's postback (see
    /// [`crate::reporting::postback_path`]); Discord answers with the report's
    /// id.
    pub async fn submit_report(&self, path: &str, body: &Value) -> Result<Value> {
        self.json_or_null(with_json(self.request(Method::POST, path), body))
            .await
    }

    /// Family Center: the account's links and the week's activity.
    pub(crate) async fn family_center(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/family-center/@me"))
            .await
    }

    /// The code a parent links this teen's account with.
    pub(crate) async fn family_link_code(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/family-center/@me/link-code"))
            .await
    }

    /// Changes a Family Center link, or asks for one.
    pub(crate) async fn change_family_link(
        &self,
        change: &crate::family_center::Change,
    ) -> Result<()> {
        let (method, body) = change.asks();
        self.empty(with_json(
            self.request(method, "/users/@me/linked-users"),
            &body,
        ))
        .await
    }

    /// The account's standing and violations.
    pub async fn safety_hub(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/safety-hub/@me"))
            .await
    }

    /// Gives Discord the public half of this sign-in's verification key, so
    /// others' clients can tell it's this account's.
    pub(crate) async fn upload_voice_key(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/voice/public-keys"),
            body,
        ))
        .await
    }

    /// Asks Discord to review a violation, saying why (its appeal signal)
    /// and, if written, a note.
    pub async fn request_review(&self, violation: &str, signal: u8, note: &str) -> Result<()> {
        let path = format!("/safety-hub/request-review/{}", encode(violation));
        let body = json!({"signal": signal, "user_input": note});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Starts confirming the account's age with Discord's partner; the page
    /// that does it comes back.
    pub async fn verify_age(&self) -> Result<String> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/age-verification/verify"),
                &json!({}),
            ))
            .await?;
        answer["verification_webview_url"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no page to confirm the age on")
    }

    /// Bot Accounts: up to 1000 of a server's members after the user
    /// `after`, by id, as `GET /guilds/{id}/members` lists them to a bot
    /// with the Server Members intent.
    pub(crate) async fn bot_members(&self, guild: &str, after: Option<&str>) -> Result<Value> {
        let path = format!(
            "/guilds/{guild}/members?limit=1000&after={}",
            after.unwrap_or("0")
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Bot Accounts: the bot's own application, whose `flags` say which
    /// privileged intents it has.
    pub(crate) async fn bot_application(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/applications/@me"))
            .await
    }

    /// The account's settings, `PreloadedUserSettings`, in base64.
    pub async fn user_settings(&self) -> Result<String> {
        let answer = self
            .json(self.request(Method::GET, "/users/@me/settings-proto/1"))
            .await?;
        Ok(answer["settings"].as_str().unwrap_or_default().to_owned())
    }

    /// Replaces the top-level fields `settings`, base64
    /// `PreloadedUserSettings`, holds, each whole.
    pub async fn set_user_settings(&self, settings: &str) -> Result<()> {
        let body = json!({"settings": settings});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/settings-proto/1"),
            &body,
        ))
        .await
        .map(drop)
    }

    /// The account's second settings, `FrecencyUserSettings`, in base64.
    pub async fn frecency_settings(&self) -> Result<String> {
        let answer = self
            .json(self.request(Method::GET, "/users/@me/settings-proto/2"))
            .await?;
        Ok(answer["settings"].as_str().unwrap_or_default().to_owned())
    }

    /// Replaces the fields `settings`, base64 `FrecencyUserSettings`, holds.
    pub async fn set_frecency_settings(&self, settings: &str) -> Result<()> {
        let body = json!({"settings": settings});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/settings-proto/2"),
            &body,
        ))
        .await
        .map(drop)
    }

    /// The services linked to this account, as READY's `connected_accounts`.
    pub(crate) async fn connections(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/connections"))
            .await
    }

    /// Shows the connection `id` of `kind` on the profile or not, or another
    /// of its choices, as `body` says; the connection as changed comes back.
    pub(crate) async fn change_connection(
        &self,
        kind: &str,
        id: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/users/@me/connections/{}/{}", encode(kind), encode(id));
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Unlinks the connection `id` of `kind`.
    pub(crate) async fn delete_connection(&self, kind: &str, id: &str) -> Result<()> {
        let path = format!("/users/@me/connections/{}/{}", encode(kind), encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The page on `kind`'s service that links an account of it, `handle`'s
    /// where the service needs to know whose.
    pub(crate) async fn authorize_connection(
        &self,
        kind: &str,
        handle: Option<&str>,
    ) -> Result<String> {
        let mut path = format!("/connections/{}/authorize", encode(kind));
        if let Some(handle) = handle {
            path.push_str("?handle=");
            path.push_str(&encode(handle));
        }
        let answer = self.json(self.request(Method::GET, &path)).await?;
        crate::changes::text("/connections/:x/authorize", &answer, "url")
            .map(str::to_owned)
            .context("Discord's answer had no page")
    }

    /// Links `domain`, which has to show its proof: without one it's refused
    /// with [`super::failures::Unproved`].
    pub(crate) async fn link_domain(&self, domain: &str) -> Result<()> {
        let path = format!("/users/@me/connections/domain/{}", encode(domain));
        self.empty(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// Joins the server of a connection's integration.
    pub(crate) async fn join_integration(&self, id: &str) -> Result<()> {
        let path = format!("/integrations/{}/join", encode(id));
        self.empty(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// The applications this account authorized.
    pub(crate) async fn oauth_tokens(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/oauth2/tokens")).await
    }

    /// Revokes the authorization `id`.
    pub(crate) async fn delete_oauth_token(&self, id: &str) -> Result<()> {
        let path = format!("/oauth2/tokens/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Turns a confirmation into the token a request held back for
    /// two-factor authentication goes again with: `data` is the code, the
    /// password or the backup code, by `method`.
    pub async fn finish_mfa(
        &self,
        ticket: &str,
        method: mfa::Method,
        data: &str,
    ) -> Result<String> {
        let body = json!({"ticket": ticket, "mfa_type": method.name(), "data": data});
        let answer = self
            .json(with_json(self.request(Method::POST, "/mfa/finish"), &body))
            .await?;
        crate::changes::text("/mfa/finish", &answer, "token")
            .map(str::to_owned)
            .context("Discord gave no token for the confirmation")
    }

    /// Has Discord text a code for a ticket, a request's or a sign-in's or
    /// password reset's (`POST /auth/mfa/sms/send`, which takes no login);
    /// it answers with the phone number it went to, partly hidden.
    pub async fn send_mfa_sms(&self, ticket: &str) -> Result<String> {
        let body = json!({"ticket": ticket});
        let answer = self
            .json(with_json(
                self.sign_in(Method::POST, "/auth/mfa/sms/send").await,
                &body,
            ))
            .await?;
        Ok(answer["phone"].as_str().unwrap_or_default().to_owned())
    }

    /// Changes this account's user: its display name and avatar, as
    /// Discord's profile editor sends them. Discord answers with the user,
    /// and USER_UPDATE.
    pub async fn modify_me(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::PATCH, "/users/@me"), body))
            .await
    }

    /// Changes this account's main profile: its bio, pronouns, banner and
    /// banner colour. Discord answers with the profile, and USER_UPDATE.
    pub async fn modify_profile_me(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/profile"),
            body,
        ))
        .await
    }
}
