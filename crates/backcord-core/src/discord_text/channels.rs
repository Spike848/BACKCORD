//! The open channel and those open lately, and who is typing in them.

use super::*;
use std::{collections::VecDeque, sync::Mutex};

/// Decoded previews shared by all recent channels. Active rows hold their
/// own handles; closing a channel leaves only this bounded cache owning pixels.
#[derive(Default)]
pub(super) struct PreviewCache {
    /// The one used last at the end, each with when it was.
    pictures: VecDeque<(String, Arc<Picture>, Instant)>,
    bytes: usize,
    /// Data Saver was on as it was last used: those kept are its lighter
    /// copies, some of them.
    saving: bool,
}

/// What the cache takes with previews at one pixel per pixel shown.
const PREVIEW_CACHE_BYTES: usize = 8 * 1024 * 1024;
/// The most it takes, however sharp the display.
const MOST_PREVIEW_CACHE_BYTES: usize = 48 * 1024 * 1024;

/// What the cache takes with previews asked for at `scale`, as
/// [`backcord_discord::message::picture_scale`] gives it: at twice the size
/// each takes four times the bytes, and the cache would hold a quarter as
/// many. On a display sharper than one to one it takes twice that again, as
/// a few photos would fill it, and scrolling back would decode each anew.
fn preview_cache_bytes(scale: f64) -> usize {
    if scale <= 1.0 {
        return PREVIEW_CACHE_BYTES;
    }
    ((PREVIEW_CACHE_BYTES as f64 * scale * scale * 2.0) as usize).min(MOST_PREVIEW_CACHE_BYTES)
}

pub(super) type SharedPreviews = Arc<Mutex<PreviewCache>>;

impl PreviewCache {
    /// Lets go of Data Saver's lighter copies once it's off, so the whole
    /// ones come.
    fn follow_saver(&mut self) {
        let saving = crate::data_saver::on();
        if std::mem::replace(&mut self.saving, saving) && !saving {
            self.pictures.clear();
            self.bytes = 0;
        }
    }

    pub(super) fn get(&mut self, url: &str) -> Option<Arc<Picture>> {
        self.follow_saver();
        let index = self.pictures.iter().position(|(key, ..)| key == url)?;
        let mut kept = self.pictures.remove(index).unwrap();
        // One whose file was cleared would show its first frame alone.
        if kept.1.stuck() {
            self.bytes -= kept.1.bytes();
            return None;
        }
        let picture = kept.1.clone();
        kept.2 = Instant::now();
        self.pictures.push_back(kept);
        Some(picture)
    }

    /// Keeps the preview at `url`, which came whole.
    pub(super) fn insert(&mut self, url: String, picture: Arc<Picture>) {
        self.follow_saver();
        self.keep(url, picture);
    }

    /// Keeps Data Saver's lighter copy of the preview at `url`, unless it's
    /// off by now: it would show in the whole one's place from then on.
    pub(super) fn insert_light(&mut self, url: String, picture: Arc<Picture>) {
        self.follow_saver();
        if self.saving {
            self.keep(url, picture);
        }
    }

    fn keep(&mut self, url: String, picture: Arc<Picture>) {
        if let Some(index) = self.pictures.iter().position(|(key, ..)| key == &url) {
            self.bytes -= self.pictures.remove(index).unwrap().1.bytes();
        }
        let bytes = picture.bytes();
        let most = preview_cache_bytes(backcord_discord::message::picture_scale());
        if picture.rgba.len() > most {
            return;
        }
        // One whose file alone takes more, as it isn't on the disk, is kept
        // by itself: it would download again.
        while self.bytes + bytes > most
            && let Some((_, oldest, _)) = self.pictures.pop_front()
        {
            self.bytes -= oldest.bytes();
        }
        self.bytes += bytes;
        self.pictures.push_back((url, picture, Instant::now()));
    }

