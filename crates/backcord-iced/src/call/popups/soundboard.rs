//! The soundboard (`Soundboard`): the sounds of each server this
//! account may play, found by its search, which also lists the entrance
//! sounds to choose from.

use crate::widgets::scroll_view;
use backcord_core::emoji::table as emojis;
use backcord_core::voice::{self};
use iced::{
    Alignment, Color, Element, Length, Padding, Size, Task,
    advanced::Shell,
    keyboard::key::Named,
    mouse,
    widget::{Space, button, column, container, mouse_area, row, scrollable::AbsoluteOffset, text},
};

use crate::call::{Event, Popup};
use crate::{
    app::{App, Message},
    controls::{self},
    field,
    fonts::{BOLD, REGULAR},
    picker::kit::Way,
    pictures::Icon,
    sync::MARGIN,
    widgets::{At, Hooks, Hover, Inner, Pic, Rows, Stateless, Wrap},
};
use backcord_core::voice::TOP_SOUNDS;

pub(crate) const SOUNDBOARD_WIDTH: f32 = 372.0;
/// The call's soundboard's rail of servers, left of its sounds.
pub(crate) const BOARD_RAIL: f32 = 52.0;
/// A rail's icon.
const RAIL_ICON: f32 = 34.0;

pub(super) const SOUNDBOARD_TALLEST: f32 = 440.0;

/// The soundboard's search field, for the focus.
pub(crate) const BOARD_FIELD: &str = "soundboard-search";
/// The board's list of sounds.
const BOARD_LIST: &str = "soundboard-list";
/// The room the search takes under the title.
const SEARCH_ROOM: f32 = 44.0;

/// A soundboard row, and a sound's button in it.
pub(super) const SOUND_ROW: f32 = 42.0;

/// A sound's button on a board, two to a line, and the room over and under
/// each line; in it, the room around, its picture, the gap beside that and
/// its name's text: what a line's height is counted from.
const SOUND_CELL: f32 = (SOUNDBOARD_WIDTH - 20.0 - 6.0) / 2.0;
const LINE_PADDING: f32 = 3.0;
const SOUND_PADDING: f32 = 9.0;
const SOUND_SIDE: f32 = 10.0;
const SOUND_PICTURE: f32 = 18.0;
const SOUND_GAP: f32 = 8.0;
const SOUND_NAME: f32 = 14.0;

/// A group as a board lists it: those of its sounds the search matches.
pub(crate) struct Listed<'a> {
    pub group: &'a voice::SoundGroup,
    pub sounds: Vec<&'a voice::SoundChoice>,
}

/// The groups with a sound matching `query`, already folded by
/// [`voice::search_fold`] (each whole for an empty one), with those
/// sounds.
pub(crate) fn matching<'a>(groups: &'a [voice::SoundGroup], query: &str) -> Vec<Listed<'a>> {
    groups
        .iter()
        .filter_map(|group| {
            let sounds: Vec<_> = group
                .sounds
                .iter()
                .filter(|sound| sound.matches(query))
                .collect();
            (!sounds.is_empty()).then_some(Listed { group, sounds })
        })
        .collect()
}

/// The words of every sound the call offers, folded once for the search
/// rather than again for each thing drawn while something's typed.
#[derive(Default)]
struct Words {
    /// The sounds they're of. Held weakly, their place in memory goes to no
    /// others while these are kept.
    of: Option<std::sync::Weak<[voice::SoundGroup]>>,
    /// By group and sound, as the groups list them.
    words: Vec<Vec<Vec<String>>>,
}

thread_local! {
    static WORDS: std::cell::RefCell<Words> = std::cell::RefCell::default();
}

/// [`matching`], with the words kept from the last time these same sounds
/// were searched.
pub(crate) fn matching_kept<'a>(
    groups: &'a std::sync::Arc<[voice::SoundGroup]>,
    query: &str,
) -> Vec<Listed<'a>> {
    if query.is_empty() {
        return matching(groups, query);
    }
    WORDS.with_borrow_mut(|kept| {
        let of = std::sync::Arc::downgrade(groups);
        if !kept.of.as_ref().is_some_and(|last| last.ptr_eq(&of)) {
            kept.words = groups
                .iter()
                .map(|group| group.sounds.iter().map(voice::SoundChoice::words).collect())
                .collect();
            kept.of = Some(of);
        }
        groups
            .iter()
            .zip(&kept.words)
            .filter_map(|(group, words)| {
                let sounds: Vec<_> = group
                    .sounds
                    .iter()
                    .zip(words)
                    .filter(|(_, words)| words.iter().any(|word| word.contains(query)))
                    .map(|(sound, _)| sound)
                    .collect();
                (!sounds.is_empty()).then_some(Listed { group, sounds })
            })
            .collect()
    })
}

/// Lets the search's words go, as the soundboard closes.
pub(super) fn forget_words() {
    drop(WORDS.take());
}

/// What a board of sounds shows.
pub(crate) struct Board<'a> {
    pub title: &'a str,
    pub groups: Vec<Listed<'a>>,
    /// The sounds are still on their way.
    pub loading: bool,
    /// Why no sound can be chosen, while there is a reason.
    pub note: Option<&'a str>,
    /// Hearing a sound first and its star, under the pointer.
    pub extras: bool,
    /// The search field under the title, and what the board says when
    /// nothing matches.
    pub search: Option<(Element<'a, Message>, String)>,
    /// Beside the title.
    pub corner: Option<Element<'a, Message>>,
    /// How far down it's scrolled, and what a scroll says: only the rows
    /// near are built.
    pub scroll: f32,
    pub on_scroll: fn(f32) -> Message,
}

/// A line of a board: a group's name, or two sounds of it, or its last.
#[derive(Clone, Copy)]
struct Line<'a> {
    top: f32,
    height: f32,
    group: &'a voice::SoundGroup,
    /// The first one's place among all the sounds listed.
    place: usize,
    /// None for the group's name.
    sounds: [Option<&'a voice::SoundChoice>; 2],
}

