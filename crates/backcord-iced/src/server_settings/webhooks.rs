//! Integrations, with Discord's words: its first page has a row for
//! Webhooks and one for Channels Followed, each opening its own page, over
//! Bots and Apps, each app opening its own page with its commands'
//! permissions, its bot's and Remove App. Webhooks has New Webhook, then
//! each webhook under the channel it posts in, with its avatar and who made
//! it when, the open one with its avatar, its name, its channel, Copy
//! Webhook URL, Delete Webhook and Save Changes; Channels Followed the same
//! for each followed channel, with Unfollow. A server's settings list the
//! server's ([`View::webhooks_page`]), and a channel's Integrations the
//! channel's (`channel_settings`), both through [`Hooks`].

use std::collections::HashMap;

use backcord_core::{
    application::{
        IntegrationsTab, PictureEdit, ROLE_PERMISSIONS, ServerSettings, WEBHOOK_NAME_LIMIT,
        WebhookDraft, WebhookInput, WebhooksPage,
    },
    chat::{ServerApp, ServerPicture, Webhook},
    clock, discord,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, row, stack, text},
};

use super::View;
use super::roles::{banner, empty, link, search_field};
use super::{Drop, Event as Settings, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::Ctx,
    dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    style::rounded,
    widgets::{Pic, press::key_button, scroll_view},
};

/// Delete Webhook's dialog.
const DIALOG: f32 = 440.0;
/// A page narrower than this has a webhook's fields one under another, and
/// its buttons on as many lines as they take.
const ROOMY: f32 = 480.0;

/// A row's picture: a webhook's avatar, an app's icon, a part's disc; and
/// the open webhook's avatar.
const PICTURE: f32 = 48.0;
const AVATAR: f32 = 100.0;

/// The search of Bots and Apps shows over this many.
const SEARCHED: usize = 4;
const APP_SEARCH: &str = "integrations-app-search";

/// Discord's help on Integrations, webhooks and channels followed.
const INTEGRATIONS_HELP: &str = "https://support.discord.com/hc/articles/360045093012";
const WEBHOOKS_HELP: &str = "https://support.discord.com/hc/articles/228383668";
const FOLLOWED_HELP: &str = "https://support.discord.com/hc/articles/360028384531";

fn webhook(input: WebhookInput) -> Message {
    message(Settings::Webhook(input))
}

fn copy(url: String) -> Message {
    message(Settings::CopyEmbed(url))
}

fn channel_list() -> Message {
    message(Settings::Drop(Drop::WebhookChannel))
}

/// A day as the lists write it.
fn day(ms: u64) -> String {
    clock::date(ms / 1000)
        .map(|day| day.format("%b %-d, %Y").to_string())
        .unwrap_or_default()
}

/// The icon of each channel of a server, by Discord id, as the sidebar has
/// it.
pub(super) fn channel_icons<'a>(cx: Ctx<'a>, server: &str) -> HashMap<&'a str, Icon> {
    let guild = discord::parse_server(server);
    cx.state
        .rooms
        .iter()
        .filter_map(|room| {
            let (of, channel) = discord::parse_room(&room.id)?;
            (Some(of) == guild).then(|| (channel, crate::sidebar::room_icon(room)))
        })
        .collect()
}

