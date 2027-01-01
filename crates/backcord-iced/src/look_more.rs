//! The rest of the look plug-ins' window work (their switches are
//! `settings/pages/look_plugins.rs`): Smooth Messages' glow, Typing
//! Settings' caret, Invisible Chat's dialogs, Login With QR's reading of a
//! picture and Password Protect's lock. Each does nothing while off.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use backcord_core::invisible_chat;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
    layout::Prefs,
    pictures::Icon,
    settings::look_plugins::{self, Look, flag, is_on},
};

/// What they hold between syncs.
#[derive(Default)]
pub struct State {
    /// Smooth Messages: the room open and its last message, as last seen.
    last: Option<(String, String)>,
    /// Invisible Chat's dialogs, while one is open.
    pub hide: Option<Hide>,
    pub reveal: Option<Reveal>,
    /// Password Protect: the locked room opened with the password, what's
    /// typed to open one, and whether it was wrong.
    unlocked: Option<String>,
    typed: String,
    wrong: bool,
}

impl State {
    /// The account was left: Invisible Chat's secret and passwords, and the
    /// room Password Protect opened, aren't the next one's.
    pub(crate) fn account_left(&mut self) {
        *self = Self::default();
        ARRIVED.set(None);
    }
}

/// Invisible Chat's dialog that hides a message: what's typed in it.
#[derive(Debug, Default)]
pub struct Hide {
    pub secret: String,
    pub cover: String,
    pub password: String,
    pub no_cover: bool,
    pub error: Option<&'static str>,
}

/// Invisible Chat's dialog that shows one: the message's text, the
/// password typed, and what was found, or that nothing was yet.
#[derive(Debug, Default)]
pub struct Reveal {
    pub body: String,
    pub password: String,
    pub found: Option<String>,
    pub trying: bool,
    pub failed: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Smooth Messages: a frame of the glow.
    Tick,
    OpenHide,
    HideSecret(String),
    HideCover(String),
    HidePassword(String),
    HideNoCover(bool),
    HideDone,
    /// Decrypt on the message `item`.
    Reveal(String),
    RevealPassword(String),
    RevealTry,
    /// What was found in the message's text given first.
    Revealed(String, Option<String>),
    Close,
    /// Login With QR: a picture to read, the clipboard's, and what was read.
    PickQr,
    PasteQr,
    QrRead(Result<String, String>),
    /// Password Protect's field and its Unlock.
    LockTyped(String),
    Unlock,
}

fn message(event: Event) -> Message {
    Message::Look(crate::look_plugins::Event::More(event))
}

/// How long Smooth Messages' glow lasts.
const GLOW: Duration = Duration::from_millis(700);

