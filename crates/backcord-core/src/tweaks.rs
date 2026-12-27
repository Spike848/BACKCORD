//! Testcord's small plugins (331-412 of the list): local looks and tools,
//! each off until Plugins turns it on. The window keeps them in
//! `layout.json` (`tweaks` and `tweak_texts`) and tells this module, which
//! the parts that can't see the window's settings read.

use std::sync::{
    RwLock,
    atomic::{AtomicBool, Ordering},
};

/// The plugins, as Plugins lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tweak {
    CustomTimestamps,
    HideChatButtons,
    IrcColors,
    LoadingQuotes,
    MacButtons,
    PlainFolderIcon,
    PluginsButton,
    ThemeSwitcher,
    WindowTitle,
    HomeTyping,
    OnlineCount,
    NoNitroUpsell,
    ViewRaw,
    DecodeBase64,
    UnitConverter,
    SearchSelection,
    CustomIdle,
    NoRpc,
    IconExport,
    BotAccounts,
    AllEvents,
}

impl Tweak {
    pub const ALL: [Tweak; 21] = [
        Tweak::CustomTimestamps,
        Tweak::HideChatButtons,
        Tweak::IrcColors,
        Tweak::LoadingQuotes,
        Tweak::MacButtons,
        Tweak::PlainFolderIcon,
        Tweak::PluginsButton,
        Tweak::ThemeSwitcher,
        Tweak::WindowTitle,
        Tweak::HomeTyping,
        Tweak::OnlineCount,
        Tweak::NoNitroUpsell,
        Tweak::ViewRaw,
        Tweak::DecodeBase64,
        Tweak::UnitConverter,
        Tweak::SearchSelection,
        Tweak::CustomIdle,
        Tweak::NoRpc,
        Tweak::IconExport,
        Tweak::BotAccounts,
        Tweak::AllEvents,
    ];

