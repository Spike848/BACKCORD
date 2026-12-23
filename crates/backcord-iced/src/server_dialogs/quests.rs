//! The Quests page (`state.quests`), as Discord's Quest Home: its tabs,
//! sort and filters, and each quest's card: its art, game, reward, what
//! to do and how far it got, when it ends, Accept Quest, Claim Reward and
//! its code, Hide This, its details, and a video quest's video, played
//! here. What BACKCORD can't do itself says to do it in Discord.

use backcord_core::{
    application::{QuestBusy, QuestInput, QuestTab, QuestsPage},
    quests::{ClaimedQuest, Quest, QuestReward, QuestTask, RewardKind, TaskKind},
};
use backcord_iced_kit::{
    fonts::BOLD,
    i18n::{t, tr},
};
use iced::{
    Alignment, Color, Element, Length,
    widget::{Space, column, container, image, row, text},
};

use super::{Event, View, message};
use crate::pictures::Icon;
use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    style::rounded,
};

const WIDTH: f32 = 760.0;
/// A card's art, drawn this tall across it, and the pixels it's cut at.
const HERO: f32 = 150.0;
const HERO_PIXELS: (u32, u32) = (700, 150);
/// The game's tile and a reward's picture.
const TILE: f32 = 40.0;
/// The video, as wide as a card's art and 16:9.
pub(super) const VIDEO: (f32, f32) = (640.0, 360.0);
/// The most quests drawn at once.
const SHOWN: usize = 60;

fn quest(input: QuestInput) -> Message {
    message(Event::Quest(input))
}

/// A platform's name, as Discord's reward platforms are.
fn platform(platform: u8) -> &'static str {
    match platform {
        1 => "Xbox",
        2 => "PlayStation",
        3 => "Nintendo Switch",
        4 => "PC",
        _ => tr("Any platform"),
    }
}

/// Questify's gradient over a card's art, in its tile colour: none
/// without one, or for No Gradient.
fn hero_shade(prefs: &crate::layout::Prefs, tint: Option<Color>) -> Option<iced::Background> {
    use crate::questify::Gradient;
    let bottom = match (prefs.questify_settings.gradient, tint) {
        (Gradient::Hide, _) | (Gradient::Intense | Gradient::Default, None) => return None,
        (Gradient::Black, _) => Color {
            a: 0.6,
            ..Color::BLACK
        },
        (Gradient::Intense, Some(tint)) => Color { a: 0.95, ..tint },
        (Gradient::Default, Some(tint)) => Color { a: 0.55, ..tint },
    };
    Some(iced::Background::Gradient(
        iced::gradient::Linear::new(iced::Degrees(180.0))
            .add_stop(0.3, Color::TRANSPARENT)
            .add_stop(1.0, bottom)
            .into(),
    ))
}

/// A day, from Unix milliseconds.
fn day(ms: u64) -> String {
    backcord_core::clock::day(ms / 1000)
}

