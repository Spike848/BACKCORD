//! Security: a proxy every connection to Discord goes through, and encrypted
//! DNS (DNS over HTTPS) for looking its servers up, which take effect when
//! BACKCORD starts; the protections that act at once (`backcord_core::security`);
//! and, at its foot, Advanced protection (`hardening.rs`).

use iced::{Element, widget::text};

use super::{Pref, pref};
use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{Kind, action, choices},
    form,
    layout::Prefs,
    pictures::Icon,
};

/// The proxy's field.
pub const PROXY_FIELD: &str = "security-proxy";
/// Anon.li Drop's API key field.
pub const ANONLI_FIELD: &str = "security-anonli-key";
/// The field for a DNS server of one's own.
pub const DNS_FIELD: &str = "security-dns";

/// The encrypted DNS servers offered, after the system's own lookups, and
/// their JSON APIs; the last choice is a server of one's own.
pub const DNS: [(&str, &str); 3] = [
    ("Cloudflare", "https://1.1.1.1/dns-query"),
    ("Google", "https://8.8.8.8/resolve"),
    ("Quad9", "https://9.9.9.9:5053/dns-query"),
];
const CUSTOM: usize = DNS.len() + 1;

/// The proxy and the encrypted DNS server `prefs` ask for, as
/// `backcord_core::discord::set_network` takes them.
pub fn network(prefs: &Prefs) -> (Option<String>, Option<String>) {
    let proxy = prefs
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|proxy| {
            prefs.proxy_on.unwrap_or(false) && backcord_core::discord::valid_proxy(proxy)
        })
        .map(str::to_owned);
    let dns = match prefs.dns.unwrap_or(0) {
        0 => None,
        CUSTOM => prefs
            .dns_custom
            .as_deref()
            .map(str::trim)
            .filter(|server| server.starts_with("https://"))
            .map(str::to_owned),
        index => DNS.get(index - 1).map(|(_, server)| (*server).to_owned()),
    };
    (proxy, dns)
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn security_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let proxy_on = prefs.proxy_on.unwrap_or(false);
        let proxy = prefs.proxy.as_deref().unwrap_or_default();
        let ink = crate::theme::rgb(theme.text);
        let mut parts = vec![
            form::title(theme, tr("Security")),
            self.flip(
                tr("Use a proxy"),
                tr("Messages, pictures and the connection to Discord go through it. A call's sound and video go straight to Discord's voice servers: proxies don't carry them."),
                proxy_on,
                Pref::ProxyOn,
            ),
        ];
        if proxy_on {
            let mut group = vec![
                form::heading(theme, tr("PROXY ADDRESS")),
                form::field(theme, PROXY_FIELD, "socks5://127.0.0.1:1080", proxy)
                    .on_input(|address| pref(Pref::Proxy(address)))
                    .into(),
            ];
            if !proxy.trim().is_empty() && !backcord_core::discord::valid_proxy(proxy) {
                group.push(
                    form::error(theme, tr("Write it as socks5://, http:// or https://, then the host and the port, such as socks5://127.0.0.1:1080.")).into(),
                );
            } else {
                group.push(form::note(
                    theme,
                    tr("SOCKS5, HTTP or HTTPS. A name and password go before the host: socks5://name:password@host:port."),
                ));
            }
            parts.push(form::group(group));
        }
        let dns = prefs.dns.unwrap_or(0).min(CUSTOM);
        let mut names = vec![tr("System")];
        names.extend(DNS.iter().map(|(name, _)| *name));
        names.push(tr("Custom"));
        let mut group = vec![
            form::heading(theme, tr("ENCRYPTED DNS")),
            choices(theme, &names, dns, |index| pref(Pref::Dns(index))),
            form::note(
                theme,
                tr(
                    "Discord's servers are looked up over HTTPS, so your network and your provider don't see or change which ones. System uses your computer's own lookups.",
                ),
            ),
            form::note(
                theme,
                tr(
                    "Activities, captchas and videos shown in a web page, and Video Download, still use your computer's own lookups. With a proxy set here, the web pages go through it instead.",
                ),
            ),
        ];
        if dns == CUSTOM {
            let custom = prefs.dns_custom.as_deref().unwrap_or_default();
            group.push(
                form::field(theme, DNS_FIELD, "https://dns.example/dns-query", custom)
                    .on_input(|server| pref(Pref::DnsCustom(server)))
                    .into(),
            );
            if !custom.trim().is_empty() && !custom.trim().starts_with("https://") {
                group.push(
                    form::error(
                        theme,
                        tr("A DNS over HTTPS server's address starts with https://."),
                    )
                    .into(),
                );
            } else {
                group.push(form::note(
                    theme,
                    tr("Its JSON API, as Cloudflare and Google answer it."),
                ));
            }
        }
        parts.push(form::group(group));
        parts.push(form::heading(theme, tr("PROTECTIONS")));
        parts.push(self.flip(
            tr("Invisible Characters"),
            tr("Removes zero-width and hidden characters, which can mark who wrote a text, from what you send and edit. Emoji made of several keep theirs."),
            prefs.invisible_chars.unwrap_or(false),
            Pref::InvisibleChars,
        ));
        parts.push(self.flip(
            tr("OpSec Autocorrect"),
            tr("What you send is written the same tidy way: missing accents and apostrophes, common typos, repeated punctuation, extra spaces and sentence capitals are fixed, so your writing habits say less about you. Links, mentions, emoji and code stay as they are."),
            prefs.opsec.unwrap_or(false),
            Pref::Opsec,
        ));
        parts.push(self.flip(
            tr("Clean Delete"),
            tr("Before one of your messages is deleted, it's edited to a dot, so other clients that log deleted messages keep the dot rather than what you wrote. Discord's own records are unchanged."),
            prefs.clean_delete.unwrap_or(true),
            Pref::CleanDelete,
        ));
        parts.push(self.flip(
            tr("Suspicious Files"),
            tr("Marks in red the attachments that are programs, are named to look like another file, or hide characters in their name. Only names are checked, never what's inside."),
            prefs.suspicious_files.unwrap_or(true),
            Pref::SuspiciousFiles,
        ));
        parts.push(self.flip(
            tr("Scam Links"),
            tr("Warns under a message when its links go to a site the Discord AntiScam list names as a scam. The list is downloaded from GitHub and read again twice a day."),
            prefs.scam_links.unwrap_or(true),
            Pref::ScamLinks,
        ));
        parts.push(self.flip(
            tr("Encrypted Messages"),
            tr("Adds Encryption Password to the menus of chats and DMs. With the same password, people using BACKCORD read each other's messages, which Discord only sees encrypted (AES-256-GCM)."),
            prefs.encrypted_messages.unwrap_or(false),
            Pref::EncryptedMessages,
        ));
        parts.push(self.flip(
            tr("Encrypted Archives"),
            tr("Modify Attachment, from a waiting file's pencil, can pack the file in a ZIP encrypted with AES-256 and a password of yours. Discord and anyone without the password see only the archive."),
            prefs.encrypted_archives.unwrap_or(false),
            Pref::EncryptedArchives,
        ));
        parts.push(self.flip(
            tr("Private Bookmarks"),
            tr("Bookmark Message keeps the message on this computer only, encrypted, so Discord doesn't know what you saved. Reminders still go through Discord."),
            prefs.private_bookmarks.unwrap_or(false),
            Pref::PrivateBookmarks,
        ));
        parts.push(form::heading(theme, tr("FILES")));
        parts.push(self.flip(
            tr("Image Metadata"),
            tr("Before an image is sent, the camera, place (GPS), date and program it was made with are taken out of it. The picture itself isn't touched, and photos keep their rotation. One they can't be taken out of, such as a HEIC photo, isn't sent."),
            prefs.strip_metadata.unwrap_or(false),
            Pref::StripMetadata,
        ));
        parts.push(self.flip(
            tr("Anonymous File Names"),
            tr("Files you send go with a random name, keeping their extension, so the name says nothing about you or your computer."),
            prefs.anonymous_names.unwrap_or(false),
            Pref::AnonymousNames,
        ));
        parts.push(self.flip(
            tr("Anon.li Drop"),
            tr("The + in the composer offers Upload with Anon.li Drop: the file is encrypted on this computer and its link, with the key after #, goes in your message. Anon.li can't read it. Up to 250 GB."),
            prefs.anonli.unwrap_or(false),
            Pref::AnonLi,
        ));
        if prefs.anonli.unwrap_or(false) {
            let key = prefs.anonli_api_key.as_deref().unwrap_or_default();
            let mut group = vec![
                form::heading(theme, tr("ANON.LI API KEY")),
                form::field(theme, ANONLI_FIELD, "ak_…", key)
                    .secure(true)
                    .on_input(|key| pref(Pref::AnonLiKey(key)))
                    .into(),
            ];
            if !key.trim().is_empty() && !backcord_core::backcord_discord::anonli::valid_key(key) {
                group.push(form::error(theme, tr("An Anon.li API key starts with ak_.")).into());
            } else {
                group.push(form::note(theme, tr("Make one on anon.li, in Dashboard › Settings › Developer Access. It's kept in layout.json, and Settings Backup leaves it out.")));
            }
            group.push(form::heading(theme, tr("DROPS LAST")));
            // As anon.li's EXPIRY_DAYS.
            let names = [tr("1 day"), tr("3 days"), tr("7 days"), tr("30 days")];
            group.push(choices(
                theme,
                &names,
                prefs
                    .anonli_days
                    .unwrap_or(0)
                    .min(backcord_core::backcord_discord::anonli::EXPIRY_DAYS.len() - 1),
                |index| pref(Pref::AnonLiDays(index)),
            ));
            parts.push(form::group(group));
        }
        parts.push(form::heading(theme, tr("LOCK")));
        let locks = prefs.app_lock.unwrap_or(false);
        // With a password, turning it off asks for it below.
        let borrowed = crate::account_lock::borrows();
        let flipped = if borrowed {
            None
        } else if locks && prefs.app_lock_password_hash.is_some() {
            Some(crate::app_lock::message(crate::app_lock::Event::TurnOff))
        } else {
            Some(pref(Pref::AppLock(!locks)))
        };
        parts.push(
            form::switch(tr("App Lock"), locks, flipped)
                .description(if borrowed {
                    tr("This window locks and opens with BACKCORD's main window, by the same password. Set another below to give it an App Lock of its own.")
                } else {
                    tr("BACKCORD asks for a password when it starts and after a while without use. Locked, notifications only say a message came.")
                })
                .view(self.cx.look),
        );
        if prefs.app_lock.unwrap_or(false) {
            use crate::app_lock::{
                AFTER, AFTER_DEFAULT, CURRENT_FIELD, Event as Lock, NEW_FIELD, SHORTEST, message,
            };
            let typed = self.s.lock_password.as_str();
            let short = typed.chars().count() < SHORTEST;
            let has = prefs.app_lock_password_hash.is_some();
            let mut group = Vec::new();
            if has {
                group.push(form::heading(theme, tr("CURRENT PASSWORD")));
                group.push(
                    form::field(
                        theme,
                        CURRENT_FIELD,
                        tr("Current password"),
                        &self.s.lock_current,
                    )
                    .secure(true)
                    .on_input(|typed| message(Lock::CurrentPassword(typed)))
                    .on_submit(message(Lock::SetPassword))
                    .into(),
                );
                let asks = if borrowed {
                    tr("Write the main window's password to set this window's own.")
                } else {
                    tr("Write your current password to change it or to turn App Lock off.")
                };
                group.push(if self.s.lock_refused {
                    form::error(theme, asks).into()
                } else {
                    form::note(theme, asks)
                });
            }
            group.extend([
                form::heading(
                    theme,
                    if has && !borrowed {
                        tr("CHANGE PASSWORD")
                    } else {
                        tr("PASSWORD")
                    },
                ),
                form::beside(
                    form::field(theme, NEW_FIELD, tr("At least 8 characters"), typed)
                        .secure(true)
                        .on_input(|typed| message(Lock::NewPassword(typed)))
                        .on_submit(message(Lock::SetPassword)),
                    action(
                        theme,
                        tr("Set Password"),
                        Kind::Primary,
                        (!short).then(|| message(Lock::SetPassword)),
                    ),
                ),
            ]);
            if !has {
                group.push(
                    form::error(
                        theme,
                        tr("Set a password: until then BACKCORD doesn't lock."),
                    )
                    .into(),
                );
            } else if !borrowed {
                group.push(form::note(theme, tr("Your other accounts' windows lock and open with this one, unless they have an App Lock of their own.")));
                group.push(form::note(theme, tr("Kept only as a salted hash. If you forget it, remove app_lock_password_hash from layout.json to take the lock away.")));
                group.push(form::note(
                    theme,
                    tr(super::outside_window_page::WITH_APP_LOCK),
                ));
            }
            if !borrowed {
                group.push(form::heading(theme, tr("LOCK AFTER")));
                let names: Vec<&str> = AFTER.iter().map(|(name, _)| tr(name)).collect();
                group.push(choices(
                    theme,
                    &names,
                    prefs
                        .app_lock_after
                        .unwrap_or(AFTER_DEFAULT)
                        .min(AFTER.len() - 1),
                    |index| pref(Pref::AppLockAfter(index)),
                ));
                if cfg!(windows) {
                    group.push(form::note(
                        theme,
                        tr("Unless it's Never, BACKCORD also locks when Windows is locked or goes to sleep."),
                    ));
                }
            }
            if has {
                group.push(
                    action(
                        theme,
                        tr("Lock Now"),
                        Kind::Plain,
                        Some(message(Lock::LockNow)),
                    )
                    .icon(
                        self.cx
                            .look
                            .icon(Icon::Lock, 18, crate::theme::rgb(theme.text)),
                    )
                    .into(),
                );
            }
            parts.push(form::group(group));
        }
        if crate::tunnel::changed(prefs) {
            let restart = action(
                theme,
                tr(crate::updates::restart_backcord(self.cx.state)),
                Kind::Plain,
                Some(Message::Settings(Event::Restart)),
            )
            .icon(self.cx.look.icon(Icon::Refresh, 18, ink));
            parts.push(form::beside(
                text(tr("The new settings take effect when BACKCORD restarts. Restarting leaves any call."))
                    .size(14)
                    .color(theme.text),
                restart,
            ));
        }
        // Advanced protection (`hardening.rs`): its own groups, folding
        // apart from Security's, under one heading that folds them all.
        parts.push(form::heading(theme, tr("ADVANCED PROTECTION")));
        parts.push(form::page(crate::hardening::page(
            &self.s.hardening,
            self.cx,
        )));
        parts.extend(self.homed_plugins(crate::settings::Section::Security));
        form::page(parts)
    }
}