    /// Its key in `layout.json`.
    pub fn key(self) -> &'static str {
        match self {
            Tweak::CustomTimestamps => "custom_timestamps",
            Tweak::HideChatButtons => "hide_chat_buttons",
            Tweak::IrcColors => "irc_colors",
            Tweak::LoadingQuotes => "loading_quotes",
            Tweak::MacButtons => "mac_buttons",
            Tweak::PlainFolderIcon => "plain_folder_icon",
            Tweak::PluginsButton => "plugins_button",
            Tweak::ThemeSwitcher => "theme_switcher",
            Tweak::WindowTitle => "window_title",
            Tweak::HomeTyping => "home_typing",
            Tweak::OnlineCount => "online_count",
            Tweak::NoNitroUpsell => "no_nitro_upsell",
            Tweak::ViewRaw => "view_raw",
            Tweak::DecodeBase64 => "decode_base64",
            Tweak::UnitConverter => "unit_converter",
            Tweak::SearchSelection => "search_selection",
            Tweak::CustomIdle => "custom_idle",
            Tweak::NoRpc => "no_rpc",
            Tweak::IconExport => "icon_export",
            Tweak::BotAccounts => "bot_accounts",
            Tweak::AllEvents => "all_events",
        }
    }

    /// Its card's name, in English for `i18n::tr`.
    pub fn name(self) -> &'static str {
        match self {
            Tweak::CustomTimestamps => "Custom Timestamps",
            Tweak::HideChatButtons => "Hide Chat Buttons",
            Tweak::IrcColors => "IRC Colors",
            Tweak::LoadingQuotes => "Loading Quotes",
            Tweak::MacButtons => "macOS Buttons",
            Tweak::PlainFolderIcon => "Plain Folder Icon",
            Tweak::PluginsButton => "Plugins Shortcut",
            Tweak::ThemeSwitcher => "Quick Theme Switcher",
            Tweak::WindowTitle => "Window Title",
            Tweak::HomeTyping => "Home Typing",
            Tweak::OnlineCount => "Online Friends Count",
            Tweak::NoNitroUpsell => "No Nitro Upsell",
            Tweak::ViewRaw => "View Raw",
            Tweak::DecodeBase64 => "Decode Base64",
            Tweak::UnitConverter => "Unit Converter",
            Tweak::SearchSelection => "Search Selection",
            Tweak::CustomIdle => "Custom Idle",
            Tweak::NoRpc => "No RPC",
            Tweak::IconExport => "Icon Export",
            Tweak::BotAccounts => "Bot Accounts",
            Tweak::AllEvents => "All Events",
        }
    }

    /// Its card's line, in English for `i18n::tr`.
    pub fn about(self) -> &'static str {
        match self {
            Tweak::CustomTimestamps => {
                "Message times in a format of your own (strftime, as %H:%M:%S or %d/%m %H:%M), on every day."
            }
            Tweak::HideChatButtons => {
                "Hides the chat bar's buttons you choose: formatting, GIFs and stickers, emoji, voice message."
            }
            Tweak::IrcColors => {
                "Names without a role colour get a colour of their own, the same for each person everywhere, as IRC clients do."
            }
            Tweak::LoadingQuotes => {
                "The start-up screen shows your own lines in place of Discord's tips."
            }
            Tweak::MacButtons => {
                "The window's minimize, maximize and close become macOS's yellow, green and red dots (with BACKCORD's own title bar)."
            }
            Tweak::PlainFolderIcon => {
                "Closed server folders show a plain folder in their colour, not their servers' tiny icons."
            }
            Tweak::PluginsButton => {
                "Adds Plugins to your account's menu (a click on your avatar at the bottom left): it opens this page."
            }
            Tweak::ThemeSwitcher => {
                "Ctrl+Alt+T moves to the next theme, built in or your own; Ctrl+Alt+Shift+T to the one before."
            }
            Tweak::WindowTitle => {
                "The window's title says what you write here in place of BACKCORD."
            }
            Tweak::HomeTyping => {
                "The Direct Messages button at the top of the server list shows ••• while someone types to you in a DM."
            }
            Tweak::OnlineCount => {
                "Under the Direct Messages button, how many of your friends are online."
            }
            Tweak::NoNitroUpsell => {
                "Hides Nitro's adverts: Get Nitro and Upgrade buttons, and the Super Reaction prompt in the emoji picker."
            }
            Tweak::ViewRaw => {
                "Adds View Raw to a message's menu: its text as written, with the markdown, and its ids, to read and copy."
            }
            Tweak::DecodeBase64 => {
                "Adds Decode Base64 to the menu of a message with base64 in it: what it decodes to, to read and copy."
            }
            Tweak::UnitConverter => {
                "Adds Convert Units to the menu of a message with measures in it: metric to imperial and back (km, mi, kg, lb, °C, °F, cm, in, ft, m, l, gal)."
            }
            Tweak::SearchSelection => {
                "With text selected in a message, its menu offers to search it on the web with the engine chosen, on Wikipedia, or in the dictionary."
            }
            Tweak::CustomIdle => {
                "Choose after how many minutes without using BACKCORD you show as idle (Discord's is 10)."
            }
            Tweak::NoRpc => {
                "Turns off the local Rich Presence server games and apps talk to, from BACKCORD's next start: they can't show what you do or ask for your account. Detected games still show."
            }
            Tweak::IconExport => {
                "Adds Copy Emoji List to a server's menu: its custom emoji as a Markdown list of names and picture links, to paste anywhere."
            }
            Tweak::BotAccounts => {
                "Adds Add a Bot Account to Switch Accounts: a bot's token becomes an account beside yours, marked BOT, to read and write as the bot."
            }
            Tweak::AllEvents => {
                "Adds All Events to the top of the direct messages: the scheduled events of all your servers in one list by day, with a search and a calendar file of those shown. The command palette (Ctrl+Shift+K) opens it too, even with this off."
            }
        }
    }

    fn index(self) -> usize {
        Tweak::ALL
            .iter()
            .position(|tweak| *tweak == self)
            .unwrap_or(0)
    }

    /// Whether it's on.
    pub fn on(self) -> bool {
        FLAGS[self.index()].load(Ordering::Relaxed)
    }

    pub fn set(self, on: bool) {
        FLAGS[self.index()].store(on, Ordering::Relaxed);
        self.applied();
    }

    /// Its text, as its settings have it (empty while unset).
    pub fn text(self) -> String {
        TEXTS
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(tweak, _)| *tweak == self)
            .map(|(_, text)| text.clone())
            .unwrap_or_default()
    }

    pub fn set_text(self, text: &str) {
        {
            let mut texts = TEXTS
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            texts.retain(|(tweak, _)| *tweak != self);
            texts.push((self, text.to_owned()));
        }
        self.applied();
    }

    /// Its text while it's on, if it has one.
    pub fn text_if_on(self) -> Option<String> {
        let text = self.text();
        (self.on() && !text.trim().is_empty()).then_some(text)
    }

    /// What it changes elsewhere follows.
    fn applied(self) {
        match self {
            Tweak::CustomTimestamps => crate::clock::set_custom_format(
                self.text_if_on().filter(|format| format_ok(format)),
            ),
            Tweak::CustomIdle => {
                let minutes = self
                    .text_if_on()
                    .and_then(|text| idle_minutes(&text))
                    .unwrap_or(10);
                crate::backcord_discord::settings::set_idle_after_minutes(minutes);
            }
            Tweak::NoRpc => crate::backcord_discord::own_activity::set_local_rpc_off(self.on()),
            _ => {}
        }
    }
}

