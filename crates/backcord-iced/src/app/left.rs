//! What the window lets go of as the account is switched or signed out: the
//! dialogs and fields it keeps by itself, with a message's text, a password
//! being typed or an answer for the account left. They'd show over the next
//! one's window, and act as it: Invisible Chat's Hide wrote what it hid into
//! the next account's composer.
//!
//! Every field of [`App`] is named here, so one added isn't forgotten: the
//! window doesn't compile until someone says whether it's the account's. A
//! plug-in's state that has more than one thing says it for its own fields,
//! in an `account_left` of its own.

use super::App;

impl App {
    /// Lets go of the account left. The core has let go of its state by now,
    /// and the next sync makes again what follows that.
    pub(crate) fn account_left(&mut self) {
        crate::widgets::ghost::forget();
        // Settings stay open, but don't offer to sign the next one out.
        if let Some(settings) = self.win.settings.get_mut() {
            settings.signing_out = false;
        }
        self.win.menu = None;
        self.client.app.forget_bring_backs();
        // What was searched for among the GIFs.
        backcord_core::gif_files::forget();
        self.timeline.translations.forget_reverted();
        let Self {
            // The account's: what's open, typed, picked or on its way.
            inbox,
            tabs_popout,
            rail,
            sidebar,
            composer,
            forward,
            keyed,
            leaving,
            trust_leaving,
            format,
            profiles,
            cards,
            friends,
            person,
            overlay,
            larpcord,
            identity,
            image_extras,
            compose_extras,
            reply_extras,
            inspect_tools,
            ways,
            channel_extras,
            alert_extras,
            server_dialogs,
            link_dialogs,
            sendguard,
            chat_extras,
            status,
            icon,
            folder_colour,
            favorite_dialog,
            message_log,
            stamp,
            last_server,
            modify_attachment,
            split_cuts,
            file_view,
            secret_chat,
            anonli_uploading,
            file_host_uploading,
            link_check,
            crowd,
            look,
            text_tool,
            text_extras,
            notes,
            gallery_open,
            missed,
            seen_aside,
            searching,
            forum_post,
            panels,
            reading_later,
            deleted_drafts,

            // Follow the core's state, which has none of the account any
            // more, at the next sync.
            header: _,
            timeline: _,
            roster: _,
            selected: _,
            lists_shown: _,
            lists_seen: _,
            server: _,
            in_server: _,
            post_author: _,
            account: _,
            uploads: _,
            confirm_focus: _,
            asking: _,
            reporting: _,
            active_now: _,
            active_now_made: _,
            reactions: _,
            call: _,
            server_screen: _,
            channel_screen: _,
            quick: _,
            viewer: _,
            scanner: _,
            media_wall: _,
            aside: _,
            drafts: _,
            popovers: _,
            modal: _,
            mfa: _,

            // This computer's and the window's, whoever is signed in.
            client: _,
            window: _,
            // `take_left` takes its notifications back.
            shell: _,
            bar_drag: _,
            announce_updates: _,
            update_waits: _,
            win: _,
            pointed: _,
            layout: _,
            aside_drag: _,
            minute: _,
            island: _,
            backdrop: _,
            account_pointed: _,
            modifiers: _,
            playback: _,
            pressed: _,
            header_spot: _,
            link_spot: _,
            video: _,
            devtools: _,
            tts_panel: _,
            backy_activity: _,
            sysplus: _,
            small_tools: _,
            outside_services: _,
            call_extras: _,
            sound_extras: _,
            look_extras: _,
            system_tools: _,
            call_tools: _,
            fun_extras: _,
            requests: _,
            dirty: _,
            focus_asked: _,
            opening: _,
            videos_for: _,
            away: _,
            build: _,
            keybinds: _,
            talk_pressed: _,
            combos: _,
            first_steps: _,
            lock: _,
            app_directory_at: _,
            view_extras: _,
            place_tools: _,
            icons_ahead: _,
            stream_proof: _,
            game_rules: _,
            fun: _,
            arranging: _,
            mic_recording: _,
            theme: _,
            theme_solid: _,
            solid_look: _,
            theme_over: _,
            theme_moved: _,
            theme_veil: _,
            reading: _,
            themes: _,
            sign_in: _,
            backend_events: _,
            backend_generation: _,
            backend_left: _,
            events_left: _,
            events_due: _,
            linking: _,
            linking_qr: _,
            username_check: _,
        } = self;

        *inbox = None;
        *tabs_popout = false;
        rail.picked.clear();
        rail.boxing = None;
        sidebar.filter.clear();
        sidebar.renaming = None;
        sidebar.dm_picked.clear();
        sidebar.start_own(None);
        sidebar.kept_offsets.clear();
        composer.account_left();
        *forward = Default::default();
        *keyed = None;
        *leaving = None;
        *trust_leaving = false;
        *format = None;
        profiles.account_left();
        *cards = Default::default();
        friends.account_left();
        *person = Default::default();
        overlay.account_left();
        *larpcord = Default::default();
        *identity = Default::default();
        let crate::image_extras::State { markup, imaging: _ } = image_extras;
        *markup = None;
        compose_extras.account_left();
        reply_extras.account_left();
        let crate::inspect_tools::State {
            compare,
            words,
            chain,
            api_busy: _,
            lyrics: _,
        } = inspect_tools;
        *compare = Default::default();
        *words = Default::default();
        *chain = Default::default();
        ways.account_left();
        channel_extras.account_left();
        alert_extras.account_left();
        *server_dialogs = Default::default();
        *link_dialogs = Default::default();
        sendguard.account_left();
        *chat_extras = Default::default();
        *status = Default::default();
        *icon = None;
        *folder_colour = None;
        *favorite_dialog = None;
        *message_log = None;
        *stamp = None;
        *last_server = None;
        *modify_attachment = None;
        *split_cuts = None;
        *file_view = None;
        *secret_chat = None;
        // Still on their way, their links are of no conversation here: they're
        // copied, as when the one they were for was left.
        for room in [anonli_uploading, file_host_uploading]
            .into_iter()
            .flatten()
        {
            room.clear();
        }
        *link_check = None;
        reading_later.account_left();
        deleted_drafts.clear();
        *crowd = Default::default();
        look.account_left();
        *text_tool = None;
        text_extras.account_left();
        // Its text is kept as it's written.
        *notes = Default::default();
        *gallery_open = false;
        *missed = None;
        *seen_aside = None;
        *searching = Default::default();
        panels.account_left();
        forum_post.query.clear();
    }
}
