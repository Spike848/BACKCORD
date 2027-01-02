//! The client's icons, from the kit's `icons/`, and the pictures drawn of
//! them: each at a size and colour drawn once and kept until the window
//! goes or the theme changes.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use iced::advanced::image::{Handle, Id};

use crate::{
    canvas::{self, handle},
    shared::Shared,
};

/// Icons drawn, by icon, size and colour; [`Look`](crate::look::Look)
/// draws from it.
#[derive(Default)]
pub struct Icons {
    drawn: RefCell<HashMap<Drawn, Handle>>,
    /// The pack and the weight those drawn are from; another lets them all
    /// go.
    pack: Cell<Pack>,
    weight: Cell<Weight>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Drawn {
    /// In one colour.
    Coloured(Icon, u32, u32),
    /// In one colour, as the frame of its hover's play that's the number's
    /// of [`FRAMES`].
    Frame(Icon, u32, u32, u8),
    /// In its own colours, such as the verified badge's green and white.
    Own(Icon, u32),
    /// Its neon halo, in one colour, at a level from 1 to 10 ([`halo`]).
    Halo(Icon, u32, u32, u8),
}

impl Drawn {
    fn icon(self) -> Icon {
        match self {
            Drawn::Coloured(icon, ..)
            | Drawn::Frame(icon, ..)
            | Drawn::Own(icon, ..)
            | Drawn::Halo(icon, ..) => icon,
        }
    }
}

impl Icons {
    /// The bytes of the icons drawn, and how many there are.
    pub fn held(&self) -> (usize, usize) {
        let drawn = self.drawn.borrow();
        (drawn.values().map(canvas::pixels).sum(), drawn.len())
    }

    /// `icon` at `size` in `rgb`, drawn once.
    pub fn coloured(&self, icon: Icon, size: u32, rgb: u32) -> Handle {
        self.get(Drawn::Coloured(icon, size, rgb))
    }

    /// `icon` at `size` in its own colours, drawn once.
    pub fn own(&self, icon: Icon, size: u32) -> Handle {
        self.get(Drawn::Own(icon, size))
    }

    /// The soft neon halo of `icon` at `size` in `rgb`, at `level` from 1
    /// to 10, drawn once, and how far it reaches out past the icon each
    /// side ([`halo_pad`]).
    pub fn halo(&self, icon: Icon, size: u32, rgb: u32, level: u8) -> (Handle, f32) {
        let level = level.clamp(1, 10);
        (
            self.get(Drawn::Halo(icon, size, rgb, level)),
            halo_pad(size) as f32,
        )
    }

    /// The frames of `icon`'s hover play at `size` in `rgb`, each drawn
    /// once, and how long it plays; none for an icon that doesn't play.
    pub fn frames(&self, icon: Icon, size: u32, rgb: u32) -> Option<(Vec<Handle>, Duration)> {
        let play = icon.play()?;
        let frames = (0..FRAMES)
            .map(|frame| self.get(Drawn::Frame(icon, size, rgb, frame)))
            .collect();
        Some((frames, play.length()))
    }

    fn get(&self, drawn: Drawn) -> Handle {
        // One clear pixel for every such place: a handle made anew each draw
        // would be uploaded anew each draw.
        static CLEAR: std::sync::LazyLock<Handle> =
            std::sync::LazyLock::new(|| Handle::from_rgba(1, 1, vec![0; 4]));
        // A page laid out only for its names never shows.
        if crate::form::is_listing() {
            return CLEAR.clone();
        }
        // A picture of one's own in place of the icon, as Themes' Icons
        // chose: its own colours at every size; no halo round it.
        match drawn {
            Drawn::Coloured(icon, size, _)
            | Drawn::Frame(icon, size, _, _)
            | Drawn::Own(icon, size) => {
                if let Some(custom) = custom(icon) {
                    let shown = custom.handle(size);
                    if custom.animated() {
                        remember(icon, size, &shown);
                    }
                    return shown;
                }
            }
            Drawn::Halo(icon, ..) => {
                if custom(icon).is_some() {
                    return CLEAR.clone();
                }
            }
        }
        let (pack, weight) = (pack(), weight());
        if (self.pack.get(), self.weight.get()) != (pack, weight) {
            self.drawn.borrow_mut().clear();
            self.pack.set(pack);
            self.weight.set(weight);
        }
        if let Some(handle) = self.drawn.borrow().get(&drawn) {
            return handle.clone();
        }
        // The 8-bit pack's, and Backy's pixel art in every pack: still, its
        // pixels too few to turn.
        let sharp = pack == Pack::Pixel || drawn.icon().grid().is_some();
        let canvas = match drawn {
            Drawn::Coloured(icon, size, rgb) | Drawn::Frame(icon, size, rgb, _) if sharp => {
                pixelated(icon, size, Some(rgb))
            }
            Drawn::Own(icon, size) if sharp => pixelated(icon, size, None),
            Drawn::Halo(icon, size, rgb, level) if sharp => {
                halo_around(pixelated(icon, size, Some(rgb)), size, rgb, level)
            }
            Drawn::Coloured(icon, size, rgb) | Drawn::Frame(icon, size, rgb, _)
                if pack.styled() =>
            {
                styled(icon, size, rgb, pack)
            }
            Drawn::Coloured(icon, size, rgb) => weighed(icon, icon.drawing(), size, rgb),
            Drawn::Frame(icon, size, rgb, frame) => {
                let svg = icon.drawing();
                let svg = match icon.play() {
                    Some(play) => {
                        framed(svg, &play.transform(f32::from(frame) / f32::from(FRAMES)))
                    }
                    None => svg.to_owned(),
                };
                weighed(icon, &svg, size, rgb)
            }
            Drawn::Own(icon, size) => canvas::svg_drawn(icon.drawing(), size),
            Drawn::Halo(icon, size, rgb, level) => {
                halo_around(weighed(icon, icon.drawing(), size, rgb), size, rgb, level)
            }
        };
        let handle = handle(canvas);
        self.drawn.borrow_mut().insert(drawn, handle.clone());
        handle
    }

    /// Lets go of every icon drawn: the window went, or the theme changed.
    pub fn forget(&self) {
        self.drawn.borrow_mut().clear();
    }

    /// Whether it holds no icon: the window let them go.
    pub fn is_empty(&self) -> bool {
        self.drawn.borrow().is_empty()
    }
}

/// The icons the client draws, from the kit's `icons/`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    /// A linked service's logo, as Discord shows connections.
    Brand(Brand),
    /// The Dynamic Island's player: like, and skipping back and on.
    Heart,
    HeartFilled,
    SkipBack,
    SkipForward,
    /// A video's ten seconds back and ahead.
    Rewind,
    SkipAhead,
    SmilePlus,
    Smile,
    Pencil,
    Reply,
    Copy,
    TextSelect,
    Trash,
    Thread,
    Bell,
    Pin,
    /// Discord's bookmark, outlined and filled.
    Bookmark,
    BookmarkFilled,
    /// Discord's Flag, its Report Message and Report User rows.
    Flag,
    /// Discord's Filter, the inbox Mentions' filters.
    Filter,
    /// Discord's Camera, Save Screenshot's button.
    Camera,
    /// Discord's Quests, the rail's Quests, and its Orbs, a reward's.
    Quests,
    Orbs,
    Users,
    X,
    Scissors,
    Paste,
    Plus,
    Crown,
    Gamepad,
    /// The gamepad struck through: Game Activity Toggle's, the game not
    /// shared.
    GamepadOff,
    /// A calendar page with a clock at its corner: Send Timestamps' button.
    Timestamp,
    /// Where someone is online: the desktop app, a phone, the web, a VR
    /// headset (a console is [`Icon::Gamepad`]).
    Monitor,
    /// A small window in front of another: open in a window of its own.
    OwnWindow,
    Smartphone,
    Globe,
    VrHeadset,
    Music,
    Tv,
    Video,
    Trophy,
    Logo,
    /// Backy, BACKCORD's mascot: a capybara in his flames, pixel art on its
    /// own 20-pixel grid for rows, and on its 48-pixel one (`BackyLarge`)
    /// for a page's mark; each drawn sharp at every size ([`Icon::grid`]).
    Backy,
    BackyLarge,
    TriangleAlert,
    Check,
    /// A checkbox's tick: [`Icon::Check`] drawn bolder, so it still
    /// reads at the 12 px a ticked box shows it at.
    Tick,
    Lock,
    Folder,
    Speaker,
    ChevronDown,
    /// The chevron turned over, as an open menu's.
    ChevronUp,
    ChevronRight,
    UserPlus,
    Calendar,
    /// A solid calendar, the Events row's.
    CalendarFilled,
    /// A speech bubble with a check at its corner: the unread banner's mark
    /// as read.
    MarkRead,
    /// The point of the "NEW" tag's left end, in the top left 7 px of its
    /// 13 px square.
    NoticeNotch,
    SquarePen,
    Inbox,
    Hash,
    HashLock,
    HashWarning,
    Voice,
    VoiceLock,
    VoiceWarning,
    Forum,
    ForumLock,
    ForumWarning,
    Announcement,
    AnnouncementLock,
    AnnouncementWarning,
    Media,
    MediaLock,
    MediaWarning,
    Stage,
    StageLock,
    Rules,
    Dm,
    Phone,
    Mic,
    MicOff,
    Keyboard,
    Headphones,
    HeadphoneOff,
    Settings,
    Community,
    Verified,
    /// A scalloped badge, which holds a server's boost level.
    Scallop,
    /// The note's filled info disc, the friends' kebab and the new group
    /// DM, which Discord draws in these shapes.
    CircleInfoFilled,
    MessageCircleWarning,
    ClockWarning,
    UserWarning,
    MessageCircleX,
    CircleCheckFilled,
    CircleXFilled,
    EllipsisVertical,
    MessageCirclePlus,
    UserCheck,
    /// The title bar's minimize, maximize, restore and close, drawn in 1 px
    /// strokes in a 10 px square, as Discord's Windows frame draws them.
    CaptionMin,
    CaptionMax,
    CaptionRestore,
    CaptionClose,
    Id,
    History,
    Forward,
    BellOff,
    User,
    Ellipsis,
    ChartBar,
    Search,
    /// Up and down arrows: a Sort menu.
    ArrowsUpDown,
    ForumPost,
    /// The curve from a reply's line down to its avatar, in the top 13
    /// of its 33 px square.
    ReplySpine,
    File,
    Download,
    /// A filled triangle, the mark over a video's poster.
    PlayMark,
    Play,
    Pause,
    Volume,
    /// The speaker with one wave: a low volume.
    VolumeLow,
    VolumeOff,
    Link,
    Chain,
    Eye,
    EyeOff,
    Gif,
    Sticker,
    Star,
    StarFilled,
    Clock,
    MessageCircle,
    /// Discord's speech bubble, filled: the call's Show Chat.
    Chat,
    PinOff,
    CircleStop,
    CirclePlus,
    TrendingUp,
    /// Discord's plain plus, the composer's.
    Add,
    ChevronLeft,
    /// An empty box, an unticked choice's.
    Square,
    Gem,
    Hand,
    Discord,
    PhoneOff,
    ScreenShare,
    ScreenShareOff,
    Soundboard,
    VideoOff,
    Maximize,
    Minimize,
    SignalHigh,
    SignalMedium,
    SignalLow,
    NoiseBars,
    NoiseBarsOff,
    Palette,
    Help,
    /// A hat and glasses, incognito: Identity's button.
    Incognito,
    /// The rail's Explore servers: a globe, or Phoenix's compass.
    Explore,
    /// The window's own title bar: back and forward, minimize, restore.
    ArrowLeft,
    ArrowRight,
    Minus,
    /// The picture viewer's zoom.
    ZoomIn,
    ZoomOut,
    Restore,
    Refresh,
    LogOut,
    UserPen,
    Ban,
    GitHub,
    Image,
    Shop,
    Brush,
    Pen,
    ChevronsRight,
    Shield,
    ShieldUser,
    Puzzle,
    ClipboardList,
    ListNumbered,
    ListSearch,
    ServerGrid,
    Tag,
    UserNew,
    Gavel,
    StickyNote,
    Slash,
    Send,
    Eyedropper,
    /// Drawing's: a shape, taking ink away, a step back and on.
    Circle,
    Eraser,
    Undo,
    Redo,
    /// Emoji Studio's tools, a file to choose, and a sticker's empty slot.
    Flip,
    Rotate,
    ImagePlus,
    StickerSlot,
    Moon,
    Sun,
    Dice,
    AtSign,
    UserMinus,
    UserX,
    /// Moderation's in a server's settings: a rule's kinds and responses,
    /// what an audit entry was done to, how members are verified.
    ArrowDown,
    Envelope,
    ListPlus,
    Lines,
    Robot,
    CircleX,
    CircleCheck,
    ClockAlert,
    MessageX,
    Webhook,
    FolderPlus,
    CopyPlus,
    /// Save Clip: Discord's clapperboard.
    Clips,
    /// An attachment's page, in its own colours, by the kind of file:
    /// drawn for BACKCORD (a page with its corner folded and a mark of the
    /// kind), after the shape Discord gives attachments.
    FileArchive,
    FileAudio,
    FileCode,
    FileDocument,
    FileImage,
    FilePdf,
    FileSpreadsheet,
    FileUnknown,
    FileVideo,
}

