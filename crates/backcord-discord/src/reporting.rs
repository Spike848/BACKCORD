//! Reports to Discord's Trust & Safety, as its client's in-app reports make
//! them: the client asks for a report menu (`GET /reporting/menu/{type}`), a
//! tree of questions the person walks, and posts the way they went and what
//! they answered to the menu's own `postback_url` (`POST /reporting/{type}`).
//! See https://docs.discord.food/topics/reports. The menu is passed on as
//! Discord's JSON for the core to read; what's here is the wire's rules.

/// The kinds of report menu BACKCORD asks for: a message, and a user
/// (their profile). Discord has others (a server, an event, an app...) that
/// nothing here reports.
pub const KINDS: [&str; 2] = ["message", "user"];

/// Where a report is posted, as a path under the API: the menu's
/// `postback_url` (docs: `/api/reporting/user`) with the `/api` and a version
/// taken off, but only when it names the report endpoint of the menu's own
/// type, so a menu can't send a report anywhere else.
pub fn postback_path(postback_url: &str, kind: &str) -> Option<String> {
    if !KINDS.contains(&kind) {
        return None;
    }
    let path = postback_url.strip_prefix("/api")?;
    let path = match path.strip_prefix("/v") {
        Some(versioned) => {
            let digits = versioned.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return None;
            }
            &versioned[digits..]
        }
        None => path,
    };
    (path == format!("/reporting/{kind}")).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_goes_only_to_its_own_types_endpoint() {
        let path = |url, kind| postback_path(url, kind);
        assert_eq!(
            path("/api/reporting/user", "user").as_deref(),
            Some("/reporting/user")
        );
        assert_eq!(
            path("/api/v9/reporting/message", "message").as_deref(),
            Some("/reporting/message")
        );
        assert_eq!(
            path("/api/v10/reporting/message", "message").as_deref(),
            Some("/reporting/message")
        );
        // Another type's endpoint, another host, a path with more in it, a
        // version with no number, a kind BACKCORD doesn't report.
        assert_eq!(path("/api/reporting/user", "message"), None);
        assert_eq!(path("https://example.org/api/reporting/user", "user"), None);
        assert_eq!(path("/api/reporting/user/../../users/@me", "user"), None);
        assert_eq!(path("/api/vx/reporting/user", "user"), None);
        assert_eq!(path("/reporting/user", "user"), None);
        assert_eq!(path("/api/reporting/guild", "guild"), None);
    }
}
