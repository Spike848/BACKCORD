//! Create a server (`state.new_server`), as Discord's Add a Server is
//! laid out: Create My Own and Discord's templates, or a template's link
//! or code; who it's for; a template's preview; then its icon and name.
//! Everything it shows and holds is the core's.

use backcord_core::application::{NewServerAction, NewServerStep, SERVER_TEMPLATES};
use backcord_iced_kit::{
    i18n::{t, tr},
    widgets::scroll_view,
};
use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{Event, NARROW, View, message};
use crate::{
    app::Message,
    controls::{Kind, action},
    dialog::buttons,
    fonts::BOLD,
    form,
};

/// The fields' ids.
pub(super) const NAME_FIELD: &str = "new-server-name";
const CODE_FIELD: &str = "new-server-template";
/// A choice's height.
const BUTTON: f32 = 40.0;
/// How tall a template's channels get before they scroll.
const CHANNELS_HEIGHT: f32 = 240.0;

/// The chosen icon's side.
const ICON: f32 = 72.0;

/// The picture chosen for the icon, cut square: read once for each file
/// chosen; none for one that doesn't read. Edit Group shows its own so too.
pub(super) fn chosen_icon(path: &str) -> Option<iced::advanced::image::Handle> {
    use std::cell::RefCell;
    type Made = Option<(String, Option<iced::advanced::image::Handle>)>;
    thread_local! {
        static MADE: RefCell<Made> = const { RefCell::new(None) };
    }
    MADE.with_borrow_mut(|made| {
        if made.as_ref().is_none_or(|(of, _)| of != path) {
            // Twice its size, sharp on a scaled screen.
            let picture = crate::rail::square_picture(path, 2 * ICON as u32);
            *made = Some((path.to_owned(), picture));
        }
        made.as_ref().and_then(|(_, picture)| picture.clone())
    })
}

fn act(action: NewServerAction) -> Message {
    message(Event::NewServer(action))
}

/// A choice filling the dialog's width.
fn wide<'a>(
    theme: &backcord_iced_kit::theme::Theme,
    label: impl Into<std::borrow::Cow<'a, str>>,
    on: Message,
) -> Element<'a, Message> {
    action(theme, label, Kind::Plain, Some(on))
        .wide(BUTTON)
        .into()
}

