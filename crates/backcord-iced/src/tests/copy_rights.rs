//! Copy to Other Channels over Channel Permissions: opened from its button,
//! it says what each channel would change, and copies to those ticked.

use std::sync::Arc;

use backcord_core::{
    application::{ChannelInput, CopyRightsInput},
    backcord_discord::ready::{Overwrite, permission},
    chat::{ChannelSettings, Command, DiscordCommand, Event, PacedKind},
};

use super::{interact, server::discord_server, shows};
use crate::app::{App, Message};

const GENERAL: &str = "discord:10:11";
const LOUNGE: &str = "discord:10:14";

fn copy(app: &mut App, input: CopyRightsInput) {
    let input = ChannelInput::Copy(input);
    let event = crate::channel_settings::Event::Input(input);
    let _ = app.update(Message::ChannelSettings(event));
}

/// #general's Permissions, where @everyone may not write.
pub(super) fn permissions() -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_ROLES,
        |server, _| {
            server.text_channels[0].overwrites = Arc::new(vec![Overwrite {
                id: "10".into(),
                member: false,
                allow: 0,
                deny: permission::SEND_MESSAGES,
            }]);
        },
    );
    super::channel_settings::open(&mut app);
    app.client.apply(Event::ChannelLoaded {
        room: GENERAL.into(),
        result: Ok(ChannelSettings::default()),
    });
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("Permissions");
    });
    (app, folder)
}

#[test]
fn a_channels_rights_are_copied_to_the_channels_ticked() {
    let (mut app, _folder) = permissions();
    interact(&mut app, |ui| {
        ui.click("Copy to Other Channels…").expect("its button");
    });
    for words in [
        "Copy permissions of #general",
        "ROLES AND MEMBERS TO ADD",
        "TALK",
        "1 role or member changes · no longer follows its category",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    copy(&mut app, CopyRightsInput::Tick(vec![LOUNGE.into()]));
    interact(&mut app, |ui| {
        ui.click("Copy to 1 channel").expect("the button");
    });
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Paced { kind: PacedKind::Channels, steps })
            if steps.len() == 1
    )));
    assert!(shows(&app, "Changing channels: 0 of 1…"));
    assert!(!shows(&app, "ROLES AND MEMBERS TO ADD"));
}

#[test]
fn escape_closes_the_dialog_before_the_settings() {
    let (mut app, _folder) = permissions();
    copy(&mut app, CopyRightsInput::Open);
    copy(&mut app, CopyRightsInput::Replace(true));
    assert!(!shows(&app, "ROLES AND MEMBERS TO ADD"), "all of them go");
    let escape = || {
        Message::Key(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            Default::default(),
        )
    };
    let _ = app.update(escape());
    let core = app.client.state().channel_settings.as_ref().expect("open");
    assert!(core.permissions.copying.is_none());
    let _ = app.update(escape());
    assert!(app.client.state().channel_settings.is_none());
}
