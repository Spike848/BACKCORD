//! Edit Profile for a henchman (Summon Henchmen), from the right click on
//! its row in the henchmen menu: its display name, its nickname in the
//! server of the call, bio, pronouns, avatar and the server tag it wears,
//! each written by its own saved login; or all of it at random.

use backcord_core::application::{Action, HenchInput, ProfileField};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Task,
    widget::{row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
};

/// The dialog's width.
const WIDTH: f32 = 480.0;
/// The largest avatar file taken: Discord refuses bigger ones anyway, and
/// a huge file picked by mistake shouldn't be read into memory whole.
pub(crate) const AVATAR_MAX: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug)]
pub enum Event {
    Close,
    Field(ProfileField, String),
    Tag(Option<String>),
    PickAvatar,
    /// The picture picked for the henchman's account, the first field: it
    /// lands only if that henchman's profile is still the one open, as the
    /// picker may stay open while another's is opened.
    Avatar(String, String, Vec<u8>),
    /// The file picked for that account was larger than [`AVATAR_MAX`].
    AvatarTooBig(String),
    Random,
    Save,
}

fn message(event: Event) -> Message {
    Message::HenchProfile(event)
}

fn input(app: &mut App, input: HenchInput) {
    app.client.dispatch(Action::Henchmen(input));
}

/// Whether it's open.
pub fn open(app: &App) -> bool {
    app.client.state().henchmen.editing.is_some()
}

/// The account of the henchman whose profile is open.
fn editing_account(app: &App) -> Option<String> {
    app.client
        .state()
        .henchmen
        .editing
        .as_ref()
        .map(|editing| editing.account.clone())
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Close => {
            app.call.hench_avatar_error = None;
            input(app, HenchInput::CloseProfile);
        }
        Event::Field(field, typed) => input(app, HenchInput::ProfileField(field, typed)),
        Event::Tag(tag) => input(app, HenchInput::ProfileTag(tag)),
        Event::Avatar(account, mime, bytes) => {
            if editing_account(app).as_deref() == Some(account.as_str()) {
                app.call.hench_avatar_error = None;
                input(app, HenchInput::ProfileAvatar(mime, bytes));
            }
        }
        Event::AvatarTooBig(account) => {
            if editing_account(app).as_deref() == Some(account.as_str()) {
                app.call.hench_avatar_error = Some((
                    account,
                    tr("That picture is over 10 MB: choose a smaller one.").to_owned(),
                ));
            }
        }
        Event::Random => input(app, HenchInput::ProfileRandom),
        Event::Save => input(app, HenchInput::SaveProfile),
        Event::PickAvatar => {
            // Whose profile it's picked for, kept with the pick.
            let Some(account) = editing_account(app) else {
                return Task::none();
            };
            app.call.hench_avatar_error = None;
            return Task::perform(
                async {
                    let file = rfd::AsyncFileDialog::new()
                        .set_title(tr("Choose an avatar"))
                        .add_filter(
                            "PNG, JPEG, GIF, WebP",
                            &["png", "jpg", "jpeg", "gif", "webp"],
                        )
                        .pick_file()
                        .await?;
                    let mime = match file
                        .path()
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .map(str::to_ascii_lowercase)
                        .as_deref()
                    {
                        Some("jpg" | "jpeg") => "image/jpeg",
                        Some("gif") => "image/gif",
                        Some("webp") => "image/webp",
                        _ => "image/png",
                    };
                    // Its size first, so a huge file isn't read at all; and
                    // again once read, in case it grew meanwhile.
                    let size = std::fs::metadata(file.path()).map_or(0, |meta| meta.len());
                    if size > AVATAR_MAX {
                        return Some(Err(()));
                    }
                    let bytes = file.read().await;
                    if bytes.len() as u64 > AVATAR_MAX {
                        return Some(Err(()));
                    }
                    Some(Ok((mime.to_owned(), bytes)))
                },
                move |picked| match picked {
                    Some(Ok((mime, bytes))) => message(Event::Avatar(account.clone(), mime, bytes)),
                    Some(Err(())) => message(Event::AvatarTooBig(account.clone())),
                    None => Message::Nothing,
                },
            );
        }
    }
    Task::none()
}

