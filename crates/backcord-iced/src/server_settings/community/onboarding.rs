//! Onboarding as Discord's page has it: what it is, before it's set up;
//! its overview, with the switch, and each of its parts with how it stands;
//! and the parts, which open over it: the default channels, beside the
//! channel list a new member gets, and the questions, asked before joining
//! and after, each opening to its answers. While it isn't on yet the parts
//! go one after another, as a set-up's steps. Preview shows the questions
//! as new members get them.

use backcord_core::{
    application::{CommunityInput, OnboardingPage, PromptFlag, ServerSettings},
    chat::{
        ONBOARDING_BEFORE, ONBOARDING_CHANNELS, ONBOARDING_OPTIONS, ONBOARDING_PROMPTS,
        ONBOARDING_WRITABLE, OnboardingOption, OnboardingPrompt, OnboardingSetup,
    },
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length,
    widget::{Space, button, column, container, row, text},
};

use super::{EMOJI, Event, GRIP, Part, Place, community, local, placed, some_words};
use crate::{
    app::Message,
    controls::{self, Kind, action, lights},
    dialog,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    reorder::Reorder,
    server_settings::{Drop, Event as Settings, View, message, roles::role_colour},
    style::{corners, outlined, rounded},
    widgets::press::{self, Role, key_button},
};

/// The share of the server's channels the setup should reach, in percent.
const REACH: usize = 85;
/// The bar of how much of that it does, across.
const LONG: f32 = 120.0;
/// An answer's card.
const ANSWER: f32 = 72.0;
/// The setup's steps, as its bars name them.
const STEPS: [&str; 3] = ["Default Channels", "Customization Questions", "Review"];
/// Discord's examples of a question, for one with no words yet.
const EXAMPLES: [&str; 4] = [
    "What off-topic channels do you want?",
    "What do you want notifications for?",
    "What kind of events are you interested in?",
    "What’s your favorite book genre?",
];

/// How many of the channels everyone may see the setup reaches, by default
/// or by an answer, and how many there are.
fn reached(places: &[Place], draft: &OnboardingSetup) -> (usize, usize) {
    let mut given: std::collections::HashSet<&str> =
        draft.default_channels.iter().map(String::as_str).collect();
    given.extend(
        draft
            .prompts
            .iter()
            .flat_map(|prompt| &prompt.options)
            .flat_map(|option| &option.channels)
            .map(String::as_str),
    );
    let public = places.iter().filter(|place| !place.private);
    public.fold((0, 0), |(reached, all), place| {
        (
            reached + usize::from(given.contains(place.id.as_str())),
            all + 1,
        )
    })
}

/// Two cards side by side, or one with the room of another beside it.
fn pair<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let one = cards.len() == 1;
    let mut line = row![].spacing(form::TIGHT);
    for card in cards {
        line = line.push(container(card).width(Length::FillPortion(1)));
    }
    line.push(one.then(|| Space::new().width(Length::FillPortion(1))))
        .into()
}