impl Line<'_> {
    /// Whether it's in the `room` seen at `scroll`, or [`MARGIN`] beyond.
    fn near(&self, scroll: f32, room: f32) -> bool {
        self.top < scroll + room + MARGIN && self.top + self.height > scroll - MARGIN
    }

    fn has(&self, sound: Option<&str>) -> bool {
        sound.is_some_and(|id| self.sounds.iter().flatten().any(|sound| sound.id == id))
    }

    /// What tells it from the others: a sound may be in two groups.
    fn key(&self) -> String {
        let first = self.sounds[0].map_or("", |sound| sound.id.as_str());
        format!("{}/{first}", group_key(self.group))
    }
}

/// The lines `groups` take, two sounds to a line, each name whole over as
/// many lines of text as it needs; and how tall they are together.
fn lines<'a>(groups: &[Listed<'a>]) -> (Vec<Line<'a>>, f32) {
    let mut lines = Vec::new();
    let (mut top, mut place) = (0.0, 0);
    for listed in groups {
        let group = listed.group;
        lines.push(Line {
            top,
            height: SOUND_ROW,
            group,
            place,
            sounds: [None; 2],
        });
        top += SOUND_ROW;
        for pair in listed.sounds.chunks(2) {
            let words = pair
                .iter()
                .map(|sound| {
                    let picture = sound.picture.is_some() || emojis::get(&sound.emoji).is_some();
                    name_height(&sound.name, picture)
                })
                .fold(SOUND_PICTURE, f32::max);
            let height = words + 2.0 * (SOUND_PADDING + LINE_PADDING);
            lines.push(Line {
                top,
                height,
                group,
                place,
                sounds: [pair.first().copied(), pair.get(1).copied()],
            });
            top += height;
            place += pair.len();
        }
    }
    (lines, top)
}

/// The room a board's list has at most, under its title and its search.
fn board_room(searching: bool) -> f32 {
    (SOUNDBOARD_TALLEST - 80.0 - if searching { SEARCH_ROOM } else { 0.0 }).max(SOUND_ROW)
}

/// The most names whose heights are kept.
const NAMES: usize = 8192;

/// How tall a sound's name is in its button, beside a picture or not. Each
/// is shaped once at most, not by every view; a plain one whose letters fit
/// on one line, never. All are measured anew once the fonts change: another
/// face for the window's text, or a fallback that came later.
pub(crate) fn name_height(name: &str, picture: bool) -> f32 {
    use std::{cell::RefCell, collections::HashMap};
    #[derive(Default)]
    struct Known {
        /// The fonts these were measured with.
        version: iced::advanced::graphics::text::Version,
        letters: HashMap<char, f32>,
        /// By whether a picture is beside.
        names: [HashMap<String, f32>; 2],
    }
    thread_local! {
        static KNOWN: RefCell<Known> = RefCell::default();
    }
    let room = SOUND_CELL
        - 2.0 * SOUND_SIDE
        - if picture {
            SOUND_PICTURE + SOUND_GAP
        } else {
            0.0
        };
    let version = iced::advanced::graphics::text::font_system()
        .read()
        .expect("font system")
        .version();
    KNOWN.with_borrow_mut(|known| {
        if known.version != version {
            *known = Known {
                version,
                ..Known::default()
            };
        }
        let names = &mut known.names[usize::from(picture)];
        if let Some(height) = names.get(name) {
            return *height;
        }
        if names.len() >= NAMES {
            names.clear();
        }
        let plain = name.chars().all(|c| c == ' ' || c.is_ascii_graphic());
        let one_line = plain && {
            let letters = &mut known.letters;
            let wide: f32 = name
                .chars()
                .map(|letter| {
                    // Between two others, as a space at an end has no width,
                    // and beside itself, which some faces set wider.
                    *letters.entry(letter).or_insert_with(|| {
                        let wide = |name: String| name_size(&name, f32::INFINITY).width;
                        let none = wide("nn".into());
                        let one = wide(format!("n{letter}n"));
                        let two = wide(format!("n{letter}{letter}n"));
                        (one - none).max(two - one)
                    })
                })
                .sum();
            // Some room for how letters sit side by side: one that may not
            // fit is shaped whole.
            wide * 1.1 + 4.0 <= room
        };
        let height = if one_line {
            name_size("n", room).height
        } else {
            name_size(name, room).height
        };
        names.insert(name.to_owned(), height);
        height
    })
}

/// The size of a sound's name wrapped to `room`, as its button draws it.
fn name_size(name: &str, room: f32) -> Size {
    use iced::advanced::{
        graphics::text::Paragraph,
        text::{self, LineHeight, Paragraph as _, Shaping, Wrapping},
    };
    Paragraph::with_text(text::Text {
        content: name,
        bounds: Size::new(room, f32::INFINITY),
        size: SOUND_NAME.into(),
        line_height: LineHeight::default(),
        font: REGULAR,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::WordOrGlyph,
    })
    .min_bounds()
}

