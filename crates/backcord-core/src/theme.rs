//! The window's colours as data: a full set of them, the themes BACKCORD
//! comes with, and the person's own as `layout.json` keeps them. The window
//! paints with them in its own colour type; see docs/themes.md.

pub mod blend;
pub mod from_picture;
pub mod share;

/// A colour as `0xaarrggbb`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Colour(u32);

impl Colour {
    /// Opaque `#rrggbb`.
    pub const fn rgb(hex: u32) -> Self {
        Self(0xff00_0000 | hex)
    }

    /// `#rrggbbaa`: a colour with its alpha last.
    pub const fn rgba(hex: u32) -> Self {
        Self(hex.rotate_right(8))
    }

    pub const fn argb(self) -> u32 {
        self.0
    }

    /// `0xrrggbb`, without the alpha.
    pub const fn rgb_part(self) -> u32 {
        self.0 & 0xff_ffff
    }

    pub const fn red(self) -> u8 {
        (self.0 >> 16) as u8
    }

    pub const fn green(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub const fn blue(self) -> u8 {
        self.0 as u8
    }

    pub const fn alpha(self) -> u8 {
        (self.0 >> 24) as u8
    }
}

const fn rgb(hex: u32) -> Colour {
    Colour::rgb(hex)
}

const fn rgba(hex: u32) -> Colour {
    Colour::rgba(hex)
}

/// Declares `Theme` with one field per colour.
macro_rules! theme {
    ($($name:ident,)*) => {
        /// A full set of the window's colours, and whether they make a dark
        /// theme.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Theme {
            pub dark: bool,
            $(pub $name: Colour,)*
        }

        impl Theme {
            /// Each colour's name, as `layout.json` has it but with `_` for
            /// `-`, in the order of [`Self::colour`].
            pub const NAMES: &[&str] = &[$(stringify!($name),)*];

            pub fn colour(&self, index: usize) -> Option<Colour> {
                [$(self.$name,)*].get(index).copied()
            }

            pub fn colour_mut(&mut self, index: usize) -> Option<&mut Colour> {
                [$(&mut self.$name,)*].into_iter().nth(index)
            }
        }
    };
}

theme! {
    rail,
    sidebar,
    panel,
    chat,
    stage,
    raised,
    field,
    sunken,
    hover,
    active,
    row_hover,
    line,
    edge,
    outline,
    outline_chat,
    outline_field,
    text,
    secondary,
    muted,
    faint,
    accent,
    accent_hover,
    on_accent,
    accent_soft,
    danger,
    danger_hover,
    on_danger,
    live,
    loud,
    link,
    button_default,
    button_default_hover,
    overlay,
    shimmer,
    reply_spine,
    tooltip,
    avatar,
    mention,
    danger_text,
    mention_highlight,
    reply_highlight,
    search_highlight,
    dim,
    scrollbar,
    scrollbar_hover,
    idle,
    dnd,
    code_keyword,
    code_string,
    code_comment,
    code_literal,
    code_meta,
    code_added,
    code_removed,
}

/// BACKCORD's own colours: black grounds with a red accent.
pub const BACKDOOR: Theme = Theme {
    dark: true,
    rail: rgb(0x000000),
    sidebar: rgb(0x050505),
    panel: rgb(0x050505),
    chat: rgb(0x000000),
    stage: rgb(0x000000),
    raised: rgb(0x080808),
    field: rgb(0x050505),
    sunken: rgb(0x000000),
    hover: rgb(0x181818),
    active: rgb(0x241010),
    row_hover: rgb(0x121212),
    line: rgb(0x1a1a1a),
    outline: rgb(0x262626),
    outline_chat: rgb(0x1a1a1a),
    outline_field: rgb(0x262626),
    edge: rgb(0x111111),
    text: rgb(0xffffff),
    secondary: rgb(0xb5bac1),
    muted: rgb(0x80828a),
    faint: rgb(0x4e5058),
    accent: rgb(0xe02424),
    accent_hover: rgb(0xff3b3b),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0xe0242426),
    danger: rgb(0xf23f43),
    danger_hover: rgb(0xff5c5f),
    on_danger: rgb(0xffffff),
    live: rgb(0xff3b00),
    loud: rgb(0xff8a1f),
    link: rgb(0x4d8eff),
    button_default: rgb(0x0a0a0a),
    button_default_hover: rgb(0x2e2e2e),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x4e5058),
    tooltip: rgb(0x111214),
    avatar: rgb(0x1f1f1f),
    mention: rgb(0xff4d4d),
    ..DARK_ADDED
};

/// Discord Phoenix's own: the refreshed dark greys Discord's native
/// client draws (its rail, list and title bar one near-black, the chat a
/// step lighter, cards and fields lighter again), its blurple, green, red
/// and blue links, as measured from it.
pub const DISCORD: Theme = Theme {
    dark: true,
    rail: rgb(0x121214),
    sidebar: rgb(0x121214),
    panel: rgb(0x1a1a1e),
    chat: rgb(0x1a1a1e),
    stage: rgb(0x121214),
    raised: rgb(0x202024),
    field: rgb(0x222225),
    sunken: rgb(0x17171a),
    hover: rgb(0x2e2e33),
    active: rgb(0x2d2d30),
    row_hover: rgb(0x232327),
    line: rgb(0x2e2e33),
    edge: rgb(0x2e2e33),
    outline: rgb(0x3a3a40),
    outline_chat: rgb(0x2e2e33),
    outline_field: rgb(0x2e2e33),
    text: rgb(0xefeff1),
    secondary: rgb(0xabacb2),
    muted: rgb(0x96979e),
    faint: rgb(0x81828a),
    accent: rgb(0x5865f2),
    accent_hover: rgb(0x4752c4),
    accent_soft: rgba(0x5865f23d),
    link: rgb(0x4d96ee),
    danger: rgb(0xd22d39),
    danger_hover: rgb(0xe04650),
    on_accent: rgb(0xffffff),
    on_danger: rgb(0xffffff),
    live: rgb(0x45a366),
    loud: rgb(0x45a366),
    button_default: rgb(0x29292d),
    button_default_hover: rgb(0x333338),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x4e4f56),
    tooltip: rgb(0x202024),
    avatar: rgb(0x2f2f32),
    mention: rgb(0x4d96ee),
    ..DARK_ADDED
};

/// Discord Light: near-white grounds, the lists a step darker than the chat,
/// cards white, Discord's blurple; every text at least 4.5:1 on each ground.
pub const DISCORD_LIGHT: Theme = Theme {
    dark: false,
    rail: rgb(0xebebef),
    sidebar: rgb(0xf2f2f5),
    panel: rgb(0xf7f7f9),
    chat: rgb(0xfbfbfc),
    stage: rgb(0xebebef),
    raised: rgb(0xffffff),
    field: rgb(0xf2f2f5),
    sunken: rgb(0xf0f0f3),
    hover: rgb(0xe3e3e8),
    active: rgb(0xdadae1),
    row_hover: rgb(0xf1f1f4),
    line: rgb(0xe0e0e6),
    edge: rgb(0xdcdce3),
    outline: rgb(0xc9cad3),
    outline_chat: rgb(0xe0e0e6),
    outline_field: rgb(0xc9cad3),
    text: rgb(0x28292e),
    secondary: rgb(0x46474f),
    muted: rgb(0x5a5b64),
    faint: rgb(0x83848e),
    accent: rgb(0x5865f2),
    accent_hover: rgb(0x4752c4),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0x5865f226),
    danger: rgb(0xbd2531),
    danger_hover: rgb(0x9c1c27),
    on_danger: rgb(0xffffff),
    live: rgb(0x1b7a41),
    loud: rgb(0x1b7a41),
    link: rgb(0x0b5cc4),
    button_default: rgb(0xe6e6eb),
    button_default_hover: rgb(0xd9d9e0),
    overlay: rgb(0x000000),
    shimmer: rgba(0x00000010),
    reply_spine: rgb(0xc4c5ce),
    tooltip: rgb(0xffffff),
    avatar: rgb(0xdadae1),
    mention: rgb(0x0b5cc4),
    danger_text: rgb(0xbd2531),
    code_keyword: rgb(0xcf222e),
    code_comment: rgb(0x5c646e),
    code_string: rgb(0x0a3069),
    code_literal: rgb(0x0550ae),
    code_meta: rgb(0x7642d3),
    code_added: rgb(0x116329),
    code_removed: rgb(0x82071e),
    dim: rgba(0x00000099),
    scrollbar: rgba(0x0000004d),
    scrollbar_hover: rgba(0x0000008c),
    idle: rgb(0xb57a0c),
    dnd: rgb(0xd22d39),
    ..DARK_ADDED
};

