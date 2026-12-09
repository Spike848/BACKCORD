//! The keybinds that switch accounts (`keybinds.rs`): Switch to Next
//! Account and Switch to Previous Account go round the Discord accounts
//! whose login BACKCORD keeps, by ID, the one in use among them.

use iced::Task;

use crate::app::{App, Message};

/// The account after `current` among `saved` and itself, by ID, or the
/// one before it: none with no other account.
pub fn neighbour(current: &str, saved: &[&str], forward: bool) -> Option<String> {
    let mut ring: Vec<&str> = saved.iter().copied().filter(|id| *id != current).collect();
    if ring.is_empty() {
        return None;
    }
    ring.push(current);
    ring.sort_unstable();
    ring.dedup();
    let at = ring.iter().position(|id| *id == current)?;
    let next = if forward {
        (at + 1) % ring.len()
    } else {
        (at + ring.len() - 1) % ring.len()
    };
    Some(ring[next].to_owned())
}

/// The keybind went down: switches as the account menu's Switch Accounts
/// does, and does nothing with one account or none.
pub fn switch_account(app: &mut App, forward: bool) -> Task<Message> {
    let state = app.client.state();
    let Some(current) = state.discord_user.as_deref() else {
        return Task::none();
    };
    let saved: Vec<&str> = state
        .saved_accounts
        .iter()
        .map(|saved| saved.id.as_str())
        .collect();
    let Some(to) = neighbour(current, &saved, forward) else {
        return Task::none();
    };
    app.client
        .dispatch(backcord_core::application::Action::SwitchAccount(Some(to)));
    app.sync()
}

#[cfg(test)]
mod tests {
    use super::neighbour;

    #[test]
    fn the_accounts_go_round_by_id_both_ways() {
        assert_eq!(neighbour("2", &[], true), None, "alone");
        assert_eq!(neighbour("2", &["2"], true), None, "only itself");
        assert_eq!(neighbour("2", &["3", "1"], true).as_deref(), Some("3"));
        assert_eq!(neighbour("3", &["2", "1"], true).as_deref(), Some("1"));
        assert_eq!(neighbour("1", &["3", "2"], false).as_deref(), Some("3"));
        assert_eq!(neighbour("2", &["3", "1"], false).as_deref(), Some("1"));
    }
}