thread_local! {
    /// Smooth Messages: the message arriving, and since when.
    static ARRIVED: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

/// Follows the open room: a new last message there glows (Smooth
/// Messages); leaving a room locks it again (Password Protect).
pub fn sync(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let room = state.selected.clone().unwrap_or_default();
    if app
        .look
        .more
        .unlocked
        .as_deref()
        .is_some_and(|open| open != room)
    {
        app.look.more.unlocked = None;
    }
    if !is_on(&app.layout.prefs, Look::SmoothMessages) {
        app.look.more.last = None;
        return Task::none();
    }
    let Some(last) = state.messages.last().map(|last| last.item.clone()) else {
        return Task::none();
    };
    let now = Some((room.clone(), last.clone()));
    if app.look.more.last == now {
        return Task::none();
    }
    // The last one seen is still loaded, or was itself just arriving (this
    // account's own, sent now under its real id): after a deletion or a jump
    // the last message is an older one, which didn't just come.
    let arrived = app.look.more.last.as_ref().is_some_and(|(was, seen)| {
        *was == room
            && (state.messages.iter().any(|message| message.item == *seen)
                || ARRIVED.with_borrow(|arriving| {
                    arriving.as_ref().is_some_and(|(item, _)| item == seen)
                }))
    });
    app.look.more.last = now;
    if !arrived {
        return Task::none();
    }
    // Frames already come while one arrives, until `Event::Tick` clears it.
    if ARRIVED.with_borrow_mut(|arriving| arriving.replace((last, Instant::now())).is_some()) {
        Task::none()
    } else {
        tick()
    }
}

fn tick() -> Task<Message> {
    Task::perform(tokio::time::sleep(Duration::from_millis(16)), |()| {
        message(Event::Tick)
    })
}

/// The glow behind the message `item` while it's arriving: the accent,
/// fading.
pub fn arriving(item: &str, accent: Color) -> Option<Color> {
    ARRIVED.with_borrow(|arriving| {
        let (_, since) = arriving.as_ref().filter(|(arrived, _)| arrived == item)?;
        let left = 1.0 - since.elapsed().as_secs_f32() / GLOW.as_secs_f32();
        (left > 0.0).then_some(Color {
            a: 0.25 * left,
            ..accent
        })
    })
}

/// Typing Settings' caret for the composer; the usual one while it's off.
pub fn caret(prefs: &Prefs) -> crate::field::Caret {
    let mut caret = crate::field::Caret::default();
    if !is_on(prefs, Look::TypingSettings) {
        return caret;
    }
    let code = look_plugins::text(prefs, look_plugins::CARET_COLOUR)
        .trim()
        .trim_start_matches('#');
    if code.len() == 6
        && let Ok(colour) = u32::from_str_radix(code, 16)
    {
        caret.color = Some(crate::style::hex(colour));
    }
    caret.blink = !flag(prefs, "caret_still");
    caret.smooth = flag(prefs, "caret_smooth");
    if flag(prefs, "caret_thick") {
        caret.width = 2.0;
    }
    caret
}

/// Whether Invisible Chat's lock shows by the composer.
pub fn invisible_on(prefs: &Prefs) -> bool {
    is_on(prefs, Look::InvisibleChat)
}

/// Whether a message's text hides one, while Invisible Chat is on.
pub fn hides_one(prefs: &Prefs, body: &str) -> bool {
    invisible_on(prefs) && invisible_chat::detected(body)
}

/// The line under a message hiding one: a lock and Decrypt.
pub fn invisible_line<'a>(
    ctx: Ctx<'a>,
    message_item: &str,
    body: &str,
) -> Option<Element<'a, Message>> {
    if !hides_one(&ctx.layout.prefs, body) {
        return None;
    }
    let theme = ctx.look.theme;
    Some(
        iced::widget::button(
            row![
                ctx.look.glyph(Icon::Lock, 14, theme.link),
                text(tr("Hidden message: Decrypt")).size(13)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(message(Event::Reveal(message_item.to_owned())))
        .style(crate::controls::ink_style(theme.link, theme.text))
        .by_keys(tr("Hidden message: Decrypt"), theme.text),
    )
}

/// What reveals the message in `body` with `passwords`, off the window's thread.
fn try_passwords(body: String, passwords: String) -> Task<Message> {
    let of = body.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                invisible_chat::reveal_any(&body, &passwords).map(|(_, secret)| secret)
            })
            .await
            .ok()
            .flatten()
        },
        move |found| message(Event::Revealed(of, found)),
    )
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let more = &mut app.look.more;
    match event {
        Event::Tick => {
            let going = ARRIVED.with_borrow_mut(|arriving| {
                if arriving
                    .as_ref()
                    .is_some_and(|(_, since)| since.elapsed() >= GLOW)
                {
                    *arriving = None;
                }
                arriving.is_some()
            });
            if going { tick() } else { Task::none() }
        }
        Event::OpenHide => {
            more.hide = Some(Hide {
                secret: String::new(),
                cover: String::new(),
                password: invisible_chat::DEFAULT_PASSWORD.to_owned(),
                no_cover: false,
                error: None,
            });
            Task::none()
        }
        Event::HideSecret(typed) => {
            if let Some(hide) = &mut more.hide {
                hide.secret = typed;
                hide.error = None;
            }
            Task::none()
        }
        Event::HideCover(typed) => {
            if let Some(hide) = &mut more.hide {
                hide.cover = typed;
                hide.error = None;
            }
            Task::none()
        }
        Event::HidePassword(typed) => {
            if let Some(hide) = &mut more.hide {
                hide.password = typed;
            }
            Task::none()
        }
        Event::HideNoCover(on) => {
            if let Some(hide) = &mut more.hide {
                hide.no_cover = on;
                hide.error = None;
            }
            Task::none()
        }
        Event::HideDone => {
            let Some(hide) = &mut more.hide else {
                return Task::none();
            };
            let cover = (!hide.no_cover).then_some(hide.cover.trim());
            match invisible_chat::hide(&hide.secret, &hide.password, cover) {
                Ok(hidden) => {
                    more.hide = None;
                    // After what was written, on a line of its own.
                    let draft = app.client.state().draft();
                    let hidden = if draft.trim().is_empty() {
                        hidden
                    } else {
                        format!("{draft}\n{hidden}")
                    };
                    let caret = hidden.len();
                    crate::composer::replace_text(
                        app,
                        crate::composer::Writing::Draft,
                        hidden,
                        caret,
                    );
                    app.sync()
                }
                Err(why) => {
                    hide.error = Some(why);
                    Task::none()
                }
            }
        }
        Event::Reveal(item) => {
            let Some(body) = app
                .client
                .state()
                .message(&item)
                .map(|message| message.body.clone())
            else {
                return Task::none();
            };
            let passwords = look_plugins::invisible_passwords(&app.layout.prefs).to_owned();
            app.look.more.reveal = Some(Reveal {
                body: body.clone(),
                trying: true,
                ..Reveal::default()
            });
            try_passwords(body, passwords)
        }
        Event::RevealPassword(typed) => {
            if let Some(reveal) = &mut more.reveal {
                reveal.password = typed;
                reveal.failed = false;
            }
            Task::none()
        }
        Event::RevealTry => {
            let Some(reveal) = &mut more.reveal else {
                return Task::none();
            };
            if reveal.password.is_empty() {
                return Task::none();
            }
            reveal.trying = true;
            // A comma is part of a password typed here.
            let (body, password) = (reveal.body.clone(), reveal.password.clone());
            let of = body.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || invisible_chat::reveal(&body, &password))
                        .await
                        .ok()
                        .flatten()
                },
                move |found| message(Event::Revealed(of, found)),
            )
        }
        Event::Revealed(of, found) => {
            // Another message's dialog may have opened meanwhile.
            if let Some(reveal) = &mut more.reveal
                && reveal.body == of
            {
                reveal.trying = false;
                reveal.failed = found.is_none() && !reveal.password.is_empty();
                if found.is_some() {
                    reveal.found = found;
                }
            }
            Task::none()
        }
        Event::Close => {
            more.hide = None;
            more.reveal = None;
            Task::none()
        }
        Event::PickQr => Task::perform(
            async {
                let file = crate::file_dialog::new()
                    .set_title(tr("Choose a Picture"))
                    .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                    .await
                    .map(|file| file.path().to_owned());
                match file {
                    Some(path) => tokio::task::spawn_blocking(move || qr_in_file(&path))
                        .await
                        .unwrap_or_else(|error| Err(error.to_string())),
                    None => Err(String::new()),
                }
            },
            |read| message(Event::QrRead(read)),
        ),
        Event::PasteQr => Task::perform(
            async {
                tokio::task::spawn_blocking(qr_in_clipboard)
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            |read| message(Event::QrRead(read)),
        ),
        Event::QrRead(Ok(link)) => {
            // Another of the account's dialogs may be open by now: its name
            // or address isn't the login's link.
            let editor = app.client.state().security.editor.as_ref();
            if editor.and_then(|editor| editor.editing)
                != Some(backcord_core::application::AccountDialog::ApproveLogin)
            {
                return Task::none();
            }
            Task::done(Message::Settings(crate::settings::Event::Security(
                crate::settings::SecurityEvent::Write(
                    backcord_core::application::AccountField::Name,
                    link,
                ),
            )))
        }
        Event::QrRead(Err(why)) => {
            if !why.is_empty() {
                app.client.app.state.notice = Some(t(why));
            }
            Task::none()
        }
        Event::LockTyped(typed) => {
            more.typed = typed;
            more.wrong = false;
            Task::none()
        }
        Event::Unlock => {
            let kept = app
                .layout
                .prefs
                .app_lock_password_hash
                .clone()
                .unwrap_or_default();
            let more = &mut app.look.more;
            if backcord_core::security::lock_matches(&more.typed, &kept) {
                more.unlocked = app.client.state().selected.clone();
                more.wrong = false;
            } else {
                more.wrong = true;
            }
            more.typed.clear();
            Task::none()
        }
    }
}

