//! Security's Hardening, as the core does it (a client mod's hardening
//! plug-in, ported where it means something in a native client; credits in
//! THIRD_PARTY.md): embeds from sites
//! not on an allowlist hidden, the camera, microphone and screen sharing
//! each allowed or refused (with permissions for a few minutes), and links
//! BACKCORD won't hand to the system. Each is set by the window as its
//! preferences say; the request firewall is `backcord_discord::firewall`.

use crate::shared::Shared;
#[cfg(not(any(test, feature = "test-fixtures")))]
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The sites embeds may come from unless changed: Discord's own, YouTube's,
/// Tenor's and Giphy's.
pub const EMBED_DOMAINS: [&str; 10] = [
    "discord.com",
    "discordapp.com",
    "discordapp.net",
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "ytimg.com",
    "googlevideo.com",
    "tenor.com",
    "giphy.com",
];

/// The longest allowlist kept, in bytes.
pub const EMBED_DOMAINS_MOST: usize = 4096;

/// Block embeds from unknown sites, and the sites allowed, lowercase.
#[derive(Debug, Default)]
struct Embeds {
    block: bool,
    allow: Vec<String>,
}

#[cfg(not(any(test, feature = "test-fixtures")))]
static EMBEDS: Mutex<Embeds> = Mutex::new(Embeds {
    block: false,
    allow: Vec::new(),
});

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// A test's own allowlist, so tests running together don't share it.
    static TEST_EMBEDS: std::cell::RefCell<Embeds> = std::cell::RefCell::new(Embeds::default());
}

fn with_embeds<T>(read: impl FnOnce(&mut Embeds) -> T) -> T {
    #[cfg(any(test, feature = "test-fixtures"))]
    return TEST_EMBEDS.with_borrow_mut(read);
    #[cfg(not(any(test, feature = "test-fixtures")))]
    read(
        &mut EMBEDS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// Turns the embed allowlist on or off, with the sites written, one a line
/// (or split by commas); none written is [`EMBED_DOMAINS`].
pub fn set_embeds(block: bool, written: Option<&str>) {
    let allow = domains(written);
    with_embeds(|embeds| *embeds = Embeds { block, allow });
}

/// The sites `written` names, lowercase, without wildcards or anything
/// that isn't a host; none written is [`EMBED_DOMAINS`].
pub fn domains(written: Option<&str>) -> Vec<String> {
    let Some(written) = written else {
        return EMBED_DOMAINS
            .iter()
            .map(|domain| (*domain).to_owned())
            .collect();
    };
    written
        .split(['\n', ',', ' '])
        .map(|domain| domain.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|domain| {
            !domain.is_empty()
                && domain
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        })
        .collect()
}

/// The domains in `written` that can't be allowed: wildcards, addresses
/// or anything else that isn't a host.
pub fn bad_domains(written: &str) -> Vec<&str> {
    written
        .split(['\n', ',', ' '])
        .map(str::trim)
        .filter(|domain| {
            !domain.is_empty()
                && !domain
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        })
        .collect()
}

/// The host of `url` when it's one an embed may come from: `https`, no
/// name or password, no port, and its host one of `allow` or under one.
/// Else the host (or the address, without one) that keeps it out.
pub fn embed_url(url: &str, allow: &[String]) -> Result<(), String> {
    let Some(rest) = url
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
    else {
        return Err(host_of(url));
    };
    let rest = &url[rest.len()..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains(['@', ':', '[', ']', '\\']) {
        return Err(host_of(url));
    }
    let host = authority.trim_end_matches('.').to_ascii_lowercase();
    let allowed = allow.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain.as_str())
                .is_some_and(|before| before.ends_with('.'))
    });
    if allowed { Ok(()) } else { Err(host) }
}

/// The host an address names, as the hidden embed's note shows it.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = if host.starts_with('[') {
        host.split(']').next().map_or(host, |ip| &ip[1..])
    } else {
        host.split(':').next().unwrap_or_default()
    };
    if host.is_empty() {
        url.chars().take(60).collect()
    } else {
        host.to_ascii_lowercase()
    }
}

/// The host that keeps an embed whose addresses are `urls` out, if any:
/// every address must pass [`embed_url`].
pub fn blocked_embed<'u>(
    urls: impl IntoIterator<Item = &'u str>,
    allow: &[String],
) -> Option<String> {
    urls.into_iter()
        .filter(|url| !url.trim().is_empty())
        .find_map(|url| embed_url(url.trim(), allow).err())
}

