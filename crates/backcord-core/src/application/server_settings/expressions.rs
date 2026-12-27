//! Emoji and Stickers, as Discord's server settings have them: the
//! server's emoji, static and animated, each renamed or deleted at once,
//! and its stickers in boost levels' slots; a new one comes from a file
//! chosen, with no editor. Members with Manage Expressions may change
//! every one, those with Create Expressions only their own.

use super::*;
use crate::chat::{
    EmojiAction, GuildSettings, PickedPicture, Picture, Pixels, ServerEmoji, ServerSticker,
    StickerAction, StickerForm,
};
use crate::emoji_studio::{EmojiSource, Framing};

/// Each kind's emoji slots without boosts, and with `MORE_EMOJI`.
pub const EMOJI_SLOTS: usize = 50;
const MORE_EMOJI_SLOTS: usize = 200;
/// The slots by boost level when Discord doesn't send `premium_features`.
const LEVEL_EMOJI_SLOTS: [usize; 4] = [50, 100, 150, 250];
pub const EMOJI_NAME_LIMIT: usize = 32;

/// Sticker slots up to each boost level, and level 3's with
/// `MORE_STICKERS`; the boosts each level takes.
pub const STICKER_SLOTS: [usize; 4] = [5, 15, 30, 60];
const MORE_STICKER_SLOTS: usize = 120;
pub const LEVEL_BOOSTS: [u32; 4] = [0, 2, 7, 14];
pub const STICKER_NAME_LIMIT: usize = 30;
pub const STICKER_DESCRIPTION_LIMIT: usize = 100;
/// Discord's API takes up to 200 characters of related emoji.
const STICKER_TAGS_LIMIT: usize = 200;

const NO_SLOTS: &str = "This server does not have any open emoji slots!";

/// Something done on Emoji. Upload Emoji chooses a file, which
/// [`Action::PickServerPicture`] reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmojiInput {
    Rename {
        id: String,
        name: String,
    },
    /// Takes the emoji off the list; it goes from Discord a few seconds
    /// later, so [`EmojiInput::Undo`] can put it back till then.
    Delete(String),
    Undo,
    /// The seconds are over for the one deleted then
    /// ([`HeldDelete::since`]).
    DeleteHeld(u64),
    /// The new emoji's name, as typed.
    Name(String),
    /// Emoji Studio: the picture dragged, by thousandths of the square shown
    /// across and down.
    Pan(i32, i32),
    /// Emoji Studio's zoom, in thousandths (1000 fits the picture's smaller
    /// side), and zoomed in or out by that many.
    Zoom(u32),
    ZoomBy(i32),
    /// Emoji Studio's Rotate, a quarter turn clockwise, and Flip.
    Rotate,
    Flip,
    /// Emoji Studio's Reset: the picture as it was chosen.
    Reset,
    Finish,
    Cancel,
}

/// Something done on Stickers. Upload Sticker opens the form, whose file
/// [`Action::PickServerPicture`] reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StickerInput {
    Upload,
    Edit(String),
    Name(String),
    Tags(String),
    Description(String),
    Save,
    Cancel,
    /// Deleted, put back and gone for good as an emoji is.
    Delete(String),
    Undo,
    DeleteHeld(u64),
}

/// An emoji or a sticker just deleted: off its list, and not deleted on
/// Discord until a few seconds pass, another is deleted, or the page is
/// left.
#[derive(Clone, Debug)]
pub struct HeldDelete<T> {
    pub item: T,
    /// Its place in the list.
    at: usize,
    /// When it was deleted, in Unix milliseconds, which tells its seconds
    /// from an earlier one's.
    pub since: u64,
}

impl<T> HeldDelete<T> {
    /// Takes the one `chosen` out of `list`.
    fn take(list: &mut Vec<T>, chosen: impl Fn(&T) -> bool) -> Option<Self> {
        let at = list.iter().position(chosen)?;
        Some(Self {
            item: list.remove(at),
            at,
            since: crate::clock::now_ms(),
        })
    }

    fn put_back(self, list: &mut Vec<T>) {
        list.insert(self.at.min(list.len()), self.item);
    }