impl Icon {
    /// Its drawing, in every theme: Discord's own for the call's buttons,
    /// Phoenix's where it redraws it, else BACKCORD's.
    fn drawing(self) -> &'static str {
        self.discord()
            .or_else(|| self.phoenix())
            .unwrap_or_else(|| self.svg())
    }

    /// Discord's own drawing of a button's icon, from `icons/discord/`,
    /// taken from Discord Phoenix's executable (see
    /// `icons/discord/README.md`).
    fn discord(self) -> Option<&'static str> {
        macro_rules! discord {
            ($file:literal) => {
                include_str!(concat!("../icons/discord/", $file))
            };
        }
        Some(match self {
            Icon::Mic => discord!("microphone.svg"),
            Icon::MicOff => discord!("microphone-slash.svg"),
            Icon::Headphones => discord!("headphones.svg"),
            Icon::HeadphoneOff => discord!("headphones-slash.svg"),
            Icon::Video => discord!("video.svg"),
            Icon::VideoOff => discord!("video-slash.svg"),
            Icon::ScreenShare => discord!("screen-arrow.svg"),
            Icon::ScreenShareOff => discord!("screen-x.svg"),
            Icon::PhoneOff => discord!("phone-hang-up.svg"),
            Icon::Soundboard => discord!("soundboard.svg"),
            Icon::Ellipsis => discord!("more-horizontal.svg"),
            Icon::EllipsisVertical => discord!("more-vertical.svg"),
            Icon::Maximize => discord!("fullscreen-enter.svg"),
            Icon::Minimize => discord!("fullscreen-exit.svg"),
            Icon::Eye => discord!("eye.svg"),
            Icon::EyeOff => discord!("eye-slash.svg"),
            Icon::Settings => discord!("settings.svg"),
            Icon::Chat => discord!("chat.svg"),
            Icon::Flag => discord!("flag.svg"),
            Icon::ZoomIn => discord!("magnifying-glass-plus.svg"),
            Icon::ZoomOut => discord!("magnifying-glass-minus.svg"),
            Icon::Clips => discord!("clips.svg"),
            Icon::Rewind => discord!("skip-backward.svg"),
            Icon::SkipAhead => discord!("skip-forward.svg"),
            _ => return None,
        })
    }

    /// Phoenix's drawing of it, from `icons/phoenix/`: drawn for BACKCORD
    /// in the manner of Discord's Phoenix client (filled shapes, round
    /// ends), none of Discord's own.
    fn phoenix(self) -> Option<&'static str> {
        macro_rules! phoenix {
            ($file:literal) => {
                include_str!(concat!("../icons/phoenix/", $file))
            };
        }
        Some(match self {
            Icon::Hash => phoenix!("hash.svg"),
            Icon::HashLock => phoenix!("hash-lock.svg"),
            Icon::HashWarning => phoenix!("hash-warning.svg"),
            Icon::Users => phoenix!("users.svg"),
            Icon::ScreenShare => phoenix!("screen-share.svg"),
            Icon::Soundboard => phoenix!("soundboard.svg"),
            Icon::SignalHigh => phoenix!("signal-high.svg"),
            Icon::SignalMedium => phoenix!("signal-medium.svg"),
            Icon::SignalLow => phoenix!("signal-low.svg"),
            Icon::Explore => phoenix!("explore.svg"),
            Icon::Stage => phoenix!("stage.svg"),
            _ => return None,
        })
    }

    /// How it moves as the pointer comes onto it with Phoenix animations
    /// on, as the call's buttons do in Phoenix; none for one that keeps
    /// still.
    pub fn play(self) -> Option<Play> {
        Some(match self {
            Icon::PhoneOff => Play::Wiggle,
            Icon::NoiseBars => Play::Squash,
            Icon::Soundboard => Play::Tilt,
            Icon::ScreenShare => Play::Pop,
            _ => return None,
        })
    }

    fn svg(self) -> &'static str {
        macro_rules! icon {
            ($file:literal) => {
                include_str!(concat!("../icons/", $file))
            };
        }
        match self {
            Icon::Brand(brand) => brand.svg(),
            Icon::Heart => icon!("heart.svg"),
            Icon::HeartFilled => icon!("heart-filled.svg"),
            Icon::SkipBack | Icon::Rewind => icon!("skip-back.svg"),
            Icon::SkipForward | Icon::SkipAhead => icon!("skip-forward.svg"),
            Icon::History => icon!("history.svg"),
            Icon::File => icon!("file.svg"),
            Icon::Download => icon!("download.svg"),
            Icon::PlayMark => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 20 20"><path d="M2 0 L20 10 L2 20 Z" fill="currentColor" /></svg>"#
            }
            Icon::Play => icon!("play.svg"),
            Icon::Pause => icon!("pause.svg"),
            Icon::Volume => icon!("volume-2.svg"),
            Icon::VolumeLow => icon!("volume-1.svg"),
            Icon::VolumeOff => icon!("volume-x.svg"),
            Icon::Link => icon!("external-link.svg"),
            Icon::Chain => icon!("link.svg"),
            Icon::Eye => icon!("eye.svg"),
            Icon::EyeOff => icon!("eye-off.svg"),
            Icon::Gif => icon!("gif.svg"),
            Icon::Sticker => icon!("sticker.svg"),
            Icon::Star => icon!("star.svg"),
            Icon::StarFilled => icon!("star-filled.svg"),
            Icon::Clock => icon!("clock.svg"),
            Icon::MessageCircle | Icon::Chat => icon!("message-circle.svg"),
            Icon::PinOff => icon!("pin-off.svg"),
            Icon::CircleStop => icon!("circle-stop.svg"),
            Icon::CirclePlus => icon!("circle-plus.svg"),
            Icon::TrendingUp => icon!("trending-up.svg"),
            Icon::Add => icon!("plus.svg"),
            Icon::ChevronLeft => icon!("chevron-left.svg"),
            Icon::Forward => icon!("forward.svg"),
            Icon::BellOff => icon!("bell-off.svg"),
            Icon::User => icon!("user.svg"),
            Icon::Ellipsis => icon!("ellipsis.svg"),
            Icon::ChartBar => icon!("chart-bar.svg"),
            Icon::Search => icon!("search.svg"),
            Icon::ArrowsUpDown => icon!("arrows-up-down.svg"),
            Icon::ForumPost => icon!("message-square-text.svg"),
            Icon::SmilePlus => icon!("smile-plus.svg"),
            Icon::Smile => icon!("smile.svg"),
            Icon::Pencil => icon!("pencil.svg"),
            Icon::Reply => icon!("reply.svg"),
            Icon::Copy => icon!("copy.svg"),
            Icon::TextSelect => icon!("text-select.svg"),
            Icon::Trash => icon!("trash-2.svg"),
            Icon::Thread => icon!("thread.svg"),
            Icon::Bell => icon!("bell.svg"),
            Icon::Pin => icon!("pin.svg"),
            Icon::Bookmark => include_str!("../icons/discord/bookmark.svg"),
            Icon::BookmarkFilled => include_str!("../icons/discord/bookmark-filled.svg"),
            Icon::Flag => include_str!("../icons/discord/flag.svg"),
            Icon::Filter => include_str!("../icons/discord/filter.svg"),
            Icon::Camera => include_str!("../icons/discord/camera.svg"),
            Icon::Quests => include_str!("../icons/discord/quests.svg"),
            Icon::Orbs => include_str!("../icons/discord/orbs.svg"),
            Icon::Users => icon!("users.svg"),
            Icon::X => icon!("x.svg"),
            Icon::Scissors | Icon::Clips => icon!("scissors.svg"),
            Icon::Paste => icon!("clipboard-paste.svg"),
            Icon::Plus => icon!("circle-plus.svg"),
            Icon::Crown => icon!("crown.svg"),
            Icon::Gamepad => icon!("gamepad.svg"),
            Icon::GamepadOff => icon!("gamepad-off.svg"),
            Icon::Timestamp => icon!("calendar-clock.svg"),
            Icon::Monitor => icon!("monitor.svg"),
            Icon::OwnWindow => icon!("own-window.svg"),
            Icon::Smartphone => icon!("smartphone.svg"),
            Icon::Globe => icon!("globe.svg"),
            Icon::VrHeadset => icon!("vr-headset.svg"),
            Icon::Music => icon!("music.svg"),
            Icon::Tv => icon!("tv.svg"),
            Icon::Video => icon!("video.svg"),
            Icon::Trophy => icon!("trophy.svg"),
            Icon::Logo => icon!("logo.svg"),
            Icon::Backy => icon!("backy-capybara-small.svg"),
            Icon::BackyLarge => icon!("backy-capybara.svg"),
            Icon::TriangleAlert => icon!("triangle-alert.svg"),
            Icon::Check => icon!("check.svg"),
            Icon::Tick => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M5 12.5 9.5 17 19 7" fill="none" stroke="currentColor" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            }
            Icon::Square => icon!("square.svg"),
            Icon::Gem => icon!("gem.svg"),
            Icon::Hand => icon!("hand.svg"),
            Icon::Discord => icon!("discord.svg"),
            Icon::Lock => icon!("lock.svg"),
            Icon::Folder => icon!("folder.svg"),
            Icon::Speaker => icon!("volume-2-bold.svg"),
            Icon::ChevronDown => icon!("chevron-down.svg"),
            Icon::ChevronUp => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 15 6-6 6 6" /></svg>"#
            }
            Icon::ChevronRight => icon!("chevron-right.svg"),
            Icon::ReplySpine => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="33" height="33" viewBox="0 0 33 33" fill="none" stroke="currentColor" stroke-width="2"><path d="M1 14 V7 A6 6 0 0 1 7 1 H33" /></svg>"#
            }
            Icon::UserPlus => icon!("user-plus.svg"),
            Icon::Calendar => icon!("calendar.svg"),
            Icon::CalendarFilled => icon!("calendar-filled.svg"),
            Icon::MarkRead => icon!("mark-read.svg"),
            Icon::NoticeNotch => icon!("notice-notch.svg"),
            Icon::SquarePen => icon!("square-pen.svg"),
            Icon::Inbox => icon!("inbox.svg"),
            Icon::Hash => icon!("hash.svg"),
            Icon::HashLock => icon!("hash-lock.svg"),
            Icon::HashWarning => icon!("hash-warning.svg"),
            Icon::Voice => icon!("volume-2.svg"),
            Icon::VoiceLock => icon!("volume-2-lock.svg"),
            Icon::VoiceWarning => icon!("volume-2-warning.svg"),
            Icon::Forum => icon!("message-square-text.svg"),
            Icon::ForumLock => icon!("message-square-text-lock.svg"),
            Icon::ForumWarning => icon!("message-square-text-warning.svg"),
            Icon::Announcement => icon!("megaphone.svg"),
            Icon::AnnouncementLock => icon!("megaphone-lock.svg"),
            Icon::AnnouncementWarning => icon!("megaphone-warning.svg"),
            Icon::Media => icon!("image.svg"),
            Icon::MediaLock => icon!("image-lock.svg"),
            Icon::MediaWarning => icon!("image-warning.svg"),
            Icon::Stage => icon!("stage.svg"),
            Icon::StageLock => icon!("stage-lock.svg"),
            Icon::Rules => icon!("rules.svg"),
            Icon::Dm => icon!("message-circle.svg"),
            Icon::Phone => icon!("phone.svg"),
            Icon::Mic => icon!("mic.svg"),
            Icon::MicOff => icon!("mic-off.svg"),
            Icon::Keyboard => icon!("keyboard.svg"),
            Icon::Headphones => icon!("headphones.svg"),
            Icon::HeadphoneOff => icon!("headphone-off.svg"),
            Icon::Settings => icon!("settings.svg"),
            Icon::Community => icon!("community.svg"),
            Icon::Verified => icon!("verified.svg"),
            Icon::FileArchive => icon!("file-type-archive.svg"),
            Icon::FileAudio => icon!("file-type-audio.svg"),
            Icon::FileCode => icon!("file-type-code.svg"),
            Icon::FileDocument => icon!("file-type-document.svg"),
            Icon::FileImage => icon!("file-type-image.svg"),
            Icon::FilePdf => icon!("file-type-pdf.svg"),
            Icon::FileSpreadsheet => icon!("file-type-spreadsheet.svg"),
            Icon::FileUnknown => icon!("file-type-unknown.svg"),
            Icon::FileVideo => icon!("file-type-video.svg"),
            Icon::Scallop => icon!("scallop.svg"),
            Icon::CircleInfoFilled => icon!("circle-info-filled.svg"),
            Icon::MessageCircleWarning => icon!("message-circle-warning.svg"),
            Icon::ClockWarning => icon!("clock-warning.svg"),
            Icon::UserWarning => icon!("user-warning.svg"),
            Icon::MessageCircleX => icon!("message-circle-x.svg"),
            Icon::CircleCheckFilled => icon!("circle-check-filled.svg"),
            Icon::CircleXFilled => icon!("circle-x-filled.svg"),
            Icon::EllipsisVertical => icon!("ellipsis-vertical.svg"),
            Icon::MessageCirclePlus => icon!("message-circle-plus.svg"),
            Icon::UserCheck => icon!("user-check.svg"),
            Icon::CaptionMin => icon!("caption-min.svg"),
            Icon::CaptionMax => icon!("caption-max.svg"),
            Icon::CaptionRestore => icon!("caption-restore.svg"),
            Icon::CaptionClose => icon!("caption-close.svg"),
            Icon::Id => icon!("id-filled.svg"),
            Icon::PhoneOff => icon!("phone-off.svg"),
            Icon::ScreenShare => icon!("screen-share.svg"),
            Icon::ScreenShareOff => icon!("screen-share-off.svg"),
            Icon::Soundboard => icon!("soundboard.svg"),
            Icon::Palette => icon!("palette.svg"),
            Icon::Help => icon!("help-circle.svg"),
            Icon::Incognito => icon!("incognito.svg"),
            Icon::Explore => icon!("globe.svg"),
            Icon::ArrowLeft => icon!("arrow-left.svg"),
            Icon::ArrowRight => icon!("arrow-right.svg"),
            Icon::Minus => icon!("minus.svg"),
            Icon::ZoomIn => icon!("zoom-in.svg"),
            Icon::ZoomOut => icon!("zoom-out.svg"),
            Icon::Restore => icon!("restore.svg"),
            Icon::Refresh => icon!("refresh-cw.svg"),
            Icon::LogOut => icon!("log-out.svg"),
            Icon::UserPen => icon!("user-pen.svg"),
            Icon::Ban => icon!("ban.svg"),
            Icon::GitHub => icon!("github.svg"),
            Icon::Image => icon!("image.svg"),
            Icon::Shop => icon!("shop.svg"),
            Icon::Brush => icon!("brush.svg"),
            Icon::Pen => icon!("pen.svg"),
            Icon::ChevronsRight => icon!("chevrons-right.svg"),
            Icon::Shield => icon!("shield.svg"),
            Icon::ShieldUser => icon!("shield-user.svg"),
            Icon::Puzzle => icon!("puzzle.svg"),
            Icon::ClipboardList => icon!("clipboard-list.svg"),
            Icon::ListNumbered => icon!("list-numbered.svg"),
            Icon::ListSearch => icon!("list-search.svg"),
            Icon::ServerGrid => icon!("server-grid.svg"),
            Icon::Tag => icon!("tag.svg"),
            Icon::UserNew => icon!("user-new.svg"),
            Icon::Gavel => icon!("gavel.svg"),
            Icon::StickyNote => icon!("sticky-note.svg"),
            Icon::Slash => icon!("slash.svg"),
            Icon::Circle => icon!("circle.svg"),
            Icon::Eraser => icon!("eraser.svg"),
            Icon::Undo => icon!("undo-2.svg"),
            Icon::Redo => icon!("redo-2.svg"),
            Icon::Send => icon!("send-horizontal.svg"),
            Icon::Eyedropper => icon!("eyedropper.svg"),
            Icon::Flip => icon!("flip.svg"),
            Icon::Rotate => icon!("rotate.svg"),
            Icon::ImagePlus => icon!("image-plus.svg"),
            Icon::StickerSlot => icon!("sticker-slot.svg"),
            Icon::Moon => icon!("moon.svg"),
            Icon::Sun => icon!("sun.svg"),
            Icon::Dice => icon!("dice.svg"),
            Icon::AtSign => icon!("at-sign.svg"),
            Icon::UserMinus => icon!("user-minus.svg"),
            Icon::UserX => icon!("user-x.svg"),
            Icon::ArrowDown => icon!("arrow-down.svg"),
            Icon::Envelope => icon!("envelope.svg"),
            Icon::ListPlus => icon!("list-plus.svg"),
            Icon::Lines => icon!("lines.svg"),
            Icon::Robot => icon!("robot.svg"),
            Icon::CircleX => icon!("circle-x.svg"),
            Icon::CircleCheck => icon!("circle-check.svg"),
            Icon::ClockAlert => icon!("clock-alert.svg"),
            Icon::MessageX => icon!("message-x.svg"),
            Icon::Webhook => icon!("webhook.svg"),
            Icon::FolderPlus => icon!("folder-plus.svg"),
            Icon::CopyPlus => icon!("copy-plus.svg"),
            Icon::VideoOff => icon!("video-off.svg"),
            Icon::Maximize => icon!("maximize.svg"),
            Icon::Minimize => icon!("minimize.svg"),
            Icon::SignalHigh => icon!("signal-high.svg"),
            Icon::SignalMedium => icon!("signal-medium.svg"),
            Icon::SignalLow => icon!("signal-low.svg"),
            Icon::NoiseBars => icon!("noise-bars.svg"),
            Icon::NoiseBarsOff => icon!("noise-bars-off.svg"),
        }
    }

    /// The icon of an activity line's kind (1 playing, 2 listening,
    /// 3 watching, 4 streaming, 5 competing).
    pub fn activity(kind: u8) -> Option<Self> {
        Some(match kind {
            1 => Icon::Gamepad,
            2 => Icon::Music,
            3 => Icon::Tv,
            4 => Icon::Video,
            5 => Icon::Trophy,
            _ => return None,
        })
    }
}