/// While Block embeds from unknown sites is on, the host that hides
/// `embed`; none while it's off or every address is allowed.
pub fn hidden_embed(embed: &crate::chat::Embed) -> Option<String> {
    with_embeds(|embeds| {
        if !embeds.block {
            return None;
        }
        let urls = std::iter::once(embed.url.as_str())
            .chain(embed.author_icon.as_deref())
            .chain(embed.footer_icon.as_deref())
            .chain(embed.sources.iter().map(String::as_str));
        blocked_embed(urls, &embeds.allow)
    })
}

/// A device only Security's Hardening lets BACKCORD open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    Camera,
    Microphone,
    Screen,
}

impl Device {
    pub const ALL: [Device; 3] = [Device::Camera, Device::Microphone, Device::Screen];

    fn at(self) -> usize {
        self as usize
    }

    /// Why BACKCORD doesn't open it, in English.
    pub fn refused(self) -> &'static str {
        match self {
            Device::Camera => "The camera is turned off in Security › Advanced protection.",
            Device::Microphone => "The microphone is turned off in Security › Advanced protection.",
            Device::Screen => "Screen sharing is turned off in Security › Advanced protection.",
        }
    }
}

/// The minutes a permission for a while lasts, as offered.
pub const GRANTS: [u64; 3] = [1, 5, 15];

/// Which devices are allowed, and until when each turned-off one is
/// allowed for a while.
#[derive(Clone, Debug)]
pub struct Permissions {
    pub allowed: [bool; 3],
    pub until: [Option<Instant>; 3],
    /// Block the microphone outside calls.
    pub mic_outside_calls: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            allowed: [true; 3],
            until: [None; 3],
            mic_outside_calls: false,
        }
    }
}

impl Permissions {
    /// Whether `device` may open at `now`.
    pub fn allows(&self, device: Device, now: Instant) -> bool {
        self.allowed[device.at()] || self.until[device.at()].is_some_and(|until| until > now)
    }

    /// Why the microphone doesn't open for a voice message, a test or
    /// dictation, in or out of a call.
    pub fn mic_refusal(&self, in_call: bool, now: Instant) -> Option<&'static str> {
        if !self.allows(Device::Microphone, now) {
            return Some(Device::Microphone.refused());
        }
        (self.mic_outside_calls && !in_call)
            .then_some("The microphone is blocked outside calls in Security › Advanced protection.")
    }

    /// The permissions for a while that ran out by `now`, forgotten.
    pub fn take_ended(&mut self, now: Instant) -> Vec<Device> {
        Device::ALL
            .into_iter()
            .filter(|device| {
                let ended = self.until[device.at()].is_some_and(|until| until <= now);
                if ended {
                    self.until[device.at()] = None;
                }
                ended && !self.allowed[device.at()]
            })
            .collect()
    }
}

#[cfg(not(any(test, feature = "test-fixtures")))]
static PERMISSIONS: Mutex<Option<Permissions>> = Mutex::new(None);

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// A test's own permissions, so tests running together don't share them.
    static TEST_PERMISSIONS: std::cell::RefCell<Permissions> =
        std::cell::RefCell::new(Permissions::default());
}

fn with<T>(change: impl FnOnce(&mut Permissions) -> T) -> T {
    #[cfg(any(test, feature = "test-fixtures"))]
    return TEST_PERMISSIONS.with_borrow_mut(change);
    #[cfg(not(any(test, feature = "test-fixtures")))]
    change(
        PERMISSIONS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert_with(Permissions::default),
    )
}

/// Allows `device` or not, as its switch says; a permission for a while
/// ends with it either way.
pub fn set_allowed(device: Device, on: bool) {
    with(|permissions| {
        permissions.allowed[device.at()] = on;
        if on {
            permissions.until[device.at()] = None;
        }
    });
}

/// Block the microphone outside calls.
pub fn set_mic_outside_calls(blocked: bool) {
    with(|permissions| permissions.mic_outside_calls = blocked);
}

/// Allows `device` for `minutes` from now, a year at most.
pub fn grant(device: Device, minutes: u64) {
    let minutes = minutes.min(365 * 24 * 60);
    with(|permissions| {
        permissions.until[device.at()] = Some(Instant::now() + Duration::from_secs(minutes * 60));
    });
}

/// Ends a permission for a while at once.
pub fn revoke(device: Device) {
    with(|permissions| permissions.until[device.at()] = Some(Instant::now()));
}

/// How long `device`'s permission for a while has left, while one does.
pub fn grant_left(device: Device) -> Option<Duration> {
    let now = Instant::now();
    with(|permissions| permissions.until[device.at()])
        .and_then(|until| until.checked_duration_since(now))
        .filter(|left| !left.is_zero())
}

