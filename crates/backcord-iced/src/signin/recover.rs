//! The sign-in card's screens for what Discord asks for besides a password,
//! as Discord's own pages word them: confirming a login from a new location
//! (the email's link, or the code texted to a phone number), a forgotten
//! password and the one-time login link it can send, taking back an account
//! whose email was changed, a report's review link, and a suspended account's
//! violations with the way to ask a review. Discord's links open its own
//! pages, which BACKCORD has no window for: the person copies the link
//! from the email and pastes it here (or BACKCORD is handed it, as the
//! `discord://` handler: it waits in the field until Continue). A password reset for an account with two-factor
//! authentication asks for its code, as Discord's "Multi-Factor
//! Authentication" step does. They are phases of
//! [`DiscordLink`](backcord_core::application::DiscordLink).

use backcord_core::application::{
    DiscordLink, Done, LinkIntent, PasswordKind, Recover, ResetMfa, Suspension,
};
use backcord_core::chat::{Appeal, MfaMethod, Standing, StandingState};

use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{Event, Icon, field, label, link};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Ctx,
    fonts::BOLD,
};

/// The fields, for focus and the tests.
pub const TEXT: &str = "sign-in-recover";
pub const NEW_PASSWORD: &str = "sign-in-new-password";
pub const NOTE: &str = "sign-in-review-note";

/// Discord's rules, and its Help Center's page on suspended accounts.
const TERMS: &str = "https://discord.com/terms";
const GUIDELINES: &str = "https://discord.com/guidelines";
const SUSPENDED_HELP: &str = "https://support.discord.com/hc/articles/6461420677527";

