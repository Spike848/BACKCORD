//! Upload a Sound and Edit Sound from the call's soundboard, as Phoenix's:
//! the same form as a server's Soundboard settings, with the server to
//! upload to chosen among those this account may add sounds to. Discord
//! adds or changes the sound, and the call's soundboard has it from
//! GUILD_SOUNDBOARD_SOUND_CREATE or _UPDATE.

use super::*;
use crate::chat::ServerSound;

/// The call's sound form, while it's open.
#[derive(Clone, Debug, Default)]
pub struct CallSound {
    /// The server the sound goes to, or is in, by its server id; none until
    /// one is chosen.
    pub server: Option<String>,
    /// The servers a new sound may go to, by server id.
    pub servers: Vec<String>,
    pub page: SoundsPage,
}

/// Something done in the call's sound form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallSoundInput {
    /// Upload a Sound, from the soundboard.
    Upload,
    /// Edit Sound, from a sound's menu, by its id.
    Edit(String),
    /// The server a new sound goes to.
    Server(String),
    /// The form's own inputs, as Soundboard's.
    Form(SoundInput),
}

impl Application {
    /// The servers this account may add a sound to.
    pub fn sound_servers(&self) -> Vec<String> {
        self.state
            .servers
            .iter()
            .filter(|server| discord::parse_server(&server.id).is_some())
            .filter(|server| {
                let rules = self.expression_rules(&server.id);
                rules.manage || rules.create
            })
            .map(|server| server.id.clone())
            .collect()
    }

    /// Whether this account may change the call's sound `sound`: one of a
    /// server's, with Manage Expressions there, or its own with Create
    /// Expressions.
    pub fn may_edit_sound(&self, sound: &voice::SoundChoice) -> bool {
        sound.guild.as_deref().is_some_and(|guild| {
            self.expression_rules(&discord::server_id(guild))
                .may_change(sound.added_by.as_deref())
        })
    }

    pub(super) fn call_sound_input(&mut self, input: CallSoundInput) -> Vec<Effect> {
        match input {
            CallSoundInput::Upload => {
                let servers = self.sound_servers();
                // The call's server first, where it may.
                let here = self
                    .state
                    .voice
                    .room
                    .as_deref()
                    .and_then(discord::parse_room)
                    .map(|(guild, _)| discord::server_id(guild))
                    .filter(|server| servers.contains(server));
                let mut page = SoundsPage::default();
                page.input(SoundInput::Upload, true, |_| false);
                self.state.call_sound = Some(CallSound {
                    server: here,
                    servers,
                    page,
                });
                vec![]
            }
            CallSoundInput::Edit(id) => {
                let found = self
                    .state
                    .voice
                    .soundboard
                    .iter()
                    .flat_map(|groups| groups.iter())
                    .flat_map(|group| &group.sounds)
                    .find(|sound| sound.id == id)
                    .cloned();
                let Some(sound) = found.filter(|sound| self.may_edit_sound(sound)) else {
                    return vec![];
                };
                let Some(guild) = sound.guild.as_deref() else {
                    return vec![];
                };
                let server = discord::server_id(guild);
                let mut page = SoundsPage::new(vec![ServerSound {
                    id: sound.id.clone(),
                    name: sound.name.clone(),
                    volume: sound.volume,
                    emoji: Some(sound.emoji.clone()).filter(|emoji| !emoji.is_empty()),
                    // A call's sounds carry only their custom emoji's address.
                    emoji_id: sound
                        .picture
                        .as_deref()
                        .and_then(|url| url.rsplit_once("/emojis/"))
                        .and_then(|(_, file)| file.split_once('.'))
                        .map(|(id, _)| id.to_owned()),
                    user_id: sound.added_by.clone(),
                    user: None,
                }]);
                page.input(SoundInput::Edit(id), true, |_| true);
                self.state.call_sound = Some(CallSound {
                    server: Some(server.clone()),
                    servers: vec![server],
                    page,
                });
                vec![]
            }
            CallSoundInput::Server(server) => {
                if let Some(open) = self.state.call_sound.as_mut()
                    && !open.page.busy
                    && open.servers.contains(&server)
                {
                    open.server = Some(server);
                }
                vec![]
            }
            CallSoundInput::Form(input) => {
                let Some(open) = self.state.call_sound.as_mut() else {
                    return vec![];
                };
                // Saving takes a server.
                if input == SoundInput::Save && open.server.is_none() {
                    return vec![];
                }
                let closing = input == SoundInput::Close && !open.page.busy;
                let action = open.page.input(input, true, |_| true);
                if closing {
                    self.state.call_sound = None;
                    return vec![];
                }
                match (action, open.server.clone()) {
                    (Some(action), Some(server)) => {
                        vec![Effect::Backend(Command::Discord(DiscordCommand::Sounds {
                            server,
                            action: Box::new(action),
                        }))]
                    }
                    _ => vec![],
                }
            }
        }
    }

    /// Discord took the call form's sound, which closes it, or didn't.
    pub(super) fn call_sound_loaded(
        &mut self,
        server: &str,
        result: &Result<Vec<ServerSound>, String>,
    ) {
        let Some(open) = self
            .state
            .call_sound
            .as_mut()
            .filter(|open| open.page.busy && open.server.as_deref() == Some(server))
        else {
            return;
        };
        match result {
            Ok(_) => self.state.call_sound = None,
            Err(error) => {
                open.page.busy = false;
                open.page.error = Some(error.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_sound_waits_for_its_server_and_closes_once_taken() {
        let mut app = Application::default();
        app.state.call_sound = Some(CallSound {
            server: None,
            servers: vec!["discord:server:10".into()],
            page: {
                let mut page = SoundsPage::default();
                page.input(SoundInput::Upload, true, |_| false);
                page
            },
        });
        app.call_sound_input(CallSoundInput::Form(SoundInput::File(
            "/tmp/Bell.ogg".into(),
        )));
        assert!(
            app.call_sound_input(CallSoundInput::Form(SoundInput::Save))
                .is_empty(),
            "no server chosen"
        );
        app.call_sound_input(CallSoundInput::Server("discord:server:99".into()));
        assert_eq!(app.state.call_sound.as_ref().unwrap().server, None);
        app.call_sound_input(CallSoundInput::Server("discord:server:10".into()));
        let effects = app.call_sound_input(CallSoundInput::Form(SoundInput::Save));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Sounds { server, .. }))]
                if server == "discord:server:10"
        ));
        app.call_sound_loaded("discord:server:10", &Err("no".into()));
        let open = app.state.call_sound.as_ref().unwrap();
        assert_eq!(open.page.error.as_deref(), Some("no"));
        assert!(!open.page.busy);
        app.call_sound_input(CallSoundInput::Form(SoundInput::Save));
        app.call_sound_loaded("discord:server:10", &Ok(vec![]));
        assert!(app.state.call_sound.is_none());
    }
}
