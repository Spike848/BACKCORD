//! Settings as they're drawn: the card over the window, its column of pages
//! with the search and the build's stamp, and the page open.

use super::{column, *};

impl<'a> Page<'a> {
    pub(super) fn linked(self) -> bool {
        discord_linked(self.cx.state)
    }

    /// The light over the setting the search went to: a band that fades, or
    /// an outline that stays as it is with Reduced motion.
    pub(super) fn lit(self) -> Element<'a, Message> {
        const AROUND: f32 = 8.0;
        let Some((spot, since)) = self.s.lit.filter(|_| self.s.marked.is_none()) else {
            return Space::new().into();
        };
        container(self.glow(since).height(spot.height + 2.0 * AROUND))
            .padding(iced::Padding::ZERO.top((spot.y - form::PAGE_TOP - AROUND).max(0.0)))
            .into()
    }

    /// The light over the card of the plug-in `name`, while it's the one
    /// the search went to.
    pub(super) fn card_light(self, name: &str) -> Option<Element<'a, Message>> {
        let (_, since) = self.s.lit?;
        (self.s.marked.as_deref() == Some(name))
            .then(|| self.glow(since).height(Length::Fill).into())
    }

    /// A light on since `since`, going out over [`LIT`].
    fn glow(self, since: std::time::Instant) -> crate::widgets::Gauge<'a> {
        let still = crate::access::still(&self.cx.layout.prefs);
        light(since, self.cx.look.theme.accent, still)
    }

    /// The page of `section`.
    pub(super) fn page_of(self, section: Section) -> Element<'a, Message> {
        match section {
            Section::Account => self.account_page(),
            Section::PasswordSecurity => self.password_security_page(),
            Section::AccountStatus => self.account_status_page(),
            Section::Devices => self.devices_page(),
            Section::FamilyCenter => self.family_center_page(),
            Section::Nitro => self.nitro_page(),
            Section::Subscriptions => self.subscriptions_page(),
            Section::Billing => self.billing_page(),
            Section::StreamerMode => self.streamer_mode_page(),
            Section::DataPrivacy => self.data_privacy_page(),
            Section::Voice => self.voice_page(),
            Section::Messages => self.messages_page(),
            Section::Notifications => self.notifications_page(),
            Section::Accessibility => self.accessibility_page(),
            Section::Discord => self.discord_page(),
            Section::Advanced => self.advanced_page(),
            Section::Security => self.security_page(),
            Section::Appearance => self.appearance_page(),
            Section::Performance => self.performance_page(),
            Section::Services => self.services_page(),
            Section::DiscordChanges => self.discord_changes_page(),
            Section::Games => self.games_page(),
            Section::Privacy => self.privacy_page(),
            Section::ActivityPrivacy => self.activity_privacy_page(),
            Section::Clips => self.clips_page(),
            Section::Overlay => self.overlay_page(),
            Section::Keybinds => self.keybinds_page(),
            Section::Language => self.language_page(),
            Section::About => self.about_page(),
            Section::Help => self.help_page(),
            Section::Extras => self.extras_page(),
            Section::Tools => self.tools_page(),
            Section::BackyScanner
            | Section::BackyPresenceLab
            | Section::BackySendTrail
            | Section::Stalking => self.backy_page(section),
            Section::Connections => self.connections_page(),
            Section::AuthorizedApps => self.authorized_apps_page(),
            Section::ServerBoost => self.server_boost_page(),
            Section::GiftInventory => self.gift_inventory_page(),
        }
    }

    pub(super) fn view(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let section = settings.section();
        // The page's sections fold while it's built, open during a search.
        let folding = crate::form::Folding::begin(
            self.cx.look,
            section.key(),
            &self.cx.layout.prefs.folded_settings,
            !settings.query.trim().is_empty(),
        );
        let page = self.page_of(section);
        drop(folding);
        let line = bar(theme.line, Length::Fill, 1);
        let header = column![
            row![
                text(section.title())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                self.cx
                    .look
                    .icon_button(
                        Icon::X,
                        backcord_iced_kit::i18n::tr("Close Settings"),
                        Message::Settings(Event::Close),
                    )
                    .size(32.0, 18)
                    .below()
            ]
            .padding(iced::Padding {
                left: 16.0,
                right: 8.0,
                ..iced::Padding::ZERO
            })
            .height(HEADER - 1.0)
            .align_y(Alignment::Center),
            line
        ];
        // Another page comes in its own way, under the header that stays.
        let page: Element<'a, Message> =
            crate::widgets::motion::enter(page, crate::widgets::motion::key(section.title()));
        // Always a stack, so lighting a setting keeps the page's state.
        let page = iced::widget::stack![page, self.lit()];
        let body = scroll_view(
            container(container(page).max_width(form::COLUMN))
                .padding(iced::Padding {
                    top: form::PAGE_TOP,
                    right: form::PAGE_SIDE,
                    bottom: form::PAGE_BOTTOM,
                    left: form::PAGE_SIDE,
                })
                .center_x(Length::Fill),
        )
        .id(iced::widget::Id::new(PAGE))
        .height(Length::Fill);
        // Settings Theme's gradient behind the card, its grounds over it.
        let themed = crate::look_extras::settings_ground(self.cx);
        let panel = crate::look_extras::over_ground(theme.panel, themed.is_some());
        let radius = crate::sheet::RADIUS;
        let content = container(column![header, body])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| {
                crate::style::rounded(panel, crate::style::corners([0.0, radius, radius, 0.0]))
            });
        let chat = crate::look_extras::over_ground(theme.chat, themed.is_some());
        let card = row![
            container(self.nav())
                .width(NAV)
                .height(Length::Fill)
                .style(move |_| {
                    crate::style::rounded(chat, crate::style::corners([radius, 0.0, 0.0, radius]))
                }),
            content
        ];
        // A feature's settings, over the rest.
        // Always a stack, with nothing over the card when no dialog is open:
        // a card that became a stack's would lose its widgets' state, so the
        // page would jump back to its top when a dialog opens or closes.
        let extra: Element<'a, Message> = match settings
            .extra
            .filter(|_| section == Section::Extras || pages::plugin_homes::PAGES.contains(&section))
        {
            Some(extra) => dialog::inner(self.extra_dialog(extra), "settings-extra"),
            None => iced::widget::Space::new().into(),
        };
        let card: Element<'a, Message> = match themed {
            Some(ground) => container(card)
                .style(move |_| container::Style {
                    background: Some(ground),
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                })
                .into(),
            None => card.into(),
        };
        let card: Element<'a, Message> = iced::widget::stack![card, extra].into();
        // The question before signing out, which the column asks on any page,
        // or an account's dialog.
        let over = if settings.signing_out {
            self.sign_out_dialog()
        } else if changes_account(section) {
            self.account_dialog().or_else(|| self.log_out_dialog())
        } else if LINKED_PAGES.contains(&section) {
            self.unlink_dialog()
        } else if section == Section::FamilyCenter {
            self.family_dialog()
        } else if section == Section::ServerBoost {
            self.boost_dialog()
        } else if BILLING_PAGES.contains(&section) {
            self.billing_dialog()
        } else if section == Section::Stalking {
            // Stalking's warning, the first time it's turned on.
            crate::backy::stalking_dialog(&settings.backy.stalking, self.cx)
        } else {
            None
        };
        let over: Element<'a, Message> = match over {
            Some(dialog) => dialog::inner(dialog, "settings-dialog"),
            None => iced::widget::Space::new().into(),
        };
        let card: Element<'a, Message> = iced::widget::stack![card, over].into();
        self.beside_blend(crate::sheet::backdrop(
            theme,
            card,
            margin(self.cx.look.window),
            Message::Settings(Event::Close),
        ))
    }

    /// The account's name in its display name style, where it has one that
    /// fits in `room`; else plain, cut short with an ellipsis.
    pub(super) fn account_name(self, size: f32, room: f32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = self.cx.account.name.as_str();
        let style = self
            .cx
            .state
            .cosmetics
            .style(self.cx.state.account_style.as_ref());
        if let Some(style) = style
            && !form::is_listing()
            && let Some(look) = crate::looks::name_look(Some(style), name, false, theme.dark)
        {
            let version = iced::advanced::graphics::text::font_system()
                .read()
                .expect("font system")
                .version();
            let key = (*style, size as u32, version, theme.dark);
            let mut drawn = self.s.names.borrow_mut();
            let known = drawn
                .iter()
                .position(|made| made.name == name && made.key == key);
            let at = known.unwrap_or_else(|| {
                // One a size: the head's and Account Info's.
                drawn.retain(|made| made.key.1 != key.1);
                drawn.push(OwnName {
                    name: name.to_owned(),
                    key,
                    picture: crate::paint::NamePicture::new(&look, name, size, 700),
                });
                drawn.len() - 1
            });
            let picture = &drawn[at].picture;
            if picture.width <= room {
                return picture.view();
            }
        }
        crate::elide::elide(name)
            .size(size)
            .font(BOLD)
            .color(theme.text)
            .into()
    }

    /// The sections' column: the account with Edit Profile, the search,
    /// the sections under their groups (only those that match a search),
    /// and which build this is.
    fn nav(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let account = self.cx.account;
        let linked = self.linked();
        let mut names = column![self.account_name(16.0, HEAD_NAME)].spacing(4);
        if linked {
            let (muted, ink) = (theme.muted, theme.text);
            names = names.push(crate::widgets::press::key_button(
                backcord_iced_kit::i18n::tr("Edit Profile"),
                theme.text,
                4.0,
                Some(Message::Settings(Event::EditProfile)),
                button(
                    row![
                        text(backcord_iced_kit::i18n::tr("Edit Profile")).size(14),
                        self.cx.look.glyph(Icon::Pencil, 12, theme.muted)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding(0)
                .height(20)
                .on_press(Message::Settings(Event::EditProfile))
                .style(controls::ink_style(muted, ink)),
            ));
        }
        // The avatar moves and wears its decoration, which reaches past it by
        // a tenth on each side: nothing around it clips, nor the name, whose
        // style's halo does too.
        let state = self.cx.state;
        let head = row![
            self.cx.face(
                crate::pictures::Face::new(account.avatar.as_deref(), &account.name, HEAD_FACE)
                    .decoration(
                        state
                            .cosmetics
                            .decoration(state.account_decoration.as_deref()),
                        true,
                    )
            ),
            container(names).width(Length::Fill)
        ]
        .spacing(HEAD_GAP)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            left: HEAD_LEFT,
            right: HEAD_RIGHT,
            ..iced::Padding::ZERO
        })
        .height(56);
        let search = container(
            controls::field(
                theme,
                SEARCH,
                backcord_iced_kit::i18n::tr("Search settings"),
                &settings.query,
                false,
                true,
            )
            .size(14)
            .padding([11, 12])
            .on_input(|query| Message::Settings(Event::Search(query)))
            .on_submit(Message::Settings(Event::FindFirst)),
        )
        .padding([0, 16]);
        // As the page's own search reads it: spaces around it count for none.
        let query = fold(&settings.query);
        let entries = if query.is_empty() {
            self.all_rows()
        } else {
            self.result_rows(&query)
        };
        let list = scroll_view(container(entries).padding(iced::Padding {
            left: 16.0,
            right: 16.0,
            bottom: 16.0,
            ..iced::Padding::ZERO
        }))
        .height(Length::Fill);
        let mut nav = column![head, search, list];
        if let Some(notice) = self.update_notice() {
            nav = nav.push(notice);
        }
        nav.push(self.build_stamp(settings.copied))
            .spacing(16)
            .padding(iced::Padding {
                top: 16.0,
                ..iced::Padding::ZERO
            })
            .into()
    }

    /// Discord's last rows: What's New, which opens Updates with this
    /// version and a newer one's notes, and Log Out, which asks first (Back
    /// to sign in in the preview, which has nothing to sign out of).
    fn foot_rows(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let tr = backcord_iced_kit::i18n::tr;
        let row = |icon, label: &'static str, danger, message| {
            crate::sheet::nav_row(
                look,
                icon,
                label,
                crate::sheet::NavState {
                    selected: false,
                    danger,
                    fresh: false,
                },
                NAV_ROW,
                message,
            )
        };
        let out = if self.cx.state.preview {
            row(
                Icon::LogOut,
                tr("Back to sign in"),
                false,
                Message::Settings(Event::Account(pages::AccountEvent::SignOut(false))),
            )
        } else {
            row(
                Icon::LogOut,
                tr("Log Out"),
                true,
                Message::Settings(Event::Account(pages::AccountEvent::AskSignOut(true))),
            )
        };
        column![
            bar(look.theme.line, Length::Fill, 1),
            row(
                Icon::Announcement,
                tr("What's New"),
                false,
                Message::Settings(Event::Open(Section::About)),
            ),
            out
        ]
        .spacing(8)
        .padding(iced::Padding::ZERO.top(16.0))
        .into()
    }

    /// The column's groups and their sections, with no search: a group folds
    /// under its name with a click.
    fn all_rows(self) -> iced::widget::Column<'a, Message> {
        let theme = self.cx.look.theme;
        let folded_groups = &self.cx.layout.prefs.folded_settings;
        let mut entries = column![];
        for (index, (group, sections)) in GROUPS.iter().enumerate() {
            let key = nav_key(group);
            let at = crate::app::key(&key);
            let folded = folded_groups.contains(&key);
            let name = crate::widgets::press::key_button(
                backcord_iced_kit::i18n::tr(group),
                theme.text,
                4.0,
                Some(Message::Settings(Event::Fold(key.clone()))),
                button(
                    row![
                        self.cx.look.chevron(!folded, 12, theme.muted),
                        crate::elide::elide(backcord_iced_kit::i18n::tr(group))
                            .size(12)
                            .color(theme.muted),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding([0, 4])
                .width(Length::Fill)
                .height(24)
                .on_press(Message::Settings(Event::Fold(key)))
                .style(controls::lit_style(None, theme.wash(0.06), 4.0)),
            );
            entries = entries.push(
                container(name)
                    .padding(iced::Padding {
                        top: if index == 0 { 0.0 } else { 16.0 },
                        left: 4.0,
                        ..iced::Padding::ZERO
                    })
                    .height(if index == 0 { 24.0 } else { 40.0 })
                    .align_y(Alignment::Center),
            );
            let mut rows = column![];
            if index == 0 {
                rows = rows.push(self.account_rows(""));
            }
            for &section in *sections {
                // Account's own are under its row.
                if ACCOUNT_PAGES.contains(&section) || !listed(section, self.cx.state) {
                    continue;
                }
                rows = rows.push(self.nav_row(section, self.s.section() == section));
            }
            // They go in and out of sight under the name.
            entries = entries.push(crate::widgets::unroll::fold(rows, !folded, at));
        }
        entries.push(self.foot_rows())
    }

    /// What the search for `query`, folded, found, best first: each page
    /// that matches or has a setting that does, those under it, Account's
    /// pages under its own row, and the plug-ins under Plugins, each with
    /// the page it's on. At the end, the same words among the plugins.
    fn result_rows(self, query: &str) -> iced::widget::Column<'a, Message> {
        let theme = self.cx.look.theme;
        let found = &self.s.found;
        // Account's row, which is none of the pages, when one of them is.
        let account = self
            .account_found(query)
            .into_iter()
            .map(|page| found.score(page).max(1))
            .max();
        let mut results: Vec<(u32, Option<Section>)> =
            account.map(|score| (score, None)).into_iter().collect();
        results.extend(
            GROUPS
                .iter()
                .flat_map(|(_, sections)| sections.iter().copied())
                .filter(|section| {
                    !ACCOUNT_PAGES.contains(section) && listed(*section, self.cx.state)
                })
                .map(|section| (found.score(section), Some(section)))
                .filter(|(score, _)| *score > 0),
        );
        // Those as good stay in the column's order.
        results.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut entries = column![];
        if results.is_empty() {
            entries = entries.push(
                container(
                    text(backcord_iced_kit::i18n::tr("No results"))
                        .size(14)
                        .color(theme.muted),
                )
                .padding([8, 8]),
            );
        }
        for (_, section) in results {
            let Some(section) = section else {
                entries = entries.push(self.account_rows(query));
                continue;
            };
            entries = entries.push(self.nav_row(section, self.s.section() == section));
            let mut leaves = self.found_rows(section);
            if section == Section::Extras {
                leaves.extend(self.found_cards());
            }
            if !leaves.is_empty() {
                entries = entries.push(crate::sheet::nav_leaves(theme, leaves));
            }
        }
        entries.push(crate::sheet::nav_leaf(
            self.cx.look,
            backcord_iced_kit::i18n::tr("Search the plugins too"),
            false,
            NAV_LEAF,
            Message::Settings(Event::FindPlugins),
        ))
    }

    /// Account's pages a search for `query` shows, all of them without one.
    fn account_found(self, query: &str) -> Vec<Section> {
        let discord = self.linked() || self.cx.state.preview;
        let account = backcord_iced_kit::i18n::tr("Account");
        let named = !query.is_empty() && fold(account).contains(query);
        ACCOUNT_PAGES
            .into_iter()
            .filter(|page| discord || *page == Section::Account)
            .filter(|page| query.is_empty() || named || self.s.found.score(*page) > 0)
            .collect()
    }

    /// The best settings the search found on `section`, each going to it.
    fn found_rows(self, section: Section) -> Vec<Element<'a, Message>> {
        self.s
            .found
            .rows
            .iter()
            .filter(|(_, row)| row.section == section)
            .map(|(_, row)| {
                crate::sheet::nav_leaf(
                    self.cx.look,
                    search::quiet(&row.label),
                    false,
                    NAV_LEAF,
                    Message::Settings(Event::Find(section, row.label.clone())),
                )
            })
            .collect()
    }

    /// The best plug-ins the search found, each going to its card, with
    /// the page that has it when that isn't Plugins.
    fn found_cards(self) -> Vec<Element<'a, Message>> {
        self.s
            .found
            .cards
            .iter()
            .map(|(_, card)| {
                let home = card.home.filter(|home| listed(*home, self.cx.state));
                let words = match home {
                    Some(home) => format!("{} · {}", card.name, home.title()),
                    None => card.name.clone(),
                };
                crate::sheet::nav_leaf(
                    self.cx.look,
                    words,
                    false,
                    NAV_LEAF,
                    Message::Settings(Event::FindCard(card.clone())),
                )
            })
            .collect()
    }

    /// Account's row, and under it while unfolded its pages, indented past
    /// a guide line: Account Info alone for an account not linked to
    /// Discord, which has no others. A search shows the pages that match,
    /// unfolded, and Account itself when its name does.
    fn account_rows(self, query: &str) -> Element<'a, Message> {
        let look = self.cx.look;
        let shown = self.s.section();
        let account = backcord_iced_kit::i18n::tr("Account");
        let pages = self.account_found(query);
        if pages.is_empty() {
            return Space::new().into();
        }
        let open = !query.is_empty() || !self.s.account_folded;
        let mut rows = column![crate::sheet::nav_branch(
            look,
            Icon::User,
            account,
            open,
            ACCOUNT_PAGES.contains(&shown),
            NAV_ROW,
            Message::Settings(Event::FoldAccount),
        )];
        let leaves = pages
            .into_iter()
            .flat_map(|page| {
                let mut rows = vec![crate::sheet::nav_leaf(
                    look,
                    page.title(),
                    shown == page,
                    NAV_LEAF,
                    Message::Settings(Event::Open(page)),
                )];
                let found = self.found_rows(page);
                if !found.is_empty() {
                    rows.push(crate::sheet::nav_leaves(look.theme, found));
                }
                rows
            })
            .collect();
        let leaves = container(crate::sheet::nav_leaves(look.theme, leaves))
            .padding(iced::Padding::ZERO.top(2.0));
        let at = crate::app::key("account");
        rows = rows.push(crate::widgets::unroll::fold(leaves, open, at));
        rows.into()
    }

    /// A section's row.
    fn nav_row(self, section: Section, selected: bool) -> Element<'a, Message> {
        let fresh = section.page().is_some_and(|page| {
            new_tags::page_new(
                self.cx.layout.first_version.as_deref(),
                &self.cx.layout.seen_new,
                page,
            )
        });
        crate::sheet::nav_row(
            self.cx.look,
            section.icon(),
            section.title(),
            crate::sheet::NavState {
                selected,
                danger: false,
                fresh,
            },
            NAV_ROW,
            Message::Settings(Event::Open(section)),
        )
    }

    /// Which build this is, under the sections: a click copies it as one
    /// line.
    fn build_stamp(self, copied: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let build = self.cx.build;
        if build.headline.is_empty() {
            return Space::new().into();
        }
        let tint = build_tint(theme, build.tone);
        let mut second = row![
            text(if copied {
                backcord_iced_kit::i18n::tr("Copied")
            } else {
                build.channel.as_str()
            })
            .size(12)
            .font(BOLD)
            .color(if copied { theme.text } else { tint })
        ];
        if !copied && !build.details.is_empty() {
            second = second.push(
                crate::elide::elide(format!(" · {}", build.details))
                    .size(12)
                    .color(theme.muted),
            );
        }
        let face = crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr("Copy version"),
            theme.text,
            6.0,
            Some(Message::Settings(Event::CopyVersion)),
            button(
                column![
                    crate::elide::elide(build.headline.as_str())
                        .size(12)
                        .color(theme.muted),
                    second
                ]
                .spacing(4),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .on_press(Message::Settings(Event::CopyVersion))
            .style(|_, _| button::Style::default()),
        );
        let face = iced::widget::tooltip(
            face,
            controls::tip(theme, backcord_iced_kit::i18n::tr("Click to copy")),
            iced::widget::tooltip::Position::Top,
        );
        column![bar(theme.line, Length::Fill, 1), face]
            .spacing(8)
            .padding(iced::Padding {
                left: 16.0,
                right: 16.0,
                bottom: 8.0,
                ..iced::Padding::ZERO
            })
            .height(62)
            .into()
    }
}

