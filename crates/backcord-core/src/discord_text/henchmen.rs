//! Summon Henchmen on Discord (see `crate::henchmen`): each saved account
//! summoned signs in on its own gateway session and joins this account's
//! voice channel, unmuted, without its audio or video.

use std::sync::Arc;

use backcord_discord::{
    alt_viewer::{self, ChannelStatus, Control, Follow, InviteSource},
    henchman_profile,
    service::Discord,
};
use tokio::{sync::oneshot, time::Duration};

use super::*;
use crate::henchmen::{HenchAnswer, HenchAsk, HenchProfile};

/// The saved login of the account `account`.
async fn login(account: &str) -> anyhow::Result<String> {
    let account = account.to_owned();
    tokio::task::spawn_blocking(move || backcord_discord::token::saved_login(&account)).await?
}

/// The wait between one account's sign-in and the next's, so they come
/// one after another rather than all at once.
const STAGGER: Duration = Duration::from_millis(700);

/// A henchman's fake stream: keyframes of a 2 by 2 black picture, two so
/// their pictures' ids take turns as an encoder's do, H264 in Annex B.
fn blank_keyframes() -> anyhow::Result<Vec<Vec<u8>>> {
    use crate::encode::{Colours, Effort, Encoder};
    let side = backcord_discord::alt_viewer::LIVE_SIZE;
    let mut encoder = Encoder::new(
        backcord_discord::rtp::Codec::H264,
        side,
        side,
        1,
        30,
        Effort::Light,
        false,
        Colours::of_stream(side),
    )?;
    let black: Vec<u8> = [0, 0, 0, 255].repeat((side * side) as usize);
    let mut frames = Vec::new();
    for at in 0..8u64 {
        if let Some(frame) = encoder.encode(&black, at * crate::encode::CLOCK, true)? {
            frames.push(frame.data.to_vec());
        }
        if frames.len() == 2 {
            break;
        }
    }
    anyhow::ensure!(!frames.is_empty(), "the encoder gave no picture");
    Ok(frames)
}

/// A henchman's profile as Discord's side takes it.
fn written_profile(profile: HenchProfile) -> henchman_profile::Profile {
    henchman_profile::Profile {
        display_name: profile.display_name,
        nick: profile.nick,
        bio: profile.bio,
        pronouns: profile.pronouns,
        tag: profile.tag,
        tags: Vec::new(),
    }
}

/// One summoned: what stops it, and what it's told while there.
struct Summoned {
    stop: oneshot::Sender<()>,
    control: tokio::sync::watch::Sender<Control>,
}

/// Auto Voice Status as a henchman keeps it.
fn channel_status(wanted: crate::henchmen::HenchStatus) -> ChannelStatus {
    ChannelStatus {
        status: wanted.status,
        plain: wanted.plain,
        excluded: wanted.excluded,
    }
}

/// The accounts summoned, by account id, and the fake stream's pictures
/// once made.
#[derive(Default)]
pub(super) struct Henchmen {
    summoned: std::collections::HashMap<String, Summoned>,
    pictures: Option<Arc<Vec<Vec<u8>>>>,
}

impl Drop for Henchmen {
    fn drop(&mut self) {
        self.dismiss();
    }
}

impl Henchmen {
    fn dismiss(&mut self) {
        for (_, summoned) in self.summoned.drain() {
            let _ = summoned.stop.send(());
        }
    }