/// How many frames a hover's play is drawn in, spread over its length.
pub const FRAMES: u8 = 12;

/// An icon's move as the pointer comes onto it, Phoenix's for its call
/// buttons, each drawn as a turn, squash or swell of the whole icon about
/// its middle: the renderers copy pictures one to one, so each frame is a
/// picture of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Play {
    /// Rocks from side to side and settles: hanging up.
    Wiggle,
    /// Flattens and stands up again: the noise suppression bars.
    Squash,
    /// Tips back and returns: the soundboard's horn.
    Tilt,
    /// Swells a little and returns: sharing the screen.
    Pop,
}

impl Play {
    /// How long it plays.
    pub fn length(self) -> Duration {
        Duration::from_millis(match self {
            Play::Wiggle => 450,
            Play::Squash => 500,
            Play::Tilt => 400,
            Play::Pop => 300,
        })
    }

    /// The SVG transform of its frame `t` of the way through (0 to 1), about
    /// the middle of a 24-unit icon.
    pub fn transform(self, t: f32) -> String {
        use std::f32::consts::PI;
        let t = t.clamp(0.0, 1.0);
        match self {
            Play::Wiggle => {
                let angle = 14.0 * (4.0 * PI * t).sin() * (1.0 - t);
                format!("rotate({angle:.2} 12 12)")
            }
            Play::Squash => {
                let scale = 1.0 - 0.65 * (PI * t).sin();
                format!("translate(0 12) scale(1 {scale:.3}) translate(0 -12)")
            }
            Play::Tilt => {
                let angle = -16.0 * (PI * t).sin();
                format!("rotate({angle:.2} 12 12)")
            }
            Play::Pop => {
                let scale = 1.0 + 0.14 * (PI * t).sin();
                format!("translate(12 12) scale({scale:.3}) translate(-12 -12)")
            }
        }
    }
}

/// `svg` with what it draws moved by `transform`.
fn framed(svg: &str, transform: &str) -> String {
    let Some(open) = svg
        .find("<svg")
        .and_then(|at| svg[at..].find('>').map(|end| at + end + 1))
    else {
        return svg.to_owned();
    };
    let close = svg.rfind("</svg>").unwrap_or(svg.len());
    format!(
        "{}<g transform=\"{transform}\">{}</g>{}",
        &svg[..open],
        &svg[open..close],
        &svg[close..]
    )
}

/// A service an account links to, as Discord lists connections: its logo,
/// from Simple Icons (`icons/brand-*.svg`), but Letterboxd's, its three
/// dots drawn for BACKCORD.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Brand {
    Spotify,
    Youtube,
    Twitch,
    Steam,
    Xbox,
    Playstation,
    Battlenet,
    Reddit,
    X,
    Tiktok,
    Instagram,
    Facebook,
    Crunchyroll,
    EpicGames,
    RiotGames,
    LeagueOfLegends,
    Letterboxd,
    Bluesky,
    Roblox,
    Paypal,
    Ebay,
    Bungie,
    Mastodon,
    AmazonMusic,
}