    /// Lets go of the previews nothing used for `unused` by `now`: they come
    /// from the disk again. One whose file isn't there stays, as it would
    /// download again.
    fn rest(&mut self, now: Instant, unused: Duration) {
        let bytes = &mut self.bytes;
        self.pictures.retain(|(_, picture, used)| {
            let stays = now.saturating_duration_since(*used) < unused
                || picture.bytes() > picture.rgba.len();
            if !stays {
                *bytes -= picture.bytes();
            }
            stays
        });
    }
}

/// The open channel and those open lately, kept so going back to one shows
/// it at once. Closed channels follow live events too, and the latest page
/// loads again when one opens, for what they missed.
#[derive(Default)]
pub struct Channels {
    pub(super) open: Option<OpenChannel>,
    /// A thread shown beside the open channel, kept as live as it.
    pub(super) aside: Option<OpenChannel>,
    /// Newest last.
    pub(super) recent: Vec<OpenChannel>,
    pub(super) previews: SharedPreviews,
    /// Who is typing in each channel, by user id, with their name and until when.
    /// Who types, by room: each one's name, until when, and custom typing
    /// indicator.
    pub(super) typing: HashMap<String, HashMap<String, Typist>>,
    /// Who was last said to type in each room, and the one's indicator.
    pub(super) typing_told: HashMap<String, (Vec<String>, Option<crate::chat::TypingStyle>)>,
    /// Where this account last told Discord it's typing, and when.
    pub(super) typed: Option<(String, Instant)>,
    /// Counts member searches, so one typed over before it went is dropped.
    pub(super) searches: Arc<std::sync::atomic::AtomicU64>,
    /// Each room's draft, kept on disk.
    pub(super) drafts: super::drafts::Drafts,
    /// The messages waiting to be sent, kept on disk.
    pub(super) waiting: super::waiting::Keeper,
    /// Search on This PC's looks through the messages kept on disk.
    pub(super) kept: Arc<super::kept_search::Kept>,
}

/// How long after a channel closed what it held goes back to the system.
const CLOSED_SETTLES: Duration = Duration::from_secs(30);

/// How long a member search waits for more typing before it goes to Discord.
pub(super) const SEARCH_PAUSE: Duration = Duration::from_millis(300);

impl Channels {
    /// What the channels kept take: their messages as Discord sent them, and
    /// the previews.
    pub(super) fn held(&self) -> Vec<crate::held::Row> {
        use crate::held::Row;
        let (mut bytes, mut count, mut channels) = (0, 0, 0);
        for channel in self.open.iter().chain(&self.aside).chain(&self.recent) {
            channels += 1;
            for run in std::iter::once(&channel.shown).chain(&channel.latest) {
                let (of_run, messages) = run.held();
                bytes += of_run;
                count += messages;
            }
        }
        let (previews, pictures) = {
            let previews = self
                .previews
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (previews.bytes, previews.pictures.len())
        };
        vec![
            Row::new("Chat", "Messages of the channels kept", bytes, count),
            Row {
                bytes: None,
                ..Row::new("Chat", "Channels kept", 0, channels)
            },
            Row::new("Pictures", "Previews of files", previews as u64, pictures).part(),
        ]
    }

    /// Lets go of the previews no row used for `unused`. The rows of the open
    /// channels hold their own.
    pub(super) fn rest_previews(&self, unused: Duration) {
        self.previews
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .rest(Instant::now(), unused);
    }

    /// Forgets who stopped typing in `room`, and says who still is, when
    /// that's not what was said last: Discord says every few seconds that
    /// someone goes on typing, and each word of it has the window made again.
    pub(super) fn typing_changed(&mut self, room: &str, events: &UnboundedSender<Event>) {
        let now = Instant::now();
        let mut names = Vec::new();
        let mut style = None;
        if let Some(typing) = self.typing.get_mut(room) {
            typing.retain(|_, typist| typist.until > now);
            names = typing.values().map(|typist| typist.name.clone()).collect();
            names.sort();
            // A custom typing indicator shows while its owner types alone,
            // as Discord's client shows it.
            if let [(_, typist)] = typing.iter().collect::<Vec<_>>().as_slice() {
                style.clone_from(&typist.style);
            }
            if typing.is_empty() {
                self.typing.remove(room);
            }
        }
        let now = (names, style);
        let same = match self.typing_told.get(room) {
            Some(told) => *told == now,
            None => now.0.is_empty(),
        };
        if same {
            return;
        }
        if now.0.is_empty() {
            self.typing_told.remove(room);
        } else {
            self.typing_told.insert(room.to_owned(), now.clone());
        }
        let (names, style) = now;
        let _ = events.send(Event::Typing {
            room: room.to_owned(),
            names,
            style,
        });
    }

