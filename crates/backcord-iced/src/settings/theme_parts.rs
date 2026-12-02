//! What each of a theme's colours paints, in words anyone can follow:
//! its name, a line on where it shows and the part of the window it
//! belongs to, which the theme editor groups it under and Themes' preview
//! shows while it changes. Found by reading where the window paints with
//! each; see docs/themes.md. `avatar`, which nothing paints, isn't here.

/// A part of the window, as the editor groups the colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Main,
    Text,
    Servers,
    Channels,
    Chat,
    Messages,
    Code,
    Panels,
    Popups,
    Controls,
    Calls,
    Danger,
    Window,
}

impl Area {
    /// In the editor's order.
    pub const ALL: [Area; 13] = [
        Area::Main,
        Area::Text,
        Area::Servers,
        Area::Channels,
        Area::Chat,
        Area::Messages,
        Area::Code,
        Area::Panels,
        Area::Popups,
        Area::Controls,
        Area::Calls,
        Area::Danger,
        Area::Window,
    ];

    /// Its heading (English; the window translates it).
    pub fn title(self) -> &'static str {
        match self {
            Area::Main => "MAIN COLOUR",
            Area::Text => "TEXT",
            Area::Servers => "SERVER LIST",
            Area::Channels => "CHANNEL LIST",
            Area::Chat => "CHAT",
            Area::Messages => "MESSAGES",
            Area::Code => "CODE IN MESSAGES",
            Area::Panels => "SIDE PANELS",
            Area::Popups => "MENUS AND POPUPS",
            Area::Controls => "FIELDS AND BUTTONS",
            Area::Calls => "CALLS AND STATUS",
            Area::Danger => "DELETING AND WARNINGS",
            Area::Window => "WINDOW",
        }
    }
}

/// A colour of a theme: its name in `Theme::NAMES`, its part of the
/// window, what it's called and where it shows (English; the window
/// translates them).
pub struct Part {
    pub name: &'static str,
    pub area: Area,
    pub label: &'static str,
    pub about: &'static str,
}

