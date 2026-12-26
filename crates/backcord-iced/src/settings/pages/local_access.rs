//! Advanced's Local access: what of BACKCORD listens on this computer for
//! other programs, the programs and pages connected to Discord's local RPC
//! server now, each with Disconnect, those let send game invites, and the
//! Activities let use this account, each with Remove.

use backcord_core::backcord_discord::rpc_access;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::{Pref, outside_services_page, outside_window_page, pref, tool_plugins};
use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    layout::Prefs,
    settings::Page,
};

impl<'a> Page<'a> {
    pub(super) fn local_access(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut parts = vec![
            form::heading(theme, tr("LOCAL ACCESS")),
            form::note(
                theme,
                tr(
                    "What listens on this computer for other programs, and who is connected to it now. Each is turned on or off where its name says.",
                ),
            ),
        ];
        let open = listening(prefs);
        if open.is_empty() {
            parts.push(form::note(theme, tr("Nothing is listening.")));
        }
        for line in open {
            parts.push(text(line).size(14).color(theme.text).into());
        }
        for client in rpc_access::clients() {
            let name = match client.page {
                Some(page) => format!("{} ({page})", client.name),
                None => client.name,
            };
            parts.push(form::beside(
                text(name).size(14).color(theme.text),
                action(
                    theme,
                    tr("Disconnect"),
                    Kind::Plain,
                    Some(pref(Pref::DisconnectProgram(client.id))),
                )
                .small(),
            ));
        }
        if !prefs.rpc_inviters.is_empty() {
            parts.push(form::note(
                theme,
                tr("These may send game invites from your account:"),
            ));
        }
        for (id, name) in &prefs.rpc_inviters {
            parts.push(form::beside(
                text(name.as_str()).size(14).color(theme.text),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Plain,
                    Some(pref(Pref::ForgetInviter(id.clone()))),
                )
                .small(),
            ));
        }
        let account = format!("{}/", backcord_core::backcord_discord::plugin_feed::me());
        let activities: Vec<_> = prefs
            .activity_grants
            .iter()
            .filter(|(key, _)| key.starts_with(&account))
            .collect();
        if !activities.is_empty() {
            parts.push(form::note(
                theme,
                tr("These Activities may use your account without asking:"),
            ));
        }
        for (key, grant) in activities {
            parts.push(form::beside(
                text(grant.name.as_str()).size(14).color(theme.text),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Plain,
                    Some(pref(Pref::ForgetActivity(key.clone()))),
                )
                .small(),
            ));
        }
        form::group(parts)
    }
}

/// A line for each server that listens while its plug-in is on.
fn listening(prefs: &Prefs) -> Vec<String> {
    let mut open = Vec::new();
    if let Some(port) = rpc_access::web_port() {
        let address = format!("127.0.0.1:{port}");
        open.push(format!("{}: {address}", tr("Games and apps")));
    }
    let mut plugin = |name: &str, address: String| open.push(format!("{}: {address}", t(name)));
    if outside_services_page::is_on(prefs, outside_services_page::OutsideServices::Mcp) {
        let port = crate::outside_services::mcp_port(prefs);
        plugin(
            outside_services_page::OutsideServices::Mcp.name(),
            format!("127.0.0.1:{port}"),
        );
    }
    if tool_plugins::is_on(prefs, tool_plugins::Tool::Socket) {
        let port = tool_plugins::port(prefs, "socket_port", tool_plugins::SOCKET_PORT);
        plugin(
            tool_plugins::Tool::Socket.name(),
            format!("127.0.0.1:{port}"),
        );
    }
    if outside_window_page::is_on(prefs, outside_window_page::OutsideWindow::IrcBridge) {
        plugin(
            outside_window_page::OutsideWindow::IrcBridge.name(),
            t(backcord_core::irc_bridge::status()),
        );
    }
    if let Some(share) = backcord_core::browser_share::get() {
        let port = share.port;
        plugin(
            super::web_extras_page::WebExtras::BrowserShare.name(),
            t(format!("port {port}, to your network while you share")),
        );
    }
    open
}