/// The phase's screen, for a phase of [`DiscordLink`] that has one.
pub(super) fn panel<'a>(cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    match cx.state.discord_link.as_ref()? {
        DiscordLink::Location {
            phone, error, sent, ..
        } => Some(match phone {
            // The email may be opened on the phone, whose browser confirms
            // the location on Discord's own page and spends the link: the
            // sign-in then only needs to go again, as Discord's does.
            None => column![
                entry(
                    cx,
                    Entry {
                        title: "Verify Login Location",
                        body: "It looks like you're logging in from a new location. We sent you an email with a link to verify it: copy the link from the email and paste it here.",
                        text: Some(("https://discord.com/authorize-ip#token=...", "Login link")),
                        password: false,
                        button: "Verify",
                        error: error.as_deref(),
                        sent: false,
                        resend: false,
                    },
                ),
                link(
                    cx.look.theme,
                    backcord_iced_kit::i18n::tr(
                        "Opened the link on your phone or in a browser? Log In again"
                    ),
                    Some(Message::SignIn(Event::DiscordLogin)),
                ),
            ]
            .spacing(12)
            .into(),
            Some(_) => entry(
                cx,
                Entry {
                    title: "Verify your phone number",
                    body: "We don't recognize this location. We sent a confirmation code to the phone number connected to this account. Enter the 6 digit code we sent to your phone.",
                    text: Some(("123456", "Code")),
                    password: false,
                    button: "Verify",
                    error: error.as_deref(),
                    sent: *sent,
                    resend: true,
                },
            ),
        }),
        DiscordLink::Recover(recover) => Some(match recover {
            Recover::Forgot { error } => {
                let mut card = entry(
                    cx,
                    Entry {
                        title: "Forgot your password?",
                        body: "Enter the email or phone number of your account. Discord sends you what you need to get back in.",
                        text: Some(("", "Email or Phone Number")),
                        password: false,
                        button: "Send",
                        error: error.as_deref(),
                        sent: false,
                        resend: false,
                    },
                );
                card = column![
                    card,
                    link(
                        cx.look.theme,
                        backcord_iced_kit::i18n::tr("I already have a link from Discord's email"),
                        Some(Message::SignIn(Event::OpenLink)),
                    ),
                ]
                .spacing(12)
                .into();
                card
            }
            Recover::Link {
                intent,
                phone,
                error,
                sent,
            } => {
                let (title, body, placeholder) = match (intent, phone) {
                    (_, Some(_)) => (
                        "Enter your confirmation code to reset your password",
                        "An SMS was sent to the phone number connected to this account.",
                        "123456",
                    ),
                    (LinkIntent::OneTimeLogin, None) => (
                        "Check your email for a login link",
                        "Copy the link from the email and paste it here to log in, no password needed.",
                        "https://discord.com/...#token=...",
                    ),
                    (LinkIntent::Reset, None) => (
                        "Check your email",
                        "We sent you a link to change your password: copy it from the email and paste it here.",
                        "https://discord.com/reset#token=...",
                    ),
                    (LinkIntent::Any, None) => (
                        "A link from Discord's email",
                        "Paste the link from an email Discord sent you: a login link, the link to recover an account whose email was changed, a password reset link or a report review link.",
                        "https://discord.com/...#token=...",
                    ),
                };
                entry(
                    cx,
                    Entry {
                        title,
                        body,
                        text: Some((placeholder, if phone.is_some() { "Code" } else { "Link" })),
                        password: false,
                        button: "Continue",
                        error: error.as_deref(),
                        sent: *sent,
                        resend: phone.is_some(),
                    },
                )
            }
            Recover::NewPassword { kind, error, .. } => {
                let revert = *kind == PasswordKind::Revert;
                let theme = cx.look.theme;
                let tr = backcord_iced_kit::i18n::tr;
                let mut intro = column![].spacing(6);
                if revert {
                    intro = intro.push(
                        text(tr(
                            "If the email on your Discord account has been changed either maliciously or in error, you've come to the right place! With this process, you can:",
                        ))
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                    );
                    for item in [
                        "Change your account back to the previous email address",
                        "Update your password",
                        "Remove any Multi-Factor Authentication methods on the account",
                        "Remove any phone number on the account",
                        "Invalidate existing recovery URLs for email changes to your account made after this one",
                    ] {
                        intro = intro.push(
                            text(format!("• {}", tr(item)))
                                .size(14)
                                .color(theme.secondary)
                                .width(Length::Fill),
                        );
                    }
                }
                let mut card = entry(
                    cx,
                    Entry {
                        title: if revert {
                            "Account Recovery"
                        } else {
                            "Change Your Password"
                        },
                        body: if revert {
                            ""
                        } else {
                            "Choose a new password, 8 to 72 characters long."
                        },
                        text: None,
                        password: true,
                        button: if revert {
                            "Start recovery process"
                        } else {
                            "Change Password"
                        },
                        error: error.as_deref(),
                        sent: false,
                        resend: false,
                    },
                );
                if revert {
                    card = column![intro, card].spacing(12).into();
                }
                card
            }
            Recover::Mfa(mfa) => reset_mfa(cx, mfa),
            Recover::Done(done) => {
                let theme = cx.look.theme;
                let tr = backcord_iced_kit::i18n::tr;
                let (title, body) = match done {
                    Done::Authorized => (
                        tr("Login location verified").to_owned(),
                        tr("You can log in now.").to_owned(),
                    ),
                    Done::Reviewed => (
                        tr("We have received your request.").to_owned(),
                        tr("Discord will take a second look at the report.").to_owned(),
                    ),
                    Done::Reverted(email) => (
                        tr("Account recovery successful!").to_owned(),
                        backcord_iced_kit::i18n::t(format!(
                            "Your account is now associated with {email} and your password change is complete. Any phone number, MFA devices, and active sessions have been deleted."
                        )),
                    ),
                };
                column![
                    cx.look.glyph(Icon::Check, 40, crate::style::good(theme)),
                    text(title).size(18).font(BOLD).color(theme.text),
                    text(body)
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                ]
                .spacing(8)
                .align_x(Alignment::Center)
                .into()
            }
        }),
        DiscordLink::Suspended(suspension) => Some(suspended(cx, suspension)),
        _ => None,
    }
}

