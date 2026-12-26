//! Discord's register form on the sign-in card, as its register page
//! asks: an email, a display name, a username Discord checks as it's
//! typed, a password, a date of birth and the terms agreed to. Continue
//! sends it through the core, which shows Discord's captcha and links the
//! new account; what Discord finds wrong shows under its field. Discord's
//! own page stays a link away, in the browser.

use backcord_core::application::{DiscordLink, NewAccount, Secret};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::{Event, field_look, forget, link};
use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{Kind, action, field},
    ctx::Ctx,
    pictures::Icon,
    theme::Theme,
};

/// The form's fields, for focus and the tests.
pub const EMAIL: &str = "register-email";
pub const DISPLAY_NAME: &str = "register-display-name";
pub const USERNAME: &str = "register-username";
pub const PASSWORD: &str = "register-password";
pub const DAY: &str = "register-day";
pub const MONTH: &str = "register-month";
pub const YEAR: &str = "register-year";

/// One of the form's text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Email,
    DisplayName,
    Username,
    Password,
    Day,
    Month,
    Year,
}

/// The register form as it's filled in.
#[derive(Clone, Default)]
pub struct Form {
    pub email: String,
    pub display_name: String,
    pub username: String,
    pub password: String,
    pub day: String,
    pub month: String,
    pub year: String,
    pub consent: bool,
    pub show_password: bool,
}

impl Form {
    pub fn set(&mut self, which: Field, words: String) {
        // The date's fields take digits only.
        let digits = |words: String, most: usize| -> String {
            words
                .chars()
                .filter(char::is_ascii_digit)
                .take(most)
                .collect()
        };
        match which {
            Field::Email => self.email = words,
            Field::DisplayName => self.display_name = words,
            Field::Username => self.username = words,
            Field::Password => self.password = words,
            Field::Day => self.day = digits(words, 2),
            Field::Month => self.month = digits(words, 2),
            Field::Year => self.year = digits(words, 4),
        }
    }

    /// The form as the core sends it.
    pub fn account(&self) -> NewAccount {
        NewAccount {
            email: self.email.clone(),
            display_name: self.display_name.clone(),
            username: self.username.clone(),
            password: Secret::new(self.password.clone()),
            day: self.day.clone(),
            month: self.month.clone(),
            year: self.year.clone(),
            consent: self.consent,
        }
    }

    /// Lets go of the password typed.
    pub fn forget(&mut self) {
        forget(&mut self.password);
    }
}

