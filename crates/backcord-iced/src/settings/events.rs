//! What Settings do: opening and closing them, going to a page or a card,
//! and each [`Event`] of theirs.

use super::*;
use std::time::Duration;

/// What `typing` wrote goes where it's for.
fn typed(typing: Typing, cx: &mut Cx<'_>) {
    match typing {
        Typing::VoiceStatus => {
            let wanted = crate::settings::auto_voice_status(&cx.layout.prefs);
            cx.dispatch(Action::AutoVoiceStatus(wanted));
        }
        Typing::Presence => pages::presence_plugins::apply(&cx.layout.prefs),
        Typing::MusicPresence => crate::settings::music_presence(&cx.layout.prefs),
        Typing::CustomActivity => crate::settings::custom_activity(&cx.layout.prefs),
        Typing::MermaidServer => crate::mermaid::hold(false),
    }
}

impl Settings {
    /// Custom Activity's preview, from what's written now.
    pub(super) fn show_activity(&mut self, cx: &mut Cx<'_>) {
        let data = cx
            .layout
            .prefs
            .custom_activity_data
            .clone()
            .unwrap_or_default();
        self.activity_preview = backcord_core::extras::preview(&data, self.activity_since)
            .map(|activity| crate::profile::look::activity_look(&activity));
        let pictures = self.preview_pictures();
        if !pictures.is_empty() {
            cx.dispatch(Action::LoadPictures(pictures));
        }
    }

    /// The pictures Custom Activity's preview shows.
    pub fn preview_pictures(&self) -> Vec<String> {
        self.activity_preview
            .iter()
            .flat_map(|look| [&look.large, &look.small])
            .flatten()
            .cloned()
            .collect()
    }

    /// The status Auto Voice Status learned in the voice channel, kept as
    /// the one chosen, unless it's the one already.
    pub fn learned_status(&mut self, learned: String, cx: &mut Cx<'_>) {
        if cx.layout.prefs.auto_voice_status_text.as_deref() == Some(learned.as_str()) {
            return;
        }
        self.auto_status.reset(&learned);
        self.show_auto_status(&learned, cx);
        self.pref(pages::Pref::AutoVoiceStatusText(learned), cx);
        typed(Typing::VoiceStatus, cx);
    }

    /// Auto Voice Status's status written anew: kept and shown, and handed
    /// the core once the typing rests.
    fn auto_status_written(&mut self, written: String, cx: &mut Cx<'_>) -> Task<Message> {
        self.show_auto_status(&written, cx);
        self.pref(pages::Pref::AutoVoiceStatusText(written), cx);
        self.rest(Typing::VoiceStatus)
    }

    /// Tells once the typing of `typing` rests, unless it goes on.
    fn rest(&mut self, typing: Typing) -> Task<Message> {
        let count = &mut self.typed[typing as usize];
        *count += 1;
        crate::after(
            match typing {
                Typing::VoiceStatus | Typing::CustomActivity | Typing::MermaidServer => {
                    Duration::from_millis(1500)
                }
                Typing::Presence | Typing::MusicPresence => Duration::from_secs(3),
            },
            Message::Settings(Event::Typed(typing, *count)),
        )
    }

    /// Lays out how Auto Voice Status's status shows, its custom emoji, by
    /// their `:name:`, as their pictures, which are asked for.
    fn show_auto_status(&mut self, written: &str, cx: &mut Cx<'_>) {
        if written.trim().is_empty() {
            self.auto_status_shown = None;
            return;
        }
        // Emoji in Discord's form, as the field gives them, by their names.
        let (written, tagged) = backcord_core::chat::named_emoji(written);
        let written = written.as_str();
        let mut used: Vec<backcord_core::chat::CustomEmoji> = tagged
            .into_iter()
            .map(|mut emoji| {
                emoji.picture = backcord_core::backcord_discord::ready::custom_emoji(
                    &emoji.id,
                    emoji.animated,
                    backcord_core::chat::EMOJI_PICTURE_SIZE,
                );
                emoji
            })
            .collect();
        if written.contains(':') {
            for emoji in cx
                .client
                .app
                .emoji_sets()
                .into_iter()
                .flat_map(|set| set.emoji)
            {
                if written.contains(emoji.text.as_str())
                    && !used.iter().any(|known| known.text == emoji.text)
                {
                    used.push(emoji);
                }
            }
        }
        let pictures: Vec<String> = used
            .iter()
            .map(|emoji| emoji.picture.clone())
            .filter(|picture| !picture.is_empty())
            .collect();
        if !pictures.is_empty() {
            cx.dispatch(Action::LoadPictures(pictures));
        }
        let link = crate::theme::rgb(cx.theme.link);
        let mut body =
            crate::markdown::parse_among(written, &[], &used, link, "auto-status", |_| true);
        crate::markdown::with_emoji(&mut body, &used);
        self.auto_status_shown = Some(std::sync::Arc::new(body));
    }

    /// Settings as they open: the menus and the call's popups close under
    /// them, the keys go nowhere, and what the desktop says of the platform
    /// choices is read. [`Settings::show`] then shows a section.
    pub fn open(cx: &mut Cx<'_>) -> Self {
        cx.request(Request::CloseMenus);
        cx.request(Request::ClosePopups);
        cx.request(Request::Focus(Focus::Nobody));
        let mut settings = Self {
            blocked_shown: pages::BLOCKED_STEP,
            extra: None,
            ..Self::default()
        };
        settings.read_platform_choices();
        settings
    }

