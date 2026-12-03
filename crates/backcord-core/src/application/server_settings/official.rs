//! Official Messages, on a verified server: the colour its official
//! messages (those marked `IS_GUILD_OFFICIAL`) show in, which members'
//! clients draw them with, as Discord's client sets it on that page with
//! `PATCH /guilds/{id}` and `official_message_color`. Without a colour of
//! its own the server has Discord's default. See "Official Messages" in
//! docs/discord/server-settings.md.

use crate::chat::ServerSettingsChange;

/// The colour Discord's client draws official messages in when the server
/// has chosen none.
pub const OFFICIAL_DEFAULT_COLOR: u32 = 0x34_98_db;

/// Official Messages, with its draft.
#[derive(Clone, Debug)]
pub struct OfficialPage {
    /// What Discord has: the server's colour, none for the default.
    pub original: Option<u32>,
    /// The draft's: none for the default.
    pub color: Option<u32>,
    /// What the custom colour's field holds, `rrggbb`.
    pub hex: String,
}

impl OfficialPage {
    pub(super) fn new(original: Option<u32>) -> Self {
        Self {
            hex: original.map(hex).unwrap_or_default(),
            color: original,
            original,
        }
    }

    /// The colour the preview and the messages show.
    pub fn shown(&self) -> u32 {
        self.color.unwrap_or(OFFICIAL_DEFAULT_COLOR)
    }

    /// Chooses Default, or a custom colour.
    pub(super) fn choose(&mut self, color: Option<u32>) {
        self.color = color.map(|color| color & 0xff_ff_ff);
        self.hex = self.color.map(hex).unwrap_or_default();
    }

    /// Takes what's typed in the custom colour's field: `#rrggbb` or
    /// `rrggbb`, six digits. The colour is the last whole one typed.
    pub(super) fn write(&mut self, text: &str) {
        let typed: String = text
            .trim_start_matches('#')
            .chars()
            .take(6)
            .collect::<String>()
            .to_lowercase();
        if typed.len() == 6
            && let Ok(color) = u32::from_str_radix(&typed, 16)
        {
            self.color = Some(color);
        }
        self.hex = typed;
    }

    /// Why the draft can't be saved: a custom colour that isn't six hex
    /// digits.
    pub fn problem(&self) -> Option<String> {
        let typed = self.color.is_some()
            && (self.hex.len() != 6 || !self.hex.chars().all(|c| c.is_ascii_hexdigit()));
        typed.then(|| "Enter a colour as six hex digits, like 3498db.".to_owned())
    }

    /// What saving would change; none when nothing does.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        (self.color != self.original).then_some(ServerSettingsChange::OfficialColor(self.color))
    }

    /// Takes the colour the server has now, if the draft hadn't changed it.
    pub(super) fn follow(&mut self, color: Option<u32>) {
        if self.change().is_none() {
            *self = Self::new(color);
        } else {
            self.original = color;
        }
    }
}

/// A colour as `rrggbb`.
fn hex(color: u32) -> String {
    format!("{:06x}", color & 0xff_ff_ff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_chosen_typed_and_saved_or_put_back_to_the_default() {
        let mut page = OfficialPage::new(None);
        assert_eq!(page.shown(), OFFICIAL_DEFAULT_COLOR);
        assert!(page.change().is_none());
        page.choose(Some(0xe0_30_30));
        assert_eq!(page.hex, "e03030");
        assert!(matches!(
            page.change(),
            Some(ServerSettingsChange::OfficialColor(Some(0xe0_30_30)))
        ));
        page.write("#12ab");
        assert_eq!(page.color, Some(0xe0_30_30), "half a colour keeps the last");
        assert!(page.problem().is_some());
        page.write("#12AB34");
        assert_eq!((page.color, page.problem()), (Some(0x12_ab_34), None));
        let mut set = OfficialPage::new(Some(0x12_ab_34));
        assert!(set.change().is_none());
        set.choose(None);
        assert!(matches!(
            set.change(),
            Some(ServerSettingsChange::OfficialColor(None))
        ));
        set.follow(Some(0xff_00_00));
        assert_eq!(set.original, Some(0xff_00_00));
        assert!(set.change().is_some(), "the draft is kept");
    }
}
