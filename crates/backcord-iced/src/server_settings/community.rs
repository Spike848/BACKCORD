//! Discord's Community pages and Server Template: Enable Community's
//! intro and its form over the settings, or Community Overview with
//! Disable Community; the Welcome Screen; Onboarding's default channels and
//! questions; and Server Template with its link, Sync and Delete.

use backcord_core::{
    application::{
        CommunityInput, CommunityPage, EnableForm, EnableTick, LOCALES, NEW_CHANNEL,
        OnboardingPage, PromptFlag, ServerSettings, TemplatePage, WelcomePage,
    },
    chat::{GuildSettings, OnboardingOption, WELCOME_CHANNELS},
    clock,
};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, row, text},
};

use super::View;
use super::{Drop, Event as Settings, message};
use crate::{
    app::Message,
    controls::{Kind, action},
    dialog,
    fonts::BOLD,
    form,
    style::rounded,
};

/// Enable Community's and the questions' dialogs.
const DIALOG: f32 = 480.0;

fn community(input: CommunityInput) -> Message {
    message(Settings::Community(input))
}

/// What a channel list shows for a channel, by Discord id.
fn channel_name(channels: &[(String, String)], id: &str) -> String {
    channels
        .iter()
        .find(|(known, _)| known == id)
        .map(|(_, name)| format!("#{name}"))
        .unwrap_or_else(|| backcord_iced_kit::i18n::tr("Unknown channel").to_owned())
}

