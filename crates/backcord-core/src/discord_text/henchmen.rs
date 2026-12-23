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
use crate::henchmen::{HenchAnswer, HenchAsk, HenchProfile, ReactTally};

/// The saved login of the account `account`.
pub(super) async fn login(account: &str) -> anyhow::Result<String> {
    let account = account.to_owned();
    tokio::task::spawn_blocking(move || backcord_discord::token::saved_login(&account)).await?
}

/// The wait between one account's sign-in and the next's, in ms, at
/// random: they come one after another rather than in a burst.
const STAGGER: std::ops::RangeInclusive<u64> = 300..=700;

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

/// Counts in `tally` what one henchman of "react with all" did: reacted
/// at least once, or why not.
fn count(
    tally: &mut ReactTally,
    done: anyhow::Result<Option<backcord_discord::hench_react::Reacted>>,
) {
    match done {
        Ok(Some(done)) if done.done > 0 => {
            tally.reacted += 1;
            if done.refused > 0 {
                tally.partly += 1;
            }
        }
        Ok(Some(done)) if done.refused > 0 => tally.refused += 1,
        Ok(Some(_)) => {}
        Ok(None) => tally.blind += 1,
        Err(error) => {
            tracing::warn!(
                target: "backcord::henchmen",
                error = format!("{error:#}"),
                "a henchman didn't react"
            );
            tally.failed += 1;
        }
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

    /// "React with all": each of `accounts` signs in with its saved login,
    /// over REST alone, and adds or takes back `found`'s reactions (the
    /// message's id, and its reactions as Discord's API takes them) in the
    /// chat `room` (`backcord_discord::hench_react`). They start one after
    /// another, 0.5 to 2 s apart at random, and each reacts calmly; a
    /// first answer says they started. Those that can't see the chat are
    /// skipped; the last answer counts those that reacted.
    pub(super) fn react(
        accounts: Vec<String>,
        room: &str,
        found: Option<(String, Vec<String>)>,
        add: bool,
        events: &UnboundedSender<Event>,
    ) {
        let asked = u32::try_from(accounts.len()).unwrap_or(u32::MAX);
        let answer = move |tally: ReactTally, emojis: usize| {
            Event::Henchmen(HenchAnswer::Reacted {
                add,
                accounts: asked,
                emojis: u32::try_from(emojis).unwrap_or(u32::MAX),
                tally,
            })
        };
        let place = crate::discord::parse_room(room);
        let (Some((_, channel)), Some((message, emojis))) =
            (place, found.filter(|(_, emojis)| !emojis.is_empty()))
        else {
            tracing::info!(
                target: "backcord::henchmen",
                room,
                "react with all: the message isn't loaded or has no reactions"
            );
            let _ = events.send(answer(ReactTally::default(), 0));
            return;
        };
        tracing::info!(
            target: "backcord::henchmen",
            room,
            message,
            ?emojis,
            add,
            henchmen = accounts.len(),
            "react with all"
        );
        let _ = events.send(Event::Henchmen(HenchAnswer::Started {
            add,
            accounts: asked,
            emojis: u32::try_from(emojis.len()).unwrap_or(u32::MAX),
        }));
        // Bound before the task: the thread's generator isn't Send.
        let starts = backcord_discord::hench_react::starts(accounts.len(), &mut rand::rng());
        let (channel, message): (Arc<str>, Arc<str>) = (channel.into(), message.into());
        let emojis: Arc<[String]> = emojis.into();
        let sent = events.clone();
        tokio::spawn(async move {
            let mut each = tokio::task::JoinSet::new();
            for (account, start) in accounts.into_iter().zip(starts) {
                let (channel, message, emojis) = (channel.clone(), message.clone(), emojis.clone());
                each.spawn(async move {
                    tokio::time::sleep(start).await;
                    let token = login(&account).await?;
                    backcord_discord::hench_react::react_all(
                        &account, &token, &channel, &message, &emojis, add,
                    )
                    .await
                });
            }
            let mut tally = ReactTally::default();
            while let Some(joined) = each.join_next().await {
                count(
                    &mut tally,
                    joined.map_err(anyhow::Error::from).and_then(|done| done),
                );
            }
            tracing::info!(target: "backcord::henchmen", ?tally, "react with all ended");
            let _ = sent.send(answer(tally, emojis.len()));
        });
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
            // The chat looks the message up first (`Chat::command`).
            HenchAsk::React {
                accounts,
                room,
                add,
                ..
            } => Self::react(accounts, &room, None, add, events),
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
                    .map_err(|error| super::in_words(&error));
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
                        error.to_string()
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
                        wait += Duration::from_millis(rand::random_range(STAGGER));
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
                                login(&account).await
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
                                say(crate::badge_farm::AltNote::Ended(Some(super::in_words(
                                    &error,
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
    use backcord_discord::hench_react::Reacted;

    use crate::henchmen::ReactTally;

    /// Each henchman counts once, by why it didn't react if it didn't; one
    /// that reacted with some but not all counts as partly refused.
    #[test]
    fn react_with_all_counts_why_henchmen_did_nothing() {
        let mut tally = ReactTally::default();
        for _ in 0..20 {
            super::count(
                &mut tally,
                Ok(Some(Reacted {
                    refused: 2,
                    ..Reacted::default()
                })),
            );
        }
        super::count(&mut tally, Ok(None));
        assert_eq!((tally.reacted, tally.refused, tally.blind), (0, 20, 1));
        assert!(tally.why_none().unwrap().contains("refused"));
        super::count(
            &mut tally,
            Ok(Some(Reacted {
                done: 1,
                refused: 1,
            })),
        );
        assert_eq!((tally.reacted, tally.partly), (1, 1));
        assert_eq!(tally.why_none(), None);
    }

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
