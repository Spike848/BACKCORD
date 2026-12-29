//! Who sat in which voice channel of a server, saved to put everyone back
//! there (`backcord_core`'s Move People), and the plans that have such places
//! loaded one after another: ids and the names the user gave, on this
//! computer, for this login, encrypted. Discord hears nothing of it.

use super::*;

/// The most places saved of one server, and the most plans.
pub const SEATS_KEPT: usize = 20;
/// The longest name of one, in characters.
pub const SEATS_NAME: usize = 40;
/// The most steps of a plan.
pub const PLAN_STEPS: usize = 50;

/// The people in voice in a server, as they sat once; or a plan of several
/// of these.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSeats {
    /// The server's id.
    pub server: String,
    /// What the user called it, once for each server, plans among them.
    pub name: String,
    /// When, in milliseconds since 1970.
    pub at: u64,
    /// Each one's user id, and their voice channel's.
    pub seats: Vec<(String, String)>,
    /// A plan's steps, each the name of places saved of the same server;
    /// none for places. A plan has no seats of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<String>>,
}

impl SavedSeats {
    fn is(&self, server: &str, name: &str) -> bool {
        self.server == server && self.name == name
    }
}

/// A change to the places saved: made twice, it does what it does once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeatsChange {
    /// Saved, in place of the one of that name.
    Save(SavedSeats),
    Rename {
        server: String,
        from: String,
        to: String,
    },
    /// Gone, from the plans it's a step of too.
    Delete { server: String, name: String },
    /// The steps of the plan `name` are these.
    Steps {
        server: String,
        name: String,
        steps: Vec<String>,
    },
}

impl SeatsChange {
    pub fn apply(&self, kept: &mut Vec<SavedSeats>) {
        match self {
            Self::Save(seats) => {
                kept.retain(|known| !known.is(&seats.server, &seats.name));
                kept.push(seats.clone());
            }
            Self::Rename { server, from, to } => {
                if from == to || kept.iter().any(|known| known.is(server, to)) {
                    return;
                }
                for seats in kept.iter_mut().filter(|known| known.server == *server) {
                    if seats.name == *from {
                        seats.name.clone_from(to);
                    }
                    for step in seats.steps.iter_mut().flatten() {
                        if step == from {
                            step.clone_from(to);
                        }
                    }
                }
            }
            Self::Delete { server, name } => {
                kept.retain(|known| !known.is(server, name));
                for seats in kept.iter_mut().filter(|known| known.server == *server) {
                    if let Some(steps) = &mut seats.steps {
                        steps.retain(|step| step != name);
                    }
                }
            }
            Self::Steps {
                server,
                name,
                steps,
            } => {
                let plans = kept.iter_mut().filter(|known| known.is(server, name));
                for own in plans.filter_map(|plan| plan.steps.as_mut()) {
                    own.clone_from(steps);
                }
            }
        }
    }
}

pub(super) fn saved_seats_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-saved-places.json"))
}

/// Their file, which the window's thread changes. One the system wouldn't
/// read isn't taken for empty: a change waits for it.
pub(super) static SEATS: Soon<Vec<SavedSeats>> = Soon::new(
    "the places saved in voice",
    Vec::is_empty,
    false,
    NotKept::Seats,
);

/// The places saved for this login, the changes not on disk yet among them;
/// none when there may be some that can't be read now, or with no key to read
/// them with. It reads the disk, so it's called off the window's thread.
pub fn read_saved_seats() -> Option<Vec<SavedSeats>> {
    SEATS.read(&saved_seats_file().filter(|_| keeps_files())?)
}

/// Changes the places saved for this login soon, off this thread
/// ([`Soon::change`]). False, and nothing is kept, without a login or a key
/// to encrypt them with.
pub fn change_saved_seats_soon(change: SeatsChange) -> bool {
    let file = saved_seats_file().filter(|_| keeps_files());
    file.is_some_and(|file| SEATS.change(file, move |kept| change.apply(kept)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(server: &str, name: &str) -> SavedSeats {
        SavedSeats {
            server: server.into(),
            name: name.into(),
            at: 7,
            seats: vec![("4".into(), "12".into())],
            steps: None,
        }
    }

    #[test]
    fn each_change_made_twice_does_what_it_does_once() {
        let mut kept = vec![saved("10", "Raid"), saved("20", "Raid")];
        let mut change = |change: SeatsChange| {
            change.apply(&mut kept);
            let once = kept.clone();
            change.apply(&mut kept);
            assert_eq!(kept, once, "{change:?}");
            let names = kept
                .iter()
                .map(|seats| format!("{} {}", seats.server, seats.name));
            names.collect::<Vec<_>>().join(", ")
        };
        let rename = |from: &str, to: &str| SeatsChange::Rename {
            server: "10".into(),
            from: from.into(),
            to: to.into(),
        };
        assert_eq!(change(rename("Raid", "Boss")), "10 Boss, 20 Raid");
        let save = SeatsChange::Save(saved("10", "Raid"));
        assert_eq!(change(save), "10 Boss, 20 Raid, 10 Raid");
        // A name taken stays its own.
        assert_eq!(change(rename("Raid", "Boss")), "10 Boss, 20 Raid, 10 Raid");
        let delete = SeatsChange::Delete {
            server: "10".into(),
            name: "Boss".into(),
        };
        assert_eq!(change(delete), "20 Raid, 10 Raid");
    }

    #[test]
    fn places_of_an_older_version_read() {
        let read: Vec<SavedSeats> = serde_json::from_str(r#"[{"name":"Raid"}]"#).unwrap();
        assert_eq!(read[0].name, "Raid");
        assert!(read[0].seats.is_empty());
        assert!(read[0].steps.is_none());
        // And places are written as that version reads them.
        let written = serde_json::to_string(&saved("10", "Raid")).unwrap();
        assert!(!written.contains("steps"), "{written}");
    }

    /// A plan follows the places it's made of as they're renamed or go.
    #[test]
    fn a_plan_follows_the_places_it_loads() {
        let night = SavedSeats {
            steps: Some(Vec::new()),
            seats: Vec::new(),
            ..saved("10", "Night")
        };
        let mut kept = vec![
            saved("10", "Lobby"),
            saved("10", "Final"),
            saved("20", "Lobby"),
            night,
        ];
        let steps = |kept: &[SavedSeats]| kept.last().unwrap().steps.clone().unwrap().join(", ");
        let mut change = |change: SeatsChange| {
            change.apply(&mut kept);
            let once = kept.clone();
            change.apply(&mut kept);
            assert_eq!(kept, once, "{change:?}");
            steps(&kept)
        };
        let of = |server: &str, name: &str| (server.to_owned(), name.to_owned());
        let (server, name) = of("10", "Night");
        let steps = ["Lobby", "Final", "Lobby"].map(str::to_owned).into();
        let made = change(SeatsChange::Steps {
            server,
            name,
            steps,
        });
        assert_eq!(made, "Lobby, Final, Lobby");
        let (server, from) = of("10", "Lobby");
        let to = "Hall".to_owned();
        assert_eq!(
            change(SeatsChange::Rename { server, from, to }),
            "Hall, Final, Hall"
        );
        // Another server's of that name is another.
        let (server, name) = of("20", "Final");
        assert_eq!(
            change(SeatsChange::Delete { server, name }),
            "Hall, Final, Hall"
        );
        let (server, name) = of("10", "Hall");
        assert_eq!(change(SeatsChange::Delete { server, name }), "Final");
    }
}