impl<'a> View<'a> {
    /// A dropdown of the server's text channels, with the one chosen.
    fn channel_drop(
        self,
        channels: &[(String, String)],
        chosen: Option<&str>,
        drop: Drop,
        extra: Option<&'static str>,
        enabled: bool,
        pick: impl Fn(String) -> Message + 'a,
    ) -> Element<'a, Message> {
        let mut names: Vec<String> = channels
            .iter()
            .map(|(_, name)| format!("#{name}"))
            .collect();
        let mut ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
        if let Some(extra) = extra {
            names.insert(0, backcord_iced_kit::i18n::tr(extra).to_owned());
            ids.insert(0, NEW_CHANNEL.to_owned());
        }
        let current = chosen.and_then(|chosen| ids.iter().position(|id| id == chosen));
        form::dropdown(
            names,
            current,
            self.s.open == Some(drop),
            message(Settings::Drop(drop)),
            move |index| pick(ids[index].clone()),
        )
        .enabled(enabled)
        .view(self.cx.look)
    }

    /// Enable Community's intro, or Community Overview once it's on.
    pub(super) fn community_page(
        self,
        core: &'a ServerSettings,
        page: &'a CommunityPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        if !page.community() {
            let upsell = |head: &'static str, body: &'static str| {
                form::group([
                    text(tr(head)).size(16).font(BOLD).color(theme.text).into(),
                    form::note(theme, tr(body)),
                ])
            };
            return form::page([
                form::title(theme, tr("Enable Community")),
                form::note(
                    theme,
                    tr(
                        "Community Servers are larger spaces built around shared interests. Enabling Community requires setting up safety settings, an Updates channel, and moderation settings.",
                    ),
                ),
                upsell(
                    "Grow your community",
                    "Apply to be in Server Discovery so more people can find your server directly on Discord.",
                ),
                upsell(
                    "Keep members engaged",
                    "Access tools like Server Insights that can better help you moderate and keep your server engaged.",
                ),
                upsell(
                    "Stay informed",
                    "Get direct updates about new features built for communities from Discord.",
                ),
                row![action(
                    theme,
                    tr("Get Started"),
                    Kind::Primary,
                    (!core.saving).then(|| community(CommunityInput::EnableOpen)),
                )]
                .into(),
            ]);
        }
        let ready = !core.saving;
        let channels = self.cx.app.settings_channels(&core.server, false);
        let locale = LOCALES.iter().position(|(code, _)| *code == page.locale);
        let locales = form::dropdown(
            LOCALES
                .iter()
                .map(|(_, name)| tr(name).to_owned())
                .collect(),
            locale,
            self.s.open == Some(Drop::CommunityLocale),
            message(Settings::Drop(Drop::CommunityLocale)),
            |index| community(CommunityInput::Locale(LOCALES[index].0.to_owned())),
        )
        .enabled(ready)
        .view(self.cx.look);
        form::page([
            form::title(theme, tr("Community Overview")),
            form::group([
                form::heading(theme, tr("RULES OR GUIDELINES CHANNEL")),
                form::note(
                    theme,
                    tr(
                        "Please select the channel that hosts your rules. This channel will by default start from the top and will feature a special header.",
                    ),
                ),
                self.channel_drop(
                    &channels,
                    page.rules.as_deref(),
                    Drop::CommunityRules,
                    None,
                    ready,
                    |id| community(CommunityInput::Rules(Some(id))),
                ),
            ]),
            form::group([
                form::heading(theme, tr("COMMUNITY UPDATES CHANNEL")),
                form::note(
                    theme,
                    tr(
                        "This is the channel where Discord will send relevant updates for Community admins and moderators. As some info might be sensitive, we recommend selecting a role-restricted channel.",
                    ),
                ),
                self.channel_drop(
                    &channels,
                    page.updates.as_deref(),
                    Drop::CommunityUpdates,
                    None,
                    ready,
                    |id| community(CommunityInput::Updates(Some(id))),
                ),
            ]),
            form::group([
                form::heading(theme, tr("SERVER PRIMARY LANGUAGE")),
                form::note(
                    theme,
                    tr("This helps Discord customize features for you and your members."),
                ),
                locales,
            ]),
            form::rule(theme),
            form::beside(
                form::group([
                    text(tr("Disable Community"))
                        .size(16)
                        .font(BOLD)
                        .color(theme.text)
                        .into(),
                    form::note(
                        theme,
                        tr(
                            "This will remove specific features for Community Servers, like Server Discovery and Server Insights.",
                        ),
                    ),
                ]),
                action(
                    theme,
                    tr("Disable Community"),
                    Kind::Danger,
                    (ready && !core.changed()).then(|| community(CommunityInput::Disable)),
                ),
            ),
        ])
    }

    /// Enable Community's form, or Disable Community's question, over the
    /// settings.
    pub(super) fn community_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a CommunityPage,
    ) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        if page.disabling {
            let mut body = column![
                text(tr("Are you sure?")).size(20).font(BOLD).color(theme.text),
                text(tr("This will remove specific features for Community Servers, like Server Discovery and Server Insights."))
                    .size(14)
                    .color(theme.secondary),
            ]
            .spacing(12)
            .padding(16);
            if let Some(error) = &core.error {
                body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
            }
            body = body.push(dialog::buttons([
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    ready.then(|| community(CommunityInput::DisableCancel)),
                )
                .into(),
                action(
                    theme,
                    tr("Disable Community"),
                    Kind::Danger,
                    ready.then(|| community(CommunityInput::DisableConfirm)),
                )
                .into(),
            ]));
            return Some(dialog::panel(
                theme,
                body.into(),
                DIALOG,
                None,
                community(CommunityInput::DisableCancel),
            ));
        }
        let form = page.enable.as_ref()?;
        let body = self.enable_step(core, &page.original, form);
        Some(dialog::panel(
            theme,
            body,
            DIALOG,
            None,
            community(CommunityInput::EnableCancel),
        ))
    }

    /// One of Enable Community's three steps, with Back and Next (or
    /// Finish Setup).
    fn enable_step(
        self,
        core: &'a ServerSettings,
        settings: &'a GuildSettings,
        form: &'a EnableForm,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        let tick = |ticked: bool,
                    done: bool,
                    label: &'static str,
                    note: Option<&'static str>,
                    which: EnableTick| {
            let press = (ready && !done).then(|| community(CommunityInput::EnableTick(which)));
            let mut words = column![text(tr(label)).size(15).color(theme.text)].spacing(2);
            if let Some(note) = note {
                words = words.push(text(tr(note)).size(13).color(theme.muted));
            }
            let mut line = button(
                row![
                    self.cx.look.checkbox(ticked || done, false),
                    words.width(Length::Fill)
                ]
                .spacing(10)
                .align_y(Alignment::Start),
            )
            .padding(4)
            .style(|_, _| button::Style::default());
            if let Some(press) = press {
                line = line.on_press(press);
            }
            Element::from(line)
        };
        let step_title = |words: &'static str| -> Element<'a, Message> {
            text(tr(words)).size(20).font(BOLD).color(theme.text).into()
        };
        let mut body = column![
            text(backcord_iced_kit::i18n::t(format!(
                "Step {} of 3",
                form.step + 1
            )))
            .size(12)
            .font(BOLD)
            .color(theme.muted)
        ]
        .spacing(12)
        .padding(16);
        match form.step {
            0 => {
                body = body
                    .push(step_title("Keep your community safe"))
                    .push(form::note(theme, tr("To ensure user safety, Community Servers must have the following moderation settings enabled.")))
                    .push(tick(
                        form.verification,
                        settings.verification_level >= 1,
                        "Verified email required",
                        Some("To minimize spam, members of the server must have a verified email before they can send messages. This does not apply to members with roles."),
                        EnableTick::Verification,
                    ))
                    .push(tick(
                        form.content_filter,
                        settings.explicit_content_filter == 2,
                        "Scan media content from all members",
                        Some("Discord will automatically scan and delete media sent in this server that contains explicit content."),
                        EnableTick::ContentFilter,
                    ));
            }
            1 => {
                let channels = self.cx.app.settings_channels(&core.server, false);
                body = body
                    .push(step_title("Set up the basics"))
                    .push(form::note(theme, tr("Tell us which channel has your server rules and which channel we should send announcements to!")))
                    .push(form::heading(theme, tr("RULES OR GUIDELINES CHANNEL")))
                    .push(self.channel_drop(&channels, form.rules.as_deref(), Drop::EnableRules, Some("Create one for me"), ready, |id| {
                        community(CommunityInput::EnableRules(id))
                    }))
                    .push(form::heading(theme, tr("COMMUNITY UPDATES CHANNEL")))
                    .push(self.channel_drop(&channels, form.updates.as_deref(), Drop::EnableUpdates, Some("Create one for me"), ready, |id| {
                        community(CommunityInput::EnableUpdates(id))
                    }));
            }
            _ => {
                body = body
                    .push(step_title("One last step"))
                    .push(tick(
                        form.mentions_only,
                        settings.default_notifications == 1,
                        "Set default settings to Mentions Only",
                        Some("Because Community Servers tend to have a lot of people talking at once, defaulting Server Notifications for members to Mentions Only can help reduce members leaving. Members can always override this option."),
                        EnableTick::MentionsOnly,
                    ))
                    .push(tick(
                        form.remove_risky,
                        false,
                        "Disable risky permissions for @everyone",
                        Some("This will remove the following permissions from the @everyone role: Administrator, Manage Server, Manage Channels, Manage Roles, Kick Members, Ban Members, Manage Messages, and Mention @everyone, @here, and All Roles."),
                        EnableTick::RemoveRisky,
                    ))
                    .push(tick(
                        form.agreed,
                        false,
                        "I agree and understand",
                        Some("Community Servers must follow Discord's Community Guidelines."),
                        EnableTick::Agreed,
                    ));
            }
        }
        if let Some(error) = &core.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let back = if form.step == 0 {
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                ready.then(|| community(CommunityInput::EnableCancel)),
            )
        } else {
            action(
                theme,
                tr("Back"),
                Kind::Ghost,
                ready.then(|| community(CommunityInput::EnableBack)),
            )
        };
        let go_on = ready && form.may_go_on(settings);
        let next = if form.step == 2 {
            action(
                theme,
                tr("Finish Setup"),
                Kind::Primary,
                go_on.then(|| community(CommunityInput::EnableFinish)),
            )
        } else {
            action(
                theme,
                tr("Next"),
                Kind::Primary,
                go_on.then(|| community(CommunityInput::EnableNext)),
            )
        };
        body.push(dialog::buttons([back.into(), next.into()]))
            .into()
    }

    /// The Welcome Screen: its switch, description, and up to five
    /// recommended channels, each described.
    pub(super) fn welcome_page(
        self,
        core: &'a ServerSettings,
        page: &'a WelcomePage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        let draft = &page.draft;
        let channels = self.cx.app.settings_channels(&core.server, false);
        let mut parts = vec![
            form::title(theme, tr("Welcome Screen")),
            form::switch(
                tr("Enable Welcome Screen"),
                draft.enabled,
                ready.then(|| community(CommunityInput::WelcomeEnabled)),
            )
            .description(tr("If enabled, this Welcome Screen appears for new members when they join your server. This screen helps new members discover all the cool things they can do in your server!"))
            .view(self.cx.look),
            form::group([
                form::heading(theme, tr("DESCRIPTION")),
                form::entry(theme, "welcome-description", tr("What's this server about? What do people do here?"), &draft.description)
                    .on_input_maybe(ready.then_some(|text: String| community(CommunityInput::WelcomeDescription(text))))
                    .into(),
            ]),
            form::group([
                form::heading(theme, tr("TOP THINGS TO DO")),
                form::note(theme, tr("Select up to 5 recommended channels. We suggest channels where people can interact, like channels for discussions, asking questions, reading news, or selecting roles.")),
            ]),
        ];
        let last = draft.channels.len().saturating_sub(1);
        for (at, channel) in draft.channels.iter().enumerate() {
            let fields = column![
                row![
                    text(channel_name(&channels, &channel.channel))
                        .size(15)
                        .font(BOLD)
                        .color(theme.text)
                        .width(Length::Fill),
                    action(
                        theme,
                        tr("Move Up"),
                        Kind::Ghost,
                        (ready && at > 0).then(|| community(CommunityInput::WelcomeMove(at, true)))
                    ),
                    action(
                        theme,
                        tr("Move Down"),
                        Kind::Ghost,
                        (ready && at < last)
                            .then(|| community(CommunityInput::WelcomeMove(at, false)))
                    ),
                    action(
                        theme,
                        tr("Remove Channel"),
                        Kind::Danger,
                        ready.then(|| community(CommunityInput::WelcomeRemove(at)))
                    ),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
                row![
                    container(
                        form::entry(
                            theme,
                            iced::widget::Id::from(format!("welcome-emoji-{at}")),
                            tr("Emoji"),
                            channel.emoji_name.as_deref().unwrap_or_default()
                        )
                        .on_input_maybe(ready.then_some(
                            move |text: String| community(CommunityInput::WelcomeChannelEmoji(
                                at, text
                            ))
                        ))
                    )
                    .width(96),
                    form::entry(
                        theme,
                        iced::widget::Id::from(format!("welcome-channel-{at}")),
                        tr("Description"),
                        &channel.description
                    )
                    .on_input_maybe(ready.then_some(move |text: String| {
                        community(CommunityInput::WelcomeChannelDescription(at, text))
                    })),
                ]
                .spacing(form::TIGHT),
            ]
            .spacing(form::TIGHT)
            .padding(12);
            let sunken = theme.sunken;
            parts.push(
                container(fields)
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, 8))
                    .into(),
            );
        }
        if draft.channels.len() < WELCOME_CHANNELS {
            let free: Vec<(String, String)> = channels
                .iter()
                .filter(|(id, _)| !draft.channels.iter().any(|known| known.channel == *id))
                .cloned()
                .collect();
            let ids: Vec<String> = free.iter().map(|(id, _)| id.clone()).collect();
            parts.push(
                form::dropdown(
                    free.iter().map(|(_, name)| format!("#{name}")).collect(),
                    None,
                    self.s.open == Some(Drop::WelcomeAdd),
                    message(Settings::Drop(Drop::WelcomeAdd)),
                    move |index| community(CommunityInput::WelcomeAdd(ids[index].clone())),
                )
                .face(tr("Add a Channel").to_owned())
                .enabled(ready)
                .view(self.cx.look),
            );
        }
        form::page(parts)
    }

    /// Onboarding: its switch, the default channels, and the questions,
    /// the open one with its answers.
    pub(super) fn onboarding_page(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        let draft = &page.draft;
        let channels = self.cx.app.settings_channels(&core.server, false);
        let ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
        let defaults = form::dropdown(
            channels
                .iter()
                .map(|(_, name)| format!("#{name}"))
                .collect(),
            None,
            self.s.open == Some(Drop::DefaultChannels),
            message(Settings::Drop(Drop::DefaultChannels)),
            move |index| community(CommunityInput::DefaultChannel(ids[index].clone())),
        )
        .ticks(
            channels
                .iter()
                .map(|(id, _)| draft.default_channels.contains(id))
                .collect(),
        )
        .face(backcord_iced_kit::i18n::t(
            match draft.default_channels.len() {
                1 => "You have 1 Default Channel".to_owned(),
                count => format!("You have {count} Default Channels"),
            },
        ))
        .enabled(ready)
        .view(self.cx.look);
        let mut parts = vec![
            form::title(theme, tr("Onboarding")),
            form::switch(
                tr("Enable Onboarding"),
                draft.enabled,
                ready.then(|| community(CommunityInput::OnboardingEnabled)),
            )
            .description(tr("Customize channels and roles for your new members. Give them the perfect starting experience."))
            .view(self.cx.look),
            form::group([
                form::heading(theme, tr("DEFAULT CHANNELS")),
                form::note(theme, tr("Choose as many defaults as you need. Members can pick more channels from Customization Questions. And we'll show members any new channels you make.")),
                defaults,
            ]),
            form::group([
                form::heading(theme, tr("CUSTOMIZATION QUESTIONS")),
                form::note(theme, tr("Ask questions to help members pick additional channels and roles.")),
            ]),
        ];
        let last = draft.prompts.len().saturating_sub(1);
        for (at, prompt) in draft.prompts.iter().enumerate() {
            let open = page.open == Some(at);
            let title = if prompt.title.trim().is_empty() {
                tr("New question").to_owned()
            } else {
                prompt.title.clone()
            };
            let answers = backcord_iced_kit::i18n::t(match prompt.options.len() {
                1 => "1 answer".to_owned(),
                count => format!("{count} answers"),
            });
            let head = row![
                button(
                    column![
                        text(title).size(15).font(BOLD).color(theme.text),
                        text(answers).size(12).color(theme.secondary),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                )
                .padding(0)
                .style(|_, _| button::Style::default())
                .on_press(community(CommunityInput::OpenPrompt(at))),
                action(
                    theme,
                    tr("Move Up"),
                    Kind::Ghost,
                    (ready && at > 0).then(|| community(CommunityInput::MovePrompt(at, true)))
                ),
                action(
                    theme,
                    tr("Move Down"),
                    Kind::Ghost,
                    (ready && at < last).then(|| community(CommunityInput::MovePrompt(at, false)))
                ),
                action(
                    theme,
                    tr("Delete"),
                    Kind::Danger,
                    ready.then(|| community(CommunityInput::RemovePrompt(at)))
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center);
            let mut card = column![head].spacing(form::TIGHT).padding(12);
            if open {
                card = card.push(self.prompt_editor(core, prompt, ready));
            }
            let sunken = theme.sunken;
            parts.push(
                container(card)
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, 8))
                    .into(),
            );
        }
        parts.push(
            row![action(
                theme,
                tr("Add a Question"),
                Kind::Plain,
                (ready && draft.prompts.len() < backcord_core::chat::ONBOARDING_PROMPTS)
                    .then(|| community(CommunityInput::AddPrompt)),
            )]
            .into(),
        );
        form::page(parts)
    }

    /// The open question: its title, its switches and its answers.
    fn prompt_editor(
        self,
        core: &'a ServerSettings,
        prompt: &'a backcord_core::chat::OnboardingPrompt,
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let flag = |label: &'static str, on: bool, which: PromptFlag| {
            form::switch(
                tr(label),
                on,
                ready.then(|| community(CommunityInput::PromptFlag(which))),
            )
            .view(self.cx.look)
        };
        let mut editor = column![
            form::heading(theme, tr("QUESTION")),
            form::entry(
                theme,
                "onboarding-question",
                tr("Enter a question..."),
                &prompt.title
            )
            .on_input_maybe(
                ready.then_some(|text: String| community(CommunityInput::PromptTitle(text)))
            ),
            flag(
                "Allow multiple answers",
                !prompt.single_select,
                PromptFlag::SingleSelect
            ),
            flag("Required", prompt.required, PromptFlag::Required),
            flag(
                "Ask before member joins",
                prompt.in_onboarding,
                PromptFlag::InOnboarding
            ),
            flag(
                "Show answers in a dropdown list",
                prompt.kind == 1,
                PromptFlag::Dropdown
            ),
            form::heading(theme, tr("ANSWERS")),
        ]
        .spacing(form::TIGHT);
        for (at, option) in prompt.options.iter().enumerate() {
            editor = editor.push(self.option_editor(core, at, option, ready));
        }
        editor
            .push(row![action(
                theme,
                tr("Add an answer"),
                Kind::Plain,
                (ready && prompt.options.len() < backcord_core::chat::ONBOARDING_OPTIONS)
                    .then(|| community(CommunityInput::AddOption)),
            )])
            .into()
    }

    /// One answer: its emoji, title and description, the channels and
    /// roles it gives, and Remove.
    fn option_editor(
        self,
        core: &'a ServerSettings,
        at: usize,
        option: &'a OnboardingOption,
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let channels = self.cx.app.settings_channels(&core.server, false);
        let channel_ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
        let roles: Vec<(String, String)> = self
            .cx
            .app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server)
            .map(|role| (role.id, role.name))
            .collect();
        let role_ids: Vec<String> = roles.iter().map(|(id, _)| id.clone()).collect();
        let channel_picks = form::dropdown(
            channels
                .iter()
                .map(|(_, name)| format!("#{name}"))
                .collect(),
            None,
            self.s.open == Some(Drop::OptionChannels(at)),
            message(Settings::Drop(Drop::OptionChannels(at))),
            move |index| {
                community(CommunityInput::OptionChannel(
                    at,
                    channel_ids[index].clone(),
                ))
            },
        )
        .ticks(
            channels
                .iter()
                .map(|(id, _)| option.channels.contains(id))
                .collect(),
        )
        .face(backcord_iced_kit::i18n::t(format!(
            "Channels ({})",
            option.channels.len()
        )))
        .enabled(ready)
        .view(self.cx.look);
        let role_picks = form::dropdown(
            roles.iter().map(|(_, name)| name.clone()).collect(),
            None,
            self.s.open == Some(Drop::OptionRoles(at)),
            message(Settings::Drop(Drop::OptionRoles(at))),
            move |index| community(CommunityInput::OptionRole(at, role_ids[index].clone())),
        )
        .ticks(
            roles
                .iter()
                .map(|(id, _)| option.roles.contains(id))
                .collect(),
        )
        .face(backcord_iced_kit::i18n::t(format!(
            "Roles ({})",
            option.roles.len()
        )))
        .enabled(ready)
        .view(self.cx.look);
        let fields = column![
            row![
                container(
                    form::entry(
                        theme,
                        iced::widget::Id::from(format!("option-emoji-{at}")),
                        tr("Emoji"),
                        option.emoji_name.as_deref().unwrap_or_default()
                    )
                    .on_input_maybe(ready.then_some(move |text: String| {
                        community(CommunityInput::OptionEmoji(at, text))
                    }))
                )
                .width(96),
                form::entry(
                    theme,
                    iced::widget::Id::from(format!("option-title-{at}")),
                    tr("Enter an answer..."),
                    &option.title
                )
                .on_input_maybe(ready.then_some(move |text: String| community(
                    CommunityInput::OptionTitle(at, text)
                ))),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Danger,
                    ready.then(|| community(CommunityInput::RemoveOption(at)))
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
            form::entry(
                theme,
                iced::widget::Id::from(format!("option-description-{at}")),
                tr("Enter a description... (optional)"),
                &option.description
            )
            .on_input_maybe(ready.then_some(move |text: String| community(
                CommunityInput::OptionDescription(at, text)
            ))),
            form::halves(channel_picks, role_picks),
        ]
        .spacing(form::TIGHT)
        .padding(10);
        let raised = theme.raised;
        container(fields)
            .width(Length::Fill)
            .style(move |_| rounded(raised, 6))
            .into()
    }

    /// Server Template: what a template copies, then Generate Template, or
    /// the template's link with Sync Template and Delete Template.
    pub(super) fn template_page(
        self,
        core: &'a ServerSettings,
        page: &'a TemplatePage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        let bullets = |items: [&'static str; 3]| {
            column(items.map(|item| {
                text(format!("• {}", tr(item)))
                    .size(14)
                    .color(theme.secondary)
                    .into()
            }))
            .spacing(2)
            .into()
        };
        let mut parts = vec![
            form::title(theme, tr("Server Template")),
            form::halves(
                form::group([
                    form::heading(theme, tr("Templates will copy:")),
                    bullets([
                        "Channels and channel topics",
                        "Roles and permissions",
                        "Default server settings",
                    ]),
                ]),
                form::group([
                    form::heading(theme, tr("Templates will not copy:")),
                    bullets([
                        "Messages or any content",
                        "Members or bots",
                        "Your server icon, Boosts, or other perks",
                    ]),
                ]),
            ),
        ];
        if let (Some(template), Some(link)) = (&page.template, page.link()) {
            let synced = clock::date(template.updated_ms / 1000)
                .map(|day| day.format("%B %-d, %Y").to_string())
                .unwrap_or_default();
            let used = backcord_iced_kit::i18n::t(match template.usage_count {
                0 => "Be the first to use this!".to_owned(),
                1 => "1 person used this template".to_owned(),
                count => format!("{count} people used this template"),
            });
            parts.push(form::group([
                form::heading(theme, tr("TEMPLATE LINK")),
                form::beside(
                    text(link.clone()).size(15).color(theme.text),
                    action(
                        theme,
                        tr("Copy"),
                        Kind::Primary,
                        Some(message(Settings::CopyLink(link))),
                    ),
                ),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::t(format!("Last sync: {synced}")),
                ),
                form::note(theme, used),
            ]));
        }
        parts.extend([
            form::group([
                form::heading(theme, tr("TEMPLATE TITLE")),
                form::entry(
                    theme,
                    "template-title",
                    tr("Give your template a name"),
                    &page.name,
                )
                .on_input_maybe(
                    ready.then_some(|text: String| community(CommunityInput::TemplateName(text))),
                )
                .into(),
            ]),
            form::group([
                form::heading(theme, tr("TEMPLATE DESCRIPTION")),
                form::entry(
                    theme,
                    "template-description",
                    tr("What can people do in this server?"),
                    &page.description,
                )
                .on_input_maybe(
                    ready.then_some(|text: String| {
                        community(CommunityInput::TemplateDescription(text))
                    }),
                )
                .into(),
            ]),
        ]);
        let save = ready && page.may_save();
        let buttons: Element<'a, Message> = match &page.template {
            None => row![action(
                theme,
                tr("Generate Template"),
                Kind::Primary,
                save.then(|| community(CommunityInput::TemplateSave))
            )]
            .into(),
            Some(template) => row![
                action(
                    theme,
                    tr("Sync Template"),
                    Kind::Primary,
                    (ready && template.dirty).then(|| community(CommunityInput::TemplateSync))
                ),
                action(
                    theme,
                    tr("Save Changes"),
                    Kind::Plain,
                    save.then(|| community(CommunityInput::TemplateSave))
                ),
                Space::new().width(Length::Fill),
                action(
                    theme,
                    tr("Delete Template"),
                    Kind::Danger,
                    ready.then(|| community(CommunityInput::TemplateDelete))
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center)
            .into(),
        };
        parts.push(buttons);
        if page
            .template
            .as_ref()
            .is_some_and(|template| !template.dirty)
        {
            parts.push(form::note(
                theme,
                tr("Your template is up to date with your server."),
            ));
        }
        form::page(parts)
    }

    /// Delete Template's question.
    pub(super) fn template_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a TemplatePage,
    ) -> Option<Element<'a, Message>> {
        if !page.deleting {
            return None;
        }
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let ready = !core.saving;
        let mut body = column![
            text(tr("Delete Template")).size(20).font(BOLD).color(theme.text),
            text(tr("Are you sure you want to delete your template? This will prevent anyone with the link from using it."))
                .size(14)
                .color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &core.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                ready.then(|| community(CommunityInput::TemplateCancel)),
            )
            .into(),
            action(
                theme,
                tr("Delete Template"),
                Kind::Danger,
                ready.then(|| community(CommunityInput::TemplateConfirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            community(CommunityInput::TemplateCancel),
        ))
    }
}