impl<'a> View<'a> {
    /// Onboarding's page: the part open, or its overview, or what it is
    /// before anything's set up.
    pub(in crate::server_settings) fn onboarding_page(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
    ) -> Element<'a, Message> {
        let draft = &page.draft;
        let places = self.places(
            &core.server,
            self.cx.app.settings_text_channels(&core.server),
        );
        let started =
            draft.enabled || !draft.default_channels.is_empty() || !draft.prompts.is_empty();
        match self.s.community.part {
            Some(part) => self.onboarding_part(core, page, part, &places),
            None if started => self.onboarding_overview(core, page, &places),
            None => self.onboarding_intro(),
        }
    }

    /// What Onboarding is, with a look at what members get, and Get
    /// started.
    fn onboarding_intro(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (sunken, raised, chat) = (theme.sunken, theme.raised, theme.chat);
        let centred = |words: &'static str| {
            text(tr(words))
                .size(16)
                .color(theme.secondary)
                .align_x(Alignment::Center)
                .width(Length::Fill)
        };
        // A question as a member sees it.
        let mut question = column![
            text(tr("What do you want to do here?"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(form::TIGHT);
        for (at, (emoji, words)) in [
            ("🎮", "Play games"),
            ("🎨", "Share my art"),
            ("👀", "Just look around"),
        ]
        .into_iter()
        .enumerate()
        {
            let edge = if at == 0 { theme.accent } else { theme.edge };
            question = question.push(
                container(
                    row![]
                        .push(self.emoji_pic(None, Some(emoji), 20))
                        .push(
                            text(tr(words))
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill),
                        )
                        .push(self.cx.look.checkbox(at == 0, false))
                        .spacing(form::TIGHT)
                        .align_y(Alignment::Center),
                )
                .padding([8, 12])
                .style(move |_| outlined(chat, edge, 8.0)),
            );
        }
        // And the channels its answers give.
        let mut channels = column![
            text(tr("Channels & Roles"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(12);
        for (icon, name, ticked) in [
            (Icon::Rules, "rules", true),
            (Icon::Announcement, "announcements", true),
            (Icon::Hash, "general", true),
            (Icon::Forum, "art-gallery", false),
        ] {
            channels = channels.push(
                row![
                    self.cx.look.glyph(icon, 20, theme.muted),
                    text(name)
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                    self.cx.look.checkbox(ticked, false),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            );
        }
        let half =
            |picture: iced::widget::Column<'a, Message>, head: &'static str, body: &'static str| {
                column![
                    container(picture)
                        .padding(form::GAP)
                        .width(Length::Fill)
                        .style(move |_| rounded(raised, 8)),
                    text(tr(head)).size(16).font(SEMIBOLD).color(theme.text),
                    form::note_in(tr(body), theme.secondary),
                ]
                .spacing(12)
                .width(Length::Fill)
            };
        let left = half(
            question,
            "Customize what members see",
            "Ask questions to help members pick additional channels and roles.",
        );
        let right = half(
            channels,
            "Start with the right channels",
            "Choose the channels every new member gets, so they aren't lost in all of them.",
        );
        let halves: Element<'a, Message> = if self.stacked() {
            column![left, right].spacing(24).into()
        } else {
            row![left, right].spacing(24).into()
        };
        form::page([
            container(
                row![
                    self.disc(Icon::Hash, 24, theme.secondary, 48.0, raised),
                    self.disc(Icon::UserNew, 48, theme.on_accent, 88.0, theme.accent),
                    self.disc(Icon::ListNumbered, 24, theme.secondary, 48.0, raised),
                ]
                .spacing(24)
                .align_y(Alignment::Center),
            )
            .center_x(Length::Fill)
            .center_y(176)
            .style(move |_| rounded(sunken, 8))
            .into(),
            text(tr("Welcome new members with Onboarding"))
                .size(24)
                .font(BOLD)
                .color(theme.text)
                .align_x(Alignment::Center)
                .width(Length::Fill)
                .into(),
            centred("Give your members a simple starting experience with custom channels, roles, and first steps.").into(),
            container(action(
                theme,
                tr("Get Started"),
                Kind::Primary,
                Some(local(Event::Part(Some(Part::Channels)))),
            ))
            .center_x(Length::Fill)
            .into(),
            form::rule(theme),
            halves,
        ])
    }

    /// The switch over Onboarding's parts, each with how it stands and Edit.
    fn onboarding_overview(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
        places: &[Place],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let draft = &page.draft;
        let (reached, all) = reached(places, draft);
        let defaults = draft.default_channels.len();
        let (seen, writable) = self.cx.app.onboarding_reach(&core.server, draft);
        let fits = seen >= ONBOARDING_CHANNELS && writable >= ONBOARDING_WRITABLE;
        let (sunken, raised) = (theme.sunken, theme.raised);
        let switch = form::switch(
            tr(if draft.enabled {
                "Onboarding is Enabled"
            } else {
                "Onboarding is Disabled"
            }),
            draft.enabled,
            ready.then(|| community(CommunityInput::OnboardingEnabled)),
        )
        .description(tr("Changes will not take effect until you save."))
        .view(self.cx.look);
        let channels = self.onboarding_step(
            Icon::Hash,
            "Default Channels",
            t(match defaults {
                1 => "You have 1 Default Channel".to_owned(),
                count => format!("You have {count} Default Channels"),
            }),
            if defaults == 0 || !fits {
                (Icon::X, theme.danger, "Required")
            } else {
                (Icon::Check, crate::style::good(theme), "Good")
            },
            Part::Channels,
        );
        let enough = reached * 100 >= all * REACH;
        let questions = self.onboarding_step(
            Icon::Users,
            "Questions",
            t(format!(
                "{reached} of {all} public channels are assignable through Questions and Default Channels."
            )),
            if enough {
                (Icon::Check, crate::style::good(theme), "Good")
            } else {
                (Icon::TriangleAlert, theme.idle, "Could be better")
            },
            Part::Questions,
        );
        let mut parts = vec![form::beside(
            form::group([
                form::headline(theme, tr("Onboarding")),
                form::note_in(
                    tr(
                        "Give your members a simple starting experience with custom channels, roles, and first steps.",
                    ),
                    theme.secondary,
                ),
            ]),
            action(
                theme,
                tr("Preview"),
                Kind::Plain,
                draft
                    .prompts
                    .iter()
                    .any(|prompt| prompt.in_onboarding)
                    .then(|| local(Event::Preview(Some(0)))),
            ),
        )];
        if draft.enabled && draft.below_requirements && fits {
            parts.push(self.notice(
                Icon::TriangleAlert,
                theme.idle,
                form::note_in(
                    tr("Discord says this setup falls short of its requirements: give new members more channels they can see and talk in."),
                    theme.text,
                ),
            ));
        }
        parts.push(
            column![
                container(switch)
                    .padding(form::GAP)
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, corners([8.0, 8.0, 0.0, 0.0]))),
                container(column![channels, form::rule(theme), questions])
                    .padding([0.0, form::GAP])
                    .width(Length::Fill)
                    .style(move |_| rounded(raised, corners([0.0, 0.0, 8.0, 8.0]))),
            ]
            .into(),
        );
        // What Discord still wants, each leading to where it's set.
        let mut wanted = column![
            text(tr("What Discord wants before Onboarding is on"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(form::TIGHT);
        let asked = draft.prompts.iter().all(|prompt| {
            some_words(&prompt.title).is_some()
                && !prompt.options.is_empty()
                && prompt
                    .options
                    .iter()
                    .all(|option| some_words(&option.title).is_some())
        });
        for (met, words, part) in [
            (
                seen >= ONBOARDING_CHANNELS,
                t(format!(
                    "{seen} of the 7 channels or more that everyone can see"
                )),
                Part::Channels,
            ),
            (
                writable >= ONBOARDING_WRITABLE,
                t(format!(
                    "{writable} of the 5 channels or more where everyone can send messages"
                )),
                Part::Channels,
            ),
            (
                asked,
                tr("Every question has a title and answers").to_owned(),
                Part::Questions,
            ),
        ] {
            let (mark, ink) = if met {
                (Icon::Check, crate::style::good(theme))
            } else {
                (Icon::X, theme.danger)
            };
            let leads = (!met).then(|| local(Event::Part(Some(part))));
            wanted = wanted.push(key_button(
                words.clone(),
                theme.text,
                4.0,
                leads.clone(),
                button(
                    row![
                        self.cx.look.glyph(mark, 16, ink),
                        text(words)
                            .size(14)
                            .color(if met { theme.secondary } else { theme.text }),
                    ]
                    .spacing(form::TIGHT)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .on_press_maybe(leads)
                .style(|_, _| button::Style::default()),
            ));
        }
        if !fits || !asked {
            parts.push(self.notice(Icon::ListNumbered, theme.idle, wanted));
        }
        form::page(parts)
    }

    /// A part's row on the overview: its icon on a disc, what it holds, how
    /// it stands, and Edit.
    fn onboarding_step(
        self,
        icon: Icon,
        title: &'static str,
        words: String,
        (mark, ink, standing): (Icon, Color, &'static str),
        part: Part,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        row![
            self.disc(icon, 24, theme.text, 40.0, theme.sunken),
            column![
                text(tr(title)).size(14).font(SEMIBOLD).color(theme.text),
                text(words).size(12).color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
            row![
                self.cx.look.glyph(mark, 16, ink),
                text(tr(standing)).size(12).font(MEDIUM).color(ink),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            action(
                theme,
                tr("Edit"),
                Kind::Plain,
                Some(local(Event::Part(Some(part)))),
            )
            .small(),
        ]
        .spacing(12)
        .padding([form::GAP, 0.0])
        .align_y(Alignment::Center)
        .into()
    }

    /// A part of Onboarding: Back to the overview over it, and while
    /// Onboarding isn't on yet, the setup's steps, with Back and Next
    /// under it.
    fn onboarding_part(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
        part: Part,
        places: &[Place],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let setting_up = !page.original.enabled;
        let (at, before, after) = match part {
            Part::Channels => (0, None, Some(Part::Questions)),
            Part::Questions => (1, Some(Part::Channels), None),
        };
        let mut parts = vec![if setting_up {
            self.steps(&STEPS, at)
        } else {
            self.back(Settings::CommunityLocal(Event::Part(None)))
        }];
        parts.extend(match part {
            Part::Channels => self.onboarding_channels(core, page, places),
            Part::Questions => self.onboarding_questions(core, page, places),
        });
        if setting_up {
            parts.push(form::rule(theme));
            parts.push(
                row![
                    action(
                        theme,
                        tr("Back"),
                        Kind::Plain,
                        Some(local(Event::Part(before))),
                    ),
                    Space::new().width(Length::Fill),
                    action(
                        theme,
                        tr("Next"),
                        Kind::Primary,
                        Some(local(Event::Part(after))),
                    ),
                ]
                .into(),
            );
        }
        form::page(parts)
    }

    /// The default channels: every channel to tick, beside the list a new
    /// member gets of those ticked.
    fn onboarding_channels(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
        places: &[Place],
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let chosen = &page.draft.default_channels;
        let (sunken, raised, lit) = (theme.sunken, theme.raised, theme.wash(0.06));
        let mut list = column![].spacing(2);
        for place in places {
            let ticked = chosen.contains(&place.id);
            let mut name = column![elide(place.name.clone()).size(16).color(theme.text)]
                .spacing(2)
                .width(Length::Fill);
            if !place.category.is_empty() {
                name = name.push(elide(place.category.clone()).size(12).color(theme.muted));
            }
            let ticks = ready.then(|| community(CommunityInput::DefaultChannel(place.id.clone())));
            let keys = press::press(
                place.name.clone(),
                Role::Switch(ticked),
                theme.text,
                ticks.clone(),
            )
            .round(6.0, -1.0);
            list = list.push(
                keys.wrap(
                    button(
                        row![
                            self.cx.look.glyph(place.icon, 20, theme.secondary),
                            name,
                            self.cx.look.checkbox(ticked, false),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([8, 12])
                    .width(Length::Fill)
                    .on_press_maybe(ticks)
                    .style(move |_, status| button::Style {
                        background: lights(status).then(|| lit.into()),
                        border: iced::Border::default().rounded(6),
                        ..button::Style::default()
                    }),
                ),
            );
        }
        let browser = container(list)
            .padding(form::TIGHT)
            .width(Length::Fill)
            .style(move |_| rounded(raised, 8));
        // The channel list as a new member has it.
        let server = self
            .cx
            .state
            .servers
            .iter()
            .find(|known| known.id == core.server);
        let mut shown = column![
            text(server.map(|known| known.name.as_str()).unwrap_or_default())
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text),
            form::rule(theme),
        ]
        .spacing(12);
        for id in chosen {
            let (icon, name) = placed(places, id);
            shown = shown.push(
                row![
                    self.cx.look.glyph(icon, 20, theme.muted),
                    container(
                        elide(name.to_owned())
                            .size(16)
                            .font(MEDIUM)
                            .color(theme.secondary)
                    )
                    .width(Length::Fill),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            );
        }
        if chosen.is_empty() {
            shown = shown.push(
                container(
                    column![
                        self.disc(Icon::Hash, 28, theme.secondary, 56.0, raised),
                        text(tr("Add some channels that all users will see!"))
                            .size(14)
                            .color(theme.secondary)
                            .align_x(Alignment::Center),
                    ]
                    .spacing(12)
                    .align_x(Alignment::Center),
                )
                .center_x(Length::Fill)
                .padding([24, 0]),
            );
        }
        let preview = container(shown)
            .padding(form::GAP)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8));
        vec![
            form::headline(theme, tr("Default Channels")),
            form::note(
                theme,
                tr(
                    "Choose as many defaults as you need. Members can pick more channels from Customization Questions. And we'll show members any new channels you make.",
                ),
            ),
            if self.stacked() {
                column![preview, browser].spacing(form::GAP).into()
            } else {
                form::halves(browser, preview)
            },
        ]
    }

    /// The questions: how many channels the setup reaches, then those asked
    /// before joining, and those only in Channels & Roles.
    fn onboarding_questions(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
        places: &[Place],
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::headline(theme, tr("Customization Questions")),
            form::note(
                theme,
                tr("Ask questions to help members pick additional channels and roles."),
            ),
            self.reach_bar(places, &page.draft),
        ];
        for before in [true, false] {
            let listed: Vec<usize> = page
                .draft
                .prompts
                .iter()
                .enumerate()
                .filter(|(_, prompt)| prompt.in_onboarding == before)
                .map(|(at, _)| at)
                .collect();
            parts.push(form::group(if before {
                [
                    form::label(theme, tr("Pre-join Questions")),
                    form::note(
                        theme,
                        tr("New members answer these before they join. Ask up to 4."),
                    ),
                ]
            } else {
                [
                    form::label(theme, tr("Post-join Questions")),
                    form::note(
                        theme,
                        tr("Members find these in Channels & Roles once they're in."),
                    ),
                ]
            }));
            parts.push(self.question_cards(core, page, &listed, places));
            let room = page.draft.prompts.len() < ONBOARDING_PROMPTS
                && !(before && listed.len() >= ONBOARDING_BEFORE);
            parts.push(self.add_card(
                "Add a Question",
                56.0,
                (!core.saving && room).then(|| community(CommunityInput::AddPrompt(before))),
            ));
        }
        parts
    }

    /// How much of the server's public channels the setup reaches.
    fn reach_bar(self, places: &[Place], draft: &OnboardingSetup) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (reached, all) = reached(places, draft);
        let enough = reached * 100 >= all * REACH;
        let ink = if enough {
            crate::style::good(theme)
        } else {
            theme.idle
        };
        let track = theme.active;
        let missing = all - reached;
        let words = t(match missing {
            0 => "Members can reach every public channel.".to_owned(),
            1 => "1 public channel is missing from Questions and Default Channels.".to_owned(),
            count => {
                format!("{count} public channels are missing from Questions and Default Channels.")
            }
        });
        let share = if all == 0 {
            1.0
        } else {
            reached as f32 / all as f32
        };
        let raised = theme.raised;
        container(
            row![
                container(controls::bar(ink, LONG * share, 8).style(move |_| rounded(ink, 4.0)))
                    .width(LONG)
                    .height(8)
                    .style(move |_| rounded(track, 4.0)),
                text(words)
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(12)
        .width(Length::Fill)
        .style(move |_| rounded(raised, 8))
        .into()
    }

    /// The questions at `listed`, by their places, dragged by their dots
    /// into another order while none is open.
    fn question_cards(
        self,
        core: &'a ServerSettings,
        page: &'a OnboardingPage,
        listed: &[usize],
        places: &[Place],
    ) -> Element<'a, Message> {
        let ready = !core.saving;
        let room = page.room_before();
        let rows: Vec<Element<'a, Message>> = listed
            .iter()
            .enumerate()
            .filter_map(|(number, &at)| {
                let prompt = page.draft.prompts.get(at)?;
                Some(self.question_card(
                    core,
                    prompt,
                    (number + 1, at),
                    (page.open == Some(at), room),
                    places,
                ))
            })
            .collect();
        let movable = vec![ready && page.open.is_none(); rows.len()];
        let listed = listed.to_vec();
        Reorder::new(rows, movable, GRIP + 8.0, move |from, to| {
            community(CommunityInput::MovePrompt(listed[from], listed[to]))
        })
        .into()
    }

    /// A question: its number and words, how many answers it has, and
    /// Delete; open, its answers and boxes under them.
    fn question_card(
        self,
        core: &'a ServerSettings,
        prompt: &'a OnboardingPrompt,
        (number, at): (usize, usize),
        (open, room): (bool, bool),
        places: &[Place],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let title = some_words(&prompt.title).unwrap_or_else(|| tr("New question"));
        let answers = t(match prompt.options.len() {
            1 => "1 answer".to_owned(),
            count => format!("{count} answers"),
        });
        let press = community(CommunityInput::OpenPrompt(at));
        let head = row![
            if open {
                Space::new().width(GRIP).into()
            } else {
                self.grip()
            },
            key_button(
                title,
                theme.text,
                4.0,
                Some(press.clone()),
                button(
                    column![
                        text(t(format!("Question {number}")))
                            .size(12)
                            .font(MEDIUM)
                            .color(theme.muted),
                        elide(title).size(16).font(SEMIBOLD).color(theme.text),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                )
                .padding(0)
                .width(Length::Fill)
                .style(|_, _| button::Style::default())
                .on_press(press.clone()),
            ),
            text(answers).size(12).color(theme.secondary),
            self.cx.look.icon_button(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                if open { tr("Close") } else { tr("Edit") },
                Some(press),
            ),
            self.cx
                .look
                .icon_button(
                    Icon::Trash,
                    tr("Delete this question"),
                    ready.then(|| community(CommunityInput::RemovePrompt(at))),
                )
                .danger(None),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center);
        let mut card = column![head].spacing(form::GAP);
        if open {
            card = card.push(self.question_editor(core, prompt, (ready, room), places));
        }
        let raised = theme.raised;
        // The room under a card is in its row, so they drag evenly.
        container(
            container(card)
                .padding([12, 8])
                .width(Length::Fill)
                .style(move |_| rounded(raised, 8)),
        )
        .padding(iced::Padding::ZERO.bottom(form::TIGHT))
        .into()
    }

    /// The open question: its words, Discord's examples while it has none,
    /// its answers as cards, and its boxes.
    fn question_editor(
        self,
        core: &'a ServerSettings,
        prompt: &'a OnboardingPrompt,
        (ready, room): (bool, bool),
        places: &[Place],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut editor = column![
            form::entry(
                theme,
                "onboarding-question",
                tr("Enter a question..."),
                &prompt.title,
            )
            .on_input_maybe(
                ready.then_some(|text: String| community(CommunityInput::PromptTitle(text))),
            ),
        ]
        .spacing(12)
        .padding([0.0, form::TIGHT]);
        if some_words(&prompt.title).is_none() {
            let (ground, lit) = (theme.field, theme.active);
            editor = editor
                .push(form::note(theme, tr("Here are some examples:")))
                .push(form::buttons(EXAMPLES.map(|example| {
                    let writes = ready
                        .then(|| community(CommunityInput::PromptTitle(tr(example).to_owned())));
                    key_button(
                        tr(example),
                        theme.text,
                        16.0,
                        writes.clone(),
                        button(text(tr(example)).size(14).color(theme.text))
                            .padding([6, 12])
                            .on_press_maybe(writes)
                            .style(controls::lit_style(Some(ground), lit, 16.0)),
                    )
                })));
        }
        editor = editor.push(form::label(
            theme,
            t(format!(
                "Available Answers — {} of {ONBOARDING_OPTIONS}",
                prompt.options.len()
            )),
        ));
        let wide = if self.stacked() { 1 } else { 2 };
        let mut cards: Vec<Element<'a, Message>> = vec![];
        for (at, option) in prompt.options.iter().enumerate() {
            if self.s.community.answer == Some(at) {
                if !cards.is_empty() {
                    editor = editor.push(pair(std::mem::take(&mut cards)));
                }
                editor = editor.push(self.option_editor(core, at, option, ready, places));
                continue;
            }
            cards.push(self.option_card(at, option, ready));
            if cards.len() == wide {
                editor = editor.push(
                    row(std::mem::take(&mut cards)
                        .into_iter()
                        .map(|card| container(card).width(Length::FillPortion(1)).into()))
                    .spacing(form::TIGHT),
                );
            }
        }
        if prompt.options.len() < ONBOARDING_OPTIONS {
            cards.push(self.add_card(
                "Add an answer",
                ANSWER,
                ready.then(|| community(CommunityInput::AddOption)),
            ));
        }
        if !cards.is_empty() {
            editor = editor.push(if wide == 1 {
                column(cards).spacing(form::TIGHT).into()
            } else {
                pair(cards)
            });
        }
        let tick = |label: &'static str, on: bool, flag: PromptFlag| {
            // Four at most are asked before joining.
            let ticks = (ready && (room || on || flag != PromptFlag::InOnboarding))
                .then(|| community(CommunityInput::PromptFlag(flag)));
            let face = button(
                row![
                    self.cx.look.checkbox(on, false),
                    text(tr(label)).size(14).color(theme.text),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .on_press_maybe(ticks.clone())
            .style(|_, _| button::Style::default());
            press::press(tr(label), Role::Switch(on), theme.text, ticks)
                .round(4.0, -1.0)
                .wrap(face)
        };
        editor
            .push(form::rule(theme))
            .push(form::buttons([
                tick(
                    "Allow multiple answers",
                    !prompt.single_select,
                    PromptFlag::SingleSelect,
                ),
                tick("Required", prompt.required, PromptFlag::Required),
                tick(
                    "Ask before member joins",
                    prompt.in_onboarding,
                    PromptFlag::InOnboarding,
                ),
                tick(
                    "Show answers in a dropdown list",
                    prompt.kind == 1,
                    PromptFlag::Dropdown,
                ),
            ]))
            .into()
    }

    /// The outlined card that adds a question or an answer, `tall`.
    fn add_card(
        self,
        label: &'static str,
        tall: f32,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ink = if press.is_some() {
            theme.accent
        } else {
            theme.faint
        };
        let (edge, lit) = (theme.edge, theme.wash(0.05));
        let card = button(
            container(
                row![
                    self.cx.look.glyph(Icon::CirclePlus, 20, ink),
                    text(tr(label)).size(16).font(MEDIUM).color(ink),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            )
            .center(Length::Fill),
        )
        .padding(0)
        .width(Length::Fill)
        .height(tall)
        .on_press_maybe(press.clone())
        .style(move |_, status| button::Style {
            background: lights(status).then(|| lit.into()),
            border: iced::Border {
                color: edge,
                width: 2.0,
                radius: 12.0.into(),
            },
            ..button::Style::default()
        });
        key_button(tr(label), theme.text, 12.0, press, card)
    }

    /// An answer in the grid: its emoji, words, and how many channels and
    /// roles it gives; a click edits it.
    fn option_card(
        self,
        at: usize,
        option: &'a OnboardingOption,
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let title = some_words(&option.title).unwrap_or_else(|| tr("Enter an answer..."));
        let gives = |icon: Icon, count: usize| {
            (count > 0).then(|| self.channel_line(icon, count.to_string()))
        };
        let face = row![]
            .push(self.emoji_pic(
                option.emoji_id.as_deref(),
                option.emoji_name.as_deref(),
                EMOJI,
            ))
            .push(
                column![elide(title).size(16).font(MEDIUM).color(theme.text)]
                    .push(
                        some_words(&option.description)
                            .map(|words| elide(words).size(12).color(theme.secondary)),
                    )
                    .push(
                        row![]
                            .push(gives(Icon::Hash, option.channels.len()))
                            .push(gives(Icon::ShieldUser, option.roles.len()))
                            .spacing(form::TIGHT),
                    )
                    .spacing(2)
                    .width(Length::Fill),
            )
            .spacing(12)
            .align_y(Alignment::Center);
        let (ground, edge) = (theme.chat, theme.edge);
        container(
            row![
                key_button(
                    title,
                    theme.text,
                    4.0,
                    Some(local(Event::Answer(Some(at)))),
                    button(
                        container(face)
                            .height(Length::Fill)
                            .align_y(Alignment::Center),
                    )
                    .padding(0)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .on_press(local(Event::Answer(Some(at))))
                    .style(|_, _| button::Style::default()),
                ),
                self.cx
                    .look
                    .icon_button(
                        Icon::Trash,
                        tr("Remove"),
                        ready.then(|| community(CommunityInput::RemoveOption(at))),
                    )
                    .danger(None),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .height(ANSWER)
        .width(Length::Fill)
        .clip(true)
        .style(move |_| outlined(ground, edge, 8.0))
        .into()
    }

    /// The answer being edited: its emoji, title and description, the
    /// channels and roles it gives, and Done.
    fn option_editor(
        self,
        core: &'a ServerSettings,
        at: usize,
        option: &'a OnboardingOption,
        ready: bool,
        places: &[Place],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let channel_ids: Vec<String> = places.iter().map(|place| place.id.clone()).collect();
        let channels = form::dropdown(
            places.iter().map(|place| place.name.clone()).collect(),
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
            places
                .iter()
                .map(|place| option.channels.contains(&place.id))
                .collect(),
        )
        .marks(
            places
                .iter()
                .map(|place| Some(form::Mark::Icon(place.icon))),
        )
        .face(t(format!("Channels ({})", option.channels.len())))
        .enabled(ready)
        .view(self.cx.look);
        // Those this account may give, and those already chosen, so that
        // they can be taken off.
        let app = &self.cx.app;
        let mut known = app.server_roles(&core.server);
        known.retain(|role| {
            option.roles.contains(&role.id)
                || (!role.managed && app.may_grant(&core.server, &role.id))
        });
        let role_ids: Vec<String> = known.iter().map(|role| role.id.clone()).collect();
        let roles = form::dropdown(
            known.iter().map(|role| role.name.clone()).collect(),
            None,
            self.s.open == Some(Drop::OptionRoles(at)),
            message(Settings::Drop(Drop::OptionRoles(at))),
            move |index| community(CommunityInput::OptionRole(at, role_ids[index].clone())),
        )
        .ticks(
            known
                .iter()
                .map(|role| option.roles.contains(&role.id))
                .collect(),
        )
        .marks(
            known
                .iter()
                .map(|role| Some(form::Mark::Dot(role_colour(role.color.unwrap_or(0))))),
        )
        .face(t(format!("Roles ({})", option.roles.len())))
        // Without Manage Roles there may be none to list.
        .enabled(ready && !known.is_empty())
        .view(self.cx.look);
        let fields = column![
            row![
                self.emoji_button(
                    at,
                    option.emoji_id.as_deref(),
                    option.emoji_name.as_deref(),
                    ready,
                ),
                form::entry(
                    theme,
                    iced::widget::Id::from(format!("option-title-{at}")),
                    tr("Enter an answer..."),
                    &option.title,
                )
                .on_input_maybe(ready.then_some(move |text: String| community(
                    CommunityInput::OptionTitle(at, text)
                ))),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
            form::entry(
                theme,
                iced::widget::Id::from(format!("option-description-{at}")),
                tr("Enter a description... (optional)"),
                &option.description,
            )
            .on_input_maybe(ready.then_some(move |text: String| community(
                CommunityInput::OptionDescription(at, text)
            ))),
            form::halves(channels, roles),
            row![
                action(
                    theme,
                    tr("Remove"),
                    Kind::Danger,
                    ready.then(|| community(CommunityInput::RemoveOption(at))),
                )
                .small(),
                Space::new().width(Length::Fill),
                action(
                    theme,
                    tr("Done"),
                    Kind::Primary,
                    Some(local(Event::Answer(None))),
                )
                .small(),
            ],
        ]
        .spacing(12)
        .padding(12);
        let (ground, edge) = (theme.chat, theme.accent);
        container(fields)
            .width(Length::Fill)
            .style(move |_| outlined(ground, edge, 8.0))
            .into()
    }

    /// Preview: the questions asked before joining, one at a time, as a new
    /// member gets them.
    pub(in crate::server_settings) fn onboarding_preview(
        self,
        page: &'a OnboardingPage,
    ) -> Option<Element<'a, Message>> {
        let at = self.s.community.preview?;
        let asked: Vec<&OnboardingPrompt> = page
            .draft
            .prompts
            .iter()
            .filter(|prompt| prompt.in_onboarding)
            .collect();
        let prompt = *asked.get(at)?;
        let theme = self.cx.look.theme;
        let (ground, edge) = (theme.sunken, theme.edge);
        let mut body = column![
            text(t(format!("Question {} of {}", at + 1, asked.len())))
                .size(12)
                .font(BOLD)
                .color(theme.muted),
            text(some_words(&prompt.title).unwrap_or_else(|| tr("New question")))
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
            form::note(
                theme,
                match (prompt.single_select, prompt.required) {
                    (true, true) => tr("Pick one."),
                    (true, false) => tr("Pick one, if you like."),
                    (false, true) => tr("Pick at least one."),
                    (false, false) => tr("Pick as many as you like."),
                },
            ),
        ]
        .spacing(12)
        .padding(24);
        for option in &prompt.options {
            let title = some_words(&option.title).unwrap_or_else(|| tr("Enter an answer..."));
            let wrap = text::Wrapping::WordOrGlyph;
            let title = text(title).size(16).font(SEMIBOLD).color(theme.text);
            let words = column![title.wrapping(wrap)]
                .push(
                    some_words(&option.description)
                        .map(|words| text(words).size(14).color(theme.muted).wrapping(wrap)),
                )
                .spacing(2)
                .width(Length::Fill);
            body = body.push(
                container(
                    row![]
                        .push(self.emoji_pic(
                            option.emoji_id.as_deref(),
                            option.emoji_name.as_deref(),
                            EMOJI,
                        ))
                        .push(words)
                        .push(self.cx.look.checkbox(false, false))
                        .spacing(12)
                        .align_y(Alignment::Center),
                )
                .padding([12, 16])
                .width(Length::Fill)
                .style(move |_| outlined(ground, edge, 8.0)),
            );
        }
        let (back, before) = match at.checked_sub(1) {
            Some(before) => ("Back", Some(before)),
            None => ("Close", None),
        };
        let (next, after) = if at + 1 < asked.len() {
            ("Next", Some(at + 1))
        } else {
            ("Finish", None)
        };
        body = body.push(dialog::buttons([
            action(
                theme,
                tr(back),
                Kind::Plain,
                Some(local(Event::Preview(before))),
            )
            .into(),
            action(
                theme,
                tr(next),
                Kind::Primary,
                Some(local(Event::Preview(after))),
            )
            .into(),
        ]));
        Some(self.preview_panel(body.into()))
    }
}
