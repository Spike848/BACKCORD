//! "Reset this page", at the end of Accessibility, Chat, Notifications and
//! Registered Games: it asks first, says what stays, and puts the page's own
//! settings back as they are on a new BACKCORD, by taking their keys out of
//! `layout.json`.
//! What the Discord account keeps, the plug-ins on the page and what was
//! made there (sounds, presets, learned words) aren't touched.

use backcord_core::application::Action;
use backcord_iced_kit::i18n::tr;
use iced::Element;

use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Cx, Pref as Shown, Request},
    form,
    layout::{self, Prefs},
    settings::{Event, Page, Section},
};

/// Sets each field of the preferences to its first value and forgets its
/// key.
macro_rules! forget {
    ($cx:ident, $($field:ident = $key:literal),+ $(,)?) => {{
        let first = Prefs::default();
        let prefs = &mut $cx.layout.prefs;
        $(prefs.$field = first.$field;)+
        let root = $cx.client.root();
        $(layout::forget(root, $key);)+
    }};
}

/// What asks before `section`'s page is reset, with what stays; none for
/// a page with no reset here.
fn question(section: Section) -> Option<&'static str> {
    match section {
        Section::Accessibility => {
            Some("Put every setting on this page back as it was at first? The zoom stays as it is.")
        }
        Section::Messages => Some(
            "Put every setting on this page back as it was at first? What your Discord account keeps, the plug-ins and the words you added to the dictionary stay.",
        ),
        Section::Notifications => Some(
            "Put the switches on this page back as they were at first? Your sounds, their volumes, the plug-ins and what your Discord account keeps stay.",
        ),
        Section::Games => Some(
            "Turn off the status while playing and the per-game settings, and take out what you chose for each game? The games you named, the activities shown and what your Discord account keeps stay.",
        ),
        _ => None,
    }
}

/// Puts `section`'s settings back and has the window show it at once, as
/// changing each by hand does.
pub(in crate::settings) fn put_back(section: Section, cx: &mut Cx<'_>) {
    let shown: &[Shown] = match section {
        Section::Accessibility => {
            forget!(
                cx,
                reduce_motion = "reduce_motion",
                animate = "animate",
                high_contrast = "high_contrast",
                colour_blind = "colour_blind",
                easy_font = "easy_font",
                saturation = "saturation",
                role_colours = "role_colours",
                underline_links = "underline_links",
                switch_marks = "switch_marks",
                read_new_messages = "read_new_messages",
                text_size = "text_size",
                group_space = "group_space",
                list_space = "list_space",
                touch_areas = "touch_areas",
            );
            &[Shown::Theme, Shown::Rows, Shown::Roster, Shown::Lists]
        }
        Section::Messages => {
            forget!(
                cx,
                compact = "compact",
                text_size = "text_size",
                twelve_hour_clock = "twelve_hour_clock",
                clock_seconds = "clock_seconds",
                message_preview = "message_preview",
                date_format = "date_format",
                animate = "animate",
                spoilers = "spoilers",
                official_style = "official_style",
                reactions = "show_reactions",
                link_previews = "link_previews",
                spellcheck = "spellcheck",
                spellcheck_languages = "spellcheck_languages",
                code_colours = "code_colours",
                fold_blocks = "fold_blocks",
                markdown_tables = "markdown_tables",
                boost_gems = "boost_gems",
                reply_ping = "reply_ping",
                sync_discord_reads = "sync_discord_reads",
                strip_tracking = "strip_tracking",
                search_here = "search_here",
                search_files_here = "search_files_here",
                pin_for_me = "pin_for_me",
                bookmark_folders = "bookmark_folders",
            );
            cx.layout.collapse_long = false;
            layout::forget(cx.client.root(), "collapse_long");
            cx.layout.prefs.apply_clock();
            backcord_core::extras::set_message_preview(true);
            backcord_core::extras::set_search_here(false);
            backcord_core::extras::set_search_files_here(false);
            backcord_core::extras::set_pin_for_me(false);
            backcord_core::extras::set_bookmark_folders(false);
            crate::highlight::set_on(true);
            crate::markdown::set_tables(true);
            // As `Layout::actions` tells them with nothing kept.
            cx.dispatch(Action::ReplyPing(true));
            cx.dispatch(Action::SyncDiscordReads(true));
            cx.dispatch(Action::StripTracking(true));
            cx.request(Request::Spelling);
            &[Shown::Clock, Shown::Rows, Shown::Roster]
        }
        Section::Notifications => {
            forget!(
                cx,
                notifications = "notifications",
                in_app_notifications = "in_app_notifications",
                unread_badge = "unread_badge",
                taskbar_flashing = "taskbar_flashing",
                focus_mode = "focus_mode",
                notice_time = "notice_time",
                speak_notifications = "speak_notifications",
                taskbar_places = "taskbar_places",
                boost_ending = "boost_ending",
                friend_games = "friend_games",
                new_servers = "new_servers",
            );
            backcord_core::extras::set_new_server_settings(Default::default());
            &[]
        }
        Section::Games => {
            forget!(
                cx,
                status_while_playing = "status_while_playing",
                playing_status = "playing_status",
                per_game = "per_game",
                per_game_rules = "per_game_rules",
            );
            cx.dispatch(Action::StatusWhilePlaying(
                cx.layout.prefs.status_while_playing(),
            ));
            &[]
        }
        _ => return,
    };
    crate::access::apply(&cx.layout.prefs);
    for each in shown {
        cx.request(Request::Changed(*each));
    }
    cx.touch();
}

impl<'a> Page<'a> {
    /// "Reset this page", or its question once asked for.
    pub(super) fn page_reset(self, section: Section) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let button = |label: &'static str, kind: Kind, event: Event| -> Element<'a, Message> {
            action(theme, tr(label), kind, Some(Message::Settings(event)))
                .small()
                .into()
        };
        match question(section).filter(|_| self.s.page_reset == Some(section)) {
            None => form::buttons([button(
                "Reset this page",
                Kind::Ghost,
                Event::AskPageReset(Some(section)),
            )]),
            Some(question) => form::group([
                form::note(theme, tr(question)),
                form::buttons([
                    button("Reset", Kind::Danger, Event::ResetPage(section)),
                    button("Cancel", Kind::Ghost, Event::AskPageReset(None)),
                ]),
            ]),
        }
    }
}
