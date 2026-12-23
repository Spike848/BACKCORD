//! Where each Discord account was left as another took its place, so
//! switching back shows its last channel at once: the place on screen, each
//! server's last channel, and the messages that showed. Only while BACKCORD
//! runs, and nothing of the account's session: that one closes before the
//! next opens.

use super::*;

/// The accounts' places, by user id.
#[derive(Default)]
pub(super) struct AccountPlaces {
    left: HashMap<String, Left>,
    /// The next account to list its conversations goes back to its place.
    returning: bool,
    /// When the switch was asked for, until its channel shows messages.
    asked: Option<std::time::Instant>,
}

/// An account's place.
struct Left {
    navigation: Navigation,
    place: Option<HistoryPlace>,
    rooms: HashMap<Navigation, String>,
    /// The conversation on screen as it was, its previews let go of.
    view: Option<Shown>,
}

impl AccountPlaces {
    /// BACKCORD starts over: whichever account comes next returns.
    pub(super) fn restarted(mut self) -> Self {
        self.returning = !self.left.is_empty();
        if !self.returning {
            self.asked = None;
        }
        self
    }

    pub(super) fn forget(&mut self, user: &str) {
        self.left.remove(user);
    }
}

impl AppState {
    /// Whether as many accounts are kept as BACKCORD keeps: one more would
    /// drop the least recently used.
    #[cfg(feature = "discord")]
    pub fn accounts_full(&self) -> bool {
        self.saved_accounts.len() + self.signed_out_accounts.len()
            >= backcord_discord::token::MOST_SAVED
    }
}

impl Application {
    /// Keeps where the connected account is, as another is switched to.
    pub(super) fn leave_place(&mut self, switching: bool) {
        self.account_places.asked = switching.then(std::time::Instant::now);
        let Some(user) = self.state.discord_user.clone() else {
            return;
        };
        self.remember_view();
        let selected = self.state.selected.as_ref();
        let view = self
            .shown
            .iter()
            .position(|shown| Some(&shown.room) == selected)
            .map(|index| self.shown.remove(index));
        let left = Left {
            navigation: self.state.navigation.clone(),
            place: self.state.place(),
            rooms: self.last_selected.clone(),
            view,
        };
        self.account_places.left.insert(user, left);
    }

    /// Goes back to where the account that just listed its conversations
    /// was left; none when there's nowhere to go back to, or something was
    /// opened meanwhile.
    pub(super) fn return_to_place(&mut self) -> Option<Vec<Effect>> {
        if !self.account_places.returning
            || !self
                .state
                .rooms
                .iter()
                .any(|room| room.network == Network::Discord)
        {
            return None;
        }
        self.account_places.returning = false;
        let user = self.state.discord_user.as_ref()?;
        let left = self.account_places.left.remove(user)?;
        self.last_selected.extend(left.rooms);
        if self.state.selected.is_some()
            || self.state.dm_screen.is_some()
            || self.state.navigation != Navigation::DirectMessages
            || self.pending_open.is_some()
        {
            return None;
        }
        if let Some(HistoryPlace::Dm(screen)) = left.place {
            self.account_places.asked = None;
            return Some(self.open_dm_screen(screen));
        }
        let listed = match &left.navigation {
            Navigation::Server(id) => self.state.servers.iter().any(|server| &server.id == id),
            Navigation::DirectMessages | Navigation::Favorites => true,
        };
        if !listed {
            return None;
        }
        self.shown.extend(left.view);
        self.state.navigation = left.navigation;
        // The last conversation there, as going back to a server shows it.
        let effects = self.restore_selection();
        if let Some(asked) = self.account_places.asked {
            tracing::info!(
                ms = asked.elapsed().as_millis() as u64,
                messages = self.state.messages.len(),
                "the account switched to shows where it was left"
            );
            if !self.state.messages.is_empty() {
                self.account_places.asked = None;
            }
        }
        Some(effects)
    }

    /// Logs how long switching accounts took to show messages.
    pub(super) fn time_switching(&mut self, messages: usize) {
        if let Some(asked) = self.account_places.asked.take() {
            tracing::info!(
                ms = asked.elapsed().as_millis() as u64,
                messages,
                "the account switched to shows a channel's messages"
            );
        }
    }
}