/// Whether any permission for a while is going on or just ended.
pub fn granting() -> bool {
    with(|permissions| permissions.until.iter().any(Option::is_some))
}

/// When the first permission for a while going on runs out.
pub fn grant_ends() -> Option<Instant> {
    with(|permissions| permissions.until.iter().flatten().min().copied())
}

/// Why `device` doesn't open now, if it doesn't.
pub fn refusal(device: Device) -> Option<&'static str> {
    let now = Instant::now();
    (!with(|permissions| permissions.allows(device, now))).then(|| device.refused())
}

/// Why the microphone doesn't open now for a voice message, a test or
/// dictation, in a call or not.
pub fn mic_refusal(in_call: bool) -> Option<&'static str> {
    let now = Instant::now();
    with(|permissions| permissions.mic_refusal(in_call, now))
}

/// The devices whose permission for a while ran out since last asked, and
/// that are turned off: what they opened is to stop.
pub fn take_ended() -> Vec<Device> {
    let now = Instant::now();
    with(|permissions| permissions.take_ended(now))
}

/// Block unsafe links.
static BLOCK_UNSAFE_LINKS: Shared<bool> = Shared::<bool>::new(true);

pub fn set_block_unsafe_links(on: bool) {
    BLOCK_UNSAFE_LINKS.store(on);
}

pub fn block_unsafe_links() -> bool {
    BLOCK_UNSAFE_LINKS.load()
}

/// Schemes Windows' own parts answer to, through which a link alone has shown
/// another computer's files as this one's, or run a program: no chat links to
/// them, so they never open.
const SYSTEM_HANDLERS: [&str; 11] = [
    "search-ms",
    "search",
    "ms-msdt",
    "ms-officecmd",
    "ms-appinstaller",
    "shell",
    "hcp",
    "mhtml",
    "mk",
    "its",
    "ms-its",
];