impl Brand {
    fn svg(self) -> &'static str {
        macro_rules! brand {
            ($file:literal) => {
                include_str!(concat!("../icons/brand-", $file, ".svg"))
            };
        }
        match self {
            Brand::Spotify => brand!("spotify"),
            Brand::Youtube => brand!("youtube"),
            Brand::Twitch => brand!("twitch"),
            Brand::Steam => brand!("steam"),
            Brand::Xbox => brand!("xbox"),
            Brand::Playstation => brand!("playstation"),
            Brand::Battlenet => brand!("battlenet"),
            Brand::Reddit => brand!("reddit"),
            Brand::X => brand!("twitter"),
            Brand::Tiktok => brand!("tiktok"),
            Brand::Instagram => brand!("instagram"),
            Brand::Facebook => brand!("facebook"),
            Brand::Crunchyroll => brand!("crunchyroll"),
            Brand::EpicGames => brand!("epicgames"),
            Brand::RiotGames => brand!("riotgames"),
            Brand::LeagueOfLegends => brand!("leagueoflegends"),
            Brand::Letterboxd => brand!("letterboxd"),
            Brand::Bluesky => brand!("bluesky"),
            Brand::Roblox => brand!("roblox"),
            Brand::Paypal => brand!("paypal"),
            Brand::Ebay => brand!("ebay"),
            Brand::Bungie => brand!("bungie"),
            Brand::Mastodon => brand!("mastodon"),
            Brand::AmazonMusic => brand!("amazonmusic"),
        }
    }

    /// The logo of a connection's service as Discord names it (`spotify`,
    /// `crunchyroll`, `domain`) and the colour it's drawn in: the brand's,
    /// or none for a logo in the text's colour, as a black one would vanish
    /// on a dark theme.
    pub fn of(kind: &str) -> Option<(Icon, Option<u32>)> {
        let brand = |brand: Brand, rgb: Option<u32>| Some((Icon::Brand(brand), rgb));
        match kind {
            "spotify" => brand(Brand::Spotify, Some(0x1DB954)),
            "youtube" => brand(Brand::Youtube, Some(0xFF0000)),
            "twitch" => brand(Brand::Twitch, Some(0x9146FF)),
            "steam" => brand(Brand::Steam, None),
            "xbox" => brand(Brand::Xbox, Some(0x107C10)),
            "playstation" => brand(Brand::Playstation, Some(0x0070D1)),
            "battlenet" => brand(Brand::Battlenet, Some(0x148EFF)),
            "reddit" => brand(Brand::Reddit, Some(0xFF4500)),
            "twitter" | "x" => brand(Brand::X, None),
            "tiktok" => brand(Brand::Tiktok, None),
            "instagram" => brand(Brand::Instagram, Some(0xE4405F)),
            "facebook" => brand(Brand::Facebook, Some(0x0866FF)),
            "crunchyroll" => brand(Brand::Crunchyroll, Some(0xF47521)),
            "epicgames" => brand(Brand::EpicGames, None),
            "riotgames" => brand(Brand::RiotGames, Some(0xEB0029)),
            "leagueoflegends" => brand(Brand::LeagueOfLegends, Some(0xC28F2C)),
            "letterboxd" => brand(Brand::Letterboxd, Some(0x00C030)),
            "bluesky" => brand(Brand::Bluesky, Some(0x0285FF)),
            "roblox" => brand(Brand::Roblox, None),
            "paypal" => brand(Brand::Paypal, Some(0x009CDE)),
            "ebay" => brand(Brand::Ebay, Some(0xE53238)),
            "bungie" => brand(Brand::Bungie, None),
            "mastodon" => brand(Brand::Mastodon, Some(0x6364FF)),
            "amazonmusic" | "amazon-music" => brand(Brand::AmazonMusic, Some(0x25D1DA)),
            "github" => Some((Icon::GitHub, None)),
            "domain" => Some((Icon::Globe, None)),
            _ => None,
        }
    }
}

/// How far a neon halo reaches out past an icon `size` across, each side.
pub fn halo_pad(size: u32) -> u32 {
    (size * 3 / 10).clamp(3, 8)
}

/// A neon halo for the icon `svg` at `size` in `rgb`: its shape, blurred
/// soft (three box blurs, near a Gaussian's), in its own colour, stronger
/// with `level` (1 to 10), on a square [`halo_pad`] wider each side.
#[cfg(test)]
fn halo(svg: &str, size: u32, rgb: u32, level: u8) -> canvas::Canvas {
    halo_around(canvas::svg_icon(svg, size, rgb), size, rgb, level)
}

/// A neon halo round `icon`, drawn `size` square, as [`halo`] makes.
fn halo_around(icon: canvas::Canvas, size: u32, rgb: u32, level: u8) -> canvas::Canvas {
    let pad = halo_pad(size);
    let side = size + 2 * pad;
    let (wide, inner) = (side as usize, size as usize);
    let mut alpha = vec![0.0f32; wide * wide];
    for y in 0..inner {
        for x in 0..inner {
            alpha[(y + pad as usize) * wide + x + pad as usize] =
                f32::from(icon.pixels[(y * inner + x) * 4 + 3]) / 255.0;
        }
    }
    let radius = (pad as usize / 2).max(1);
    for _ in 0..3 {
        blur(&mut alpha, wide, radius);
    }
    let gain = 0.6 + 0.12 * f32::from(level);
    let [r, g, b] = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let mut canvas = canvas::Canvas::new(side, side);
    for (pixel, &a) in canvas.pixels.chunks_exact_mut(4).zip(&alpha) {
        let a = (a * gain).min(0.85);
        let scale = |c: u8| (f32::from(c) * a).round() as u8;
        pixel.copy_from_slice(&[scale(b), scale(g), scale(r), (a * 255.0).round() as u8]);
    }
    canvas
}