/// Discord Ash: soft mid greys, lighter than [`DISCORD`]'s, with Discord's
/// blurple.
pub const DISCORD_ASH: Theme = Theme {
    dark: true,
    rail: rgb(0x28292e),
    sidebar: rgb(0x2c2d32),
    panel: rgb(0x2c2d32),
    chat: rgb(0x323339),
    stage: rgb(0x222327),
    raised: rgb(0x393a41),
    field: rgb(0x383940),
    sunken: rgb(0x2a2b30),
    hover: rgb(0x42434b),
    active: rgb(0x45464e),
    row_hover: rgb(0x2e2f35),
    line: rgb(0x41424a),
    edge: rgb(0x41424a),
    outline: rgb(0x52535c),
    outline_chat: rgb(0x41424a),
    outline_field: rgb(0x41424a),
    text: rgb(0xf2f2f4),
    secondary: rgb(0xc7c8ce),
    muted: rgb(0xb4b5bd),
    faint: rgb(0x8f909a),
    accent: rgb(0x5865f2),
    accent_hover: rgb(0x4752c4),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0x5865f23d),
    danger: rgb(0xd22d39),
    danger_hover: rgb(0xb3242f),
    on_danger: rgb(0xffffff),
    live: rgb(0x4fb872),
    loud: rgb(0x4fb872),
    link: rgb(0x7db4ff),
    button_default: rgb(0x44454d),
    button_default_hover: rgb(0x50515b),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x62636d),
    tooltip: rgb(0x393a41),
    avatar: rgb(0x44454d),
    mention: rgb(0x7db4ff),
    danger_text: rgb(0xff9a9e),
    code_keyword: rgb(0xff938b),
    code_comment: rgb(0xa9b1bb),
    ..DARK_ADDED
};

/// Discord Onyx: black lists round a chat a breath off black, for OLED
/// screens, with Discord's blurple.
pub const DISCORD_ONYX: Theme = Theme {
    dark: true,
    rail: rgb(0x000000),
    sidebar: rgb(0x000000),
    panel: rgb(0x070709),
    chat: rgb(0x070709),
    stage: rgb(0x000000),
    raised: rgb(0x131316),
    field: rgb(0x111114),
    sunken: rgb(0x040405),
    hover: rgb(0x1d1d21),
    active: rgb(0x24242a),
    row_hover: rgb(0x101013),
    line: rgb(0x1d1d21),
    edge: rgb(0x1d1d21),
    outline: rgb(0x2c2c32),
    outline_chat: rgb(0x1d1d21),
    outline_field: rgb(0x1d1d21),
    text: rgb(0xe4e4e8),
    secondary: rgb(0xa9aab1),
    muted: rgb(0x8d8e97),
    faint: rgb(0x6f707a),
    accent: rgb(0x5865f2),
    accent_hover: rgb(0x4752c4),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0x5865f23d),
    danger: rgb(0xd22d39),
    danger_hover: rgb(0xb3242f),
    on_danger: rgb(0xffffff),
    live: rgb(0x45a366),
    loud: rgb(0x45a366),
    link: rgb(0x5a9ff0),
    button_default: rgb(0x1a1a1e),
    button_default_hover: rgb(0x27272d),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x44454d),
    tooltip: rgb(0x16161a),
    avatar: rgb(0x1a1a1e),
    mention: rgb(0x5a9ff0),
    ..DARK_ADDED
};

/// The retired Vencord theme's colours: violet greys with a purple accent
/// and pink links. Only a custom theme that began as a copy of it still
/// takes them, for any colour it doesn't name.
const VENCORD: Theme = Theme {
    dark: true,
    rail: rgb(0x08070b),
    sidebar: rgb(0x100d14),
    panel: rgb(0x100d14),
    chat: rgb(0x0a090d),
    stage: rgb(0x08070b),
    raised: rgb(0x1b1521),
    field: rgb(0x100d14),
    sunken: rgb(0x08070b),
    hover: rgb(0x21182b),
    active: rgb(0x291a3d),
    row_hover: rgb(0x1b1521),
    line: rgb(0x241c2b),
    edge: rgb(0x2b2233),
    outline: rgb(0x36283f),
    outline_chat: rgb(0x241c2b),
    outline_field: rgb(0x36283f),
    text: rgb(0xfff9ff),
    secondary: rgb(0xc0b4ca),
    muted: rgb(0x81758d),
    faint: rgb(0x594c65),
    accent: rgb(0x9b59ff),
    accent_hover: rgb(0xb477ff),
    accent_soft: rgb(0x291a3d),
    link: rgb(0xff72b6),
    danger: rgb(0xf23f43),
    danger_hover: rgb(0xff5c70),
    on_accent: rgb(0xffffff),
    on_danger: rgb(0xffffff),
    live: rgb(0x23a55a),
    loud: rgb(0x23a55a),
    button_default: rgb(0x120d16),
    button_default_hover: rgb(0x2b2234),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x594c65),
    tooltip: rgb(0x110d15),
    avatar: rgb(0x1d1623),
    mention: rgb(0xff72b6),
    ..DARK_ADDED
};

/// The retired Testcord theme's colours: warm browns with an orange
/// accent, kept as [`VENCORD`] is.
const TESTCORD: Theme = Theme {
    dark: true,
    rail: rgb(0x080705),
    sidebar: rgb(0x100d09),
    panel: rgb(0x100d09),
    chat: rgb(0x0a0805),
    stage: rgb(0x080705),
    raised: rgb(0x1b140d),
    field: rgb(0x100d09),
    sunken: rgb(0x080705),
    hover: rgb(0x21180e),
    active: rgb(0x2b1c0d),
    row_hover: rgb(0x1b140d),
    line: rgb(0x241b12),
    edge: rgb(0x2b2117),
    outline: rgb(0x35281b),
    outline_chat: rgb(0x241b12),
    outline_field: rgb(0x35281b),
    text: rgb(0xfff9f1),
    secondary: rgb(0xc1b6a8),
    muted: rgb(0x827568),
    faint: rgb(0x594d40),
    accent: rgb(0xf08c28),
    accent_hover: rgb(0xffab48),
    accent_soft: rgb(0x2b1c0d),
    link: rgb(0xffb454),
    danger: rgb(0xe5484d),
    danger_hover: rgb(0xff6266),
    on_accent: rgb(0x171009),
    on_danger: rgb(0xffffff),
    live: rgb(0x35b86b),
    loud: rgb(0x35b86b),
    button_default: rgb(0x120e09),
    button_default_hover: rgb(0x2a2016),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x594d40),
    tooltip: rgb(0x110d09),
    avatar: rgb(0x1d160f),
    mention: rgb(0xffb454),
    ..DARK_ADDED
};

/// Coal black with an infernal red and ember glows.
pub const INFERNO_RED: Theme = Theme {
    live: rgb(0xff3d1f),
    loud: rgb(0xff8a1f),
    link: rgb(0xff4d4d),
    ..BACKDOOR
};

/// Dark graphite with neon violet and electric magenta accents.
pub const CYBERPUNK_PURPLE: Theme = Theme {
    dark: true,
    rail: rgb(0x05030a),
    sidebar: rgb(0x0b0712),
    panel: rgb(0x100b19),
    chat: rgb(0x07050c),
    stage: rgb(0x090611),
    raised: rgb(0x151020),
    field: rgb(0x100b18),
    sunken: rgb(0x050309),
    hover: rgb(0x21152d),
    active: rgb(0x321344),
    row_hover: rgb(0x1b1225),
    line: rgb(0x24182f),
    edge: rgb(0x1a1224),
    outline: rgb(0x3a2850),
    outline_chat: rgb(0x24182f),
    outline_field: rgb(0x3a2850),
    text: rgb(0xf8f3ff),
    secondary: rgb(0xc2b4d6),
    muted: rgb(0x8b7e98),
    faint: rgb(0x594d66),
    accent: rgb(0xa832ff),
    accent_hover: rgb(0xd45cff),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0xa832ff2b),
    danger: rgb(0xf04470),
    danger_hover: rgb(0xff668d),
    on_danger: rgb(0xffffff),
    live: rgb(0xff2d91),
    loud: rgb(0x31d18b),
    link: rgb(0xc66bff),
    button_default: rgb(0x100b18),
    button_default_hover: rgb(0x2b1a3a),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x594d66),
    tooltip: rgb(0x120d1a),
    avatar: rgb(0x21152d),
    mention: rgb(0xc66bff),
    ..DARK_ADDED
};

/// Obsidian black, satin gold and elegant surfaces.
pub const PREMIUM_GOLD: Theme = Theme {
    dark: true,
    rail: rgb(0x050505),
    sidebar: rgb(0x0b0a08),
    panel: rgb(0x11100d),
    chat: rgb(0x070706),
    stage: rgb(0x0a0907),
    raised: rgb(0x17140e),
    field: rgb(0x11100d),
    sunken: rgb(0x050504),
    hover: rgb(0x211c12),
    active: rgb(0x30230f),
    row_hover: rgb(0x1a1711),
    line: rgb(0x272116),
    edge: rgb(0x1a1710),
    outline: rgb(0x40351f),
    outline_chat: rgb(0x272116),
    outline_field: rgb(0x40351f),
    text: rgb(0xf5f0e5),
    secondary: rgb(0xc8bfae),
    muted: rgb(0x8c8473),
    faint: rgb(0x5d5649),
    accent: rgb(0xc99a32),
    accent_hover: rgb(0xe8bc59),
    on_accent: rgb(0x171108),
    accent_soft: rgba(0xc99a3226),
    danger: rgb(0xd94a4a),
    danger_hover: rgb(0xf06464),
    on_danger: rgb(0xffffff),
    live: rgb(0xf2c14e),
    loud: rgb(0xe8902a),
    link: rgb(0xe0b85a),
    button_default: rgb(0x11100d),
    button_default_hover: rgb(0x302817),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff0d),
    reply_spine: rgb(0x5d5649),
    tooltip: rgb(0x14120e),
    avatar: rgb(0x241e13),
    mention: rgb(0xe0b85a),
    ..DARK_ADDED
};