    /// Keeps what's held out of a `list` Discord sent, and holds nothing
    /// once it's gone from there too.
    fn keep_out(held: &mut Option<Self>, list: &mut Vec<T>, same: impl Fn(&T, &T) -> bool) {
        let Some(waiting) = held else {
            return;
        };
        let at = list.iter().position(|item| same(item, &waiting.item));
        if let Some(at) = at {
            waiting.item = list.remove(at);
            waiting.at = at;
        } else {
            *held = None;
        }
    }
}

/// A new emoji, as its dialog has it.
#[derive(Clone, Debug, Default)]
pub struct EmojiUpload {
    pub picture: Option<PickedPicture>,
    /// How Emoji Studio cuts `picture`'s source.
    pub framing: Framing,
    pub name: String,
    pub saving: bool,
    pub error: Option<String>,
}

impl EmojiUpload {
    pub fn animated(&self) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|picture| picture.mime == "image/gif")
    }

    /// Emoji Studio's picture to cut, with what the dialog shows of it.
    pub fn source(&self) -> Option<&EmojiSource> {
        self.picture.as_ref()?.studio.as_deref()
    }

    /// Changes how the picture is cut and cuts it again for the preview.
    fn reframe(&mut self, change: impl FnOnce(&EmojiSource, Framing) -> Framing) {
        let Some(picture) = self.picture.as_mut() else {
            return;
        };
        let Some(source) = picture.studio.clone() else {
            return;
        };
        let framing = change(&source, self.framing);
        if framing == self.framing {
            return;
        }
        self.framing = framing;
        let cut = source.cut(&framing);
        picture.preview = Arc::new(Picture {
            width: cut.width(),
            height: cut.height(),
            rgba: Pixels::new(cut.width(), cut.height(), cut.into_raw()),
            animation: None,
        });
    }

    /// The zoom, 0 to 100 along its range, for the slider.
    pub fn zoom_percent(&self) -> u32 {
        let Some(source) = self.source() else {
            return 0;
        };
        let least = source.min_zoom();
        let span = (crate::emoji_studio::MAX_ZOOM - least).max(f32::EPSILON);
        (((self.framing.zoom - least) / span) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32
    }
}

/// Emoji, as Discord sent them.
#[derive(Clone, Debug)]
pub struct EmojiPage {
    /// In Discord's order, oldest first.
    pub emojis: Vec<ServerEmoji>,
    pub settings: GuildSettings,
    pub upload: Option<EmojiUpload>,
    /// The emoji deleted last, while Undo can put it back.
    pub held: Option<HeldDelete<ServerEmoji>>,
    /// Requests sent whose answers haven't come: the list waits for the
    /// last, so one answer doesn't undo another's change.
    pending: usize,
    /// The list Discord sent last, to go back to when it refuses a change
    /// and sends no list with it.
    known: Vec<ServerEmoji>,
    /// `known` lacks a change that went through, whose list didn't come.
    stale: bool,
    /// The list alone is being asked for, as `stale` had it.
    asking: bool,
    /// The snapshot's emoji when the list came: a new list means
    /// GUILD_EMOJIS_UPDATE, and the page asks again, as Discord's does.
    #[cfg(feature = "discord")]
    pub(super) seen: Option<Arc<Vec<backcord_discord::ready::Emoji>>>,
}

impl EmojiPage {
    pub fn new(emojis: Vec<ServerEmoji>, settings: GuildSettings) -> Self {
        Self {
            known: emojis.clone(),
            emojis,
            settings,
            upload: None,
            held: None,
            pending: 0,
            stale: false,
            asking: false,
            #[cfg(feature = "discord")]
            seen: None,
        }
    }

    /// Each kind's slots, as Discord's client counts them.
    pub fn slots(&self) -> usize {
        let base = if self.settings.has("MORE_EMOJI") {
            MORE_EMOJI_SLOTS
        } else {
            EMOJI_SLOTS
        };
        let boosted = match self.settings.extra_emoji_slots {
            Some(extra) => EMOJI_SLOTS + usize::from(extra),
            None => LEVEL_EMOJI_SLOTS[usize::from(self.settings.premium_tier.min(3))],
        };
        base.max(boosted)
    }