/// What one phase asks: a title and words, a field for text (placeholder and
/// label) or the new password, its button, and the last try's error.
struct Entry<'a> {
    title: &'static str,
    body: &'static str,
    text: Option<(&'static str, &'static str)>,
    password: bool,
    button: &'static str,
    error: Option<&'a str>,
    /// A new code was texted, and the code can be texted again.
    sent: bool,
    resend: bool,
}

fn entry<'a>(cx: Ctx<'a>, entry: Entry<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let form = cx.sign_in;
    let tr = backcord_iced_kit::i18n::tr;
    let mut panel = column![text(tr(entry.title)).size(18).font(BOLD).color(theme.text)]
        .spacing(8)
        .width(Length::Fill);
    if !entry.body.is_empty() {
        panel = panel.push(
            text(tr(entry.body))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
        );
    }
    let ready = if entry.password {
        panel = panel.push(label(theme, tr("NEW PASSWORD")));
        panel = panel.push(
            field(
                theme,
                NEW_PASSWORD,
                "",
                &form.new_password,
                !form.show_password,
                true,
            )
            .on_input(|text| Message::SignIn(Event::RecoverPassword(text)))
            .on_submit(Message::SignIn(Event::RecoverStep)),
        );
        panel = panel.push(link(
            theme,
            if form.show_password {
                tr("Hide Password")
            } else {
                tr("View Password")
            },
            Some(Message::SignIn(Event::TogglePassword)),
        ));
        !form.new_password.is_empty()
    } else {
        let (placeholder, name) = entry.text.unwrap_or_default();
        panel = panel.push(label(theme, tr(name)));
        panel = panel.push(
            field(theme, TEXT, placeholder, &form.recover, false, true)
                .on_input(|text| Message::SignIn(Event::RecoverText(text)))
                .on_submit(Message::SignIn(Event::RecoverStep)),
        );
        !form.recover.trim().is_empty()
    };
    // What a link that acts at once does, before Continue.
    if let Some(does) = backcord_core::discord::email_link_does(&form.recover)
        && !entry.password
    {
        panel = panel.push(
            text(tr(does))
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
        );
    }
    if let Some(error) = entry.error {
        panel = panel
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)).width(Length::Fill));
    }
    if entry.sent {
        panel = panel.push(
            text(tr("We sent you a new code."))
                .size(14)
                .color(crate::style::good(theme)),
        );
    }
    panel = panel.push(
        action(
            theme,
            tr(entry.button),
            Kind::Primary,
            ready.then_some(Message::SignIn(Event::RecoverStep)),
        )
        .wide(40.0),
    );
    if entry.resend {
        panel = panel.push(link(
            theme,
            tr("Didn't get a code? Resend Code"),
            Some(Message::SignIn(Event::Resend)),
        ));
    }
    panel.into()
}