/// The login link in the QR code of the picture at `path`.
fn qr_in_file(path: &std::path::Path) -> Result<String, String> {
    let picture =
        image::open(path).map_err(|_| "BACKCORD couldn't read that picture.".to_owned())?;
    qr_link(&picture.into_luma8())
}

/// The login link in the QR code of a picture copied to the clipboard.
fn qr_in_clipboard() -> Result<String, String> {
    qr_link(&clipboard_picture()?)
}

/// The Family Center link in the QR code of a picture copied to the
/// clipboard.
pub fn family_qr_in_clipboard() -> Result<String, String> {
    family_qr(&clipboard_picture()?)
}

/// The Family Center link a QR code in `picture` carries.
fn family_qr(picture: &image::GrayImage) -> Result<String, String> {
    qr_content(picture, |content| {
        backcord_core::chat::read_family_link(content).is_some()
    })
    .ok_or_else(|| "No Family Center QR code was found in the picture.".to_owned())
}

/// The picture copied to the clipboard.
fn clipboard_picture() -> Result<image::GrayImage, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|_| "The clipboard can't be read.".to_owned())?;
    let copied = clipboard
        .get_image()
        .map_err(|_| "There's no picture in the clipboard.".to_owned())?;
    let rgba = image::RgbaImage::from_raw(
        copied.width as u32,
        copied.height as u32,
        copied.bytes.into_owned(),
    )
    .ok_or_else(|| "There's no picture in the clipboard.".to_owned())?;
    Ok(image::DynamicImage::ImageRgba8(rgba).into_luma8())
}