    /// How many of a kind the server has, one held to be deleted too:
    /// Discord still counts it.
    pub fn count(&self, animated: bool) -> usize {
        self.emojis
            .iter()
            .chain(self.held.as_ref().map(|held| &held.item))
            .filter(|emoji| emoji.animated == animated)
            .count()
    }

    pub fn free(&self, animated: bool) -> usize {
        self.slots().saturating_sub(self.count(animated))
    }

    /// No answer can come any more: an upload's dialog stays, saying so.
    /// An emoji held to be deleted is back in the list. Whether something
    /// else than the upload was waited for, which the page says.
    pub(super) fn stopped(&mut self) -> bool {
        let mut waited = std::mem::take(&mut self.pending) > 0;
        // What was asked may have gone through.
        self.stale |= waited;
        self.asking = false;
        if let Some(held) = self.held.take() {
            held.put_back(&mut self.emojis);
            waited = true;
        }
        match self.upload.as_mut().filter(|upload| upload.saving) {
            Some(upload) => {
                upload.saving = false;
                upload.error = Some(STOPPED.to_owned());
                false
            }
            None => waited,
        }
    }

    /// Discord answered a request, with the list as it then stood or
    /// without, `refused` or not. The page shows the last list once no
    /// answer is to come, so a change refused goes back: no event comes for
    /// it. Whether the list is to be asked for again: a change went through
    /// that no list has yet, and nothing goes back meanwhile.
    fn answered(&mut self, refused: bool, emojis: Option<Vec<ServerEmoji>>) -> bool {
        self.pending = self.pending.saturating_sub(1);
        // Asked with nothing else on its way, so the first answer is its.
        let asked = std::mem::take(&mut self.asking);
        match emojis {
            Some(emojis) => {
                self.known = emojis;
                self.stale = false;
            }
            None => self.stale |= !refused,
        }
        if self.pending > 0 {
            return false;
        }
        if self.stale {
            // Once: with no list again, the next change asks.
            self.asking = !asked;
            self.pending += usize::from(self.asking);
            return self.asking;
        }
        let mut emojis = self.known.clone();
        HeldDelete::keep_out(&mut self.held, &mut emojis, |a, b| a.id == b.id);
        self.emojis = emojis;
        false
    }
}

/// An emoji's name as Discord's client makes it: only letters, digits and
/// `_`, at most 32, and at least 2, padded with `_`.
pub fn emoji_name(name: &str) -> String {
    let mut name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(EMOJI_NAME_LIMIT)
        .collect();
    while name.len() < 2 {
        name.push('_');
    }
    name
}

/// A sticker's form, while it's open.
#[derive(Clone, Debug, Default)]
pub struct StickerDraft {
    /// The sticker edited; none for a new one.
    pub editing: Option<String>,
    pub form: StickerForm,
    pub file: Option<PickedPicture>,
    /// The chosen file's name.
    pub file_name: String,
    pub saving: bool,
    pub error: Option<String>,
}

impl StickerDraft {
    /// Whether it may be sent, as Discord's form decides: a name of 2 to
    /// 30, a related emoji, a description empty or of 2 to 100, and a file
    /// for a new one.
    pub fn ready(&self) -> bool {
        let form = &self.form;
        let name = form.name.trim().chars().count();
        let description = form.description.trim().chars().count();
        !self.saving
            && (2..=STICKER_NAME_LIMIT).contains(&name)
            && !form.tags.trim().is_empty()
            && (description == 0 || (2..=STICKER_DESCRIPTION_LIMIT).contains(&description))
            && (self.editing.is_some() || self.file.is_some())
    }
}

/// Stickers, as Discord sent them.
#[derive(Clone, Debug)]
pub struct StickersPage {
    /// In Discord's order, which fills the levels' slots.
    pub stickers: Vec<ServerSticker>,
    pub settings: GuildSettings,
    pub draft: Option<StickerDraft>,
    /// The sticker deleted last, while Undo can put it back.
    pub held: Option<HeldDelete<ServerSticker>>,
    pending: usize,
    /// As `EmojiPage`'s.
    known: Vec<ServerSticker>,
    stale: bool,
    asking: bool,
}

/// A boost level's card on Stickers: the stickers in its slots, how many
/// it has, and whether the server's level unlocks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickerCard<'a> {
    pub level: usize,
    pub stickers: &'a [ServerSticker],
    pub slots: usize,
    pub unlocked: bool,
    /// The next sticker goes here.
    pub next: bool,
}