/// A password reset's two-factor step, as Discord's "Multi-Factor
/// Authentication" asks it: the code of the method in use (an
/// authenticator's, a texted one, a backup code), or the list of methods
/// to choose from. A passkey or security key is Windows' to ask for, once
/// Confirm is pressed.
fn reset_mfa<'a>(cx: Ctx<'a>, mfa: &'a ResetMfa) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let form = cx.sign_in;
    let tr = backcord_iced_kit::i18n::tr;
    let note = |words: String| {
        text(words)
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill)
    };
    let mut panel = column![
        text(tr("Multi-Factor Authentication"))
            .size(18)
            .font(BOLD)
            .color(theme.text),
        note(tr("This extra step shows it's really you.").to_owned()),
    ]
    .spacing(8)
    .width(Length::Fill);
    let asks = match mfa.method {
        None => {
            for method in &mfa.methods {
                let label = match method {
                    MfaMethod::App => "Use your authenticator app",
                    MfaMethod::Sms => "Use a code sent to your phone",
                    MfaMethod::Backup => "Use a backup code",
                    MfaMethod::Passkey => "Use a passkey or security key",
                    MfaMethod::Password => "Use your password",
                };
                panel = panel.push(
                    action(
                        theme,
                        tr(label),
                        Kind::Plain,
                        Some(Message::SignIn(Event::ResetMethod(*method))),
                    )
                    .wide(36.0),
                );
            }
            None
        }
        Some(MfaMethod::App) => Some((
            tr("Enter the 6-digit code from your authenticator app.").to_owned(),
            tr("6-digit code"),
        )),
        Some(MfaMethod::Sms) => Some((
            match &mfa.phone {
                Some(phone) => backcord_iced_kit::i18n::t(format!(
                    "Enter the 6-digit code Discord sent to {phone}."
                )),
                None => tr("Discord is sending a code to your phone.").to_owned(),
            },
            tr("6-digit code"),
        )),
        Some(MfaMethod::Backup) => Some((
            tr("Enter one of your 8-character backup codes. Each works only once.").to_owned(),
            tr("Backup code"),
        )),
        Some(MfaMethod::Passkey) if mfa.usable().any(|method| method == MfaMethod::Passkey) => {
            panel = panel.push(note(
                tr("Press Confirm, then use your passkey or security key in the window Windows shows.")
                    .to_owned(),
            ));
            None
        }
        Some(MfaMethod::Passkey | MfaMethod::Password) => {
            panel = panel.push(note(
                tr("Passkeys and security keys work in BACKCORD on Windows only. Use another method, or reset your password in Discord's app.")
                    .to_owned(),
            ));
            None
        }
    };
    if let Some((words, placeholder)) = &asks {
        panel = panel.push(note(words.clone())).push(
            field(theme, TEXT, placeholder, &form.recover, false, true)
                .on_input(|text| Message::SignIn(Event::RecoverText(text)))
                .on_submit(Message::SignIn(Event::RecoverStep)),
        );
    }
    if let Some(error) = &mfa.error {
        panel = panel
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)).width(Length::Fill));
    }
    let passkey = mfa.method == Some(MfaMethod::Passkey)
        && mfa.usable().any(|method| method == MfaMethod::Passkey);
    if asks.is_some() || passkey {
        panel = panel.push(
            action(
                theme,
                tr("Confirm"),
                Kind::Primary,
                (passkey || !form.recover.trim().is_empty())
                    .then_some(Message::SignIn(Event::RecoverStep)),
            )
            .wide(40.0),
        );
    }
    if mfa.method == Some(MfaMethod::Sms) && mfa.phone.is_some() {
        panel = panel.push(link(
            theme,
            tr("Didn't get a code? Resend Code"),
            Some(Message::SignIn(Event::Resend)),
        ));
    }
    if mfa.method.is_some() && mfa.methods.len() > 1 {
        panel = panel.push(link(
            theme,
            tr("Verify with something else"),
            Some(Message::SignIn(Event::ResetMethods)),
        ));
    }
    panel.into()
}

/// The suspended account: its standing as Discord words it, and each
/// violation with what Discord did and how to ask a review.
fn suspended<'a>(cx: Ctx<'a>, suspension: &'a Suspension) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let help = |words: &'static str, page: &str| {
        action(
            theme,
            tr(words),
            Kind::Plain,
            Some(Message::SignIn(Event::Help(page.to_owned()))),
        )
    };
    let mut panel = column![
        text(tr("Your account is suspended"))
            .size(18)
            .font(BOLD)
            .color(theme.danger_text),
        text(tr(
            "Due to serious policy violations, your account is permanently suspended. You can no longer use Discord."
        ))
        .size(14)
        .color(theme.secondary)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    if let Some(notice) = &suspension.notice {
        panel = panel.push(
            text(backcord_iced_kit::i18n::t(notice))
                .size(14)
                .color(crate::style::good(theme))
                .width(Length::Fill),
        );
    }
    if let Some(error) = &suspension.error {
        panel = panel
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)).width(Length::Fill));
    }
    match &suspension.standing {
        None => {
            panel = panel.push(
                text(tr("Discord's list of violations didn't load."))
                    .size(14)
                    .color(theme.muted),
            );
        }
        Some(Standing { state, violations }) => {
            if *state != StandingState::Suspended && violations.is_empty() {
                panel = panel.push(
                    text(tr("Your account doesn't have any active violations."))
                        .size(14)
                        .color(theme.muted),
                );
            }
            for violation in violations {
                panel = panel.push(violation_card(cx, violation));
            }
        }
    }
    panel
        .push(
            row![
                help("Terms of Service", TERMS),
                help("Community Guidelines", GUIDELINES),
                help("Learn more", SUSPENDED_HELP),
            ]
            .spacing(8)
            .wrap(),
        )
        .into()
}