/// The Discord login link a QR code in `picture` carries.
pub fn qr_link(picture: &image::GrayImage) -> Result<String, String> {
    qr_content(picture, |content| {
        backcord_core::backcord_discord::remote_auth::fingerprint(content).is_some()
    })
    .ok_or_else(|| "No Discord login QR code was found in the picture.".to_owned())
}

/// The first of the QR codes in `picture` that carries what's `wanted`.
pub(crate) fn qr_content(
    picture: &image::GrayImage,
    wanted: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut prepared = rqrr::PreparedImage::prepare(picture.clone());
    prepared
        .detect_grids()
        .into_iter()
        .filter_map(|grid| grid.decode().ok())
        .map(|(_, content)| content)
        .find(|content| wanted(content))
}

/// Whether Password Protect locks the open room for `app` now.
fn locked(app: &App) -> bool {
    let room = app.client.state().selected_room();
    room.is_some_and(|room| locks_room(app, room))
}

/// Whether Password Protect locks `room` for `app` now.
pub fn locks_room(app: &App, room: &backcord_core::chat::ChatRoom) -> bool {
    let prefs = &app.layout.prefs;
    if prefs.app_lock_password_hash.is_none() {
        return false;
    }
    let places = look_plugins::locked_places(prefs);
    if places.is_empty() {
        return false;
    }
    if app.look.more.unlocked.as_deref() == Some(room.id.as_str()) {
        return false;
    }
    locks(&places, &room.id, room.person.as_deref())
}

/// The locked room opened with the password, while it's open.
pub fn unlocked(app: &App) -> Option<&str> {
    app.look.more.unlocked.as_deref()
}

/// Whether `places` (IDs) take in the room `room` (its server, its
/// channel) or its DM's person.
pub fn locks(places: &[&str], room: &str, person: Option<&str>) -> bool {
    let (server, channel) = backcord_core::discord::parse_room(room).unwrap_or(("", room));
    places
        .iter()
        .any(|id| *id == server || *id == channel || Some(*id) == person)
}