/// One box blur of `radius` across and down a square `side` wide.
fn blur(values: &mut [f32], side: usize, radius: usize) {
    let mut line = vec![0.0f32; side];
    let window = (2 * radius + 1) as f32;
    for across in [true, false] {
        for row in 0..side {
            let at = |i: usize| {
                if across {
                    row * side + i
                } else {
                    i * side + row
                }
            };
            for (i, slot) in line.iter_mut().enumerate() {
                let from = i.saturating_sub(radius);
                let to = (i + radius).min(side - 1);
                *slot = (from..=to).map(|j| values[at(j)]).sum::<f32>() / window;
            }
            for (i, &value) in line.iter().enumerate() {
                values[at(i)] = value;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Custom icons

impl Icon {
    /// Every icon but the linked services' logos, as Themes' Icons lists
    /// them to put a picture of one's own in place of.
    pub const ALL: [Self; 225] = [
        Self::Heart,
        Self::HeartFilled,
        Self::SkipBack,
        Self::SkipForward,
        Self::Rewind,
        Self::SkipAhead,
        Self::SmilePlus,
        Self::Smile,
        Self::Pencil,
        Self::Reply,
        Self::Copy,
        Self::TextSelect,
        Self::Trash,
        Self::Thread,
        Self::Bell,
        Self::Pin,
        Self::Bookmark,
        Self::BookmarkFilled,
        Self::Flag,
        Self::Filter,
        Self::Camera,
        Self::Quests,
        Self::Orbs,
        Self::Users,
        Self::X,
        Self::Scissors,
        Self::Paste,
        Self::Plus,
        Self::Crown,
        Self::Gamepad,
        Self::GamepadOff,
        Self::Timestamp,
        Self::Monitor,
        Self::OwnWindow,
        Self::Smartphone,
        Self::Globe,
        Self::VrHeadset,
        Self::Music,
        Self::Tv,
        Self::Video,
        Self::Trophy,
        Self::Logo,
        Self::TriangleAlert,
        Self::Check,
        Self::Tick,
        Self::Lock,
        Self::Folder,
        Self::Speaker,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::ChevronRight,
        Self::UserPlus,
        Self::Calendar,
        Self::CalendarFilled,
        Self::MarkRead,
        Self::NoticeNotch,
        Self::SquarePen,
        Self::Inbox,
        Self::Hash,
        Self::HashLock,
        Self::HashWarning,
        Self::Voice,
        Self::VoiceLock,
        Self::VoiceWarning,
        Self::Forum,
        Self::ForumLock,
        Self::ForumWarning,
        Self::Announcement,
        Self::AnnouncementLock,
        Self::AnnouncementWarning,
        Self::Media,
        Self::MediaLock,
        Self::MediaWarning,
        Self::Stage,
        Self::StageLock,
        Self::Rules,
        Self::Dm,
        Self::Phone,
        Self::Mic,
        Self::MicOff,
        Self::Keyboard,
        Self::Headphones,
        Self::HeadphoneOff,
        Self::Settings,
        Self::Community,
        Self::Verified,
        Self::Scallop,
        Self::CircleInfoFilled,
        Self::MessageCircleWarning,
        Self::ClockWarning,
        Self::UserWarning,
        Self::MessageCircleX,
        Self::CircleCheckFilled,
        Self::CircleXFilled,
        Self::EllipsisVertical,
        Self::MessageCirclePlus,
        Self::UserCheck,
        Self::CaptionMin,
        Self::CaptionMax,
        Self::CaptionRestore,
        Self::CaptionClose,
        Self::Id,
        Self::History,
        Self::Forward,
        Self::BellOff,
        Self::User,
        Self::Ellipsis,
        Self::ChartBar,
        Self::Search,
        Self::ArrowsUpDown,
        Self::ForumPost,
        Self::ReplySpine,
        Self::File,
        Self::Download,
        Self::PlayMark,
        Self::Play,
        Self::Pause,
        Self::Volume,
        Self::VolumeLow,
        Self::VolumeOff,
        Self::Link,
        Self::Chain,
        Self::Eye,
        Self::EyeOff,
        Self::Gif,
        Self::Sticker,
        Self::Star,
        Self::StarFilled,
        Self::Clock,
        Self::MessageCircle,
        Self::Chat,
        Self::PinOff,
        Self::CircleStop,
        Self::CirclePlus,
        Self::TrendingUp,
        Self::Add,
        Self::ChevronLeft,
        Self::Square,
        Self::Gem,
        Self::Hand,
        Self::Discord,
        Self::PhoneOff,
        Self::ScreenShare,
        Self::ScreenShareOff,
        Self::Soundboard,
        Self::VideoOff,
        Self::Maximize,
        Self::Minimize,
        Self::SignalHigh,
        Self::SignalMedium,
        Self::SignalLow,
        Self::NoiseBars,
        Self::NoiseBarsOff,
        Self::Palette,
        Self::Help,
        Self::Incognito,
        Self::Explore,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Minus,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::Restore,
        Self::Refresh,
        Self::LogOut,
        Self::UserPen,
        Self::Ban,
        Self::GitHub,
        Self::Image,
        Self::Shop,
        Self::Brush,
        Self::Pen,
        Self::ChevronsRight,
        Self::Shield,
        Self::ShieldUser,
        Self::Puzzle,
        Self::ClipboardList,
        Self::ListNumbered,
        Self::ListSearch,
        Self::ServerGrid,
        Self::Tag,
        Self::UserNew,
        Self::Gavel,
        Self::StickyNote,
        Self::Slash,
        Self::Send,
        Self::Eyedropper,
        Self::Circle,
        Self::Eraser,
        Self::Undo,
        Self::Redo,
        Self::Flip,
        Self::Rotate,
        Self::ImagePlus,
        Self::StickerSlot,
        Self::Moon,
        Self::Sun,
        Self::Dice,
        Self::AtSign,
        Self::UserMinus,
        Self::UserX,
        Self::ArrowDown,
        Self::Envelope,
        Self::ListPlus,
        Self::Lines,
        Self::Robot,
        Self::CircleX,
        Self::CircleCheck,
        Self::ClockAlert,
        Self::MessageX,
        Self::Webhook,
        Self::FolderPlus,
        Self::CopyPlus,
        Self::Clips,
        Self::FileArchive,
        Self::FileAudio,
        Self::FileCode,
        Self::FileDocument,
        Self::FileImage,
        Self::FilePdf,
        Self::FileSpreadsheet,
        Self::FileUnknown,
        Self::FileVideo,
        Self::Backy,
        Self::BackyLarge,
    ];
}

/// The side a custom icon's frames are kept at, before they're drawn at
/// each size an icon shows at.
pub const CUSTOM_SIDE: u32 = 128;

/// A picture of one's own in place of an icon (Themes → Icons): its
/// frames, each straight RGBA [`CUSTOM_SIDE`] square, and how long each
/// shows; one for a still picture. Drawn at each size once per frame.
pub struct Custom {
    frames: Vec<(Vec<u8>, Duration)>,
    total: Duration,
    drawn: Mutex<HashMap<(u32, usize), Handle>>,
}

impl Custom {
    /// From frames [`CUSTOM_SIDE`] square; none without one of that size.
    pub fn new(frames: Vec<(Vec<u8>, Duration)>) -> Option<Self> {
        let length = (CUSTOM_SIDE * CUSTOM_SIDE * 4) as usize;
        if frames.is_empty() || frames.iter().any(|(pixels, _)| pixels.len() != length) {
            return None;
        }
        // Browsers show a GIF's frames at least 20 ms each.
        let frames: Vec<_> = frames
            .into_iter()
            .map(|(pixels, delay)| (pixels, delay.max(Duration::from_millis(20))))
            .collect();
        let total = frames.iter().map(|(_, delay)| *delay).sum();
        Some(Self {
            frames,
            total,
            drawn: Mutex::default(),
        })
    }

    /// Whether it moves: more than one frame.
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// The frame showing at `now`, all custom icons in step, and how long
    /// until the next.
    fn frame_at(&self, now: Instant) -> (usize, Duration) {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        let gone = now.saturating_duration_since(*START).as_nanos();
        let mut at = gone % self.total.as_nanos().max(1);
        for (index, (_, delay)) in self.frames.iter().enumerate() {
            if at < delay.as_nanos() {
                let gone = Duration::from_nanos(u64::try_from(at).unwrap_or(0));
                return (index, delay.saturating_sub(gone));
            }
            at -= delay.as_nanos();
        }
        (0, self.total)
    }

    /// The frame showing now, `size` square.
    pub fn handle(&self, size: u32) -> Handle {
        self.shown(size, Instant::now()).0
    }

    /// The frame showing at `now`, `size` square, and when the next does.
    fn shown(&self, size: u32, now: Instant) -> (Handle, Instant) {
        let (frame, left) = self.frame_at(now);
        (self.frame(size, frame), now + left)
    }

    fn frame(&self, size: u32, frame: usize) -> Handle {
        let mut drawn = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        drawn
            .entry((size, frame))
            .or_insert_with(|| {
                let mut pixels = fit(&self.frames[frame].0, CUSTOM_SIDE, size.max(1));
                canvas::to_native(&mut pixels);
                Handle::from_rgba(size.max(1), size.max(1), pixels)
            })
            .clone()
    }
}

/// Straight RGBA `from` square to `to` square: each pixel the average of
/// those it covers, weighted by their alpha so edges don't darken.
pub fn fit(pixels: &[u8], from: u32, to: u32) -> Vec<u8> {
    let mut out = vec![0u8; (to * to * 4) as usize];
    let scale = from as f32 / to as f32;
    for y in 0..to {
        let (top, bottom) = span(y, scale, from);
        for x in 0..to {
            let (left, right) = span(x, scale, from);
            let mut sum = [0f32; 4];
            let mut count = 0f32;
            for sy in top..bottom {
                for sx in left..right {
                    let at = ((sy * from + sx) * 4) as usize;
                    let alpha = f32::from(pixels[at + 3]);
                    for channel in 0..3 {
                        sum[channel] += f32::from(pixels[at + channel]) * alpha;
                    }
                    sum[3] += alpha;
                    count += 1.0;
                }
            }
            let at = ((y * to + x) * 4) as usize;
            if sum[3] > 0.0 {
                for channel in 0..3 {
                    out[at + channel] = (sum[channel] / sum[3]).round().clamp(0.0, 255.0) as u8;
                }
                out[at + 3] = (sum[3] / count).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// The source pixels a destination pixel covers, at least one.
fn span(at: u32, scale: f32, from: u32) -> (u32, u32) {
    let start = ((at as f32 * scale) as u32).min(from - 1);
    let end = (((at + 1) as f32 * scale).ceil() as u32).clamp(start + 1, from);
    (start, end)
}

static CUSTOMS: LazyLock<RwLock<HashMap<Icon, Arc<Custom>>>> = LazyLock::new(Default::default);

/// Puts `custom` in place of `icon`, or with none, its own drawing back.
pub fn set_custom(icon: Icon, custom: Option<Custom>) {
    let mut customs = CUSTOMS.write().unwrap_or_else(PoisonError::into_inner);
    match custom {
        Some(custom) => customs.insert(icon, Arc::new(custom)),
        None => customs.remove(&icon),
    };
    SOME_MOVE.store(
        customs.values().any(|custom| custom.animated()),
        Ordering::Relaxed,
    );
    drop(customs);
    let mut given = GIVEN.write().unwrap_or_else(PoisonError::into_inner);
    given.retain(|_, (other, _)| *other != icon);
}

/// The picture in place of `icon`, if one is.
pub fn custom(icon: Icon) -> Option<Arc<Custom>> {
    CUSTOMS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&icon)
        .cloned()
}

/// Whether some icon's picture moves: with none, no picture drawn is looked
/// up among them.
static SOME_MOVE: AtomicBool = AtomicBool::new(false);

/// The frames of moving icons given out to be drawn: whose, and how large.
static GIVEN: LazyLock<RwLock<HashMap<Id, (Icon, u32)>>> = LazyLock::new(Default::default);

/// Whether moving icons play, as the window's other moving pictures do.
static PLAY: Shared<bool> = Shared::<bool>::new(false);

/// Has icons that move play, or show the frame they were given out at.
pub fn set_customs_play(on: bool) {
    PLAY.store(on);
}

pub(crate) fn customs_play() -> bool {
    PLAY.load()
}

fn remember(icon: Icon, size: u32, frame: &Handle) {
    let known = |given: &HashMap<Id, (Icon, u32)>| given.contains_key(&frame.id());
    if !known(&GIVEN.read().unwrap_or_else(PoisonError::into_inner)) {
        let mut given = GIVEN.write().unwrap_or_else(PoisonError::into_inner);
        given.insert(frame.id(), (icon, size));
    }
}

/// An icon that moves, at a size: what `widgets::Pic` draws frame after
/// frame from the one it was given.
#[derive(Clone)]
pub(crate) struct Moves {
    custom: Arc<Custom>,
    size: u32,
}

impl Moves {
    #[cfg(test)]
    pub(crate) fn new(custom: Custom, size: u32) -> Self {
        Self {
            custom: Arc::new(custom),
            size,
        }
    }

    /// The frame it shows at `now`, and when the next does.
    pub(crate) fn shown(&self, now: Instant) -> (Handle, Instant) {
        self.custom.shown(self.size, now)
    }
}

/// The moving icon `handle` is a frame of, if it's one.
pub(crate) fn moves(handle: &Handle) -> Option<Moves> {
    if !SOME_MOVE.load(Ordering::Relaxed) {
        return None;
    }
    let given = GIVEN.read().unwrap_or_else(PoisonError::into_inner);
    let (icon, size) = given.get(&handle.id()).copied()?;
    drop(given);
    let custom = custom(icon).filter(|custom| custom.animated())?;
    Some(Moves { custom, size })
}

/// What `handle` shows now, for what draws it in its own way at each frame
/// of the window: a moving icon's newest frame, else itself.
pub(crate) fn newest(handle: &Handle) -> Handle {
    moves(handle)
        .filter(|_| customs_play())
        .map_or_else(|| handle.clone(), |moves| moves.shown(Instant::now()).0)
}

/// Whether some icon's picture moves.
pub fn customs_move() -> bool {
    CUSTOMS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .values()
        .any(|custom| custom.animated())
}

// ---------------------------------------------------------------------------
// Icon packs

/// A drawing for every icon at once, as Themes' Icons offers them: the
/// client's own, or 8-bit pixel art. A picture of one's own for an icon
/// still goes over either.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Pack {
    #[default]
    Default,
    /// Pixelarticons (`icons/pixel/`, MIT) where one matches, and for the
    /// rest the icon's own drawing on a 16 pixel grid; each drawn with no
    /// smoothing and blown up pixel by pixel.
    Pixel,
    /// Glossy: shaded top to bottom, a dark outline and a drop shadow, as
    /// the icons of 2001 (Windows XP's theme).
    Glossy,
    /// Bubble: bright, a glossy shine over the top and a soft white glow
    /// (Frutiger Aero's).
    Bubble,
    /// Glass: a sheen across the top and a sky-blue glow (Windows 7's).
    Glass,
}

impl Pack {
    pub const ALL: [Pack; 5] = [
        Pack::Default,
        Pack::Pixel,
        Pack::Glossy,
        Pack::Bubble,
        Pack::Glass,
    ];

    /// Its key in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Pack::Default => "default",
            Pack::Pixel => "8bit",
            Pack::Glossy => "glossy",
            Pack::Bubble => "bubble",
            Pack::Glass => "glass",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pack::Default => "Default",
            Pack::Pixel => "8-bit",
            Pack::Glossy => "Glossy",
            Pack::Bubble => "Bubble",
            Pack::Glass => "Glass",
        }
    }

    /// The pack a key names; the default for none it knows.
    pub fn from_key(key: &str) -> Self {
        Pack::ALL
            .into_iter()
            .find(|pack| pack.key() == key)
            .unwrap_or_default()
    }
}

static PACK: crate::shared::Shared<u8> = crate::shared::Shared::<u8>::new(0);

/// Draws every icon from `pack` from now on.
pub fn set_pack(pack: Pack) {
    PACK.store(pack as u8);
}

/// The pack icons are drawn from.
pub fn pack() -> Pack {
    match PACK.load() {
        1 => Pack::Pixel,
        2 => Pack::Glossy,
        3 => Pack::Bubble,
        4 => Pack::Glass,
        _ => Pack::Default,
    }
}

/// How thick the icons' shapes are, as Themes' Icons offers it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Weight {
    Thin,
    /// As they're drawn.
    #[default]
    Normal,
    Bold,
}

impl Weight {
    pub const ALL: [Weight; 3] = [Weight::Thin, Weight::Normal, Weight::Bold];

    /// Its key in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Weight::Thin => "thin",
            Weight::Normal => "normal",
            Weight::Bold => "bold",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Weight::Thin => "Thin",
            Weight::Normal => "Normal",
            Weight::Bold => "Bold",
        }
    }

    /// The weight a key names; normal for none it knows.
    pub fn from_key(key: &str) -> Self {
        Weight::ALL
            .into_iter()
            .find(|weight| weight.key() == key)
            .unwrap_or_default()
    }

    /// How far a shape's edge moves out, or in, on a 24-unit icon: a line of
    /// 2 units becomes 1.4 or 2.7.
    fn reach(self) -> f32 {
        match self {
            Weight::Thin => -0.3,
            Weight::Normal => 0.0,
            Weight::Bold => 0.35,
        }
    }
}

static WEIGHT: Shared<u8> = Shared::<u8>::new(Weight::Normal as u8);

/// Draws every icon at `weight` from now on.
pub fn set_weight(weight: Weight) {
    WEIGHT.store(weight as u8);
}

/// The weight icons are drawn at.
pub fn weight() -> Weight {
    match WEIGHT.load() {
        0 => Weight::Thin,
        2 => Weight::Bold,
        _ => Weight::Normal,
    }
}

/// The side an icon's shape is worked at, at least, before it's brought to
/// its size: edges move there by fractions of a pixel of the size shown.
const WEIGHED_SIDE: u32 = 192;
/// How much of its ink a thin icon keeps, in percent: one whose fine lines
/// would go stays as it's drawn.
const WEIGHED_KEEPS: u64 = 45;

impl Icon {
    /// Whether [`Weight`] changes it: not others' logos, Backy, nor the marks
    /// measured to the pixel (the title bar's and a reply's line).
    fn weighs(self) -> bool {
        !matches!(
            self,
            Icon::Brand(_)
                | Icon::Logo
                | Icon::Discord
                | Icon::GitHub
                | Icon::Backy
                | Icon::BackyLarge
                | Icon::Verified
                | Icon::Scallop
                | Icon::ReplySpine
                | Icon::CaptionMin
                | Icon::CaptionMax
                | Icon::CaptionRestore
                | Icon::CaptionClose
        )
    }
}

/// `icon`, drawn by `svg`, at `size` in `rgb` and at the weight chosen: its
/// shape is drawn several times larger, its edges moved in or out by the
/// same step all round, then each pixel shown takes the part of it that's
/// covered, so it's as sharp as the drawing itself at every size.
fn weighed(icon: Icon, svg: &str, size: u32, rgb: u32) -> canvas::Canvas {
    let reach = weight().reach();
    if reach == 0.0 || !icon.weighs() || size == 0 {
        return canvas::svg_icon(svg, size, rgb);
    }
    let finer = WEIGHED_SIDE.div_ceil(size);
    let side = (size * finer) as usize;
    let drawn: Vec<u8> = canvas::svg_icon(svg, side as u32, rgb)
        .pixels
        .chunks_exact(4)
        .map(|pixel| pixel[3])
        .collect();
    let moved = moved(&drawn, side, reach * side as f32 / 24.0);
    let ink = |shape: &[u8]| shape.iter().map(|&a| u64::from(a)).sum::<u64>();
    if ink(&moved) * 100 < ink(&drawn) * WEIGHED_KEEPS {
        return canvas::svg_icon(svg, size, rgb);
    }
    let [r, g, b] = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let mut canvas = canvas::Canvas::new(size, size);
    let (wide, finer) = (size as usize, finer as usize);
    let parts = (finer * finer) as u32;
    for (at, pixel) in canvas.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (at % wide * finer, at / wide * finer);
        let covered: u32 = (y..y + finer)
            .flat_map(|y| &moved[y * side + x..][..finer])
            .map(|&a| u32::from(a))
            .sum();
        let a = (covered + parts / 2) / parts;
        let scale = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
        pixel.copy_from_slice(&[scale(b), scale(g), scale(r), a as u8]);
    }
    canvas
}

