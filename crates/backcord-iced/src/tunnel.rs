//! How BACKCORD connects as it starts: through VLESS Tunnel's Xray or
//! Security's proxy when either is on, and never around one that can't be
//! used. Then nothing connects at all, and a banner (`banners.rs`, on the
//! sign-in screen too) says why, with Retry, which starts BACKCORD again, and
//! Connect directly, which does so without the proxy or tunnel for that run
//! alone (`--connect-directly`). The state is `backcord_core::discord`'s.

use std::{path::Path, sync::Mutex};

use backcord_core::discord;
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::mq11_plugins::{self, Mq11},
};

/// What the banner says after why, while nothing connects.
pub const CLOSED: &str = "BACKCORD stays offline, so your network doesn't see it reach Discord.";
/// What it says in a run that connects directly.
pub const DIRECT: &str = "Your proxy or tunnel is off until BACKCORD restarts.";

#[derive(Clone, Copy, Debug)]
pub enum Event {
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
/// apart, have no proxy or tunnel on. The preview connects to nothing.
pub fn begin(root: &Path, prefs: &mut Prefs, preview: bool) {
    let (proxy, dns) = crate::settings::network(prefs);
    *STARTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = (proxy.clone(), dns.clone());
    let tunnel = crate::mq11::start(root, prefs);
    let account_window =
        std::env::var_os(backcord_core::backcord_discord::token::WINDOW_ACCOUNT).is_some();
    if crate::chatwin::is_child() || (account_window && !wanted(prefs)) {
        match discord::network_from_env() {
            Some(true) => return,
            Some(false) => {
                discord::close_network(tr("The proxy or tunnel isn't working.").to_owned());
                return;
            }
            None if crate::chatwin::is_child() => {
                discord::set_network(None, dns);
                return;
            }
            None => {}
        }
    }
    let proxy_on = prefs.proxy_on.unwrap_or(false);
    match way(proxy_on, proxy, tunnel, discord::direct()) {
        Ok(proxy) => discord::set_network(proxy, dns),
        Err(why) => {
            discord::set_network(None, dns);
            if !preview {
                discord::close_network(why);
            }
        }
    }
}

/// Whether a proxy or VLESS Tunnel is on.
fn wanted(prefs: &Prefs) -> bool {
    prefs.proxy_on.unwrap_or(false) || mq11_plugins::is_on(prefs, Mq11::VlessTunnel)
}

/// The proxy to connect through, or none for a straight connection; why not,
/// when the one that is on can't be used. `tunnel` is what VLESS Tunnel came
/// to, when it's on: it goes before the proxy.
fn way(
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
        Some(Err(error)) => Err(t(format!("VLESS Tunnel didn't start: {error}."))),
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
    asks() || discord::network_closed().is_some() || (discord::direct() && wanted(prefs))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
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
    use super::{may_show, way};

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
        assert_eq!(way(false, None, None, false), Ok(None));
        assert_eq!(way(true, proxy(), None, false), Ok(proxy()));
        assert_eq!(way(true, proxy(), door().map(Ok), false), Ok(door()));
        assert!(way(true, None, None, false).is_err(), "no usable address");
        let failed = || Some(Err("no xray".to_owned()));
        assert!(way(false, None, failed(), false).is_err());
        assert!(
            way(true, proxy(), failed(), false).is_err(),
            "not the proxy in its place"
        );
        assert_eq!(way(true, proxy(), failed(), true), Ok(None), "asked for");
    }
}