/// Password Protect's lock in place of the open room's messages, while
/// it's locked.
pub fn lock_view(app: &App) -> Option<Element<'_, Message>> {
    if !locked(app) {
        return None;
    }
    let theme = &app.theme;
    let look = app.ctx().look;
    let more = &app.look.more;
    let mut card = column![
        look.glyph(Icon::Lock, 40, theme.text),
        text(tr("This place is locked")).size(20).color(theme.text),
        text(tr("Write your App Lock password to open it."))
            .size(14)
            .color(theme.secondary),
        form::field(theme, "place-lock", tr("Password"), &more.typed)
            .secure(true)
            .padding([10.0, 12.0])
            .on_input(|typed| message(Event::LockTyped(typed)))
            .on_submit(message(Event::Unlock)),
    ]
    .spacing(14)
    .align_x(Alignment::Center)
    .width(Length::Fixed(340.0));
    if more.wrong {
        card = card.push(form::error(theme, tr("Wrong password.")));
    }
    card = card.push(action(
        theme,
        tr("Unlock"),
        Kind::Primary,
        (!more.typed.is_empty()).then(|| message(Event::Unlock)),
    ));
    Some(
        container(column![
            Space::new().height(Length::Fill),
            card,
            Space::new().height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .into(),
    )
}

/// Login With QR's buttons in Approve a Login, while it's on.
pub fn qr_buttons<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !is_on(&ctx.layout.prefs, Look::LoginWithQr) {
        return None;
    }
    let theme = ctx.look.theme;
    Some(
        row![
            action(
                theme,
                tr("Read QR from Picture"),
                Kind::Plain,
                Some(message(Event::PickQr))
            ),
            action(
                theme,
                tr("Read QR from Clipboard"),
                Kind::Plain,
                Some(message(Event::PasteQr))
            ),
        ]
        .spacing(8)
        .into(),
    )
}

/// The composer's lock, while Invisible Chat is on.
pub fn hide_message() -> Message {
    message(Event::OpenHide)
}

/// Invisible Chat's dialogs, while one is open.
pub fn view<'a>(more: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let close = message(Event::Close);
    if let Some(hide) = &more.hide {
        let mut body: Vec<Element<'a, Message>> = vec![
            ctx.look.dialog_head(tr("Hide a Message"), close.clone()),
            form::heading(theme, tr("SECRET MESSAGE")),
            form::field(
                theme,
                "invisible-secret",
                tr("What only they read"),
                &hide.secret,
            )
            .on_input(|typed| message(Event::HideSecret(typed)))
            .into(),
            form::heading(theme, tr("COVER MESSAGE")),
            form::field(
                theme,
                "invisible-cover",
                tr("Two words at least"),
                &hide.cover,
            )
            .on_input(|typed| message(Event::HideCover(typed)))
            .into(),
            crate::form::switch(
                tr("No cover: only the invisible characters"),
                hide.no_cover,
                Some(message(Event::HideNoCover(!hide.no_cover))),
            )
            .view(ctx.look),
            form::heading(theme, tr("PASSWORD")),
            form::field(theme, "invisible-password", "password", &hide.password)
                .on_input(|typed| message(Event::HidePassword(typed)))
                .on_submit(message(Event::HideDone))
                .into(),
            form::note(
                theme,
                tr(
                    "It goes in the composer for you to send. Vencord's and Equicord's Invisible Chat read it with the same password.",
                ),
            ),
        ];
        if let Some(why) = hide.error {
            body.push(form::error(theme, tr(why)).into());
        }
        body.push(
            action(
                theme,
                tr("Put in Composer"),
                Kind::Primary,
                (!hide.secret.is_empty()).then(|| message(Event::HideDone)),
            )
            .into(),
        );
        return Some(ctx.look.framed(body, 480.0, close));
    }
    let reveal = more.reveal.as_ref()?;
    let mut body: Vec<Element<'a, Message>> =
        vec![ctx.look.dialog_head(tr("Hidden Message"), close.clone())];
    match &reveal.found {
        Some(found) => {
            body.push(
                text(found.as_str())
                    .size(16)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .into(),
            );
            body.push(
                action(
                    theme,
                    tr("Copy"),
                    Kind::Plain,
                    Some(Message::Look(crate::look_plugins::Event::Copy(
                        found.clone(),
                    ))),
                )
                .into(),
            );
        }
        None if reveal.trying => body.push(form::note(theme, tr("Trying the passwords…"))),
        None => {
            body.push(form::note(
                theme,
                tr("None of the saved passwords opens it: write its password."),
            ));
            body.push(
                form::field(theme, "invisible-reveal", tr("Password"), &reveal.password)
                    .on_input(|typed| message(Event::RevealPassword(typed)))
                    .on_submit(message(Event::RevealTry))
                    .into(),
            );
            if reveal.failed {
                body.push(form::error(theme, tr("Wrong password.")).into());
            }
            body.push(
                action(
                    theme,
                    tr("Decrypt"),
                    Kind::Primary,
                    (!reveal.password.is_empty()).then(|| message(Event::RevealTry)),
                )
                .into(),
            );
        }
    }
    Some(ctx.look.framed(body, 480.0, close))
}