/// Every colour the editor shows, by area.
pub const PARTS: [Part; 53] = [
    Part {
        name: "accent",
        area: Area::Main,
        label: "Main colour",
        about: "Main buttons, switches that are on, the chosen server's marker, ticked boxes and selected text.",
    },
    Part {
        name: "accent_hover",
        area: Area::Main,
        label: "Main colour under the pointer",
        about: "A main button with the pointer over it.",
    },
    Part {
        name: "on_accent",
        area: Area::Main,
        label: "Text on the main colour",
        about: "Words and icons on main buttons and on the chosen server.",
    },
    Part {
        name: "accent_soft",
        area: Area::Main,
        label: "Soft main colour",
        about: "Your own reactions, the answer you chose in a poll, and commands in the message box.",
    },
    Part {
        name: "text",
        area: Area::Text,
        label: "Text",
        about: "Messages, names, titles, and channels that are open or unread.",
    },
    Part {
        name: "secondary",
        area: Area::Text,
        label: "Secondary text",
        about: "Icons on buttons, labels, descriptions and channel topics.",
    },
    Part {
        name: "muted",
        area: Area::Text,
        label: "Faded text",
        about: "Read channels, categories, message times and the hint in empty fields.",
    },
    Part {
        name: "faint",
        area: Area::Text,
        label: "Faintest text",
        about: "Buttons and fields you can't use yet, and the dot of those offline.",
    },
    Part {
        name: "link",
        area: Area::Text,
        label: "Links",
        about: "Web addresses and embed titles in messages.",
    },
    Part {
        name: "mention",
        area: Area::Text,
        label: "Mentions",
        about: "@names, roles and channels named in messages, on a pill of their colour.",
    },
    Part {
        name: "rail",
        area: Area::Servers,
        label: "Server list background",
        about: "The column of server icons on the far left, and the window's title bar.",
    },
    Part {
        name: "outline",
        area: Area::Servers,
        label: "Server list separators",
        about: "The short lines between the servers and under a server's name.",
    },
    Part {
        name: "sidebar",
        area: Area::Channels,
        label: "Channel list background",
        about: "The list of channels and direct messages; also embeds, files and polls in messages.",
    },
    Part {
        name: "hover",
        area: Area::Channels,
        label: "Row under the pointer",
        about: "A channel, direct message, member or list row with the pointer over it.",
    },
    Part {
        name: "active",
        area: Area::Channels,
        label: "Open channel",
        about: "The channel or conversation that's open, and the chosen row in lists.",
    },
    Part {
        name: "chat",
        area: Area::Chat,
        label: "Chat background",
        about: "Behind the messages, the member list and dialogs.",
    },
    Part {
        name: "outline_chat",
        area: Area::Chat,
        label: "Line under the channel's name",
        about: "Across the top of the chat and beside the member list.",
    },
    Part {
        name: "field",
        area: Area::Chat,
        label: "Message box",
        about: "Where you write, the search boxes over the channel list, and sliders' tracks.",
    },
    Part {
        name: "outline_field",
        area: Area::Chat,
        label: "Message box outline",
        about: "The edge round where you write and round a message being edited.",
    },
    Part {
        name: "row_hover",
        area: Area::Messages,
        label: "Message under the pointer",
        about: "The message the pointer is over.",
    },
    Part {
        name: "mention_highlight",
        area: Area::Messages,
        label: "Messages that mention you",
        about: "Their background; the bar at their left is the same colour, solid.",
    },
    Part {
        name: "reply_highlight",
        area: Area::Messages,
        label: "Message you're replying to",
        about: "Its background while you write the reply; the bar at its left is the same colour, solid.",
    },
    Part {
        name: "reply_spine",
        area: Area::Messages,
        label: "Reply line and quotes",
        about: "The curved line to the message replied to, and the bar beside quoted text.",
    },
    Part {
        name: "search_highlight",
        area: Area::Messages,
        label: "Words found by search",
        about: "The marker over the words a search found, in its results.",
    },
    Part {
        name: "code_keyword",
        area: Area::Code,
        label: "Code: keywords",
        about: "Words such as if, fn and return, in code blocks that name their language.",
    },
    Part {
        name: "code_string",
        area: Area::Code,
        label: "Code: text in quotes",
        about: "Text between quotes in code blocks.",
    },
    Part {
        name: "code_comment",
        area: Area::Code,
        label: "Code: comments",
        about: "Comments in code blocks.",
    },
    Part {
        name: "code_literal",
        area: Area::Code,
        label: "Code: numbers and values",
        about: "Numbers and values such as true and null.",
    },
    Part {
        name: "code_meta",
        area: Area::Code,
        label: "Code: attributes and variables",
        about: "Attributes, decorators, #include lines and a shell's $variables.",
    },
    Part {
        name: "code_added",
        area: Area::Code,
        label: "Code: added lines",
        about: "Lines starting with + in a diff.",
    },
    Part {
        name: "code_removed",
        area: Area::Code,
        label: "Code: removed lines",
        about: "Lines starting with - in a diff.",
    },
    Part {
        name: "panel",
        area: Area::Panels,
        label: "Side panels and Settings",
        about: "Settings, the pinned messages and threads lists, the profile beside a DM, the emoji picker's sides and code in messages.",
    },
    Part {
        name: "raised",
        area: Area::Popups,
        label: "Menus and cards",
        about: "Right-click menus, the toolbar over a message, reactions, call buttons and servers without a picture.",
    },
    Part {
        name: "edge",
        area: Area::Popups,
        label: "Edges of popups",
        about: "The outline of dialogs, cards, popups and the toolbar over a message.",
    },
    Part {
        name: "tooltip",
        area: Area::Popups,
        label: "Tooltips",
        about: "The small label that shows over a button or a server.",
    },
    Part {
        name: "dim",
        area: Area::Popups,
        label: "Shade behind dialogs",
        about: "Darkens the window behind dialogs, Settings, profiles and cards.",
    },
    Part {
        name: "shimmer",
        area: Area::Popups,
        label: "Loading placeholders",
        about: "The shapes shown while a profile's friends and servers load.",
    },
    Part {
        name: "sunken",
        area: Area::Controls,
        label: "Text fields",
        about: "Text boxes in dialogs and Settings, the search fields, and spoilers not yet shown.",
    },
    Part {
        name: "button_default",
        area: Area::Controls,
        label: "Plain buttons",
        about: "Buttons that aren't the main one, such as Cancel, and the soundboard's sounds.",
    },
    Part {
        name: "button_default_hover",
        area: Area::Controls,
        label: "Plain buttons under the pointer",
        about: "A plain button with the pointer over it.",
    },
    Part {
        name: "overlay",
        area: Area::Controls,
        label: "Glow under the pointer",
        about: "The light wash over icons, menu rows and small buttons under the pointer.",
    },
    Part {
        name: "stage",
        area: Area::Calls,
        label: "Call background",
        about: "Behind the call's tiles, in a server or a DM.",
    },
    Part {
        name: "live",
        area: Area::Calls,
        label: "Online, connected and speaking",
        about: "The online dot, the rings round those speaking, Voice Connected and confirming buttons.",
    },
    Part {
        name: "loud",
        area: Area::Calls,
        label: "Loud voice",
        about: "The loud part of the microphone's meter.",
    },
    Part {
        name: "idle",
        area: Area::Calls,
        label: "Idle",
        about: "The moon of those idle, on their picture.",
    },
    Part {
        name: "dnd",
        area: Area::Calls,
        label: "Do Not Disturb",
        about: "The dot of those who don't want to be disturbed.",
    },
    Part {
        name: "danger",
        area: Area::Danger,
        label: "Danger",
        about: "Delete and Leave buttons, unread mention counts, the NEW line and errors.",
    },
    Part {
        name: "danger_hover",
        area: Area::Danger,
        label: "Danger under the pointer",
        about: "A red button with the pointer over it, such as hanging up.",
    },
    Part {
        name: "on_danger",
        area: Area::Danger,
        label: "Text on danger",
        about: "Words and numbers on red buttons and counts.",
    },
    Part {
        name: "danger_text",
        area: Area::Danger,
        label: "Destructive menu items",
        about: "The words of Delete, Leave and the like in right-click menus.",
    },
    Part {
        name: "line",
        area: Area::Window,
        label: "Lines",
        about: "Between the window's parts, in menus, and the day lines in the chat.",
    },
    Part {
        name: "scrollbar",
        area: Area::Window,
        label: "Scroll bars",
        about: "The bar you drag to scroll a list.",
    },
    Part {
        name: "scrollbar_hover",
        area: Area::Window,
        label: "Scroll bars under the pointer",
        about: "A scroll bar with the pointer over it.",
    },
];

/// The colour named `name` in `Theme::NAMES`, if the editor shows it.
pub fn part(name: &str) -> Option<&'static Part> {
    PARTS.iter().find(|part| part.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every colour a theme has but `avatar` (which nothing paints) is
    /// shown, once, and its area is among the editor's.
    #[test]
    fn every_colour_has_its_words() {
        for name in backcord_core::theme::Theme::NAMES {
            let found = PARTS.iter().filter(|part| part.name == *name).count();
            assert_eq!(found, usize::from(*name != "avatar"), "{name}");
        }
        for part in &PARTS {
            assert!(Area::ALL.contains(&part.area), "{}", part.name);
        }
    }
}
