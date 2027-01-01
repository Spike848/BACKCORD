//! Web addresses in message text become links the reader can click.
use std::borrow::Cow;
use std::ops::Range;

/// What a masked link leads to instead of its address: a click asks before
/// opening the address that follows.
pub const LEAVE: &str = "backcord:leave/";

/// Whether a link's text is its address, with or without the scheme or a
/// trailing slash.
pub fn shows(text: &str, dest: &str) -> bool {
    let bare = |link: &str| {
        let link = link.trim().trim_end_matches('/');
        let lower = link.to_ascii_lowercase();
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|scheme| lower.starts_with(scheme))
            .map_or(0, str::len);
        link[scheme..].to_ascii_lowercase()
    };
    bare(text) == bare(dest)
}

/// The address a masked link marked with [`LEAVE`] goes to, when it's one
/// BACKCORD may open: with Block unsafe links off, also one with a login in it
/// or another program's, but never one of BACKCORD's own.
pub fn masked(link: &str) -> Option<&str> {
    link.strip_prefix(LEAVE)
        .filter(|link| !owned(link) && crate::hardening::link_refusal(link, false).is_none())
}

/// Whether `link` is one of BACKCORD's own, which only BACKCORD writes.
fn owned(link: &str) -> bool {
    scheme(link).eq_ignore_ascii_case("backcord")
}

/// What `link` starts with, as `https` or `steam`; empty without any.
pub fn scheme(link: &str) -> &str {
    link.trim().split_once(':').map_or("", |(scheme, _)| scheme)
}

/// Whether `link` is a web page's, whatever else is in it.
pub fn web(link: &str) -> bool {
    let scheme = scheme(link);
    scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
}

/// Whether a web address has a name or password before its site, as
/// `https://discord.com@evil.example`, which goes to `evil.example`.
pub fn has_login(link: &str) -> bool {
    web(link)
        && link.split_once(':').is_some_and(|(_, rest)| {
            rest.trim_start_matches(['/', '\\'])
                .split(['/', '?', '#'])
                .next()
                .is_some_and(|authority| authority.contains('@'))
        })
}

/// Where something of a stranger's wording that opens `url` leads, such as
/// an app's button or an embed's title: `url` marked to ask first, as a
/// masked link does, unless `label` is that address or it's Discord's own.
/// One BACKCORD never opens stays as it is, and is refused when clicked.
pub fn labelled(label: &str, url: &str) -> String {
    let asks = || {
        crate::hardening::link_refusal(url, false).is_none()
            && !shows(label, url)
            && !scheme(url).eq_ignore_ascii_case("discord")
            && !(openable(url) && discords(url))
    };
    // Nothing of a stranger's is one of BACKCORD's own links.
    if owned(url) || asks() {
        format!("{LEAVE}{url}")
    } else {
        url.to_owned()
    }
}

/// Whether `url` is a page of Discord's.
fn discords(url: &str) -> bool {
    let host = ascii_host(url);
    host == "discord.com" || host == "discord.gg" || host.ends_with(".discord.com")
}

/// Whether `text` shows `url` itself, whole and as no masked link's
/// address, so who reads it has seen where it goes.
pub fn written(text: &str, url: &str) -> bool {
    !url.is_empty()
        && text.match_indices(url).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + url.len()..].chars().next();
            before != Some('(') && after.is_none_or(|c| c.is_whitespace() || c == '>')
        })
}

/// A web address's host as browsers look it up: lower case, letters outside
/// ASCII in their `xn--` form.
pub fn ascii_host(link: &str) -> String {
    backcord_discord::safe_fetch::ascii_host(link)
        .unwrap_or_else(|| host(link).to_ascii_lowercase())
}

/// Whether `link`'s host has letters outside ASCII, some of which look just
/// like others: `аpple.com` with a Cyrillic `а` isn't Apple's.
pub fn lookalike(link: &str) -> bool {
    ascii_host(link)
        .split('.')
        .any(|label| label.starts_with("xn--"))
}