impl StickersPage {
    pub fn new(stickers: Vec<ServerSticker>, settings: GuildSettings) -> Self {
        Self {
            known: stickers.clone(),
            stickers,
            settings,
            draft: None,
            held: None,
            pending: 0,
            stale: false,
            asking: false,
        }
    }

    /// The server's boost level, which `MORE_STICKERS` takes to 3.
    pub fn level(&self) -> usize {
        if self.settings.has("MORE_STICKERS") {
            3
        } else {
            usize::from(self.settings.premium_tier.min(3))
        }
    }

    /// The slots up to `level`.
    pub fn up_to(&self, level: usize) -> usize {
        if level == 3 && self.settings.has("MORE_STICKERS") {
            MORE_STICKER_SLOTS
        } else {
            STICKER_SLOTS[level]
        }
    }

    pub fn slots(&self) -> usize {
        self.up_to(self.level())
    }

    /// The slots the next boost level adds, none at the last.
    pub fn next_slots(&self) -> Option<usize> {
        let level = self.level();
        (level < 3).then(|| self.up_to(level + 1) - self.up_to(level))
    }

    /// Whether no slot is left; one held to be deleted keeps its own.
    pub fn full(&self) -> bool {
        self.stickers.len() + usize::from(self.held.is_some()) >= self.slots()
    }

    /// Discord's four cards, Free Slots and Levels 1 to 3, each holding the
    /// stickers in its slots by their place in the list.
    pub fn cards(&self) -> Vec<StickerCard<'_>> {
        let level = self.level();
        let count = self.stickers.len();
        (0..4)
            .map(|card| {
                let start = if card == 0 { 0 } else { self.up_to(card - 1) };
                let end = self.up_to(card);
                let unlocked = card <= level;
                StickerCard {
                    level: card,
                    stickers: &self.stickers[start.min(count)..end.min(count)],
                    slots: end - start,
                    unlocked,
                    next: unlocked && (start..end).contains(&count),
                }
            })
            .collect()
    }

    /// Whether the open form holds something not saved, which isn't being
    /// saved either.
    pub(super) fn edited(&self) -> bool {
        let Some(draft) = self.draft.as_ref().filter(|draft| !draft.saving) else {
            return false;
        };
        match &draft.editing {
            Some(id) => !self
                .stickers
                .iter()
                .any(|sticker| sticker.id == *id && sticker.form == draft.form),
            None => draft.file.is_some() || draft.form != StickerForm::default(),
        }
    }

    /// A field of the open form, as typed, cut to its field's length.
    fn write(&mut self, field: fn(&mut StickerForm) -> &mut String, text: String, limit: usize) {
        if let Some(draft) = self.draft.as_mut().filter(|draft| !draft.saving) {
            *field(&mut draft.form) = text.chars().take(limit).collect();
        }
    }

    /// As `EmojiPage::stopped`, for a sticker's form.
    pub(super) fn stopped(&mut self) -> bool {
        let mut waited = std::mem::take(&mut self.pending) > 0;
        self.stale |= waited;
        self.asking = false;
        if let Some(held) = self.held.take() {
            held.put_back(&mut self.stickers);
            waited = true;
        }
        match self.draft.as_mut().filter(|draft| draft.saving) {
            Some(draft) => {
                draft.saving = false;
                draft.error = Some(STOPPED.to_owned());
                false
            }
            None => waited,
        }
    }

    /// As `EmojiPage::answered`.
    fn answered(&mut self, refused: bool, stickers: Option<Vec<ServerSticker>>) -> bool {
        self.pending = self.pending.saturating_sub(1);
        let asked = std::mem::take(&mut self.asking);
        match stickers {
            Some(stickers) => self.know(stickers),
            None => self.stale |= !refused,
        }
        if self.pending > 0 {
            return false;
        }
        if self.stale {
            self.asking = !asked;
            self.pending += usize::from(self.asking);
            return self.asking;
        }
        self.show_known();
        false
    }

    /// A new list, shown at once.
    pub(super) fn follow(&mut self, stickers: Vec<ServerSticker>) {
        self.know(stickers);
        self.show_known();
    }

    fn show_known(&mut self) {
        let mut stickers = self.known.clone();
        HeldDelete::keep_out(&mut self.held, &mut stickers, |a, b| a.id == b.id);
        self.stickers = stickers;
    }

    /// Notes a new list, keeping who uploaded each sticker it already knew:
    /// GUILD_STICKERS_UPDATE doesn't say.
    fn know(&mut self, mut stickers: Vec<ServerSticker>) {
        for sticker in stickers
            .iter_mut()
            .filter(|sticker| sticker.user_id.is_none())
        {
            let known = self
                .stickers
                .iter()
                .chain(self.held.as_ref().map(|held| &held.item))
                .chain(&self.known)
                .find(|known| known.id == sticker.id);
            if let Some(known) = known {
                sticker.user_id = known.user_id.clone();
                sticker.user = known.user.clone();
            }
        }
        self.known = stickers;
        self.stale = false;
    }
}