static FLAGS: [AtomicBool; 21] = [const { AtomicBool::new(false) }; 21];
static TEXTS: RwLock<Vec<(Tweak, String)>> = RwLock::new(Vec::new());

/// Whether `format` is a strftime format chrono can write. It is written
/// once to find out: some items parse but can't be written (`%#z` is
/// parse-only), and `to_string` panics on those.
pub fn format_ok(format: &str) -> bool {
    use std::fmt::Write as _;
    !format.trim().is_empty()
        && chrono::format::StrftimeItems::new(format)
            .all(|item| !matches!(item, chrono::format::Item::Error))
        && write!(String::new(), "{}", chrono::Local::now().format(format)).is_ok()
}

/// Custom Idle's minutes, as written: 1 to a day.
pub fn idle_minutes(text: &str) -> Option<u64> {
    text.trim()
        .parse::<u64>()
        .ok()
        .filter(|minutes| (1..=1440).contains(minutes))
}

/// Loading Quotes' lines, separated by `|` or new lines.
pub fn quotes(text: &str) -> Vec<&str> {
    text.split(['|', '\n'])
        .map(str::trim)
        .filter(|quote| !quote.is_empty())
        .collect()
}

/// Hide Chat Buttons' choices, kept as words in its text.
pub const CHAT_BUTTONS: [(&str, &str); 4] = [
    ("format", "Formatting"),
    ("gifs", "GIFs and stickers"),
    ("emoji", "Emoji"),
    ("mic", "Voice message"),
];

/// Whether Hide Chat Buttons hides the button `which` (a word of
/// [`CHAT_BUTTONS`]); all of them while none is chosen.
pub fn hides_chat_button(which: &str) -> bool {
    if !Tweak::HideChatButtons.on() {
        return false;
    }
    let text = Tweak::HideChatButtons.text();
    let chosen: Vec<&str> = text
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .collect();
    chosen.is_empty() || chosen.contains(&which)
}

/// Hide Chat Buttons' text with `which` chosen or not.
pub fn chat_buttons_with(text: &str, which: &str, hidden: bool) -> String {
    let mut chosen: Vec<&str> = text
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty() && *word != which)
        .collect();
    if hidden {
        chosen.push(which);
    }
    CHAT_BUTTONS
        .iter()
        .map(|(word, _)| *word)
        .filter(|word| chosen.contains(word))
        .collect::<Vec<_>>()
        .join(",")
}

/// IRC Colors: a person's colour, from their id, bright enough on a dark
/// theme and dark enough on a light one.
pub fn irc_color(user: &str, dark: bool) -> u32 {
    // FNV-1a, so a person keeps their colour from start to start.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in user.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let hue = f64::from(hash % 360);
    let (saturation, lightness) = if dark { (0.65, 0.68) } else { (0.7, 0.38) };
    hsl(hue, saturation, lightness)
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> u32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let part = hue / 60.0;
    let x = chroma * (1.0 - (part % 2.0 - 1.0).abs());
    let (r, g, b) = match part as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let byte = |value: f64| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// Decode Base64: each run of base64 in `body` (16 characters or more)
/// that decodes to readable text, and that text.
pub fn base64_parts(body: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for word in body
        .split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '`' | '<' | '>' | '(' | ')'))
    {
        let word = word.trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?'));
        if word.len() < 16
            || found
                .iter()
                .any(|(seen, _): &(String, String)| seen == word)
        {
            continue;
        }
        if let Some(text) = decode_base64(word)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .filter(|text| readable(text))
        {
            found.push((word.to_owned(), text));
        }
    }
    found
}

fn readable(text: &str) -> bool {
    !text.trim().is_empty()
        && text
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}