/// A board of sounds: its title, the note, the search, the groups' sounds
/// two to a row under their names, `chosen`'s message for a click on one.
/// The call's soundboard, and the entrance sound's choice in Settings.
pub(crate) fn sound_board<'a>(
    ctx: crate::ctx::Ctx<'a>,
    board: Board<'a>,
    chosen: impl Fn(&voice::SoundChoice) -> Message,
) -> Element<'a, Message> {
    let Board {
        title,
        groups,
        loading,
        note,
        extras,
        search,
        corner,
        scroll,
        on_scroll,
    } = board;
    let theme = ctx.look.theme;
    let mut heading = row![
        text(title)
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill)
    ]
    .align_y(Alignment::Center);
    if let Some(corner) = corner {
        heading = heading.push(corner);
    }
    let mut top = column![heading].spacing(4).padding(Padding {
        top: 14.0,
        left: 14.0,
        right: 14.0,
        bottom: 4.0,
    });
    if let Some(note) = note {
        top = top.push(
            text(backcord_iced_kit::i18n::t(note))
                .size(14)
                .color(theme.muted),
        );
    }
    if loading {
        top = top.push(crate::form::coming(
            theme,
            backcord_iced_kit::i18n::tr("Loading sounds..."),
        ));
    }
    // Those Soundboard Everywhere would play, muted, are faded.
    let muted = if extras && note.is_none() {
        ctx.state.voice.muted_sounds()
    } else {
        Default::default()
    };
    let mut shown = groups.iter().flat_map(|listed| &listed.sounds);
    if !muted.is_empty() && shown.any(|sound| muted.contains(sound.id.as_str())) {
        top = top.push(muted_note(theme));
    }
    let searching = search.is_some();
    let mut nothing = None;
    if let Some((field, none)) = search {
        top = top.push(container(field).padding(Padding::ZERO.top(6)));
        nothing = Some(none);
    }
    // Only the call's has extras, and the arrows' choice.
    let keyed = if extras { board_keyed(ctx.call) } else { None };
    let (lines, total) = lines(&groups);
    let room = board_room(searching);
    let scroll = scroll.min((total - room).max(0.0));
    // The sound whose menu is open keeps it, scrolled away too.
    let menu = ctx.call.board_menu.as_deref().filter(|_| extras);
    let list: Element<'a, Message> =
        if let Some(none) = nothing.filter(|_| !loading && groups.is_empty()) {
            container(
                text(none)
                    .size(14)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .align_x(Alignment::Center),
            )
            .padding([24, 20])
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
        } else {
            let mut rows = Rows::new(total);
            for line in lines
                .iter()
                .filter(|line| line.near(scroll, room) || line.has(menu))
            {
                let key = crate::app::key(&line.key());
                if line.sounds[0].is_none() {
                    let heading = container(
                        crate::elide::elide(group_name(ctx, line.group).to_uppercase())
                            .size(12)
                            .font(BOLD)
                            .color(theme.muted),
                    )
                    .height(SOUND_ROW)
                    .padding(Padding {
                        bottom: 8.0,
                        ..Padding::ZERO
                    })
                    .align_y(Alignment::End);
                    rows.push(key, line.top, line.height, heading);
                    continue;
                }
                let mut pair = row![].spacing(6).align_y(Alignment::Center);
                for (beside, sound) in line.sounds.into_iter().flatten().enumerate() {
                    let may = note.is_none() && !muted.contains(sound.id.as_str());
                    let press = may.then(|| chosen(sound));
                    let face = sound_button(ctx, sound, SOUND_CELL, press, extras);
                    let face: Element<'a, Message> = if keyed == Some(line.place + beside) {
                        iced::widget::stack![face, crate::picker::kit::ring(8.0, theme)].into()
                    } else {
                        face
                    };
                    pair = pair.push(face);
                }
                rows.push(
                    key,
                    line.top,
                    line.height,
                    container(pair).padding([LINE_PADDING, 0.0]),
                );
            }
            container(rows).padding([0, 10]).into()
        };
    column![
        top,
        // It scrolls with no bar showing.
        scroll_view(list)
            .id(iced::widget::Id::new(BOARD_LIST))
            .on_scroll(move |viewport| on_scroll(viewport.absolute_offset().y))
            .height(if total > room {
                Length::Fixed(room)
            } else {
                Length::Shrink
            })
    ]
    .width(SOUNDBOARD_WIDTH)
    .padding(Padding {
        bottom: 10.0,
        ..Padding::ZERO
    })
    .into()
}

/// Why some sounds are faded: they'd go through the microphone, which is
/// muted.
fn muted_note<'a>(theme: &crate::theme::Theme) -> Element<'a, Message> {
    text(backcord_iced_kit::i18n::tr(
        "Unmute yourself to play the faded sounds.",
    ))
    .size(14)
    .color(theme.muted)
    .into()
}

/// Says its event as soon as its button is pressed, before the press ends
/// and does what the button does.
struct Pressed(Event);

impl Hooks<Message> for Pressed {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        let taken = shell.is_event_captured();
        child.update(shell);
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && !taken
            && shell.is_event_captured()
        {
            shell.publish(Message::Call(self.0.clone()));
        }
    }
}

