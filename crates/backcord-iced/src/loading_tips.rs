//! The tips Discord Phoenix shows while it loads (`LOADING_TIP_*`), on
//! BACKCORD's start-up screen: one, chosen at random as the window opens.
//! Tips about what BACKCORD lacks (/gif, hiding a server's emoji, reacting
//! with +, the compass, Streamer Mode by that name) are left out; two name
//! BACKCORD where Discord's name itself.

/// Discord's English tips, which `i18n::tr` turns to Italian.
const TIPS: [&str; 21] = [
    "Characters like @, #, !, and * will narrow Quick Switcher results.",
    "Hover over a GIF and click the star to save it to your favorites.",
    "The top-most role for a user defines that user's color.",
    "A red mic icon means that person has been muted by a server admin.",
    "You can temporarily mute a server or channel by right-clicking it.",
    "Click your avatar in the lower-left corner to set a custom status.",
    "Group DMs can have up to ten members.",
    "Drag and drop servers on top of each other to create server folders.",
    "Share what you're playing by using the Registered Games settings.",
    "Highlight text in your chat bar to bold, use italics, and more.",
    "Hide muted channels in a server by right clicking the server name.",
    "Customize BACKCORD's appearance in the user settings menu.",
    "Link your favorite social media accounts in the connections settings.",
    "You can create channel categories to group and organize your channels.",
    "You can join up to 100 servers, and up to 200 with Nitro!",
    "You can drag and drop files onto BACKCORD to upload them.",
    "Change each participant's volume by right-clicking them in a call.",
    "Right click to pin messages in a channel or DM to save them for later.",
    "You can type / to view bot commands and other built-in commands",
    "You can type /tableflip and /unflip to spice up your messages.",
    "You can type /nick to quickly change your nickname in a server.",
];

/// A tip, by a number that changes from start to start; the same number
/// gives the same tip.
pub fn tip(seed: u64) -> &'static str {
    backcord_iced_kit::i18n::tr(TIPS[(seed % TIPS.len() as u64) as usize])
}

/// The line the start-up screen shows: one of Loading Quotes' own while
/// it's on and has some, else Discord's tip.
pub fn shown_tip(seed: u64) -> String {
    if let Some(text) = backcord_core::tweaks::Tweak::LoadingQuotes.text_if_on() {
        let quotes = backcord_core::tweaks::quotes(&text);
        if !quotes.is_empty() {
            return quotes[(seed % quotes.len() as u64) as usize].to_owned();
        }
    }
    tip(seed).to_owned()
}

/// The seed for this start: the clock's milliseconds.
pub fn seed() -> u64 {
    backcord_core::clock::now_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tip_has_an_italian_line_and_each_is_chosen_by_some_seed() {
        let italian: std::collections::HashMap<&str, &str> =
            include_str!("../../backcord-iced-kit/src/i18n.tsv")
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .collect();
        for english in TIPS {
            assert!(italian.contains_key(english), "{english}");
        }
        let chosen: std::collections::HashSet<&str> = (0..TIPS.len() as u64).map(tip).collect();
        assert_eq!(chosen.len(), TIPS.len());
    }
}
