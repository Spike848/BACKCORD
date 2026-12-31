//! Plugins' page: the search, the cards in their sections, Custom Plugins at
//! its foot, and the cards at home on other pages.

use super::{column, *};

impl<'a> Page<'a> {
    /// Tools: the plugins that are tools of their own.
    pub(in crate::settings) fn tools_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Tools")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Tools that work beside your chats: each starts off until you turn it on, and its gear opens its settings.",
                ),
            ),
        ];
        // The cards are all the page has: no Plugins heading over them.
        parts.extend(
            self.homed_plugins(crate::settings::Section::Tools)
                .into_iter()
                .skip(1),
        );
        form::page(parts)
    }

    /// One of Backy's pages (`backy.rs`): Backy Scanner, Backy Presence
    /// Lab, Backy Send Trail or Stalking.
    pub(in crate::settings) fn backy_page(
        self,
        section: crate::settings::Section,
    ) -> Element<'a, Message> {
        form::page(crate::backy::page(&self.s.backy, section, self.cx))
    }

    /// The plugin cards at home on `section` (`plugin_homes.rs`), two to a
    /// row under a Plugins heading; none for a page without any.
    pub(in crate::settings) fn homed_plugins(
        self,
        section: crate::settings::Section,
    ) -> Vec<Element<'a, Message>> {
        // The search has every card from Plugins itself.
        if form::is_listing() {
            return Vec::new();
        }
        let theme = self.cx.look.theme;
        HOMED.set(Some(section));
        let cards: Vec<Element<'a, Message>> = self
            .plugin_cards()
            .into_iter()
            .filter(|card| card.home == Some(section))
            .filter_map(|card| card.element)
            .collect();
        HOMED.set(None);
        if cards.is_empty() {
            return Vec::new();
        }
        let mut grid = column![].spacing(12);
        grid = grid.extend(self.card_rows(cards));
        vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Plugins")),
            grid.into(),
        ]
    }
}