/// A sound to play: its emoji and name; with the pointer on it, a button to
/// hear it first and its star.
fn sound_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    sound: &'a voice::SoundChoice,
    width: f32,
    press: Option<Message>,
    extras: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let enabled = press.is_some();
    let picture = match &sound.picture {
        Some(url) => ctx.sharp_picture(url, 18, false),
        None => emojis::get(&sound.emoji).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), 18)),
    };
    let mut face = row![].spacing(SOUND_GAP).align_y(Alignment::Center);
    if let Some(picture) = picture {
        face = face.push(Pic::square(picture, SOUND_PICTURE));
    } else if sound.picture.is_some() {
        face = face.push(Space::new().width(SOUND_PICTURE).height(SOUND_PICTURE));
    }
    face = face.push(
        text(sound.name.as_str())
            .size(SOUND_NAME)
            .font(REGULAR)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph)
            .width(Length::Fill),
    );
    let (rest, lit) = (theme.button_default, theme.button_default_hover);
    let opacity = if enabled { 1.0 } else { 0.5 };
    let pressed = match &press {
        Some(Message::Call(Event::Play(id))) => Some(Event::PlayPressed(id.clone())),
        _ => None,
    };
    let base = crate::widgets::press::key_button(
        sound.name.as_str(),
        theme.text,
        8.0,
        press.clone(),
        button(
            container(face)
                .align_y(Alignment::Center)
                .clip(true)
                .style(move |_| container::Style {
                    text_color: None,
                    ..Default::default()
                }),
        )
        .padding([SOUND_PADDING, SOUND_SIDE])
        .width(width)
        .on_press_maybe(press)
        .style(move |_, status| button::Style {
            background: Some(
                crate::style::faded(
                    if enabled && controls::lights(status) {
                        lit
                    } else {
                        rest
                    },
                    opacity,
                )
                .into(),
            ),
            border: crate::style::round(8),
            ..Default::default()
        }),
    );
    let base = match pressed {
        Some(pressed) => Wrap::new(base, Pressed(pressed)).into(),
        None => base,
    };
    let small = |icon, label: String, tint, ground: Color, message: Message| {
        let face = crate::widgets::press::key_button(
            label.clone(),
            theme.text,
            6.0,
            Some(message.clone()),
            button(ctx.look.glyph(icon, 15, tint).boxed(26))
                .padding(0)
                .width(26)
                .height(26)
                .on_press(message)
                .style(move |_, _| button::Style {
                    background: Some(ground.into()),
                    border: crate::style::round(6),
                    ..Default::default()
                }),
        );
        iced::widget::tooltip(
            face,
            controls::tip(theme, label),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
    };
    let star = |ground| {
        let (icon, tint, label) = if sound.favorite {
            (
                Icon::StarFilled,
                crate::style::seen(theme, crate::style::CROWN),
                backcord_iced_kit::i18n::tr("Remove from Favorites"),
            )
        } else {
            (
                Icon::Star,
                theme.secondary,
                backcord_iced_kit::i18n::tr("Add to Favorites"),
            )
        };
        small(
            icon,
            label.to_owned(),
            tint,
            ground,
            Message::Call(Event::Favorite(sound.id.clone(), !sound.favorite)),
        )
    };
    let corner = |content: Element<'a, Message>| {
        container(content)
            .padding([0, 4])
            .width(width)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Center)
    };
    if !extras {
        return base;
    }
    // A favourite's star stays.
    let base: Element<'a, Message> = if sound.favorite {
        iced::widget::stack![base, corner(star(rest).into())].into()
    } else {
        base
    };
    // With the soundboard's volume at zero nothing would be heard, and
    // the button says so, as Discord's.
    let silent = ctx.state.soundboard_volume <= 0.0;
    let preview = if silent {
        small(
            Icon::VolumeOff,
            backcord_iced_kit::i18n::tr("Increase your Soundboard volume setting to preview")
                .to_owned(),
            theme.muted,
            lit,
            Message::Nothing,
        )
    } else {
        small(
            Icon::Volume,
            backcord_iced_kit::i18n::t(format!("Preview {}", sound.name)),
            theme.text,
            lit,
            Message::Call(Event::Preview(sound.id.clone())),
        )
    };
    let over = corner(row![preview, star(lit),].spacing(4).into());
    let face = mouse_area(Hover::new(base, over))
        .on_right_press(Message::Call(Event::SoundMenu(Some(sound.id.clone()))));
    let open = ctx.call.board_menu.as_deref() == Some(sound.id.as_str());
    crate::popover::Popover::new(
        face,
        open.then(|| sound_menu(ctx, sound)),
        crate::popover::Side::Below,
    )
    .width(crate::popover::Width::Own(MENU_WIDTH))
    .gap(4.0)
    .outside(Message::Call(Event::SoundMenu(None)))
    .into()
}

/// A sound's menu's width.
const MENU_WIDTH: f32 = 240.0;

/// A sound's menu, from a right click on it, as Phoenix's: Download Sound,
/// with Nitro the entrance sound for every server or this one, and Copy
/// Sound ID.
fn sound_menu<'a>(ctx: crate::ctx::Ctx<'a>, sound: &'a voice::SoundChoice) -> Element<'a, Message> {
    use crate::controls::Check;
    let row = |label: &'static str, icon, message| {
        super::popup_row(
            ctx,
            backcord_iced_kit::i18n::tr(label),
            None,
            Some(icon),
            Check::None,
            Some(message),
        )
    };
    let mut rows = column![row(
        "Download Sound",
        Icon::Download,
        Message::Call(Event::DownloadSound(sound.id.clone(), sound.name.clone())),
    )]
    .spacing(2);
    if ctx.app.discord_nitro() {
        rows = rows.push(row(
            "Set as Global Entrance Sound",
            Icon::Volume,
            Message::Call(Event::EntranceSound(sound.id.clone(), None)),
        ));
        if let Some(guild) = call_server(ctx) {
            rows = rows.push(row(
                "Set as Server Entrance Sound",
                Icon::Volume,
                Message::Call(Event::EntranceSound(
                    sound.id.clone(),
                    Some(guild.to_owned()),
                )),
            ));
        }
    }
    if ctx.app.may_edit_sound(sound) {
        rows = rows.push(row(
            "Edit Sound",
            Icon::Pencil,
            Message::Call(Event::EditSound(sound.id.clone())),
        ));
    }
    rows = rows.push(row(
        "Copy Sound ID",
        Icon::Id,
        Message::Call(Event::CopySoundId(sound.id.clone())),
    ));
    iced::widget::opaque(
        container(rows)
            .padding(6)
            .width(Length::Fill)
            .style(controls::menu_panel(ctx.look.theme)),
    )
}

/// A group's name as the soundboard shows it: Discord's words for the
/// favourites, Discord's own and the call's server's top sounds, else the
/// server's name.
fn group_name(ctx: crate::ctx::Ctx<'_>, group: &voice::SoundGroup) -> String {
    use backcord_iced_kit::i18n::t;
    match group.name.as_str() {
        "Favorites" | "Default" => t(group.name.as_str()),
        TOP_SOUNDS => {
            let place = call_server(ctx).map(backcord_core::discord::server_id);
            let server = ctx
                .state
                .servers
                .iter()
                .find(|server| Some(&server.id) == place.as_ref());
            t(format!(
                "Top Sounds in {}",
                server.map_or("", |server| server.name.as_str())
            ))
        }
        name => name.to_owned(),
    }
}

/// The server of the call's voice channel; none in a DM's call.
fn call_server(ctx: crate::ctx::Ctx<'_>) -> Option<&str> {
    let room = ctx.state.voice.room.as_deref()?;
    let (guild, _) = backcord_core::discord::parse_room(room)?;
    (guild != backcord_core::backcord_discord::ready::PRIVATE).then_some(guild)
}

/// Asks where to save a sound, offering its name, as Discord's Download
/// Sound; the core downloads it there.
pub(crate) fn download(app: &App, id: String, name: String) -> Task<Message> {
    if app.client.state().preview {
        return Task::none();
    }
    let file = format!("{}.mp3", crate::image_viewer::suggested_name(&name));
    Task::perform(
        async move {
            crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Download Sound"))
                .set_file_name(file)
                .save_file()
                .await
                .map(|file| file.path().to_owned())
        },
        move |path| Message::Call(Event::SoundSaveTo(id, name, path)),
    )
}