/// Cold black, ice blue and steel surfaces.
pub const FROST_BLUE: Theme = Theme {
    dark: true,
    rail: rgb(0x03070b),
    sidebar: rgb(0x080e14),
    panel: rgb(0x0c141c),
    chat: rgb(0x04090e),
    stage: rgb(0x060c12),
    raised: rgb(0x111c27),
    field: rgb(0x0c141c),
    sunken: rgb(0x020609),
    hover: rgb(0x172635),
    active: rgb(0x142d43),
    row_hover: rgb(0x101e2b),
    line: rgb(0x1b2b39),
    edge: rgb(0x14212d),
    outline: rgb(0x294255),
    outline_chat: rgb(0x1b2b39),
    outline_field: rgb(0x294255),
    text: rgb(0xeff8ff),
    secondary: rgb(0xb8cad8),
    muted: rgb(0x7e8f9d),
    faint: rgb(0x4e6372),
    accent: rgb(0x36a9f5),
    accent_hover: rgb(0x70c8ff),
    on_accent: rgb(0x04111b),
    accent_soft: rgba(0x36a9f526),
    danger: rgb(0xf04f62),
    danger_hover: rgb(0xff7181),
    on_danger: rgb(0xffffff),
    live: rgb(0x4fd8ff),
    loud: rgb(0x9ee8ff),
    link: rgb(0x70c8ff),
    button_default: rgb(0x0c141c),
    button_default_hover: rgb(0x1b3041),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x4e6372),
    tooltip: rgb(0x0b1219),
    avatar: rgb(0x172635),
    mention: rgb(0x70c8ff),
    ..DARK_ADDED
};

/// Black Glass: DarkMatter's colours (DiscordStyles/DarkMatter, MIT
/// licence, (c) its authors: https://github.com/DiscordStyles/DarkMatter),
/// cold blue-black grounds, `#e0e0e0` text and its blue accent `#25ace8`.
/// The rail is its darker ground `#0c0e12`, the lists and side panels its
/// dark one `#101218`, the chat, cards, menus, tooltips and dialogs its
/// solid `#161921`. Its washes are DarkMatter's white at 7.5% (hover) and
/// 5% (a row pointed at), and its accent at 25% (selected), here solid over
/// `#161921`; `look_extras.rs` makes them see-through again, with the grounds,
/// while the window is glass over the desktop on Windows. The rings and
/// glow of those speaking are neon white.
pub const BLACK_GLASS: Theme = Theme {
    dark: true,
    rail: rgb(0x0c0e12),
    sidebar: rgb(0x101218),
    panel: rgb(0x101218),
    chat: rgb(0x161921),
    stage: rgb(0x0c0e12),
    raised: rgb(0x161921),
    field: rgb(0x101218),
    sunken: rgb(0x0c0e12),
    hover: rgb(0x282a32),
    active: rgb(0x183c50),
    row_hover: rgb(0x22252c),
    line: rgb(0x24272e),
    edge: rgb(0x0c0e12),
    outline: rgb(0x2d3037),
    outline_chat: rgb(0x24272e),
    outline_field: rgb(0x2d3037),
    text: rgb(0xe0e0e0),
    secondary: rgb(0xa2a3a6),
    muted: rgb(0x8a8e94),
    faint: rgb(0x5c5e64),
    accent: rgb(0x25ace8),
    accent_hover: rgb(0x1d6586),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0x25ace840),
    danger: rgb(0xf23f43),
    danger_hover: rgb(0xff5c5f),
    on_danger: rgb(0xffffff),
    live: rgb(0xe6e6e6),
    loud: rgb(0xe6e6e6),
    link: rgb(0x25ace8),
    button_default: rgb(0x2d3037),
    button_default_hover: rgb(0x393c42),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x5c5e64),
    tooltip: rgb(0x161921),
    avatar: rgb(0x24272e),
    mention: rgb(0x25ace8),
    ..DARK_ADDED
};

/// The colours added since the first themes, as a dark theme has them
/// (Discord's: the gold of a message that mentions you, the blurple of the
/// one a reply answers, its status colours, GitHub's code colours), for
/// every built-in theme to take with `..DARK_ADDED`; a custom theme saved
/// before one was added takes it as [`added`] works it out. Its first
/// colours are never shown: each built-in theme names its own, and its
/// mention colour, its link's.
const DARK_ADDED: Theme = Theme {
    dark: true,
    rail: Colour(0),
    sidebar: Colour(0),
    panel: Colour(0),
    chat: Colour(0),
    stage: Colour(0),
    raised: Colour(0),
    field: Colour(0),
    sunken: Colour(0),
    hover: Colour(0),
    active: Colour(0),
    row_hover: Colour(0),
    line: Colour(0),
    edge: Colour(0),
    outline: Colour(0),
    outline_chat: Colour(0),
    outline_field: Colour(0),
    text: Colour(0),
    secondary: Colour(0),
    muted: Colour(0),
    faint: Colour(0),
    accent: Colour(0),
    accent_hover: Colour(0),
    on_accent: Colour(0),
    accent_soft: Colour(0),
    danger: Colour(0),
    danger_hover: Colour(0),
    on_danger: Colour(0),
    live: Colour(0),
    loud: Colour(0),
    link: Colour(0),
    button_default: Colour(0),
    button_default_hover: Colour(0),
    overlay: Colour(0),
    shimmer: Colour(0),
    reply_spine: Colour(0),
    tooltip: Colour(0),
    avatar: Colour(0),
    mention: Colour(0),
    danger_text: rgb(0xfa777c),
    mention_highlight: rgba(0xea980016),
    reply_highlight: rgba(0x5865f22b),
    search_highlight: rgba(0xfaa81a52),
    dim: rgba(0x000000b3),
    scrollbar: rgba(0xffffff29),
    scrollbar_hover: rgba(0xffffff73),
    idle: rgb(0xf0b232),
    dnd: rgb(0xf23f43),
    code_keyword: rgb(0xff7b72),
    code_string: rgb(0xa5d6ff),
    code_comment: rgb(0x8b949e),
    code_literal: rgb(0x79c0ff),
    code_meta: rgb(0xd2a8ff),
    code_added: rgb(0x7ee787),
    code_removed: rgb(0xffa198),
};

/// Each colour added since the first themes, by its name in [`Theme::NAMES`],
/// as `theme` would have it had it been there when `theme` was saved: what
/// the window drew before it could be chosen. The mention colour is the
/// link's; destructive rows' text is a soft red on a dark theme and the
/// danger colour on a light one; the scroll bars and code take a light
/// theme's own. None for a colour of the first themes.
pub fn added(theme: &Theme, name: &str) -> Option<Colour> {
    let light = !theme.dark;
    Some(match name {
        "mention" => theme.link,
        "danger_text" if light => theme.danger,
        "scrollbar" if light => rgba(0x0000004d),
        "scrollbar_hover" if light => rgba(0x0000008c),
        "code_keyword" if light => rgb(0xcf222e),
        "code_string" if light => rgb(0x0a3069),
        "code_comment" if light => rgb(0x5c646e),
        "code_literal" if light => rgb(0x0550ae),
        "code_meta" if light => rgb(0x7642d3),
        "code_added" if light => rgb(0x116329),
        "code_removed" if light => rgb(0x82071e),
        name => {
            let index = Theme::NAMES.iter().position(|known| *known == name)?;
            if index < FIRST {
                return None;
            }
            DARK_ADDED.colour(index)?
        }
    })
}

/// How many colours the first themes had: those before are never missing
/// from a theme BACKCORD wrote; those after are [`added`]'s.
const FIRST: usize = 37;

/// `theme` made dark or light: each added colour still as the other made
/// it (see [`added`]) becomes as this one makes it, as a colour the
/// person chose stays.
pub fn set_dark(theme: &mut Theme, dark: bool) {
    let before = *theme;
    theme.dark = dark;
    for (index, name) in Theme::NAMES.iter().enumerate().skip(FIRST) {
        if before.colour(index) == added(&before, name)
            && let (Some(now), Some(slot)) = (added(theme, name), theme.colour_mut(index))
        {
            *slot = now;
        }
    }
}

/// How the rest of Themes looks with a built-in theme, set as its card is
/// chosen: each of Appearance's sliders, `None` for BACKCORD's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The neon glow around speaking rings and tiles, 0 to 100.
    pub neon_glow: Option<u8>,
    /// Corner roundness, in hundredths of how BACKCORD draws corners.
    pub corners: Option<u8>,
    /// How round avatars, dots and icons are: 0 square, 100 round.
    pub round: Option<u8>,
}

/// What a theme shows for each of these settings of Themes the person never
/// set: unlike a [`Look`], nothing of it is written in their layout, so it
/// comes and goes with the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Defaults {
    /// The neon glow around speaking rings and tiles, 0 to 100.
    pub neon_glow: Option<u8>,
    /// Neon icons and text on, and how strong, 1 to 100.
    pub neon_icons: bool,
    pub neon_icons_glow: Option<u8>,
    /// The background picture built in, behind the window.
    pub backdrop: bool,
    /// How much of a background shows through, 0 to 100.
    pub backdrop_opacity: Option<u8>,
}

