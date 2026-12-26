//! How BACKCORD connects as it starts: through VLESS Tunnel's Xray or
//! Security's proxy when either is on, and never around one that can't be
//! used. Then nothing connects at all, and a banner (`banners.rs`, on the
//! sign-in screen too) says why, with Retry, which starts BACKCORD again, and
//! Connect directly, which does so without the proxy or tunnel for that run
//! alone (`--connect-directly`). The state is `backcord_core::discord`'s.
//!
//! The tunnel's door has its address before Xray opens it, so it's set as
//! the proxy at once and the window comes up; until the door is open, on a
//! thread of its own, what would connect waits (`net::hold_for_tunnel`).

use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use backcord_core::{
    backcord_discord::net::{self, Held},
    discord,
    vless_tunnel::{self, Opening},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::system_tools_page::{self, SystemTools},
};

/// What the banner says after why, while nothing connects.
pub const CLOSED: &str = "BACKCORD stays offline, so your network doesn't see it reach Discord.";
/// What it says while the tunnel takes a while to open.
pub const OPENING: &str = "VLESS Tunnel is starting. BACKCORD connects once it's ready.";
/// How long it takes before the banner says so: most starts are faster.
const SLOW: Duration = Duration::from_secs(1);
/// What it says in a run that connects directly.
pub const DIRECT: &str = "Your proxy or tunnel is off until BACKCORD restarts.";

#[derive(Clone, Debug)]
pub enum Event {
    /// The tunnel's door is open, or why it isn't.
    Opened(Result<(), String>),
    /// It has been opening for [`SLOW`]: the banner says so.
    Slow,
    /// Start again, trying the proxy or tunnel once more.
    Retry,
    /// Start again without it, for that run.
    Direct,
    /// Show the captcha that waits in the browser, around the proxy.
    ShowCaptcha,
    /// Leave it closed.
    LeaveCaptcha,
}

/// A captcha that has no window here waits to be let into the browser, which
/// doesn't go through the proxy.
pub const ASKS: &str = "This captcha would open in your browser, which doesn't go through BACKCORD's proxy or tunnel: your network would see it.";

/// The page of the captcha [`ASKS`] is about.
static CAPTCHA: Mutex<Option<String>> = Mutex::new(None);

/// Whether the captcha at `page` may open in the browser: always while
/// BACKCORD connects straight; with a proxy or tunnel on, only once the
/// person was asked, by the banner's button or by opening the same one again.
pub fn browser_may_show(page: &str) -> bool {
    let mut waiting = CAPTCHA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let may = may_show(discord::proxied(), waiting.as_deref(), page);
    *waiting = (!may).then(|| page.to_owned());
    drop(waiting);
    if !may {
        // The banner can be under the dialog that asked for the captcha.
        crate::browser::refuse(format!("{} {}", tr(ASKS), tr("Open it again to allow it.")));
    }
    may
}

fn may_show(proxied: bool, asked: Option<&str>, page: &str) -> bool {
    !proxied || asked == Some(page)
}

/// Whether a captcha waits to be let into the browser.
pub fn asks() -> bool {
    CAPTCHA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
}

/// The proxy and encrypted DNS Security had as BACKCORD started.
static STARTED: Mutex<(Option<String>, Option<String>)> = Mutex::new((None, None));

/// Whether Security's proxy or encrypted DNS changed since the start, which
/// they take effect at.
pub fn changed(prefs: &Prefs) -> bool {
    *STARTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        != crate::settings::network(prefs)
}

/// As the window opens, before anything connects: starts VLESS Tunnel's Xray
/// and sets the way to Discord. A chat window goes the way of the BACKCORD
/// that opened it, and an account's own window does while its settings, kept
/// apart, have no proxy or tunnel on. The preview connects to nothing. What's
/// held connects once [`Way::go`] says so.
pub fn begin(root: &Path, prefs: &mut Prefs, preview: bool) -> Way {
    let (proxy, dns) = crate::settings::network(prefs);
    *STARTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = (proxy.clone(), dns.clone());
    let (tunnel, copied) = crate::system_tools::start(root, prefs);
    let mut way = Way {
        opening: None,
        copied,
    };
    let account_window =
        std::env::var_os(backcord_core::backcord_discord::token::WINDOW_ACCOUNT).is_some();
    if crate::chatwin::is_child() || (account_window && !wanted(prefs)) {
        match discord::network_from_env() {
            Some(true) => return way,
            Some(false) => {
                discord::close_network(tr("The proxy or tunnel isn't working.").to_owned());
                return way;
            }
            None if crate::chatwin::is_child() => {
                discord::set_network(None, dns);
                return way;
            }
            None => {}
        }
    }
    let proxy_on = prefs.proxy_on.unwrap_or(false);
    let door = tunnel
        .as_ref()
        .map(|tunnel| tunnel.as_ref().map(Opening::proxy).map_err(Clone::clone));
    match route(proxy_on, proxy, door, discord::direct()) {
        Ok(proxy) => {
            // Held before its address is set, so nothing asks at it early.
            if let Some(Ok(opening)) = tunnel {
                way.opening = Some((opening, net::hold_for_tunnel()));
            }
            discord::set_network(proxy, dns);
        }
        Err(why) => {
            discord::set_network(None, dns);
            if !preview {
                discord::close_network(why);
            }
        }
    }
    way
}

/// The way to Discord as [`begin`] set it.
#[must_use = "what connects waits for go"]
pub struct Way {
    /// VLESS Tunnel, to open, and what holds the network for it.
    opening: Option<(Opening, Held)>,
    /// Startup Integrity Check's copy being made.
    copied: Task<Message>,
}

impl Way {
    /// Whether VLESS Tunnel is still to open.
    pub fn opens(&self) -> bool {
        self.opening.is_some()
    }