/// Why BACKCORD won't open `link`, if it won't. With `strict` (Block
/// unsafe links) only `http`, `https`, `mailto` and `discord` links
/// open, and none with a name or password in it; without, any scheme does
/// but those that run or read what's on this computer (`file`,
/// `javascript`, `vbscript`, `data`, [`SYSTEM_HANDLERS`]). Hidden characters
/// never do.
pub fn link_refusal(link: &str, strict: bool) -> Option<&'static str> {
    let link = link.trim();
    if link
        .chars()
        .any(|c| c.is_control() || crate::links::hidden(c))
    {
        return Some("The link hides characters, so BACKCORD didn't open it.");
    }
    let Some((scheme, rest)) = link.split_once(':') else {
        return Some("BACKCORD only opens web, mail and Discord links.");
    };
    let scheme = scheme.to_ascii_lowercase();
    let valid = !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    // One letter is a drive: `C:\x.exe` is a program, not a link.
    if !valid
        || scheme.len() == 1
        || matches!(scheme.as_str(), "file" | "javascript" | "vbscript" | "data")
        || SYSTEM_HANDLERS.contains(&scheme.as_str())
    {
        return Some("BACKCORD doesn't open links to files or scripts.");
    }
    let authority = rest
        .strip_prefix("//")
        .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
    if strict {
        if !matches!(scheme.as_str(), "http" | "https" | "mailto" | "discord") {
            return Some(
                "BACKCORD only opens web, mail and Discord links while Block unsafe links is on.",
            );
        }
        if authority.is_some_and(|authority| authority.contains('@')) {
            return Some("The link has a name or password in it, so BACKCORD didn't open it.");
        }
        if matches!(scheme.as_str(), "http" | "https") && authority.is_none_or(str::is_empty) {
            return Some("BACKCORD only opens web, mail and Discord links.");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow() -> Vec<String> {
        domains(None)
    }

    #[test]
    fn embeds_from_the_allowlist_and_its_subdomains_show() {
        let allow = allow();
        assert_eq!(
            embed_url("https://www.youtube.com/watch?v=1", &allow),
            Ok(())
        );
        assert_eq!(embed_url("https://i.ytimg.com/vi/1/hq.jpg", &allow), Ok(()));
        assert_eq!(
            embed_url("https://media.discordapp.net/x.png", &allow),
            Ok(())
        );
        assert_eq!(embed_url("HTTPS://Tenor.com/view/x", &allow), Ok(()));
        assert_eq!(
            blocked_embed(["https://youtu.be/1", "", "https://giphy.com/g"], &allow),
            None
        );
    }

    #[test]
    fn embeds_from_elsewhere_or_odd_addresses_hide() {
        let allow = allow();
        let blocked = |url: &str| embed_url(url, &allow).err();
        assert_eq!(blocked("https://example.com/a"), Some("example.com".into()));
        // A look-alike ending isn't a subdomain.
        assert_eq!(
            blocked("https://evilyoutube.com/"),
            Some("evilyoutube.com".into())
        );
        assert_eq!(blocked("http://youtube.com/"), Some("youtube.com".into()));
        // A browser reads a backslash as a slash: that's evil.com's page.
        assert!(blocked("https://evil.com\\.youtube.com/").is_some());
        assert_eq!(
            blocked("https://user:pw@youtube.com/"),
            Some("youtube.com".into())
        );
        assert_eq!(
            blocked("https://youtube.com:8443/"),
            Some("youtube.com".into())
        );
        assert_eq!(
            blocked_embed(
                ["https://youtube.com/", "https://tracker.example/p.gif"],
                &allow
            ),
            Some("tracker.example".into())
        );
    }

    #[test]
    fn the_allowlist_takes_hosts_only() {
        assert_eq!(
            domains(Some("Example.com\n*.bad.com, good.org.\n\n")),
            ["example.com", "good.org"]
        );
        assert_eq!(bad_domains("ok.com\n*.bad.com"), ["*.bad.com"]);
        // Split as `domains` splits them: spaces too.
        assert_eq!(domains(Some("a.com b.org")), ["a.com", "b.org"]);
        assert!(bad_domains("a.com b.org").is_empty());
        assert_eq!(domains(None).len(), EMBED_DOMAINS.len());
    }

    /// Minutes past what the clock can count used to end BACKCORD.
    #[test]
    fn a_permission_for_a_while_lasts_a_year_at_most() {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60);
        grant(Device::Microphone, u64::MAX);
        let left = grant_left(Device::Microphone).expect("allowed");
        assert!(left <= DAY * 365 && left > DAY * 364);
        assert_eq!(grant_left(Device::Camera), None, "only what was asked");
        assert!(grant_ends().is_some_and(|ends| ends > Instant::now() + DAY));
        grant(Device::Camera, 1);
        let ends = grant_ends().expect("the camera's comes first");
        assert!(ends <= Instant::now() + Duration::from_secs(60));
        revoke(Device::Camera);
        assert!(grant_ends().is_some_and(|ends| ends <= Instant::now()));
    }

    #[test]
    fn a_device_turned_off_is_refused_until_allowed_for_a_while() {
        let now = Instant::now();
        let mut permissions = Permissions::default();
        assert!(permissions.allows(Device::Camera, now));
        permissions.allowed = [false; 3];
        for device in Device::ALL {
            assert!(!permissions.allows(device, now));
        }
        assert_eq!(
            permissions.mic_refusal(true, now),
            Some(Device::Microphone.refused())
        );
        permissions.until[Device::Camera.at()] = Some(now + Duration::from_secs(60));
        assert!(permissions.allows(Device::Camera, now));
        assert!(permissions.take_ended(now).is_empty());
        let later = now + Duration::from_secs(61);
        assert!(!permissions.allows(Device::Camera, later));
        assert_eq!(permissions.take_ended(later), [Device::Camera]);
        assert!(permissions.take_ended(later).is_empty());
    }

    #[test]
    fn the_microphone_can_be_blocked_outside_calls_only() {
        let now = Instant::now();
        let permissions = Permissions {
            mic_outside_calls: true,
            ..Permissions::default()
        };
        assert!(permissions.mic_refusal(false, now).is_some());
        assert_eq!(permissions.mic_refusal(true, now), None);
    }

    #[test]
    fn unsafe_links_are_refused() {
        for link in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ms-settings:privacy",
            "steam://run/10",
            "https://user:pass@example.com/",
            "https://exa\u{202E}mple.com",
            "no-scheme-here",
        ] {
            assert!(link_refusal(link, true).is_some(), "{link}");
        }
        for link in [
            "https://example.com/a?b#c",
            "http://example.com",
            "mailto:someone@example.com",
            "discord://-/channels/@me",
        ] {
            assert_eq!(link_refusal(link, true), None, "{link}");
        }
        // Off, other apps' links open; files and scripts still don't.
        assert_eq!(link_refusal("steam://run/10", false), None);
        assert!(link_refusal("file:///etc/passwd", false).is_some());
        assert!(link_refusal(r"C:\x.exe", false).is_some());
        assert!(link_refusal("JavaScript:alert(1)", false).is_some());
        for link in [
            "search-ms:query=invoice&crumb=location:\\\\evil.example\\share",
            "MS-MSDT:/id PCWDiagnostic",
            "shell:startup",
        ] {
            assert!(link_refusal(link, false).is_some(), "{link}");
        }
    }
}