/// The most sounds the soundboard's button suggests, two to a row.
pub(crate) const SUGGESTED: usize = 8;

/// The sounds the soundboard's button suggests, of those the call offers:
/// those this account played most, then the favourites, the call's
/// server's and the rest in the soundboard's order, each once.
pub(crate) fn suggested(voice: &voice::State) -> Vec<&voice::SoundChoice> {
    let groups = voice.soundboard.as_deref().unwrap_or(&[]);
    let all = || groups.iter().flat_map(|group| &group.sounds);
    let played = voice
        .played_sounds
        .iter()
        .filter_map(|id| all().find(|sound| &sound.id == id));
    let mut picked: Vec<&voice::SoundChoice> = Vec::with_capacity(SUGGESTED);
    for sound in played.chain(all()) {
        if picked.len() == SUGGESTED {
            break;
        }
        if !picked.iter().any(|kept| kept.id == sound.id) {
            picked.push(sound);
        }
    }
    picked
}

/// What the soundboard's button opens, as Phoenix's quick access: the
/// Suggested Sounds, two to a row, each played on a click, and See All,
/// which opens the soundboard.
pub(super) fn quick_sounds<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let voice = &ctx.state.voice;
    let note = why_not(voice);
    let see_all = crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("See All"),
        theme.text,
        8.0,
        Some(Message::Call(Event::Open(Popup::Soundboard))),
        button(
            text(backcord_iced_kit::i18n::tr("See All"))
                .size(14)
                .font(BOLD)
                .color(theme.text),
        )
        .padding([4, 10])
        .on_press(Message::Call(Event::Open(Popup::Soundboard)))
        .style(move |_, status| button::Style {
            background: Some(
                if controls::lights(status) {
                    theme.button_default_hover
                } else {
                    theme.button_default
                }
                .into(),
            ),
            border: crate::style::round(8),
            ..Default::default()
        }),
    );
    let mut body = column![
        row![
            text(backcord_iced_kit::i18n::tr("Suggested Sounds"))
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
            see_all,
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(8)
    .padding(14);
    if let Some(note) = note {
        body = body.push(
            text(backcord_iced_kit::i18n::t(note))
                .size(14)
                .color(theme.muted),
        );
    }
    let sounds = suggested(voice);
    let muted = voice.muted_sounds();
    if note.is_none() && sounds.iter().any(|sound| muted.contains(sound.id.as_str())) {
        body = body.push(muted_note(theme));
    }
    if sounds.is_empty() {
        body = body.push(crate::form::coming(
            theme,
            backcord_iced_kit::i18n::tr("Loading sounds..."),
        ));
    }
    let cell = (SOUNDBOARD_WIDTH - 28.0 - 6.0) / 2.0;
    for pair in sounds.chunks(2) {
        let mut line = row![].spacing(6).align_y(Alignment::Center);
        for &sound in pair {
            let may = note.is_none() && !muted.contains(sound.id.as_str());
            let press = may.then(|| Message::Call(Event::Play(sound.id.clone())));
            line = line.push(sound_button(ctx, sound, cell, press, true));
        }
        body = body.push(line);
    }
    body.width(SOUNDBOARD_WIDTH).into()
}

/// The sounds played in the call lately, as Discord's soundboard echo: each
/// one's emoji and name, the faces of who played it and how many times,
/// its tooltip saying who; a click plays it again, where this account may
/// play it. None while there are none.
pub(crate) fn echoes<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let voice = &ctx.state.voice;
    if voice.echoes.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let may = why_not(voice).is_none();
    let muted = voice.muted_sounds();
    let offered = |id: &str| {
        voice
            .soundboard
            .iter()
            .flat_map(|groups| groups.iter())
            .flat_map(|group| &group.sounds)
            .any(|sound| sound.id == id)
    };
    let name_of = |user: &str| {
        voice
            .participants
            .iter()
            .find(|person| person.person == user || person.id == user)
            .map_or_else(|| user.to_owned(), |person| person.user.clone())
    };
    let mut line = row![].spacing(8).align_y(Alignment::Center);
    for echo in &voice.echoes {
        let sound = &echo.sound;
        let mut face = row![].spacing(6).align_y(Alignment::Center);
        let picture = match &sound.picture {
            Some(url) => ctx.sharp_picture(url, 18, false),
            None => {
                emojis::get(&sound.emoji).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), 18))
            }
        };
        match picture {
            Some(picture) => face = face.push(Pic::square(picture, 18.0)),
            None => face = face.push(ctx.look.glyph(Icon::Soundboard, 16, theme.text)),
        }
        if !sound.name.is_empty() {
            face = face.push(text(sound.name.as_str()).size(14).color(theme.text));
        }
        // The latest players' faces, overlapping.
        let mut faces = row![].spacing(-6.0);
        for user in echo.players.iter().rev().take(3) {
            let avatar = voice
                .participants
                .iter()
                .find(|person| person.person == *user || person.id == *user)
                .and_then(|person| person.avatar.as_deref());
            faces = faces.push(ctx.avatar(avatar, &name_of(user), 20.0, 10.0, 1.0));
        }
        face = face.push(faces);
        if echo.count > 1 {
            face = face.push(
                text(format!("×{}", echo.count))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
            );
        }
        let press = (may && offered(&sound.id) && !muted.contains(sound.id.as_str()))
            .then(|| Message::Call(Event::Play(sound.id.clone())));
        let pill = crate::widgets::press::key_button(
            sound.name.as_str(),
            theme.text,
            16.0,
            press.clone(),
            button(face)
                .padding([6, 12])
                .on_press_maybe(press)
                .style(move |_, status| button::Style {
                    background: Some(
                        if controls::lights(status) {
                            theme.button_default_hover
                        } else {
                            theme.button_default
                        }
                        .into(),
                    ),
                    border: crate::style::round(16),
                    ..Default::default()
                }),
        );
        let names: Vec<String> = echo
            .players
            .iter()
            .rev()
            .map(|user| name_of(user))
            .collect();
        let mut tip = played_by(&names);
        if let Some((from, about)) = origin(ctx, &echo.origin) {
            tip = format!("{tip}\n\n{from}\n{about}");
        }
        line = line.push(
            iced::widget::tooltip(
                pill,
                controls::tip(theme, tip),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    Some(line.into())
}

/// Where an echo's sound is from, as Discord's echo says it: its source's
/// name and what that means; none while it's looked up.
pub(crate) fn origin(
    ctx: crate::ctx::Ctx<'_>,
    origin: &voice::Origin,
) -> Option<(String, &'static str)> {
    use backcord_iced_kit::i18n::tr;
    Some(match origin {
        voice::Origin::Discord => (
            tr("Discord Default").to_owned(),
            tr("This sound can be used anywhere."),
        ),
        voice::Origin::Server(guild) => {
            let place = backcord_core::discord::server_id(guild);
            let name = ctx
                .state
                .servers
                .iter()
                .find(|server| server.id == place)
                .map_or_else(|| guild.clone(), |server| server.name.clone());
            (name, tr("This sound is from your server."))
        }
        voice::Origin::Discoverable { name, .. } => (
            name.clone(),
            tr("This sound is from a discoverable server."),
        ),
        voice::Origin::Private => (
            tr("Private Server").to_owned(),
            tr("This sound is from an invite-only server."),
        ),
        voice::Origin::Looking(_) => return None,
    })
}

/// Who played a sound, the latest first, as Discord's echo's tooltip says
/// it: up to three by name, and how many others.
pub(crate) fn played_by(names: &[String]) -> String {
    use backcord_iced_kit::i18n::t;
    match names {
        [] => String::new(),
        [a] => t(format!("Played by {a}")),
        [a, b] => t(format!("Played by {a} and {b}")),
        [a, b, c] => t(format!("Played by {a}, {b}, and {c}")),
        [a, b, c, _] => t(format!("Played by {a}, {b}, {c}, and 1 other")),
        [a, b, c, rest @ ..] => t(format!(
            "Played by {a}, {b}, {c}, and {} others",
            rest.len()
        )),
    }
}

/// Why no sound plays now: deafened, server muted, or on a stage without
/// leave to speak.
fn why_not(voice: &voice::State) -> Option<&'static str> {
    let server_muted = voice
        .participants
        .iter()
        .any(|person| person.local && person.server_muted);
    // In a stage's audience, or invited and not yet said yes.
    let suppressed = voice
        .participants
        .iter()
        .any(|person| person.local && (person.audience || person.invited()));
    if voice.deafened {
        Some(backcord_iced_kit::i18n::tr(
            "Soundboard disabled when deafened",
        ))
    } else if server_muted {
        Some(backcord_iced_kit::i18n::tr(
            "Soundboard disabled when server muted",
        ))
    } else if suppressed {
        Some(backcord_iced_kit::i18n::tr(
            "Soundboard disabled when suppressed",
        ))
    } else {
        None
    }
}