impl<'a> View<'a> {
    pub(super) fn new_server_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.new_server.as_ref()?;
        let theme = self.cx.look.theme;
        let close = act(NewServerAction::Close);
        let mut body = Vec::new();
        let mut foot: Vec<Element<'a, Message>> = Vec::new();
        let back = || {
            action(
                theme,
                tr("Back"),
                Kind::Ghost,
                Some(act(NewServerAction::Back)),
            )
            .into()
        };
        match dialog.step {
            NewServerStep::Start => {
                body.extend([
                    self.cx.look.dialog_head(tr("Create Your Server"), close.clone()),
                    form::note(
                        theme,
                        tr("Your server is where you and your friends hang out. Make yours and start talking."),
                    ),
                    wide(theme, tr("Create My Own"), act(NewServerAction::CreateOwn)),
                    form::heading(theme, tr("START FROM A TEMPLATE")),
                ]);
                for (name, code) in SERVER_TEMPLATES {
                    body.push(wide(
                        theme,
                        tr(name),
                        act(NewServerAction::Template(code.to_owned())),
                    ));
                }
                body.extend([
                    form::heading(theme, tr("TEMPLATE LINK")),
                    row![
                        form::field(
                            theme,
                            CODE_FIELD,
                            "https://discord.new/hgM48av5Q69A",
                            &dialog.code
                        )
                        .padding([8.0, 10.0])
                        .on_input(|typed| act(NewServerAction::Code(typed)))
                        .on_submit(act(NewServerAction::Template(dialog.code.clone()))),
                        action(
                            theme,
                            tr("Preview"),
                            Kind::Plain,
                            (dialog.looking_up.is_none() && !dialog.code.trim().is_empty())
                                .then(|| act(NewServerAction::Template(dialog.code.clone()))),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into(),
                ]);
                if dialog.looking_up.is_some() {
                    body.push(form::note(theme, tr("Looking up the template...")));
                }
                body.push(
                    row![
                        text(tr("Have an invite already?"))
                            .size(16)
                            .font(BOLD)
                            .color(theme.text),
                        action(
                            theme,
                            tr("Join a Server"),
                            Kind::Plain,
                            Some(act(NewServerAction::Join))
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
            NewServerStep::About => {
                body.extend([
                    self.cx.look.dialog_head(tr("Tell Us More About Your Server"), close.clone()),
                    form::note(
                        theme,
                        tr("In order to help you with your setup, is your new server for just a few friends or a larger community?"),
                    ),
                    wide(theme, tr("For me and my friends"), act(NewServerAction::About(false))),
                    wide(theme, tr("For a club or community"), act(NewServerAction::About(true))),
                ]);
                foot.push(back());
            }
            NewServerStep::Template => {
                let template = dialog.template.as_ref()?;
                body.push(
                    self.cx
                        .look
                        .dialog_head(template.name.as_str(), close.clone()),
                );
                if let Some(description) = &template.description {
                    body.push(form::note(theme, description.as_str()));
                }
                body.push(form::note(
                    theme,
                    t(format!("Used {} times", template.usage_count)),
                ));
                let mut channels = column![].spacing(2);
                for (kind, name) in &template.channels {
                    channels = channels.push(match kind {
                        4 => form::heading(theme, name.to_uppercase()),
                        2 => text(format!("🔊 {name}"))
                            .size(14)
                            .color(theme.secondary)
                            .into(),
                        _ => text(format!("# {name}"))
                            .size(14)
                            .color(theme.secondary)
                            .into(),
                    });
                }
                body.push(
                    container(
                        scroll_view(channels.padding(iced::Padding::ZERO.right(12)))
                            .width(Length::Fill),
                    )
                    .max_height(CHANNELS_HEIGHT)
                    .into(),
                );
                if !template.roles.is_empty() {
                    body.push(form::note(
                        theme,
                        t(format!("Roles: {}", template.roles.join(", "))),
                    ));
                }
                foot.push(back());
                foot.push(
                    action(
                        theme,
                        tr("Use This Template"),
                        Kind::Primary,
                        Some(act(NewServerAction::Create)),
                    )
                    .into(),
                );
            }
            NewServerStep::Customize => {
                body.extend([
                    self.cx.look.dialog_head(tr("Customize Your Server"), close.clone()),
                    form::note(
                        theme,
                        tr("Give your new server a personality with a name and an icon. You can always change it later."),
                    ),
                ]);
                // The server as the rail will show it: the picture chosen,
                // or the name's letters as it's typed.
                let picture = dialog.icon.as_deref().and_then(chosen_icon);
                let words = match dialog.icon.as_deref() {
                    None => tr("No icon").to_owned(),
                    Some(path) => std::path::Path::new(path)
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                };
                let (ground, radius) = (theme.sunken, crate::rail::icon_radius(ICON * 0.3));
                let face: Element<'a, Message> = match picture {
                    Some(picture) => crate::widgets::Pic::square(picture, ICON)
                        .radius(radius)
                        .into(),
                    None => container(
                        text(crate::rail::server_initials(&dialog.name))
                            .size(26)
                            .font(BOLD)
                            .color(theme.text),
                    )
                    .center(ICON)
                    .style(move |_| crate::style::rounded(ground, radius))
                    .into(),
                };
                let mut choose = row![
                    iced::widget::mouse_area(face)
                        .interaction(iced::mouse::Interaction::Pointer)
                        .on_press(message(Event::NewServerIcon)),
                    container(form::note::<Message>(theme, words)).width(Length::Fill),
                    action(
                        theme,
                        tr("Upload"),
                        Kind::Plain,
                        Some(message(Event::NewServerIcon))
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center);
                if dialog.icon.is_some() {
                    choose = choose.push(action(
                        theme,
                        tr("Remove"),
                        Kind::Ghost,
                        Some(act(NewServerAction::Icon(None))),
                    ));
                }
                body.extend([
                    form::heading(theme, tr("ICON")),
                    choose.into(),
                    form::heading(theme, tr("SERVER NAME")),
                    form::field(theme, NAME_FIELD, "", &dialog.name)
                        .padding([8.0, 10.0])
                        .on_input(|typed| act(NewServerAction::Name(typed)))
                        .on_submit(act(NewServerAction::Create))
                        .into(),
                ]);
                if dialog.creating {
                    body.push(form::note(theme, tr("Making the server...")));
                }
                foot.push(back());
                foot.push(
                    action(
                        theme,
                        tr("Create"),
                        Kind::Primary,
                        (!dialog.creating).then(|| act(NewServerAction::Create)),
                    )
                    .into(),
                );
            }
        }
        if let Some(error) = &dialog.error {
            body.push(form::note_in(t(error), theme.danger_text));
        }
        if !foot.is_empty() {
            body.push(buttons(foot));
        }
        // Each step slides in, as Phoenix's do (with its animations on).
        let step = match dialog.step {
            NewServerStep::Start => 0,
            NewServerStep::About => 1,
            NewServerStep::Template => 2,
            NewServerStep::Customize => 3,
        };
        let body = crate::widgets::motion::slide(column(body).spacing(12), step);
        Some(self.cx.look.framed([body], NARROW, close))
    }
}