/// Whether this account may change an emoji or sticker uploaded by
/// `uploader`: any with Manage Expressions, its own with Create
/// Expressions.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExpressionRules<'a> {
    pub manage: bool,
    pub create: bool,
    pub me: Option<&'a str>,
}

impl ExpressionRules<'_> {
    pub fn may_change(&self, uploader: Option<&str>) -> bool {
        self.manage || (self.create && uploader.is_some() && uploader == self.me)
    }
}

impl Application {
    /// What this account may do on a server's Emoji and Stickers.
    pub fn expression_rules(&self, server: &str) -> ExpressionRules<'_> {
        ExpressionRules {
            manage: self.may(server, Permission::ManageExpressions),
            create: self.may(server, Permission::CreateExpressions),
            me: self.state.discord_user.as_deref(),
        }
    }

    /// Something done on Emoji.
    pub(in crate::application) fn emoji_input(&mut self, input: EmojiInput) -> Vec<Effect> {
        let Some(server) = self.settings_server() else {
            return vec![];
        };
        // A new change puts away why the last was refused.
        if matches!(
            input,
            EmojiInput::Rename { .. } | EmojiInput::Delete(_) | EmojiInput::Finish
        ) && let Some(settings) = &mut self.state.server_settings
        {
            settings.error = None;
        }
        let owners = |page: &EmojiPage, id: &str| {
            page.emojis
                .iter()
                .find(|emoji| emoji.id == id)
                .map(|emoji| emoji.user.as_ref().map(|user| user.id.clone()))
        };
        let rules = self.expression_rules(&server);
        let (manage, create, me) = (rules.manage, rules.create, rules.me.map(str::to_owned));
        let may = |owner: Option<Option<String>>| {
            let rules = ExpressionRules {
                manage,
                create,
                me: me.as_deref(),
            };
            owner.is_some_and(|owner| rules.may_change(owner.as_deref()))
        };
        let Some(page) = self.emoji_page() else {
            return vec![];
        };
        let action = match input {
            // An emptied name isn't one: the emoji keeps its own.
            EmojiInput::Rename { name, .. } if name.trim().is_empty() => return vec![],
            EmojiInput::Rename { id, name } => {
                let name = emoji_name(name.trim());
                let Some(emoji) = page
                    .emojis
                    .iter_mut()
                    .find(|emoji| emoji.id == id && emoji.name != name)
                else {
                    return vec![];
                };
                if !may(Some(emoji.user.as_ref().map(|user| user.id.clone()))) {
                    return vec![];
                }
                emoji.name.clone_from(&name);
                EmojiAction::Rename { id, name }
            }
            EmojiInput::Delete(id) => {
                if !may(owners(page, &id)) {
                    return vec![];
                }
                // Gone from the list at once, as in Discord's client; the
                // one deleted before it can't be put back any more.
                let earlier = page.held.take();
                page.held = HeldDelete::take(&mut page.emojis, |emoji| emoji.id == id);
                match earlier {
                    Some(earlier) => EmojiAction::Delete(earlier.item.id),
                    None => return vec![],
                }
            }
            EmojiInput::Undo => {
                if let Some(held) = page.held.take() {
                    held.put_back(&mut page.emojis);
                }
                return vec![];
            }
            EmojiInput::DeleteHeld(since) => match page.held.take_if(|held| held.since == since) {
                Some(held) => EmojiAction::Delete(held.item.id),
                None => return vec![],
            },
            EmojiInput::Name(name) => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    // Discord's field makes spaces `_` as they're typed.
                    upload.name = name.replace(char::is_whitespace, "_");
                }
                return vec![];
            }
            EmojiInput::Pan(dx, dy) => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    let (dx, dy) = (dx as f32 / 1000.0, dy as f32 / 1000.0);
                    upload.reframe(|source, framing| source.pan(framing, dx, dy));
                }
                return vec![];
            }
            EmojiInput::Zoom(zoom) => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    let zoom = zoom as f32 / 1000.0;
                    upload.reframe(|source, framing| source.settled(Framing { zoom, ..framing }));
                }
                return vec![];
            }
            EmojiInput::ZoomBy(by) => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    let by = by as f32 / 1000.0;
                    upload.reframe(|source, framing| {
                        source.settled(Framing {
                            zoom: framing.zoom + by,
                            ..framing
                        })
                    });
                }
                return vec![];
            }
            EmojiInput::Rotate => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    upload.reframe(|source, framing| source.rotate(framing));
                }
                return vec![];
            }
            EmojiInput::Flip => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    upload.reframe(|source, framing| source.flip(framing));
                }
                return vec![];
            }
            EmojiInput::Reset => {
                if let Some(upload) = page.upload.as_mut().filter(|upload| !upload.saving) {
                    upload.reframe(|_, _| Framing::default());
                }
                return vec![];
            }
            EmojiInput::Cancel => {
                if page.upload.as_ref().is_some_and(|upload| !upload.saving) {
                    page.upload = None;
                }
                return vec![];
            }
            EmojiInput::Finish => {
                let free = page
                    .upload
                    .as_ref()
                    .map(|upload| page.free(upload.animated()));
                let Some(upload) = page
                    .upload
                    .as_mut()
                    .filter(|upload| !upload.saving && upload.name.chars().count() >= 2)
                else {
                    return vec![];
                };
                let Some(mut picture) = upload.picture.clone() else {
                    return vec![];
                };
                if free == Some(0) {
                    upload.error = Some(NO_SLOTS.to_owned());
                    return vec![];
                }
                // A still picture goes as the square the dialog shows; a
                // moving one is cut as it's sent.
                if let Some(source) = picture.studio.clone().filter(|source| !source.animated()) {
                    match crate::emoji_studio::png(&source.cut(&upload.framing)) {
                        Ok(data) => {
                            picture.data = data.into();
                            picture.mime = "image/png";
                        }
                        Err(why) => {
                            upload.error = Some(why);
                            return vec![];
                        }
                    }
                }
                upload.name = emoji_name(&upload.name);
                upload.saving = true;
                upload.error = None;
                EmojiAction::Upload {
                    name: upload.name.clone(),
                    picture,
                    framing: upload.framing,
                }
            }
        };
        page.pending += 1;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Emoji {
            server,
            action,
        }))]
    }

    pub(in crate::application) fn emojis_changed(
        &mut self,
        server: String,
        upload: bool,
        result: Result<(), String>,
        emojis: Option<Vec<ServerEmoji>>,
    ) -> Vec<Effect> {
        if self.settings_server().as_deref() != Some(&server) || self.emoji_page().is_none() {
            // What was sent as the page was left has nowhere else to say it.
            self.refused_after_leaving(result);
            return vec![];
        }
        #[cfg(feature = "discord")]
        let seen = self
            .discord_place(&server)
            .map(|(known, _, _)| known.emojis.clone());
        let Some(page) = self.emoji_page() else {
            return vec![];
        };
        // One that went through leaves an earlier refusal shown.
        let mut error = None;
        #[cfg(feature = "discord")]
        if emojis.is_some() {
            page.seen = seen;
        }
        let again = page.answered(result.is_err(), emojis);
        match (upload, result) {
            (true, Ok(())) => page.upload = None,
            (true, Err(why)) => {
                if let Some(upload) = &mut page.upload {
                    upload.saving = false;
                    upload.error = Some(why);
                }
            }
            (false, result) => error = result.err(),
        }
        if error.is_some()
            && let Some(settings) = &mut self.state.server_settings
        {
            settings.error = error;
        }
        if !again {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Emoji {
            server,
            action: EmojiAction::Reload,
        }))]
    }

    /// Something done on Stickers.
    pub(in crate::application) fn sticker_input(&mut self, input: StickerInput) -> Vec<Effect> {
        let Some(server) = self.settings_server() else {
            return vec![];
        };
        // Its seconds passing isn't something done.
        if !matches!(input, StickerInput::DeleteHeld(_))
            && let Some(settings) = &mut self.state.server_settings
        {
            settings.edited();
            if matches!(input, StickerInput::Save | StickerInput::Delete(_)) {
                settings.error = None;
            }
            // A file still being read was for the form left.
            if matches!(
                input,
                StickerInput::Upload | StickerInput::Edit(_) | StickerInput::Cancel
            ) {
                settings.reading = None;
            }
        }
        let rules = self.expression_rules(&server);
        let (manage, create, me) = (rules.manage, rules.create, rules.me.map(str::to_owned));
        let rules = ExpressionRules {
            manage,
            create,
            me: me.as_deref(),
        };
        let Some(page) = self.stickers_page() else {
            return vec![];
        };
        let owner = |page: &StickersPage, id: &str| {
            page.stickers
                .iter()
                .find(|sticker| sticker.id == id)
                .map(|sticker| sticker.user_id.clone())
        };
        let saving = page.draft.as_ref().is_some_and(|draft| draft.saving);
        let action = match input {
            StickerInput::Upload => {
                if (manage || create) && !page.full() && !saving {
                    page.draft = Some(StickerDraft::default());
                }
                return vec![];
            }
            StickerInput::Edit(id) => {
                let may = owner(page, &id).is_some_and(|owner| rules.may_change(owner.as_deref()));
                let sticker = page.stickers.iter().find(|sticker| sticker.id == id);
                if let Some(sticker) = sticker.filter(|_| may && !saving) {
                    page.draft = Some(StickerDraft {
                        editing: Some(id),
                        form: sticker.form.clone(),
                        ..StickerDraft::default()
                    });
                }
                return vec![];
            }
            StickerInput::Name(text) => {
                page.write(|form| &mut form.name, text, STICKER_NAME_LIMIT);
                return vec![];
            }
            StickerInput::Tags(text) => {
                page.write(|form| &mut form.tags, text, STICKER_TAGS_LIMIT);
                return vec![];
            }
            StickerInput::Description(text) => {
                page.write(
                    |form| &mut form.description,
                    text,
                    STICKER_DESCRIPTION_LIMIT,
                );
                return vec![];
            }
            StickerInput::Cancel => {
                if !saving {
                    page.draft = None;
                }
                return vec![];
            }
            StickerInput::Save => {
                let Some(draft) = page.draft.as_mut().filter(|draft| draft.ready()) else {
                    return vec![];
                };
                draft.saving = true;
                draft.error = None;
                let form = StickerForm {
                    name: draft.form.name.trim().to_owned(),
                    tags: draft.form.tags.trim().to_owned(),
                    description: draft.form.description.trim().to_owned(),
                };
                match (&draft.editing, &draft.file) {
                    (Some(id), _) => StickerAction::Edit {
                        id: id.clone(),
                        form,
                    },
                    (None, Some(file)) => StickerAction::Upload {
                        form,
                        file: file.clone(),
                    },
                    (None, None) => return vec![],
                }
            }
            StickerInput::Delete(id) => {
                if !owner(page, &id).is_some_and(|owner| rules.may_change(owner.as_deref())) {
                    return vec![];
                }
                let earlier = page.held.take();
                page.held = HeldDelete::take(&mut page.stickers, |sticker| sticker.id == id);
                match earlier {
                    Some(earlier) => StickerAction::Delete(earlier.item.id),
                    None => return vec![],
                }
            }
            StickerInput::Undo => {
                if let Some(held) = page.held.take() {
                    held.put_back(&mut page.stickers);
                }
                return vec![];
            }
            StickerInput::DeleteHeld(since) => {
                match page.held.take_if(|held| held.since == since) {
                    Some(held) => StickerAction::Delete(held.item.id),
                    None => return vec![],
                }
            }
        };
        page.pending += 1;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Stickers {
                server,
                action: Box::new(action),
            },
        ))]
    }

    pub(in crate::application) fn stickers_changed(
        &mut self,
        server: String,
        form: bool,
        result: Result<(), String>,
        stickers: Option<Vec<ServerSticker>>,
    ) -> Vec<Effect> {
        if self.settings_server().as_deref() != Some(&server) || self.stickers_page().is_none() {
            self.refused_after_leaving(result);
            return vec![];
        }
        let Some(page) = self.stickers_page() else {
            return vec![];
        };
        let mut error = None;
        let again = page.answered(result.is_err(), stickers);
        match (form, result) {
            (true, Ok(())) => page.draft = None,
            (true, Err(why)) => {
                if let Some(draft) = &mut page.draft {
                    draft.saving = false;
                    draft.error = Some(why);
                }
            }
            (false, result) => error = result.err(),
        }
        if error.is_some()
            && let Some(settings) = &mut self.state.server_settings
        {
            settings.error = error;
        }
        if !again {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Stickers {
                server,
                action: Box::new(StickerAction::Reload),
            },
        ))]
    }

    /// Why Discord refused a change whose page was left meanwhile, as a
    /// notice.
    pub(super) fn refused_after_leaving(&mut self, result: Result<(), String>) {
        if let Err(why) = result {
            self.state.notice = Some(why);
        }
    }

    /// What was deleted on Emoji or Stickers and still waits, sent as the
    /// page is left, or its account.
    pub(in crate::application) fn leave_expressions(&mut self) -> Vec<Effect> {
        let Some(settings) = &mut self.state.server_settings else {
            return vec![];
        };
        let server = settings.server.clone();
        let command = match &mut settings.page {
            Some(Page::Emoji(page)) => page.held.take().map(|held| DiscordCommand::Emoji {
                server,
                action: EmojiAction::Delete(held.item.id),
            }),
            Some(Page::Stickers(page)) => page.held.take().map(|held| DiscordCommand::Stickers {
                server,
                action: Box::new(StickerAction::Delete(held.item.id)),
            }),
            _ => None,
        };
        command
            .map(|command| Effect::Backend(Command::Discord(command)))
            .into_iter()
            .collect()
    }

    /// A server's stickers changed elsewhere, or by this account.
    pub(in crate::application) fn server_stickers(
        &mut self,
        server: String,
        stickers: Vec<ServerSticker>,
    ) {
        self.follow_picker_stickers(&server, &stickers);
        if self.settings_server().as_deref() != Some(&server) {
            return;
        }
        if let Some(page) = self.stickers_page().filter(|page| page.pending == 0) {
            page.follow(stickers);
        }
    }

    /// Emoji asks Discord again once the snapshot's emoji changed, as
    /// GUILD_EMOJIS_UPDATE changes them, unless its own requests will
    /// bring the list anyway. A page just loaded only notes them.
    #[cfg(feature = "discord")]
    pub(super) fn follow_emojis(&mut self) -> Vec<Effect> {
        let Some(server) = self.settings_server() else {
            return vec![];
        };
        let Some(now) = self
            .discord_place(&server)
            .map(|(known, _, _)| known.emojis.clone())
        else {
            return vec![];
        };
        let Some(page) = self.emoji_page() else {
            return vec![];
        };
        let changed = page
            .seen
            .as_ref()
            .is_some_and(|seen| !Arc::ptr_eq(seen, &now));
        if page.seen.is_none() || page.pending > 0 {
            page.seen = Some(now);
            return vec![];
        }
        if !changed {
            return vec![];
        }
        page.seen = Some(now);
        page.pending += 1;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Emoji {
            server,
            action: EmojiAction::Reload,
        }))]
    }

    fn settings_server(&self) -> Option<String> {
        self.state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
    }

    fn emoji_page(&mut self) -> Option<&mut EmojiPage> {
        match self.state.server_settings.as_mut()?.page.as_mut()? {
            Page::Emoji(page) => Some(page),
            _ => None,
        }
    }

    fn stickers_page(&mut self) -> Option<&mut StickersPage> {
        match self.state.server_settings.as_mut()?.page.as_mut()? {
            Page::Stickers(page) => Some(page),
            _ => None,
        }
    }
}