/// Something with its icon before it: when it was made, where it's from.
fn marked<'a>(cx: Ctx<'a>, icon: Icon, words: String) -> Element<'a, Message> {
    let theme = cx.look.theme;
    row![
        cx.look.glyph(icon, 14, theme.muted),
        text(words).size(12).color(theme.secondary),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

/// A card's ground and edge.
fn card_style(theme: &crate::theme::Theme) -> impl Fn(&iced::Theme) -> container::Style + use<> {
    let (sunken, edge) = (theme.sunken, theme.line);
    move |_| container::Style {
        border: crate::style::edge(edge, 8.0),
        ..rounded(sunken, 8)
    }
}

/// The pictures Integrations shows: Bots and Apps' icons, or the avatars of
/// the webhooks of the page that's open.
pub(crate) fn pictures(page: &WebhooksPage) -> Vec<String> {
    let mut urls: Vec<String> = match page.tab {
        IntegrationsTab::Apps => page
            .apps
            .iter()
            .flatten()
            .filter_map(|app| app.icon.clone())
            .collect(),
        tab => page
            .webhooks
            .iter()
            .filter(|hook| (hook.kind == 2) == (tab == IntegrationsTab::Followed))
            .map(|hook| hook.avatar.clone())
            .collect(),
    };
    urls.retain(|url| !url.is_empty());
    urls
}

/// A list of webhooks as a page shows it, and what it sends: each input,
/// copying a webhook's address, and opening or closing the open one's
/// channel list, which is open with `open`.
pub(crate) struct Hooks<'a> {
    pub cx: Ctx<'a>,
    pub page: &'a WebhooksPage,
    /// The server they're in.
    pub guild: &'a str,
    /// The text and voice channels a webhook may post in, by Discord id,
    /// with their names.
    pub channels: Vec<(String, String)>,
    pub input: fn(WebhookInput) -> Message,
    pub copy: fn(String) -> Message,
    pub channel_list: fn() -> Message,
    pub open: bool,
    /// The address just copied, whose button says so.
    pub copied: Option<&'a str>,
    /// A server's, whose followed channels have a page apart, both under
    /// Integrations, and where a webhook's avatar is changed.
    pub server: bool,
}