/// The shape `drawn`, `side` square, with its edges `reach` pixels further
/// out, or in below zero: each pixel takes the most, or the least, of those
/// within a disc that wide.
fn moved(drawn: &[u8], side: usize, reach: f32) -> Vec<u8> {
    let out = reach > 0.0;
    let far = reach.abs();
    let whole = far.floor() as isize;
    let disc: Vec<(isize, isize)> = (-whole..=whole)
        .flat_map(|dy| (-whole..=whole).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| ((dx * dx + dy * dy) as f32) <= far * far)
        .collect();
    let edge = side as isize;
    let mut moved = Vec::with_capacity(drawn.len());
    for y in 0..edge {
        for x in 0..edge {
            let mut kept = drawn[(y * edge + x) as usize];
            for &(dx, dy) in &disc {
                // Nothing past this to find.
                if kept == if out { 255 } else { 0 } {
                    break;
                }
                let (x, y) = (x + dx, y + dy);
                // Past the picture there's none of it: only what grows
                // looks there, and finds nothing.
                if !(0..edge).contains(&x) || !(0..edge).contains(&y) {
                    continue;
                }
                let near = drawn[(y * edge + x) as usize];
                kept = if out { kept.max(near) } else { kept.min(near) };
            }
            moved.push(kept);
        }
    }
    moved
}

/// The grids the 8-bit pack draws on: Pixelarticons' own, and the one an
/// icon without a match is drawn on from its usual drawing.
const PIXEL_GRID: u32 = 24;
const MADE_GRID: u32 = 16;
/// How covered a pixel of the small grid must be to be drawn, out of 255.
const PIXEL_SOLID: u8 = 110;

impl Icon {
    /// The grid of an icon that is pixel art of its own, Backy: drawn on
    /// it and blown up nearest-neighbour at every size and in every pack,
    /// so its pixels stay whole.
    pub fn grid(self) -> Option<u32> {
        match self {
            Icon::Backy => Some(20),
            Icon::BackyLarge => Some(48),
            _ => None,
        }
    }

    /// Its Pixelarticons drawing in the 8-bit pack, if one matches it.
    fn pixel_art(self) -> Option<&'static str> {
        macro_rules! pixel {
            ($file:literal) => {
                include_str!(concat!("../icons/pixel/", $file))
            };
        }
        Some(match self {
            Icon::Heart => pixel!("heart.svg"),
            Icon::Smile => pixel!("smile.svg"),
            Icon::Pencil => pixel!("pencil.svg"),
            Icon::Reply => pixel!("corner-up-left.svg"),
            Icon::Copy => pixel!("copy.svg"),
            Icon::TextSelect => pixel!("text-cursor.svg"),
            Icon::Trash => pixel!("trash.svg"),
            Icon::Thread => pixel!("comment-text.svg"),
            Icon::Bell => pixel!("bell.svg"),
            Icon::Bookmark => pixel!("bookmark.svg"),
            Icon::Flag => pixel!("flag.svg"),
            Icon::Filter => pixel!("filter.svg"),
            Icon::Camera => pixel!("camera.svg"),
            Icon::Users => pixel!("users.svg"),
            Icon::X => pixel!("close.svg"),
            Icon::Scissors => pixel!("scissors.svg"),
            Icon::Paste => pixel!("clipboard.svg"),
            Icon::Crown => pixel!("crown.svg"),
            Icon::Gamepad => pixel!("gamepad.svg"),
            Icon::Timestamp => pixel!("date-time.svg"),
            Icon::Monitor => pixel!("monitor.svg"),
            Icon::Smartphone => pixel!("smartphone.svg"),
            Icon::Globe => pixel!("globe.svg"),
            Icon::Music => pixel!("music.svg"),
            Icon::Tv => pixel!("tv.svg"),
            Icon::Video => pixel!("video.svg"),
            Icon::Trophy => pixel!("trophy.svg"),
            Icon::Check => pixel!("check.svg"),
            Icon::Tick => pixel!("check.svg"),
            Icon::Lock => pixel!("lock.svg"),
            Icon::Folder => pixel!("folder.svg"),
            Icon::Speaker => pixel!("volume-3.svg"),
            Icon::ChevronDown => pixel!("chevron-down.svg"),
            Icon::ChevronUp => pixel!("chevron-up.svg"),
            Icon::ChevronRight => pixel!("chevron-right.svg"),
            Icon::ChevronLeft => pixel!("chevron-left.svg"),
            Icon::UserPlus => pixel!("user-plus.svg"),
            Icon::Calendar => pixel!("calendar.svg"),
            Icon::MarkRead => pixel!("check-double.svg"),
            Icon::SquarePen => pixel!("pen-square.svg"),
            Icon::Inbox => pixel!("inbox.svg"),
            Icon::Hash => pixel!("hash.svg"),
            Icon::Voice => pixel!("volume-2.svg"),
            Icon::Forum => pixel!("message-text.svg"),
            Icon::Announcement => pixel!("megaphone.svg"),
            Icon::Media => pixel!("image.svg"),
            Icon::Dm => pixel!("message.svg"),
            Icon::Phone => pixel!("phone.svg"),
            Icon::Mic => pixel!("mic.svg"),
            Icon::MicOff => pixel!("mic-off.svg"),
            Icon::Keyboard => pixel!("keyboard.svg"),
            Icon::Headphones => pixel!("headphone.svg"),
            Icon::Settings => pixel!("settings-cog.svg"),
            Icon::Community => pixel!("building-community.svg"),
            Icon::CircleInfoFilled => pixel!("circle-info-solid.svg"),
            Icon::EllipsisVertical => pixel!("more-vertical.svg"),
            Icon::Id => pixel!("membercard.svg"),
            Icon::Forward => pixel!("forward.svg"),
            Icon::BellOff => pixel!("bell-off.svg"),
            Icon::User => pixel!("user.svg"),
            Icon::Ellipsis => pixel!("more-horizontal.svg"),
            Icon::ChartBar => pixel!("chart-bar-big.svg"),
            Icon::Search => pixel!("search.svg"),
            Icon::ArrowsUpDown => pixel!("arrows-vertical.svg"),
            Icon::ForumPost => pixel!("message-text.svg"),
            Icon::File => pixel!("file.svg"),
            Icon::Download => pixel!("download.svg"),
            Icon::Play => pixel!("play.svg"),
            Icon::Pause => pixel!("pause.svg"),
            Icon::Volume => pixel!("volume-2.svg"),
            Icon::VolumeLow => pixel!("volume-1.svg"),
            Icon::VolumeOff => pixel!("volume-x.svg"),
            Icon::Link => pixel!("external-link.svg"),
            Icon::Chain => pixel!("link.svg"),
            Icon::Eye => pixel!("eye.svg"),
            Icon::EyeOff => pixel!("eye-off.svg"),
            Icon::Sticker => pixel!("sticker.svg"),
            Icon::Star => pixel!("star.svg"),
            Icon::Clock => pixel!("clock.svg"),
            Icon::MessageCircle => pixel!("message.svg"),
            Icon::Chat => pixel!("message-text.svg"),
            Icon::CircleStop => pixel!("stop.svg"),
            Icon::TrendingUp => pixel!("trending-up.svg"),
            Icon::Add => pixel!("plus.svg"),
            Icon::Square => pixel!("checkbox.svg"),
            Icon::Gem => pixel!("diamond-gem.svg"),
            Icon::Hand => pixel!("hand.svg"),
            Icon::Discord => pixel!("discord.svg"),
            Icon::Maximize => pixel!("expand.svg"),
            Icon::Minimize => pixel!("collapse.svg"),
            Icon::SignalHigh => pixel!("cellular-signal-3.svg"),
            Icon::SignalMedium => pixel!("cellular-signal-2.svg"),
            Icon::SignalLow => pixel!("cellular-signal-1.svg"),
            Icon::NoiseBars => pixel!("audio-waveform.svg"),
            Icon::Palette => pixel!("colors-swatch.svg"),
            Icon::Help => pixel!("circle-question.svg"),
            Icon::Explore => pixel!("compass.svg"),
            Icon::ArrowLeft => pixel!("arrow-left.svg"),
            Icon::ArrowRight => pixel!("arrow-right.svg"),
            Icon::Minus => pixel!("minus.svg"),
            Icon::ZoomIn => pixel!("zoom-in.svg"),
            Icon::ZoomOut => pixel!("zoom-out.svg"),
            Icon::Refresh => pixel!("reload.svg"),
            Icon::LogOut => pixel!("logout.svg"),
            Icon::Ban => pixel!("cancel.svg"),
            Icon::GitHub => pixel!("github.svg"),
            Icon::Image => pixel!("image.svg"),
            Icon::Shop => pixel!("store.svg"),
            Icon::Brush => pixel!("brush.svg"),
            Icon::Shield => pixel!("shield.svg"),
            Icon::StickyNote => pixel!("sticky-note.svg"),
            Icon::Send => pixel!("send.svg"),
            Icon::Eyedropper => pixel!("pipette.svg"),
            Icon::Moon => pixel!("moon.svg"),
            Icon::Sun => pixel!("sun.svg"),
            Icon::AtSign => pixel!("at-sign.svg"),
            Icon::UserMinus => pixel!("user-minus.svg"),
            Icon::UserX => pixel!("user-x.svg"),
            Icon::FolderPlus => pixel!("folder-plus.svg"),
            Icon::Clips => pixel!("clapperboard.svg"),
            Icon::Plus => pixel!("plus-box.svg"),
            Icon::CirclePlus => pixel!("plus-box.svg"),
            Icon::Rules => pixel!("notes.svg"),
            _ => return None,
        })
    }
}

