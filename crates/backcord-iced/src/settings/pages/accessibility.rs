//! Accessibility, as Discord's page: reduced motion and high contrast
//! (the system's own choice until one is made), saturation, Color-blind mode,
//! the easy-reading font, where role colours show, the space between groups of messages and in the lists, the text's size and
//! the zoom, links always underlined, marks on the switches, and new
//! messages read to a screen reader. What each does is `crate::access`'s,
//! the last one `crate::timeline::keys`'s.

use backcord_iced_kit::i18n::tr;
use iced::{Element, widget::column};

use super::{ANIMATES, Pref, pref};
use crate::{
    access,
    app::Message,
    controls::{Kind, action, choices, slider},
    ctx::{Cx, Pref as Shown, Request},
    form,
    settings::Page,
};

#[derive(Clone, Copy, Debug)]
pub enum Setting {
    /// Reduced motion and high contrast, by their place in [`FOLLOWED`].
    Motion(usize),
    Contrast(usize),
    /// Percent, and whether the slider was let go.
    Saturation(u32, bool),
    RoleColours(usize),
    /// By its place in `access::GROUP_GAPS`.
    GroupSpace(usize),
    /// By its place in `access::list_choice`'s and `notice_choice`'s.
    ListSpace(usize),
    /// By its place in `access::areas_choice`'s.
    TouchAreas(usize),
    NoticeTime(usize),
    UnderlineLinks(bool),
    SwitchMarks(bool),
    ColourBlind(bool),
    EasyFont(bool),
    ReadNewMessages(bool),
    /// Notifications' "Read notifications aloud", and "Recent conversations
    /// in the taskbar's menu".
    SpeakNotifications(bool),
    TaskbarPlaces(bool),
    /// Its "Warn before a Boost ends".
    BoostEnding(bool),
}

/// A choice the system makes until it's made here.
const FOLLOWED: [&str; 3] = ["Automatic", "On", "Off"];

