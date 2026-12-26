//! The links in the emails Discord sends around signing in and account
//! recovery, and what each carries: the token that goes to its endpoint in
//! `api/sign_in.rs`. Discord's own client opens them: `/authorize-ip` (a login
//! from a new location), `/one-time-login` (a login without a password),
//! `/reset` (a forgotten password), `/revert` (an email that was changed)
//! and `/report-review` (asking for a second look at a report). The token is
//! in the fragment (`#token=...`) or the query (`?token=...`). See
//! https://docs.discord.food/authentication.

/// What an email's link is for, by its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `POST /auth/authorize-ip`.
    Authorize,
    /// `POST /auth/one-time-login`.
    OneTimeLogin,
    /// `POST /auth/reset`, with a new password.
    Reset,
    /// `POST /auth/revert`, with a new password.
    Revert,
    /// `POST /reporting/review`.
    ReportReview,
}

/// A pasted link or token: the token, and what the link is for when its path
/// says.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    pub kind: Option<Kind>,
    pub token: String,
}

impl std::fmt::Debug for Found {
    /// The token is a secret: it never shows in logs.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Found({:?}, ..)", self.kind)
    }
}

/// A link from one of Discord's emails, as BACKCORD can be handed it to
/// open (on Discord's web hosts, or as a `discord://` or `backcord://` app
/// link): the link as the URL standard writes it, when its path says what
/// it's for and it carries a token. Other text, and other sites' links
/// that only look like one, are none.
pub fn handed(link: &str) -> Option<String> {
    if link.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(link.trim()).ok()?;
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    let first = match url.scheme() {
        "http" | "https" if crate::link::web_host(&url) => url.path_segments()?.next(),
        "discord" | "backcord" => match url.host_str() {
            Some("-") | None => url.path_segments()?.next(),
            host => host,
        },
        _ => None,
    }?;
    let first = first.to_ascii_lowercase();
    let known = ["authorize-ip", "login", "reset", "revert", "report-review"];
    if !known.contains(&first.as_str()) {
        return None;
    }
    let found = parse(url.as_str())?;
    found.kind.map(|_| url.into())
}

/// The token in `text`, a whole link from an email or only the token, and
/// what the link is for. Nothing for text with no token.
pub fn parse(text: &str) -> Option<Found> {
    let text = text.trim().trim_matches(['<', '>', '"', '\'']);
    if text.is_empty() {
        return None;
    }
    let Some((path, rest)) = text.split_once(['#', '?']) else {
        // No query or fragment: a bare token, or a link without one.
        return (!text.contains(['/', '=', ' '])).then(|| Found {
            kind: None,
            token: text.to_owned(),
        });
    };
    let token = rest
        .split(['&', '#', '?'])
        .find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            matches!(name, "token" | "ticket").then_some(value)
        })
        .filter(|token| !token.is_empty())?;
    let path = path.to_ascii_lowercase();
    let kind = [
        ("authorize-ip", Kind::Authorize),
        ("one-time", Kind::OneTimeLogin),
        ("reset", Kind::Reset),
        ("revert", Kind::Revert),
        ("report-review", Kind::ReportReview),
    ]
    .into_iter()
    .find_map(|(word, kind)| path.contains(word).then_some(kind));
    Some(Found {
        kind,
        token: token.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_token_and_the_purpose_in_a_link() {
        let found = parse("https://discord.com/authorize-ip#token=abc.def_1").unwrap();
        assert_eq!(found.kind, Some(Kind::Authorize));
        assert_eq!(found.token, "abc.def_1");
        let found = parse(" <https://discord.com/report-review?token=zz> ").unwrap();
        assert_eq!(found.kind, Some(Kind::ReportReview));
        assert_eq!(found.token, "zz");
        assert_eq!(
            parse("https://discord.com/login/one-time#token=t&x=1")
                .unwrap()
                .kind,
            Some(Kind::OneTimeLogin)
        );
        assert_eq!(
            parse("https://discord.com/reset#token=r").unwrap().kind,
            Some(Kind::Reset)
        );
        assert_eq!(
            parse("https://discord.com/revert#token=r").unwrap().kind,
            Some(Kind::Revert)
        );
    }

    #[test]
    fn takes_a_handed_email_link_only_from_discord() {
        assert_eq!(
            handed("https://discord.com/reset#token=abc").as_deref(),
            Some("https://discord.com/reset#token=abc")
        );
        assert!(handed("discord://-/reset#token=abc").is_some());
        assert!(handed("discord://reset#token=abc").is_some());
        assert!(handed("https://ptb.discord.com/revert?token=x").is_some());
        assert!(handed("https://discord.com/login/one-time#token=x").is_some());
        assert!(handed("https://discord.com/authorize-ip#token=x").is_some());
        // Not Discord's, no token, or no purpose.
        assert!(handed("https://evil.example/reset#token=abc").is_none());
        assert!(handed("https://discord.com.evil.example/reset#token=abc").is_none());
        assert!(handed("https://discord.com/reset").is_none());
        assert!(handed("https://discord.com/channels/@me#token=abc").is_none());
        assert!(handed("https://discord.com/login").is_none());
        assert!(handed("reset#token=abc").is_none());
    }

    #[test]
    fn takes_a_bare_token_and_refuses_text_with_none() {
        let found = parse("  abc123  ").unwrap();
        assert_eq!((found.kind, found.token.as_str()), (None, "abc123"));
        assert!(parse("").is_none());
        assert!(parse("https://discord.com/authorize-ip").is_none());
        assert!(parse("not a token").is_none());
        assert_eq!(format!("{found:?}"), "Found(None, ..)");
    }
}