impl<'a> Hooks<'a> {
    /// Discord's description, New Webhook, and the list; without any, Create
    /// Webhook under what says so. On Channels Followed, the followed
    /// channels'.
    pub(crate) fn view(&self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let page = self.page;
        let server = self.server;
        let followed = server && page.tab == IntegrationsTab::Followed;
        let (title, note, help) = if followed {
            (
                tr("Channels Followed"),
                tr(
                    "Updates from these announcement channels will get sent directly into your server.",
                ),
                FOLLOWED_HELP,
            )
        } else {
            (
                tr("Webhooks"),
                tr(
                    "Webhooks are a simple way to post messages from other apps and websites into Discord using internet magic.",
                ),
                WEBHOOKS_HELP,
            )
        };
        let title: Element<'a, Message> = if server {
            trail(
                self.cx,
                (self.input)(WebhookInput::Tab(IntegrationsTab::Apps)),
                title,
            )
        } else {
            form::headline(theme, title)
        };
        let mut parts = column![
            title,
            column![form::note(theme, note), learn_more(theme, help)].spacing(4),
            form::rule(theme)
        ]
        .spacing(form::GAP)
        .width(Length::Fill);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, t(error)));
        }
        let create = |label: &'static str| {
            action(
                theme,
                label,
                Kind::Primary,
                (!page.busy && !self.channels.is_empty())
                    .then(|| (self.input)(WebhookInput::Create)),
            )
        };
        let mut hooks: Vec<&'a Webhook> = page
            .webhooks
            .iter()
            .filter(|hook| !server || (hook.kind == 2) == followed)
            .collect();
        if hooks.is_empty() {
            let shown = if followed {
                empty(
                    look,
                    Icon::Announcement,
                    [Icon::Link, Icon::Hash],
                    tr("You're not following any channels"),
                    "",
                    None,
                )
            } else {
                empty(
                    look,
                    Icon::Webhook,
                    [Icon::Robot, Icon::Hash],
                    tr("You have no webhooks!"),
                    "",
                    Some(create(tr("Create Webhook")).into()),
                )
            };
            return parts.push(shown).into();
        }
        if !followed {
            parts = parts.push(row![create(tr("New Webhook"))]);
        }
        // By the channel they post in, in the channel list's order, those
        // of one no longer there last, each by name.
        let icons = channel_icons(self.cx, self.guild);
        let place = |hook: &Webhook| {
            self.channels
                .iter()
                .position(|(id, _)| *id == hook.channel)
                .unwrap_or(usize::MAX)
        };
        hooks.sort_by_cached_key(|&hook| (place(hook), hook.name.to_lowercase()));
        let mut list = column![].spacing(form::TIGHT);
        let mut last = None;
        for hook in hooks {
            let at = place(hook);
            if server && last != Some(at) {
                list = list.push(self.posting_to(at, &icons, last.is_none()));
                last = Some(at);
            }
            list = list.push(self.card(hook, &icons));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// The channel the webhooks under it post in, by its place.
    fn posting_to(
        &self,
        at: usize,
        icons: &HashMap<&'a str, Icon>,
        first: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (icon, name) = match self.channels.get(at) {
            Some((id, name)) => (
                icons.get(id.as_str()).copied().unwrap_or(Icon::Hash),
                name.clone(),
            ),
            None => (Icon::Hash, tr("Unknown channel").to_owned()),
        };
        row![
            text(tr("Posting to")).size(14).color(theme.secondary),
            self.cx.look.glyph(icon, 16, theme.secondary),
            text(name).size(14).font(SEMIBOLD).color(theme.text),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .padding(Padding {
            top: if first { 0.0 } else { form::TIGHT },
            ..Padding::ZERO
        })
        .into()
    }

    /// A webhook's card: its avatar, its name and who made it when, or a
    /// followed channel's and its server, opening on a press to its fields.
    fn card(&self, hook: &'a Webhook, icons: &HashMap<&'a str, Icon>) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let page = self.page;
        let input = self.input;
        let followed = hook.kind == 2;
        let about = match (&hook.source_channel, &hook.source_guild) {
            (Some(channel), Some(guild)) if followed => marked(
                self.cx,
                Icon::Announcement,
                format!("#{channel} {}", t(format!("from {guild}"))),
            ),
            _ => {
                let created = day(hook.created_ms);
                marked(
                    self.cx,
                    Icon::Clock,
                    t(match &hook.creator {
                        Some(user) => format!("Created on {created} by {user}"),
                        None => format!("Created on {created}"),
                    }),
                )
            }
        };
        let draft = page.open.as_ref().filter(|open| open.id == hook.id);
        let head = button(
            row![
                self.picture(hook, draft, PICTURE),
                column![
                    text(hook.name.clone())
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    about,
                ]
                .spacing(2)
                .width(Length::Fill),
                look.glyph(
                    if draft.is_some() {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    20,
                    theme.secondary,
                ),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .style(controls::lit_style(None, theme.wash(0.04), 8.0))
        .on_press(input(WebhookInput::Open(hook.id.clone())));
        let mut card = column![key_button(
            hook.name.as_str(),
            theme.accent,
            8.0,
            Some(input(WebhookInput::Open(hook.id.clone()))),
            head,
        )];
        if let Some(draft) = draft {
            card = card.push(self.fields(hook, draft, icons));
        }
        container(card)
            .width(Length::Fill)
            .style(card_style(theme))
            .into()
    }

    /// A webhook's avatar cut round, `side` across, as its draft leaves it.
    fn picture(
        &self,
        hook: &Webhook,
        draft: Option<&WebhookDraft>,
        side: f32,
    ) -> Element<'a, Message> {
        let px = side as u32;
        let url = match draft.map(|draft| &draft.avatar) {
            Some(PictureEdit::New(picked)) => {
                if let Some(handle) = self.cx.fit(&picked.preview, px, px, true) {
                    return Pic::square(handle, side).radius(side / 2.0).into();
                }
                None
            }
            Some(PictureEdit::Reset) => None,
            _ => Some(hook.avatar.as_str()).filter(|url| !url.is_empty()),
        };
        self.cx.avatar(url, &hook.name, side, side / 2.0, 1.0)
    }

    /// The open webhook's fields: its avatar, its name and its channel, then
    /// Copy Webhook URL, Delete Webhook and Save Changes.
    fn fields(
        &self,
        hook: &'a Webhook,
        draft: &'a WebhookDraft,
        icons: &HashMap<&'a str, Icon>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let page = self.page;
        let input = self.input;
        let followed = hook.kind == 2;
        let ready = !page.busy;
        let channels = &self.channels;
        let current = channels.iter().position(|(id, _)| *id == draft.channel);
        let ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
        let channel = form::dropdown(
            channels.iter().map(|(_, name)| name.clone()).collect(),
            current,
            self.open,
            (self.channel_list)(),
            move |index| input(WebhookInput::Channel(ids[index].clone())),
        )
        .marks(channels.iter().map(|(id, _)| {
            let icon = icons.get(id.as_str()).copied().unwrap_or(Icon::Hash);
            Some(form::Mark::Icon(icon))
        }))
        .enabled(ready);
        // One deleted, or hidden from this account.
        let channel = if current.is_none() {
            channel.face(tr("Unknown channel").to_owned())
        } else {
            channel
        }
        .view(look);
        let narrow = crate::sheet::page_width(look.window.width, false) < ROOMY;
        let mut buttons = row![].spacing(form::TIGHT).align_y(Alignment::Center);
        if let Some(url) = &hook.url {
            let copied = self.copied == Some(url.as_str());
            buttons = buttons.push(
                action(
                    theme,
                    if copied {
                        tr("Copied!")
                    } else {
                        tr("Copy Webhook URL")
                    },
                    Kind::Plain,
                    Some((self.copy)(url.clone())),
                )
                .icon(look.icon(
                    if copied { Icon::Check } else { Icon::Copy },
                    18,
                    crate::theme::rgb(theme.text),
                )),
            );
        }
        let (name, posts, delete) = if followed {
            ("Announcement Name", "Post To", "Unfollow")
        } else {
            ("Name", "Channel", "Delete Webhook")
        };
        buttons = buttons
            .push(action(
                theme,
                tr(delete),
                Kind::Danger,
                ready.then(|| input(WebhookInput::Delete)),
            ))
            .push((!narrow).then(|| Space::new().width(Length::Fill)))
            .push(action(
                theme,
                tr("Save Changes"),
                Kind::Primary,
                (ready && page.change().is_some()).then(|| input(WebhookInput::Save)),
            ));
        let field = form::entry(theme, "webhook-name", "", &draft.name).on_input_maybe(
            ready.then_some(move |name: String| {
                input(WebhookInput::Name(
                    name.chars().take(WEBHOOK_NAME_LIMIT).collect(),
                ))
            }),
        );
        let name = column![form::label(theme, tr(name)), field].spacing(8);
        let posts = column![form::label(theme, tr(posts)), channel].spacing(8);
        let halves: Element<'a, Message> = if narrow {
            column![name, posts].spacing(form::GAP).into()
        } else {
            form::halves(name, posts)
        };
        let top: Element<'a, Message> = if followed || !self.server {
            halves
        } else if narrow {
            column![self.avatar_box(hook, draft, ready), halves]
                .spacing(form::GAP)
                .into()
        } else {
            row![self.avatar_box(hook, draft, ready), halves]
                .spacing(24)
                .into()
        };
        let buttons: Element<'a, Message> = if narrow {
            buttons.wrap().vertical_spacing(form::TIGHT).into()
        } else {
            buttons.into()
        };
        column![form::rule(theme), top, form::rule(theme), buttons]
            .spacing(form::GAP)
            .padding(Padding {
                top: 0.0,
                ..Padding::new(16.0)
            })
            .into()
    }

    /// The open webhook's avatar, which opens the file dialog, with what
    /// takes away one of its own under it.
    fn avatar_box(
        &self,
        hook: &'a Webhook,
        draft: &'a WebhookDraft,
        ready: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let accent = theme.accent;
        let badge = container(look.glyph(Icon::ImagePlus, 16, theme.on_accent))
            .center(28)
            .style(move |_| rounded(accent, 14));
        let face = stack![
            self.picture(hook, Some(draft), AVATAR),
            container(badge).align_right(AVATAR).align_bottom(AVATAR),
        ];
        let choose = crate::widgets::press::key_button(
            tr("Change Avatar"),
            accent,
            AVATAR / 2.0,
            ready.then(|| message(Settings::Pick(ServerPicture::Webhook))),
            button(face)
                .padding(0)
                .on_press_maybe(ready.then(|| message(Settings::Pick(ServerPicture::Webhook))))
                .style(|_, _| button::Style::default()),
        );
        // Discord's own default ones aren't under a webhook's avatars.
        let own = match draft.avatar {
            PictureEdit::New(_) => true,
            PictureEdit::Keep => {
                hook.avatar.contains("/avatars/") && !hook.avatar.contains("/embed/")
            }
            PictureEdit::Reset => false,
        };
        let remove = own.then(|| {
            link(
                theme,
                tr("Remove"),
                theme.link,
                ready.then(|| message(Settings::Remove(ServerPicture::Webhook))),
            )
        });
        column![choose]
            .push(remove)
            .spacing(form::TIGHT)
            .align_x(Alignment::Center)
            .into()
    }

    /// Delete Webhook's question.
    pub(crate) fn delete_dialog(&self) -> Option<Element<'a, Message>> {
        let page = self.page;
        let hook = page.opened().filter(|_| page.deleting)?;
        let theme = self.cx.look.theme;
        let input = self.input;
        // A followed channel's is Unfollow's, in Discord's words.
        let followed = hook.kind == 2;
        let (title, question, yes) = if followed {
            (
                t(format!("Unfollow {}", hook.name)),
                tr(
                    "Are you sure you want to unfollow this channel? You can refollow it in the future by visiting the server it's from.",
                )
                .to_owned(),
                tr("Unfollow"),
            )
        } else {
            (
                t(format!("Delete {}", hook.name)),
                t(format!(
                    "Are you sure you want to delete the {} webhook? This action cannot be undone.",
                    hook.name
                )),
                tr("Delete"),
            )
        };
        let mut body = column![
            text(title).size(20).font(BOLD).color(theme.text),
            text(question).size(14).color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &page.error {
            body = body.push(form::error(theme, t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                (!page.busy).then(|| input(WebhookInput::Cancel)),
            )
            .into(),
            action(
                theme,
                yes,
                Kind::Danger,
                (!page.busy).then(|| input(WebhookInput::Confirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            input(WebhookInput::Cancel),
        ))
    }
}

/// Where a page is under Integrations: Integrations, which goes back to
/// it, and the page's name.
fn trail<'a>(cx: Ctx<'a>, back: Message, title: &'a str) -> Element<'a, Message> {
    let theme = cx.look.theme;
    row![
        key_button(
            tr("Integrations"),
            theme.accent,
            4.0,
            Some(back.clone()),
            button(text(tr("Integrations")).size(20).font(SEMIBOLD))
                .padding(0)
                .style(controls::ink_style(theme.muted, theme.text))
                .on_press(back),
        ),
        cx.look.glyph(Icon::ChevronRight, 16, theme.muted),
        form::headline(theme, title),
    ]
    .spacing(form::TIGHT)
    .align_y(Alignment::Center)
    .into()
}

/// Learn more, to a page of Discord's help. A channel's settings show it
/// too, where the server settings' own events go nowhere.
fn learn_more<'a>(theme: &crate::theme::Theme, page: &'static str) -> Element<'a, Message> {
    link(
        theme,
        tr("Learn more"),
        theme.link,
        Some(Message::Link(page.to_owned(), iced::Point::ORIGIN)),
    )
}