/// A web address's host, as `example.com` in `https://user@example.com:8/a`.
/// A `\` is a `/`, as browsers read it: `https://evil.example\.example.com`
/// goes to `evil.example`.
pub fn host(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let rest = rest.trim_start_matches(['/', '\\']);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    // Without its port; an IPv6 address keeps its brackets and colons.
    match host.rsplit_once(':') {
        Some((name, port))
            if port.bytes().all(|byte| byte.is_ascii_digit())
                && (!name.starts_with('[') || name.ends_with(']')) =>
        {
            name
        }
        _ => host,
    }
}

/// The web addresses written in Markdown, in order, but those in code,
/// which Discord shows as typed.
pub fn web_addresses(markdown: &str) -> Vec<&str> {
    outside_code(markdown)
        .into_iter()
        .map(|url| &markdown[url])
        .collect()
}

/// Where the web addresses in `markdown` are, but those in code.
fn outside_code(markdown: &str) -> Vec<Range<usize>> {
    let mut urls = addresses(markdown);
    if !urls.is_empty() {
        let code = crate::blocks::code_ranges(markdown);
        urls.retain(|url| {
            !code
                .iter()
                .any(|skip| skip.start < url.end && url.start < skip.end)
        });
    }
    urls
}

/// How long the web address at the start of `text` is, as Discord's client
/// ends one: at a space or `<`, less the punctuation that follows it and one
/// `)` it doesn't open.
pub fn address_at(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://", "steam://"]
        .into_iter()
        .find(|scheme| text.starts_with(scheme))?;
    let end = text
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(text.len());
    let mut address = text[..end].trim_end_matches(['.', ',', ':', ';', '"', '\'', ']']);
    // At least two characters after the scheme.
    address[scheme.len()..].chars().nth(1)?;
    let mut from = 0;
    for _ in 0..address.len() - address.trim_end_matches(')').len() {
        match address[from..].find('(') {
            Some(open) => from += open + 1,
            None => {
                address = &address[..address.len() - 1];
                break;
            }
        }
    }
    Some(address.len())
}

/// A masked link, `[text](address)`, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskedLink {
    pub label: Range<usize>,
    pub address: String,
    /// Where it ends, past its `)`.
    pub end: usize,
}

impl MaskedLink {
    /// Whether Discord's client makes it a link: to a web page, and with a
    /// text that isn't blank nor holds an address or a link of its own. One
    /// that isn't shows as typed.
    pub fn links(&self, text: &str) -> bool {
        let label = text[self.label.clone()].to_ascii_lowercase();
        openable(&self.address)
            && !label.trim().is_empty()
            && ![
                "](",
                "http://",
                "https://",
                "www.",
                "discord.com",
                "discord.gg",
                "discordapp.com",
            ]
            .iter()
            .any(|address| label.contains(address))
    }
}

/// The masked link whose `[` is at `at`. Its text may hold one level of
/// brackets, and a title in quotes may follow its address.
pub fn masked_link(text: &str, at: usize) -> Option<MaskedLink> {
    let bytes = text.as_bytes();
    let mut close = at + 1;
    loop {
        match bytes.get(close)? {
            b'[' => close += text[close..].find(']')? + 1,
            b']' if bytes.get(close + 1) == Some(&b'(') => break,
            // Text, when another follows before any `[`.
            b']' => {
                let rest = &text[close + 1..];
                close += 1 + rest
                    .find(['[', ']'])
                    .filter(|&next| rest[next..].starts_with(']'))?;
            }
            _ => close += 1,
        }
    }
    let rest = text[close + 2..].trim_start();
    let rest = rest.strip_prefix('<').unwrap_or(rest);
    let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
    let mut open = 0;
    let end = word
        .find(|c: char| {
            match c {
                '(' => open += 1,
                ')' if open == 0 => return true,
                ')' => open -= 1,
                _ => {}
            }
            false
        })
        .or_else(|| word.rfind(')'))
        .unwrap_or(word.len());
    let address = word[..end].strip_suffix('>').unwrap_or(&word[..end]);
    let mut after = rest[end..].trim_start();
    if after.starts_with(['"', '\'']) {
        let title = &after[1..];
        after = title
            .match_indices(['"', '\''])
            .map(|(quote, _)| title[quote + 1..].trim_start())
            .find(|after| after.starts_with(')'))?;
    }
    Some(MaskedLink {
        label: at + 1..close,
        address: crate::mention::without_escapes(address),
        end: text.len() - after.strip_prefix(')')?.len(),
    })
}

