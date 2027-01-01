//! Server Archive (settings/pages/inspect_tools_page.rs): a channel of a server
//! of yours kept as a personal archive. Its dialog takes the open channel
//! as the archive; Save to Archive in a message's menu forwards the
//! message there, files and all, in one click, and leaves you where you
//! were. Files of your own go there as in any channel.

use backcord_core::application::Action;
use backcord_iced_kit::i18n::tr;
use iced::Task;

use crate::app::{App, Message};
use crate::menus::{MenuAct, MenuRow};
use crate::settings::inspect_tools_page::{self as plugins, InspectTools};

/// The archive's conversation, by its id; none while empty.
pub const ARCHIVE: &str = "archive_room";

/// The archive's id, while the plug-in is on and one is chosen.
pub fn archive(prefs: &crate::layout::Prefs) -> Option<&str> {
    crate::inspect_tools::on(prefs, InspectTools::Archive)
        .then(|| plugins::text_of(prefs, ARCHIVE))
        .filter(|archive| !archive.is_empty())
}

/// Save to Archive in a message's menu: for a message that can be
/// forwarded, anywhere but in the archive itself.
pub fn row(app: &App, item: &str) -> Option<MenuRow> {
    let archive = archive(&app.layout.prefs)?;
    let state = app.client.state();
    let message = state.message(item)?;
    if !message.can_forward || state.room_of(item).is_some_and(|room| room == archive) {
        return None;
    }
    Some(MenuRow::new(
        MenuAct::ServerArchive,
        tr("Save to Archive"),
        crate::pictures::Icon::Download,
    ))
}

/// Forwards the message to the archive and comes back to the open
/// conversation.
pub fn save(app: &mut App, item: String) -> Task<Message> {
    let Some(archive) = archive(&app.layout.prefs).map(str::to_owned) else {
        return Task::none();
    };
    let back = app
        .client
        .state()
        .selected_room()
        .map(|room| room.id.clone());
    app.client.dispatch(Action::StartForward(item));
    app.client.dispatch(Action::ChooseForward(archive.clone()));
    let chosen = app
        .client
        .state()
        .forwarding
        .as_ref()
        .is_some_and(|forwarding| forwarding.chosen.contains(&archive));
    if !chosen {
        app.client.dispatch(Action::CloseForward);
        app.client.dispatch(Action::Notice(
            tr("The archive can't take this message: choose its channel again in Server Archive's settings.").to_owned(),
        ));
        return app.sync();
    }
    app.client.dispatch(Action::Forward(String::new()));
    // Forwarding to one conversation opens it, in another server too: back to
    // where this was, and to a voice channel's chat without joining it.
    if let Some(back) = back.filter(|back| *back != archive) {
        app.client.dispatch(Action::OpenChat(back));
    }
    app.client
        .dispatch(Action::Notice(tr("Saved to the archive.").to_owned()));
    app.sync()
}