impl Pack {
    /// Whether it redraws each icon's pixels with a finish of its own.
    fn styled(self) -> bool {
        matches!(self, Pack::Glossy | Pack::Bubble | Pack::Glass)
    }
}

/// An icon's ink in a styled pack: a grey (the theme's usual icon ink)
/// becomes the pack's own hue at the same lightness, as those eras' icons
/// were coloured; a colour of its own (a red, a green) stays.
fn era_ink(rgb: u32, pack: Pack) -> [f32; 3] {
    let [r, g, b] = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff].map(|c| c as f32);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    if high - low > 40.0 {
        return [r, g, b];
    }
    let light = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    let hue: [f32; 3] = match pack {
        Pack::Glossy => [0x3a as f32, 0x80 as f32, 0xe8 as f32],
        Pack::Bubble => [0x2c as f32, 0xc8 as f32, 0xd8 as f32],
        _ => [0x6c as f32, 0xbc as f32, 0xff as f32],
    };
    // Light inks stay light: the hue lifted toward white by as much.
    let lift = ((light - 0.45) / 0.55).clamp(0.0, 1.0);
    let dim = (light / 0.45).clamp(0.25, 1.0);
    hue.map(|c| (c * dim + (255.0 - c * dim) * lift * 0.75).min(255.0))
}

/// `icon` at `size` in a styled pack: its shape, shaded in `rgb`'s era
/// ink, with the pack's outline, shadow, shine or glow.
fn styled(icon: Icon, size: u32, rgb: u32, pack: Pack) -> canvas::Canvas {
    let mask = weighed(icon, icon.drawing(), size, 0xff_ff_ff);
    let side = size as i32;
    let coverage = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= side || y >= side {
            return 0.0;
        }
        f32::from(mask.pixels[((y * side + x) * 4 + 3) as usize]) / 255.0
    };
    // Where the shape is, top to bottom, for the shading.
    let rows: Vec<i32> = (0..side)
        .filter(|&y| (0..side).any(|x| coverage(x, y) > 0.0))
        .collect();
    let (top, bottom) = (
        *rows.first().unwrap_or(&0) as f32,
        *rows.last().unwrap_or(&(side - 1)) as f32,
    );
    let span = (bottom - top).max(1.0);
    let ink = era_ink(rgb, pack);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let white = [255.0; 3];
    let black = [0.0; 3];
    let to_u32 = |c: [f32; 3]| {
        ((c[0].round() as u32) << 16) | ((c[1].round() as u32) << 8) | c[2].round() as u32
    };
    let mut out = canvas::Canvas::new(size, size);
    // Under the shape: its shadow or its glow.
    let thick = (size as f32 / 24.0).max(1.0);
    for y in 0..side {
        for x in 0..side {
            let (under, ink_under) = match pack {
                Pack::Glossy => {
                    // Its drop shadow, then a dark line round it.
                    let o = thick.round() as i32;
                    let shadow = coverage(x - o, y - o) * 0.4;
                    if shadow > 0.0 {
                        out.over(x as u32, y as u32, canvas::Ink(0x00_00_00, 1.0), shadow);
                    }
                    let ring = [
                        (-1, 0),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, 1),
                        (-1, 1),
                        (1, -1),
                    ]
                    .iter()
                    .map(|&(dx, dy)| coverage(x + dx, y + dy))
                    .fold(0.0_f32, f32::max);
                    (ring * 0.9, to_u32(mix(ink, black, 0.7)))
                }
                _ => {
                    let reach = (thick * 1.5).round() as i32;
                    let mut most: f32 = 0.0;
                    for dy in -reach..=reach {
                        for dx in -reach..=reach {
                            let d = ((dx * dx + dy * dy) as f32).sqrt();
                            if d <= reach as f32 {
                                most = most.max(
                                    coverage(x + dx, y + dy) * (1.0 - d / (reach as f32 + 1.0)),
                                );
                            }
                        }
                    }
                    let glow = if pack == Pack::Bubble {
                        0xff_ff_ff
                    } else {
                        0x9f_dc_ff
                    };
                    (most * 0.55, glow)
                }
            };
            if under > 0.0 {
                out.over(x as u32, y as u32, canvas::Ink(ink_under, 1.0), under);
            }
        }
    }
    for y in 0..side {
        for x in 0..side {
            let a = coverage(x, y);
            if a <= 0.0 {
                continue;
            }
            let t = (y as f32 - top) / span;
            let mut colour = match pack {
                // Lit from above: lighter at the top, darker at the foot.
                Pack::Glossy => {
                    if t < 0.5 {
                        mix(ink, white, (0.5 - t) * 0.9)
                    } else {
                        mix(ink, black, (t - 0.5) * 0.6)
                    }
                }
                Pack::Bubble => mix(mix(ink, white, 0.25), ink, t),
                _ => mix(mix(ink, white, 0.15), mix(ink, black, 0.15), t),
            };
            // The shine over the top part.
            let shine = match pack {
                Pack::Bubble => (1.0 - t / 0.45).max(0.0) * 0.55,
                Pack::Glass => (1.0 - t / 0.4).max(0.0) * 0.35,
                _ => 0.0,
            };
            colour = mix(colour, white, shine);
            out.over(x as u32, y as u32, canvas::Ink(to_u32(colour), 1.0), a);
        }
    }
    out
}