    /// Shows a section: leaving Appearance cancels the theme being edited,
    /// leaving Voice stops what it ran; Voice & video also lists the
    /// devices again.
    pub fn show(&mut self, section: Section, cx: &mut Cx<'_>) -> Task<Message> {
        let before = self.section;
        self.section = Some(section);
        self.open = None;
        self.record = None;
        self.lit = None;
        self.marked = None;
        self.notice_test = None;
        if before != Some(section) {
            let desktop = crate::desktop::desktop();
            if desktop.reader_listens() {
                desktop.tell_reader(section.title(), true);
            }
        }
        if let Some(before) = before.filter(|before| *before != section) {
            leave_new(cx, before);
        }
        if before == Some(Section::Appearance) && section != Section::Appearance {
            self.leave_blend(cx);
            self.cancel_theme(cx);
        }
        if before == Some(Section::Voice) && section != Section::Voice {
            self.end_mic_test(cx);
            self.voice = voice::Voice::default();
        }
        if section == Section::Voice && before != Some(Section::Voice) {
            self.enter_voice(cx);
        }
        // What a page left open goes with it; what Discord says of the
        // account, its devices and its standing are read afresh.
        if before != Some(section) {
            self.signing_out = false;
            self.sound_maker = None;
            self.page_reset = None;
            self.backup.asked = None;
            self.storage.asking = None;
            self.usage = pages::usage::State::default();
            self.plugin_leaving = None;
            self.close_extra(cx);
            if section == Section::DiscordChanges {
                self.changes_looked = backcord_core::backcord_discord::changes::look();
            }
        }
        if before.is_some_and(|before| before != section && changes_account(before)) {
            cx.dispatch(Action::Security(SecurityInput::Edit(None)));
        }
        if before.is_some_and(|before| before != section && BILLING_PAGES.contains(&before)) {
            cx.dispatch(Action::Billing(BillingInput::Leave));
        }
        if before == Some(Section::Devices) && section != Section::Devices {
            cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
        }
        if before == Some(Section::FamilyCenter) && section != Section::FamilyCenter {
            pages::family_center::leave(self, cx);
        }
        let discord = discord_linked(cx.state()) || cx.state().preview;
        if discord && before != Some(section) {
            match section {
                Section::FamilyCenter => pages::family_center::enter(cx),
                Section::Account => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::PasswordSecurity => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Devices => {
                    cx.dispatch(Action::Security(SecurityInput::ListDevices));
                }
                Section::AccountStatus => {
                    cx.dispatch(Action::Security(SecurityInput::LoadStanding));
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Connections => {
                    cx.dispatch(Action::Linked(LinkedInput::LoadConnections));
                    cx.dispatch(Action::Linked(LinkedInput::LoadApps));
                }
                Section::DataPrivacy => {
                    cx.dispatch(Action::Data(DataInput::LoadPrivacy));
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Notifications => cx.dispatch(Action::Data(DataInput::LoadEmail)),
                Section::ServerBoost => {
                    cx.dispatch(Action::Inventory(InventoryInput::LoadBoosts));
                }
                Section::GiftInventory => {
                    cx.dispatch(Action::Inventory(InventoryInput::LoadGifts));
                }
                Section::Nitro | Section::Subscriptions => {
                    cx.dispatch(Action::Billing(BillingInput::Load));
                }
                Section::Billing => {
                    cx.dispatch(Action::Billing(BillingInput::Load));
                    cx.dispatch(Action::Billing(BillingInput::LoadPayments));
                }
                _ => {}
            }
        }
        let clips = if section == Section::Clips {
            self.clip_asking = None;
            self.list_clips(cx, None)
        } else {
            Task::none()
        };
        let copies = if section == Section::Advanced {
            let root = cx.client.root().to_owned();
            Task::batch([
                super::backup::list_task(root.clone()),
                super::backup::shared::open(root),
            ])
        } else {
            Task::none()
        };
        let usage = if section == Section::Performance && before != Some(section) {
            pages::usage::open(cx.client.root().to_owned())
        } else {
            Task::none()
        };
        let backy = if crate::backy::is_page(section) {
            self.backy.read(section)
        } else {
            Task::none()
        };
        let looked = if section == Section::Security {
            self.hardening.open(&cx.layout.prefs)
        } else {
            Task::none()
        };
        if ACCOUNT_PAGES.contains(&section) {
            self.account_folded = false;
        }
        if !ACCOUNT_PAGES.contains(&section) || before.is_none() {
            self.reveal_email = false;
            self.reveal_phone = false;
        }
        cx.touch();
        // Another page starts at its top.
        Task::batch([
            looked,
            clips,
            copies,
            usage,
            backy,
            iced::widget::operation::snap_to(
                iced::widget::Id::new(PAGE),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    /// The setting `label` of the page `section`, which the search found:
    /// the page shown and scrolled to it. One among Voice's advanced
    /// settings turns them on, and Themes unfolds its More options, or the
    /// page wouldn't have it.
    fn go_to(&mut self, section: Section, label: String, cx: &mut Cx<'_>) -> Task<Message> {
        let advanced = self.look_among(cx.state()).is_advanced(section, &label);
        if advanced && !cx.layout.prefs.voice_advanced() {
            cx.layout.prefs.voice_advanced = Some(true);
            cx.keep("voice_advanced", true);
        }
        // Plugins narrowed by a search may not have it.
        if section == Section::Extras {
            self.plugin_search.clear();
            self.plugin_filter = PluginFilter::All;
        }
        let shown = self.show(section, cx);
        if section == Section::Appearance {
            self.more =
                appearance::MORE_COLOURS | appearance::MORE_BACKGROUND | appearance::MORE_ISLAND;
        }
        let words = search::lands_on(section, label);
        shown.chain(search::reveal(PAGE, words, false))
    }

    /// The plug-in `card`, which the search found: the page it's at home
    /// on, or Plugins, with its section open, scrolled to it.
    fn go_to_card(&mut self, card: search::Card, cx: &mut Cx<'_>) -> Task<Message> {
        let home = card.home.filter(|home| listed(*home, cx.state()));
        if home.is_none() {
            self.plugin_filter = PluginFilter::All;
            // One whose own page isn't listed here shows only when it's
            // searched for.
            self.plugin_search = if card.home.is_some() {
                card.name.clone()
            } else {
                String::new()
            };
            let folded = &mut cx.layout.prefs.folded_plugin_groups;
            if let Some(at) = folded.iter().position(|key| key == card.group) {
                folded.remove(at);
                let folded = folded.clone();
                cx.keep("folded_plugin_groups", folded);
            }
        }
        let shown = self.show(home.unwrap_or(Section::Extras), cx);
        self.marked = Some(card.name.clone());
        shown.chain(search::reveal(PAGE, card.name, true))
    }

    /// Goes to what a search or Help found.
    fn go(&mut self, thing: search::Thing, cx: &mut Cx<'_>) -> Task<Message> {
        match thing {
            search::Thing::Page(section) => self.show(section, cx),
            search::Thing::Row(row) => self.go_to(row.section, row.label, cx),
            search::Thing::Card(card) => self.go_to_card(card, cx),
        }
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        if let Some(glimpse) = self.glimpse_of(&event) {
            self.glimpse = Some((glimpse, std::time::Instant::now()));
        }
        match event {
            Event::Open(section) => return self.show(section, cx),
            Event::FoldAccount => {
                if self.account_folded || !ACCOUNT_PAGES.contains(&self.section()) {
                    return self.show(Section::Account, cx);
                }
                self.account_folded = true;
            }
            Event::Fold(key) => {
                let folded = &mut cx.layout.prefs.folded_settings;
                if let Some(at) = folded.iter().position(|one| *one == key) {
                    folded.remove(at);
                } else {
                    folded.push(key);
                }
                let folded = folded.clone();
                cx.keep("folded_settings", folded);
            }
            // The root opens them on the section kept, open or not.
            Event::Reopen => {}
            Event::Close => cx.request(Request::Close(Screen::Settings)),
            Event::Search(query) => self.search_for(query, cx.state()),
            // The root lays the page out (`App::gather_search`).
            Event::Gather => {}
            Event::Find(section, label) => return self.go_to(section, label, cx),
            Event::FindCard(card) => return self.go_to_card(card, cx),
            Event::FindFirst => {
                let query = fold(&self.query);
                if query.is_empty() {
                    return Task::none();
                }
                let state = cx.state();
                // A page's own name opens it; else the best match.
                let named = GROUPS
                    .iter()
                    .flat_map(|(_, sections)| sections.iter().copied())
                    .find(|&section| listed(section, state) && section.named(&query))
                    .map(search::Thing::Page);
                let goal = named.or_else(|| self.found.best(|section| listed(section, state)));
                if let Some(goal) = goal {
                    return self.go(goal, cx);
                }
            }
            Event::Ask(query) => self.ask(query, cx.state()),
            Event::AskFirst => {
                if let Some(thing) = self.help.first() {
                    return self.go(thing, cx);
                }
            }
            Event::Landed(spot) => {
                let now = std::time::Instant::now();
                self.lit = Some((spot, now));
                return crate::after(LIT, Message::Settings(Event::Dim(now)));
            }
            Event::Dim(since) => {
                if self.lit.is_some_and(|(_, lit)| lit == since) {
                    self.lit = None;
                    self.marked = None;
                }
            }
            Event::FindPlugins => {
                self.plugin_search = self.query.trim().to_owned();
                self.plugin_filter = PluginFilter::All;
                return self.show(Section::Extras, cx);
            }
            Event::ToPlugin(name) => {
                // Searched for, it shows wherever it's at home and whatever
                // is folded.
                let name = backcord_iced_kit::i18n::tr(name).to_owned();
                self.plugin_search.clone_from(&name);
                self.plugin_filter = PluginFilter::All;
                let shown = self.show(Section::Extras, cx);
                self.marked = Some(name.clone());
                return shown.chain(search::reveal(PAGE, name, true));
            }
            Event::Trust(event) => return self.trust(event, cx),
            Event::DiscordChanges(event) => return self.discord_changes(event, cx),
            Event::Drop(drop) => {
                self.open = (self.open != Some(drop)).then_some(drop);
                // The entrance sounds open at their top.
                self.voice.entrance_scroll = 0.0;
                // What opened may show pictures, such as the entrance
                // sounds' soundboard.
                cx.touch();
            }
            Event::CopyVersion => {
                self.copied = true;
                return Task::batch([
                    iced::clipboard::write(cx.build.summary.clone()),
                    crate::after(
                        std::time::Duration::from_secs(2),
                        Message::Settings(Event::CopiedDone),
                    ),
                ]);
            }
            Event::CopiedDone => self.copied = false,
            Event::Extra(extra) => {
                // A word typed in one dialog confirms nothing in the next.
                self.mass_word.clear();
                {
                    use backcord_core::application::{Action, MassInput};
                    if extra == Some(pages::Extra::BulkActions) {
                        cx.dispatch(Action::MassActions(MassInput::Open));
                    } else if cx.state().mass_actions.is_some() {
                        cx.dispatch(Action::MassActions(MassInput::Close));
                    }
                }
                if extra == Some(pages::Extra::AutoVoiceStatus) {
                    let written = cx
                        .layout
                        .prefs
                        .auto_voice_status_text
                        .clone()
                        .unwrap_or_default();
                    let known: Vec<backcord_core::chat::CustomEmoji> = cx
                        .client
                        .app
                        .emoji_sets()
                        .into_iter()
                        .flat_map(|set| set.emoji)
                        .collect();
                    let written = backcord_core::chat::wire_emoji(&written, &known);
                    self.auto_status.reset(&written);
                    self.show_auto_status(&written, cx);
                }
                self.extra = extra;
                self.remembered = None;
                // Its sliders are for the camera that films, by its name.
                if extra
                    == Some(pages::Extra::SoundExtras(
                        super::sound_extras_page::SoundExtras::CameraImage,
                    ))
                {
                    cx.dispatch(Action::Voice(backcord_core::voice::Command::Devices));
                }
                if extra == Some(pages::Extra::CustomActivity) {
                    self.activity_since = backcord_core::clock::now_ms();
                    self.show_activity(cx);
                }
                cx.touch();
                if extra == Some(pages::Extra::Birthdays) {
                    // Another window may have changed them.
                    let read = backcord_core::application::ShelfInput::Read { again: true };
                    cx.dispatch(Action::Shelf(read));
                }
                if extra == Some(pages::Extra::RememberYou) {
                    // Off the window's thread: its file may be held by
                    // another program for a moment, and is waited for.
                    return Task::perform(
                        async {
                            tokio::task::spawn_blocking(
                                backcord_core::backcord_discord::people_plus::memory,
                            )
                            .await
                            .unwrap_or_default()
                        },
                        |kept| Message::Settings(Event::Remembered(std::sync::Arc::new(kept))),
                    );
                }
            }
            Event::Remembered(kept) => {
                // Closed meanwhile, it's read again the next time.
                if self.extra == Some(pages::Extra::RememberYou) {
                    self.remembered = Some(kept);
                    cx.touch();
                }
            }
            Event::AutoStatus(event) => {
                if let crate::field::Event::Edited(mut written, caret) = event {
                    if written
                        .get(..caret)
                        .is_some_and(|before| before.ends_with(':'))
                        && let Some((typed, caret)) = backcord_core::emoji::typed(
                            &written,
                            caret,
                            cx.client.app.usable_emoji(),
                        )
                    {
                        self.auto_status.replace(&typed, caret);
                        written = typed;
                    }
                    return self.auto_status_written(written, cx);
                }
            }
            Event::AutoStatusInsert(inserted) => {
                let draft = &self.auto_status;
                let written = draft.text();
                let at = draft.selected().unwrap_or_else(|| {
                    let caret = draft.caret().min(written.len());
                    caret..caret
                });
                let written = format!("{}{inserted}{}", &written[..at.start], &written[at.end..]);
                draft.replace(&written, at.start + inserted.len());
                let rest = self.auto_status_written(written, cx);
                let focus =
                    iced::widget::operation::focus(iced::widget::Id::new(pages::AUTO_STATUS_FIELD));
                return Task::batch([rest, focus]);
            }
            Event::AutoStatusFormat(style) => {
                let draft = &self.auto_status;
                let (written, selected) =
                    crate::format::apply(style, &draft.text(), draft.selected(), draft.caret());
                draft.replace_selecting(&written, selected);
                let rest = self.auto_status_written(written, cx);
                let focus =
                    iced::widget::operation::focus(iced::widget::Id::new(pages::AUTO_STATUS_FIELD));
                return Task::batch([rest, focus]);
            }
            Event::Family(event) => return pages::family_center::update(self, event, cx),
            Event::Linked(input) => {
                // An app deauthorized asks again before it's authorized.
                // Discord's list knows it by name, not by application.
                let gone = match cx.client.state().linked.asking.as_ref() {
                    Some(backcord_core::application::Unlink::App { name, .. })
                        if matches!(input, LinkedInput::Confirm) =>
                    {
                        Some(name.trim().to_owned())
                    }
                    _ => None,
                };
                if let Some(gone) = gone {
                    let grants = &mut cx.layout.prefs.activity_grants;
                    let before = grants.len();
                    grants.retain(|_, grant| grant.name.trim() != gone);
                    if grants.len() != before {
                        cx.keep("activity_grants", &cx.layout.prefs.activity_grants);
                    }
                }
                let opens = matches!(input, LinkedInput::Connect(_));
                cx.dispatch(Action::Linked(input));
                // A dialog, or the apps' icons, may show.
                cx.touch();
                if opens && cx.state().linked.adding.is_some() {
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        pages::linked::ADDING_FIELD,
                    ));
                }
            }
            Event::Inventory(input) => {
                let picking =
                    matches!(input, InventoryInput::Ask(Some(BoostQuestion::Pick { .. })));
                cx.dispatch(Action::Inventory(input));
                if picking {
                    self.boost_search.clear();
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        pages::BOOST_SEARCH,
                    ));
                }
            }
            Event::BoostSearch(query) => self.boost_search = query,
            Event::Billing(input) => cx.dispatch(Action::Billing(input)),
            Event::Backy(event) => return crate::backy::update(&mut self.backy, event, cx),
            Event::Hardening(event) => {
                return crate::hardening::update(&mut self.hardening, event, cx);
            }
            Event::PluginSearch(query) => self.plugin_search = query,
            Event::ShortcutSearch(query) => self.shortcut_search = query,
            Event::Storage(event) => return self.storage_event(event, cx),
            Event::Usage(event) => return self.usage_event(event, cx),
            Event::PluginFilter(filter) => self.plugin_filter = filter,
            Event::PluginLeaving(id) => self.plugin_leaving = id,
            Event::PickPlugin => {
                return Task::perform(
                    async move {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Load Plugin"))
                            .add_filter("plugin.toml, ZIP", &["toml", "zip"])
                            .pick_file()
                            .await?;
                        Some(file.path().to_owned())
                    },
                    |path| match path {
                        Some(path) => Message::Settings(Event::PluginChosen(path)),
                        None => Message::Nothing,
                    },
                );
            }
            Event::PluginChosen(path) => {
                self.plugin_note = None;
                self.plugin_busy = Some(PluginWork::Installing);
                return install_plugin(path);
            }
            Event::PluginPicked(done) => {
                self.plugin_busy = None;
                self.plugin_note = Some(done);
            }
            Event::PluginFolder => {
                if let Some(folder) = backcord_core::plugins::folder() {
                    if let Err(error) = std::fs::create_dir_all(&folder) {
                        tracing::warn!(%error, "could not make the plug-ins' folder");
                    }
                    crate::browser::open_folder(&folder);
                }
            }
            Event::PluginsRescan => backcord_core::plugins::rescan(),
            Event::PluginEnable(id, on) => backcord_core::plugins::set_enabled(&id, on),
            Event::PluginReload(id) => backcord_core::plugins::reload(&id),
            Event::PluginRemove(id) => {
                if self.plugin_busy.is_some() {
                    return Task::none();
                }
                self.plugin_note = None;
                self.plugin_leaving = None;
                self.plugin_busy = Some(PluginWork::Removing(id.clone()));
                // It waits for the plug-in to stop, then deletes its folder.
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backcord_core::plugins::remove(&id))
                            .await
                            .unwrap_or_else(|error| Err(error.to_string()))
                    },
                    |done| Message::Settings(Event::PluginRemoved(done)),
                );
            }
            Event::PluginRemoved(done) => {
                self.plugin_busy = None;
                self.plugin_note = done.err().map(Err);
            }
            Event::PluginConsoleClear => backcord_core::plugins::clear_console(),
            Event::ExportGifs => {
                let Some(favorites) = cx.state().favorite_gifs.clone() else {
                    cx.dispatch(Action::LoadFavoriteGifs);
                    cx.client.app.state.notice = Some(
                        backcord_iced_kit::i18n::tr(
                            "Your favourite GIFs are still loading: try again in a moment.",
                        )
                        .to_owned(),
                    );
                    return Task::none();
                };
                let json = backcord_core::application::favorite_gifs_file(&favorites);
                let links = favorites.iter().fold(String::new(), |mut links, favorite| {
                    use std::fmt::Write as _;
                    writeln!(links, "{}", favorite.src).ok();
                    links
                });
                return Task::perform(
                    async move {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Export Favorites"))
                            .set_file_name("favorite-gifs.json")
                            .add_filter("JSON", &["json"])
                            .add_filter("Text", &["txt"])
                            .save_file()
                            .await?;
                        let path = file.path().to_owned();
                        let text = if path
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
                        {
                            links
                        } else {
                            json
                        };
                        let written = tokio::task::spawn_blocking(move || {
                            crate::small_tools::write_whole(&path, text)
                        });
                        Some(
                            written
                                .await
                                .unwrap_or_else(|error| Err(error.into()))
                                .map_err(|error| error.to_string()),
                        )
                    },
                    |done| Message::Settings(Event::GifsExported(done)),
                );
            }
            Event::GifsExported(None) | Event::GifsImported(None) => {}
            Event::GifsExported(Some(done)) => {
                cx.client.app.state.notice = Some(match done {
                    Ok(()) => backcord_iced_kit::i18n::tr("Favourite GIFs saved.").to_owned(),
                    Err(why) => {
                        backcord_iced_kit::i18n::t(format!("Couldn't save the file: {why}"))
                    }
                });
                cx.touch();
            }
            Event::ImportGifs => {
                return Task::perform(
                    async {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Import Favorites"))
                            .add_filter("JSON, Text", &["json", "txt"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        let size = tokio::fs::metadata(&path)
                            .await
                            .map(|meta| meta.len())
                            .unwrap_or(0);
                        if size > 8 * 1024 * 1024 {
                            return Some(Err("The file is too large.".to_owned()));
                        }
                        Some(
                            tokio::fs::read_to_string(&path)
                                .await
                                .map(|text| {
                                    backcord_core::application::read_favorite_gifs_file(&text)
                                })
                                .map_err(|error| error.to_string()),
                        )
                    },
                    |done| Message::Settings(Event::GifsImported(done)),
                );
            }
            Event::GifsImported(Some(done)) => {
                cx.client.app.state.notice = Some(match done {
                    Ok(gifs) if gifs.is_empty() => {
                        backcord_iced_kit::i18n::tr("No GIFs found in that file.").to_owned()
                    }
                    Ok(gifs) => {
                        cx.dispatch(Action::ImportFavoriteGifs(gifs));
                        backcord_iced_kit::i18n::tr("Favourite GIFs added.").to_owned()
                    }
                    Err(why) => {
                        backcord_iced_kit::i18n::t(format!("Couldn't read the file: {why}"))
                    }
                });
                cx.touch();
            }
            Event::PluginInfo(name) => {
                self.plugin_info =
                    (self.plugin_info.as_deref() != Some(name.as_str())).then_some(name);
            }
            Event::RedeemTyped(typed) => {
                self.redeem = typed;
                self.redeem_invalid = false;
            }
            Event::Redeem => match pages::typed_code(&self.redeem) {
                Some(code) => {
                    self.redeem.clear();
                    cx.dispatch(Action::OpenGiftCode(code));
                }
                None => self.redeem_invalid = true,
            },
            Event::CopyGiftLink(code) => return iced::clipboard::write(pages::gift_link(&code)),
            // Settings close as the editor opens (`profile::editor::follow`).
            Event::EditProfile => cx.dispatch(Action::EditProfile),
            Event::AskPageReset(page) => self.page_reset = page,
            Event::ResetPage(page) => {
                self.page_reset = None;
                super::backup::copies::before_reset(cx.client.root());
                pages::page_reset::put_back(page, cx);
            }
            Event::Restart => cx.request(Request::Restart),
            Event::OpenFolder(folder) => {
                crate::browser::open_folder(&folder.path(cx.client.root()));
            }
            Event::Pref(pref) => {
                // Local Edits' file dialog, for a server's icon or banner.
                if let pages::Pref::LocalEdit(pages::localedit::Setting::PickFile(field)) = &pref {
                    return pages::localedit::pick_file(*field, &cx.layout.prefs);
                }
                let typing = match &pref {
                    pages::Pref::AutoVoiceStatusPlain(_) => Some(Typing::VoiceStatus),
                    pages::Pref::Presence(pages::presence_plugins::Setting::Text(..)) => {
                        Some(Typing::Presence)
                    }
                    pages::Pref::MusicPresenceText(..) => Some(Typing::MusicPresence),
                    pages::Pref::CustomActivityText(..) => Some(Typing::CustomActivity),
                    pages::Pref::ReplyExtras(pages::reply_extras_page::Setting::Text(
                        pages::reply_extras_page::MERMAID_SERVER,
                        _,
                    )) => {
                        crate::mermaid::hold(true);
                        Some(Typing::MermaidServer)
                    }
                    _ => None,
                };
                self.pref(pref, cx);
                if let Some(typing) = typing {
                    return self.rest(typing);
                }
                if self.extra == Some(pages::Extra::CustomActivity) {
                    self.show_activity(cx);
                    cx.touch();
                }
            }
            // Of a text that changed again, only the last counts.
            Event::Typed(typing, count) => {
                let now = self.typed[typing as usize];
                if now == count || now == 0 {
                    typed(typing, cx);
                    if matches!(typing, Typing::CustomActivity)
                        && self.extra == Some(pages::Extra::CustomActivity)
                    {
                        self.show_activity(cx);
                        cx.touch();
                    }
                }
            }
            Event::PickSound(index) => {
                let voice = &cx.layout.voice;
                let into = voice.sound_preset.and_then(|at| {
                    let preset = voice.sound_presets.get(at)?;
                    Some((at, preset.name.clone()))
                });
                let root = cx.client.root().to_owned();
                return Task::perform(
                    async move {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a sound"))
                            .add_filter("MP3, Ogg, WAV", &["mp3", "ogg", "wav"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        Some(
                            tokio::task::spawn_blocking(move || pages::copy_sound(&root, &path))
                                .await
                                .unwrap_or_else(|error| Err(error.to_string())),
                        )
                    },
                    move |picked| Message::Settings(Event::SoundPicked(index, into, picked)),
                );
            }
            Event::PickStreamPreview => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a Picture"))
                            .add_filter(
                                "PNG, JPEG, GIF, WebP",
                                &["png", "jpg", "jpeg", "gif", "webp"],
                            )
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::StreamPreviewPicked(path)),
                );
            }
            Event::PickAppIcon => {
                return Task::perform(
                    async {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a Picture"))
                            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        Some(
                            tokio::task::spawn_blocking(move || {
                                crate::custom_icon::read(&path).map(|_| path)
                            })
                            .await
                            .unwrap_or_else(|error| Err(error.to_string())),
                        )
                    },
                    |picked| Message::Settings(Event::AppIconPicked(picked)),
                );
            }
            Event::AppIconPicked(None) => {}
            Event::AppIconPicked(Some(Ok(path))) => self.pref(
                pages::Pref::CustomIcon(Some(path.to_string_lossy().into_owned())),
                cx,
            ),
            Event::AppIconPicked(Some(Err(why))) => {
                cx.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
            }
            Event::StreamPreviewPicked(None) => {}
            Event::StreamPreviewPicked(Some(path)) => {
                self.pref(
                    pages::Pref::StreamPreview(Some(path.to_string_lossy().into_owned())),
                    cx,
                );
            }
            Event::PickSoundPad => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Add Sounds"))
                            .add_filter("MP3, Ogg, WAV", &["mp3", "ogg", "wav"])
                            .pick_files()
                            .await
                            .map(|files| files.iter().map(|file| file.path().to_owned()).collect())
                            .unwrap_or_default()
                    },
                    |paths| Message::Settings(Event::SoundPadPicked(paths)),
                );
            }
            Event::SoundPadPicked(paths) => {
                if !paths.is_empty() {
                    self.pref(pages::Pref::SoundPadAdd(paths), cx);
                }
            }
            Event::SoundPadPlay(index) => {
                let prefs = &cx.layout.prefs;
                if let Some(path) = prefs
                    .soundpad_sounds
                    .as_ref()
                    .and_then(|sounds| sounds.get(index))
                    .filter(|_| prefs.soundpad.unwrap_or(false))
                {
                    let speaker = cx.state().voice.soundboard_plays_on();
                    let why = backcord_core::sounds::soundpad(path.into(), 1.0, 0.5, speaker);
                    // Muted, it says why nothing played.
                    if let Some(why) = why {
                        cx.dispatch(backcord_core::application::Action::Notice(why.to_owned()));
                    }
                }
            }
            Event::VideoDownloaded(done) => {
                cx.dispatch(backcord_core::application::Action::Notice(match done {
                    Ok(name) => format!("Saved {name} in Downloads"),
                    Err(why) => format!("Couldn't download the video: {why}"),
                }));
            }
            Event::CopyText(text, notice) => {
                cx.dispatch(backcord_core::application::Action::Notice(
                    notice.to_owned(),
                ));
                return iced::clipboard::write(text);
            }
            Event::CopySecret(text, notice) => {
                cx.dispatch(backcord_core::application::Action::Notice(
                    notice.to_owned(),
                ));
                return crate::copy_secret(text);
            }
            Event::PickVirtualCamera => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Picture or GIF"),
                                &["png", "jpg", "jpeg", "gif", "webp"],
                            )
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| path,
                )
                .and_then(|path| {
                    Task::done(Message::Settings(Event::VirtualCameraPicked(Some(path))))
                });
            }
            Event::VirtualCameraPicked(path) => {
                let file = path.map(|path| path.display().to_string());
                cx.layout.prefs.virtual_camera_file.clone_from(&file);
                cx.keep("virtual_camera_file", file);
                pages::apply_virtual_camera(cx);
            }
            Event::OpenRoom(room) => {
                cx.dispatch(backcord_core::application::Action::Open(room));
                return Task::done(Message::Settings(Event::Close));
            }
            Event::FakeTypingTick => {
                if cx.layout.prefs.fake_typing.unwrap_or(false) {
                    cx.dispatch(backcord_core::application::Action::FakeTyping);
                }
            }
            Event::ExportFriends => {
                let name = format!(
                    "discord-friends-{}.csv",
                    chrono::Local::now().format("%Y-%m-%d")
                );
                let folder = backcord_core::chat_export::downloads();
                return Task::perform(
                    async move {
                        let mut asked = crate::file_dialog::new().set_file_name(name);
                        if let Some(folder) = folder {
                            asked = asked.set_directory(folder);
                        }
                        asked.save_file().await.map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::FriendsSaved(path)),
                );
            }
            Event::FriendsSaved(None) | Event::FriendsPicked(None) => {}
            Event::FriendsSaved(Some(path)) => {
                // A cell a spreadsheet would read as a formula (a name
                // such as "=HYPERLINK(...)") starts with ' so it stays text.
                let quote = |text: &str| {
                    let text = text.replace('"', "\"\"");
                    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                        format!("\"'{text}\"")
                    } else {
                        format!("\"{text}\"")
                    }
                };
                let mut csv = String::from("id,name,nickname\n");
                for friend in &cx.state().friends {
                    use std::fmt::Write as _;
                    writeln!(
                        csv,
                        "{},{},{}",
                        friend.id,
                        quote(&friend.name),
                        quote(friend.nickname.as_deref().unwrap_or_default())
                    )
                    .ok();
                }
                let count = cx.state().friends.len();
                let written = async move {
                    let shown = path.display().to_string();
                    let written = tokio::task::spawn_blocking(move || {
                        crate::small_tools::write_whole(&path, csv)
                    });
                    match written.await.unwrap_or_else(|error| Err(error.into())) {
                        Ok(()) => format!("Saved {count} friends to {shown}"),
                        Err(error) => format!("Couldn't save the file: {error}"),
                    }
                };
                return Task::perform(written, |note| {
                    Message::Settings(Event::FriendsWritten(note))
                });
            }
            Event::FriendsWritten(note) => self.mass_note = Some(note),
            Event::PickPackage => {
                return Task::perform(
                    async {
                        let path = crate::file_dialog::new()
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Discord data package"),
                                &["zip"],
                            )
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())?;
                        // A package has thousands of channels, each
                        // unpacked: read on a thread of its own, so the
                        // window doesn't stop while it goes.
                        let (sent, read) = iced::futures::channel::oneshot::channel();
                        backcord_core::backcord_discord::threads::on_its_own(
                            "backcord-package",
                            move || {
                                sent.send(
                                    backcord_core::data_package::dm_channels(&path)
                                        .map_err(|error| error.to_string()),
                                )
                                .ok();
                            },
                        );
                        read.await.ok()
                    },
                    |read| Message::Settings(Event::PackageRead(read)),
                );
            }
            Event::PackageRead(None) => {}
            Event::PackageRead(Some(read)) => match read {
                Ok(channels) => {
                    cx.dispatch(backcord_core::application::Action::MassActions(
                        backcord_core::application::MassInput::Package(channels),
                    ));
                }
                Err(error) => {
                    self.mass_note = Some(format!("Couldn't read the package: {error}"));
                }
            },
            Event::ImportFriends => {
                return Task::perform(
                    async {
                        let path = crate::file_dialog::new()
                            .add_filter(backcord_iced_kit::i18n::tr("CSV or text"), &["csv", "txt"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())?;
                        tokio::task::spawn_blocking(move || {
                            // Without its zeros, the digits of a UTF-16
                            // file, as Excel writes, read as any other's.
                            let mut bytes = std::fs::read(path).unwrap_or_default();
                            bytes.retain(|byte| *byte != 0);
                            backcord_core::application::user_ids_in(&String::from_utf8_lossy(
                                &bytes,
                            ))
                        })
                        .await
                        .ok()
                    },
                    |users| Message::Settings(Event::FriendsPicked(users)),
                );
            }
            Event::FriendsPicked(Some(users)) => {
                self.mass_note = Some(format!("{} user ids found in the file.", users.len()));
                if cx.layout.prefs.bulk_actions.unwrap_or(false) {
                    cx.dispatch(backcord_core::application::Action::MassActions(
                        backcord_core::application::MassInput::AddFriends(users),
                    ));
                }
            }
            Event::Mass(input) => {
                use backcord_core::application::MassInput;
                // Only Close, Stop and the list's refresh go while it's off.
                let on = cx.layout.prefs.bulk_actions.unwrap_or(false);
                if on || matches!(input, MassInput::Open | MassInput::Close | MassInput::Stop) {
                    cx.dispatch(backcord_core::application::Action::MassActions(input));
                }
            }
            Event::WipeWord(word) => self.wipe_word = word,
            Event::CopyConnection(words) => return iced::clipboard::write(words),
            Event::MassWord(word) => self.mass_word = word,
            Event::WipeDms(input) => {
                use backcord_core::application::{Action, WipeInput};
                let start = input == WipeInput::Start;
                if start
                    && !(cx.layout.prefs.bulk_actions.unwrap_or(false)
                        && pages::wipe_confirmed(&self.wipe_word))
                {
                    return Task::none();
                }
                self.wipe_word.clear();
                cx.dispatch(Action::WipeDms(input));
            }
            Event::ServersWord(word) => self.servers_word = word,
            Event::ServersFind(name) => self.servers_find = name,
            Event::WipeServers(input) => {
                use backcord_core::application::{Action, ServerWipeInput};
                // Only Stop goes while Bulk Actions is off.
                if input != ServerWipeInput::Stop && !cx.layout.prefs.bulk_actions.unwrap_or(false)
                {
                    return Task::none();
                }
                if input == ServerWipeInput::Start && !pages::wipe_confirmed(&self.servers_word) {
                    return Task::none();
                }
                // Typed for what was counted, not for what comes next.
                self.servers_word.clear();
                cx.dispatch(Action::WipeServers(input));
            }
            Event::SoundPadStop => backcord_core::backcord_discord::soundpad::stop(),
            Event::SoundPicked(_, _, None) => {}
            Event::SoundPicked(index, into, Some(picked)) => {
                self.sound_picked(index, into, picked, cx);
            }
            Event::SoundMade(index, into, made) => self.sound_made(index, into, made, cx),
            Event::SoundMaker(event) => return self.maker_event(event, cx),
            Event::SoundPack(event) => return self.sound_pack_event(event, cx),
            Event::Account(event) => self.account_event(event, cx),
            Event::Security(event) => return self.security_event(event, cx),
            Event::Game(event) => self.game_event(event, cx),
            Event::Clips(event) => return self.clips_event(event, cx),
            Event::Overlay(event) => return self.overlay_event(event, cx),
            Event::Privacy(event) => self.privacy_event(event, cx),
            Event::Data(event) => self.data_event(event, cx),
            Event::Voice(event) => {
                let asks = matches!(event, voice::Event::AttenuationApps);
                self.voice_event(event, cx);
                if asks && self.voice.attenuated.is_some() {
                    return Task::perform(
                        async {
                            tokio::task::spawn_blocking(backcord_core::stream_audio::playing_apps)
                                .await
                                .unwrap_or_default()
                        },
                        |apps| {
                            Message::Settings(Event::Voice(voice::Event::AttenuationAppsFound(
                                apps,
                            )))
                        },
                    );
                }
            }
            Event::Theme(event) => return self.theme_event(event, cx),
            Event::Backup(event) => return self.backup_event(event, cx),
            Event::PicturePlace(event) => return self.picture_place.update(event),
            Event::Record(target, on) => self.record(target, on),
            Event::Heard(heard) => self.heard(heard, cx),
            Event::Keybind(event) => self.keybind_event(event, cx),
        }
        Task::none()
    }

    /// A feature's dialog closes as its X closes it, so the core lets go of
    /// what it held: Bulk Actions' lists, and its search still going.
    fn close_extra(&mut self, cx: &mut Cx<'_>) {
        if self.extra.is_some() {
            drop(self.update(Event::Extra(None), cx));
        }
    }

    /// Escape closes an open dropdown, a dialog over the page (one Discord
    /// is answering stays), stops recording a key, then closes Settings.
    pub fn escape(&mut self, cx: &mut Cx<'_>) {
        if self.blend.is_some() {
            self.leave_blend(cx);
            return;
        }
        if self.open.take().is_some() {
            return;
        }
        if std::mem::take(&mut self.signing_out) {
            return;
        }
        if self.extra.is_some() {
            self.close_extra(cx);
            return;
        }
        let security = &cx.state().security;
        if let Some(editor) = &security.editor {
            if !editor.busy {
                cx.dispatch(Action::Security(SecurityInput::Edit(None)));
            }
            return;
        }
        if security.devices.asking.is_some() {
            if !security.devices.busy {
                cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
            }
            return;
        }
        let linked = &cx.state().linked;
        if linked.asking.is_some() {
            if !linked.busy {
                cx.dispatch(Action::Linked(LinkedInput::Ask(None)));
            }
            return;
        }
        if linked.adding.is_some() {
            cx.dispatch(Action::Linked(LinkedInput::Add(None)));
            return;
        }
        let family = &cx.state().family;
        if family.asking.is_some() {
            if !family.busy {
                cx.dispatch(Action::Family(FamilyInput::Ask(None)));
            }
            return;
        }
        let inventory = &cx.state().inventory;
        if inventory.asking.is_some() {
            if !inventory.busy {
                cx.dispatch(Action::Inventory(InventoryInput::Ask(None)));
            }
            return;
        }
        let billing = &cx.state().billing;
        if BILLING_PAGES.contains(&self.section())
            && (billing.order.is_some() || billing.asking.is_some())
        {
            // The core keeps it open while an answer is waited for.
            cx.dispatch(Action::Billing(BillingInput::Close));
            return;
        }
        if self.section() == Section::Stalking && self.backy.stalking.asking {
            self.backy.stalking.asking = false;
            return;
        }
        if self.record.take().is_some() {
            return;
        }
        cx.request(Request::Close(Screen::Settings));
    }

    /// A preference others show changed: Voice's gate meter follows the
    /// input mode.
    pub fn changed(&mut self, pref: ctx::Pref, cx: &Cx<'_>) {
        if pref == ctx::Pref::Keybinds {
            self.meter_gate(cx);
        }
    }

    /// The theme the window shows while the editor is open: the theme as
    /// edited, kept nowhere.
    pub fn preview(&self) -> Option<&Theme> {
        self.preview.as_ref()
    }

    /// Reads what the desktop says of starting at sign-in, for Advanced.
    pub(super) fn read_platform_choices(&mut self) {
        let desktop = crate::desktop::desktop();
        self.platform = Platform {
            autostart: desktop.autostart(),
        };
    }
}

