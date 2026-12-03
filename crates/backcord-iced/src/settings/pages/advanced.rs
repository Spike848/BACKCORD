//! Advanced: starting at sign-in, the tray, more windows,
//! the GPU for drawing and for streams, Developer Mode, the pictures
//! kept on disk, the folders and the settings' backup.

use iced::{Element, widget::text};

use super::Pref;
use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{Kind, action},
    form::{self},
    pictures::Icon,
};

impl<'a> Page<'a> {
    pub(in crate::settings) fn advanced_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut parts = vec![form::title(theme, backcord_iced_kit::i18n::tr("Advanced"))];
        let platform = self.s.platform;
        if let Some(start) = platform.autostart {
            parts.push(self.flip(
                backcord_iced_kit::i18n::tr("Start when you sign in"),
                backcord_iced_kit::i18n::tr("BACKCORD starts in the system tray when you sign in to your computer, so messages and calls reach you."),
                start,
                Pref::StartOnSignIn,
            ));
        }
        let tray = self.cx.tray;
        parts.extend([
            self.flip(
                backcord_iced_kit::i18n::tr("Close to tray"),
                if tray {
                    backcord_iced_kit::i18n::tr("Closing the window keeps BACKCORD running in the system tray, with any call. Quit from the tray icon's menu.")
                } else {
                    backcord_iced_kit::i18n::tr("No system tray is running, so closing the window quits BACKCORD.")
                },
                prefs.close_to_tray.unwrap_or(true),
                Pref::CloseToTray,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Allow multiple windows"),
                backcord_iced_kit::i18n::tr("Starting BACKCORD while it runs opens another BACKCORD, with its own window and tray icon. Off, it brings the open window forward."),
                prefs.multiple_windows,
                Pref::MultipleWindows,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Allow discord.com to open links in BACKCORD"),
                backcord_iced_kit::i18n::tr("Open in app on discord.com's invites, templates and channels opens them here, through BACKCORD's local server, as it opens Discord's app. Games and apps on this computer reach it either way."),
                prefs.discord_pages.unwrap_or(true),
                Pref::DiscordPages,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Enable Game Mode"),
                backcord_iced_kit::i18n::tr("Reduce BACKCORD's CPU and GPU usage while a game is running: while BACKCORD isn't in front, animations hold still and the window redraws less often."),
                prefs.game_mode.unwrap_or(true),
                Pref::GameMode,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Render with the GPU"),
                backcord_iced_kit::i18n::tr("Hardware acceleration. Off, BACKCORD draws on the processor, which uses about half the memory."),
                prefs.gpu_rendering.unwrap_or(true),
                Pref::GpuRendering,
            ),
        ]);
        parts.extend(self.restart_row());
        parts.extend([
            self.flip(
                backcord_iced_kit::i18n::tr("Encode streams with the GPU"),
                backcord_iced_kit::i18n::tr("Screen sharing uses the graphics card's video encoder, which takes almost no processor time and looks better at low bitrates. Off, or without one, BACKCORD encodes on the processor."),
                self.cx.layout.voice.gpu_encoding.unwrap_or(true),
                Pref::GpuEncoding,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Developer Mode"),
                backcord_iced_kit::i18n::tr("Menus offer Copy ID for servers, channels and people, which helps when you write apps that use the Discord API."),
                self.cx.layout.developer_mode,
                Pref::DeveloperMode,
            ),
            self.media_cache(),
            self.folders(),
            crate::settings::backup::view(theme, &self.s.backup),
            text(backcord_iced_kit::i18n::tr("Icons from Solar by 480 Design (CC BY 4.0), many of them adapted, and from Lucide (ISC)."))
                .size(12)
                .color(theme.faint)
                .into(),
        ]);
        form::page(parts)
    }

    /// The pictures kept on disk: what they take, how much they may (a
    /// quarter of it the thumbnails'), and Clear.
    fn media_cache(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let usage = backcord_core::media_cache::usage();
        let budget = backcord_core::media_cache::budget();
        let sizes = backcord_core::media_cache::BUDGETS.map(|bytes| {
            action(
                theme,
                size_text(bytes),
                if bytes == budget {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                Some(Message::Settings(Event::Pref(Pref::MediaBudget(bytes)))),
            )
            .small()
            .into()
        });
        let taken = backcord_iced_kit::i18n::t(format!(
            "{} in {} files",
            size_text(usage.bytes + usage.legacy_bytes),
            usage.files
        ));
        let clear = action(
            theme,
            backcord_iced_kit::i18n::tr("Clear cache"),
            Kind::Danger,
            (usage.bytes + usage.legacy_bytes > 0)
                .then_some(Message::Settings(Event::Pref(Pref::ClearMedia))),
        )
        .small();
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("PICTURE CACHE")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Avatars, emoji, stickers and previews are kept on disk, so they show at once. A quarter of the space is the thumbnails' alone, so large previews never push them out; past it, the least lately shown go.",
                ),
            ),
            form::buttons(sizes),
            form::beside(text(taken).size(14).color(theme.text), clear),
        ])
    }

    /// Folders: BACKCORD's data, cache and (on Windows) logs, each opened in
    /// the file manager, as Discord's Folders.
    fn folders(self) -> Element<'a, Message> {
        use crate::settings::Folder;
        let theme = self.cx.look.theme;
        let mut folders = vec![
            (
                Folder::Data,
                backcord_iced_kit::i18n::tr("Open data folder"),
            ),
            (
                Folder::Cache,
                backcord_iced_kit::i18n::tr("Open cache folder"),
            ),
        ];
        if cfg!(windows) {
            folders.push((
                Folder::Logs,
                backcord_iced_kit::i18n::tr("Open logs folder"),
            ));
        }
        let buttons = folders.into_iter().map(|(folder, label)| {
            action(
                theme,
                label,
                Kind::Plain,
                Some(Message::Settings(Event::OpenFolder(folder))),
            )
            .small()
            .into()
        });
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("FOLDERS")),
            form::buttons(buttons),
        ])
    }

    /// While the GPU setting differs from what draws now: when it takes
    /// effect, and Restart BACKCORD. The renderer is chosen once as BACKCORD
    /// starts (`graphics::plan`).
    fn restart_row(self) -> Option<Element<'a, Message>> {
        let gpu = self.cx.layout.prefs.gpu_rendering.unwrap_or(true);
        if gpu == crate::renderer::gpu() {
            return None;
        }
        let theme = self.cx.look.theme;
        let words = if gpu {
            backcord_iced_kit::i18n::tr(
                "BACKCORD switches to the GPU when it restarts. Restarting leaves any call.",
            )
        } else {
            backcord_iced_kit::i18n::tr(
                "BACKCORD switches to the processor when it restarts. Restarting leaves any call.",
            )
        };
        let ink = crate::theme::rgb(theme.text);
        let restart = action(
            theme,
            backcord_iced_kit::i18n::tr("Restart BACKCORD"),
            Kind::Plain,
            Some(Message::Settings(Event::Restart)),
        )
        .icon(self.cx.look.icon(Icon::Refresh, 18, ink));
        Some(form::beside(
            text(words).size(14).color(theme.text),
            restart,
        ))
    }
}

/// `bytes` as Settings shows a size: "512 MB", "1.5 GB".
fn size_text(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    if bytes >= 1024 * MB {
        let tenths = bytes * 10 / (1024 * MB);
        if tenths.is_multiple_of(10) {
            format!("{} GB", tenths / 10)
        } else {
            format!("{}.{} GB", tenths / 10, tenths % 10)
        }
    } else {
        format!("{} MB", bytes.div_ceil(MB))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_read_as_settings_shows_them() {
        assert_eq!(super::size_text(0), "0 MB");
        assert_eq!(super::size_text(1), "1 MB");
        assert_eq!(super::size_text(512 * 1024 * 1024), "512 MB");
        assert_eq!(super::size_text(1024 * 1024 * 1024), "1 GB");
        assert_eq!(super::size_text(1536 * 1024 * 1024), "1.5 GB");
    }
}
