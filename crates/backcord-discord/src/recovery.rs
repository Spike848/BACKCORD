//! The links in the emails Discord sends around signing in and account
//! recovery, and what each carries: the token that goes to its endpoint in
//! `api.rs`. Discord's own client opens them: `/authorize-ip` (a login from
//! a new location), `/one-time-login` (a login without a password),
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
    fn takes_a_bare_token_and_refuses_text_with_none() {
        let found = parse("  abc123  ").unwrap();
        assert_eq!((found.kind, found.token.as_str()), (None, "abc123"));
        assert!(parse("").is_none());
        assert!(parse("https://discord.com/authorize-ip").is_none());
        assert!(parse("not a token").is_none());
        assert_eq!(format!("{found:?}"), "Found(None, ..)");
    }
}