/// Standard or URL-safe base64, padded or not.
pub fn decode_base64(word: &str) -> Option<Vec<u8>> {
    let word = word.trim_end_matches('=');
    if word.len() % 4 == 1 {
        return None;
    }
    let mut bits: u32 = 0;
    let mut count = 0;
    let mut out = Vec::with_capacity(word.len() * 3 / 4);
    for byte in word.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

/// Unit Converter: each measure found in `body` and what it is in the
/// other system, as `5 km` and `3.11 mi`.
pub fn conversions(body: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let starts = chars[at].is_ascii_digit()
            && (at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '.'));
        if !starts {
            at += 1;
            continue;
        }
        // A dash after a number or a word is a range's, as in 5-10 km.
        let minus = at > 0 && chars[at - 1] == '-' && (at == 1 || !chars[at - 2].is_alphanumeric());
        let begin = if minus { at - 1 } else { at };
        let mut end = at;
        while end < chars.len()
            && (chars[end].is_ascii_digit() || chars[end] == '.' || chars[end] == ',')
        {
            end += 1;
        }
        let written: String = chars[begin..end].iter().collect();
        let written = written.trim_end_matches(['.', ',']);
        // A comma before anything but three digits is a decimal one: 3,5 km.
        let number = match written.split_once(',') {
            Some((_, after))
                if after.len() != 3 && !after.contains(',') && !written.contains('.') =>
            {
                written.replace(',', ".")
            }
            _ => written.replace(',', ""),
        };
        let mut unit_at = end;
        while unit_at < chars.len() && chars[unit_at] == ' ' {
            unit_at += 1;
        }
        let mut unit_end = unit_at;
        while unit_end < chars.len() && (chars[unit_end].is_alphabetic() || chars[unit_end] == '°')
        {
            unit_end += 1;
        }
        let unit: String = chars[unit_at..unit_end].iter().collect();
        if let (Ok(value), Some(converted)) = (number.parse::<f64>(), convert(&unit)) {
            let (to, name) = converted;
            let shown: String = chars[begin..unit_end].iter().collect();
            found.push((shown, format!("{} {name}", round(to(value)))));
        }
        at = unit_end.max(end);
    }
    found
}

type Conversion = (fn(f64) -> f64, &'static str);

fn convert(unit: &str) -> Option<Conversion> {
    Some(match unit.to_lowercase().as_str() {
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => (|v| v * 0.621_371, "mi"),
        "mi" | "mile" | "miles" => (|v| v * 1.609_344, "km"),
        "m" | "meter" | "meters" | "metre" | "metres" => (|v| v * 3.280_84, "ft"),
        "ft" | "foot" | "feet" => (|v| v * 0.3048, "m"),
        "cm" => (|v| v / 2.54, "in"),
        "in" | "inch" | "inches" => (|v| v * 2.54, "cm"),
        "kg" | "kilo" | "kilos" | "kilogram" | "kilograms" => (|v| v * 2.204_623, "lb"),
        "lb" | "lbs" | "pound" | "pounds" => (|v| v * 0.453_592, "kg"),
        "g" | "gram" | "grams" => (|v| v / 28.349_523, "oz"),
        "oz" | "ounce" | "ounces" => (|v| v * 28.349_523, "g"),
        "°c" | "c" | "celsius" => (|v| v * 9.0 / 5.0 + 32.0, "°F"),
        "°f" | "f" | "fahrenheit" => (|v| (v - 32.0) * 5.0 / 9.0, "°C"),
        "l" | "liter" | "liters" | "litre" | "litres" => (|v| v * 0.264_172, "gal"),
        "gal" | "gallon" | "gallons" => (|v| v * 3.785_41, "l"),
        "kmh" | "kph" => (|v| v * 0.621_371, "mph"),
        "mph" => (|v| v * 1.609_344, "km/h"),
        _ => return None,
    })
}

fn round(value: f64) -> String {
    let shown = format!("{value:.2}");
    shown.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Search Selection's engines: a name and the address the words go after.
pub const SEARCH_ENGINES: [(&str, &str); 5] = [
    ("Google", "https://www.google.com/search?q="),
    ("DuckDuckGo", "https://duckduckgo.com/?q="),
    ("Bing", "https://www.bing.com/search?q="),
    ("Brave", "https://search.brave.com/search?q="),
    ("Startpage", "https://www.startpage.com/do/search?q="),
];

/// The page that searches `words`: on the engine chosen (0), Wikipedia (1)
/// or Wiktionary (2).
pub fn search_page(place: u8, words: &str) -> String {
    let engine = Tweak::SearchSelection
        .text()
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|at| SEARCH_ENGINES.get(at))
        .unwrap_or(&SEARCH_ENGINES[0])
        .1;
    let base = match place {
        1 => "https://en.wikipedia.org/w/index.php?search=",
        2 => "https://en.wiktionary.org/w/index.php?search=",
        _ => engine,
    };
    format!("{base}{}", encode(words.trim()))
}

fn encode(words: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in words.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => {
                write!(out, "%{byte:02X}").ok();
            }
        }
    }
    out
}