    /// The settings connections go by are all in place: what waited for them
    /// connects, at once or when the tunnel opens.
    pub fn go(self, root: &Path, preview: bool) -> Task<Message> {
        let Some((opening, held)) = self.opening else {
            net::release();
            return self.copied;
        };
        *lock(&SINCE) = Some(Instant::now());
        let root = root.to_owned();
        let (done, opened) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-tunnel".into())
            .spawn(move || {
                let opened = opening.open(&root);
                if let Err(error) = &opened
                    && !preview
                {
                    discord::close_network(failed(error));
                }
                // What waited goes through it, or nowhere.
                net::release();
                drop(held);
                drop(done.send(opened));
            });
        // Without its thread, `held` is dropped, which closes the network.
        if let Err(error) = spawned {
            discord::close_network(failed(&error.to_string()));
        }
        Task::batch([
            self.copied,
            Task::perform(opened, |opened| {
                Message::Tunnel(Event::Opened(
                    opened.unwrap_or_else(|error| Err(error.to_string())),
                ))
            }),
            crate::after(SLOW, Message::Tunnel(Event::Slow)),
        ])
    }
}

/// When the tunnel began to open.
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(of: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the tunnel is still opening, and has been for a while.
pub fn slow() -> bool {
    net::opening() && lock(&SINCE).is_some_and(|since| since.elapsed() >= SLOW)
}

/// As BACKCORD ends: a tunnel still opening is given up, and what waits for
/// it ends rather than keep BACKCORD from closing.
pub fn give_up() {
    if net::opening() {
        net::block();
        net::release();
        vless_tunnel::stop();
    }
}

fn failed(error: &str) -> String {
    t(format!("VLESS Tunnel didn't start: {error}."))
}

/// Whether a proxy or VLESS Tunnel is on.
fn wanted(prefs: &Prefs) -> bool {
    prefs.proxy_on.unwrap_or(false) || system_tools_page::is_on(prefs, SystemTools::VlessTunnel)
}

/// The proxy to connect through, or none for a straight connection; why not,
/// when the one that is on can't be used. `tunnel` is VLESS Tunnel's door, or
/// why it has none, when it's on: it goes before the proxy.
fn route(
    proxy_on: bool,
    proxy: Option<String>,
    tunnel: Option<Result<String, String>>,
    direct: bool,
) -> Result<Option<String>, String> {
    if direct {
        return Ok(None);
    }
    match tunnel {
        Some(Ok(door)) => Ok(Some(door)),
        Some(Err(error)) => Err(failed(&error)),
        None if proxy_on && proxy.is_none() => {
            Err(tr("The proxy is on, but its address can't be used.").to_owned())
        }
        None => Ok(proxy),
    }
}

/// What the banner says, and whether nothing connects; none when BACKCORD
/// connects as its settings have it.
pub fn notice(prefs: &Prefs) -> Option<(String, bool)> {
    if let Some(why) = discord::network_closed() {
        return Some((format!("{why} {}", tr(CLOSED)), true));
    }
    (discord::direct() && wanted(prefs)).then(|| (tr(DIRECT).to_owned(), false))
}

/// Whether [`notice`] has something to say.
pub fn shows(prefs: &Prefs) -> bool {
    asks() || slow() || discord::network_closed().is_some() || (discord::direct() && wanted(prefs))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    if let Event::Opened(opened) = &event {
        crate::system_tools::tunnel_opened(&mut app.layout.prefs, opened);
        // They waited for it, as what they run may go through it.
        crate::developer_tools::start(
            app.client.root(),
            &app.layout.prefs,
            app.client.state().preview,
        );
        return app.sync();
    }
    if matches!(event, Event::Slow) {
        return app.sync();
    }
    if matches!(event, Event::ShowCaptcha | Event::LeaveCaptcha) {
        let page = CAPTCHA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(page) = page.filter(|_| matches!(event, Event::ShowCaptcha)) {
            crate::browser::open(&page);
        }
        return app.sync();
    }
    if crate::chatwin::is_child() {
        return Task::none();
    }
    discord::restart_directly(matches!(event, Event::Direct));
    // Safe Mode goes on: this isn't its way out.
    backcord_core::sysplus_safe::restart_in(backcord_core::sysplus_safe::active());
    app.update(Message::Shell(crate::shell::Event::Restart))
}

#[cfg(test)]
mod tests {
    use super::{may_show, route};

    #[test]
    fn a_captcha_goes_around_the_proxy_only_when_let() {
        let page = "http://127.0.0.1:5000/captcha/a";
        assert!(may_show(false, None, page));
        assert!(!may_show(true, None, page), "asked first");
        assert!(may_show(true, Some(page), page), "opened again");
        assert!(!may_show(
            true,
            Some("http://127.0.0.1:5000/captcha/b"),
            page
        ));
    }

    #[test]
    fn a_proxy_or_tunnel_that_is_on_is_never_gone_around() {
        let proxy = || Some("socks5://127.0.0.1:1080".to_owned());
        let door = || Some("socks5h://me:secret@127.0.0.1:2000".to_owned());
        assert_eq!(route(false, None, None, false), Ok(None));
        assert_eq!(route(true, proxy(), None, false), Ok(proxy()));
        assert_eq!(route(true, proxy(), door().map(Ok), false), Ok(door()));
        assert!(route(true, None, None, false).is_err(), "no usable address");
        let failed = || Some(Err("no xray".to_owned()));
        assert!(route(false, None, failed(), false).is_err());
        assert!(
            route(true, proxy(), failed(), false).is_err(),
            "not the proxy in its place"
        );
        assert_eq!(route(true, proxy(), failed(), true), Ok(None), "asked for");
    }
}
