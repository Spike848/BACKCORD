//! The pictures of messages sent from here, shown from the person's own files
//! while they go to Discord and once they're there: Discord's copy of one
//! isn't downloaded, and nothing in its row changes as the message arrives.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use backcord_discord::message::{Message, Shown};
use tokio::{sync::mpsc::UnboundedSender, task::JoinSet};

use crate::chat::Picture;

use super::{Done, open_channel::PendingFile, waiting::stamp};

/// The largest file whose picture shows from it: a larger one shows as a
/// file until Discord has it, as any other does.
const LARGEST: u64 = 64 * 1024 * 1024;

/// How many messages that arrived keep theirs while their rows never came
/// into view, the newest.
const UNSEEN: usize = 3;

/// The pictures of a channel's messages sent from here, oldest first.
#[derive(Default)]
pub(super) struct OwnPictures(Vec<SentFiles>);

/// A message's files, at their places.
struct SentFiles {
    nonce: String,
    /// None for one that doesn't show as a picture.
    files: Vec<Option<OwnFile>>,
    /// Its attachments' ids as it arrived: an edit that takes one off leaves
    /// the others at other places.
    ids: Option<Vec<String>>,
    /// Its row came into view since.
    seen: bool,
}

pub(super) struct OwnFile {
    path: PathBuf,
    /// The file as it was looked at: changed since, it's another picture.
    stamp: Option<(u64, u64)>,
    /// How large it is, upright.
    pub(super) size: (u32, u32),
    asked: bool,
    pub(super) picture: Option<Arc<Picture>>,
}