/// What the call's soundboard lists: the groups the search matches, for
/// its rail; those it shows, the rail's group alone while that matches;
/// and that group's [`group_key`].
struct Shown<'a> {
    rail: Vec<&'a voice::SoundGroup>,
    groups: Vec<Listed<'a>>,
    alone: Option<String>,
}

/// What the rail tells `group` from the others by: two servers may have
/// one name, and a server's top sounds are beside its own.
pub(crate) fn group_key(group: &voice::SoundGroup) -> String {
    match &group.server {
        Some(server) => format!("{server}/{}", group.name),
        None => group.name.clone(),
    }
}

fn shown<'a>(ctx: crate::ctx::Ctx<'a>, query: &str) -> Shown<'a> {
    let all = ctx.state.voice.soundboard.as_ref();
    let mut groups = all.map_or_else(Vec::new, |all| matching_kept(all, query));
    let rail = groups.iter().map(|listed| listed.group).collect();
    let only = ctx.call.board_group.as_deref().and_then(|key| {
        groups
            .iter()
            .position(|listed| group_key(listed.group) == key)
    });
    let alone = only.map(|at| group_key(groups[at].group));
    if let Some(at) = only {
        groups = vec![groups.swap_remove(at)];
    }
    Shown {
        rail,
        groups,
        alone,
    }
}

/// What's typed in the soundboard's search, as sounds are matched to it.
fn board_query(call: &crate::call::Call) -> String {
    voice::search_fold(call.board_query.text().trim())
}

/// The place, among the sounds the soundboard lists, of the one the arrows
/// chose; none once something else is typed.
pub(crate) fn board_keyed(call: &crate::call::Call) -> Option<usize> {
    call.board_keyed
        .as_ref()
        .filter(|(typed, _)| *typed == call.board_query.text())
        .map(|(_, place)| *place)
}

/// Where an arrow goes from `from` among sounds two to a row, `groups`
/// being how many each group lists: Down from the search to the first, Up
/// from the first row back to the search (none), Down on the last row and
/// the ends staying where they are.
pub(crate) fn step(groups: &[usize], from: Option<usize>, way: Way) -> Option<usize> {
    // Each row's first sound and how many it has.
    let mut rows = Vec::new();
    let mut total = 0;
    for &sounds in groups {
        for at in (0..sounds).step_by(2) {
            rows.push((total + at, (sounds - at).min(2)));
        }
        total += sounds;
    }
    let last = total.checked_sub(1)?;
    let Some(from) = from.map(|from| from.min(last)) else {
        return (way == Way::Down).then_some(0);
    };
    let row = rows.iter().rposition(|(first, _)| *first <= from)?;
    let column = from - rows[row].0;
    let beside = |row: usize| {
        let (first, sounds) = rows[row];
        first + column.min(sounds - 1)
    };
    match way {
        Way::Left => Some(from.saturating_sub(1)),
        Way::Right => Some((from + 1).min(last)),
        Way::Up => row.checked_sub(1).map(beside),
        Way::Down if row + 1 < rows.len() => Some(beside(row + 1)),
        Way::Down => Some(from),
    }
}

