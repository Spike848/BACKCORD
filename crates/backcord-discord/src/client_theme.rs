//! The account's Nitro client theme, as its settings keep it:
//! `appearance.client_theme_settings.background_gradient_preset_id`, a
//! `UInt32Value`. Nitro Client Themes in the window follows it when it's
//! asked to use the account's (`backcord-iced/src/look_extras.rs`). Learnt from
//! READY's settings and each settings update; one number for the process,
//! as only one account's window reads it.

use std::sync::atomic::{AtomicI64, Ordering};

use crate::settings::{Field, fields, message};

/// `PreloadedUserSettings.appearance`, its `client_theme_settings`, and
/// that one's `background_gradient_preset_id`.
const APPEARANCE: u64 = 13;
const CLIENT_THEME: u64 = 3;
const GRADIENT_PRESET: u64 = 2;

/// The preset's id, -1 for none.
static PRESET: AtomicI64 = AtomicI64::new(-1);

/// What `encoded` settings say of the client theme: `None` where they
/// don't say, `Some(None)` where the account has none.
pub fn read(encoded: &[u8]) -> Option<Option<u32>> {
    let appearance = message(encoded, APPEARANCE)?;
    // `appearance` comes whole: one without the field has no theme.
    // A UInt32Value leaves out a 0, the first preset.
    let preset = message(appearance, CLIENT_THEME)
        .and_then(|theme| message(theme, GRADIENT_PRESET))
        .map(|wrapper| {
            fields(wrapper)
                .find_map(|(number, value)| match value {
                    Field::Varint(id) if number == 1 => u32::try_from(id).ok(),
                    _ => None,
                })
                .unwrap_or(0)
        });
    Some(preset)
}

/// Learns it from base64 settings.
pub fn learn(encoded: &str) {
    use base64::Engine as _;
    let Ok(data) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return;
    };
    if let Some(preset) = read(&data) {
        PRESET.store(preset.map_or(-1, i64::from), Ordering::Relaxed);
    }
}

/// A new session's READY starts from none: its settings may not say, and
/// another account's theme mustn't stay.
pub fn forget() {
    PRESET.store(-1, Ordering::Relaxed);
}

/// The account's gradient preset, if it has one.
pub fn preset() -> Option<u32> {
    u32::try_from(PRESET.load(Ordering::Relaxed)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{put_bytes, put_varint};

    fn settings(preset: Option<u32>) -> Vec<u8> {
        let mut wrapper = Vec::new();
        if let Some(id) = preset.filter(|id| *id != 0) {
            put_varint(&mut wrapper, 1 << 3);
            put_varint(&mut wrapper, u64::from(id));
        }
        let mut theme = Vec::new();
        if preset.is_some() {
            put_bytes(&mut theme, GRADIENT_PRESET, &wrapper);
        }
        let mut appearance = Vec::new();
        put_bytes(&mut appearance, CLIENT_THEME, &theme);
        let mut all = Vec::new();
        put_bytes(&mut all, APPEARANCE, &appearance);
        all
    }

    #[test]
    fn reads_the_accounts_gradient_preset() {
        assert_eq!(read(&settings(Some(9))), Some(Some(9)));
        assert_eq!(read(&settings(Some(0))), Some(Some(0)), "the first");
        assert_eq!(read(&settings(None)), Some(None), "none");
        assert_eq!(read(&[]), None, "not said");
    }
}