    pub(super) fn close(&mut self) {
        let channel = self.open.take();
        self.keep(channel);
    }

    /// Stops showing the thread beside the open channel.
    pub(super) fn close_aside(&mut self) {
        let channel = self.aside.take();
        self.keep(channel);
    }

    /// Keeps a channel that closed among the recent ones.
    fn keep(&mut self, channel: Option<OpenChannel>) {
        if let Some(mut channel) = channel {
            channel.shelve();
            self.recent.push(channel);
            self.let_go();
            // Its previews and rows went: Windows' heap would keep their
            // pages. At most once in that while, and only as channels close.
            crate::memory::free_unused(CLOSED_SETTLES);
        }
    }

    /// Lets the oldest channels beyond [`KEPT_CHANNELS`] go, but none with a
    /// message still going or that failed, which would go with it.
    fn let_go(&mut self) {
        while self.recent.len() > KEPT_CHANNELS
            && let Some(oldest) = self
                .recent
                .iter()
                .position(|channel| channel.pending.is_empty())
        {
            let mut gone = self.recent.remove(oldest);
            save(gone.take_changes());
        }
        let aged = self.recent.len().saturating_sub(FULL_CHANNELS);
        for channel in &mut self.recent[..aged] {
            channel.trim(AGED_MESSAGES);
        }
    }

    /// `room`'s channel, to send in, kept from now on if it wasn't, though
    /// it doesn't show; none for a room that isn't Discord's.
    pub(super) fn sending_in(&mut self, discord: &Discord, room: &str) -> Option<&mut OpenChannel> {
        if self.get_mut(room).is_none() {
            let (previews, sends) = (self.previews.clone(), self.waiting.sends());
            let kept = OpenChannel::kept(discord, room, previews, sends)?;
            self.let_go();
            self.recent.push(kept);
        }
        self.get_mut(room)
    }

    /// Every message not sent yet, wherever it was written.
    pub(super) fn unsent(&self, discord: &Discord) -> Vec<crate::chat::UnsentMessage> {
        self.open
            .iter()
            .chain(&self.aside)
            .chain(&self.recent)
            .flat_map(|channel| channel.unsent(discord))
            .collect()
    }

    /// Applies a live event to the closed channels. Each keeps only its
    /// newest messages, as on closing; a busy one would otherwise grow for
    /// the whole session.
    pub(super) fn follow(&mut self, event: &Live) {
        let aged = self.recent.len().saturating_sub(FULL_CHANNELS);
        for (at, kept) in self.recent.iter_mut().enumerate() {
            if kept.live(event) {
                kept.trim(if at < aged {
                    AGED_MESSAGES
                } else {
                    KEPT_MESSAGES
                });
            }
        }
    }

    /// Every channel kept: the open one, the thread beside it and the
    /// recent ones.
    pub(super) fn every_mut(&mut self) -> impl Iterator<Item = &mut OpenChannel> {
        self.open
            .iter_mut()
            .chain(&mut self.aside)
            .chain(&mut self.recent)
    }

    /// Live events went by without them, so every channel loads its latest
    /// page again when it next opens.
    pub(super) fn missed(&mut self) {
        self.every_mut().for_each(OpenChannel::missed);
    }

    /// The newest messages of every channel that changed, to put on disk.
    pub(super) fn take_changes(&mut self) -> Vec<(String, Vec<Message>)> {
        self.every_mut()
            .filter_map(OpenChannel::take_changes)
            .collect()
    }

    /// Whether a channel changed since it was last put on disk.
    pub(super) fn unsaved(&self) -> bool {
        self.open
            .iter()
            .chain(&self.aside)
            .chain(&self.recent)
            .any(OpenChannel::unsaved)
    }