/// A key the soundboard's search left, or pressed with no field focused:
/// the arrows go among its sounds and Enter plays the one they chose. None
/// for any other key, or with the soundboard closed.
pub(crate) fn step_key(
    app: &mut App,
    named: Option<Named>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Task<Message>> {
    if app.call.popup != Some(Popup::Soundboard) || !modifiers.is_empty() {
        return None;
    }
    let from = board_keyed(&app.call);
    if named == Some(Named::Enter) && from.is_some() {
        return Some(field_event(app, field::Event::Send));
    }
    let way = Way::of(named?)?;
    let (to, scroll) = {
        let ctx = app.ctx();
        let shown = shown(ctx, &board_query(ctx.call));
        let groups: Vec<usize> = shown
            .groups
            .iter()
            .map(|listed| listed.sounds.len())
            .collect();
        let to = step(&groups, from, way);
        crate::app::focus::tell_lit(|| {
            let mut sounds = shown.groups.iter().flat_map(|listed| &listed.sounds);
            to.and_then(|at| sounds.nth(at))
                .map(|sound| sound.name.clone())
                .unwrap_or_default()
        });
        let scroll = to.and_then(|at| in_sight(&shown.groups, at, ctx.call.board_scroll));
        (to, scroll)
    };
    let typed = app.call.board_query.text();
    app.call.board_keyed = to.map(|place| (typed, place));
    let Some(top) = scroll else {
        return Some(Task::none());
    };
    app.call.board_scroll = top;
    Some(iced::widget::operation::scroll_to(
        BOARD_LIST,
        AbsoluteOffset {
            x: None,
            y: Some(top),
        },
    ))
}

/// Where to scroll the call's board from `scroll`, as little as brings the
/// sound at `place` whole into sight, with the group's name over a first
/// row; none where it is already.
fn in_sight(groups: &[Listed<'_>], place: usize, scroll: f32) -> Option<f32> {
    let (lines, total) = lines(groups);
    let room = board_room(true);
    let most = (total - room).max(0.0);
    let scroll = scroll.min(most);
    let line = lines
        .iter()
        .rfind(|line| line.sounds[0].is_some() && line.place <= place)?;
    let above = (line.top + LINE_PADDING - SOUND_ROW).max(0.0);
    let below = (line.top + line.height + LINE_PADDING - room).min(most);
    if above < scroll {
        Some(above)
    } else {
        (below > scroll).then_some(below)
    }
}

/// The sound Enter plays: the one the arrows chose, else the first the
/// search lists; none with neither, or while it may not play.
pub(crate) fn first_match(ctx: crate::ctx::Ctx<'_>) -> Option<String> {
    let query = board_query(ctx.call);
    let keyed = board_keyed(ctx.call);
    if (query.is_empty() && keyed.is_none()) || why_not(&ctx.state.voice).is_some() {
        return None;
    }
    let shown = shown(ctx, &query);
    let mut sounds = shown.groups.iter().flat_map(|listed| &listed.sounds);
    let sound = sounds.nth(keyed.unwrap_or(0))?;
    let muted = ctx.state.voice.muted_sounds().contains(sound.id.as_str());
    (!muted).then(|| sound.id.clone())
}

/// In the soundboard's search: Enter plays the sound the arrows chose, or
/// the first it lists, and Escape clears it, then closes the soundboard.
pub(crate) fn field_event(app: &mut App, event: field::Event) -> Task<Message> {
    match event {
        field::Event::Escape => escape(app),
        field::Event::Send => match first_match(app.ctx()) {
            Some(sound) => crate::call::update(app, Event::Play(sound)),
            None => Task::none(),
        },
        _ => Task::none(),
    }
}

/// Escape over a call's popup: the soundboard's search empties first, as
/// Discord's; then the popup closes and the composer has the keys again.
pub(crate) fn escape(app: &mut App) -> Task<Message> {
    if app.call.popup == Some(Popup::Soundboard) && !app.call.board_query.is_empty() {
        app.call.board_query.reset("");
        return Task::none();
    }
    crate::call::popups::close_popup(app);
    crate::composer::refocus(app)
}

/// The soundboard's search field, the expression picker's, with the
/// magnifier at its end, or Clear once something's typed.
fn search_field<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let draft = &ctx.call.board_query;
    let field = crate::picker::kit::search_input(
        draft,
        BOARD_FIELD,
        backcord_iced_kit::i18n::tr("Find the perfect sound"),
        theme,
        |event| Message::Call(Event::BoardField(event)),
    )
    .passes(crate::picker::kit::passes(board_keyed(ctx.call).is_some()))
    // Room at its end for the magnifier or Clear, clear of its corners
    // however round they're drawn.
    .padding(Padding::from([5, 10]).right(38));
    let end: Element<'a, Message> = if draft.is_empty() {
        ctx.look.glyph(Icon::Search, 16, theme.secondary).into()
    } else {
        ctx.look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Clear search"),
                Message::Call(Event::BoardClear),
            )
            .size(24.0, 14)
            .into()
    };
    iced::widget::stack![
        field,
        container(end)
            .padding(Padding::ZERO.right(if draft.is_empty() { 10 } else { 6 }))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Center)
    ]
    .into()
}

/// Discord's soundboard in the call: its search, then the favourites, the
/// call's server's sounds, others', Discord's own, two to a row. Typing
/// lists those whose name or emoji's name matches, in every group, the
/// rail keeping the groups with a match. A click plays one for everyone;
/// the pointer on one offers hearing it first and starring it. While
/// deafened or server muted, why none plays.
pub(super) fn soundboard<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let voice = &ctx.state.voice;
    let typed = ctx.call.board_query.text();
    let shown = shown(ctx, &board_query(ctx.call));
    let none = backcord_iced_kit::i18n::t(format!("No sounds match \"{}\".", typed.trim()));
    let board = sound_board(
        ctx,
        Board {
            title: backcord_iced_kit::i18n::tr("Soundboard"),
            groups: shown.groups,
            loading: voice.soundboard.as_deref().is_none_or(<[_]>::is_empty),
            note: why_not(voice),
            extras: true,
            search: Some((search_field(ctx), none)),
            corner: Some(board_corner(ctx)),
            scroll: ctx.call.board_scroll,
            on_scroll: |top| Message::Call(Event::BoardScrolled(top)),
        },
        |sound| Message::Call(Event::Play(sound.id.clone())),
    );
    row![rail(ctx, shown.rail, shown.alone), board].into()
}