/// The dialog, over the window.
pub fn view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let editing = ctx.state.henchmen.editing.as_ref()?;
    let theme = ctx.look.theme;
    let close = message(Event::Close);
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look
            .dialog_head(t(format!("Edit {}'s profile", editing.name)), close.clone()),
    ];
    match &editing.loaded {
        None => {
            body.push(form::note(theme, tr("Reading the profile...")));
        }
        Some(Err(error)) => {
            body.push(form::error(theme, t(error)).into());
        }
        Some(Ok(())) => {
            let profile = &editing.draft.profile;
            let field = |id: &'static str,
                         label: &'static str,
                         value: &'a str,
                         part: ProfileField|
             -> Element<'a, Message> {
                form::field(theme, id, tr(label), value)
                    .on_input(move |typed| message(Event::Field(part, typed)))
                    .into()
            };
            body.push(field(
                "hench-name",
                "Display name",
                &profile.display_name,
                ProfileField::DisplayName,
            ));
            if let Some(nick) = &profile.nick {
                body.push(field(
                    "hench-nick",
                    "Nickname in this server",
                    nick,
                    ProfileField::Nick,
                ));
            }
            body.push(field("hench-bio", "Bio", &profile.bio, ProfileField::Bio));
            body.push(field(
                "hench-pronouns",
                "Pronouns",
                &profile.pronouns,
                ProfileField::Pronouns,
            ));
            // The avatar: a picture picked, or Random's.
            let mut avatar = row![action(
                theme,
                tr("Choose an avatar"),
                Kind::Plain,
                Some(message(Event::PickAvatar))
            )]
            .spacing(8)
            .align_y(iced::Alignment::Center);
            if editing.draft.avatar.is_some() {
                avatar = avatar.push(text(tr("New avatar ready")).size(14).color(theme.secondary));
            }
            body.push(avatar.into());
            if let Some((account, error)) = &ctx.call.hench_avatar_error
                && *account == editing.account
            {
                body.push(form::error(theme, error.as_str()).into());
            }
            // The server tag, among those it may wear.
            body.push(form::heading(theme, tr("SERVER TAG")));
            let kind = |on: bool| if on { Kind::Primary } else { Kind::Plain };
            let mut tags = row![action(
                theme,
                tr("None"),
                kind(profile.tag.is_none()),
                Some(message(Event::Tag(None)))
            )]
            .spacing(6);
            for (id, tag) in &profile.tags {
                tags = tags.push(action(
                    theme,
                    tag.as_str(),
                    kind(profile.tag.as_deref() == Some(id.as_str())),
                    Some(message(Event::Tag(Some(id.clone())))),
                ));
            }
            body.push(tags.wrap().into());
            if profile.tags.is_empty() {
                body.push(form::note(
                    theme,
                    tr("None of its servers has a tag to wear."),
                ));
            }
        }
    }
    if editing.busy {
        body.push(form::note(theme, tr("Saving...")));
    }
    match &editing.saved {
        Some(Ok(())) => body.push(text(tr("Saved.")).size(15).color(theme.text).into()),
        Some(Err(error)) => body.push(form::error(theme, t(error)).into()),
        None => {}
    }
    let ready = !editing.busy && matches!(editing.loaded, Some(Ok(())));
    body.push(form::buttons([
        action(theme, tr("Close"), Kind::Plain, Some(close.clone())).into(),
        action(
            theme,
            tr("All random"),
            Kind::Plain,
            ready.then(|| message(Event::Random)),
        )
        .into(),
        action(
            theme,
            tr("Save"),
            Kind::Primary,
            ready.then(|| message(Event::Save)),
        )
        .into(),
    ]));
    let width = WIDTH.min(ctx.look.window.width - 40.0).max(320.0);
    Some(ctx.look.framed(body, width, close))
}
