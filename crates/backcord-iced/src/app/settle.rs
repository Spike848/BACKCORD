//! The root's side of the screen contract (`docs/client/structure.md`): the
//! screens' slots opened, updated and closed through a [`Cx`], and the one
//! pass after each message that does what their updates asked
//! ([`App::settle`]).

use backcord_core::application::BillingInput;
use iced::Task;

use super::{App, Message};
use crate::{
    ctx::{Ctx, Focus, Pref, Request, Screen, cx},
    settings::{Event, Section, Settings},
    slot::Why,
};

/// The most passes `settle` makes.
const PASSES: usize = 4;

impl App {
    /// The view's context: the look, the pictures, the core's state and
    /// the root's.
    pub fn ctx(&self) -> Ctx<'_> {
        Ctx {
            look: self.look(),
            pictures: &self.win.pictures,
            app: &self.client.app,
            state: self.client.state(),
            plays: crate::pictures::plays(self),
            flames: self
                .layout
                .prefs
                .flaming_buttons
                .unwrap_or(false)
                .then(|| crate::pictures::flames_move(self)),
            layout: &self.layout,
            themes: &self.themes,
            account: &self.account,
            build: &self.build,
            video: &self.video,
            scale: self.device_scale(),
            keybinds: &self.keybinds,
            own_title_bar: self.shell.own_title_bar,
            stream_proof: self.stream_proof_on(),
            stream_hidden: self.stream_hidden(),
            gpu_notice: self.shell.gpu_notice,
            settings_notice: self.shell.settings_notice,
            crash_report: self.shell.crash_report.as_deref(),
            went_back: self.shell.went_back.as_deref(),
            sysplus: &self.sysplus,
            tray: self
                .shell
                .tray
                .as_ref()
                .is_some_and(|tray| tray.available()),
            sign_in: &self.sign_in,
            lanes: crate::timeline::lanes(self),
            link_spot: &self.link_spot,
            profiles: &self.profiles,
            backdrop: &self.backdrop,
            minute: self.minute,
            pointed: &self.pointed,
            pressed: &self.pressed,
            menu: self.win.menu.as_ref(),
            picker: self.win.picker.get(),
            above: self.shell.frame.height - self.window.height,
            composer: &self.composer,
            playback: &self.playback,
            modifiers: self.modifiers,
            in_server: self.in_server,
            post_author: self.post_author.as_deref(),
            header: &self.header,
            drafts: &self.drafts,
            forum_post: &self.forum_post,
            uploads: &self.uploads,
            searching: &self.searching,
            call: &self.call,
            header_spot: &self.header_spot,
            friends: &self.friends,
            active_now: &self.active_now,
            account_pointed: self.account_pointed,
            browse_filter: &self.sidebar.browse_filter,
            aside_width: crate::thread::aside_width(self),
            open: crate::ctx::Open {
                members: crate::header::members_shown(self),
                aside: crate::thread::aside_shown(self),
                out: self.panels.out(),
                apart: false,
            },
        }
    }

    /// Opens Settings on a section, or shows the section in Settings
    /// already open.
    pub fn open_settings(&mut self, section: Section) -> Task<Message> {
        backcord_core::backcord_discord::devtools::event(
            backcord_core::backcord_discord::devtools::Kind::Impression,
            "settings_opened",
            "Settings",
            &[("section", format!("{section:?}"))],
        );
        let mut cx = cx!(self);
        let settings = self.win.settings.open(|| Settings::open(&mut cx));
        let task = settings.show(section, &mut cx);
        let gathers = settings.gathers(cx.state());
        self.win.settings_section = section;
        Task::batch([task, gathers, self.settle()])
    }

    pub fn close_settings(&mut self) -> Task<Message> {
        self.close_settings_for(Why::User)
    }

    pub fn close_settings_for(&mut self, why: Why) -> Task<Message> {
        let mut cx = cx!(self);
        if !self.win.settings.close(&mut cx, why) {
            return Task::none();
        }
        self.settle()
    }

    /// A settings event from outside Settings, as the command palette's:
    /// the open Settings take it, else a scratch one, so a preference or
    /// the theme changes with Settings closed.
    pub fn settings_apply(&mut self, event: Event) -> Task<Message> {
        if self.win.settings.is_open() {
            return self.settings_event(event);
        }
        let mut scratch = Settings::default();
        let mut cx = cx!(self);
        let task = scratch.update(event, &mut cx);
        Task::batch([task, self.settle()])
    }

    pub fn settings_event(&mut self, event: Event) -> Task<Message> {
        // Open opens them where they're closed, as the update's notice and
        // a profile's Game Activity do.
        if let Event::Open(section) = event {
            return self.open_settings(section);
        }
        if let Event::Reopen = event {
            return self.open_settings(self.win.settings_section);
        }
        if let Event::Gather = event {
            return self.gather_search(crate::settings::SEARCH_TOGETHER);
        }
        if let Event::Pref(pref) = &event {
            // The preference's name, not what it was set to.
            let key = format!("{pref:?}");
            let key = key
                .split(['(', ' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            backcord_core::backcord_discord::devtools::event(
                backcord_core::backcord_discord::devtools::Kind::Event,
                "settings_changed",
                "Settings",
                &[("key", key)],
            );
        }
        // Nothing about payments changes, nor an address shows, while the
        // window is locked or others may be watching it.
        let event = match event {
            Event::Billing(input)
                if (self.stream_proof_on() || self.lock.locked)
                    && (input.changes() || matches!(input, BillingInput::Address(Some(_)))) =>
            {
                Event::Billing(BillingInput::Held)
            }
            event => event,
        };
        let mut cx = cx!(self);
        let Some(settings) = self.win.settings.get_mut() else {
            // Settings closed while one of Backy's tools worked: what it
            // brought isn't lost with its page.
            if let Event::Backy(event) = event {
                return crate::backy::closed(event, &mut cx);
            }
            // Nor a plug-in's file chosen, nor how its files went.
            match event {
                Event::PluginChosen(path) => return crate::settings::install_plugin(path),
                Event::PluginPicked(Ok(id)) => {
                    cx.client.app.state.notice = Some(backcord_iced_kit::i18n::t(format!(
                        "Installed {id}: turn it on in Custom Plugins."
                    )));
                }
                Event::PluginPicked(Err(why)) | Event::PluginRemoved(Err(why)) => {
                    cx.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
                }
                // Nor any other file chosen, nor a video's download, which
                // starts from a message.
                event if event.outlives() => {
                    let mut scratch = Settings::default();
                    let task = scratch.update(event, &mut cx);
                    if let Some(note) = scratch.note() {
                        cx.dispatch(backcord_core::application::Action::Notice(note));
                    }
                    return Task::batch([task, self.settle()]);
                }
                _ => {}
            }
            return Task::none();
        };
        let task = settings.update(event, &mut cx);
        // The rest of what the search looks among, if any of it is to come,
        // and the pages this gave or took a setting.
        settings.look_again(cx.state(), cx.layout, cx.themes);
        let gathers = settings.gathers(cx.state());
        self.win.settings_section = settings.section();
        crate::chatwin::tell_guards();
        Task::batch([task, gathers, self.settle()])
    }

    /// Lays out the next pages Settings' search looks among, as many as go in
    /// `budget` and one at least, and has those after them come a moment
    /// later: only here is there a [`Ctx`] to lay them out with.
    pub(crate) fn gather_search(&mut self, budget: std::time::Duration) -> Task<Message> {
        let began = std::time::Instant::now();
        loop {
            let Some(settings) = self.win.settings.get() else {
                return Task::none();
            };
            let brought = settings.next_gathered(self.ctx());
            let more = brought.is_some();
            let state = self.client.state();
            let Some(settings) = self.win.settings.get_mut() else {
                return Task::none();
            };
            settings.gather(brought, state);
            if !more || began.elapsed() >= budget {
                settings.gathered(state);
                return settings.gathers(state);
            }
        }
    }

    pub fn settings_escape(&mut self) -> Task<Message> {
        let mut cx = cx!(self);
        if let Some(settings) = self.win.settings.get_mut() {
            settings.escape(&mut cx);
        }
        self.settle()
    }

    /// Whether a keybind is being recorded, so the keys go to it.
    pub fn recording_keybind(&self) -> bool {
        self.win.settings.get().is_some_and(Settings::recording)
    }

    /// The camera Voice's settings try, for the window's video sources.
    pub fn camera_test(&self) -> Option<&backcord_core::picture::Feed> {
        self.win.settings.get()?.camera_test().0
    }

    /// After each message: what the screens asked is done (a screen
    /// closed, menus and popups closed, a preference that others show
    /// heard, the title bar, a look at the releases), the window shows the
    /// theme chosen or previewed, the keys go where they were sent, the
    /// window syncs if anything changed, the videos are placed again if
    /// the camera being tried changed, and keybinds rest while one is
    /// recorded. It touches nothing while nothing was asked.
    pub fn settle(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        // Remember Reading Position: the place read, and the way back to it.
        crate::compose_extras::place_sync(self);
        // Read Later: how far its chat on screen was read.
        crate::inbox_to_do::place_sync(self);
        // Someone's volume moved as their menu went is kept.
        crate::call::popups::person::keep_left_volume(self);
        crate::call::popups::follow_more(self);
        // A sync may close a screen the core closed, whose close asks
        // more; a few passes are enough for any chain the screens make.
        for _ in 0..PASSES {
            self.follow_cover();
            if self.requests.is_empty() && !self.dirty {
                break;
            }
            tasks.push(self.settle_pass());
        }
        crate::theme_kits::follow(self);
        // Page Preview: the page beside the chat goes with its room.
        crate::web_extras::settle(self);
        crate::reply_chain::settle(self);
        // The member list came back with the room beside the chat, by the
        // window's size, a zoom, the sidebar's edge or Reading mode, which
        // sync nothing.
        if self.roster.members.is_none()
            && crate::panel_windows::members_listed(self)
            && matches!(self.client.state().members, Some(Ok(_)))
        {
            self.show_roster(false);
            tasks.push(self.ask());
        }
        let videos = self
            .win
            .settings
            .get()
            .map(|settings| settings.camera_test())
            .map(|(feed, tries)| (feed.is_some(), tries))
            .unwrap_or_default();
        if videos != self.videos_for {
            self.videos_for = videos;
            crate::call::stage::place_videos(self);
        }
        // Keybinds rest while one is recorded, so pressing a toggle's keys
        // to record them doesn't toggle it.
        // Auto Translate: the channel's new messages.
        tasks.push(crate::translate::auto(self));
        // Moyai, Sound Triggers and Animalese: the chat's new messages.
        crate::fun::heard(self);
        // Confetti: the same messages, for its words.
        crate::confetti::heard(self);
        // BUZZ!: the same messages, for a buzz.
        tasks.push(crate::compose_extras::buzz_heard(self));
        // Staff Scanner: who joins the voice channel this account is in.
        crate::mod_tools::scan(self);
        // Record My Mic turned off while it records: it stops there.
        tasks.push(crate::palette::record_mic_off(self));
        let recording = self.recording_keybind();
        if recording != self.keybinds.paused {
            self.keybinds.paused = recording;
            crate::desktop::desktop().pause_keybinds(recording);
        }
        // A control pressed with a key may have opened something over it.
        if backcord_iced_kit::widgets::press::take_pressed() {
            self.note_pressed();
            tasks.push(super::focus::settled(true));
        }
        // App Lock's settings changed: the chat windows lock by them too.
        crate::chatwin::tell_lock_set(self);
        // And the other accounts' windows.
        crate::account_lock::tell_set(self);
        tasks.push(crate::account_lock::left_preview(self));
        // Hidden from a stream here, they hide too.
        crate::chatwin::tell_proof(self);
        crate::account_lock::tell_proof(self);
        // And with a screen shared here, the windows above and beside.
        crate::chatwin::tell_asks(self);
        crate::account_lock::tell_asks(self);
        // How the account was left muted, for a call begun in one of them.
        crate::chatwin::tell_hushed(self);
        // And the games running, for the per-game settings of such a call.
        crate::chatwin::tell_running();
        // Side by Side: the conversation beside folds away or comes back.
        tasks.push(crate::split::settle(self));
        // An update that waited for the call to end finishes now.
        if self.update_waits && !crate::updates::in_call(self.client.state()) {
            self.update_waits = false;
            tasks.push(crate::updates::updates_heard(self));
        }
        Task::batch(tasks)
    }

    /// One pass of [`App::settle`]: the requests, the preferences heard,
    /// the focus, then the sync.
    fn settle_pass(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut focus = None;
        let mut heard: Vec<Pref> = Vec::new();
        // A close may ask more of its own, so this runs until none is
        // left.
        while !self.requests.is_empty() {
            for request in std::mem::take(&mut self.requests) {
                match request {
                    Request::Close(screen) => self.close_screen(screen, Why::User),
                    Request::CloseMenus => self.win.menu = None,
                    Request::ClosePopups => {
                        crate::call::popups::close_popup(self);
                        // They cover the signal, whose touch says nothing
                        // as it's covered.
                        self.call.details.pointed = false;
                    }
                    Request::Focus(to) => {
                        self.focus_asked = true;
                        focus = Some(to);
                    }
                    Request::Changed(pref) => {
                        if !heard.contains(&pref) {
                            heard.push(pref);
                        }
                    }
                    Request::StreamProof => tasks.push(self.refresh_stream_proof()),
                    Request::Spelling => {
                        let root = self.client.root().to_owned();
                        self.composer.spelling.follow(&self.layout.prefs, &root);
                    }
                    Request::Overlay => tasks.push(crate::overlay::reopen(self)),
                    Request::TitleBar(system) => {
                        tasks.push(crate::window_bar::choose_title_bar(self, system));
                    }
                    Request::WindowCorners => tasks.push(crate::window_bar::round_window(self)),
                    Request::LookForUpdates(announce) => {
                        crate::updates::look_for_updates(self, announce);
                    }
                    Request::Ask => tasks.push(self.ask()),
                    Request::KeepEmoji { near, first } => {
                        crate::picker::keep_emoji(self, near, first);
                    }
                    Request::Restart => {
                        crate::exit_for(crate::Exit::Restart);
                        tasks.push(self.quit());
                    }
                    Request::PlaceEmoji { target, key, burst } => {
                        tasks.push(crate::picker::place_emoji(self, target, key, burst));
                    }
                    Request::PersonMenu { user, location } => {
                        let at = self.pressed.get();
                        tasks.push(crate::person_menu::open_person_menu(
                            self, &user, at, location,
                        ));
                    }
                    Request::StopDevice(device) => crate::hardening::stop_device(self, device),
                    Request::CopySettings => tasks.push(crate::system_tools::copy_now(self)),
                    Request::AccountForgotten(id) => crate::voice_note::forget_of(self, &id),
                }
            }
        }
        for pref in heard {
            tasks.push(self.changed(pref));
        }
        // The keys go where they were sent before the sync, so a field
        // that what the sync opens focuses (the status editor's, as My
        // Account's Custom Status closes Settings) takes them after.
        match focus {
            Some(Focus::Default) => tasks.push(crate::composer::refocus(self)),
            Some(Focus::Nobody) => tasks.push(iced::widget::operation::focus(super::NOBODY)),
            Some(Focus::Id(id)) => tasks.push(iced::widget::operation::focus(id)),
            None => {}
        }
        if std::mem::take(&mut self.dirty) {
            tasks.push(self.sync());
        }
        Task::batch(tasks)
    }

    /// Where the keys go stays explicit (`Request::Focus`), since about a
    /// dozen updates refocus with nothing opened or closed and some
    /// layers keep the keys where they are on purpose. This is the
    /// derived rule's backstop: an update that changed what's on top and
    /// asked nothing through `Request::Focus` is logged at debug, for
    /// finding one that leaves the keys in a field that's gone. Updates
    /// not yet on the contract focus with a task of their own and show
    /// here too.
    pub(super) fn focus_backstop(&self, top: Option<super::layers::Layer>) {
        let now = self.layers().next();
        if now != top && !self.focus_asked {
            tracing::debug!(from = ?top, to = ?now, "the top layer changed with no focus asked");
        }
    }

    /// Closes a screen the window opened, running its close.
    fn close_screen(&mut self, screen: Screen, why: Why) {
        let mut cx = cx!(self);
        match screen {
            Screen::Settings => {
                self.win.settings.close(&mut cx, why);
            }
            Screen::Picker => {
                self.win.picker.close(&mut cx, why);
            }
            Screen::TagCard => {
                self.win.tag_card.close(&mut cx, why);
            }
        }
    }

    /// A preference others show changed: the root does its part, then each
    /// screen open hears of it.
    pub(crate) fn changed(&mut self, pref: Pref) -> Task<Message> {
        let mut task = Task::none();
        match pref {
            Pref::Clock | Pref::Rows => {
                let none = super::Messages::default();
                self.measure(&none, true);
                self.dirty = true;
            }
            Pref::Roster => self.show_roster(false),
            Pref::Lists => {
                self.lists_shown = None;
                self.dirty = true;
            }
            Pref::Keybinds => task = crate::keybinds::watch_keybinds(self),
            Pref::Theme | Pref::ThemeMoves | Pref::Glass => {
                let shown = crate::look_plugins::to_show(self);
                if pref == Pref::ThemeMoves {
                    task = self.move_theme(shown);
                } else {
                    self.show_theme(shown);
                    // The easy-reading face turned on or off in the same
                    // colours.
                    self.take_look();
                    // The window's backdrop and blur set again with it, as
                    // the theme or Glass blur changed.
                    task = crate::look_extras::material_task(self);
                }
            }
            Pref::Noise => {
                let suppressor = self.layout.voice.noise_suppression;
                if suppressor != backcord_core::noise::Suppressor::Off {
                    self.call.noise_last = suppressor;
                }
            }
        }
        let cx = cx!(self);
        if let Some(settings) = self.win.settings.get_mut() {
            settings.changed(pref, &cx);
        }
        task
    }
}