/// Where what's at `at` ends when it's code or a web address: no name in
/// one is a mention or an emoji.
pub fn as_written(text: &str, at: usize) -> Option<usize> {
    match text.as_bytes().get(at)? {
        b'`' => Some(crate::blocks::past_code(text, at)),
        b'h' | b's' => address_at(&text[at..]).map(|length| at + length),
        _ => None,
    }
}

/// Plain text as Markdown with its web addresses as links, or `None`
/// without any.
pub fn plain_with_links(text: &str) -> Option<String> {
    let urls = addresses(text);
    if urls.is_empty() {
        return None;
    }
    let mut linked = String::with_capacity(text.len() + 16);
    let mut copied = 0;
    for url in urls {
        escape(&text[copied..url.start], &mut linked);
        linked.push('<');
        linked.push_str(&text[url.clone()]);
        linked.push('>');
        copied = url.end;
    }
    escape(&text[copied..], &mut linked);
    Some(linked)
}

/// Whether BACKCORD opens a clicked link: only web pages, never local files or
/// other programs. A name and password before the host, as in
/// `https://discord.com@evil.example`, and invisible or direction-changing
/// characters only serve to make a link look like it goes somewhere else.
pub fn openable(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
        && !authority.contains('@')
        && !link.chars().any(|c| c.is_control() || hidden(c))
}

/// Unicode's format characters that matter in a link: zero-width ones,
/// and those that change the direction text reads in.
pub fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// `text` with Markdown's punctuation escaped by backslashes, so it shows
/// as typed.
pub fn escape_markdown(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    escape(text, &mut escaped);
    escaped
}

fn escape(text: &str, out: &mut String) {
    for character in text.chars() {
        if character.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(character);
    }
}

/// Open in App: the address of an app's own page for a Spotify or Steam
/// web page, which the app opens if installed: `spotify:track:ID` and
/// `steam://openurl/PAGE`. None for anything else.
pub fn app_uri(page: &str) -> Option<String> {
    let rest = page.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    match host.to_ascii_lowercase().as_str() {
        "open.spotify.com" => {
            let path = path.split(['?', '#']).next().unwrap_or_default();
            let mut parts = path.split('/').filter(|part| !part.starts_with("intl-"));
            let kind = parts.next()?;
            let id = parts.next()?;
            let kinds = ["track", "album", "playlist", "artist", "episode", "show"];
            (kinds.contains(&kind)
                && !id.is_empty()
                && id.chars().all(|c| c.is_ascii_alphanumeric()))
            .then(|| format!("spotify:{kind}:{id}"))
        }
        "store.steampowered.com" | "steamcommunity.com" => Some(format!("steam://openurl/{page}")),
        _ => None,
    }
}

/// `text` with its links as they're sent: without their tracking with
/// `untrack`, and with `embed` going to the sites that embed them. The
/// tracking goes first: it's known by the site the link was copied from.
pub fn sent(text: &str, untrack: bool, embed: bool) -> Cow<'_, str> {
    let clean = if untrack {
        without_tracking(text)
    } else {
        Cow::Borrowed(text)
    };
    if !embed {
        return clean;
    }
    let embedded = match embeddable(&clean) {
        Cow::Owned(changed) => Some(changed),
        Cow::Borrowed(_) => None,
    };
    embedded.map_or(clean, Cow::Owned)
}