impl Closes for Settings {
    const LEAVES: bool = true;

    /// What its pages ran stops with it: the theme being edited shows no
    /// more, the mic test ends, the camera being tried, the gate's meter
    /// and the key's recording go with its state, and linking Discord from
    /// its page stops.
    fn close(&mut self, cx: &mut Cx<'_>, why: Why) {
        self.signing_out = false;
        // Bulk Actions' search stops with its dialog, which still shows
        // while Settings are drawn going.
        if cx.state().mass_actions.is_some() {
            cx.dispatch(Action::MassActions(
                backcord_core::application::MassInput::Close,
            ));
        }
        // The mic test's call hears again, muted as it was.
        self.end_mic_test(cx);
        self.voice.trial = None;
        self.sound_maker = None;
        if let Some(section) = self.section {
            leave_new(cx, section);
        }
        self.leave_blend(cx);
        if self.preview.is_some() {
            cx.request(Request::Changed(ctx::Pref::Theme));
        }
        if cx.state().discord_link.is_some() {
            cx.dispatch(Action::CancelDiscordLink);
        }
        if cx.state().discord_qr.is_some() {
            cx.dispatch(Action::StopDiscordQr);
        }
        // What was typed in an account's dialog goes with it.
        cx.dispatch(Action::Security(SecurityInput::Edit(None)));
        cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
        cx.dispatch(Action::Linked(LinkedInput::Ask(None)));
        cx.dispatch(Action::Linked(LinkedInput::Add(None)));
        cx.dispatch(Action::Inventory(InventoryInput::Ask(None)));
        // What was read of payments isn't kept.
        cx.dispatch(Action::Billing(BillingInput::Forget));
        pages::family_center::leave(self, cx);
        // The pictures only its pages showed go with it.
        cx.touch();
        if why != Why::Window {
            cx.request(Request::Focus(Focus::Default));
        }
    }
}

/// Settings left `section`: what was new on it has been seen, kept in
/// `layout.json` so its tags don't come back.
fn leave_new(cx: &mut Cx<'_>, section: Section) {
    let Some(page) = section.page() else {
        return;
    };
    if new_tags::leave(&mut cx.layout.seen_new, page) {
        cx.keep("seen_new", &cx.layout.seen_new);
    }
}