/// Icon Export: emoji, each its `:name:` and picture's address, as a
/// Markdown list headed by the server's name.
pub fn emoji_markdown(server: &str, emoji: &[(String, String)]) -> String {
    use std::fmt::Write as _;
    let mut out = format!("# {server}\n\n");
    for (name, picture) in emoji {
        writeln!(out, "- {name} {picture}").ok();
    }
    out
}

/// Quick Theme Switcher: the theme after `current` in `ids`, or
/// before it `back`.
pub fn next_in<'a>(ids: &[&'a str], current: &str, back: bool) -> Option<&'a str> {
    if ids.is_empty() {
        return None;
    }
    let at = ids.iter().position(|id| *id == current);
    let next = match (at, back) {
        (None, _) => 0,
        (Some(at), false) => (at + 1) % ids.len(),
        (Some(at), true) => (at + ids.len() - 1) % ids.len(),
    };
    ids.get(next).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tweaks_have_distinct_keys() {
        let mut keys: Vec<_> = Tweak::ALL.iter().map(|tweak| tweak.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Tweak::ALL.len());
        assert_eq!(FLAGS.len(), Tweak::ALL.len());
    }

    #[test]
    fn base64_in_a_message_is_decoded() {
        let found = base64_parts("look: aGVsbG8gd29ybGQsIGZyaWVuZA== ok, plainwordsnotbase64!!");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "hello world, friend");
        assert!(base64_parts("just a normal sentence here").is_empty());
        assert_eq!(decode_base64("aGk").unwrap(), b"hi");
    }

    #[test]
    fn units_convert_both_ways() {
        let found = conversions("ran 5 km, then 10mi; it was 30°C and I weigh 70 kg");
        let shown: Vec<_> = found
            .iter()
            .map(|(from, to)| format!("{from}={to}"))
            .collect();
        assert_eq!(
            shown,
            [
                "5 km=3.11 mi",
                "10mi=16.09 km",
                "30°C=86 °F",
                "70 kg=154.32 lb"
            ]
        );
        assert!(conversions("version 2 is out").is_empty());
        let one = |body: &str| conversions(body).remove(0).1;
        assert_eq!(one("5-10 km away"), "6.21 mi", "a range, not a minus");
        assert_eq!(one("it's -10°C"), "14 °F");
        assert_eq!(one("3,5 km"), "2.17 mi", "a decimal comma");
        assert_eq!(one("1,500 km"), "932.06 mi");
    }

    #[test]
    fn irc_colours_stay_and_differ() {
        assert_eq!(irc_color("123", true), irc_color("123", true));
        assert_ne!(irc_color("123", true), irc_color("456", true));
        assert_ne!(irc_color("123", true), irc_color("123", false));
    }

    #[test]
    fn settings_texts_are_read() {
        assert!(format_ok("%H:%M:%S"));
        assert!(!format_ok("%Q bad"));
        // Parses, but chrono can't write it.
        assert!(!format_ok("%#z"));
        assert_eq!(idle_minutes(" 25 "), Some(25));
        assert_eq!(idle_minutes("0"), None);
        assert_eq!(quotes("one | two\nthree|"), ["one", "two", "three"]);
        assert_eq!(chat_buttons_with("emoji", "gifs", true), "gifs,emoji");
        assert_eq!(chat_buttons_with("gifs,emoji", "gifs", false), "emoji");
        assert_eq!(next_in(&["a", "b", "c"], "c", false), Some("a"));
        assert_eq!(next_in(&["a", "b", "c"], "a", true), Some("c"));
        assert!(search_page(1, "rust lang").ends_with("search=rust+lang"));
        assert!(search_page(0, "a&b").ends_with("q=a%26b"));
        assert_eq!(
            emoji_markdown("Home", &[(":pog:".into(), "https://e/1.png".into())]),
            "# Home\n\n- :pog: https://e/1.png\n"
        );
    }
}