    /// The fake stream's pictures, made the first time; none when the
    /// encoder can't.
    fn pictures(&mut self) -> Option<Arc<Vec<Vec<u8>>>> {
        if self.pictures.is_none() {
            self.pictures = blank_keyframes()
                .inspect_err(|error| {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "henchmen go without their stream"
                    );
                })
                .ok()
                .map(Arc::new);
        }
        self.pictures.clone()
    }

    /// Tells every one summoned, or the one `account`, what `change` does.
    fn tell(&self, account: Option<&str>, change: impl Fn(&mut Control)) {
        for (id, summoned) in &self.summoned {
            if account.is_none_or(|account| account == id) {
                summoned.control.send_modify(&change);
            }
        }
    }

    pub(super) fn command(
        &mut self,
        ask: HenchAsk,
        discord: &Discord,
        events: &UnboundedSender<Event>,
    ) {
        match ask {
            HenchAsk::Dismiss => self.dismiss(),
            HenchAsk::Media { camera, live } => {
                let pictures = live.then(|| self.pictures()).flatten();
                self.tell(None, |control| {
                    control.camera = camera;
                    control.live.clone_from(&pictures);
                });
            }
            HenchAsk::Move {
                account,
                guild,
                channel,
            } => self.tell(Some(&account), |control| {
                control.parked = Some((guild.clone(), channel.clone()));
            }),
            HenchAsk::Recall => self.tell(None, |control| control.parked = None),
            HenchAsk::VoiceStatus(wanted) => {
                let wanted = wanted.map(channel_status);
                self.tell(None, |control| control.status.clone_from(&wanted));
            }
            HenchAsk::ReadProfile { account, guild } => {
                let sent = events.clone();
                tokio::spawn(async move {
                    let result = async {
                        let token = login(&account).await?;
                        henchman_profile::read(&token, guild.as_deref()).await
                    }
                    .await
                    .map(|read| HenchProfile {
                        display_name: read.display_name,
                        nick: read.nick,
                        bio: read.bio,
                        pronouns: read.pronouns,
                        tag: read.tag,
                        tags: read.tags,
                    })
                    .map_err(|error| format!("{error:#}"));
                    let _ = sent.send(Event::Henchmen(HenchAnswer::Profile { account, result }));
                });
            }
            HenchAsk::SaveProfile {
                account,
                guild,
                edit,
            } => {
                let sent = events.clone();
                tokio::spawn(async move {
                    let result = async {
                        let token = login(&account).await?;
                        let written = henchman_profile::Edit {
                            profile: written_profile(edit.profile),
                            avatar: edit.avatar,
                            before: edit.before.map(written_profile),
                        };
                        henchman_profile::write(&token, guild.as_deref(), &written).await
                    }
                    .await
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "a henchman's profile didn't change"
                        );
                        format!("{error:#}")
                    });
                    let _ = sent.send(Event::Henchmen(HenchAnswer::Saved { account, result }));
                });
            }
            HenchAsk::Summon {
                summons,
                accounts,
                guild,
                channel,
                stay,
                camera,
                live,
                voice_status,
            } => {
                self.dismiss();
                let voice_status = voice_status.map(channel_status);
                // The fake stream's pictures, made once for all of them.
                let live = live.then(|| self.pictures()).flatten();
                let me = discord
                    .snapshots()
                    .borrow()
                    .user_id
                    .clone()
                    .unwrap_or_default();
                let invite = Arc::new(InviteSource::new(
                    discord.clone(),
                    guild.clone(),
                    channel.clone(),
                ));
                let mut wait = Duration::ZERO;
                for (place, account) in accounts.into_iter().enumerate() {
                    if place > 0 {
                        wait += STAGGER;
                    }
                    let (stop, stopped) = oneshot::channel();
                    let (control, told) = tokio::sync::watch::channel(Control {
                        camera,
                        live: live.clone(),
                        parked: None,
                        status: voice_status.clone(),
                    });
                    self.summoned
                        .insert(account.clone(), Summoned { stop, control });
                    let (sent, me, guild, channel, invite) = (
                        events.clone(),
                        me.clone(),
                        guild.clone(),
                        channel.clone(),
                        invite.clone(),
                    );
                    tokio::spawn(async move {
                        let mut stopped = stopped;
                        let say = {
                            let (sent, account) = (sent.clone(), account.clone());
                            move |note| {
                                let _ = sent.send(Event::Henchmen(HenchAnswer::Status {
                                    summons,
                                    account: account.clone(),
                                    note,
                                }));
                            }
                        };
                        // Its turn waited for and its login read, unless it's
                        // dismissed first: then it never comes at all.
                        let login = tokio::select! {
                            login = async {
                                tokio::time::sleep(wait).await;
                                let account = account.clone();
                                tokio::task::spawn_blocking(move || {
                                    backcord_discord::token::saved_login(&account)
                                })
                                .await
                                .map_err(anyhow::Error::from)
                                .and_then(|login| login)
                            } => login,
                            _ = &mut stopped => return,
                        };
                        match login {
                            Ok(token) => {
                                let follow = Follow {
                                    watch: false,
                                    quiet: false,
                                    stay,
                                    control: Some(told),
                                    invite: Some(invite),
                                };
                                alt_viewer::run(
                                    token,
                                    me,
                                    Some((guild, channel)),
                                    follow,
                                    stopped,
                                    move |status| {
                                        say(super::badge_farm::alt_note(status));
                                    },
                                )
                                .await;
                            }
                            Err(error) => {
                                say(crate::badge_farm::AltNote::Ended(Some(format!(
                                    "{error:#}"
                                ))));
                            }
                        }
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// The fake stream's pictures are H264 keyframes in Annex B, as the
    /// stream's sender takes them.
    #[test]
    fn the_fake_streams_pictures_are_h264_keyframes() {
        let frames = super::blank_keyframes().expect("encoded");
        assert!(!frames.is_empty());
        for frame in &frames {
            assert!(frame.starts_with(&[0, 0, 0, 1]) || frame.starts_with(&[0, 0, 1]));
            assert!(frame.len() < 1_000, "a few bytes: {}", frame.len());
        }
    }
}