/// What the person's own files have of a message's attachment.
#[derive(Debug, PartialEq)]
pub(super) enum Own<'a> {
    /// Nothing: Discord's copy shows.
    No,
    /// It's decoding.
    Coming,
    /// Its picture, in place of Discord's.
    Whole(&'a Arc<Picture>),
    /// The first frame of one that moves, until Discord's comes.
    Frame(&'a Arc<Picture>),
}

/// The size of the picture a file shows as, upright; none for one that
/// Discord shows as a file, or that can't be read. It reads the file's head.
fn pictured(file: &PendingFile) -> Option<(u32, u32)> {
    let (_, extension) = file.name.rsplit_once('.')?;
    let shows = ["png", "jpg", "jpeg", "gif", "webp"]
        .iter()
        .any(|picture| extension.eq_ignore_ascii_case(picture));
    // Auto ZIP sends an archive in its place.
    if !shows || file.voice.is_some() || file.size > LARGEST || crate::extras::auto_zips(&file.name)
    {
        return None;
    }
    crate::still::size_of(&file.path)
}

impl OwnFile {
    fn look(file: &PendingFile) -> Option<Self> {
        Some(Self {
            path: file.path.clone(),
            stamp: stamp(&file.path),
            size: pictured(file)?,
            asked: false,
            picture: None,
        })
    }

    /// Whether the file is no longer the one looked at. One gone since, as a
    /// pasted picture's, didn't change.
    fn changed(&self) -> bool {
        stamp(&self.path).is_some_and(|now| Some(now) != self.stamp)
    }
}

impl OwnPictures {
    /// Looks at the files of the message going under `nonce`, unless it did
    /// and they're as they were.
    pub(super) fn look(&mut self, nonce: &str, files: &[PendingFile]) {
        if let Some(at) = self.0.iter().position(|sent| sent.nonce == nonce) {
            if !self.0[at].files.iter().flatten().any(OwnFile::changed) {
                return;
            }
            self.0.remove(at);
        }
        let files: Vec<_> = files.iter().map(OwnFile::look).collect();
        if files.iter().any(Option::is_some) {
            self.0.push(SentFiles {
                nonce: nonce.to_owned(),
                files,
                ids: None,
                seen: false,
            });
        }
    }

    /// Starts decoding those not asked for yet, for [`Self::came`].
    pub(super) fn ask(
        &mut self,
        room: &str,
        tasks: &mut JoinSet<()>,
        done: &UnboundedSender<Done>,
    ) {
        for sent in &mut self.0 {
            for (at, file) in sent.files.iter_mut().enumerate() {
                let Some(file) = file.as_mut().filter(|file| !file.asked) else {
                    continue;
                };
                file.asked = true;
                let (path, done) = (file.path.clone(), done.clone());
                let (room, nonce) = (room.to_owned(), sent.nonce.clone());
                tasks.spawn(async move {
                    let picture = super::render::own_picture(path).await;
                    let _ = done.send(Done::OwnPicture {
                        room,
                        nonce,
                        at,
                        picture,
                    });
                });
            }
        }
    }

    /// Takes in a picture decoded, or that it can't be, and it shows as a
    /// file until Discord has it: whether it's still wanted.
    pub(super) fn came(&mut self, nonce: &str, at: usize, picture: Option<Arc<Picture>>) -> bool {
        let Some(slot) = self
            .0
            .iter_mut()
            .find(|sent| sent.nonce == nonce)
            .and_then(|sent| sent.files.get_mut(at))
        else {
            return false;
        };
        let Some(file) = slot.as_mut() else {
            return false;
        };
        if picture.is_some() {
            file.picture = picture;
        } else {
            *slot = None;
        }
        true
    }

    /// The file `at` of the message going under `nonce`, when it's a picture.
    pub(super) fn file(&self, nonce: &str, at: usize) -> Option<&OwnFile> {
        let sent = self.0.iter().find(|sent| sent.nonce == nonce)?;
        sent.files.get(at)?.as_ref()
    }

    /// What there is of the attachment `at` of a message that arrived. One
    /// Discord has at another size, as it may a photo taken on its side,
    /// shows as Discord has it.
    pub(super) fn of(&self, message: &Message, at: usize) -> Own<'_> {
        let own = || {
            let nonce = message.nonce.as_ref()?;
            let sent = self.0.iter().find(|sent| sent.nonce == *nonce)?;
            if sent.ids.as_ref()? != &message.attachment_ids {
                return None;
            }
            let file = sent.files.get(at)?.as_ref()?;
            let attachment = message.attachments.get(at)?;
            let same = attachment.image
                && attachment.shown == Shown::Message
                && attachment.preview_url.is_some()
                && attachment.still_url.is_none()
                && attachment.dimensions == Some(file.size);
            if !same {
                return None;
            }
            let Some(picture) = &file.picture else {
                return Some(Own::Coming);
            };
            match (attachment.animated, picture.animation.is_some()) {
                (true, false) => Some(Own::Frame(picture)),
                (false, true) => None,
                _ => Some(Own::Whole(picture)),
            }
        };
        own().unwrap_or(Own::No)
    }

    /// The message arrived: its attachments are its files from here on.
    pub(super) fn arrived(&mut self, message: &Message) {
        let Some(at) = self
            .0
            .iter()
            .position(|sent| Some(&sent.nonce) == message.nonce.as_ref())
        else {
            return;
        };
        let sent = &mut self.0[at];
        if sent.ids.is_some() {
            return;
        }
        if message.attachment_ids.len() != sent.files.len() {
            self.0.remove(at);
            return;
        }
        for slot in &mut sent.files {
            if slot.as_ref().is_some_and(OwnFile::changed) {
                *slot = None;
            }
        }
        sent.ids = Some(message.attachment_ids.clone());
        let unseen = |sent: &SentFiles| sent.ids.is_some() && !sent.seen;
        let mut over = self
            .0
            .iter()
            .filter(|sent| unseen(sent))
            .count()
            .saturating_sub(UNSEEN);
        self.0.retain(|sent| {
            let goes = over > 0 && unseen(sent);
            over -= usize::from(goes);
            !goes
        });
    }

    /// The message was let go of before it went.
    pub(super) fn forget(&mut self, nonce: &str) {
        self.0.retain(|sent| sent.nonce != nonce);
    }

    /// The view shows the messages sent under these nonces: those that left
    /// it go, as other previews do, and those no longer `waiting` that never
    /// arrived.
    pub(super) fn in_view(&mut self, shown: &HashSet<&str>, waiting: impl Fn(&str) -> bool) {
        self.0.retain_mut(|sent| {
            if sent.ids.is_none() {
                return waiting(&sent.nonce);
            }
            let shows = shown.contains(sent.nonce.as_str());
            sent.seen |= shows;
            shows || !sent.seen
        });
    }

    /// The display is sharper now: those of messages still going are decoded
    /// again for it, and Discord's take the others' place.
    pub(super) fn sharper(&mut self) {
        self.0.retain_mut(|sent| {
            for file in sent.files.iter_mut().flatten() {
                file.asked = false;
            }
            sent.ids.is_none()
        });
    }

    /// The channel closed: only the sizes of those still going stay.
    pub(super) fn shelve(&mut self) {
        self.sharper();
        for file in self.0.iter_mut().flat_map(|sent| &mut sent.files).flatten() {
            file.picture = None;
        }
    }
}

