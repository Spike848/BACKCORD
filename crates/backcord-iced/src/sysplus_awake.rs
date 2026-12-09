//! Keep Awake in Calls: while this account is in a voice call, where it
//! also watches and sends streams, the desktop is asked to keep the system
//! from sleeping while idle and, unless that's turned off, the display on
//! (`Desktop::keep_awake`; the root crate's `sysplus_awake.rs`). Asked
//! only as what's wanted changes, and let go as the call ends.

use crate::app::App;

/// What to ask of the desktop: nothing while the plugin is off or no call
/// is on, else whether the display stays on too.
pub fn wanted(prefs: &crate::layout::Prefs, in_call: bool) -> Option<bool> {
    (prefs.sysplus_keep_awake.unwrap_or(false) && in_call)
        .then(|| prefs.sysplus_awake_display.unwrap_or(true))
}

/// After each change: tells the desktop when what's wanted changed.
pub fn sync(app: &mut App) {
    let wanted = wanted(&app.layout.prefs, app.client.state().voice.active());
    if app.sysplus.awake != wanted {
        app.sysplus.awake = wanted;
        crate::desktop::desktop().keep_awake(wanted);
    }
}
