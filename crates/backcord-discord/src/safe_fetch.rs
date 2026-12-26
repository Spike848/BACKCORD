//! Requests to addresses strangers choose: a link in a message, a picture
//! Unlock Embeds shows, a song's preview, what any of them redirects to.
//! They carry no cookie, token or account, go through Security's proxy and
//! encrypted DNS (`net::configure`), and reach only the internet: an
//! address, a name or a redirect that leads to this computer or the local
//! network, where a router or another program could take the request for
//! this person's own, is refused.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, OnceLock},
    time::Duration,
};

use reqwest::{Client, ClientBuilder, redirect::Policy};
use url::{Host, Url};

/// What's said of an address on this computer or the local network.
pub const LOCAL: &str = "That address is on this computer or the local network.";

/// The most redirects [`files`] follows.
const REDIRECTS: usize = 5;

/// Whether `address` is out on the internet: not this computer, the local
/// network, link-local, multicast, reserved or documentation ranges.
pub fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(v6) => {
            let parts = v6.segments();
            // An IPv4 address inside, which the request may end at: mapped,
            // the old "compatible" form (`::a.b.c.d`), a network with IPv6
            // alone reaching IPv4 sites through NAT64, or 6to4.
            let inside = if v6.to_ipv4_mapped().is_some()
                || parts[..6] == [0, 0, 0, 0, 0, 0]
                || parts[..6] == [0x0064, 0xff9b, 0, 0, 0, 0]
            {
                Some((parts[6], parts[7]))
            } else if parts[0] == 0x2002 {
                Some((parts[1], parts[2]))
            } else {
                None
            };
            if let Some((high, low)) = inside {
                let [a, b] = high.to_be_bytes();
                let [c, d] = low.to_be_bytes();
                return public(IpAddr::from([a, b, c, d]));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (parts[0] & 0xfe00) == 0xfc00
                || (parts[0] & 0xffc0) == 0xfe80
                || (parts[0] & 0xffc0) == 0xfec0
                // Teredo: a tunnel to someone's computer, never a site's.
                || (parts[0] == 0x2001 && parts[1] == 0)
                || (parts[0] == 0x2001 && parts[1] == 0x0db8)
                || (parts[0] == 0x0064 && parts[1] == 0xff9b))
        }
    }
}

/// A web address's host as browsers look it up: lower case, letters outside
/// ASCII in their `xn--` form, which no other name can pass for. None for
/// an address without one.
pub fn ascii_host(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(str::to_owned)
}

/// What the log says of a picture's or a file's address: its host and what
/// it is, never the address itself. An attachment's is signed, so whoever
/// reads the log could open it, and an embed's names the page it came from.
pub fn logged(address: &str) -> String {
    /// Discord's CDN's folders.
    const KINDS: [&str; 20] = [
        "app-assets",
        "app-icons",
        "assets",
        "attachments",
        "avatar-decoration-presets",
        "avatars",
        "badge-icons",
        "banners",
        "channel-icons",
        "clan-badges",
        "discovery-splashes",
        "embed",
        "emojis",
        "ephemeral-attachments",
        "external",
        "guilds",
        "icons",
        "role-icons",
        "splashes",
        "stickers",
    ];
    let Some(url) = Url::parse(address)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
    else {
        return "no web address".to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    let discords = ["discordapp.com", "discordapp.net", "discord.com"]
        .iter()
        .any(|own| host == *own || host.strip_suffix(own).is_some_and(|sub| sub.ends_with('.')));
    let folder = url.path_segments().and_then(|mut parts| parts.next());
    let kind = KINDS
        .into_iter()
        .find(|kind| discords && folder == Some(*kind))
        .unwrap_or("other");
    format!("{host} ({kind})")
}

/// Whether `url` may be asked for, as far as it says itself: its host is a
/// name, or an address on the internet. Where a name leads is looked at as
/// it's looked up.
pub fn public_url(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => public(address.into()),
        Some(Host::Ipv6(address)) => public(address.into()),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name != "localhost" && !name.ends_with(".localhost")
        }
        None => false,
    }
}

/// Whether `name` is the proxy's own host, set in Security or by the
/// system's variables: it may well be on this computer.
fn proxy_host(name: &str) -> bool {
    let system = [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .into_iter()
    .filter_map(|variable| std::env::var(variable).ok());
    crate::net::proxy()
        .into_iter()
        .chain(system)
        .any(|address| is_host_of(name, &address))
}

/// Whether `name` is the host of the proxy at `address`, written with its
/// scheme or without.
fn is_host_of(name: &str, address: &str) -> bool {
    if address.contains("://") {
        crate::net::is_host_of(address, name)
    } else {
        crate::net::is_host_of(&format!("http://{}", address.trim()), name)
    }
}

/// Where `host` leads out on the internet, looked up as the rest of BACKCORD
/// does (Security's encrypted DNS, when set): none of its addresses on this
/// computer or the local network.
pub async fn lookup(host: &str) -> std::io::Result<Vec<IpAddr>> {
    let mut found = crate::net::resolve(host).await?;
    found.retain(|address| public(*address));
    Ok(found)
}

/// Looks names up as the rest of BACKCORD does, keeping only addresses on
/// the internet, so a name that leads home reaches nothing. The connection
/// goes to the addresses looked at: a second answer can't differ.
struct Public;

impl reqwest::dns::Resolve for Public {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let mut found = crate::net::resolve(&host).await?;
            if !proxy_host(&host) {
                found.retain(|address| public(*address));
            }
            if found.is_empty() {
                return Err(LOCAL.into());
            }
            let addresses: reqwest::dns::Addrs =
                Box::new(found.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addresses)
        })
    }
}