impl<'a> View<'a> {
    /// The server's webhooks, any of its channels to post in.
    fn hooks(self, core: &'a ServerSettings, page: &'a WebhooksPage) -> Hooks<'a> {
        Hooks {
            cx: self.cx,
            page,
            guild: &core.server,
            channels: self.cx.app.webhook_channels(&core.server),
            input: webhook,
            copy,
            channel_list,
            open: self.s.open == Some(Drop::WebhookChannel),
            copied: self.s.copied.as_deref(),
            server: true,
        }
    }

    /// Integrations: the first page, the one a row of it opened, or an
    /// app's.
    pub(super) fn webhooks_page(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Element<'a, Message> {
        if page.tab != IntegrationsTab::Apps {
            return self.hooks(core, page).view();
        }
        match page.opened_app() {
            Some(app) => self.app_page(&core.server, page, app),
            None => {
                let creates = !self.cx.app.webhook_channels(&core.server).is_empty();
                self.integrations(page, creates)
            }
        }
    }

    /// The first page: a row for Webhooks and one for Channels Followed, each
    /// opening its page while it has any, then Bots and Apps, each with who
    /// added it and when and what it has, and a search over many.
    fn integrations(self, page: &'a WebhooksPage, creates: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mut parts = column![
            form::headline(theme, tr("Integrations")),
            column![
                form::note(
                    theme,
                    tr(
                        "Customize your server with integrations. Manage webhooks, followed channels, and apps.",
                    ),
                ),
                learn_more(theme, INTEGRATIONS_HELP),
            ]
            .spacing(4),
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, t(error)));
        }
        let followed = page.webhooks.iter().filter(|hook| hook.kind == 2).count();
        let webhooks = page.webhooks.len() - followed;
        let create: Option<Element<'a, Message>> = (webhooks == 0).then(|| {
            action(
                theme,
                tr("Create Webhook"),
                Kind::Primary,
                (creates && !page.busy).then(|| webhook(WebhookInput::Create)),
            )
            .into()
        });
        let plural = |count: usize, what: &str| {
            t(format!(
                "{count} {what}{}",
                if count == 1 { "" } else { "s" }
            ))
        };
        let mut list = column![
            self.part_row(
                Icon::Webhook,
                tr("Webhooks"),
                plural(webhooks, "webhook"),
                (webhooks > 0).then_some(IntegrationsTab::Webhooks),
                create,
            ),
            self.part_row(
                Icon::Announcement,
                tr("Channels Followed"),
                plural(followed, "channel"),
                (followed > 0).then_some(IntegrationsTab::Followed),
                None,
            ),
        ]
        .spacing(form::GAP);
        if let Some(apps) = &page.apps {
            list = list.push(form::rule(theme)).push(
                text(tr("Bots and Apps"))
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text),
            );
            if apps.len() > SEARCHED {
                list = list.push(search_field(
                    look,
                    APP_SEARCH,
                    tr("Search apps"),
                    &page.app_search,
                    |text| webhook(WebhookInput::SearchApps(text)),
                ));
            }
            let mut any = false;
            for app in page.listed_apps() {
                any = true;
                list = list.push(self.app_card(app));
            }
            if !any {
                list = list.push(if apps.is_empty() {
                    empty(
                        look,
                        Icon::Robot,
                        [Icon::Puzzle, Icon::Slash],
                        tr("You don't have any apps yet!"),
                        tr("Visit the App Directory to add apps to your server"),
                        None,
                    )
                } else {
                    empty(
                        look,
                        Icon::Search,
                        [Icon::Robot, Icon::Puzzle],
                        tr("No installed apps matched your search."),
                        "",
                        None,
                    )
                });
            }
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// A row of the first page's: its icon on a disc, its name and how many
    /// it has, and the arrow of one that opens, or what `trailing` it has
    /// instead.
    fn part_row(
        self,
        icon: Icon,
        label: &'a str,
        count: String,
        opens: Option<IntegrationsTab>,
        trailing: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let disc = theme.raised;
        let mut line = row![
            container(look.glyph(icon, 24, theme.secondary))
                .center(PICTURE)
                .style(move |_| rounded(disc, PICTURE / 2.0)),
            column![
                text(label).size(16).font(SEMIBOLD).color(theme.text),
                text(count).size(12).color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(form::GAP)
        .align_y(Alignment::Center);
        if opens.is_some() {
            line = line.push(look.glyph(Icon::ChevronRight, 20, theme.secondary));
        }
        let row: Element<'a, Message> = match (opens, trailing) {
            (Some(tab), _) => crate::widgets::press::key_button(
                label,
                theme.accent,
                8.0,
                Some(webhook(WebhookInput::Tab(tab))),
                button(line)
                    .padding(16)
                    .width(Length::Fill)
                    .style(controls::lit_style(None, theme.wash(0.04), 8.0))
                    .on_press(webhook(WebhookInput::Tab(tab))),
            ),
            (None, Some(trailing)) => container(line.push(trailing)).padding(16).into(),
            (None, None) => container(line).padding(16).into(),
        };
        container(row)
            .width(Length::Fill)
            .style(card_style(theme))
            .into()
    }

    /// An app's icon.
    fn app_icon(self, app: &ServerApp) -> Element<'a, Message> {
        self.cx
            .avatar(app.icon.as_deref(), &app.name, PICTURE, PICTURE / 2.0, 1.0)
    }

    /// When an app was added, and by whom.
    fn added(self, app: &ServerApp) -> Element<'a, Message> {
        let added = day(app.added_ms);
        marked(
            self.cx,
            Icon::Clock,
            t(match &app.added_by {
                Some(user) => format!("Added on {added} by {user}"),
                None => format!("Added on {added}"),
            }),
        )
    }

    /// An app's card: its icon, name, who added it when and what it has,
    /// opening its page on a press.
    fn app_card(self, app: &'a ServerApp) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mut has = row![].spacing(6);
        if app.permissions.is_some() {
            has = has.push(self.has(Icon::Robot, tr("Bot")));
        }
        if app
            .scopes
            .iter()
            .any(|scope| scope == "applications.commands")
        {
            has = has.push(self.has(Icon::Slash, tr("Commands")));
        }
        let head = button(
            row![
                self.app_icon(app),
                column![
                    text(app.name.clone())
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    self.added(app),
                ]
                .spacing(2)
                .width(Length::Fill),
                has,
                look.glyph(Icon::ChevronRight, 20, theme.secondary),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .width(Length::Fill)
        .style(controls::lit_style(None, theme.wash(0.04), 8.0))
        .on_press(webhook(WebhookInput::OpenApp(app.id.clone())));
        container(key_button(
            app.name.as_str(),
            theme.accent,
            8.0,
            Some(webhook(WebhookInput::OpenApp(app.id.clone()))),
            head,
        ))
        .width(Length::Fill)
        .style(card_style(theme))
        .into()
    }

    /// A chip of something an app has.
    fn has(self, icon: Icon, label: &'a str) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ground = theme.raised;
        container(
            row![
                look.glyph(icon, 14, theme.secondary),
                text(label).size(12).font(MEDIUM).color(theme.secondary),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_| rounded(ground, 12))
        .into()
    }

    /// An app's page: who it is, its commands' permissions, what its bot may
    /// and may not do, its scopes and Remove App.
    fn app_page(
        self,
        server: &str,
        page: &'a WebhooksPage,
        app: &'a ServerApp,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mut parts = column![
            trail(
                self.cx,
                webhook(WebhookInput::OpenApp(app.id.clone())),
                &app.name
            ),
            row![
                self.app_icon(app),
                column![
                    text(app.name.clone())
                        .size(20)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    self.added(app),
                ]
                .spacing(2)
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
            form::rule(theme),
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, t(error)));
        }
        let mut body = column![].spacing(24).padding(Padding {
            right: 12.0,
            ..Padding::ZERO
        });
        if let Some(commands) = page
            .commands
            .as_deref()
            .filter(|commands| commands.app == app.application)
        {
            body = body
                .push(self.command_section(server, commands))
                .push(form::rule(theme));
        }
        body = body.push(self.bot_section(app)).push(form::rule(theme));
        if !app.scopes.is_empty() {
            body = body
                .push(form::group([
                    form::label(theme, tr("Scopes")),
                    form::note(theme, app.scopes.join(", ")),
                ]))
                .push(form::rule(theme));
        }
        body = body.push(form::beside(
            form::note(
                theme,
                tr(
                    "Removing this integration will remove any apps (including bots and webhooks) on this page from your server. This action cannot be undone.",
                ),
            ),
            action(
                theme,
                tr("Remove App"),
                Kind::Danger,
                (!page.busy).then(|| webhook(WebhookInput::RemoveApp)),
            ),
        ));
        parts
            .push(scroll_view(body).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// What an app's bot may do in the server, ticked, and what it may not,
    /// crossed.
    fn bot_section(self, app: &'a ServerApp) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(bits) = app.permissions else {
            return banner(
                look,
                Icon::CircleInfoFilled,
                theme.accent,
                text(tr("This application does not have a bot in this server."))
                    .size(14)
                    .color(theme.text)
                    .width(Length::Fill),
            );
        };
        let (granted, denied): (Vec<_>, Vec<_>) = ROLE_PERMISSIONS
            .iter()
            .flat_map(|group| group.permissions)
            .partition(|permission| bits & (1_u64 << permission.bit) != 0);
        let granted = granted.into_iter().map(|info| tr(info.title)).collect();
        // Those of Community servers alone only count where they're given.
        let denied = denied
            .into_iter()
            .filter(|info| !info.community)
            .map(|info| tr(info.title))
            .collect();
        column![
            form::label(theme, tr("Bot")),
            form::group([
                text(tr("Granted permissions"))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.secondary)
                    .into(),
                self.permission_list(granted, Icon::Check, crate::style::good(theme)),
            ]),
            form::group([
                text(tr("Denied permissions"))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.secondary)
                    .into(),
                self.permission_list(denied, Icon::X, theme.danger_text),
            ]),
        ]
        .spacing(form::GAP)
        .into()
    }

    /// Permissions in two columns, down the first, each after `icon`.
    fn permission_list(
        self,
        names: Vec<&'static str>,
        icon: Icon,
        ink: Color,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        if names.is_empty() {
            return form::note(theme, tr("None"));
        }
        let half = names.len().div_ceil(2);
        let side = |names: &[&'static str]| {
            column(names.iter().map(|name| {
                row![
                    look.glyph(icon, 16, ink),
                    text(*name).size(14).color(theme.text).width(Length::Fill),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center)
                .into()
            }))
            .spacing(6)
        };
        let (first, second) = names.split_at(half);
        form::halves(side(first), side(second))
    }

    /// Delete Webhook's, Unfollow's or Remove App's question, or Command
    /// Permissions' dialogs.
    pub(super) fn webhook_dialogs(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Vec<Element<'a, Message>> {
        if page.removing {
            return self.remove_app_dialog(page).into_iter().collect();
        }
        let mut dialogs = self.command_dialogs(&core.server, page);
        dialogs.extend(self.hooks(core, page).delete_dialog());
        dialogs
    }

    /// Remove App's question, in Discord's words.
    fn remove_app_dialog(self, page: &'a WebhooksPage) -> Option<Element<'a, Message>> {
        let app = page.opened_app()?;
        let theme = self.cx.look.theme;
        let mut body = column![
            text(t(format!("Remove {}", app.name)))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(t(format!(
                "Are you sure you want to remove {}?",
                app.name
            )))
            .size(14)
            .color(theme.secondary),
            text(tr(
                "Removing this integration will remove any apps (including bots and webhooks) on this page from your server. This action cannot be undone."
            ))
            .size(14)
            .color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &page.error {
            body = body.push(form::error(theme, t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                (!page.busy).then(|| webhook(WebhookInput::Cancel)),
            )
            .into(),
            action(
                theme,
                tr("Remove"),
                Kind::Danger,
                (!page.busy).then(|| webhook(WebhookInput::Confirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            webhook(WebhookInput::Cancel),
        ))
    }
}