fn violation_card<'a>(
    cx: Ctx<'a>,
    violation: &'a backcord_core::chat::Violation,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let form = cx.sign_in;
    let tr = backcord_iced_kit::i18n::tr;
    let mut card = column![
        text(backcord_iced_kit::i18n::t(format!(
            "You broke Discord's rules for {}",
            violation.description
        )))
        .size(16)
        .font(BOLD)
        .color(theme.text)
        .width(Length::Fill)
    ]
    .spacing(6);
    if !violation.actions.is_empty() {
        card = card.push(
            text(tr("WHAT THIS MEANS FOR YOU"))
                .size(12)
                .font(BOLD)
                .color(theme.muted),
        );
        for done in &violation.actions {
            card = card.push(text(done.as_str()).size(14).color(theme.text));
        }
    }
    let note = |words: &'static str| text(tr(words)).size(14).color(theme.secondary);
    match violation.appeal {
        Appeal::InApp if form.review.as_deref() == Some(violation.id.as_str()) => {
            let signals = [
                (0, "I didn't violate the policy"),
                (1, "The policy is too strict or unfair"),
                (2, "I don't agree with the penalty"),
                (3, "Something else"),
            ];
            card = card.push(note("Why are you asking for a review?"));
            for (signal, words) in signals {
                card = card.push(
                    action(
                        theme,
                        tr(words),
                        if form.signal == Some(signal) {
                            Kind::Primary
                        } else {
                            Kind::Plain
                        },
                        Some(Message::SignIn(Event::ReviewSignal(signal))),
                    )
                    .wide(36.0),
                );
            }
            card = card
                .push(
                    field(
                        theme,
                        NOTE,
                        tr("What would you like us to know?"),
                        &form.note,
                        false,
                        true,
                    )
                    .on_input(|text| Message::SignIn(Event::ReviewNote(text))),
                )
                .push(
                    action(
                        theme,
                        tr("Submit"),
                        Kind::Primary,
                        form.signal
                            .filter(|_| !form.review_sent)
                            .map(|_| Message::SignIn(Event::ReviewSend)),
                    )
                    .wide(40.0),
                );
        }
        Appeal::InApp => {
            card = card.push(note("Did we make a mistake?")).push(action(
                theme,
                tr("Request a review"),
                Kind::Plain,
                Some(Message::SignIn(Event::ReviewOpen(violation.id.clone()))),
            ));
        }
        Appeal::Pending => card = card.push(note("You requested a review of this violation.")),
        Appeal::Upheld => card = card.push(note("Discord reviewed this violation and kept it.")),
        Appeal::Removed => card = card.push(note("Discord removed this violation after a review.")),
        Appeal::Web => {
            card = card.push(note("Did we make a mistake?")).push(action(
                theme,
                tr("Request a review"),
                Kind::Plain,
                Some(Message::SignIn(Event::Help(
                    "https://support.discord.com/hc/requests/new".to_owned(),
                ))),
            ));
        }
        Appeal::AgeCheck | Appeal::No => {}
    }
    container(card.width(Length::Fill))
        .padding(12)
        .width(Length::Fill)
        .style({
            let (sunken, line) = (theme.sunken, theme.line);
            move |_| crate::style::outlined(sunken, line, 8.0)
        })
        .into()
}