/// A client's builder for such requests, following up to `redirects`. The
/// first address is the caller's to check with [`public_url`].
pub fn builder(redirects: usize) -> ClientBuilder {
    // It can be made before any other request has chosen rustls' provider.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    crate::net::configure(Client::builder())
        .dns_resolver(Arc::new(Public))
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() > redirects {
                attempt.error("too many redirects")
            } else if crate::net::leaves_https(attempt.previous().last(), attempt.url()) {
                attempt.error("a redirect from HTTPS to HTTP")
            } else if public_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error(LOCAL)
            }
        }))
}

/// The client small files are asked for with: over HTTPS alone, also where
/// a redirect leads, so nobody on the way can change them.
pub(crate) fn files() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            builder(REDIRECTS)
                .user_agent("BACKCORD")
                .timeout(Duration::from_secs(30))
                .https_only(true)
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| "BACKCORD couldn't make its web client.".to_owned())
}

/// `address` as one [`files`] may ask for; why not, in words for the
/// person, when it isn't HTTPS or isn't on the internet.
pub(crate) fn checked(address: &str) -> Result<Url, String> {
    let url = Url::parse(address).map_err(|_| "That isn't a web address.".to_owned())?;
    if url.scheme() != "https" {
        return Err("Only https:// addresses are taken.".into());
    }
    if !public_url(&url) {
        return Err(LOCAL.into());
    }
    Ok(url)
}

/// What the site at `address`, which must be HTTPS, answers.
pub async fn ask(address: &str) -> Result<reqwest::Response, String> {
    files()?
        .get(checked(address)?)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plug-in's host that leads home gives it no address to reach.
    #[tokio::test]
    async fn a_lookup_leaves_out_this_computer_and_its_network() {
        for home in ["127.0.0.1", "[::1]", "192.168.1.1", "169.254.169.254"] {
            assert!(lookup(home).await.unwrap().is_empty(), "{home}");
        }
        let out: IpAddr = "140.82.112.6".parse().unwrap();
        assert_eq!(lookup("140.82.112.6").await.unwrap(), [out]);
    }

    #[test]
    fn only_the_internet_is_public() {
        for private in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "64:ff9b::10.0.0.1",
            "64:ff9b:1::1",
            "::10.0.0.1",
            "::127.0.0.1",
            "2002:7f00:1::1",
            "2002:c0a8:101::1",
            "2001:0:4136:e378:8000:63bf:3f57:fefe",
        ] {
            assert!(!public(private.parse().unwrap()), "{private}");
        }
        for out in [
            "140.82.112.6",
            "2606:4700::1111",
            "::ffff:140.82.112.6",
            "64:ff9b::140.82.112.6",
            "2002:8c52:7006::1",
            "2001:4860:4860::8888",
        ] {
            assert!(public(out.parse().unwrap()), "{out}");
        }
    }

    #[test]
    fn the_log_has_an_addresss_host_and_kind_alone() {
        for (address, said) in [
            (
                "https://cdn.discordapp.com/attachments/1/2/secret.png?ex=a&is=b&hm=c",
                "cdn.discordapp.com (attachments)",
            ),
            (
                "https://images-ext-1.discordapp.net/external/h4sh/https/private.example/a.png",
                "images-ext-1.discordapp.net (external)",
            ),
            (
                "https://me:pass@files.example/attachments/x?key=1#y",
                "files.example (other)",
            ),
            ("file:///home/me/face.png", "no web address"),
            ("", "no web address"),
        ] {
            assert_eq!(logged(address), said);
        }
    }

    #[test]
    fn an_address_that_leads_home_is_refused_however_written() {
        for home in [
            "https://127.0.0.1/a.png",
            "https://2130706433/a.png",
            "https://0x7f.1/a.png",
            "https://[::1]:8443/a.png",
            "https://[::ffff:192.168.1.1]/a.png",
            "https://192.168.1.1/a.png",
            "https://localhost/a.png",
            "https://LOCALHOST./a.png",
            "https://x.localhost/a.png",
        ] {
            assert!(!public_url(&Url::parse(home).unwrap()), "{home}");
        }
        for out in ["https://example.com/a.png", "https://1.1.1.1/"] {
            assert!(public_url(&Url::parse(out).unwrap()), "{out}");
        }
        assert_eq!(checked("https://127.0.0.1/").unwrap_err(), LOCAL);
        assert!(checked("http://example.com/").is_err());
        assert!(checked("https://example.com/").is_ok());
    }

    #[test]
    fn the_proxys_own_host_is_known_with_a_scheme_or_without() {
        assert!(is_host_of("proxy.lan", "http://me:pass@proxy.lan:8080"));
        assert!(is_host_of("Localhost", "localhost:3128"));
        assert!(!is_host_of("router.lan", "socks5h://proxy.lan:1080"));
        assert!(!is_host_of("router.lan", ""));
    }

    #[test]
    fn a_name_that_leads_to_this_computer_reaches_nothing() {
        use reqwest::dns::Resolve;
        let looked = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(Public.resolve("localhost".parse().unwrap()));
        assert!(looked.is_err());
    }
}
