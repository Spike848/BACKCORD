//! The account and its security, as Discord's Account Info, Password &
//! Security and Account Status settings read and change it: the account's
//! email, phone and age group, its standing and violations, listing and
//! signing out devices, the username, email, phone and password,
//! two-factor authentication with an authenticator app, texted codes or
//! security keys, and disabling or deleting the account.
//! Discord may hold any of them back for two-factor authentication, which
//! asks the person first ([`Discord::stepping_up`]). Passwords and codes
//! go to Discord and nowhere else: never into a log. See "Account security"
//! in docs/discord/README.md.

use backcord_discord::security;

use super::*;
use crate::chat::{
    AccountAnswer, AccountChange, AccountInfo, AgeGroup, Appeal, BackupCode, Device, SecurityKey,
    Standing, StandingState, Violation,
};

/// Carries out a command about the account's security, or gives back any
/// other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let work = match command {
        Command::Discord(DiscordCommand::Devices) => Work::Devices,
        Command::Discord(DiscordCommand::LogOutDevices(hashes)) => Work::LogOut(hashes),
        Command::Discord(DiscordCommand::CheckUsername(username)) => Work::Check(username),
        Command::Discord(DiscordCommand::ChangeAccount(change)) => Work::Change(change),
        Command::Discord(DiscordCommand::AccountInfo) => Work::Info,
        Command::Discord(DiscordCommand::Standing) => Work::Standing,
        other => return Some(other),
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(work.failed(why.to_owned()));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let event = work.run(&discord).await;
        let _ = events.send(event);
    });
    None
}

enum Work {
    Devices,
    LogOut(Vec<String>),
    Check(String),
    Change(AccountChange),
    Info,
    Standing,
}

impl Work {
    fn failed(self, why: String) -> Event {
        match self {
            Work::Devices => Event::Devices(Err(why)),
            Work::LogOut(hashes) => Event::DevicesLoggedOut {
                hashes,
                result: Err(why),
            },
            Work::Check(username) => Event::UsernameChecked {
                username,
                taken: Err(why),
            },
            Work::Change(AccountChange::AcceptAgreements) => Event::AgreementsAccepted(Err(why)),
            Work::Change(_) => Event::AccountChanged(Err(why)),
            Work::Info => Event::AccountInfo(Err(why)),
            Work::Standing => Event::Standing(Err(why)),
        }
    }

    async fn run(self, discord: &Discord) -> Event {
        let words = |error: anyhow::Error| error.to_string();
        match self {
            Work::Devices => Event::Devices(
                discord
                    .devices()
                    .await
                    .map(|devices| devices.into_iter().map(device).collect())
                    .map_err(|error| format!("Couldn't list your devices: {error}")),
            ),
            Work::LogOut(hashes) => {
                let result = discord
                    .stepping_up(|| discord.log_out_devices(&hashes))
                    .await
                    .map_err(words);
                if let Err(error) = &result {
                    tracing::info!(error, "Discord kept the devices signed in");
                }
                Event::DevicesLoggedOut { hashes, result }
            }
            Work::Check(username) => {
                let taken = discord.username_taken(&username).await.map_err(words);
                Event::UsernameChecked { username, taken }
            }
            Work::Info => Event::AccountInfo(
                discord
                    .account_info()
                    .await
                    .map(|(info, keys)| account_info(info, keys))
                    .map_err(|error| format!("Couldn't read your account: {error}")),
            ),
            Work::Standing => Event::Standing(
                discord
                    .safety_hub()
                    .await
                    .map(standing)
                    .map_err(|error| format!("Couldn't read your account status: {error}")),
            ),
            Work::Change(change) => {
                let agreements = matches!(change, AccountChange::AcceptAgreements);
                let result = change_account(discord, change).await.map_err(words);
                if let Err(error) = &result {
                    tracing::info!(error, "Discord kept the account as it was");
                }
                if agreements {
                    Event::AgreementsAccepted(result.map(|_| ()))
                } else {
                    Event::AccountChanged(result)
                }
            }
        }
    }
}