/// Whether one of Invisible Chat's dialogs is open.
pub fn dialog_open(more: &State) -> bool {
    more.hide.is_some() || more.reveal.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_lock_by_server_channel_or_person() {
        let room = backcord_core::discord::room_id("111", "222");
        assert!(locks(&["111"], &room, None));
        assert!(locks(&["222"], &room, None));
        assert!(!locks(&["333"], &room, None));
        let dm = backcord_core::discord::room_id("@me", "444");
        assert!(locks(&["555"], &dm, Some("555")));
        assert!(!locks(&[], &dm, Some("555")));
    }

    #[test]
    fn the_caret_is_the_usual_one_until_typing_settings_is_on() {
        let mut prefs = Prefs::default();
        prefs.look_text.insert("caret_still".into(), "1".into());
        prefs
            .look_text
            .insert("caret_colour".into(), "#ff0000".into());
        assert_eq!(caret(&prefs), crate::field::Caret::default());
        prefs
            .look_on
            .insert(Look::TypingSettings.key().into(), true);
        let shown = caret(&prefs);
        assert!(!shown.blink);
        assert_eq!(shown.color, Some(crate::style::hex(0xff0000)));
        assert!(!shown.smooth);
    }

    #[test]
    fn a_new_message_glows_then_fades() {
        ARRIVED.with_borrow_mut(|arriving| *arriving = Some(("m1".into(), Instant::now())));
        assert!(arriving("m1", Color::WHITE).is_some_and(|glow| glow.a > 0.2));
        assert_eq!(arriving("m2", Color::WHITE), None);
        ARRIVED.with_borrow_mut(|arriving| {
            *arriving = Some(("m1".into(), Instant::now() - Duration::from_secs(2)));
        });
        assert_eq!(arriving("m1", Color::WHITE), None);
    }

    #[test]
    fn a_qr_code_with_a_login_link_is_read() {
        let link = "https://discord.com/ra/AbCdEf0123456789_-xyz";
        let picture = |text: &[u8]| {
            let code = qrcode::QrCode::new(text).unwrap();
            let (width, colours) = (code.width() as u32, code.to_colors());
            let side = (width + 8) * 4;
            image::GrayImage::from_fn(side, side, |x, y| {
                let (x, y) = ((x / 4).wrapping_sub(4), (y / 4).wrapping_sub(4));
                let dark = x < width
                    && y < width
                    && colours[(y * width + x) as usize] == qrcode::Color::Dark;
                image::Luma([if dark { 0 } else { 255 }])
            })
        };
        assert_eq!(qr_link(&picture(link.as_bytes())).as_deref(), Ok(link));
        assert!(qr_link(&picture(b"https://example.com/hello")).is_err());
        let family = "https://discord.com/feature/family-center/my-family/42/aB-9";
        assert_eq!(
            family_qr(&picture(family.as_bytes())).as_deref(),
            Ok(family)
        );
        assert!(
            family_qr(&picture(link.as_bytes())).is_err(),
            "a login's code is never taken for one"
        );
        assert!(qr_link(&picture(family.as_bytes())).is_err());
    }
}