/// Embedded URLs: `text` with its links to X, Twitter, Bluesky and Reddit
/// posts going to the sites that make them embed in Discord (fixupx,
/// fxtwitter, fxbsky, rxddit). The rest stays as typed.
pub fn embeddable(text: &str) -> Cow<'_, str> {
    let mut changed = String::new();
    let mut copied = 0;
    for range in outside_code(text) {
        let Some(link) = embeddable_link(&text[range.clone()]) else {
            continue;
        };
        changed.push_str(&text[copied..range.start]);
        changed.push_str(&link);
        copied = range.end;
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    changed.push_str(&text[copied..]);
    Cow::Owned(changed)
}

/// A post's address on the site that embeds it, or none for another site
/// or a site's own front page.
fn embeddable_link(address: &str) -> Option<String> {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let (host, path) = rest.split_at(rest.find('/')?);
    if path.len() <= 1 {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("mobile."))
        .unwrap_or(&host);
    let to = match host {
        "x.com" => "fixupx.com",
        "twitter.com" => "fxtwitter.com",
        "bsky.app" => "fxbsky.app",
        "reddit.com" | "old.reddit.com" | "new.reddit.com" => "rxddit.com",
        _ => return None,
    };
    Some(format!("https://{to}{path}"))
}

/// `text` with the tracking parameters taken out of its web addresses:
/// those that only tell a site or an advertiser who shared a link and
/// where it was clicked. The rest of each address stays as typed.
pub fn without_tracking(text: &str) -> Cow<'_, str> {
    let mut clean = String::new();
    let mut copied = 0;
    for range in outside_code(text) {
        let Some(link) = untracked(&text[range.clone()]) else {
            continue;
        };
        clean.push_str(&text[copied..range.start]);
        clean.push_str(&link);
        copied = range.end;
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    clean.push_str(&text[copied..]);
    Cow::Owned(clean)
}

/// `link` without its tracking parameters, or `None` when it has none.
fn untracked(link: &str) -> Option<String> {
    let (address, fragment) = match link.split_once('#') {
        Some((address, fragment)) => (address, Some(fragment)),
        None => (link, None),
    };
    let (base, query) = address.split_once('?')?;
    let host = host(link).to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let parameters = query.split('&');
    let kept: Vec<&str> = parameters
        .clone()
        .filter(|parameter| {
            let name = parameter.split('=').next().unwrap_or_default();
            !tracks(host, &name.to_ascii_lowercase())
        })
        .collect();
    if kept.len() == parameters.count() {
        return None;
    }
    let mut clean = base.to_owned();
    if !kept.is_empty() {
        clean.push('?');
        clean.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        clean.push('#');
        clean.push_str(fragment);
    }
    Some(clean)
}

/// Whether a query parameter named `name` on `host` only tracks: the
/// campaign tags any site gets, the click ids ad networks add, and the
/// share ids a few big sites add to links copied from them.
fn tracks(host: &str, name: &str) -> bool {
    const ANYWHERE: &[&str] = &[
        "fbclid",
        "gclid",
        "dclid",
        "gbraid",
        "wbraid",
        "msclkid",
        "yclid",
        "twclid",
        "ttclid",
        "li_fat_id",
        "mc_cid",
        "mc_eid",
        "_hsenc",
        "_hsmi",
        "mkt_tok",
        "igshid",
    ];
    let shared = match host {
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" | "open.spotify.com" => {
            &["si"][..]
        }
        "instagram.com" => &["igsh"][..],
        "twitter.com" | "x.com" => &["s", "t", "ref_src"][..],
        "reddit.com" | "old.reddit.com" => &["share_id", "utm_name"][..],
        _ => &[][..],
    };
    name.starts_with("utm_") || ANYWHERE.contains(&name) || shared.contains(&name)
}

