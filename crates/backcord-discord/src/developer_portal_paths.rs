//! The requests Developer Portal (Settings → Plugins, `developer_tools`) may make with
//! `Discord::developer_tools_dev`: the developer portal's own routes for the account's
//! applications, their bots and its teams, as Discord's client sends them.
//! Any other method or path is refused, so the window can't ask Discord for
//! anything else this way.

/// Whether `method` on `path` is one of them, with ids that are only digits.
pub fn allowed(method: &str, path: &str) -> bool {
    let digits =
        |id: &str| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    match path {
        "/applications?with_team_applications=true" => return method == "GET",
        "/applications" => return method == "POST",
        "/teams" => return matches!(method, "GET" | "POST"),
        _ => {}
    }
    if let Some(rest) = path.strip_prefix("/applications/") {
        let (id, what) = rest.split_once('/').unwrap_or((rest, ""));
        if !digits(id) {
            return false;
        }
        return matches!(
            (method, what),
            ("GET" | "PATCH", "")
                | ("POST", "delete" | "transfer" | "bot" | "bot/reset")
                | ("PATCH", "bot")
        );
    }
    if let Some(rest) = path.strip_prefix("/teams/") {
        let (id, what) = rest.split_once('/').unwrap_or((rest, ""));
        if !digits(id) {
            return false;
        }
        if let Some(member) = what.strip_prefix("members/") {
            return digits(member) && matches!(method, "PATCH" | "DELETE");
        }
        return matches!(
            (method, what),
            ("GET" | "PATCH", "")
                | ("POST", "delete")
                | ("GET" | "POST", "members")
                | ("GET", "applications")
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_the_portals_routes_with_digit_ids_go() {
        assert!(allowed("GET", "/applications?with_team_applications=true"));
        assert!(allowed("POST", "/applications"));
        assert!(allowed("GET", "/applications/123"));
        assert!(allowed("PATCH", "/applications/123"));
        assert!(allowed("POST", "/applications/123/delete"));
        assert!(allowed("POST", "/applications/123/transfer"));
        assert!(allowed("POST", "/applications/123/bot"));
        assert!(allowed("PATCH", "/applications/123/bot"));
        assert!(allowed("POST", "/applications/123/bot/reset"));
        assert!(allowed("GET", "/teams"));
        assert!(allowed("POST", "/teams"));
        assert!(allowed("POST", "/teams/9/delete"));
        assert!(allowed("GET", "/teams/9/members"));
        assert!(allowed("POST", "/teams/9/members"));
        assert!(allowed("PATCH", "/teams/9/members/77"));
        assert!(allowed("DELETE", "/teams/9/members/77"));
        assert!(allowed("GET", "/teams/9/applications"));

        assert!(!allowed("DELETE", "/applications/123"));
        assert!(!allowed("GET", "/applications"));
        assert!(!allowed("POST", "/applications/123/reset"), "no secrets");
        assert!(!allowed("GET", "/applications/../users/@me"));
        assert!(!allowed("GET", "/applications/12a"));
        assert!(!allowed("POST", "/applications/123/bot/reset/x"));
        assert!(!allowed("GET", "/teams/9/payouts"));
        assert!(!allowed("DELETE", "/teams/9/members/@me"));
        assert!(!allowed("GET", "/users/@me"));
        assert!(!allowed("POST", "/channels/1/messages"));
    }
}