/// The soundboard's rail: All, then each group the search matches by its
/// picture (the favourites' star, a server's icon, Discord's own), the one
/// shown lit; a click shows that group alone.
fn rail<'a>(
    ctx: crate::ctx::Ctx<'a>,
    groups: Vec<&'a voice::SoundGroup>,
    shown: Option<String>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let lit = theme.button_default_hover;
    let rest = Color::TRANSPARENT;
    let entry = |face: Element<'a, Message>, label: String, on: bool, group: Option<String>| {
        let face = crate::widgets::press::press(
            label.clone(),
            crate::widgets::press::Role::Option { chosen: on },
            theme.text,
            Some(Message::Call(Event::BoardGroup(group.clone()))),
        )
        .round(10.0, -1.0)
        .wrap(
            button(container(face).center(RAIL_ICON))
                .padding(0)
                .on_press(Message::Call(Event::BoardGroup(group)))
                .style(move |_, status| button::Style {
                    background: Some(
                        if on || controls::lights(status) {
                            lit
                        } else {
                            rest
                        }
                        .into(),
                    ),
                    border: crate::style::round(10),
                    ..Default::default()
                }),
        );
        iced::widget::tooltip(
            face,
            controls::tip(theme, label),
            iced::widget::tooltip::Position::Right,
        )
        .gap(6)
    };
    let mut column = column![entry(
        ctx.look.glyph(Icon::Music, 18, theme.text).into(),
        backcord_iced_kit::i18n::tr("All Sounds").to_owned(),
        shown.is_none(),
        None,
    )]
    .spacing(6)
    .align_x(Alignment::Center);
    for group in groups {
        let face: Element<'a, Message> = match &group.server {
            Some(guild) => {
                let place = backcord_core::discord::server_id(guild);
                let server = ctx.state.servers.iter().find(|server| server.id == place);
                match server
                    .and_then(|server| server.icon.as_deref())
                    .and_then(|icon| ctx.picture(icon, 64, 64, true))
                {
                    Some(picture) => Pic::square(picture, 26.0).radius(8.0).into(),
                    None => text(
                        group
                            .name
                            .chars()
                            .next()
                            .map(String::from)
                            .unwrap_or_default(),
                    )
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
                    .into(),
                }
            }
            None if group.name == "Favorites" => ctx
                .look
                .glyph(
                    Icon::StarFilled,
                    18,
                    crate::style::seen(theme, crate::style::CROWN),
                )
                .into(),
            None if group.name == TOP_SOUNDS => {
                ctx.look.glyph(Icon::TrendingUp, 18, theme.secondary).into()
            }
            None => ctx.look.glyph(Icon::Volume, 18, theme.secondary).into(),
        };
        let label = group_name(ctx, group);
        let key = group_key(group);
        let on = shown.as_ref() == Some(&key);
        column = column.push(entry(face, label, on, Some(key)));
    }
    container(scroll_view(column.padding([12, 0])).height(Length::Fixed(SOUNDBOARD_TALLEST - 20.0)))
        .width(BOARD_RAIL)
        .height(Length::Shrink)
        .align_x(Alignment::Center)
        .into()
}

/// The soundboard's top right: Upload a Sound, where this account may add
/// sounds to a server, then the volume.
fn board_corner<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let volume = volume_button(ctx);
    if ctx.state.preview || ctx.app.sound_servers().is_empty() {
        return volume;
    }
    let upload = ctx
        .look
        .icon_button(
            Icon::Plus,
            backcord_iced_kit::i18n::tr("Upload a Sound"),
            Message::Call(Event::UploadSound),
        )
        .size(30.0, 18);
    row![upload, volume]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
}

/// The soundboard's volume, top right: a speaker that opens its slider.
fn volume_button<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let open = ctx.call.board_volume_open;
    let value = ctx.call.board_volume.unwrap_or_else(|| {
        backcord_core::volume::to_slider(ctx.state.soundboard_volume / 100.0).round() as u32
    });
    let icon = if value == 0 {
        Icon::VolumeOff
    } else {
        Icon::Volume
    };
    let lit = theme.button_default_hover;
    let face = crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("Soundboard volume"),
        theme.text,
        8.0,
        Some(Message::Call(Event::BoardVolumeOpen(!open))),
        button(ctx.look.glyph(icon, 18, theme.text).boxed(30))
            .padding(0)
            .width(30)
            .height(30)
            .on_press(Message::Call(Event::BoardVolumeOpen(!open)))
            .style(move |_, status| button::Style {
                background: (open || controls::lights(status)).then(|| lit.into()),
                border: crate::style::round(8),
                ..Default::default()
            }),
    );
    let face = iced::widget::tooltip(
        face,
        controls::tip(theme, backcord_iced_kit::i18n::tr("Soundboard volume")),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6);
    let panel = open.then(|| {
        iced::widget::opaque(
            container(
                controls::slider(
                    backcord_iced_kit::i18n::tr("Soundboard volume"),
                    value,
                    100,
                    |value| Message::Call(Event::BoardVolume(value, false)),
                )
                .mark(false)
                .on_release(Message::Call(Event::BoardVolume(value, true)))
                .typed(|value| Message::Call(Event::BoardVolume(value, true)))
                .resets(100)
                .wheels()
                .view(theme),
            )
            .padding(12)
            .width(Length::Fill)
            .style(controls::menu_panel(theme)),
        )
    });
    crate::popover::Popover::new(face, panel, crate::popover::Side::Below)
        .width(crate::popover::Width::Own(300.0))
        .gap(4.0)
        .outside(Message::Call(Event::BoardVolumeOpen(false)))
        .into()
}