impl<'a> Page<'a> {
    /// The plugin cards' rows: two to a row, or one where the page has no
    /// room for two (a small window, or a large zoom), whose words broke.
    fn card_rows(self, cards: Vec<Element<'a, Message>>) -> Vec<Element<'a, Message>> {
        if crate::settings::page_room(self.cx.look.window) < CARDS_ABREAST {
            return cards;
        }
        let mut rows = Vec::with_capacity(cards.len().div_ceil(2));
        let mut cards = cards.into_iter();
        while let Some(first) = cards.next() {
            let second = cards
                .next()
                .unwrap_or_else(|| Space::new().width(Length::Fill).into());
            rows.push(row![first, second].spacing(12).into());
        }
        rows
    }

    pub(in crate::settings) fn extras_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let cards = self.plugin_cards();
        let searching = self.narrowed();
        let search = form::field(
            theme,
            PLUGIN_SEARCH,
            tr("Search plugins"),
            &self.s.plugin_search,
        )
        .on_input(|query| Message::Settings(Event::PluginSearch(query)));
        let total = cards.len();
        let active = cards.iter().filter(|card| card.on).count();
        let mut none_found = true;
        let mut sections: Vec<Vec<Element<'a, Message>>> =
            PluginGroup::ALL.iter().map(|_| Vec::new()).collect();
        let mut starred: Vec<Element<'a, Message>> = Vec::new();
        let mut named: Vec<Element<'a, Message>> = Vec::new();
        for card in cards {
            // A card at home on another page shows there, unless starred
            // or searched for.
            if card.home.is_some() && !card.starred && !searching {
                continue;
            }
            if let Some(element) = card.element {
                none_found = false;
                if card.starred {
                    starred.push(element);
                } else if card.named {
                    named.push(element);
                } else {
                    sections[card.group as usize].push(element);
                }
            }
        }
        let mut grid = column![].spacing(12);
        // Plugin Stars: the starred cards first.
        if !starred.is_empty() {
            grid = grid.push(
                row![
                    self.cx.look.glyph(Icon::StarFilled, 18, theme.muted),
                    text(tr("Starred")).size(19).font(BOLD).color(theme.text),
                    text(starred.len().to_string()).size(14).color(theme.muted),
                ]
                .spacing(8)
                .padding([6, 8])
                .align_y(Alignment::Center),
            );
            grid = grid.extend(self.card_rows(starred));
        }
        grid = grid.extend(self.card_rows(named));
        for (group, section) in PluginGroup::ALL.into_iter().zip(sections) {
            if section.is_empty() {
                continue;
            }
            // A search or a filter opens every section, so what it finds
            // shows.
            let folded = !searching
                && prefs
                    .folded_plugin_groups
                    .iter()
                    .any(|key| key == group.key());
            let chevron = if folded {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            let head = row![
                self.cx.look.glyph(chevron, 18, theme.muted),
                text(tr(group.title()))
                    .size(19)
                    .font(BOLD)
                    .color(theme.text),
                text(section.len().to_string()).size(14).color(theme.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            grid = grid.push(
                iced::widget::button(container(head).padding([6, 8]).width(Length::Fill))
                    .padding(0)
                    .width(Length::Fill)
                    .on_press(pref(Pref::FoldPluginGroup(group.key())))
                    .style(backcord_iced_kit::controls::lit_style(
                        None,
                        theme.wash(0.06),
                        6.0,
                    )),
            );
            if folded {
                continue;
            }
            grid = grid.extend(self.card_rows(section));
        }
        let customs = self.found_customs();
        if none_found && customs.is_empty() {
            grid = grid.push(
                text(tr("No plugins found."))
                    .size(14)
                    .color(theme.secondary),
            );
        }
        let mut parts = vec![
            row![
                form::title(theme, tr("Plugins")),
                text(backcord_iced_kit::i18n::t(format!(
                    "{active} on, {total} in all"
                )))
                .size(15)
                .color(theme.secondary),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
            search.into(),
            choices(
                theme,
                &[tr("All"), tr("Turned on"), tr("Turned off")],
                PluginFilter::ALL
                    .iter()
                    .position(|filter| *filter == self.s.plugin_filter)
                    .unwrap_or(0),
                |index| {
                    Message::Settings(Event::PluginFilter(
                        PluginFilter::ALL.get(index).copied().unwrap_or_default(),
                    ))
                },
            ),
            form::note(
                theme,
                tr(
                    "The plugins for themes, calls, notifications and security are on those pages, and the tools on Tools; the search here finds them all.",
                ),
            ),
            grid.into(),
        ];
        // Safe Mode and the culprit finder, above the cards.
        parts.splice(3..3, self.sysplus_safe_row());
        parts.extend(self.custom_plugins(customs));
        form::page(parts)
    }

    /// Whether Plugins shows only some of its cards: those a search finds,
    /// or those on or off.
    fn narrowed(self) -> bool {
        !self.s.plugin_search.trim().is_empty() || self.s.plugin_filter != PluginFilter::All
    }

    /// The custom plug-ins Plugins' search and filter show.
    fn found_customs(self) -> Vec<backcord_core::plugins::Plugin> {
        let mut plugins = backcord_core::plugins::list();
        if self.narrowed() {
            let sought = Sought::of(&self.s.plugin_search);
            plugins.retain(|plugin| {
                let manifest = &plugin.manifest;
                self.s.plugin_filter.shows(plugin.enabled)
                    && (sought.finds(&manifest.name, &manifest.description)
                        || sought.finds(&plugin.id, &manifest.author))
            });
        }
        plugins
    }

    /// Custom Plugins: Load Plugin, the folder, the console, and a card for
    /// each of `plugins`, those loaded that the search finds.
    fn custom_plugins(
        self,
        plugins: Vec<backcord_core::plugins::Plugin>,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let settings = |event| Some(Message::Settings(event));
        // They run in the main window alone (`chatwin::start_plugins`).
        if crate::chatwin::is_child() {
            return vec![
                form::title(theme, tr("Custom Plugins")),
                form::note(
                    theme,
                    tr("Custom plugins are in BACKCORD's main window: turn them on and off there."),
                ),
            ];
        }
        let mut parts: Vec<Element<'a, Message>> = vec![
            form::title(theme, tr("Custom Plugins")),
            form::note(
                theme,
                tr(
                    "Plugins you write or are given, in Luau: a folder with its plugin.toml and main.lua, or a ZIP of it. They start off: turn on only those you trust, after reading what they ask for.",
                ),
            ),
            form::buttons([
                action(
                    theme,
                    tr("Load Plugin…"),
                    Kind::Primary,
                    settings(Event::PickPlugin).filter(|_| self.s.plugin_busy.is_none()),
                )
                .into(),
                action(
                    theme,
                    tr("Open Plugins Folder"),
                    Kind::Plain,
                    settings(Event::PluginFolder),
                )
                .into(),
                action(
                    theme,
                    tr("Console"),
                    Kind::Plain,
                    Some(show(Some(Extra::PluginConsole))),
                )
                .into(),
                action(
                    theme,
                    tr("Look Again"),
                    Kind::Plain,
                    settings(Event::PluginsRescan),
                )
                .into(),
            ]),
        ];
        if let Some(work) = &self.s.plugin_busy {
            let words = match work {
                PluginWork::Installing => tr("Installing the plugin..."),
                PluginWork::Removing(_) => tr("Removing the plugin..."),
            };
            parts.push(text(words).size(14).color(theme.muted).into());
        }
        if let Some(note) = &self.s.plugin_note {
            let (words, colour) = match note {
                Ok(id) => (
                    t(format!("Loaded {id}: turn it on below.")),
                    theme.secondary,
                ),
                Err(error) => (t(error.clone()), theme.danger_text),
            };
            parts.push(text(words).size(14).color(colour).into());
        }
        if plugins.is_empty() && !self.narrowed() {
            parts.push(form::note(
                theme,
                tr("No custom plugins yet. Open Plugins Folder shows where they go."),
            ));
        }
        for plugin in plugins {
            parts.push(self.custom_card(plugin));
        }
        parts
    }

    /// A custom plug-in's card: its name, version and author, its switch,
    /// what it does, asks and offers, why it isn't running, Reload and
    /// Remove.
    fn custom_card(self, plugin: backcord_core::plugins::Plugin) -> Element<'a, Message> {
        use backcord_core::plugins::Permission;
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let manifest = &plugin.manifest;
        let name = if manifest.name.is_empty() {
            plugin.id.clone()
        } else {
            manifest.name.clone()
        };
        let mut byline = Vec::new();
        if !manifest.version.is_empty() {
            byline.push(format!("v{}", manifest.version));
        }
        if !manifest.author.is_empty() {
            byline.push(t(format!("by {}", manifest.author)));
        }
        if plugin.running {
            byline.push(tr("running").to_owned());
        }
        // Started again while its folder goes, it would hold it.
        let going = matches!(
            &self.s.plugin_busy,
            Some(PluginWork::Removing(id)) if *id == plugin.id
        );
        let toggle = form::toggle(
            theme,
            plugin.enabled,
            (!going).then(|| {
                Message::Settings(Event::PluginEnable(plugin.id.clone(), !plugin.enabled))
            }),
        );
        let top = row![
            column![
                text(name).size(16).font(BOLD).color(theme.text),
                text(byline.join(" · ")).size(13).color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            toggle,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let mut card = column![top].spacing(8);
        if !manifest.description.is_empty() {
            card = card.push(
                text(manifest.description.clone())
                    .size(14)
                    .color(theme.secondary),
            );
        }
        for permission in &plugin.permissions {
            let colour = if *permission == Permission::FullAccess {
                theme.danger_text
            } else {
                theme.muted
            };
            card = card.push(
                text(format!("• {}", tr(permission.describe())))
                    .size(13)
                    .color(colour),
            );
            // The sites it may reach, to see before turning it on.
            if *permission == Permission::Network {
                let sites = if manifest.domains.is_empty() {
                    tr("none listed").to_owned()
                } else {
                    manifest.domains.join(", ")
                };
                card = card.push(text(format!("   {sites}")).size(13).color(theme.secondary));
            }
        }
        if !plugin.commands.is_empty() {
            let commands: Vec<String> = plugin
                .commands
                .iter()
                .map(|(command, about)| {
                    if about.is_empty() {
                        format!("/{command}")
                    } else {
                        format!("/{command} — {about}")
                    }
                })
                .collect();
            card = card.push(text(commands.join("\n")).size(13).color(theme.secondary));
        }
        if let Some(error) = &plugin.error {
            card = card.push(text(t(error.clone())).size(13).color(theme.danger_text));
        }
        // What an update added, which turning it on allows.
        if let Some(more) = &plugin.asks_more {
            let asked: Vec<&str> = more
                .permissions
                .iter()
                .map(|permission| tr(permission.describe()))
                .chain(more.sites.iter().map(String::as_str))
                .collect();
            card = card.push(
                text(tr(
                    "It asks for more than you allowed it, so it's off. Turning it on allows it:",
                ))
                .size(13)
                .color(theme.text),
            );
            card = card.push(text(asked.join(", ")).size(13).color(theme.text));
        }
        // Remove deletes its files, so it asks first, in the card.
        if self.s.plugin_leaving.as_deref() == Some(plugin.id.as_str()) {
            card = card
                .push(
                    text(tr(
                        "Remove this plugin? Its files and everything it saved are deleted.",
                    ))
                    .size(14)
                    .color(theme.text),
                )
                .push(form::buttons([
                    action(
                        theme,
                        tr("Remove"),
                        Kind::Danger,
                        self.s
                            .plugin_busy
                            .is_none()
                            .then(|| Message::Settings(Event::PluginRemove(plugin.id.clone()))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Cancel"),
                        Kind::Plain,
                        Some(Message::Settings(Event::PluginLeaving(None))),
                    )
                    .into(),
                ]));
            let ground = theme.sidebar;
            return container(card)
                .padding(16)
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(ground, 8))
                .into();
        }
        card = card.push(form::buttons([
            action(
                theme,
                tr("Reload"),
                Kind::Plain,
                (!going).then(|| Message::Settings(Event::PluginReload(plugin.id.clone()))),
            )
            .into(),
            action(
                theme,
                tr("Remove"),
                Kind::Danger,
                self.s
                    .plugin_busy
                    .is_none()
                    .then(|| Message::Settings(Event::PluginLeaving(Some(plugin.id.clone())))),
            )
            .into(),
        ]));
        let ground = theme.sidebar;
        container(card)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(ground, 8))
            .into()
    }

    /// A plugin's card, if the search finds it: its name, its info button,
    /// its gear when it has settings and its switch on top, and what it does
    /// under them while its info is open or the search found it there.
    pub(in crate::settings::pages) fn plugin(
        self,
        name: &'a str,
        description: &'a str,
        on: bool,
        flip: Pref,
        settings: Option<Extra>,
    ) -> Option<Card<'a>> {
        let group = PluginGroup::of(&flip).unwrap_or(PluginGroup::Tools);
        let home = super::super::plugin_homes::home(&flip);
        LISTED.with_borrow_mut(|listed| {
            if let Some(listed) = listed {
                listed.push(PluginSwitch {
                    name: name.to_owned(),
                    on,
                    flip: flip.clone(),
                    about: description.to_owned(),
                    home,
                    group: group.key(),
                });
            }
        });
        // A page has only its own cards, and counts none of the others.
        if HOMED.get().is_some_and(|section| home != Some(section)) {
            return None;
        }
        let star = super::super::tool_plugins::starred(&self.cx.layout.prefs, name);
        let query = &self.s.plugin_search;
        let searched = HOMED.get().is_none() && !query.trim().is_empty();
        let sought = searched.then(|| Sought::of(query));
        let named = sought
            .as_ref()
            .is_some_and(|sought| sought.names(name) || sought.keys(&flip));
        // Only the cards that show are laid out: every view makes them all.
        let shown = match HOMED.get() {
            Some(section) => home == Some(section),
            None => {
                self.s.plugin_filter.shows(on)
                    && (named
                        || sought
                            .as_ref()
                            .is_none_or(|sought| sought.tells(description)))
                    && (home.is_none() || star == Some(true) || self.narrowed())
            }
        };
        if !shown {
            // Still counted in Plugins' title.
            return Some(Card {
                home,
                group,
                on,
                starred: false,
                named: false,
                element: None,
            });
        }
        // In a section folded shut, only counted in its heading.
        if HOMED.get().is_none()
            && star != Some(true)
            && !self.narrowed()
            && self
                .cx
                .layout
                .prefs
                .folded_plugin_groups
                .iter()
                .any(|key| key == group.key())
        {
            return Some(Card {
                home,
                group,
                on,
                starred: false,
                named: false,
                element: Some(Space::new().into()),
            });
        }
        let theme = self.cx.look.theme;
        // Found by what it does, the card says it, or why it's there
        // wouldn't show.
        let open = self.s.plugin_info.as_deref() == Some(name) || (searched && !named);
        let mut top = row![
            text(name)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        top = top.push(
            self.cx
                .look
                .icon_button(
                    Icon::CircleInfoFilled,
                    backcord_iced_kit::i18n::tr("What it does"),
                    Message::Settings(Event::PluginInfo(name.to_owned())),
                )
                .size(32.0, 20),
        );
        if let Some(starred) = star {
            top = top.push(
                self.cx
                    .look
                    .icon_button(
                        if starred {
                            Icon::StarFilled
                        } else {
                            Icon::Star
                        },
                        backcord_iced_kit::i18n::tr("Star"),
                        super::super::tool_plugins::star_message(name),
                    )
                    .size(32.0, 20),
            );
        }
        if let Some(extra) = settings {
            top = top.push(
                self.cx
                    .look
                    .icon_button(
                        Icon::Settings,
                        backcord_iced_kit::i18n::tr("Settings"),
                        show(Some(extra)),
                    )
                    .size(32.0, 20),
            );
        }
        top = top.push(form::toggle(theme, on, Some(pref(flip))));
        let ground = theme.sidebar;
        let mut card = column![top].spacing(10);
        if open {
            card = card.push(
                text(description)
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
            );
        }
        let card: Element<'a, Message> = container(card)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(ground, 8))
            .into();
        // Lit a moment when Settings' search went to it.
        let card = match self.card_light(name) {
            Some(light) => iced::widget::stack![card, light].into(),
            None => card,
        };
        Some(Card {
            home,
            group,
            on,
            starred: star == Some(true),
            named,
            element: Some(card),
        })
    }

    /// The servers of `ids` that this account is in, each by its name with
    /// a button that does `act` to it; `none` when there are none.
    pub(super) fn server_list(
        self,
        ids: &[String],
        label: &'static str,
        act: fn(String) -> Pref,
        none: &'static str,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let rows: Vec<Element<'a, Message>> = ids
            .iter()
            .filter_map(|id| self.cx.state.servers.iter().find(|server| server.id == *id))
            .map(|server| {
                row![
                    text(server.name.clone())
                        .size(15)
                        .color(theme.text)
                        .width(Length::Fill),
                    action(
                        theme,
                        label,
                        Kind::Plain,
                        Some(pref(act(server.id.clone())))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            })
            .collect();
        if rows.is_empty() {
            vec![form::note(theme, none)]
        } else {
            rows
        }
    }
}
