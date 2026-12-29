//! Advanced: starting at sign-in, the tray, more windows, Developer Mode,
//! the pictures kept on disk, what takes space (`storage.rs`), the folders and the settings' backup; and
//! Performance's tweaks: the GPU for drawing and for streams, Game Mode,
//! memory, moving pictures, effects and glass.

use iced::{Element, widget::text};

use super::Pref;
use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{Kind, action},
    form::{self, switch},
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
        ]);
        parts.extend([
            self.flip(
                backcord_iced_kit::i18n::tr("Detailed logs"),
                backcord_iced_kit::i18n::tr("BACKCORD's log file also keeps its debug lines, which help find a problem. Other libraries' stay out, as they can hold tokens or messages."),
                self.cx.layout.prefs.detailed_logs.unwrap_or(false),
                Pref::DetailedLogs,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Developer Mode"),
                backcord_iced_kit::i18n::tr("Menus offer Copy ID for servers, channels and people, which helps when you write apps that use the Discord API."),
                self.cx.layout.developer_mode,
                Pref::DeveloperMode,
            ),
            self.local_access(),
            self.media_cache(),
            self.storage(),
            self.app_icon(),
            self.folders(),
            crate::settings::backup::view(
                theme,
                &self.s.backup,
                self.flip(
                    backcord_iced_kit::i18n::tr("Copy the settings every day"),
                    backcord_iced_kit::i18n::tr("BACKCORD copies its settings into its own folder once a day, when they changed, and keeps the last 7 copies, so you can go back to one. Passwords, keys and App Lock are never in them."),
                    prefs.settings_copies.unwrap_or(true),
                    Pref::SettingsCopies,
                ),
            ),
            self.settings_sync(),
            text(backcord_iced_kit::i18n::tr("Icons from Solar by 480 Design (CC BY 4.0), many of them adapted, and from Lucide (ISC)."))
                .size(12)
                .color(theme.muted)
                .into(),
        ]);
        if self.linked() {
            parts.push(self.discord_connection());
        }
        parts.extend(self.homed_plugins(crate::settings::Section::Advanced));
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
        let mut parts = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("PICTURE CACHE")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Avatars, emoji, stickers and previews are kept on disk, so they show at once. A quarter of the space is the thumbnails' alone, so large previews never push them out; past it, the least lately shown go.",
                ),
            ),
            form::buttons(sizes),
            form::beside(text(taken).size(14).color(theme.text), clear),
        ];
        parts.extend(self.picture_place());
        parts.push(
            self.flip(
                backcord_iced_kit::i18n::tr("Smaller pictures on disk"),
                backcord_iced_kit::i18n::tr("Previews of PNG pictures in chats come compressed like the others, so they take less space and download sooner; the text in a screenshot gets a little softer. Opened, a picture is as sharp as before. It counts for messages loaded from now on."),
                self.cx.layout.prefs.smaller_previews.unwrap_or(false),
                Pref::SmallerPreviews,
            ),
        );
        form::group(parts)
    }

    /// Folders: BACKCORD's data, cache and (on Windows) logs, each opened in
    /// the file manager, as Discord's Folders.
    /// Custom App Icon: the picture chosen, Choose a Picture, and back to
    /// BACKCORD's logo, each from the next start.
    fn app_icon(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let chosen = self
            .cx
            .layout
            .prefs
            .custom_icon
            .as_deref()
            .and_then(|path| std::path::Path::new(path).file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let mut buttons = vec![
            action(
                theme,
                backcord_iced_kit::i18n::tr("Choose a Picture"),
                Kind::Plain,
                Some(Message::Settings(Event::PickAppIcon)),
            )
            .small()
            .into(),
        ];
        if chosen.is_some() {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Use BACKCORD's Icon"),
                    Kind::Plain,
                    Some(Message::Settings(Event::Pref(Pref::CustomIcon(None)))),
                )
                .small()
                .into(),
            );
        }
        let about = match chosen {
            Some(name) => backcord_iced_kit::i18n::t(format!(
                "The window, the taskbar and the tray show {name} from BACKCORD's next start."
            )),
            None => backcord_iced_kit::i18n::tr("Show a picture of yours in place of BACKCORD's logo on the window, the taskbar and the tray, from BACKCORD's next start.").to_owned(),
        };
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("APP ICON")),
            text(about)
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
            form::buttons(buttons),
        ])
    }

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
        // Portable mode: the data folder beside the program.
        let portable = backcord_core::portable_directory();
        let running_portable =
            portable.is_some() && portable.as_deref() == backcord_core::data_root();
        let usual = backcord_core::data_root().is_none_or(backcord_core::is_usual_folder);
        let (about, offered) = portable_mode(portable.is_some(), running_portable, usual);
        let make = offered.then(|| {
            action(
                theme,
                backcord_iced_kit::i18n::tr(crate::updates::restart_label(
                    self.cx.state,
                    "Make Portable and Restart",
                    "Leave the call, make portable and restart",
                )),
                Kind::Plain,
                Some(Message::Settings(Event::Pref(Pref::MakePortable))),
            )
            .small()
            .into()
        });
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("FOLDERS")),
            form::buttons(buttons),
            form::heading(theme, backcord_iced_kit::i18n::tr("PORTABLE MODE")),
            text(about)
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
            form::buttons(make),
        ])
    }

    /// Settings' Performance: the GPU, BACKCORD in the background, moving
    /// pictures, effects and glass, each on or off where they cost.
    pub(in crate::settings) fn performance_tweaks(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let animate = super::ANIMATES
            .iter()
            .position(|kind| *kind == prefs.animate)
            .unwrap_or(0);
        let mut parts = vec![form::heading(theme, tr("GRAPHICS"))];
        parts.extend([
                self.flip(
                    backcord_iced_kit::i18n::tr("Render with the GPU"),
                    backcord_iced_kit::i18n::tr("Hardware acceleration. Off, BACKCORD draws on the processor, which uses about half the memory."),
                    prefs.gpu_rendering.unwrap_or(true),
                    Pref::GpuRendering,
                ),
                self.flip(
                    backcord_iced_kit::i18n::tr("Prefer the power-saving GPU"),
                    backcord_iced_kit::i18n::tr("On a computer with two graphics cards, BACKCORD draws on the integrated one, which uses less power, from its next start. Off, it takes the fastest."),
                    crate::graphics::low_power(prefs),
                    Pref::GpuLowPower,
                ),
        ]);
        parts.push(self.drawing_row());
        parts.extend(self.restart_row());
        parts.extend([
                self.flip(
                    backcord_iced_kit::i18n::tr("Encode streams with the GPU"),
                    backcord_iced_kit::i18n::tr("Screen sharing uses the graphics card's video encoder, which takes almost no processor time and looks better at low bitrates. Off, or without one, BACKCORD encodes on the processor."),
                    self.cx.layout.voice.gpu_encoding.unwrap_or(true),
                    Pref::GpuEncoding,
                ),
        ]);
        // Only Windows' decoders so far (the core's `decode/gpu.rs`).
        if cfg!(windows) {
            parts.push(self.flip(
                tr("Decode streams with the GPU"),
                tr("Streams you watch, calls with several cameras and large videos in messages use the graphics card's video decoder when they're in H264, H265 or AV1, from the next one you open. When it can't, BACKCORD decodes on the processor. Until you choose, BACKCORD turns this on by itself once your card has passed a short check."),
                self.cx.layout.voice.decodes_on_gpu(),
                Pref::GpuDecoding,
            ));
        }
        parts.extend([
            form::rule(theme),
            form::heading(theme, tr("BACKCORD IN THE BACKGROUND")),
            self.flip(
                backcord_iced_kit::i18n::tr("Enable Game Mode"),
                backcord_iced_kit::i18n::tr("Reduce BACKCORD's CPU and GPU usage while a game is running: while BACKCORD isn't in front, moving pictures show fewer frames and the window redraws less often."),
                prefs.game_mode.unwrap_or(true),
                Pref::GameMode,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Trim memory when away"),
                backcord_iced_kit::i18n::tr("After five minutes nobody uses BACKCORD, it hands the memory it isn't using back to the system. Coming back may take a moment longer."),
                prefs.trim_memory.unwrap_or(false),
                Pref::TrimMemory,
            ),
            form::rule(theme),
            form::heading(theme, tr("DATA AND BATTERY")),
            self.flip(
                tr("Data Saver"),
                tr("Pictures in messages come smaller, GIFs as a still until you click them, and videos when you click them, as always. Nothing is fetched before it shows, and cameras in calls are asked for at 360p at most. Streams come as their streamer sends them, and the GIF picker still moves. Your other settings stay as they are, and count again once this is off."),
                prefs.data_saver.unwrap_or(false),
                Pref::DataSaver,
            ),
            form::note(theme, downloaded(crate::data_use::shown())),
        ]);
        // Only Windows tells BACKCORD of the battery so far (`src/power.rs`).
        if cfg!(any(windows, test)) {
            parts.push(self.flip(
                tr("Battery mode"),
                tr("While your computer runs on its battery, or Windows' Energy saver is on, these show fewer frames a second: flames, snow, confetti, glows, flowing names, typing dots, Audio Scope, Cursor Buddy, games' pictures, what shows while something loads, small moving pictures such as avatars and emoji, and moving backgrounds. Nothing stops moving. Scrolling, menus, larger GIFs, videos, streams, playback bars and a call's ring keep every frame. Plugged in, it changes nothing."),
                prefs.battery_mode.unwrap_or(false),
                Pref::BatteryMode,
            ));
        }
        parts.extend([
            form::rule(theme),
            form::heading(theme, tr("MOVING PICTURES AND EFFECTS")),
            crate::controls::choices(
                theme,
                &[
                    tr("While BACKCORD is focused"),
                    tr("Always"),
                    tr("Never"),
                    tr("Only the message under the pointer"),
                ],
                animate,
                |index| super::pref(Pref::Animate(index)),
            ),
            form::note(theme, tr("When GIFs, animated emoji and stickers play: Never or Only the message under the pointer draw the least.")),
            self.flip(
                tr("Reduce motion"),
                tr("Popups, Settings, panels and scrolling show at once, with no animation. It goes before Phoenix animations."),
                prefs.reduce_motion == Some(true),
                Pref::ReduceMotion,
            ),
            self.flip(
                tr("Show link previews"),
                tr("Cards for links, videos and bots under messages. Linked pictures still show."),
                prefs.link_previews.unwrap_or(true),
                Pref::LinkPreviews,
            ),
            self.flip(
                tr("Flaming buttons"),
                tr("The buttons of the call and of your account burn in pixel-art flames, drawn again every frame while they play."),
                prefs.flaming_buttons.unwrap_or(false),
                Pref::FlamingButtons,
            ),
            self.flip(
                tr("Snowfall"),
                tr("Snow falls over the window, drawn again every frame."),
                prefs.snowfall.unwrap_or(false),
                Pref::Snowfall,
            ),
            self.flip(
                tr("Cursor Buddy"),
                tr("A little friend that follows the pointer, drawn again as it moves."),
                prefs.cursor_buddy.unwrap_or(false),
                Pref::CursorBuddy,
            ),
            form::rule(theme),
            form::heading(theme, tr("GLASS AND BLUR")),
            switch(
                tr("Blur effects"),
                crate::backdrop::blur_on(prefs),
                Some(crate::backdrop::blur_effects(!crate::backdrop::blur_on(prefs))),
            )
            .description(tr("Frosted glass under menus, profile cards and, over a background of your own, the window's panels. Each is blurred once as it opens; off, nothing is taken or blurred. Their sliders are in Themes."))
            .view(self.cx.look),
        ]);
        parts
    }

    /// What draws the window now: the graphics card and what it's driven
    /// through, or the processor, and why when the setting doesn't say it.
    /// Turned off by a GPU that failed, Try the GPU again turns it on.
    fn drawing_row(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let said = |text: &std::sync::Mutex<String>| {
            text.lock().map(|text| text.clone()).unwrap_or_default()
        };
        let failed = prefs.gpu_failures.is_some();
        let words = if crate::renderer::gpu() {
            let presents = said(&iced_wgpu::PRESENTS);
            drawing_with(
                &said(&iced_wgpu::ADAPTER),
                presents.split(' ').next().unwrap_or_default(),
            )
        } else if failed {
            backcord_iced_kit::i18n::tr(
                "Drawing on the processor: the graphics card didn't work last time. BACKCORD's log says why.",
            )
            .to_owned()
        } else {
            backcord_iced_kit::i18n::tr("Drawing on the processor.").to_owned()
        };
        let note = form::note(theme, words);
        if !failed || prefs.gpu_rendering != Some(false) {
            return note;
        }
        let again = action(
            theme,
            backcord_iced_kit::i18n::tr("Try the GPU again"),
            Kind::Plain,
            Some(Message::Settings(Event::Pref(Pref::GpuRendering(true)))),
        )
        .small();
        form::beside(note, again)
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
            backcord_iced_kit::i18n::tr(crate::updates::restart_backcord(self.cx.state)),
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

/// That `adapter` draws, through `backend` as wgpu names it.
fn drawing_with(adapter: &str, backend: &str) -> String {
    let backend = match backend {
        "Dx12" => "Direct3D 12",
        "Gl" => "OpenGL",
        other => other,
    };
    if adapter.is_empty() || backend.is_empty() {
        return backcord_iced_kit::i18n::tr("Drawing with the graphics card.").to_owned();
    }
    backcord_iced_kit::i18n::t(format!("Drawing with {adapter} through {backend}."))
}

/// What Data Saver's line says was downloaded, this session and this month.
fn downloaded((session, month): (u64, u64)) -> String {
    let (session, month) = (size_text(session), size_text(month));
    backcord_iced_kit::i18n::t(format!(
        "Downloaded about {session} since BACKCORD started and {month} this month, counted on this computer only."
    ))
}

/// `bytes` as Settings shows a size: "40 KB", "512 MB", "1.5 GB".
pub(super) fn size_text(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    if bytes >= 1024 * MB {
        let tenths = bytes * 10 / (1024 * MB);
        if tenths.is_multiple_of(10) {
            format!("{} GB", tenths / 10)
        } else {
            format!("{}.{} GB", tenths / 10, tenths % 10)
        }
    } else if (1..MB).contains(&bytes) {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{} MB", bytes.div_ceil(MB))
    }
}

/// What Portable Mode says, and whether it offers Make Portable: with the
/// portable folder `made` or not, BACKCORD `running` on it or not, and on a
/// `usual` data folder or one of its own, as an account's own window is.
fn portable_mode(made: bool, running: bool, usual: bool) -> (&'static str, bool) {
    let about = if running {
        backcord_iced_kit::i18n::tr(
            "BACKCORD is portable: its data is in the BACKCORD-data folder beside the program, so it runs from a USB stick. Delete that folder to go back to AppData. A login can't move to another PC: it stays in the credential store of the one where you signed in, as do the keys that open the passwords and texts BACKCORD encrypts. On another PC, sign in and type those again.",
        )
    } else if !usual {
        backcord_iced_kit::i18n::tr(
            "This window has a data folder of its own, so BACKCORD can't be made portable from here. Do it from BACKCORD's usual window.",
        )
    } else if made {
        backcord_iced_kit::i18n::tr("BACKCORD becomes portable from its next start.")
    } else {
        backcord_iced_kit::i18n::tr(
            "Keep BACKCORD's data in a BACKCORD-data folder beside the program instead of AppData, to carry it on a USB stick. Your settings are copied there and BACKCORD restarts to use them; logins stay in Windows' credential store, so on another PC you sign in again.",
        )
    };
    (about, usual && !made)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_window_on_a_folder_of_its_own_doesnt_offer_make_portable() {
        let offered = |made, running, usual| super::portable_mode(made, running, usual).1;
        assert!(offered(false, false, true));
        assert!(!offered(false, false, false), "an account's own window");
        assert!(!offered(true, false, true) && !offered(true, true, true));
        let about = |usual| super::portable_mode(false, false, usual).0;
        assert_ne!(about(false), about(true), "it says why");
    }

    #[test]
    fn sizes_read_as_settings_shows_them() {
        assert_eq!(super::size_text(0), "0 MB");
        assert_eq!(super::size_text(1), "1 KB");
        assert_eq!(super::size_text(300 * 1024), "300 KB");
        assert_eq!(super::size_text(1024 * 1024), "1 MB");
        assert_eq!(super::size_text(512 * 1024 * 1024), "512 MB");
        assert_eq!(super::size_text(1024 * 1024 * 1024), "1 GB");
        assert_eq!(super::size_text(1536 * 1024 * 1024), "1.5 GB");
    }

    #[test]
    fn what_was_downloaded_is_said_for_the_session_and_the_month() {
        assert_eq!(
            super::downloaded((3 * 1024 * 1024, 1536 * 1024 * 1024)),
            "Downloaded about 3 MB since BACKCORD started and 1.5 GB this month, counted on this computer only."
        );
    }

    #[test]
    fn the_graphics_card_drawing_is_named() {
        assert_eq!(
            super::drawing_with("Some Card 4", "Dx12"),
            "Drawing with Some Card 4 through Direct3D 12."
        );
        assert_eq!(
            super::drawing_with("", ""),
            "Drawing with the graphics card."
        );
    }
}