/// `icon` in the 8-bit pack at `size`, in `rgb` or with none in its own
/// colours: drawn on its small grid, each pixel either solid or clear, then
/// blown up nearest-neighbour so its edges stay sharp.
fn pixelated(icon: Icon, size: u32, rgb: Option<u32>) -> canvas::Canvas {
    let (svg, grid) = match (icon.grid(), icon.pixel_art()) {
        (Some(grid), _) => (icon.drawing(), grid),
        (None, Some(svg)) => (svg, PIXEL_GRID),
        (None, None) => (icon.drawing(), MADE_GRID),
    };
    let mut small = match rgb {
        Some(rgb) => canvas::svg_icon(svg, grid, rgb),
        None => canvas::svg_drawn(svg, grid),
    };
    for pixel in small.pixels.chunks_exact_mut(4) {
        let a = pixel[3];
        if a < PIXEL_SOLID {
            pixel.copy_from_slice(&[0; 4]);
        } else if let Some(rgb) = rgb {
            pixel.copy_from_slice(&[rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 255]);
        } else {
            for channel in &mut pixel[..3] {
                *channel =
                    ((u16::from(*channel) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
            }
            pixel[3] = 255;
        }
    }
    let size = size.max(1);
    let mut canvas = canvas::Canvas::new(size, size);
    for y in 0..size {
        let from_y = y * grid / size;
        for x in 0..size {
            let from_x = x * grid / size;
            let from = ((from_y * grid + from_x) * 4) as usize;
            let to = ((y * size + x) * 4) as usize;
            canvas.pixels[to..to + 4].copy_from_slice(&small.pixels[from..from + 4]);
        }
    }
    canvas
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    #[test]
    fn the_era_packs_draw_every_icon_in_their_own_finish() {
        for pack in [Pack::Glossy, Pack::Bubble, Pack::Glass] {
            assert_eq!(Pack::from_key(pack.key()), pack);
            for icon in [Icon::Heart, Icon::Pencil, Icon::Trash, Icon::Bell] {
                let plain = canvas::svg_icon(icon.drawing(), 24, 0xb5_ba_c1);
                let drawn = styled(icon, 24, 0xb5_ba_c1, pack);
                assert!(
                    drawn.pixels.chunks_exact(4).any(|p| p[3] != 0),
                    "{pack:?} {icon:?}"
                );
                assert_ne!(drawn.pixels, plain.pixels, "{pack:?} {icon:?}");
                // A grey ink takes the pack's hue: blue over red.
                let blue = drawn
                    .pixels
                    .chunks_exact(4)
                    .filter(|p| p[3] > 200)
                    .any(|p| p[0] > p[2] + 20);
                assert!(blue, "{pack:?} {icon:?}");
            }
        }
        // A colour of its own stays its colour.
        assert_eq!(era_ink(0xff_00_00, Pack::Glossy), [255.0, 0.0, 0.0]);
    }

    #[test]
    fn the_8_bit_pack_draws_every_icon_sharp_in_its_colour() {
        assert_eq!(Pack::from_key("8bit"), Pack::Pixel);
        assert_eq!(Pack::from_key("nothing"), Pack::Default);
        let rgb = 0x20_c0_40;
        for icon in Icon::ALL {
            let drawn = pixelated(icon, 32, Some(rgb));
            let solid: Vec<_> = drawn
                .pixels
                .chunks_exact(4)
                .filter(|pixel| pixel[3] != 0)
                .collect();
            assert!(!solid.is_empty(), "{icon:?} draws");
            // No soft edges: every pixel solid in the colour, or clear.
            assert!(
                solid.iter().all(|pixel| *pixel == [0x40, 0xc0, 0x20, 255]),
                "{icon:?}"
            );
        }
        assert!(Icon::Heart.pixel_art().is_some());
        // Backy keeps his own pixels: at his grid, each of them, solid.
        let backy = pixelated(Icon::Backy, 20, Some(rgb));
        let ink = backy.pixels.chunks_exact(4).filter(|p| p[3] != 0).count();
        let path = Icon::Backy.svg().split("d=\"").nth(1).expect("its path");
        let squares: usize = path
            .split('h')
            .skip(1)
            .filter_map(|run| run.split('v').next()?.parse::<usize>().ok())
            .sum();
        assert_eq!(ink, squares, "a pixel a square");
        assert!(
            Icon::Gavel.pixel_art().is_none(),
            "made from its own drawing"
        );
        assert_ne!(
            pixelated(Icon::Heart, 20, Some(rgb)).pixels,
            canvas::svg_icon(Icon::Heart.drawing(), 20, rgb).pixels,
            "the pack changes the drawing"
        );
        // Icons drawn before the pack changed are let go.
        let icons = Icons::default();
        let _ = icons.coloured(Icon::Heart, 20, rgb);
        set_pack(Pack::Pixel);
        let _ = icons.coloured(Icon::Gem, 20, rgb);
        set_pack(Pack::Default);
        assert_eq!(icons.pack.get(), Pack::Pixel);
        assert_eq!(icons.drawn.borrow().len(), 1);
    }
}

#[cfg(test)]
mod weight_tests {
    use super::*;

    fn ink(canvas: &canvas::Canvas) -> u64 {
        canvas
            .pixels
            .chunks_exact(4)
            .map(|pixel| u64::from(pixel[3]))
            .sum()
    }

    fn at(weight: Weight, icon: Icon, size: u32) -> canvas::Canvas {
        set_weight(weight);
        let drawn = weighed(icon, icon.drawing(), size, 0xff_ff_ff);
        set_weight(Weight::Normal);
        drawn
    }

    #[test]
    fn thin_and_bold_change_every_icons_ink_at_every_scale() {
        for weight in Weight::ALL {
            assert_eq!(Weight::from_key(weight.key()), weight);
        }
        assert_eq!(Weight::from_key("nothing"), Weight::Normal);
        for icon in Icon::ALL {
            for size in [16, 25] {
                let normal = at(Weight::Normal, icon, size);
                assert_eq!(
                    normal.pixels,
                    canvas::svg_icon(icon.drawing(), size, 0xff_ff_ff).pixels,
                    "normal is the drawing itself"
                );
                let (thin, bold) = (at(Weight::Thin, icon, size), at(Weight::Bold, icon, size));
                if !icon.weighs() {
                    assert!(thin.pixels == normal.pixels && bold.pixels == normal.pixels);
                    continue;
                }
                assert!(ink(&thin) > 0, "{icon:?} at {size} still shows");
                assert!(ink(&thin) <= ink(&normal) + 255, "{icon:?} at {size}");
                assert!(ink(&bold) > ink(&normal), "{icon:?} at {size}");
            }
        }
        assert!(ink(&at(Weight::Thin, Icon::Hash, 24)) < ink(&at(Weight::Normal, Icon::Hash, 24)));
    }

    /// Sharp as the drawing itself: no more half-covered pixels than an edge
    /// has, where a small picture stretched would have them everywhere.
    #[test]
    fn a_weight_keeps_solid_shapes_solid() {
        for size in [24, 36, 48] {
            for weight in [Weight::Thin, Weight::Bold] {
                let drawn = at(weight, Icon::Folder, size);
                let count = |test: fn(u8) -> bool| {
                    drawn
                        .pixels
                        .chunks_exact(4)
                        .filter(|pixel| test(pixel[3]))
                        .count()
                };
                let soft = count(|a| a != 0 && a != 255);
                assert!(soft < count(|a| a == 255), "{weight:?} at {size}");
                // An edge is at most two pixels of them.
                assert!(soft <= 2 * 6 * size as usize, "{weight:?} at {size}");
            }
        }
    }

    #[test]
    fn icons_of_another_weight_are_let_go() {
        let icons = Icons::default();
        let _ = icons.coloured(Icon::Heart, 20, 0xffffff);
        set_weight(Weight::Bold);
        let _ = icons.coloured(Icon::Gem, 20, 0xffffff);
        set_weight(Weight::Normal);
        assert_eq!(icons.weight.get(), Weight::Bold);
        assert_eq!(icons.drawn.borrow().len(), 1);
    }
}

#[cfg(test)]
mod custom_tests {
    use super::*;

    #[test]
    fn a_custom_picture_fits_each_size_keeping_its_colour() {
        let side = CUSTOM_SIDE;
        let red: Vec<u8> = (0..side * side).flat_map(|_| [200, 10, 10, 255]).collect();
        let small = fit(&red, side, 16);
        assert_eq!(small.len(), 16 * 16 * 4);
        assert!(
            small
                .chunks_exact(4)
                .all(|pixel| pixel == [200, 10, 10, 255])
        );
        // Half see-through, half white: white, half as opaque, no dark edge.
        let half: Vec<u8> = (0..side * side)
            .flat_map(|at| {
                if at % 2 == 0 {
                    [255, 255, 255, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect();
        let fitted = fit(&half, side, 8);
        assert!(
            fitted
                .chunks_exact(4)
                .all(|pixel| pixel[0] == 255 && (120..=135).contains(&pixel[3]))
        );
        assert!(Custom::new(vec![]).is_none());
        assert!(Custom::new(vec![(vec![0; 4], Duration::ZERO)]).is_none());
        let still = Custom::new(vec![(red.clone(), Duration::ZERO)]).unwrap();
        assert!(!still.animated());
        let moving = Custom::new(vec![(red, Duration::ZERO), (half, Duration::ZERO)]).unwrap();
        assert!(moving.animated());
        set_custom(Icon::Gem, Some(moving));
        assert!(customs_move());
        assert!(custom(Icon::Gem).is_some());
        let given = Icons::default().own(Icon::Gem, 20);
        let moving = moves(&given).expect("known by the frame given out");
        let start = Instant::now();
        let (_, next) = moving.shown(start);
        assert!(next > start && next <= start + Duration::from_millis(20));
        assert_ne!(moving.shown(next).0.id(), moving.shown(start).0.id());
        set_custom(Icon::Gem, None);
        assert!(custom(Icon::Gem).is_none());
        assert!(moves(&given).is_none(), "and is let go of");
        assert_eq!(
            Icon::ALL.len(),
            Icon::ALL
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phoenix's drawings, the icons it redraws.
    const REDRAWN: [Icon; 11] = [
        Icon::Hash,
        Icon::HashLock,
        Icon::HashWarning,
        Icon::Users,
        Icon::ScreenShare,
        Icon::Soundboard,
        Icon::SignalHigh,
        Icon::SignalMedium,
        Icon::SignalLow,
        Icon::Explore,
        Icon::Stage,
    ];

    /// How much of an icon at 24 px is drawn, all its pixels' alpha.
    fn ink(svg: &str) -> u64 {
        canvas::svg_icon(svg, 24, 0xffffff)
            .pixels
            .chunks(4)
            .map(|pixel| u64::from(pixel[3]))
            .sum()
    }

    /// The attachment pages draw, each in its own colours.
    #[test]
    fn the_attachment_pages_draw() {
        for icon in [
            Icon::FileArchive,
            Icon::FileAudio,
            Icon::FileCode,
            Icon::FileDocument,
            Icon::FileImage,
            Icon::FilePdf,
            Icon::FileSpreadsheet,
            Icon::FileUnknown,
            Icon::FileVideo,
        ] {
            let drawn = canvas::svg_drawn(icon.drawing(), 24);
            let ink: u64 = drawn
                .pixels
                .chunks(4)
                .map(|pixel| u64::from(pixel[3]))
                .sum();
            assert!(ink > 24 * 24 * 255 / 3, "{icon:?} draws");
        }
    }

    /// Every theme draws Phoenix's drawing of the icons it redraws, each
    /// one that draws, and BACKCORD's for the rest.
    #[test]
    fn every_theme_takes_phoenixs_drawings() {
        for icon in REDRAWN {
            let phoenix = icon.phoenix().expect("redrawn");
            assert_ne!(phoenix, icon.svg(), "{icon:?}");
            assert!(ink(phoenix) > 24 * 24 * 255 / 20, "{icon:?} draws");
            // Discord's own drawings go first.
            let shown = icon.discord().unwrap_or(phoenix);
            assert_eq!(icon.drawing(), shown, "{icon:?}");
        }
        assert_eq!(Icon::Hash.drawing(), Icon::Hash.phoenix().expect("hash"));
        assert_eq!(Icon::X.drawing(), Icon::X.svg());
    }

    /// Discord's own drawings each draw, and every theme
    /// takes them.
    #[test]
    fn the_discord_drawings_draw() {
        for icon in [
            Icon::Mic,
            Icon::MicOff,
            Icon::Headphones,
            Icon::HeadphoneOff,
            Icon::Video,
            Icon::VideoOff,
            Icon::ScreenShare,
            Icon::ScreenShareOff,
            Icon::PhoneOff,
            Icon::Soundboard,
            Icon::Ellipsis,
            Icon::EllipsisVertical,
            Icon::Maximize,
            Icon::Minimize,
            Icon::Eye,
            Icon::EyeOff,
            Icon::Settings,
            Icon::Chat,
            Icon::Flag,
        ] {
            let drawing = icon.discord().expect("Discord's");
            assert_eq!(icon.drawing(), drawing, "{icon:?}");
            assert!(ink(drawing) > 24 * 24 * 255 / 25, "{icon:?} draws");
        }
    }

    /// A play starts and ends as the icon is at rest, and moves it in
    /// between; an icon that keeps still has no frames.
    #[test]
    fn a_play_starts_and_ends_at_rest() {
        for icon in [
            Icon::PhoneOff,
            Icon::NoiseBars,
            Icon::Soundboard,
            Icon::ScreenShare,
        ] {
            let play = icon.play().expect("plays");
            let svg = icon.drawing();
            let still = canvas::svg_icon(svg, 24, 0xffffff).pixels;
            for t in [0.0, 1.0] {
                let drawn = canvas::svg_icon(&framed(svg, &play.transform(t)), 24, 0xffffff);
                assert_eq!(drawn.pixels, still, "{icon:?} at {t}");
            }
            let moved = canvas::svg_icon(&framed(svg, &play.transform(0.3)), 24, 0xffffff);
            assert_ne!(moved.pixels, still, "{icon:?} moves");
        }
        let icons = Icons::default();
        let (frames, length) = icons.frames(Icon::PhoneOff, 20, 0xffffff).expect("frames");
        assert_eq!(frames.len(), usize::from(FRAMES));
        assert_eq!(length, Play::Wiggle.length());
        assert!(icons.frames(Icon::Mic, 20, 0xffffff).is_none());
    }
}

#[cfg(test)]
mod halo_tests {
    use super::*;

    #[test]
    fn a_halo_glows_round_its_icon_in_its_colour_and_fades_out() {
        let (size, rgb) = (20, 0xff_40_20);
        let halo = halo(Icon::Mic.drawing(), size, rgb, 6);
        let pad = halo_pad(size);
        assert_eq!(halo.width, size + 2 * pad);
        let at = |x: u32, y: u32| {
            let i = ((y * halo.width + x) * 4) as usize;
            [
                halo.pixels[i],
                halo.pixels[i + 1],
                halo.pixels[i + 2],
                halo.pixels[i + 3],
            ]
        };
        // The corners are clear; round the middle it glows, red over blue
        // (premultiplied BGRA), never fully.
        assert_eq!(at(0, 0)[3], 0);
        let lit = (0..halo.width)
            .flat_map(|x| (0..halo.width).map(move |y| (x, y)))
            .map(|(x, y)| at(x, y))
            .filter(|pixel| pixel[3] > 40)
            .collect::<Vec<_>>();
        assert!(!lit.is_empty(), "it glows");
        assert!(
            lit.iter()
                .all(|pixel| pixel[2] > pixel[0] && pixel[3] <= 217)
        );
        // Stronger with its level.
        let sum =
            |canvas: &canvas::Canvas| canvas.pixels.iter().map(|&c| u32::from(c)).sum::<u32>();
        assert!(
            sum(&super::halo(Icon::Mic.drawing(), size, rgb, 10))
                > sum(&super::halo(Icon::Mic.drawing(), size, rgb, 1))
        );
    }
}