fn place(chosen: Option<bool>) -> usize {
    match chosen {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

fn chosen(place: usize) -> Option<bool> {
    match place {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn change(setting: Setting) -> Message {
    pref(Pref::Access(setting))
}

pub(super) fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let mut shown: Vec<Shown> = Vec::new();
    match setting {
        Setting::Motion(place) => {
            prefs.reduce_motion = chosen(place);
            let kept = prefs.reduce_motion;
            cx.keep("reduce_motion", kept);
        }
        Setting::Contrast(place) => {
            prefs.high_contrast = chosen(place);
            let kept = prefs.high_contrast;
            cx.keep("high_contrast", kept);
            shown.push(Shown::Theme);
        }
        Setting::Saturation(value, done) => {
            let percent = value.min(100) as u8;
            prefs.saturation = Some(percent);
            if done {
                cx.keep("saturation", percent);
                shown.extend([Shown::Theme, Shown::Rows, Shown::Roster]);
            } else {
                shown.push(Shown::ThemeMoves);
            }
        }
        Setting::RoleColours(place) => {
            let kept = place.min(2) as u8;
            prefs.role_colours = kept;
            cx.keep("role_colours", kept);
            shown.extend([Shown::Rows, Shown::Roster, Shown::Lists]);
        }
        Setting::GroupSpace(place) => {
            let kept = place.min(access::GROUP_GAPS.len() - 1) as u8;
            prefs.group_space = Some(kept);
            cx.keep("group_space", kept);
            shown.push(Shown::Rows);
        }
        Setting::ListSpace(place) => {
            let kept = place.min(access::LIST_ROOM.len() - 1) as u8;
            prefs.list_space = Some(kept);
            cx.keep("list_space", kept);
            shown.extend([Shown::Roster, Shown::Lists]);
        }
        Setting::TouchAreas(place) => {
            let kept = place.min(2) as u8;
            prefs.touch_areas = Some(kept);
            cx.keep("touch_areas", kept);
        }
        Setting::NoticeTime(place) => {
            let kept = place.min(3) as u8;
            prefs.notice_time = Some(kept);
            cx.keep("notice_time", kept);
        }
        Setting::SpeakNotifications(on) => {
            prefs.speak_notifications = on;
            cx.keep("speak_notifications", on);
        }
        Setting::TaskbarPlaces(on) => {
            prefs.taskbar_places = Some(on);
            cx.keep("taskbar_places", on);
        }
        Setting::BoostEnding(on) => {
            prefs.boost_ending = Some(on);
            cx.keep("boost_ending", on);
        }
        Setting::UnderlineLinks(on) => {
            prefs.underline_links = Some(on);
            cx.keep("underline_links", on);
            shown.push(Shown::Rows);
        }
        Setting::SwitchMarks(on) => {
            prefs.switch_marks = Some(on);
            cx.keep("switch_marks", on);
        }
        Setting::ColourBlind(on) => {
            prefs.colour_blind = Some(on);
            cx.keep("colour_blind", on);
            shown.extend([Shown::Theme, Shown::Rows, Shown::Roster, Shown::Lists]);
        }
        Setting::EasyFont(on) => {
            prefs.easy_font = Some(on);
            cx.keep("easy_font", on);
            shown.extend([Shown::Theme, Shown::Rows, Shown::Roster, Shown::Lists]);
        }
        Setting::ReadNewMessages(on) => {
            prefs.read_new_messages = on;
            cx.keep("read_new_messages", on);
        }
    }
    access::apply(&cx.layout.prefs);
    for each in shown {
        cx.request(Request::Changed(each));
    }
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn accessibility_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let followed = FOLLOWED.map(tr);
        let animate = ANIMATES
            .iter()
            .position(|kind| *kind == prefs.animate)
            .unwrap_or(0);
        let saturation = |value, done| change(Setting::Saturation(value, done));
        let zoom = |label: &'a str, step: backcord_core::zoom::Step| -> Element<'a, Message> {
            action(
                theme,
                label,
                Kind::Plain,
                Some(Message::Shell(crate::shell::Event::ZoomStep(step))),
            )
            .small()
            .into()
        };
        let underline = prefs.underline_links == Some(true);
        let marks = prefs.switch_marks == Some(true);
        form::page([
            form::title(theme, tr("Accessibility")),
            form::group([
                form::heading(theme, tr("REDUCED MOTION")),
                choices(theme, &followed, place(prefs.reduce_motion), |place| {
                    change(Setting::Motion(place))
                }),
                form::note(
                    theme,
                    tr(
                        "Popups, panels and scrolling show at once, with no animation. Automatic follows Windows' Animation effects; On also stops moving pictures.",
                    ),
                ),
            ]),
            form::group([
                form::heading(theme, tr("PLAY GIFS, EMOJI AND STICKERS")),
                choices(
                    theme,
                    &[
                        tr("While BACKCORD is focused"),
                        tr("Always"),
                        tr("Never"),
                        tr("Only the message under the pointer"),
                    ],
                    animate,
                    |index| pref(Pref::Animate(index)),
                ),
            ]),
            form::group([
                form::heading(theme, tr("HIGH CONTRAST")),
                choices(theme, &followed, place(prefs.high_contrast), |place| {
                    change(Setting::Contrast(place))
                }),
                form::note(
                    theme,
                    tr(
                        "Text in plain white or black, and lines and edges easier to see, over the theme you chose. Automatic turns it on with a Windows contrast theme.",
                    ),
                ),
            ]),
            column![
                slider(
                    tr("Saturation"),
                    u32::from(prefs.saturation.unwrap_or(100)),
                    100,
                    move |value| saturation(value, false),
                )
                .on_release(saturation(
                    u32::from(prefs.saturation.unwrap_or(100)),
                    true
                ))
                .typed(move |value| saturation(value, true))
                .view(theme),
                form::note(
                    theme,
                    tr("How strong the theme's and the roles' colours are. Pictures keep theirs."),
                ),
            ]
            .spacing(8)
            .into(),
            form::group([
                form::heading(theme, tr("ROLE COLORS")),
                choices(
                    theme,
                    &[
                        tr("In names"),
                        tr("Next to names"),
                        tr("Don't show"),
                    ],
                    usize::from(prefs.role_colours.min(2)),
                    |place| change(Setting::RoleColours(place)),
                ),
                form::note(
                    theme,
                    tr("In the chat, the member list and voice channels."),
                ),
            ]),
            form::rule(theme),
            self.flip(
                tr("Always underline links"),
                tr("Links in messages are underlined all the time, not only under the pointer."),
                underline,
                |on| Pref::Access(Setting::UnderlineLinks(on)),
            ),
            self.flip(
                tr("Show marks on switches"),
                tr("A line on each switch that's on and a ring on each that's off, to tell them apart without their colour."),
                marks,
                |on| Pref::Access(Setting::SwitchMarks(on)),
            ),
            self.flip(
                tr("Color-blind mode"),
                tr("Online, Idle, Do Not Disturb and lines of code added or removed take colours that differ with any kind of colour blindness, and a status written as a dot takes its shape."),
                prefs.colour_blind == Some(true),
                |on| Pref::Access(Setting::ColourBlind(on)),
            ),
            self.flip(
                tr("Easy-reading font"),
                tr("The window's text in Open Sans, with open letters that are hard to mix up. It comes with BACKCORD; the Terminal theme keeps its own font."),
                prefs.easy_font == Some(true),
                |on| Pref::Access(Setting::EasyFont(on)),
            ),
            self.flip(
                tr("Read new messages to a screen reader"),
                tr("While Narrator, NVDA or JAWS runs and the window is in front, it says each message that comes into the open conversation, after what it's saying. Your own, muted conversations and people you blocked are left out."),
                prefs.read_new_messages,
                |on| Pref::Access(Setting::ReadNewMessages(on)),
            ),
            form::rule(theme),
            form::group([
                form::heading(theme, tr("TEXT SIZE")),
                choices(
                    theme,
                    &[tr("Small"), tr("Default"), tr("Large")],
                    prefs.text_size.unwrap_or(1).clamp(0, 2) as usize,
                    |index| pref(Pref::TextSize(index)),
                ),
            ]),
            form::group([
                form::heading(theme, tr("SPACE BETWEEN MESSAGE GROUPS")),
                choices(
                    theme,
                    &[tr("Tight"), tr("Default"), tr("Roomy")],
                    access::group_choice(prefs),
                    |place| change(Setting::GroupSpace(place)),
                ),
            ]),
            form::group([
                form::heading(theme, tr("LIST DENSITY")),
                choices(
                    theme,
                    &[tr("Tight"), tr("Default"), tr("Roomy"), tr("Touch")],
                    access::list_choice(prefs),
                    |place| change(Setting::ListSpace(place)),
                ),
                form::note(theme, tr("The rows of channels, direct messages and members.")),
            ]),
            form::group([
                form::heading(theme, tr("BIGGER CLICK AREAS")),
                choices(
                    theme,
                    &[tr("Off"), tr("For touch"), tr("Touch and mouse")],
                    access::areas_choice(prefs),
                    |place| change(Setting::TouchAreas(place)),
                ),
                form::note(
                    theme,
                    tr("A press just beside a small button presses it, never one that deletes or leaves. On a touch screen a tap also works wherever the mouse does, holding a finger opens the menu and moving it scrolls. Nothing looks different. It works in BACKCORD's main window; the windows a video goes in alone stay as they are."),
                ),
            ]),
            form::group([
                form::heading(theme, tr("ZOOM LEVEL")),
                form::buttons([
                    zoom(tr("Zoom out"), backcord_core::zoom::Step::Out),
                    zoom(tr("Reset"), backcord_core::zoom::Step::Reset),
                    zoom(tr("Zoom in"), backcord_core::zoom::Step::In),
                    action(
                        theme,
                        tr("Automatic"),
                        Kind::Plain,
                        self.cx
                            .layout
                            .zoom
                            .is_some()
                            .then_some(Message::Shell(crate::shell::Event::ZoomAutomatic)),
                    )
                    .small()
                    .into(),
                ]),
                form::note(
                    theme,
                    tr("The whole window, larger or smaller. Ctrl and +, - or 0 do the same anywhere. Until you change it, it follows Windows' Text size; Automatic goes back to that."),
                ),
            ]),
            self.page_reset(crate::settings::Section::Accessibility),
        ])
    }
}