async fn change_account(discord: &Discord, change: AccountChange) -> anyhow::Result<AccountAnswer> {
    let done = |()| AccountAnswer::Done;
    Ok(match change {
        AccountChange::Username { username, password } => discord
            .stepping_up(|| discord.change_username(&username, &password))
            .await
            .map(done)?,
        AccountChange::Password { current, new } => discord
            .stepping_up(|| discord.change_password(&current, &new))
            .await
            .map(done)?,
        AccountChange::SendEmailCode => discord.send_email_code().await.map(done)?,
        AccountChange::VerifyEmailCode(code) => {
            AccountAnswer::EmailToken(discord.verify_email_code(code.trim()).await?)
        }
        AccountChange::Email {
            email,
            password,
            token,
        } => discord
            .stepping_up(|| discord.change_email(email.trim(), &password, token.as_deref()))
            .await
            .map(done)?,
        AccountChange::CheckTotpPassword(password) => {
            discord.check_totp_password(&password).await?;
            AccountAnswer::PasswordChecked {
                secret: security::new_totp_secret(),
            }
        }
        AccountChange::EnableTotp {
            password,
            secret,
            code,
        } => {
            let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
            let codes = discord.enable_totp(&password, &secret, &code).await?;
            AccountAnswer::BackupCodes(codes.into_iter().map(backup_code).collect())
        }
        AccountChange::DisableTotp => discord
            .stepping_up(|| discord.disable_totp())
            .await
            .map(done)?,
        AccountChange::BackupCodesChallenge(password) => {
            AccountAnswer::BackupNonce(discord.backup_codes_challenge(&password).await?)
        }
        AccountChange::BackupCodes { key, nonce } => {
            let codes = discord.backup_codes(key.trim(), &nonce).await?;
            AccountAnswer::BackupCodes(codes.into_iter().map(backup_code).collect())
        }
        AccountChange::Claim { email, password } => discord
            .change_email(email.trim(), &password, None)
            .await
            .map(done)?,
        AccountChange::ResendVerification => discord.resend_verification().await.map(done)?,
        AccountChange::AcceptAgreements => discord.accept_agreements().await.map(done)?,
        AccountChange::SendPhoneCode(phone) => discord.send_phone_code(&phone).await.map(done)?,
        AccountChange::VerifyPhone { phone, code } => {
            AccountAnswer::PhoneToken(discord.verify_phone(&phone, code.trim()).await?)
        }
        AccountChange::AddPhone { token, password } => {
            discord.add_phone(&token, &password).await.map(done)?
        }
        AccountChange::RemovePhone(password) => discord
            .stepping_up(|| discord.remove_phone(&password))
            .await
            .map(done)?,
        AccountChange::Sms { on, password } => discord
            .stepping_up(|| discord.set_sms_mfa(on, &password))
            .await
            .map(done)?,
        AccountChange::AddKey(name) => {
            let (ticket, options) = discord.stepping_up(|| discord.start_security_key()).await?;
            let credential = backcord_discord::webauthn::register(&options).await?;
            let codes = discord
                .finish_security_key(name.trim(), &ticket, &credential)
                .await?;
            if codes.is_empty() {
                AccountAnswer::Done
            } else {
                AccountAnswer::BackupCodes(codes.into_iter().map(backup_code).collect())
            }
        }
        AccountChange::RemoveKey(id) => discord
            .stepping_up(|| discord.remove_security_key(&id))
            .await
            .map(done)?,
        AccountChange::RenameKey { id, name } => discord
            .stepping_up(|| discord.rename_security_key(&id, name.trim()))
            .await
            .map(done)?,
        AccountChange::FindLogin(fingerprint) => {
            AccountAnswer::LoginFound(discord.remote_login(&fingerprint).await?)
        }
        AccountChange::AnswerLogin {
            handshake,
            approve: true,
        } => discord
            .answer_remote_login(&handshake, true)
            .await
            .map(done)?,
        // Its dialog closed already: a failure says nothing more.
        AccountChange::AnswerLogin {
            handshake,
            approve: false,
        } => {
            if let Err(error) = discord.answer_remote_login(&handshake, false).await {
                tracing::debug!(%error, "Discord didn't take the login turned down");
            }
            AccountAnswer::LoginTurnedDown
        }
        AccountChange::RemoveAccount { delete, password } => discord
            .stepping_up(|| discord.remove_account(delete, &password))
            .await
            .map(done)?,
        AccountChange::RequestReview {
            violation,
            signal,
            note,
        } => discord
            .request_review(&violation, signal, note.trim())
            .await
            .map(done)?,
        AccountChange::VerifyAge => AccountAnswer::Page(discord.verify_age().await?),
    })
}