    /// Puts the newest messages of the channels that changed on disk.
    pub(super) fn save(&mut self) {
        for changed in self.take_changes() {
            save(Some(changed));
        }
    }

    pub(super) fn reopen(&mut self, room: &str) -> Option<OpenChannel> {
        let index = self
            .recent
            .iter()
            .position(|channel| channel.room == room)?;
        Some(self.recent.remove(index))
    }

    pub(super) fn get_mut(&mut self, room: &str) -> Option<&mut OpenChannel> {
        self.every_mut().find(|channel| channel.room == room)
    }

    /// The open channel, or the thread beside it, if it's `room`.
    pub(super) fn shown_mut(&mut self, room: &str) -> Option<&mut OpenChannel> {
        self.open
            .iter_mut()
            .chain(&mut self.aside)
            .find(|channel| channel.room == room)
    }

    /// Whether `room` is on screen: the open channel or the thread beside it.
    pub(super) fn is_open(&self, room: &str) -> bool {
        self.open
            .iter()
            .chain(&self.aside)
            .any(|channel| channel.room == room)
    }
}

/// Writes a channel's messages to disk, off the async threads.
pub(super) fn save(saved: Option<(String, Vec<Message>)>) {
    if let Some((channel, messages)) = saved {
        tokio::task::spawn_blocking(move || {
            backcord_discord::cache::save_messages(&channel, messages);
        });
    }
}

/// Someone typing in a room: their name, until when it lasts, and their
/// custom typing indicator, if they have one.
pub(super) struct Typist {
    pub name: String,
    pub until: Instant,
    pub style: Option<crate::chat::TypingStyle>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(bytes: usize) -> Arc<Picture> {
        Arc::new(Picture {
            rgba: crate::chat::Pixels::new(0, 0, vec![0; bytes]),
            ..Default::default()
        })
    }

    /// Someone who goes on typing was said to again and again, and each
    /// time the window was made again.
    #[test]
    fn who_types_is_said_once_until_it_changes() {
        let (events, mut said) = tokio::sync::mpsc::unbounded_channel();
        let mut channels = Channels::default();
        let mut typing = |typist: Option<(&str, Duration)>| {
            if let Some((name, left)) = typist {
                let typist = Typist {
                    name: name.into(),
                    until: Instant::now() + left,
                    style: None,
                };
                let room = channels.typing.entry("room".into()).or_default();
                room.insert(name.into(), typist);
            }
            channels.typing_changed("room", &events);
            match said.try_recv() {
                Ok(Event::Typing { names, .. }) => Some(names),
                _ => None,
            }
        };
        let long = Duration::from_secs(60);
        assert_eq!(typing(None), None, "nobody did");
        assert_eq!(typing(Some(("Ann", long))), Some(vec!["Ann".into()]));
        assert_eq!(typing(Some(("Ann", long))), None, "she goes on");
        let both = Some(vec!["Ann".into(), "Bob".into()]);
        assert_eq!(typing(Some(("Bob", long))), both);
        assert_eq!(typing(None), None, "both still do");
        let bob = Some(vec!["Bob".into()]);
        assert_eq!(typing(Some(("Ann", Duration::ZERO))), bob);
        assert_eq!(typing(Some(("Bob", Duration::ZERO))), Some(Vec::new()));
        assert_eq!(typing(None), None);
        // Typing again after that is said again.
        assert_eq!(typing(Some(("Ann", long))), Some(vec!["Ann".into()]));
    }

    #[test]
    fn the_preview_cache_grows_with_the_previews_up_to_its_most() {
        assert_eq!(preview_cache_bytes(1.0), PREVIEW_CACHE_BYTES);
        assert_eq!(preview_cache_bytes(1.5), PREVIEW_CACHE_BYTES * 9 / 2);
        assert_eq!(preview_cache_bytes(2.0), MOST_PREVIEW_CACHE_BYTES);
    }