/// Byte ranges of `http://` and `https://` addresses, without the
/// punctuation that usually follows one in a sentence.
fn addresses(text: &str) -> Vec<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = lower[from..].find("http") {
        let start = from + offset;
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|scheme| lower[start..].starts_with(scheme));
        // Inside a word, such as "xhttp://", it's not an address.
        let in_word = text[..start]
            .chars()
            .next_back()
            .is_some_and(|before| before.is_alphanumeric());
        let Some(scheme) = scheme.filter(|_| !in_word) else {
            from = start + 4;
            continue;
        };
        let length = text[start..]
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"'))
            .unwrap_or(text.len() - start);
        let mut end = start + length;
        // Counted once and kept as the end moves back: counting again for
        // each character let a run of brackets take seconds.
        let count = |wanted: u8| {
            text.as_bytes()[start..end]
                .iter()
                .filter(|&&byte| byte == wanted)
                .count()
        };
        let (mut parentheses, mut brackets) =
            ((count(b'('), count(b')')), (count(b'['), count(b']')));
        while let Some(last) = text[start..end].chars().next_back() {
            if matches!(
                last,
                '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '*' | '~' | '|'
            ) || (last == ')' && parentheses.0 < parentheses.1)
                || (last == ']' && brackets.0 < brackets.1)
            {
                match last {
                    ')' => parentheses.1 -= 1,
                    ']' => brackets.1 -= 1,
                    _ => {}
                }
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if end > start + scheme.len() {
            found.push(start..end);
        }
        from = end.max(start + scheme.len());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_in_app_knows_spotify_and_steam() {
        assert_eq!(
            app_uri("https://open.spotify.com/intl-it/track/4uLU6hMCjMI75M1A2tKUQC?si=x")
                .as_deref(),
            Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC")
        );
        assert_eq!(
            app_uri("https://store.steampowered.com/app/620/").as_deref(),
            Some("steam://openurl/https://store.steampowered.com/app/620/")
        );
        assert_eq!(app_uri("https://open.spotify.com/user/x"), None);
        assert_eq!(app_uri("https://example.com/a"), None);
    }

    #[test]
    fn embedded_urls_send_posts_to_the_sites_that_embed_them() {
        assert_eq!(
            embeddable(
                "look https://x.com/ann/status/1 and https://www.reddit.com/r/rust/comments/2"
            ),
            "look https://fixupx.com/ann/status/1 and https://rxddit.com/r/rust/comments/2"
        );
        assert_eq!(
            embeddable("https://mobile.twitter.com/ann/status/3"),
            "https://fxtwitter.com/ann/status/3"
        );
        assert_eq!(
            embeddable("https://bsky.app/profile/a/post/4"),
            "https://fxbsky.app/profile/a/post/4"
        );
        for kept in ["https://x.com/", "https://example.com/x.com/a", "no links"] {
            assert!(matches!(embeddable(kept), Cow::Borrowed(_)), "{kept}");
        }
    }

    /// X's and Reddit's share ids stayed on the links Embedded URLs changed.
    #[test]
    fn a_link_made_to_embed_loses_its_tracking_too() {
        let typed = "https://x.com/a/status/1?s=20&t=abc https://reddit.com/r/b/1?share_id=2";
        assert_eq!(
            sent(typed, true, true),
            "https://fixupx.com/a/status/1 https://rxddit.com/r/b/1"
        );
        assert_eq!(
            sent(typed, true, false),
            "https://x.com/a/status/1 https://reddit.com/r/b/1"
        );
        assert_eq!(
            sent(typed, false, true),
            "https://fixupx.com/a/status/1?s=20&t=abc https://rxddit.com/r/b/1?share_id=2"
        );
        assert_eq!(sent(typed, false, false), typed);
    }

    #[test]
    fn takes_tracking_out_of_links_and_leaves_the_rest() {
        assert_eq!(
            without_tracking(
                "look https://example.com/a?id=4&utm_source=x&UTM_medium=y#top and https://youtu.be/abc?si=Q1&t=30."
            ),
            "look https://example.com/a?id=4#top and https://youtu.be/abc?t=30."
        );
        assert_eq!(
            without_tracking("(https://x.com/a/status/1?s=20&t=abc)"),
            "(https://x.com/a/status/1)"
        );
        // Another site's `si` or `t` may mean something.
        let kept = "https://example.org/?si=1&t=2 and https://example.org/plain";
        assert!(matches!(without_tracking(kept), Cow::Borrowed(text) if text == kept));
    }

    #[test]
    fn an_address_ends_where_discords_does() {
        for (text, address) in [
            (
                "https://example.com/a_b?c=1. and",
                "https://example.com/a_b?c=1",
            ),
            ("http://x.org/wiki/A_(b))!", "http://x.org/wiki/A_(b))!"),
            ("http://x.org/wiki/A_(b))", "http://x.org/wiki/A_(b)"),
            ("https://a.com/x)", "https://a.com/x"),
            ("https://a.com/x))", "https://a.com/x)"),
            ("https://a.com/what?!", "https://a.com/what?!"),
            ("https://a.com/x*", "https://a.com/x*"),
            ("https://a.com\",", "https://a.com"),
            ("https://a.com<@1>", "https://a.com"),
            ("https://è.it", "https://è.it"),
        ] {
            assert_eq!(address_at(text).map(|end| &text[..end]), Some(address));
        }
        for text in [
            "https://",
            "https://a",
            "HTTPS://a.com",
            "https://...",
            "ftp://a.com",
        ] {
            assert_eq!(address_at(text), None, "{text}");
        }
        assert_eq!(
            plain_with_links("a*b https://e.example/x_y"),
            Some("a\\*b <https://e.example/x_y>".into())
        );
        assert_eq!(plain_with_links("no links"), None);
        assert_eq!(web_addresses("it`s https://a.com"), ["https://a.com"]);
        assert_eq!(
            web_addresses("`https://b.com` https://c.com"),
            ["https://c.com"]
        );
    }

    #[test]
    fn masked_links_are_read_as_discord_reads_them() {
        for (text, label, address, links) in [
            ("[site](https://a.com)", "site", "https://a.com", true),
            (
                "[a [b] c]( <https://a.com> )",
                "a [b] c",
                "https://a.com",
                true,
            ),
            ("[a] b](https://a.com)", "a] b", "https://a.com", true),
            (
                "[w](http://x.org/A_(b)) (c)",
                "w",
                "http://x.org/A_(b)",
                true,
            ),
            ("[w](http://x.org/(b)", "w", "http://x.org/(b", true),
            (
                "[t](https://a.com \"a (title)\")",
                "t",
                "https://a.com",
                true,
            ),
            ("[ ](https://a.com)", " ", "https://a.com", false),
            (
                "[https://b.com](https://a.com)",
                "https://b.com",
                "https://a.com",
                false,
            ),
            (
                "[Discord.com](https://a.com)",
                "Discord.com",
                "https://a.com",
                false,
            ),
            ("[x](file:///etc/passwd)", "x", "file:///etc/passwd", false),
            ("[x](word)", "x", "word", false),
        ] {
            let found = masked_link(text, 0).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(&text[found.label.clone()], label, "{text}");
            assert_eq!(found.address, address, "{text}");
            assert_eq!(found.links(text), links, "{text}");
        }
        for text in [
            "[x] (https://a.com)",
            "[x](https://a.com",
            "[x] [y](https://a.com)",
            "[x](a b)",
        ] {
            assert_eq!(masked_link(text, 0), None, "{text}");
        }
    }

    #[test]
    fn tells_a_link_that_shows_another_address() {
        assert!(shows("https://a.example/", "https://a.example"));
        assert!(shows("a.example", "https://A.example/"));
        assert!(!shows("a.example", "https://evil.example"));
        assert_eq!(
            masked("backcord:leave/https://evil.example/a%20b"),
            Some("https://evil.example/a%20b")
        );
        assert_eq!(masked("backcord:leave/javascript:alert(1)"), None);
        assert_eq!(host("https://evil.example:8080/x?y#z"), "evil.example");
        assert_eq!(host("https://[::1]:8/x"), "[::1]");
        assert_eq!(host(r"https://evil.example\.example.com/"), "evil.example");
        assert_eq!(host(r"https://evil.example\@example.com/"), "evil.example");
    }

    #[test]
    fn a_strangers_words_for_a_link_ask_first() {
        let asks = |label: &str, url: &str| labelled(label, url).starts_with(LEAVE);
        assert!(asks("Claim your prize", "https://evil.example/x"));
        assert!(asks("paypal.com", "https://evil.example/"));
        assert!(!asks("evil.example", "https://evil.example/"));
        assert!(!asks("Rules", "https://discord.com/channels/1/2"));
        assert!(asks("Rules", "https://discord.com.evil.example/"));
        assert_eq!(labelled("", ""), "");
        assert_eq!(labelled("App", "discord://-/apps"), "discord://-/apps");
        // One of BACKCORD's own links does nothing from a stranger.
        assert_eq!(masked(&labelled("Copy", "backcord:copy/x")), None);
        assert_eq!(masked(&labelled("Copy", "BACKCORD:copy/x")), None);
        // A login before the site, and other programs' links, ask too: with
        // Block unsafe links off they open.
        for url in [
            "https://discord.com@evil.example/",
            "https://me@discord.com/",
            "steam://run/1",
            "mailto:a@b.example",
        ] {
            assert_eq!(masked(&labelled("Rules", url)), Some(url));
            assert!(!asks(url, url), "{url} is shown in full");
        }
        // What never opens isn't asked about.
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "C:\\x.exe",
            "https://evil.example/\u{202e}moc",
        ] {
            assert_eq!(labelled("Rules", url), url);
            assert_eq!(masked(&format!("{LEAVE}{url}")), None);
        }
    }

    #[test]
    fn a_login_in_a_web_address_is_found() {
        assert!(has_login("https://discord.com@evil.example/"));
        assert!(has_login("HTTP://a:b@evil.example"));
        assert!(has_login("https:a@evil.example"));
        assert!(!has_login("https://example.com/a@b?c=@d#@e"));
        assert!(!has_login("mailto:a@b.example"));
    }

    #[test]
    fn an_address_is_written_only_when_whole_and_unmasked() {
        let url = "https://a.example/x";
        assert!(written("look https://a.example/x", url));
        assert!(written("<https://a.example/x> there", url));
        assert!(!written("[here](https://a.example/x)", url));
        assert!(!written("https://a.example/xyz", url));
        assert!(!written("look", url));
        assert!(!written("look", ""));
    }

    #[test]
    fn a_host_that_looks_like_another_is_told_apart() {
        assert_eq!(ascii_host("https://EXAMPLE.com:8/x"), "example.com");
        let fake = "https://\u{430}pple.com/";
        assert_eq!(ascii_host(fake), "xn--pple-43d.com");
        assert!(lookalike(fake));
        assert!(lookalike("https://xn--pple-43d.com/"));
        assert!(!lookalike("https://apple.com/\u{430}"));
    }

    #[test]
    fn opens_only_web_pages() {
        assert!(openable("https://example.com"));
        assert!(openable("HTTP://example.com"));
        assert!(!openable("file:///etc/passwd"));
        assert!(!openable("javascript:alert(1)"));
        assert!(!openable("https://"));
        assert!(!openable("https://discord.com@evil.example/"));
        assert!(!openable("https://evil.example/\u{202e}moc.drocsid"));
        assert!(!openable("https://disc\u{200b}ord.com"));
        assert!(openable("https://example.com/a@b?c=@d#@e"));
    }

    #[test]
    fn trims_long_bracket_runs_quickly() {
        let text = format!("http://a{}", ")".repeat(100_000));
        let started = std::time::Instant::now();
        assert_eq!(plain_with_links(&text).unwrap().len(), text.len() * 2 - 6);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn links_in_code_go_as_typed() {
        let link = "https://example.com/?utm_source=test";
        for code in [
            format!("```\ncurl {link}\n```"),
            format!("use `curl {link}` then"),
        ] {
            assert_eq!(without_tracking(&code), code);
        }
        assert_eq!(
            without_tracking(&format!("`{link}` {link}")),
            format!("`{link}` https://example.com/")
        );
        let post = "`https://x.com/a/status/1`";
        assert_eq!(embeddable(post), post);
    }
}