/// The light the search leaves on what it found, on since `since` and going
/// out over [`LIT`], each frame with nothing else drawn; `still`, an outline
/// that stays.
fn light<'a>(since: std::time::Instant, accent: Color, still: bool) -> crate::widgets::Gauge<'a> {
    use crate::widgets::{gauge_due, part_gauge, parts};
    let every = if still {
        LIT
    } else {
        std::time::Duration::from_millis(33)
    };
    part_gauge(every, move |bounds| -> parts::Paint {
        std::rc::Rc::new(move |now: std::time::Instant| {
            let gone = now.saturating_duration_since(since).as_secs_f32() / LIT.as_secs_f32();
            let (edge, ground) = if still {
                (1.0, 0.0)
            } else {
                let left = (1.0 - gone).clamp(0.0, 1.0);
                (left, 0.18 * left)
            };
            let band = iced::advanced::renderer::Quad {
                bounds,
                border: iced::border::rounded(8)
                    .width(2)
                    .color(Color { a: edge, ..accent }),
                ..Default::default()
            };
            let ground = Color {
                a: ground,
                ..accent
            };
            parts::Painted {
                shapes: vec![iced_wgpu::swap::Shape::Quad(band, ground.into())],
                due: Some(gauge_due(now, every)),
            }
        })
    })
}

#[cfg(test)]
mod light_tests {
    use std::time::Duration;

    use super::*;
    use crate::widgets::parts::rehearsal::Rehearsal;

    #[test]
    fn the_searchs_light_goes_out_with_no_whole_frame() {
        let mut window = Rehearsal::default();
        let mut draws = |still| {
            let light = light(std::time::Instant::now(), Color::WHITE, still).height(40);
            let light: Element<'_, Message> = light.into();
            let drawn = window.draws(light, iced::Size::new(300.0, 40.0), None);
            assert_eq!(drawn.whole, iced::window::RedrawRequest::Wait);
            let later = drawn.now + LIT / 2;
            let (new, next) = window.frame(later).expect("no whole frame");
            let rests = next.expect("it goes on") > later + Duration::from_millis(33);
            (new.len(), rests)
        };
        assert_eq!(draws(false), (1, false), "fainter, at every frame");
        assert_eq!(draws(true), (0, true), "as it was");
    }
}