/// BACKDOOR's: faint neon icons, strong rings and its own background.
pub const BACKDOOR_DEFAULTS: Defaults = Defaults {
    neon_glow: Some(75),
    neon_icons: true,
    neon_icons_glow: Some(5),
    backdrop: true,
    backdrop_opacity: Some(10),
};

/// The [`Defaults`] of the theme `id`: BACKDOOR's own; every other theme,
/// the person's own ones too, leaves BACKCORD's.
pub fn defaults(id: &str) -> Defaults {
    if id == BUILT_IN[0].id {
        BACKDOOR_DEFAULTS
    } else {
        Defaults::default()
    }
}

/// BACKCORD's own look: every slider at its default.
const DEFAULT_LOOK: Look = Look {
    neon_glow: None,
    corners: None,
    round: None,
};

/// The look of the themes made after BACKCORD Spark's presets: the neon
/// glow at `neon_glow`, corners and avatars at BACKCORD's default roundness
/// (100, as every built-in theme has them), not the presets' square ones.
const fn glowing(neon_glow: u8) -> Look {
    Look {
        neon_glow: Some(neon_glow),
        corners: None,
        round: None,
    }
}

/// Terminal: a terminal client's look, after endcord's default theme
/// (its xterm-256 colours): the terminal's black ground, light grey text,
/// the selected row and the status bars light grey with near-black text,
/// the open channel on a dark grey, categories, links and mentions light
/// blue, a mentioned channel pink-red, timestamps and lines mid grey, its
/// code colours. Square corners and avatars, the monospace face.
pub const TERMINAL: Theme = Theme {
    dark: true,
    rail: rgb(0x000000),
    sidebar: rgb(0x000000),
    panel: rgb(0x000000),
    chat: rgb(0x000000),
    stage: rgb(0x000000),
    raised: rgb(0x000000),
    field: rgb(0x000000),
    sunken: rgb(0x000000),
    hover: rgb(0x1c1c1c),
    active: rgb(0x1c1c1c),
    row_hover: rgb(0x1c1c1c),
    line: rgb(0x6c6c6c),
    edge: rgb(0x6c6c6c),
    outline: rgb(0x8a8a8a),
    outline_chat: rgb(0x6c6c6c),
    outline_field: rgb(0x8a8a8a),
    text: rgb(0xeeeeee),
    secondary: rgb(0xbcbcbc),
    muted: rgb(0x8a8a8a),
    faint: rgb(0x6c6c6c),
    accent: rgb(0xeeeeee),
    accent_hover: rgb(0xffffff),
    on_accent: rgb(0x121212),
    accent_soft: rgba(0xeeeeee26),
    danger: rgb(0xff0000),
    danger_hover: rgb(0xff005f),
    on_danger: rgb(0xeeeeee),
    live: rgb(0x00ff00),
    loud: rgb(0xff8700),
    link: rgb(0xafd7ff),
    button_default: rgb(0x1c1c1c),
    button_default_hover: rgb(0x303030),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff10),
    reply_spine: rgb(0x6c6c6c),
    tooltip: rgb(0x1c1c1c),
    avatar: rgb(0x1c1c1c),
    mention: rgb(0xafd7ff),
    danger_text: rgb(0xff196f),
    mention_highlight: rgb(0x1c1c1c),
    reply_highlight: rgba(0xafd7ff1a),
    search_highlight: rgba(0xffd78752),
    dim: rgba(0x000000b3),
    scrollbar: rgba(0xeeeeee33),
    scrollbar_hover: rgba(0xeeeeee80),
    idle: rgb(0xff8700),
    dnd: rgb(0xff0000),
    code_keyword: rgb(0xb469b4),
    code_string: rgb(0xd7d75f),
    code_comment: rgb(0x878787),
    code_literal: rgb(0xd7875f),
    code_meta: rgb(0x87afff),
    code_added: rgb(0x00ff00),
    code_removed: rgb(0xff2b2b),
};

/// Y2K: the retro web of 2000, violet glass over a pastel sky and a checkered floor, bubblegum pink and aqua.
pub const Y2K: Theme = Theme {
    dark: true,
    rail: rgb(0x2a1b4a),
    sidebar: rgb(0x2f2056),
    panel: rgb(0x2f2056),
    chat: rgb(0x251a45),
    stage: rgb(0x1c1236),
    raised: rgb(0x3a2a66),
    field: rgb(0x3b2a6b),
    sunken: rgb(0x1f1540),
    hover: rgb(0x45337a),
    active: rgb(0x5a3f9a),
    row_hover: rgb(0x3d2d6e),
    line: rgb(0x5b4a92),
    edge: rgb(0x4a3a80),
    outline: rgb(0x9b8cff),
    outline_chat: rgb(0x5b4a92),
    outline_field: rgb(0xb7a8ff),
    text: rgb(0xfff6ff),
    secondary: rgb(0xe6d8ff),
    muted: rgb(0xb9a7e8),
    faint: rgb(0x8e7cc4),
    accent: rgb(0xff8ad8),
    accent_hover: rgb(0xffa6e2),
    on_accent: rgb(0x2a0f3a),
    accent_soft: rgba(0xff8ad833),
    danger: rgb(0xff4f7b),
    danger_hover: rgb(0xff6f93),
    on_danger: rgb(0xffffff),
    live: rgb(0x7dffb0),
    loud: rgb(0xffd36e),
    link: rgb(0x8ae8ff),
    button_default: rgb(0x4a3a86),
    button_default_hover: rgb(0x5a48a0),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff14),
    reply_spine: rgb(0x9b8cff),
    tooltip: rgb(0x3a2a66),
    avatar: rgb(0x4a3a86),
    mention: rgb(0x8ae8ff),
    danger_text: rgb(0xff7aa0),
    mention_highlight: rgba(0xff8ad826),
    reply_highlight: rgba(0x8ae8ff1a),
    search_highlight: rgba(0xffd36e52),
    dim: rgba(0x120a24b3),
    scrollbar: rgba(0xe6d8ff40),
    scrollbar_hover: rgba(0xe6d8ff80),
    idle: rgb(0xffd36e),
    dnd: rgb(0xff4f7b),
    code_keyword: rgb(0xff8ad8),
    code_string: rgb(0xb6ff9e),
    code_comment: rgb(0xa497cc),
    code_literal: rgb(0xffc078),
    code_meta: rgb(0x8ae8ff),
    code_added: rgb(0x7dffb0),
    code_removed: rgb(0xff6f93),
};

/// Frutiger Aero: aqua glass over sky, water and grass, with a fresh green.
pub const FRUTIGER_AERO: Theme = Theme {
    dark: true,
    rail: rgb(0x063a52),
    sidebar: rgb(0x0a4560),
    panel: rgb(0x0a4560),
    chat: rgb(0x073a54),
    stage: rgb(0x032c40),
    raised: rgb(0x0e5675),
    field: rgb(0x0d5070),
    sunken: rgb(0x042f45),
    hover: rgb(0x16698c),
    active: rgb(0x1c7499),
    row_hover: rgb(0x12607f),
    line: rgb(0x3c8fb0),
    edge: rgb(0x2a7a9a),
    outline: rgb(0x8fe3ff),
    outline_chat: rgb(0x3c8fb0),
    outline_field: rgb(0xb5eeff),
    text: rgb(0xffffff),
    secondary: rgb(0xdaf4ff),
    muted: rgb(0xaad8eb),
    faint: rgb(0x79b2c8),
    accent: rgb(0x37d67a),
    accent_hover: rgb(0x5ee899),
    on_accent: rgb(0x03281a),
    accent_soft: rgba(0x37d67a33),
    danger: rgb(0xff5a5a),
    danger_hover: rgb(0xff7a7a),
    on_danger: rgb(0xffffff),
    live: rgb(0x5cff9d),
    loud: rgb(0xffd24a),
    link: rgb(0x7fe0ff),
    button_default: rgb(0x18708f),
    button_default_hover: rgb(0x2088ad),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff1a),
    reply_spine: rgb(0x8fe3ff),
    tooltip: rgb(0x0e5675),
    avatar: rgb(0x18708f),
    mention: rgb(0x7fe0ff),
    danger_text: rgb(0xffaeae),
    mention_highlight: rgba(0x37d67a26),
    reply_highlight: rgba(0x7fe0ff1a),
    search_highlight: rgba(0xffd24a52),
    dim: rgba(0x021c2ab3),
    scrollbar: rgba(0xdaf4ff40),
    scrollbar_hover: rgba(0xdaf4ff80),
    idle: rgb(0xffd24a),
    dnd: rgb(0xff5a5a),
    code_keyword: rgb(0x7fe0ff),
    code_string: rgb(0xb4f58a),
    code_comment: rgb(0xa6c9d5),
    code_literal: rgb(0xffc46b),
    code_meta: rgb(0x9cc8ff),
    code_added: rgb(0x5cff9d),
    code_removed: rgb(0xffaeae),
};