/// A picture of the person's own file at `path`, decoded to fit `width` by
/// `height`. A large one that moves gives its first frame alone: playing, it
/// would hold its whole file.
pub(super) fn decoded(path: &Path, (width, height): (u32, u32)) -> Option<Picture> {
    /// The largest that plays.
    const MOVING: usize = 8 * 1024 * 1024;
    let data = std::fs::read(path).ok()?;
    if data.len() > MOVING
        && let Some(frame) = crate::chat::first_frame(&data, width, height)
    {
        return Some(frame);
    }
    crate::chat::decode_picture(&data, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_discord::message::Attachment;

    fn file(path: &Path, name: &str) -> PendingFile {
        PendingFile {
            path: path.to_owned(),
            name: name.to_owned(),
            size: std::fs::metadata(path).map_or(0, |file| file.len()),
            spoiler: false,
            description: None,
            voice: None,
        }
    }

    fn png(path: &Path, width: u32, height: u32) {
        image::RgbImage::from_pixel(width, height, image::Rgb([9, 90, 200]))
            .save_with_format(path, image::ImageFormat::Png)
            .unwrap();
    }

    /// The message sent under "7" as Discord gives it, with pictures of these
    /// sizes.
    fn arrived(sizes: &[(u32, u32)]) -> Message {
        Message {
            id: "70".into(),
            nonce: Some("7".into()),
            attachment_ids: (0..sizes.len()).map(|at| at.to_string()).collect(),
            attachments: sizes
                .iter()
                .enumerate()
                .map(|(at, size)| Attachment {
                    image: true,
                    dimensions: Some(*size),
                    preview_url: Some(format!("preview{at}")),
                    shown: Shown::Message,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn picture() -> Arc<Picture> {
        Arc::new(Picture {
            width: 4,
            height: 2,
            ..Default::default()
        })
    }

    /// Each picture shows from its own file at its own place, the same one
    /// before and after Discord has it; what isn't a picture shows as a file.
    #[test]
    fn each_picture_shows_from_its_own_file() {
        let folder = tempfile::tempdir().unwrap();
        let [photo, turned, notes, broken] =
            ["a.png", "b.jpg", "c.txt", "d.png"].map(|name| folder.path().join(name));
        png(&photo, 40, 20);
        std::fs::write(&turned, crate::still::tests::phone_photo()).unwrap();
        std::fs::write(&notes, "hi").unwrap();
        std::fs::write(&broken, "not a picture").unwrap();
        let files = [
            file(&photo, "a.png"),
            file(&turned, "b.jpg"),
            file(&notes, "c.txt"),
            file(&broken, "d.png"),
            file(&photo, "renamed.bin"),
        ];
        let mut own = OwnPictures::default();
        own.look("7", &files);
        let size = |at: usize| own.file("7", at).map(|file| file.size);
        assert_eq!(
            [0, 1, 2, 3, 4].map(size),
            [Some((40, 20)), Some((32, 64)), None, None, None],
            "a phone's photo stands upright"
        );

        let shows = picture();
        assert!(own.came("7", 0, Some(shows.clone())));
        assert!(!own.came("7", 2, Some(picture())) && !own.came("8", 0, Some(picture())));
        let mut message = arrived(&[(40, 20), (32, 64), (1, 1), (1, 1), (40, 20)]);
        assert_eq!(own.of(&message, 0), Own::No, "it hasn't arrived");
        own.arrived(&message);
        assert!(matches!(own.of(&message, 0), Own::Whole(same) if Arc::ptr_eq(same, &shows)));
        assert_eq!(own.of(&message, 1), Own::Coming);
        assert_eq!(own.of(&message, 2), Own::No);
        // Discord's links are signed anew: it's the same picture.
        message.attachments[0].preview_url = Some("signed again".into());
        assert!(matches!(own.of(&message, 0), Own::Whole(_)));
        // One that can't be decoded shows as Discord has it.
        assert!(own.came("7", 1, None));
        assert_eq!(own.of(&message, 1), Own::No);
        // A file taken off moves the others.
        message.attachments.remove(0);
        message.attachment_ids.remove(0);
        assert_eq!(own.of(&message, 0), Own::No);
    }

    /// Only the very picture that was sent takes the place of Discord's.
    #[test]
    fn another_picture_never_takes_discords_place() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        png(&path, 40, 20);
        let sent = || {
            let mut own = OwnPictures::default();
            own.look("7", &[file(&path, "a.png")]);
            assert!(own.came("7", 0, Some(picture())));
            own
        };
        let message = arrived(&[(40, 20)]);

        let mut own = sent();
        let turned = arrived(&[(20, 40)]);
        own.arrived(&turned);
        assert_eq!(own.of(&turned, 0), Own::No, "Discord has it on its side");

        let mut own = sent();
        own.arrived(&arrived(&[(40, 20), (40, 20)]));
        assert_eq!(own.of(&message, 0), Own::No, "not the files it had");

        // Discord's plays: the frame shows until it comes.
        let mut own = sent();
        let mut moving = arrived(&[(40, 20)]);
        moving.attachments[0].animated = true;
        own.arrived(&moving);
        assert!(matches!(own.of(&moving, 0), Own::Frame(_)));

        // Sent again, the file is as it was, or looked at anew.
        let mut own = sent();
        own.look("7", &[file(&path, "a.png")]);
        assert!(own.file("7", 0).unwrap().picture.is_some());
        let mut waits = sent();
        png(&path, 41, 200);
        own.look("7", &[file(&path, "a.png")]);
        let again = own.file("7", 0).unwrap();
        assert!(again.picture.is_none() && again.size == (41, 200));
        // Changed while it waited to go: what went may be the new one.
        waits.arrived(&message);
        assert_eq!(waits.of(&message, 0), Own::No);
    }

    /// Nothing holds pixels for good: they go with the row, as any preview.
    #[test]
    fn they_go_once_out_of_view() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        png(&path, 40, 20);
        let mut own = OwnPictures::default();
        let send = |own: &mut OwnPictures, nonce: &str| {
            own.look(nonce, &[file(&path, "a.png")]);
            own.came(nonce, 0, Some(picture()));
        };
        let message = |nonce: &str| Message {
            nonce: Some(nonce.into()),
            ..arrived(&[(40, 20)])
        };
        send(&mut own, "7");
        own.in_view(&HashSet::new(), |_| true);
        own.arrived(&message("7"));
        own.in_view(&HashSet::new(), |_| false);
        assert!(own.file("7", 0).is_some(), "its row isn't laid out yet");
        own.in_view(&HashSet::from(["7"]), |_| false);
        assert!(own.file("7", 0).is_some());
        own.in_view(&HashSet::new(), |_| false);
        assert!(own.file("7", 0).is_none());

        // Never seen, only the newest few stay; those still going all do.
        send(&mut own, "going");
        for nonce in ["1", "2", "3", "4", "5"] {
            send(&mut own, nonce);
            own.arrived(&message(nonce));
        }
        let kept: Vec<_> = own.0.iter().map(|sent| sent.nonce.as_str()).collect();
        assert_eq!(kept, ["going", "3", "4", "5"]);
        own.shelve();
        assert_eq!(own.0.len(), 1);
        let going = own.file("going", 0).unwrap();
        assert!(going.picture.is_none() && !going.asked && going.size == (40, 20));
        own.forget("going");
        assert!(own.0.is_empty());
    }

    /// Its file decodes to the pixels its row shows it at, a photo upright.
    #[test]
    fn a_file_decodes_at_the_size_it_shows() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.jpg");
        std::fs::write(&path, crate::still::tests::phone_photo()).unwrap();
        let picture = decoded(&path, (16, 100)).unwrap();
        assert_eq!((picture.width, picture.height), (16, 32));
        assert!(decoded(&folder.path().join("gone.png"), (16, 100)).is_none());
    }
}