fn account_info(info: security::AccountInfo, keys: Vec<security::SecurityKey>) -> AccountInfo {
    AccountInfo {
        email: info.email,
        phone: info.phone,
        verified: info.verified,
        bounced: info.bounced,
        sms: info.sms,
        age: match info.age {
            1 => AgeGroup::Unconfirmed,
            2 => AgeGroup::Teen,
            3 => AgeGroup::Adult,
            4 => AgeGroup::AssignedAdult,
            _ => AgeGroup::Unknown,
        },
        keys: keys
            .into_iter()
            .map(|key| SecurityKey {
                id: key.id,
                name: key.name,
                last_used: key
                    .last_used
                    .as_deref()
                    .and_then(backcord_discord::message::iso_ms),
            })
            .collect(),
    }
}

pub(crate) fn standing(hub: backcord_discord::safety_hub::SafetyHub) -> Standing {
    use backcord_discord::safety_hub::Appeal as Found;
    Standing {
        state: match hub.state {
            500.. => StandingState::Suspended,
            400.. => StandingState::AtRisk,
            300.. => StandingState::VeryLimited,
            200.. => StandingState::Limited,
            _ => StandingState::AllGood,
        },
        violations: hub
            .violations
            .into_iter()
            .map(|found| Violation {
                at: Some(backcord_discord::message::snowflake_ms(&found.id)).filter(|at| *at > 0),
                expires: found
                    .expires
                    .as_deref()
                    .and_then(backcord_discord::message::iso_ms),
                id: found.id,
                description: found.description,
                server: found.server,
                explainer: found.explainer,
                actions: found.actions,
                appeal: match found.appeal {
                    Found::InApp => Appeal::InApp,
                    Found::Web => Appeal::Web,
                    Found::AgeCheck => Appeal::AgeCheck,
                    Found::Pending => Appeal::Pending,
                    Found::Upheld => Appeal::Upheld,
                    Found::Removed => Appeal::Removed,
                    Found::No => Appeal::No,
                },
            })
            .collect(),
    }
}

fn device(device: security::Device) -> Device {
    Device {
        id: device.id_hash,
        os: device.os,
        platform: device.platform,
        location: device.location,
        last_used: device
            .last_used
            .as_deref()
            .and_then(backcord_discord::message::iso_ms),
        current: false,
    }
}

fn backup_code(code: security::BackupCode) -> BackupCode {
    BackupCode {
        code: code.code,
        consumed: code.consumed,
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::NOT_DISCORD;
    use super::*;

    #[test]
    fn changes_never_show_their_secrets() {
        let change = AccountChange::Password {
            current: "hunter2".into(),
            new: "hunter3".into(),
        };
        assert_eq!(format!("{change:?}"), "Password");
        let answer = AccountAnswer::EmailToken("token".into());
        assert_eq!(format!("{answer:?}"), "EmailToken");
    }

    #[tokio::test]
    async fn without_discord_each_fails_with_why() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let rest = command(
            Command::Discord(DiscordCommand::Devices),
            Err(NOT_DISCORD),
            &events,
        );
        assert!(rest.is_none());
        assert!(matches!(
            received.recv().await,
            Some(Event::Devices(Err(why))) if why == NOT_DISCORD
        ));
    }
}