/// Windows XP: Luna's deep blue panels over a green hill and sky, its start button's green.
pub const WINDOWS_XP: Theme = Theme {
    dark: true,
    rail: rgb(0x0b3a9a),
    sidebar: rgb(0x123f9c),
    panel: rgb(0x123f9c),
    chat: rgb(0x0f3688),
    stage: rgb(0x0a2a6e),
    raised: rgb(0x1b4fb8),
    field: rgb(0x16459f),
    sunken: rgb(0x0a2c74),
    hover: rgb(0x265cc4),
    active: rgb(0x2a62cc),
    row_hover: rgb(0x2257bd),
    line: rgb(0x4a7fd6),
    edge: rgb(0x3367c4),
    outline: rgb(0x9cc0ff),
    outline_chat: rgb(0x4a7fd6),
    outline_field: rgb(0xc3d8ff),
    text: rgb(0xffffff),
    secondary: rgb(0xdfe9ff),
    muted: rgb(0xc7d7f4),
    faint: rgb(0x7f9bd4),
    accent: rgb(0x3fae2a),
    accent_hover: rgb(0x52c43a),
    on_accent: rgb(0xffffff),
    accent_soft: rgba(0x3fae2a33),
    danger: rgb(0xe2452f),
    danger_hover: rgb(0xf0603f),
    on_danger: rgb(0xffffff),
    live: rgb(0x6be04f),
    loud: rgb(0xffcc33),
    link: rgb(0xa1d1ff),
    button_default: rgb(0x2a5fc8),
    button_default_hover: rgb(0x3a72dc),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff1a),
    reply_spine: rgb(0x9cc0ff),
    tooltip: rgb(0x1b4fb8),
    avatar: rgb(0x2a5fc8),
    mention: rgb(0xa1d1ff),
    danger_text: rgb(0xffbcaf),
    mention_highlight: rgba(0x3fae2a26),
    reply_highlight: rgba(0x9fd0ff1a),
    search_highlight: rgba(0xffcc3352),
    dim: rgba(0x041a48b3),
    scrollbar: rgba(0xdfe9ff40),
    scrollbar_hover: rgba(0xdfe9ff80),
    idle: rgb(0xffcc33),
    dnd: rgb(0xe2452f),
    code_keyword: rgb(0xa1d1ff),
    code_string: rgb(0xb8f08a),
    code_comment: rgb(0xc0cde6),
    code_literal: rgb(0xffc46b),
    code_meta: rgb(0xd6c3ff),
    code_added: rgb(0x7be362),
    code_removed: rgb(0xf5c0b8),
};

/// Windows 7: dark blue Aero glass over streaks of light, sky blue.
pub const WINDOWS_7: Theme = Theme {
    dark: true,
    rail: rgb(0x0b1f3a),
    sidebar: rgb(0x10284a),
    panel: rgb(0x10284a),
    chat: rgb(0x0c2242),
    stage: rgb(0x071530),
    raised: rgb(0x173560),
    field: rgb(0x143058),
    sunken: rgb(0x081a35),
    hover: rgb(0x1f4677),
    active: rgb(0x2a5d99),
    row_hover: rgb(0x1a3d6a),
    line: rgb(0x2f5c8f),
    edge: rgb(0x244d7d),
    outline: rgb(0x7fb8ff),
    outline_chat: rgb(0x2f5c8f),
    outline_field: rgb(0xa9d1ff),
    text: rgb(0xffffff),
    secondary: rgb(0xd6e6f8),
    muted: rgb(0x9fb8d6),
    faint: rgb(0x7590b3),
    accent: rgb(0x3c9dff),
    accent_hover: rgb(0x5cb0ff),
    on_accent: rgb(0x04172e),
    accent_soft: rgba(0x3c9dff33),
    danger: rgb(0xe8483f),
    danger_hover: rgb(0xf2675f),
    on_danger: rgb(0xffffff),
    live: rgb(0x4fd17a),
    loud: rgb(0xffc845),
    link: rgb(0x8cc8ff),
    button_default: rgb(0x1f4677),
    button_default_hover: rgb(0x2a5a94),
    overlay: rgb(0xffffff),
    shimmer: rgba(0xffffff16),
    reply_spine: rgb(0x7fb8ff),
    tooltip: rgb(0x173560),
    avatar: rgb(0x1f4677),
    mention: rgb(0x8cc8ff),
    danger_text: rgb(0xff8a82),
    mention_highlight: rgba(0x3c9dff26),
    reply_highlight: rgba(0x8cc8ff1a),
    search_highlight: rgba(0xffc84552),
    dim: rgba(0x030b1ab3),
    scrollbar: rgba(0xd6e6f840),
    scrollbar_hover: rgba(0xd6e6f880),
    idle: rgb(0xffc845),
    dnd: rgb(0xe8483f),
    code_keyword: rgb(0x8cc8ff),
    code_string: rgb(0xa6e39a),
    code_comment: rgb(0x8aa0bf),
    code_literal: rgb(0xffbf6b),
    code_meta: rgb(0xc6a8ff),
    code_added: rgb(0x4fd17a),
    code_removed: rgb(0xef7d77),
};

/// A theme BACKCORD comes with: the id a layout stores, the name and the
/// line Appearance shows under it, and the look it brings.
pub struct BuiltIn {
    pub id: &'static str,
    pub name: &'static str,
    /// What it looks like, in a line (English; the window translates it).
    pub description: &'static str,
    pub theme: Theme,
    pub look: Look,
}

/// The themes BACKCORD comes with, BACKDOOR first: the one shown when a
/// layout chose none.
pub const BUILT_IN: [BuiltIn; 15] = [
    BuiltIn {
        id: "backdoor",
        name: "BACKDOOR",
        description: "BACKCORD's own: black grounds and a red accent.",
        theme: BACKDOOR,
        look: DEFAULT_LOOK,
    },
    BuiltIn {
        id: "discord",
        name: "Discord Phoenix",
        description: "Discord's own greys and blurple, as its Phoenix client draws them.",
        theme: DISCORD,
        look: DEFAULT_LOOK,
    },
    BuiltIn {
        id: "discord-light",
        name: "Discord Light",
        description: "Discord's light look: white cards, pale grey lists, dark text.",
        theme: DISCORD_LIGHT,
        look: DEFAULT_LOOK,
    },
    BuiltIn {
        id: "discord-ash",
        name: "Discord Ash",
        description: "Discord's softer dark: mid greys that are easy on the eyes.",
        theme: DISCORD_ASH,
        look: DEFAULT_LOOK,
    },
    BuiltIn {
        id: "discord-onyx",
        name: "Discord Onyx",
        description: "Discord's darkest: true black lists, made for OLED screens.",
        theme: DISCORD_ONYX,
        look: DEFAULT_LOOK,
    },
    BuiltIn {
        id: "inferno-red",
        name: "Inferno Red",
        description: "Coal black with an infernal red and ember glows.",
        theme: INFERNO_RED,
        look: glowing(65),
    },
    BuiltIn {
        id: "cyberpunk-purple",
        name: "Cyberpunk Purple",
        description: "Dark graphite with neon violet and electric magenta accents.",
        theme: CYBERPUNK_PURPLE,
        look: glowing(75),
    },
    BuiltIn {
        id: "premium-gold",
        name: "Premium Gold",
        description: "Obsidian black, satin gold and elegant surfaces.",
        theme: PREMIUM_GOLD,
        look: glowing(30),
    },
    BuiltIn {
        id: "frost-blue",
        name: "Frost Blue",
        description: "Cold black, ice blue and steel surfaces.",
        theme: FROST_BLUE,
        look: glowing(45),
    },
    BuiltIn {
        id: "terminal",
        name: "Terminal",
        description: "A terminal client's look: black, light grey, square and monospace.",
        theme: TERMINAL,
        look: Look {
            neon_glow: Some(0),
            corners: Some(0),
            round: Some(0),
        },
    },
    BuiltIn {
        id: "y2k",
        name: "Y2K",
        description: "The retro web of 2000: violet glass, pastel sky, checkered floor, pixel emoji and sparkles.",
        theme: Y2K,
        look: glowing(55),
    },
    BuiltIn {
        id: "frutiger-aero",
        name: "Frutiger Aero",
        description: "Aqua glass over sky, water bubbles and grass, glossy emoji.",
        theme: FRUTIGER_AERO,
        look: glowing(40),
    },
    BuiltIn {
        id: "windows-xp",
        name: "Windows XP",
        description: "Deep blue panels over a green hill, a green accent and 2001-style emoji.",
        theme: WINDOWS_XP,
        look: glowing(20),
    },
    BuiltIn {
        id: "windows-7",
        name: "Windows 7",
        description: "Dark blue glass over streaks of light, glassy emoji.",
        theme: WINDOWS_7,
        look: glowing(35),
    },
    BuiltIn {
        id: "black-glass",
        name: "Black Glass",
        description: "DarkMatter's dark glass: your desktop shows through, with a blue accent.",
        theme: BLACK_GLASS,
        look: glowing(85),
    },
];

/// Discord's own looks among [`BUILT_IN`], which Themes lists apart from
/// the others.
pub const DISCORDS: [&str; 4] = ["discord", "discord-light", "discord-ash", "discord-onyx"];

/// Themes BACKCORD no longer comes with, by id, and their colours.
const RETIRED: [(&str, Theme); 2] = [("vencord", VENCORD), ("testcord", TESTCORD)];

/// The id that stands for `id` now: a retired built-in theme's is
/// BACKDOOR's, the default; any other stays as it is.
pub fn current_id(id: &str) -> &str {
    if RETIRED.iter().any(|(retired, _)| *retired == id) {
        BUILT_IN[0].id
    } else {
        id
    }
}

pub fn find(id: &str) -> Option<&'static BuiltIn> {
    BUILT_IN.iter().find(|theme| theme.id == id)
}