    #[test]
    fn previews_evict_by_bytes_and_recent_use_without_invalidating_visible_handles() {
        let mut cache = PreviewCache::default();
        let first = picture(PREVIEW_CACHE_BYTES / 2);
        let weak = Arc::downgrade(&first);
        cache.insert("first".into(), first.clone());
        cache.insert("second".into(), picture(PREVIEW_CACHE_BYTES / 2));
        assert!(Arc::ptr_eq(&first, &cache.get("first").unwrap()));
        cache.insert("third".into(), picture(PREVIEW_CACHE_BYTES / 2));
        assert!(
            cache.get("second").is_none(),
            "least recently used leaves first"
        );
        cache.insert("fourth".into(), picture(PREVIEW_CACHE_BYTES / 2));
        assert!(cache.get("first").is_none());
        assert!(
            weak.upgrade().is_some(),
            "a visible row still owns its handle"
        );
        drop(first);
        assert!(
            weak.upgrade().is_none(),
            "eviction releases the cache's ownership"
        );
        assert_eq!(cache.bytes, PREVIEW_CACHE_BYTES);
        cache.insert("third".into(), picture(64));
        assert_eq!(cache.bytes, PREVIEW_CACHE_BYTES / 2 + 64);
        cache.insert("oversized".into(), picture(PREVIEW_CACHE_BYTES + 1));
        assert!(cache.get("oversized").is_none());
        assert_eq!(cache.bytes, PREVIEW_CACHE_BYTES / 2 + 64);
    }

    #[test]
    fn previews_unused_for_an_hour_go_unless_they_would_download_again() {
        const HOUR: Duration = Duration::from_secs(60 * 60);
        let gif = include_bytes!("../../../../testing/fixtures/gifs/hello.gif");
        let moving = Arc::new(crate::chat::decode_picture(gif, 60, 45).unwrap());
        assert!(moving.bytes() > moving.rgba.len(), "its file is in memory");
        let mut cache = PreviewCache::default();
        let shown = picture(64);
        cache.insert("shown".into(), shown.clone());
        cache.insert("moving".into(), moving.clone());
        let now = Instant::now();
        cache.rest(now + HOUR - Duration::from_secs(60), HOUR);
        assert_eq!(cache.pictures.len(), 2, "not an hour yet");
        cache.rest(now + HOUR, HOUR);
        assert!(cache.get("shown").is_none());
        assert_eq!(shown.rgba.len(), 64, "its row's own handle stays");
        assert!(cache.get("moving").is_some());
        assert_eq!(cache.bytes, moving.bytes());
    }

    #[test]
    fn data_savers_lighter_copies_go_as_it_goes_off() {
        let mut cache = PreviewCache::default();
        cache.insert("whole".into(), picture(64));
        crate::data_saver::set(true);
        assert!(cache.get("whole").is_some(), "one had already still shows");
        cache.insert_light("light".into(), picture(64));
        assert!(cache.get("light").is_some());
        crate::data_saver::set(false);
        assert!(cache.get("light").is_none());
        assert_eq!(cache.bytes, 0);
        cache.insert_light("late".into(), picture(64));
        assert!(
            cache.get("late").is_none(),
            "one that came after isn't kept"
        );
        cache.insert("late".into(), picture(64));
        assert!(cache.get("late").is_some(), "the whole one is");
    }

    /// A GIF whose file is in memory, not on the disk, counts with it.
    #[test]
    fn a_previews_file_in_memory_counts_too() {
        // Bytes past a GIF's end are no part of its picture.
        let mut gif = include_bytes!("../../../../testing/fixtures/gifs/hello.gif").to_vec();
        gif.resize(PREVIEW_CACHE_BYTES, 0);
        let moving = Arc::new(crate::chat::decode_picture(&gif, 60, 45).unwrap());
        assert!(moving.animation.is_some() && moving.bytes() > PREVIEW_CACHE_BYTES);
        let mut cache = PreviewCache::default();
        cache.insert("still".into(), picture(64));
        cache.insert("moving".into(), moving.clone());
        assert!(cache.get("still").is_none(), "no room beside it");
        assert!(cache.get("moving").is_some());
        assert_eq!(cache.bytes, moving.bytes());
        cache.insert("still".into(), picture(64));
        assert_eq!(cache.bytes, 64);
    }
}
