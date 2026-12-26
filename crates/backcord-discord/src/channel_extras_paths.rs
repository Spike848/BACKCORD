//! The paths the "channel_extras" plug-ins may read with `Discord::channel_extras_read`:
//! Summaries' `/channels/{id}/summaries`, and Server Hub's
//! `/guilds/{id}/profile`, `/guilds/{id}/space`, its widgets' data and
//! the games it names.

/// Whether `path` is one of them, with ids that are only digits.
pub fn allowed(path: &str) -> bool {
    let digits =
        |id: &str| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    let ids = |list: &str| list.split(',').all(digits);
    if let Some(rest) = path.strip_prefix("/channels/") {
        return rest.strip_suffix("/summaries").is_some_and(digits);
    }
    if let Some(rest) = path.strip_prefix("/applications/public?application_ids=") {
        return ids(rest);
    }
    let Some(rest) = path.strip_prefix("/guilds/") else {
        return false;
    };
    let Some((guild, what)) = rest.split_once('/') else {
        return false;
    };
    if !digits(guild) {
        return false;
    }
    match what {
        "profile" | "space" => true,
        _ => what
            .strip_prefix("space/widgets/hydrate?widget_ids=")
            .is_some_and(|widgets| widgets.split("&widget_ids=").all(digits)),
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_their_reads_with_digit_ids_go() {
        assert!(allowed("/channels/123/summaries"));
        assert!(allowed("/guilds/9/profile"));
        assert!(allowed("/guilds/9/space"));
        assert!(allowed(
            "/guilds/9/space/widgets/hydrate?widget_ids=1&widget_ids=2"
        ));
        assert!(allowed("/applications/public?application_ids=1,22,333"));
        assert!(!allowed("/channels/123/messages"));
        assert!(!allowed("/channels/../summaries"));
        assert!(!allowed("/guilds/9/members"));
        assert!(!allowed("/guilds/9/space/widgets/hydrate?widget_ids=1&x=2"));
        assert!(!allowed("/users/@me"));
        assert!(!allowed("/applications/public?application_ids="));
    }
}