/// A theme Appearance offers, built in or the person's own, and its id. A
/// retired built-in theme's id finds BACKDOOR.
pub fn lookup<'a>(id: &str, custom: &'a [Custom]) -> Option<(&'a str, Theme)> {
    find(current_id(id))
        .map(|built_in| (built_in.id, built_in.theme))
        .or_else(|| {
            custom
                .iter()
                .find(|custom| custom.id == id)
                .map(|custom| (custom.id.as_str(), custom.theme))
        })
}

/// The theme a layout chose, and its id: BACKDOOR when it chose none, or
/// one this version doesn't have or the person deleted.
pub fn chosen<'a>(id: Option<&str>, custom: &'a [Custom]) -> (&'a str, Theme) {
    id.and_then(|id| lookup(id, custom))
        .unwrap_or((BUILT_IN[0].id, BUILT_IN[0].theme))
}

/// A colour's name as `layout.json` has it.
pub fn token(name: &str) -> String {
    name.replace('_', "-")
}

/// Where a colour named as `layout.json` has it is in [`Theme::colour`].
fn token_index(token: &str) -> Option<usize> {
    Theme::NAMES.iter().position(|name| {
        name.bytes()
            .map(|byte| if byte == b'_' { b'-' } else { byte })
            .eq(token.bytes())
    })
}

/// A colour written `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub fn parse(text: &str) -> Option<Colour> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        3 => {
            let nibble = |shift: u32| ((value >> shift) & 0xf) * 0x11;
            Some(rgb((nibble(8) << 16) | (nibble(4) << 8) | nibble(0)))
        }
        6 => Some(rgb(value)),
        8 => Some(rgba(value)),
        _ => None,
    }
}

/// A colour as `#rrggbb`, or `#rrggbbaa` when it isn't opaque.
pub fn hex(colour: Colour) -> String {
    let rgb = colour.rgb_part();
    match colour.alpha() {
        0xff => format!("#{rgb:06x}"),
        alpha => format!("#{rgb:06x}{alpha:02x}"),
    }
}

/// One of the person's own themes, as a layout keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    /// `custom:` and a number: no built-in id has a colon. See [`tidy`].
    pub id: String,
    pub name: String,
    /// The built-in theme it began as a copy of, whose colours stand in for
    /// any it doesn't name, such as one added since it was saved. One that
    /// began as a retired theme keeps that theme's colours and names
    /// BACKDOOR; one whose base BACKCORD doesn't know takes BACKDOOR's.
    pub base: &'static str,
    pub theme: Theme,
}

/// A custom theme in `layout.json`: each colour as text, by its name as
/// [`token`] gives it.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Stored {
    id: String,
    name: String,
    base: String,
    dark: Option<bool>,
    colours: std::collections::BTreeMap<String, String>,
}

impl From<Stored> for Custom {
    fn from(stored: Stored) -> Self {
        let (base, mut theme) = match RETIRED.iter().find(|(id, _)| *id == stored.base) {
            Some((id, colours)) => (current_id(id), *colours),
            None => {
                let base = find(&stored.base).unwrap_or(&BUILT_IN[0]);
                (base.id, base.theme)
            }
        };
        theme.dark = stored.dark.unwrap_or(theme.dark);
        for (token, text) in &stored.colours {
            if let (Some(slot), Some(colour)) = (
                token_index(token).and_then(|index| theme.colour_mut(index)),
                parse(text),
            ) {
                *slot = colour;
            }
        }
        // A colour added since it was saved is as the window drew it then,
        // which may follow its own colours rather than its base's.
        let first = theme;
        for (index, name) in Theme::NAMES.iter().enumerate().skip(FIRST) {
            // A mention follows the theme's own link, not its base's.
            if *name == "mention" && !stored.colours.contains_key("link") {
                continue;
            }
            if !stored.colours.contains_key(&token(name))
                && let (Some(now), Some(slot)) = (added(&first, name), theme.colour_mut(index))
            {
                *slot = now;
            }
        }
        Self {
            id: stored.id,
            name: stored.name,
            base,
            theme,
        }
    }
}

impl From<&Custom> for Stored {
    fn from(custom: &Custom) -> Self {
        let colours = Theme::NAMES
            .iter()
            .enumerate()
            .filter_map(|(index, name)| Some((token(name), hex(custom.theme.colour(index)?))))
            .collect();
        Self {
            id: custom.id.clone(),
            name: custom.name.clone(),
            base: custom.base.to_owned(),
            dark: Some(custom.theme.dark),
            colours,
        }
    }
}

impl serde::Serialize for Custom {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Stored::from(self).serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Custom {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Stored::deserialize(deserializer).map(Self::from)
    }
}

/// The themes in a file to import: one theme as BACKCORD exports it, a
/// list of them, a whole `layout.json`, or just colours by name, as a theme
/// written by hand often is. Colour names may use `_` or capitals, the
/// colours may sit under `colors`, and a file Notepad saved with a BOM
/// reads the same. A theme with no name takes `file_name`'s; one that
/// doesn't say whether it's dark is as dark as its chat's colour.
pub fn import(text: &str, file_name: &str) -> Vec<Custom> {
    let text = text.trim_start_matches('\u{feff}');
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let items = match value {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(ref object) => match object.get("custom_themes") {
            Some(serde_json::Value::Array(items)) => items.clone(),
            _ => vec![value],
        },
        _ => Vec::new(),
    };
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    items
        .iter()
        .filter_map(|item| imported(item.as_object()?, stem))
        .take(32)
        .collect()
}

/// One theme to import, if it names a colour BACKCORD has.
fn imported(item: &serde_json::Map<String, serde_json::Value>, stem: &str) -> Option<Custom> {
    let colours = ["colours", "colors"]
        .iter()
        .find_map(|key| item.get(*key)?.as_object())
        .unwrap_or(item);
    let colours: std::collections::BTreeMap<String, String> = colours
        .iter()
        .filter_map(|(name, value)| {
            let token = name.trim().to_ascii_lowercase().replace('_', "-");
            token_index(&token)?;
            let text = value.as_str()?.trim();
            let text = if text.starts_with('#') {
                text.to_owned()
            } else {
                format!("#{text}")
            };
            parse(&text)?;
            Some((token, text))
        })
        .collect();
    if colours.is_empty() {
        return None;
    }
    let text = |key: &str| {
        item.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    };
    let name = match text("name").trim() {
        "" => stem.to_owned(),
        name => name.to_owned(),
    };
    // One that doesn't say whether it's dark is as dark as its chat.
    let dark = item
        .get("dark")
        .and_then(serde_json::Value::as_bool)
        .or_else(|| {
            let rgb = parse(colours.get("chat")?)?.rgb_part();
            let [r, g, b] = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff].map(f64::from);
            Some(0.2126 * r + 0.7152 * g + 0.0722 * b < 128.0)
        });
    Some(Custom::from(Stored {
        id: String::new(),
        name,
        base: text("base").to_owned(),
        dark,
        colours,
    }))
}

/// The number in a custom theme's id, if it's one BACKCORD gives.
fn custom_number(id: &str) -> Option<u32> {
    id.strip_prefix("custom:")?.parse().ok()
}

/// An id for a new custom theme, after those there are.
pub fn new_id(custom: &[Custom]) -> String {
    let last = custom
        .iter()
        .filter_map(|custom| custom_number(&custom.id))
        .max()
        .unwrap_or(0);
    format!("custom:{}", last + 1)
}

/// Gives a new id to each custom theme from `layout.json` whose id BACKCORD
/// wouldn't have given, or that another has, so that ids stay apart from
/// the built-in ones and from each other.
pub fn tidy(custom: &mut [Custom]) {
    let mut seen = std::collections::HashSet::new();
    let unfit: Vec<usize> = (0..custom.len())
        .filter(|&index| {
            custom_number(&custom[index].id).is_none() || !seen.insert(custom[index].id.clone())
        })
        .collect();
    for index in unfit {
        custom[index].id = new_id(custom);
    }
}

/// A theme a new one can start as.
pub struct Start<'a> {
    pub id: &'a str,
    /// The built-in theme it is or began as.
    pub base: &'static str,
    pub name: &'a str,
    pub theme: Theme,
}