impl<'a> View<'a> {
    pub(super) fn quests_view(self) -> Option<Element<'a, Message>> {
        let page = &self.cx.state.quests;
        let theme = self.cx.look.theme;
        let close = quest(QuestInput::Close);
        let mut body = vec![self.cx.look.dialog_head(tr("Quests"), close.clone())];
        let tab = |label: &'static str, which: QuestTab| {
            Element::from(action(
                theme,
                tr(label),
                if page.tab == which {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                Some(quest(QuestInput::Tab(which))),
            ))
        };
        let mut tabs = row![
            tab("All Quests", QuestTab::All),
            tab("Claimed Quests", QuestTab::Claimed),
            Space::new().width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        // This account's Orbs, as Discord's Quest Home shows them.
        if let Some(orbs) = page.orbs {
            tabs = tabs.push(
                iced::widget::tooltip(
                    row![
                        self.cx.look.glyph(Icon::Orbs, 18, theme.text),
                        text(t(format!("{orbs} Orbs")))
                            .size(14)
                            .font(BOLD)
                            .color(theme.text),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    backcord_iced_kit::controls::tip(theme, tr("Your Orbs")),
                    iced::widget::tooltip::Position::Bottom,
                )
                .gap(6),
            );
        }
        body.push(tabs.into());
        if let Some(notice) = self.quest_notice(page) {
            body.push(notice);
        }
        if page.tab == QuestTab::Claimed {
            body.extend(self.claimed_list(page));
        } else {
            body.extend(self.quest_list(page));
        }
        Some(self.cx.look.framed(body, WIDTH, close))
    }

    /// "Quest Accepted", or the reward just claimed and its code.
    fn quest_notice(self, page: &'a QuestsPage) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let (title, lines): (String, Vec<String>) = if let Some(id) = &page.accepted {
            let found = page.quest(id)?;
            let mut lines = vec![found.name.clone()];
            if let Some(task) = found.task() {
                lines.push(self.instruction(found, task));
            }
            (tr("Quest Accepted").to_owned(), lines)
        } else if let Some(id) = &page.rewarded {
            let mut lines = Vec::new();
            let reward = page.quest(id).and_then(Quest::reward);
            if let Some(reward) = reward {
                lines.push(reward.name.clone());
            }
            if let Some(code) = page.codes.get(id) {
                return Some(self.code_box(
                    &code.code,
                    reward,
                    Some(quest(QuestInput::CloseNotice)),
                ));
            }
            (tr("Reward claimed").to_owned(), lines)
        } else {
            return None;
        };
        let mut words = column![text(title).size(16).font(BOLD).color(theme.text)].spacing(4);
        for line in lines {
            words = words.push(text(line).size(14).color(theme.secondary));
        }
        Some(
            container(
                row![
                    words.width(Length::Fill),
                    action(
                        theme,
                        tr("Close"),
                        Kind::Plain,
                        Some(quest(QuestInput::CloseNotice))
                    )
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(theme.raised, 8.0))
            .into(),
        )
    }

    /// A reward's code, to copy, with how to redeem it, and a Close
    /// button when `close` gives one: the notice at the top has it, a
    /// claimed quest's card has nothing to close.
    fn code_box(
        self,
        code: &'a str,
        reward: Option<&'a QuestReward>,
        close: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut words = column![
            text(tr("Your Reward Code!"))
                .size(16)
                .font(BOLD)
                .color(theme.text),
            row![
                container(text(code).size(16).font(BOLD).color(theme.text))
                    .padding([6.0, 10.0])
                    .width(Length::Fill)
                    .style(move |_| rounded(theme.sunken, 6.0)),
                action(
                    theme,
                    tr("Copy"),
                    Kind::Primary,
                    Some(message(Event::QuestCopy(code.to_owned())))
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6);
        for (_, words_for) in reward.iter().flat_map(|reward| &reward.instructions) {
            words = words.push(form::note(theme, words_for.clone()));
        }
        if let Some(link) = reward.and_then(|reward| reward.redemption_link.as_ref()) {
            words = words.push(action(
                theme,
                tr("Redeem"),
                Kind::Plain,
                Some(quest(QuestInput::OpenLink(link.clone()))),
            ));
        }
        if let Some(close) = close {
            words = words.push(action(theme, tr("Close"), Kind::Plain, Some(close)));
        }
        container(words)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(theme.raised, 8.0))
            .into()
    }

    /// The quests, in Questify's order, or why there are none.
    fn quest_list(self, page: &'a QuestsPage) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let mut body = Vec::new();
        let now = backcord_core::clock::now_ms();
        if let Some(until) = page
            .list
            .value
            .as_ref()
            .and_then(|list| list.blocked_until_ms)
            .filter(|until| *until > now)
        {
            body.push(form::note_in(
                t(format!("You can accept Quests again on {}.", day(until))),
                theme.danger_text,
            ));
        }
        let mut shown = page.shown(now);
        // The quest a link opened the page for comes first.
        if let Some(linked) = &page.linked
            && let Some(list) = &page.list.value
        {
            if let Some(at) = shown.iter().position(|found| found.id == *linked) {
                let found = shown.remove(at);
                shown.insert(0, found);
            } else if let Some(found) = list.quests.iter().find(|found| found.id == *linked) {
                // Hidden, ended or claimed: opened by its link all the same.
                shown.insert(0, found);
            } else {
                body.push(form::note(
                    theme,
                    tr("The Quest you opened isn't one Discord offers this account."),
                ));
            }
        }
        if page.list.value.is_none() {
            if let Some(error) = &page.list.error {
                body.push(form::note_in(t(error), theme.danger_text));
                body.push(
                    action(
                        theme,
                        tr("Try again"),
                        Kind::Plain,
                        Some(quest(QuestInput::Retry)),
                    )
                    .into(),
                );
            } else {
                body.push(form::coming(theme, tr("Loading the Quests...")));
            }
        } else if shown.is_empty() {
            body.push(form::note(
                theme,
                tr("Sorry adventurer, there are no Quests for you right now"),
            ));
        }
        for found in shown.into_iter().take(SHOWN) {
            body.push(self.quest_card(page, found));
        }
        body
    }

    /// What to do for a task, as Discord's Quest Home says it.
    fn instruction(self, found: &Quest, task: &QuestTask) -> String {
        let reward = found
            .reward()
            .map(|reward| reward.with_article.clone())
            .unwrap_or_default();
        let minutes = task.target.div_ceil(60);
        match task.kind {
            TaskKind::WatchVideo => t(format!("Watch the video to win {reward}!")),
            TaskKind::PlayOnDesktop => t(format!(
                "Play {} for {minutes} minutes with your Discord client open and win {reward}.",
                found.game
            )),
            TaskKind::StreamOnDesktop => t(format!(
                "Stream {} to a friend for {minutes} minutes and win {reward}.",
                found.game
            )),
            _ => task
                .description
                .clone()
                .or_else(|| task.title.clone())
                .unwrap_or_else(|| t(format!("Complete this Quest to win {reward}."))),
        }
    }

    /// How BACKCORD makes progress on a task, or that it can't.
    fn how(self, page: &QuestsPage, found: &Quest, task: &QuestTask) -> Option<String> {
        let beat = page.beats.get(&found.id);
        let error = beat.and_then(|beat| beat.error.as_ref());
        let taken = page.list.value.as_ref().is_some_and(|list| list.heartbeats);
        if !taken
            && matches!(
                task.kind,
                TaskKind::PlayOnDesktop | TaskKind::StreamOnDesktop
            )
        {
            return Some(format!(
                "{} {}",
                tr("Use the desktop app to make progress!"),
                tr(
                    "Discord counts a game played or streamed only from its desktop app, and BACKCORD doesn't claim to be it."
                )
            ));
        }
        Some(match (&task.kind, beat, error) {
            (_, Some(_), Some(error)) => t(format!("Discord didn't count the last heartbeat: {error}")),
            (TaskKind::PlayOnDesktop | TaskKind::StreamOnDesktop, Some(beat), None) => {
                if beat.stream {
                    tr("Streaming the game: BACKCORD is telling Discord.").to_owned()
                } else {
                    tr("Playing the game: BACKCORD is telling Discord.").to_owned()
                }
            }
            (TaskKind::PlayOnDesktop, None, _) => tr(
                "Progress counts while the game runs and BACKCORD's game detection finds it (Settings > Game activity).",
            )
            .to_owned(),
            (TaskKind::StreamOnDesktop, None, _) => tr(
                "Progress counts while you stream the game with Go Live and BACKCORD's game detection finds it.",
            )
            .to_owned(),
            (TaskKind::WatchVideo, ..) => return None,
            (TaskKind::WatchVideoOnMobile, ..) => {
                format!("{} {}", tr("Watch on mobile"), tr("in Discord's mobile app."))
            }
            _ => tr("BACKCORD can't make progress on this one: do it in Discord.").to_owned(),
        })
    }

    fn quest_card(self, page: &'a QuestsPage, found: &'a Quest) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let now = backcord_core::clock::now_ms();
        // Questify's tile colour, by the quest's group.
        let prefs = &self.cx.layout.prefs;
        let tint = page
            .questify()
            .map(|questify| questify.group(found, now))
            .and_then(|group| crate::questify::tile_color(prefs, group));
        let mut card = column![].spacing(8);
        if let Some(handle) = found
            .hero
            .as_deref()
            .and_then(|hero| self.cx.picture(hero, HERO_PIXELS.0, HERO_PIXELS.1, true))
        {
            let art = image(handle)
                .width(Length::Fill)
                .height(HERO)
                .content_fit(iced::ContentFit::Cover);
            card = card.push(match hero_shade(prefs, tint) {
                Some(shade) => Element::from(iced::widget::stack![
                    art,
                    container(Space::new())
                        .width(Length::Fill)
                        .height(HERO)
                        .style(move |_| iced::widget::container::Style {
                            background: Some(shade),
                            ..Default::default()
                        }),
                ]),
                None => art.into(),
            });
        }
        let tile: Element<'a, Message> = match found
            .tile
            .as_deref()
            .and_then(|tile| self.cx.picture(tile, TILE as u32, TILE as u32, true))
        {
            Some(handle) => image(handle).width(TILE).height(TILE).into(),
            None => self.cx.look.glyph(Icon::Quests, 24, theme.muted).into(),
        };
        let mut head = column![
            text(found.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(2)
        .width(Length::Fill);
        let by = match (found.game.is_empty(), found.publisher.is_empty()) {
            (false, false) => format!("{} · {}", found.game, found.publisher),
            (false, true) => found.game.clone(),
            _ => found.publisher.clone(),
        };
        if !by.is_empty() {
            head = head.push(text(by).size(12).color(theme.muted));
        }
        let ends = if found.completed() && found.claim_expired(now) {
            found
                .claim_by_ms
                .map(|by| t(format!("Expired on {}", day(by))))
        } else if found.completed() {
            found
                .claim_by_ms
                .map(|by| t(format!("Claim by {}", day(by))))
        } else {
            found
                .expires_ms
                .map(|ends| t(format!("Ends {}", day(ends))))
        };
        if let Some(ends) = ends {
            head = head.push(text(ends).size(12).color(theme.secondary));
        }
        card = card.push(row![tile, head].spacing(12).align_y(Alignment::Center));
        if let Some(reward) = found.reward() {
            card = card.push(self.reward_line(reward));
        }
        if let Some(task) = found.task() {
            card = card.push(
                text(self.instruction(found, task))
                    .size(14)
                    .color(theme.text)
                    .width(Length::Fill),
            );
        }
        if found.accepted() {
            card = card.push(self.progress_bar(found.progress()));
            if !found.completed()
                && let Some(how) = found.task().and_then(|task| self.how(page, found, task))
            {
                card = card.push(form::note(theme, how));
            }
        }
        if page.details.as_deref() == Some(found.id.as_str()) {
            card = card.push(self.quest_details(page, found));
        }
        if page.video.as_ref().is_some_and(|(id, _)| *id == found.id) {
            card = card.push(self.quest_video(page, found));
        }
        if let Some(busy) = page.busy.get(&found.id) {
            let words = match busy {
                QuestBusy::Accepting => tr("Accepting..."),
                QuestBusy::Claiming => tr("Claiming..."),
                QuestBusy::Hiding => tr("Hiding..."),
                QuestBusy::Captcha(_) => {
                    tr("Verify your account to claim rewards! Solve the captcha in your browser.")
                }
            };
            card = card.push(form::note(theme, words));
        }
        if let Some(error) = page.errors.get(&found.id) {
            card = card.push(form::note_in(t(error), theme.danger_text));
        }
        card = card.push(self.quest_buttons(page, found, now));
        let card = container(card)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| match tint {
                Some(tint) => rounded(backcord_iced_kit::theme::mix(tint, theme.sunken, 0.3), 8.0)
                    .border(iced::Border {
                        color: tint,
                        width: 1.0,
                        radius: 8.0.into(),
                    }),
                None => rounded(theme.sunken, 8.0),
            });
        // Questify's menu: Enroll in Quest, Mark as Ignored.
        if page.questify().is_some() {
            let id = found.id.clone();
            return crate::widgets::RightPress::new(card, move |_| {
                Message::Questify(crate::questify::Event::CardMenu(id.clone()))
            })
            .into();
        }
        card.into()
    }

    fn reward_line(self, reward: &'a QuestReward) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let picture: Element<'a, Message> = match reward
            .picture
            .as_deref()
            .and_then(|url| self.cx.picture(url, 24, 24, false))
        {
            Some(handle) => image(handle).width(24).height(24).into(),
            None if reward.kind == RewardKind::Orbs => {
                self.cx.look.glyph(Icon::Orbs, 20, theme.text).into()
            }
            None => Space::new().width(0).into(),
        };
        let name = match (reward.kind, reward.orbs) {
            (RewardKind::Orbs, Some(orbs)) => t(format!("{orbs} Orbs")),
            _ => reward.name.clone(),
        };
        row![
            picture,
            text(t(format!("Reward: {name}")))
                .size(14)
                .color(theme.secondary)
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// "Quest progress: N%", over its bar.
    fn progress_bar(self, share: f32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let share = share.clamp(0.0, 1.0);
        let filled = (share * 1000.0).round() as u16;
        let bar: Element<'a, Message> = if filled == 0 {
            Space::new().width(Length::Fill).height(6).into()
        } else {
            row![
                container(Space::new().height(6))
                    .width(Length::FillPortion(filled))
                    .style(move |_| rounded(theme.accent, 3.0)),
                // None left: a portion of 0 would take all the room.
                Space::new().width(Length::FillPortion((1000 - filled).max(1))),
            ]
            .into()
        };
        column![
            text(t(format!(
                "Quest progress: {}%",
                (share * 100.0).floor() as u32
            )))
            .size(12)
            .color(theme.muted),
            container(bar)
                .width(Length::Fill)
                .style(move |_| rounded(theme.raised, 3.0)),
        ]
        .spacing(4)
        .into()
    }

    /// A quest's details: each task, how a reward is redeemed and for
    /// which platform, and the game's page.
    fn quest_details(self, page: &'a QuestsPage, found: &'a Quest) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut details = column![].spacing(6);
        let status = found.status.as_ref();
        for task in &found.tasks {
            let done = status.map_or(0, |status| status.value(&task.key));
            let mut line = self.instruction(found, task);
            if task.target > 0 {
                line = format!("{line} ({}/{})", done.min(task.target), task.target);
            }
            details = details.push(text(line).size(14).color(theme.text));
            if let Some(how) = self.how(page, found, task) {
                details = details.push(form::note(theme, how));
            }
        }
        if found.tasks.len() > 1 {
            details = details.push(form::note(
                theme,
                if found.any_task {
                    tr("Any one of these completes the Quest.")
                } else {
                    tr("Every one of these is needed.")
                },
            ));
        }
        for reward in &found.rewards {
            for (on, words) in &reward.instructions {
                details = details.push(form::note(theme, format!("{}: {words}", platform(*on))));
            }
            if let Some(expires) = reward.expires_ms {
                details = details.push(form::note(
                    theme,
                    t(format!("{} lasts until {}.", reward.name, day(expires))),
                ));
            }
        }
        // A reward for several platforms: the one it's claimed for.
        let choices: Vec<u8> = found
            .platforms
            .iter()
            .copied()
            .filter(|on| *on != 0)
            .collect();
        if !found.platforms.contains(&0) && choices.len() > 1 && !found.claimed() {
            let chosen = page
                .platforms
                .get(&found.id)
                .copied()
                .unwrap_or_else(|| found.default_platform());
            let mut row = row![text(tr("Claim for")).size(14).color(theme.muted)]
                .spacing(8)
                .align_y(Alignment::Center);
            for on in choices {
                row = row.push(action(
                    theme,
                    platform(on),
                    if on == chosen {
                        Kind::Primary
                    } else {
                        Kind::Plain
                    },
                    Some(quest(QuestInput::Platform(found.id.clone(), on))),
                ));
            }
            details = details.push(row.wrap());
        }
        details = details.push(form::note(
            theme,
            tr("Quest completion can take up to 36 hours to confirm"),
        ));
        if let Some((link, label)) = &found.link {
            details = details.push(action(
                theme,
                if label.is_empty() {
                    tr("Learn more").to_owned()
                } else {
                    label.clone()
                },
                Kind::Plain,
                Some(quest(QuestInput::OpenLink(link.clone()))),
            ));
        }
        details = details
            .push(
                text(tr("Why am I seeing this Quest?"))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
            )
            .push(form::note(
                theme,
                tr(
                    "Discord chooses the Quests it offers each account, and doesn't tell apps why it chose this one. What it may use to personalize Discord for you is in Settings > Data & Privacy.",
                ),
            ));
        details.into()
    }

    /// The quest's video, playing here: play or pause, back to where it
    /// was watched to, and stop. It can't be sped up or skipped: only
    /// what plays counts.
    fn quest_video(self, page: &'a QuestsPage, found: &'a Quest) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let playing = self.cx.state.video.as_ref().filter(|video| {
            video.room == backcord_core::quests::VIDEO_ROOM && video.item == found.id
        });
        let source = format!("clip:{}/0", found.id);
        let mut screen = iced::widget::stack![
            container(Space::new())
                .width(VIDEO.0)
                .height(VIDEO.1)
                .style(|_| rounded(Color::BLACK, 8.0))
        ];
        if playing.is_some_and(|video| video.error.is_none()) && self.cx.video.has(&source) {
            screen = screen.push(
                crate::video::Video::new(self.cx.video, source, Color::BLACK).scale(self.cx.scale),
            );
        }
        if let Some(why) = playing.and_then(|video| video.error.as_deref()) {
            screen = screen.push(container(crate::playback::problem(why)).center(Length::Fill));
        } else if playing.is_none_or(|video| video.loading) {
            screen = screen.push(
                container(text(tr("Loading...")).size(14).color(Color::WHITE)).center(Length::Fill),
            );
        }
        let watched = page.video.as_ref().map_or(0, |(_, watch)| watch.watched_s);
        let target = found
            .tasks
            .iter()
            .find(|task| task.kind == TaskKind::WatchVideo)
            .map_or(0, |task| task.target);
        let toggle = if playing.is_some_and(|video| video.playing) {
            tr("Pause")
        } else {
            tr("Play")
        };
        let controls = row![
            action(
                theme,
                toggle,
                Kind::Primary,
                playing.map(|_| Message::Clip(crate::playback::Clip::Toggle))
            ),
            action(
                theme,
                tr("Resume where you left off"),
                Kind::Plain,
                Some(quest(QuestInput::Resume))
            ),
            action(
                theme,
                tr("Stop"),
                Kind::Plain,
                Some(quest(QuestInput::StopVideo))
            ),
            text(t(format!(
                "Watched {}",
                crate::playback::video_time(watched.min(target) * 1000, Some(target * 1000))
            )))
            .size(12)
            .color(theme.muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        column![
            container(screen.width(VIDEO.0).height(VIDEO.1)).center_x(Length::Fill),
            controls.wrap(),
            form::note(
                theme,
                tr("Only what plays counts: skipping ahead or a faster speed adds nothing."),
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Accept Quest, Watch, Claim Reward and its code, Details, Hide This.
    fn quest_buttons(
        self,
        page: &'a QuestsPage,
        found: &'a Quest,
        now: u64,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let busy = page.busy.get(&found.id);
        let blocked = page
            .list
            .value
            .as_ref()
            .and_then(|list| list.blocked_until_ms)
            .is_some_and(|until| until > now);
        let mut buttons = row![].spacing(8).align_y(Alignment::Center);
        if !found.accepted() {
            buttons = buttons.push(action(
                theme,
                tr("Accept Quest"),
                Kind::Primary,
                (busy.is_none() && !blocked && !found.expired(now))
                    .then(|| quest(QuestInput::Accept(found.id.clone()))),
            ));
        } else if found.completed() && !found.claimable(now) {
            // Claimed already, or past the time to claim it: no Claim
            // Reward, which Discord would refuse.
            let words = if found.claimed() {
                tr("Reward claimed")
            } else {
                tr("Quest expired")
            };
            buttons = buttons.push(text(words).size(14).font(BOLD).color(theme.muted));
        } else if found.completed() {
            if let Some(QuestBusy::Captcha(_)) = busy {
                buttons = buttons.push(action(
                    theme,
                    tr("Open the captcha"),
                    Kind::Primary,
                    Some(quest(QuestInput::Captcha(found.id.clone()))),
                ));
            } else {
                buttons = buttons.push(action(
                    theme,
                    tr("Claim Reward"),
                    Kind::Success,
                    busy.is_none()
                        .then(|| quest(QuestInput::Claim(found.id.clone()))),
                ));
            }
        } else if found
            .tasks
            .iter()
            .any(|task| task.kind == TaskKind::WatchVideo && task.video.is_some())
            && page.video.as_ref().is_none_or(|(id, _)| *id != found.id)
        {
            buttons = buttons.push(action(
                theme,
                tr("Watch video"),
                Kind::Primary,
                Some(message(Event::QuestWatch(found.id.clone()))),
            ));
        }
        let open = page.details.as_deref() == Some(found.id.as_str());
        buttons = buttons.push(action(
            theme,
            if open {
                tr("Hide details")
            } else {
                tr("Details")
            },
            Kind::Plain,
            Some(quest(QuestInput::Details(
                (!open).then(|| found.id.clone()),
            ))),
        ));
        let hidden = found
            .status
            .as_ref()
            .is_some_and(backcord_core::quests::QuestStatus::hidden);
        if !hidden && !found.accepted() {
            buttons = buttons.push(
                iced::widget::tooltip(
                    action(
                        theme,
                        tr("Hide This"),
                        Kind::Ghost,
                        busy.is_none()
                            .then(|| quest(QuestInput::Hide(found.id.clone()))),
                    ),
                    backcord_iced_kit::controls::tip(theme, tr("Not interested in this Quest?")),
                    iced::widget::tooltip::Position::Top,
                )
                .gap(6),
            );
        }
        buttons.wrap().into()
    }

    /// Claimed Quests: each with its reward, when it was claimed, and its
    /// code, for a reward that's one.
    fn claimed_list(self, page: &'a QuestsPage) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let Some(claimed) = &page.claimed.value else {
            return vec![match &page.claimed.error {
                Some(error) => column![
                    form::note_in(t(error), theme.danger_text),
                    action(
                        theme,
                        tr("Try again"),
                        Kind::Plain,
                        Some(quest(QuestInput::Retry))
                    )
                ]
                .spacing(8)
                .into(),
                None => form::coming(theme, tr("Loading the Quests...")),
            }];
        };
        if claimed.is_empty() {
            return vec![form::note(theme, tr("No Quests claimed yet."))];
        }
        claimed
            .iter()
            .take(SHOWN)
            .map(|found| self.claimed_card(page, found))
            .collect()
    }

    fn claimed_card(self, page: &'a QuestsPage, found: &'a ClaimedQuest) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tile: Element<'a, Message> = match found
            .tile
            .as_deref()
            .and_then(|tile| self.cx.picture(tile, TILE as u32, TILE as u32, true))
        {
            Some(handle) => image(handle).width(TILE).height(TILE).into(),
            None => self.cx.look.glyph(Icon::Quests, 24, theme.muted).into(),
        };
        let mut words = column![
            text(found.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(2)
        .width(Length::Fill);
        if !found.game.is_empty() {
            words = words.push(text(found.game.as_str()).size(12).color(theme.muted));
        }
        if let Some(claimed) = found.claimed_ms {
            words = words.push(
                text(t(format!("Claimed on {}", day(claimed))))
                    .size(12)
                    .color(theme.secondary),
            );
        }
        let mut card = column![row![tile, words].spacing(12).align_y(Alignment::Center)].spacing(8);
        for reward in &found.rewards {
            card = card.push(self.reward_line(reward));
        }
        if found
            .rewards
            .iter()
            .any(|reward| reward.kind == RewardKind::Code)
        {
            card = card.push(match page.codes.get(&found.id) {
                Some(code) => self.code_box(&code.code, None, None),
                None => action(
                    theme,
                    tr("Show code"),
                    Kind::Plain,
                    Some(quest(QuestInput::Code(found.id.clone()))),
                )
                .into(),
            });
        }
        if let Some(error) = page.errors.get(&found.id) {
            card = card.push(form::note_in(t(error), theme.danger_text));
        }
        container(card)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(theme.sunken, 8.0))
            .into()
    }
}
