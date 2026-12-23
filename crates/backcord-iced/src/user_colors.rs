//! Custom User Colors, in Plugins: a colour of your own for anyone's name,
//! in chat and in the member list, here only. Settings keep them as lines
//! of a user id and a hex colour, such as `123456789 #ff8800`.

/// The colour Custom User Colors gives `user` (a Discord user id, or a
/// sender), when it's on and lists them.
pub fn of(prefs: &crate::layout::Prefs, user: &str) -> Option<u32> {
    if !prefs.custom_user_colors.unwrap_or(false) {
        return None;
    }
    let user = backcord_core::discord::sender_user(user).unwrap_or(user);
    let text = prefs.user_colors.as_deref()?;
    // Read again only when the setting changes: every name drawn asks.
    thread_local! {
        static READ: std::cell::RefCell<(String, std::collections::HashMap<String, u32>)> =
            std::cell::RefCell::default();
    }
    READ.with_borrow_mut(|(read, colors)| {
        if read != text {
            *colors = parse(text)
                .into_iter()
                .rev()
                .map(|(id, color)| (id.to_owned(), color))
                .collect();
            text.clone_into(read);
        }
        colors.get(user).copied()
    })
}

/// The lines as written: each an id and a colour; others are left out.
pub fn parse(text: &str) -> Vec<(&str, u32)> {
    text.split(['\n', ','])
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?.trim_matches(|c: char| !c.is_ascii_digit());
            let color = parts.next()?.trim_start_matches('#');
            if id.is_empty() || color.len() != 6 {
                return None;
            }
            Some((id, u32::from_str_radix(color, 16).ok()?))
        })
        .collect()
}

/// Timezones, in Plugins: the UTC offset you gave `user`, in minutes,
/// when it's on and lists them. Settings keep lines of an id and an offset,
/// such as `123456789 +1` or `987654321 -5:30`.
pub fn offset_of(prefs: &crate::layout::Prefs, user: &str) -> Option<i32> {
    if !prefs.timezones.unwrap_or(false) {
        return None;
    }
    let user = backcord_core::discord::sender_user(user).unwrap_or(user);
    let text = prefs.user_timezones.as_deref()?;
    // Read again only when the setting changes: every message's header asks.
    thread_local! {
        static READ: std::cell::RefCell<(String, std::collections::HashMap<String, i32>)> =
            std::cell::RefCell::default();
    }
    READ.with_borrow_mut(|(read, zones)| {
        if read != text {
            // The first line of an id counts.
            *zones = offsets(text)
                .into_iter()
                .rev()
                .map(|(id, minutes)| (id.to_owned(), minutes))
                .collect();
            text.clone_into(read);
        }
        zones.get(user).copied()
    })
}

/// Timezones' lines as written: each an id and an offset from UTC.
pub fn offsets(text: &str) -> Vec<(&str, i32)> {
    text.split(['\n', ','])
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?.trim_matches(|c: char| !c.is_ascii_digit());
            let written = parts.next()?;
            let written = written
                .strip_prefix("UTC")
                .or_else(|| written.strip_prefix("GMT"))
                .unwrap_or(written);
            let (sign, rest) = match written.as_bytes().first()? {
                b'-' => (-1, &written[1..]),
                b'+' => (1, &written[1..]),
                _ => (1, written),
            };
            let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
            let hours = i32::from(hours.parse::<u8>().ok()?);
            let minutes = i32::from(minutes.parse::<u8>().ok()?);
            if id.is_empty() || hours > 14 || minutes >= 60 {
                return None;
            }
            Some((id, sign * (hours * 60 + minutes)))
        })
        .collect()
}

/// Their local time at `at` (Unix milliseconds), `HH:MM` or with AM/PM.
pub fn local_time(at: u64, offset: i32, twelve_hour: bool) -> String {
    let at = i64::try_from(at).unwrap_or(0) + i64::from(offset) * 60_000;
    let Some(when) = chrono::DateTime::from_timestamp_millis(at) else {
        return String::new();
    };
    if twelve_hour {
        when.format("%-I:%M %p").to_string()
    } else {
        when.format("%H:%M").to_string()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn timezones_read_offsets() {
        assert_eq!(
            super::offsets("1 +1, 2 -5:30\n3 UTC+9, 4 nope"),
            vec![("1", 60), ("2", -330), ("3", 540)]
        );
        assert_eq!(super::local_time(0, 90, false), "01:30");
    }

    #[test]
    fn a_changed_timezone_is_read_again() {
        let mut prefs = crate::layout::Prefs {
            timezones: Some(true),
            user_timezones: Some("1 +1, 2 -5:30, 1 +9".into()),
            ..Default::default()
        };
        assert_eq!(super::offset_of(&prefs, "1"), Some(60), "the first line");
        assert_eq!(super::offset_of(&prefs, "2"), Some(-330));
        prefs.user_timezones = Some("1 +2".into());
        assert_eq!(super::offset_of(&prefs, "1"), Some(120));
        assert_eq!(super::offset_of(&prefs, "2"), None, "taken out");
        prefs.timezones = Some(false);
        assert_eq!(super::offset_of(&prefs, "1"), None, "off");
    }

    #[test]
    fn lines_give_ids_their_colours() {
        assert_eq!(
            super::parse("123 #ff8800\n<@456> 00ff00, bad line, 789 #zzzzzz"),
            vec![("123", 0xff8800), ("456", 0x00ff00)]
        );
    }
}