/// What a new theme can start as: every theme Appearance offers, in its
/// order.
pub fn starts(custom: &[Custom]) -> impl Iterator<Item = Start<'_>> {
    BUILT_IN
        .iter()
        .map(|built_in| Start {
            id: built_in.id,
            base: built_in.id,
            name: built_in.name,
            theme: built_in.theme,
        })
        .chain(custom.iter().map(|custom| Start {
            id: &custom.id,
            base: custom.base,
            name: &custom.name,
            theme: custom.theme,
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_a_theme_of_just_colours_as_well_as_an_exported_one() {
        // Colours alone, as a hand-written theme is, with a BOM.
        let flat =
            "\u{feff}{\"rail\": \"#08080B\", \"chat\": \"#0B0B0F\", \"row-hover\": \"#191920\",
            \"Accent_Hover\": \"4752C4\", \"shimmer\": \"#FFFFFF10\", \"unknown\": \"#123456\"}";
        let themes = import(flat, "C:\\Users\\x\\discord.json");
        assert_eq!(themes.len(), 1);
        let theme = &themes[0];
        assert_eq!(theme.name, "discord");
        assert_eq!(hex(theme.theme.rail), "#08080b");
        assert_eq!(hex(theme.theme.row_hover), "#191920");
        assert_eq!(hex(theme.theme.accent_hover), "#4752c4");
        assert_eq!(hex(theme.theme.shimmer), "#ffffff10");
        assert!(theme.theme.dark, "a dark chat makes a dark theme");
        let light = import(
            r##"{"name": "Day", "colors": {"chat": "#ffffff"}}"##,
            "x.json",
        );
        assert_eq!(light[0].name, "Day");
        assert!(!light[0].theme.dark);
        // As BACKCORD exports one, and back.
        let exported = serde_json::to_string(&themes[0]).unwrap();
        assert_eq!(import(&exported, "other.json")[0].theme, themes[0].theme);
        // Not a theme.
        assert!(import("{\"hello\": 1}", "x.json").is_empty());
        assert!(import("not json", "x.json").is_empty());
    }

    #[test]
    fn colours_read_and_write_as_hex() {
        assert_eq!(parse("#ffbf47"), Some(Colour::rgb(0xffbf47)));
        assert_eq!(parse("#fff"), Some(Colour::rgb(0xffffff)));
        assert_eq!(parse("#ffbf4726").map(Colour::alpha), Some(0x26));
        assert_eq!(parse("ffbf47"), None);
        assert_eq!(hex(Colour::rgba(0xffffff10)), "#ffffff10");
        assert_eq!(hex(BACKDOOR.accent), "#e02424");
    }

    #[test]
    fn a_custom_theme_takes_its_bases_colour_for_any_it_lacks() {
        // A base this version doesn't have: BACKDOOR's colours stand in.
        let stored = r##"{"id": "custom:1", "name": "Plum", "base": "nord",
            "colours": {"chat": "#2a1a3a", "nonsense": "#000", "rail": "blue"}}"##;
        let custom: Custom = serde_json::from_str(stored).unwrap();
        assert_eq!(custom.base, "backdoor");
        assert_eq!(custom.theme.chat, Colour::rgb(0x2a1a3a));
        assert_eq!(custom.theme.rail, BACKDOOR.rail, "not a colour");
        assert_eq!(custom.theme.dark, BACKDOOR.dark);
        assert_eq!(
            chosen(Some("custom:1"), std::slice::from_ref(&custom)).1,
            custom.theme
        );
        assert_eq!(chosen(Some("gone"), &[custom]).0, "backdoor");
    }

    #[test]
    fn discords_looks_are_built_in_and_the_only_ones_named_for_it() {
        for built_in in &BUILT_IN {
            assert_eq!(
                DISCORDS.contains(&built_in.id),
                built_in.name.starts_with("Discord"),
                "{}",
                built_in.id
            );
        }
        assert!(DISCORDS.iter().all(|id| find(id).is_some()));
    }

    #[test]
    fn the_built_in_themes_start_with_backdoor() {
        let ids: Vec<&str> = BUILT_IN.iter().map(|built_in| built_in.id).collect();
        assert_eq!(
            ids,
            [
                "backdoor",
                "discord",
                "discord-light",
                "discord-ash",
                "discord-onyx",
                "inferno-red",
                "cyberpunk-purple",
                "premium-gold",
                "frost-blue",
                "terminal",
                "y2k",
                "frutiger-aero",
                "windows-xp",
                "windows-7",
                "black-glass"
            ]
        );
        assert_eq!(chosen(None, &[]), ("backdoor", BACKDOOR));
        assert_eq!(find("discord").map(|found| found.look), Some(DEFAULT_LOOK));
        assert_eq!(find("backdoor").map(|found| found.look), Some(DEFAULT_LOOK));
    }

    /// The four themes from BACKCORD Spark's presets have their colours and
    /// neon as the file gives them, but for the colours [`retinted`] gives
    /// in the theme's own hue, and round corners and avatars where the file
    /// has them square: every built-in theme is 100 and 100.
    #[test]
    fn the_spark_themes_match_their_presets() {
        let file: serde_json::Value = serde_json::from_str(include_str!(
            "../../../testing/fixtures/backcord_spark_4_themes.json"
        ))
        .unwrap();
        let presets = file["themes"].as_array().unwrap();
        assert_eq!(presets.len(), 4);
        for preset in presets {
            let id = preset["id"].as_str().unwrap();
            let built_in = find(id).unwrap_or_else(|| panic!("{id} is built in"));
            assert_eq!(
                built_in.name.to_uppercase(),
                preset["name"].as_str().unwrap()
            );
            let colours = preset["colors"].as_object().unwrap();
            assert_eq!(colours.len(), FIRST, "{id} names every colour of its time");
            for (name, value) in colours {
                let index = token_index(name).unwrap_or_else(|| panic!("{name}"));
                let want = retinted(id, name).unwrap_or(value.as_str().unwrap());
                assert_eq!(built_in.theme.colour(index), parse(want), "{id} {name}");
            }
            let settings = &preset["settings"];
            let percent = |key: &str| settings[key].as_u64().and_then(|n| u8::try_from(n).ok());
            assert_eq!(built_in.look.neon_glow, percent("neonIntensity"), "{id}");
            assert_eq!(percent("cornerRadius"), Some(0), "{id}");
            assert_eq!(percent("avatarIconRadius"), Some(0), "{id}");
            // Opaque menus with no blur, no background or DM icon picture:
            // what choosing a built-in theme puts back anyway.
            assert_eq!(percent("menuOpacity"), Some(100));
            assert_eq!(percent("menuBlur"), Some(0));
            assert!(settings["dmIconImage"].is_null() && settings["customBackground"].is_null());
            assert_eq!(settings["density"], "balanced");
        }
    }

    /// A theme saved before the colours added since: each is as the window
    /// drew it then, the mention its own link's, a light one's scroll bars,
    /// code and destructive rows a light theme's; one it names stays.
    #[test]
    fn a_theme_saved_before_the_added_colours_looks_as_it_did() {
        let stored = r##"{"id": "custom:1", "name": "Old", "base": "discord",
            "colours": {"link": "#00ff00", "idle": "#123456"}}"##;
        let custom: Custom = serde_json::from_str(stored).unwrap();
        assert_eq!(custom.theme.mention, Colour::rgb(0x00ff00), "its own link");
        assert_eq!(custom.theme.idle, Colour::rgb(0x123456));
        assert_eq!(custom.theme.danger_text, Colour::rgb(0xfa777c));
        assert_eq!(custom.theme.mention_highlight, Colour::rgba(0xea980016));
        assert_eq!(custom.theme.dim, Colour::rgba(0x000000b3));
        let light: Custom = serde_json::from_str(
            r##"{"id": "custom:2", "name": "Day", "base": "backdoor", "dark": false,
            "colours": {"danger": "#aa0000"}}"##,
        )
        .unwrap();
        assert_eq!(light.theme.danger_text, Colour::rgb(0xaa0000));
        assert_eq!(light.theme.scrollbar, Colour::rgba(0x0000004d));
        assert_eq!(light.theme.code_keyword, Colour::rgb(0xcf222e));
        // Imported without saying, light by its chat.
        let day = import(r##"{"chat": "#ffffff"}"##, "day.json");
        assert_eq!(day[0].theme.code_string, Colour::rgb(0x0a3069));
        // Saved again, it names them all and reads back the same.
        let again: Custom = serde_json::from_str(&serde_json::to_string(&light).unwrap()).unwrap();
        assert_eq!(again.theme, light.theme);
        // Every built-in theme's mention is its link's, but BACKDOOR's.
        for built_in in BUILT_IN.iter().skip(1) {
            assert_eq!(
                built_in.theme.mention, built_in.theme.link,
                "{}",
                built_in.id
            );
        }
    }

    /// BACKDOOR's links are blue and its rings orange, its mentions still
    /// red; Inferno Red, drawn from it, keeps the link it had. A custom
    /// theme that names neither link nor mention takes both from BACKDOOR.
    #[test]
    fn backdoors_links_and_rings_are_its_own() {
        assert_eq!(hex(BACKDOOR.link), "#4d8eff");
        assert_eq!(hex(BACKDOOR.live), "#ff3b00");
        assert_eq!(hex(BACKDOOR.mention), "#ff4d4d");
        assert_eq!(hex(INFERNO_RED.link), "#ff4d4d");
        assert_eq!(hex(INFERNO_RED.live), "#ff3d1f");
        assert_eq!(hex(INFERNO_RED.mention), "#ff4d4d");
        let custom: Custom = serde_json::from_str(
            r##"{"id": "custom:1", "name": "Plum", "base": "backdoor",
            "colours": {"chat": "#2a1a3a"}}"##,
        )
        .unwrap();
        assert_eq!(custom.theme.link, BACKDOOR.link);
        assert_eq!(custom.theme.mention, BACKDOOR.mention);
    }

    /// Only BACKDOOR brings defaults of its own for what was never set.
    #[test]
    fn only_backdoor_has_defaults_of_its_own() {
        assert_eq!(defaults("backdoor"), BACKDOOR_DEFAULTS);
        for id in BUILT_IN.iter().skip(1).map(|built_in| built_in.id) {
            assert_eq!(defaults(id), Defaults::default(), "{id}");
        }
        assert_eq!(defaults("custom:1"), Defaults::default());
    }

    /// Made light, the added colours still as a dark theme has them become
    /// a light theme's; one the person chose stays.
    #[test]
    fn making_a_theme_light_changes_the_added_colours_left_as_they_were() {
        let mut theme = Theme {
            code_string: Colour::rgb(0x123456),
            ..BACKDOOR
        };
        set_dark(&mut theme, false);
        assert!(!theme.dark);
        assert_eq!(theme.danger_text, theme.danger);
        assert_eq!(theme.code_keyword, Colour::rgb(0xcf222e));
        assert_eq!(theme.code_string, Colour::rgb(0x123456), "chosen");
        assert_eq!(theme.idle, BACKDOOR.idle, "the same either way");
        set_dark(&mut theme, true);
        assert_eq!(theme.danger_text, BACKDOOR.danger_text);
        assert_eq!(theme.code_keyword, BACKDOOR.code_keyword);
    }

    /// Vencord and Testcord are gone: a layout that chose one shows
    /// BACKDOOR, and a custom theme copied from one keeps its colours.
    #[test]
    fn a_retired_theme_gives_way_to_backdoor() {
        assert_eq!(chosen(Some("vencord"), &[]).0, "backdoor");
        assert_eq!(chosen(Some("testcord"), &[]).1, BACKDOOR);
        assert!(find("vencord").is_none());
        let stored = r##"{"id": "custom:1", "name": "Mine", "base": "testcord",
            "colours": {"chat": "#2a1a3a"}}"##;
        let custom: Custom = serde_json::from_str(stored).unwrap();
        assert_eq!(custom.base, "backdoor");
        assert_eq!(custom.theme.chat, Colour::rgb(0x2a1a3a));
        assert_eq!(custom.theme.accent, TESTCORD.accent);
    }

    /// The colours of BACKCORD Spark's presets drawn in another theme's hue
    /// (the speaking rings, the online and connected marks, the meter's loud
    /// part), retinted in the theme's own: `id`'s `name`, as `#rrggbb`.
    fn retinted(id: &str, name: &str) -> Option<&'static str> {
        Some(match (id, name) {
            // Lifted until it reads at 4.5:1 on every ground.
            ("inferno-red", "muted") => "#80828a",
            ("cyberpunk-purple", "muted") => "#8b7e98",
            ("premium-gold", "muted") => "#8c8473",
            ("frost-blue", "muted") => "#7e8f9d",
            ("inferno-red", "live") => "#ff3d1f",
            ("inferno-red", "loud") => "#ff8a1f",
            ("premium-gold", "live") => "#f2c14e",
            ("premium-gold", "loud") => "#e8902a",
            ("frost-blue", "live") => "#4fd8ff",
            ("frost-blue", "loud") => "#9ee8ff",
            _ => return None,
        })
    }

    /// Black Glass is built in and chosen by its id, in DarkMatter's
    /// colours: its grounds, text and accent; its rings neon white, at the
    /// strongest glow.
    #[test]
    fn black_glass_takes_darkmatters_colours() {
        let built_in = find("black-glass").expect("built in");
        assert_eq!(built_in.name, "Black Glass");
        assert_eq!(
            chosen(Some("black-glass"), &[]),
            ("black-glass", BLACK_GLASS)
        );
        assert!(built_in.theme.dark);
        assert_eq!(
            [
                BLACK_GLASS.rail,
                BLACK_GLASS.sidebar,
                BLACK_GLASS.chat,
                BLACK_GLASS.raised,
                BLACK_GLASS.tooltip,
            ],
            [
                Colour::rgb(0x0c0e12),
                Colour::rgb(0x101218),
                Colour::rgb(0x161921),
                Colour::rgb(0x161921),
                Colour::rgb(0x161921),
            ]
        );
        assert_eq!(BLACK_GLASS.text, Colour::rgb(0xe0e0e0));
        assert_eq!(BLACK_GLASS.muted, Colour::rgb(0x8a8e94));
        assert_eq!(BLACK_GLASS.accent, Colour::rgb(0x25ace8));
        assert_eq!(BLACK_GLASS.link, BLACK_GLASS.accent);
        assert_eq!(
            BLACK_GLASS.live,
            Colour::rgb(0xe6e6e6),
            "neon white rings, a touch soft"
        );
        assert_eq!(built_in.look.neon_glow, Some(85));
    }

    /// Every built-in theme has round corners and avatars, BACKCORD's 100:
    /// none brings a roundness of its own, but Terminal, square as a
    /// terminal is.
    #[test]
    fn every_built_in_theme_is_round() {
        for built_in in BUILT_IN.iter().filter(|built_in| built_in.id != "terminal") {
            assert_eq!(built_in.look.corners, None, "{}", built_in.id);
            assert_eq!(built_in.look.round, None, "{}", built_in.id);
        }
        let terminal = find("terminal").expect("terminal").look;
        assert_eq!((terminal.corners, terminal.round), (Some(0), Some(0)));
    }

    /// WCAG's contrast between two opaque colours, from 1 to 21.
    fn contrast(one: Colour, other: Colour) -> f64 {
        let luminance = |colour: Colour| {
            let part = |value: u8| {
                let value = f64::from(value) / 255.0;
                if value <= 0.040_45 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(colour.red())
                + 0.7152 * part(colour.green())
                + 0.0722 * part(colour.blue())
        };
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    /// Every text of every built-in theme reads on every ground it's
    /// written on: 4.5:1 or more, WCAG's AA for small text.
    #[test]
    fn every_built_in_themes_text_reads_on_its_grounds() {
        for built_in in &BUILT_IN {
            let theme = &built_in.theme;
            for name in [
                "text",
                "secondary",
                "muted",
                "link",
                "mention",
                "danger_text",
                "code_keyword",
                "code_string",
                "code_comment",
                "code_literal",
                "code_meta",
                "code_added",
                "code_removed",
            ] {
                for ground in [
                    "rail", "sidebar", "panel", "chat", "stage", "raised", "field", "sunken",
                    "tooltip",
                ] {
                    let colour = |name: &str| {
                        token_index(&token(name))
                            .and_then(|index| theme.colour(index))
                            .expect("a colour of the theme")
                    };
                    let ratio = contrast(colour(name), colour(ground));
                    assert!(
                        ratio >= 4.5,
                        "{}: {name} on {ground} is {ratio:.2}:1",
                        built_in.id
                    );
                }
            }
        }
    }

    /// So do a name and a message, over a row under the pointer or chosen.
    #[test]
    fn every_built_in_themes_text_reads_on_a_lit_row() {
        for built_in in &BUILT_IN {
            let theme = &built_in.theme;
            for (name, ink) in [("text", theme.text), ("secondary", theme.secondary)] {
                for (row, ground) in [
                    ("hover", theme.hover),
                    ("active", theme.active),
                    ("row_hover", theme.row_hover),
                ] {
                    let ratio = contrast(ink, ground);
                    assert!(
                        ratio >= 4.5,
                        "{}: {name} on {row} is {ratio:.2}:1",
                        built_in.id
                    );
                }
            }
        }
    }

    /// Discord's four looks are there, one of them light, and a copy of the
    /// light one made dark takes a dark theme's red text and code.
    #[test]
    fn discords_light_ash_and_onyx_are_built_in() {
        for (id, dark) in [
            ("discord-light", false),
            ("discord-ash", true),
            ("discord-onyx", true),
        ] {
            assert_eq!(find(id).map(|found| found.theme.dark), Some(dark), "{id}");
        }
        assert_eq!(chosen(Some("discord-light"), &[]).1, DISCORD_LIGHT);
        let mut copy = DISCORD_LIGHT;
        set_dark(&mut copy, true);
        assert_eq!(copy.danger_text, DARK_ADDED.danger_text);
        assert_eq!(copy.code_comment, DARK_ADDED.code_comment);
    }

    /// The rings of those speaking (`live`) and the loud part of the meter
    /// take the theme's own hue: ice blue in Frost Blue, ember red in Inferno
    /// Red, gold in Premium Gold. Destructive red stays red.
    #[test]
    fn the_rings_take_the_themes_hue() {
        let rgb = |c: Colour| {
            (
                i32::from(c.red()),
                i32::from(c.green()),
                i32::from(c.blue()),
            )
        };
        for colour in [
            FROST_BLUE.live,
            FROST_BLUE.loud,
            FROST_BLUE.accent,
            FROST_BLUE.link,
        ] {
            let (r, g, b) = rgb(colour);
            assert!(b > r + 60 && b >= g, "{} is icy", hex(colour));
        }
        for colour in [INFERNO_RED.live, INFERNO_RED.loud, INFERNO_RED.accent] {
            let (r, g, b) = rgb(colour);
            assert!(
                r > 200 && r > g + 100 && r > b + 150,
                "{} is ember",
                hex(colour)
            );
        }
        for colour in [
            PREMIUM_GOLD.live,
            PREMIUM_GOLD.loud,
            PREMIUM_GOLD.accent,
            PREMIUM_GOLD.link,
        ] {
            let (r, g, b) = rgb(colour);
            assert!(r > g && g > b + 50 && g * 2 > r, "{} is gold", hex(colour));
        }
        for theme in [FROST_BLUE, INFERNO_RED, PREMIUM_GOLD] {
            let (r, g, b) = rgb(theme.danger);
            assert!(
                r > g + 100 && r > b + 50,
                "{} warns in red",
                hex(theme.danger)
            );
        }
    }
}
