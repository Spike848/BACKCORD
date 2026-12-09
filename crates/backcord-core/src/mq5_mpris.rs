//! System Media Controls' Linux side: what a media player on this PC
//! plays, read over MPRIS (the org.mpris.MediaPlayer2 names on the session
//! bus that players such as Spotify, VLC, mpv, Firefox and Rhythmbox own),
//! and play, pause, next and previous sent to it. Read only while the
//! plug-in is on, by local_media's thread; nothing elsewhere.

use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// The plug-in turned on or off.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether this build reads MPRIS at all.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// A player as the bus tells of it: its bus name, whether it plays (else
/// it's paused or stopped), and its song's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub name: String,
    pub playing: bool,
    pub title: String,
}

/// The player followed among those seen: the first playing a song, else
/// the first with one.
pub fn pick(seen: &[Seen]) -> Option<&Seen> {
    let titled = || seen.iter().filter(|player| !player.title.trim().is_empty());
    titled().find(|player| player.playing).or_else(|| titled().next())
}

/// The file a cover's address names, when it's one on this PC.
pub fn cover_file(art: &str) -> Option<std::path::PathBuf> {
    let path = art.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    path.starts_with('/').then(|| path.into())
}

#[cfg(target_os = "linux")]
mod imp {
    use std::{collections::HashMap, sync::Arc};

    use zbus::{
        blocking::{Connection, Proxy, fdo::DBusProxy},
        zvariant::OwnedValue,
    };

    use super::{Seen, cover_file, pick};
    use crate::local_media::{Control, Local};

    const PREFIX: &str = "org.mpris.MediaPlayer2.";
    const PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    /// The largest cover read.
    const COVER: u64 = 4 * 1024 * 1024;

    struct Read {
        seen: Seen,
        artists: String,
        art: Option<String>,
    }

    fn player<'a>(bus: &Connection, name: &'a str) -> Option<Proxy<'a>> {
        Proxy::new(bus, name, PATH, PLAYER).ok()
    }

    fn words(value: &OwnedValue) -> Option<String> {
        value
            .try_clone()
            .ok()
            .and_then(|value| String::try_from(value).ok())
    }

    fn read_one(bus: &Connection, name: &str) -> Option<Read> {
        let player = player(bus, name)?;
        let status: String = player.get_property("PlaybackStatus").ok()?;
        let metadata: HashMap<String, OwnedValue> = player.get_property("Metadata").ok()?;
        let title = metadata
            .get("xesam:title")
            .and_then(words)
            .unwrap_or_default();
        let artists = metadata
            .get("xesam:artist")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<String>::try_from(value).ok())
            .map(|artists| artists.join(", "))
            .unwrap_or_default();
        Some(Read {
            seen: Seen {
                name: name.to_owned(),
                playing: status == "Playing",
                title,
            },
            artists,
            art: metadata.get("mpris:artUrl").and_then(words),
        })
    }

    fn players(bus: &Connection) -> Vec<Read> {
        let Some(names) = DBusProxy::new(bus)
            .ok()
            .and_then(|dbus| dbus.list_names().ok())
        else {
            return Vec::new();
        };
        names
            .iter()
            .map(|name| name.as_str())
            .filter(|name| name.starts_with(PREFIX))
            .filter_map(|name| read_one(bus, name))
            .collect()
    }

    fn cover(art: Option<&str>) -> Option<Arc<Vec<u8>>> {
        let file = cover_file(art?)?;
        let size = std::fs::metadata(&file).ok()?.len();
        (size > 0 && size <= COVER)
            .then(|| std::fs::read(&file).ok())
            .flatten()
            .map(Arc::new)
    }

    /// The session bus, kept by the thread that reads.
    pub struct Bus(Option<Connection>);

    impl Bus {
        pub const fn new() -> Self {
            Bus(None)
        }

        /// What the player followed plays; the cover is read again only for
        /// another song.
        pub fn read(&mut self, last: Option<&Local>) -> Option<Local> {
            if self.0.is_none() {
                self.0 = Connection::session().ok();
            }
            let bus = self.0.as_ref()?;
            let read = players(bus);
            let seen: Vec<Seen> = read.iter().map(|read| read.seen.clone()).collect();
            let picked = pick(&seen)?;
            let read = read.iter().find(|read| read.seen.name == picked.name)?;
            let cover = match last {
                Some(last)
                    if last.title == read.seen.title
                        && last.artists == read.artists
                        && last.cover.is_some() =>
                {
                    last.cover.clone()
                }
                _ => cover(read.art.as_deref()),
            };
            Some(Local {
                title: read.seen.title.clone(),
                artists: read.artists.clone(),
                playing: read.seen.playing,
                cover,
            })
        }
    }

    /// The control sent to the player followed.
    pub fn send(control: Control) {
        let Ok(bus) = Connection::session() else {
            return;
        };
        let seen: Vec<Seen> = players(&bus).into_iter().map(|read| read.seen).collect();
        let Some(picked) = pick(&seen) else {
            return;
        };
        let method = match control {
            Control::Play => "Play",
            Control::Pause => "Pause",
            Control::Next => "Next",
            Control::Previous => "Previous",
        };
        if let Some(player) = player(&bus, &picked.name)
            && let Err(error) = player.call_method(method, &())
        {
            tracing::debug!(%error, "the media player didn't take a control");
        }
    }
}

#[cfg(target_os = "linux")]
pub use imp::{Bus, send};

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, playing: bool, title: &str) -> Seen {
        Seen {
            name: name.into(),
            playing,
            title: title.into(),
        }
    }

    #[test]
    fn the_player_playing_a_song_is_followed() {
        let players = [
            seen("a", true, " "),
            seen("b", false, "Paused Song"),
            seen("c", true, "Playing Song"),
        ];
        assert_eq!(pick(&players).map(|player| player.name.as_str()), Some("c"));
        assert_eq!(
            pick(&players[..2]).map(|player| player.name.as_str()),
            Some("b")
        );
        assert_eq!(pick(&players[..1]), None);
    }

    #[test]
    fn a_cover_on_this_pc_is_a_file() {
        assert_eq!(
            cover_file("file:///tmp/a%20cover.png"),
            Some("/tmp/a cover.png".into())
        );
        assert_eq!(cover_file("https://i.scdn.co/image/x"), None);
        assert_eq!(cover_file("file://relative"), None);
        assert_eq!(cover_file("file:///bad%zz"), None);
    }
}
