//! BadgeFarmer's dialog in Extra Features: this account's Game Time, Game
//! Variety and Streaming badges, Game Time's live run with its games, and
//! Game Variety's claim. Ported from aboveproof's BadgeFarmer (GPL-3.0);
//! see `backcord_core::badge_farm`.

use backcord_core::{
    application::FarmInput,
    badge_farm::{AltNote, FarmMode, MAX_SLOTS, Track},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length,
    widget::{column, row, text},
};

use super::{Page, Pref, pref};
use crate::{
    app::Message,
    controls::{Kind, action, choices_within, slider},
    form,
};

/// The game search's field.
const SEARCH: &str = "badge-farm-search";
/// How wide a row of tiers may be.
const ROW: f32 = 520.0;

fn input(input: FarmInput) -> Message {
    pref(Pref::BadgeFarm(input))
}

/// `ms` as hours and minutes.
fn duration(ms: u64) -> String {
    let minutes = ms / 60_000;
    format!("{}h {:02}m", minutes / 60, minutes % 60)
}

impl<'a> Page<'a> {
    /// BadgeFarmer's settings and runs, in its dialog.
    pub(super) fn badge_farm_options(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let farm = &self.cx.state.badge_farm;
        let running = farm.run.is_some();
        let mut options: Vec<Element<'a, Message>> = vec![form::heading(theme, tr("YOUR BADGES"))];
        match &farm.progress {
            None if farm.loading => options.push(form::note(theme, tr("Reading your badges..."))),
            None => {}
            Some(Err(error)) => options.push(form::error(theme, t(error)).into()),
            Some(Ok(_)) => {
                for track in Track::ALL {
                    let progress = farm.track(track);
                    let tier = progress.and_then(|progress| progress.tier).map_or_else(
                        || tr("No tier yet").to_owned(),
                        |at| t(track.tiers()[at].name),
                    );
                    let current = farm.current(track);
                    let next = track
                        .tiers()
                        .iter()
                        .find(|tier| f64::from(tier.at) > current)
                        .map(|next| {
                            t(format!(
                                "next: {} at {} {}",
                                next.name,
                                next.at,
                                track.unit()
                            ))
                        })
                        .unwrap_or_else(|| tr("every tier reached").to_owned());
                    options.push(
                        row![
                            text(t(track.name()))
                                .size(15)
                                .width(Length::Fixed(130.0))
                                .color(theme.text),
                            text(tier)
                                .size(15)
                                .width(Length::Fixed(130.0))
                                .color(theme.text),
                            text(format!("{current:.1} {} · {next}", t(track.unit())))
                                .size(13)
                                .color(theme.secondary),
                        ]
                        .spacing(8)
                        .into(),
                    );
                }
            }
        }
        options.push(
            row![
                action(
                    theme,
                    tr("Sync Profile"),
                    Kind::Plain,
                    (!farm.loading).then(|| input(FarmInput::Sync)),
                ),
                action(
                    theme,
                    tr("Reset Local Cache"),
                    Kind::Ghost,
                    (!running && !farm.ledger.user.is_empty())
                        .then(|| input(FarmInput::ResetLocal)),
                ),
            ]
            .spacing(8)
            .into(),
        );
        options.push(form::note(
            theme,
            tr("Discord updates the badges 24 to 48 hours after the time is counted. Keep \"Share your detected activity\" on in Activity Privacy, \"Use data to personalize my Discord experience\" on in Data & Privacy, and your status anything but Invisible."),
        ));

        if let Some((reached, words)) = &farm.ended {
            let words = t(words);
            options.push(if *reached {
                form::note(theme, words)
            } else {
                form::error(theme, words).into()
            });
        }

        if let Some(run) = &farm.run {
            options.push(form::heading(theme, tr("RUNNING")));
            let games = run.games.join(", ");
            let line = match run.mode {
                Some(FarmMode::Time) => t(format!(
                    "Game Time: {} of {} · {} heartbeats · {}",
                    duration(run.done_ms),
                    duration(run.needed_ms),
                    run.beats,
                    games
                )),
                _ => t(format!(
                    "Game Variety: {} of {} games · {}",
                    run.done_games, run.needed_games, games
                )),
            };
            options.push(text(line).size(14).color(theme.text).into());
            if let Some(note) = &run.note {
                options.push(form::error(theme, t(note)).into());
            }
            options.push(
                action(
                    theme,
                    tr("Stop"),
                    Kind::Danger,
                    Some(input(FarmInput::Stop)),
                )
                .into(),
            );
        }

        // Game Time.
        options.push(form::heading(theme, tr("GAME TIME")));
        options.push(form::note(
            theme,
            tr("Live idle: up to five Windows games show as played on your profile, with the heartbeats Discord's desktop client sends, one hour an hour. Discord counts overlapping games once, so more games don't add hours but each one counts for Game Variety. Without games chosen, unused ones are picked and changed every 12 hours."),
        ));
        let names: Vec<&str> = Track::Time
            .tiers()
            .iter()
            .map(|tier| tr(tier.name))
            .collect();
        options.push(choices_within(
            theme,
            &names,
            farm.ledger.time_target,
            ROW,
            |at| input(FarmInput::Target(Track::Time, at)),
        ));
        if farm.ledger.pinned.is_empty() {
            options.push(
                slider(
                    tr("Games at once"),
                    u32::from(farm.ledger.slots.max(1)),
                    u32::from(MAX_SLOTS),
                    |value| input(FarmInput::Slots(u8::try_from(value.max(1)).unwrap_or(1))),
                )
                .unit("")
                .mark(false)
                .view(theme),
            );
        }
        options.push(
            form::field(
                theme,
                SEARCH,
                tr("Search a game to show (optional)"),
                &farm.search,
            )
            .padding([8.0, 10.0])
            .on_input(|typed| input(FarmInput::Search(typed)))
            .into(),
        );
        match &farm.found {
            Some(Err(error)) => options.push(form::error(theme, t(error)).into()),
            Some(Ok(found)) => {
                if found.is_empty() {
                    options.push(form::note(theme, tr("No game by that name.")));
                }
                let full = farm.ledger.pinned.len() >= usize::from(MAX_SLOTS);
                for game in found {
                    let pinned = farm.ledger.pinned.iter().any(|known| known.id == game.id);
                    options.push(
                        row![
                            text(game.name.clone())
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill),
                            action(
                                theme,
                                if pinned { tr("Chosen") } else { tr("Choose") },
                                Kind::Plain,
                                (!pinned && !full && !running)
                                    .then(|| input(FarmInput::Pin(game.clone()))),
                            ),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
            }
            None => {}
        }
        if !farm.ledger.pinned.is_empty() {
            let mut chips = row![].spacing(6);
            for game in &farm.ledger.pinned {
                chips = chips.push(action(
                    theme,
                    format!("{} ✕", game.name),
                    Kind::Plain,
                    (!running).then(|| input(FarmInput::Unpin(game.id.clone()))),
                ));
            }
            options.push(
                column![
                    text(tr("Chosen games")).size(13).color(theme.secondary),
                    chips.wrap().vertical_spacing(6)
                ]
                .spacing(6)
                .into(),
            );
        }
        let ready = !running && !farm.ledger.user.is_empty();
        options.push(
            action(
                theme,
                tr("Start Game Time"),
                Kind::Primary,
                ready.then(|| input(FarmInput::StartTime)),
            )
            .into(),
        );

        // Game Variety.
        options.push(form::heading(theme, tr("GAME VARIETY")));
        options.push(form::note(
            theme,
            tr("Claims Windows games this account never played, a couple of minutes each, in a few seconds. Universalist is 100 games."),
        ));
        let names: Vec<&str> = Track::Variety
            .tiers()
            .iter()
            .map(|tier| tr(tier.name))
            .collect();
        options.push(choices_within(
            theme,
            &names,
            farm.ledger.variety_target,
            ROW,
            |at| input(FarmInput::Target(Track::Variety, at)),
        ));
        options.push(
            slider(
                tr("Minutes per game"),
                farm.ledger.variety_minutes.max(1),
                10,
                |value| input(FarmInput::VarietyMinutes(value.max(1))),
            )
            .unit(" min")
            .mark(false)
            .view(theme),
        );
        options.push(
            action(
                theme,
                tr("Start Variety"),
                Kind::Primary,
                ready.then(|| input(FarmInput::StartVariety)),
            )
            .into(),
        );

        // Streaming.
        options.push(form::heading(theme, tr("STREAMING")));
        options.push(form::note(
            theme,
            tr("Discord counts Streaming only from a real Go Live that someone watches, against its media servers. Go Live in a voice channel of a server of yours, on a single window rather than your screen, and watch it from a second account; start Game Time too and the same hours count for both badges."),
        ));
        options.push(form::note(
            theme,
            tr("Stream with a second account: join a voice channel, pick one of your saved accounts and press Start. BACKCORD goes live with a blank stream (2x2 pixels, one frame a second, no sound, nothing captured) unless you're already live, and the second account joins the call muted and deafened and watches it without receiving video or sound, so it costs almost no bandwidth, CPU, GPU or memory. Add the second account once with Switch Account so BACKCORD keeps its login."),
        ));
        let accounts: Vec<_> = self
            .cx
            .state
            .saved_accounts
            .iter()
            .filter(|account| account.id != farm.ledger.user)
            .collect();
        let alt_running = farm.alt_running();
        if accounts.is_empty() {
            options.push(form::note(theme, tr("No other saved account yet.")));
        } else {
            let names: Vec<&str> = accounts
                .iter()
                .map(|account| account.name.as_str())
                .collect();
            let chosen = accounts
                .iter()
                .position(|account| account.id == farm.ledger.stream_alt)
                .unwrap_or(usize::MAX);
            let ids: Vec<String> = accounts.iter().map(|account| account.id.clone()).collect();
            options.push(
                column![
                    text(tr("Second account")).size(13).color(theme.secondary),
                    choices_within(theme, &names, chosen, ROW, move |at| {
                        input(FarmInput::StreamAlt(
                            ids.get(at).cloned().unwrap_or_default(),
                        ))
                    }),
                ]
                .spacing(6)
                .into(),
            );
        }
        match &farm.alt {
            None => {}
            Some(AltNote::Ended(None)) => {
                options.push(form::note(theme, tr("The second account left the call.")));
            }
            Some(AltNote::Ended(Some(why))) => options.push(form::error(theme, t(why)).into()),
            Some(AltNote::Refused(name, why)) => {
                options.push(form::error(theme, t(format!("{}: {}", name, why.reason()))).into());
            }
            Some(AltNote::Joining(name)) => {
                options.push(form::note(
                    theme,
                    t(format!("{} is joining your server...", name)),
                ));
            }
            Some(AltNote::Captcha(name, _)) => {
                options.push(form::note(
                    theme,
                    t(format!(
                        "{} needs a captcha: solve it in the browser.",
                        name
                    )),
                ));
            }
            Some(AltNote::InCall(name)) => {
                options.push(form::note(theme, t(format!("{} is in your call.", name))));
            }
            Some(AltNote::Connecting) => {
                options.push(form::note(theme, tr("Connecting the second account...")));
            }
            Some(AltNote::WaitingCall(name)) => options.push(form::note(
                theme,
                t(format!(
                    "{} is connected and waits for you in a voice channel.",
                    name
                )),
            )),
            Some(AltNote::WaitingStream(name)) => options.push(form::note(
                theme,
                t(format!(
                    "{} is in your call and waits for your stream.",
                    name
                )),
            )),
            Some(AltNote::Watching(name)) => options.push(form::note(
                theme,
                t(format!(
                    "{} is watching your stream: Streaming hours are counting.",
                    name
                )),
            )),
        }
        let can_start = !alt_running
            && !farm.ledger.user.is_empty()
            && accounts
                .iter()
                .any(|account| account.id == farm.ledger.stream_alt);
        options.push(
            row![
                action(
                    theme,
                    tr("Start Stream Viewer"),
                    Kind::Primary,
                    can_start.then(|| input(FarmInput::StartStream))
                ),
                action(
                    theme,
                    tr("Stop Stream Viewer"),
                    Kind::Danger,
                    (alt_running || farm.blank_live).then(|| input(FarmInput::StopStream)),
                ),
            ]
            .spacing(8)
            .into(),
        );
        if farm.ledger.user.is_empty() && !farm.loading {
            options.push(form::note(
                theme,
                tr("Press Sync Profile once Discord is connected."),
            ));
        }
        options
    }
}