/// The form on the card: its fields, each with Discord's word about it,
/// the terms, Continue, and the ways out.
pub fn view<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let state = cx.state;
    let Some(form) = &cx.sign_in.register else {
        return column![].into();
    };
    let open = !state.busy;
    let errors = &state.registration;
    let input = |id: &'static str,
                 hint: &'a str,
                 value: &'a str,
                 secret: bool,
                 which: Field|
     -> Element<'a, Message> {
        let mut input = field(theme, id, hint, value, secret, open).style(field_look(theme, open));
        if open {
            input = input
                .on_input(move |words| Message::SignIn(Event::RegisterText(which, words)))
                .on_submit(Message::SignIn(Event::RegisterSend));
        }
        input.into()
    };
    let said = |key: &str| -> Option<Element<'a, Message>> {
        errors.error(key).map(|words| {
            crate::form::error(theme, backcord_iced_kit::i18n::t(words))
                .width(Length::Fill)
                .into()
        })
    };
    let part = |name: &'a str, needed: bool, parts: Vec<Element<'a, Message>>| {
        let mut part = column![label(theme, name, needed)]
            .spacing(8)
            .width(Length::Fill);
        for each in parts {
            part = part.push(each);
        }
        part
    };
    let tr = backcord_iced_kit::i18n::tr;
    let mut side = column![
        text(tr("Create an account"))
            .size(24)
            .font(crate::fonts::SEMIBOLD)
            .color(theme.text)
            .align_x(Alignment::Center)
            .width(Length::Fill),
    ]
    .spacing(16)
    .width(Length::Fill);

    let mut email = vec![input(EMAIL, "", &form.email, false, Field::Email)];
    email.extend(said("email"));
    side = side.push(part(tr("Email"), true, email));

    let mut display = vec![
        input(
            DISPLAY_NAME,
            "",
            &form.display_name,
            false,
            Field::DisplayName,
        ),
        hint(
            theme,
            tr("This is how others see you. You can use special characters and emoji."),
        ),
    ];
    display.extend(said("global_name"));
    side = side.push(part(tr("Display Name"), false, display));

    let mut username = vec![input(USERNAME, "", &form.username, false, Field::Username)];
    username.extend(availability(cx, &form.username));
    username.extend(said("username"));
    side = side.push(part(tr("Username"), true, username));

    let eye = cx
        .look
        .icon_button(
            if form.show_password {
                Icon::EyeOff
            } else {
                Icon::Eye
            },
            tr(if form.show_password {
                "Hide Password"
            } else {
                "View Password"
            }),
            Message::SignIn(Event::RegisterTogglePassword),
        )
        .size(36.0, 18)
        .ink(theme.muted);
    let mut password = vec![
        row![
            container(input(
                PASSWORD,
                "",
                &form.password,
                !form.show_password,
                Field::Password
            ))
            .width(Length::Fill),
            eye
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
    ];
    password.extend(said("password"));
    side = side.push(part(tr("Password"), true, password));

    let date = |id, hint, value, which| container(input(id, hint, value, false, which));
    let mut born = vec![
        row![
            date(DAY, tr("Day"), &form.day, Field::Day).width(Length::FillPortion(1)),
            date(MONTH, tr("Month"), &form.month, Field::Month).width(Length::FillPortion(1)),
            date(YEAR, tr("Year"), &form.year, Field::Year).width(Length::FillPortion(2)),
        ]
        .spacing(8)
        .into(),
    ];
    let typed = !(form.day.is_empty() || form.month.is_empty() || form.year.len() < 4);
    if typed && form.account().date_of_birth().is_none() {
        born.push(
            crate::form::error(theme, tr("That isn't a day of the calendar."))
                .width(Length::Fill)
                .into(),
        );
    }
    born.extend(said("date_of_birth"));
    side = side.push(part(tr("Date of Birth"), true, born));

    // Discord's terms, ticked by the box or its words.
    let terms = button(
        row![
            cx.look.checkbox(form.consent, false),
            text(tr(
                "I have read and agree to Discord's Terms of Service and Privacy Policy."
            ))
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(0)
    .width(Length::Fill)
    .on_press_maybe(open.then_some(Message::SignIn(Event::RegisterConsent)))
    .style(|_, _| button::Style::default())
    .by_keys_as(
        tr("I have read and agree to Discord's Terms of Service and Privacy Policy."),
        crate::widgets::press::Role::Switch(form.consent),
        theme.text,
        open,
    );
    let mut consent = column![terms].spacing(8).width(Length::Fill);
    if let Some(words) = said("consent") {
        consent = consent.push(words);
    }
    side = side.push(consent);
    side = side.push(link(
        theme,
        tr("Read Discord's Terms of Service"),
        Some(Message::SignIn(Event::Help(TERMS.into()))),
    ));

    for words in errors.other_errors() {
        side = side
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(words)).width(Length::Fill));
    }
    if let Some(DiscordLink::Failed(note)) = &state.discord_link {
        side = side
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(note)).width(Length::Fill));
    }
    let ready = open && form.account().ready();
    side = side.push(
        action(
            theme,
            if state.busy {
                tr("Connecting...")
            } else {
                tr("Continue")
            },
            Kind::Primary,
            ready.then_some(Message::SignIn(Event::RegisterSend)),
        )
        .wide(44.0),
    );
    side = side
        .push(link(
            theme,
            tr("Register on Discord's page in the browser instead"),
            Some(Message::SignIn(Event::RegisterBrowser)),
        ))
        .push(link(
            theme,
            tr("Already have an account?"),
            Some(Message::SignIn(Event::RegisterLeave)),
        ));
    side.into()
}

/// Discord's Terms of Service.
pub const TERMS: &str = "https://discord.com/terms";

/// Whether the username typed can be had: while Discord's answer is
/// awaited, and once it's in.
fn availability<'a>(cx: Ctx<'a>, typed: &str) -> Option<Element<'a, Message>> {
    let theme = cx.look.theme;
    let check = cx.state.registration.username.as_ref()?;
    if check.name != typed.trim() {
        return None;
    }
    let tr = backcord_iced_kit::i18n::tr;
    let (words, ink) = match check.free {
        None => (tr("Checking..."), theme.muted),
        Some(true) => (
            tr("Nice! This username is available."),
            crate::style::good(theme),
        ),
        Some(false) => (
            tr(
                "This username is unavailable. Try adding numbers, letters, underscores _ , or periods.",
            ),
            theme.danger_text,
        ),
    };
    Some(text(words).size(14).color(ink).width(Length::Fill).into())
}

/// A field's name over it, wrapping in its column, with the red star of
/// one that can't be left empty.
fn label<'a>(theme: &Theme, words: &'a str, needed: bool) -> Element<'a, Message> {
    let name = text(words)
        .size(14)
        .font(crate::fonts::SEMIBOLD)
        .color(theme.secondary);
    if !needed {
        return name.width(Length::Fill).into();
    }
    row![
        name,
        text("*")
            .size(14)
            .font(crate::fonts::BOLD)
            .color(theme.danger_text),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}

/// Words under a field, in the secondary ink.
fn hint<'a>(theme: &Theme, words: &'a str) -> Element<'a, Message> {
    text(words)
        .size(12)
        .color(theme.secondary)
        .width(Length::Fill)
        .into()
}
