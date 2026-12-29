//! Go back one version, on Settings' Updates page: a button finds which
//! release that is, a question names it with what it doesn't read of what
//! this version keeps, and only its answer downloads it, as an update is
//! (`src/update/go_back.rs`). Nothing is looked for before the button is
//! pressed.

use iced::{
    Element,
    widget::{column, text},
};

use super::Event;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    desktop::{self, Earlier, Leaving, UpdateStatus},
    fonts::{BOLD, SEMIBOLD},
    form,
    theme::Theme,
};

/// Where going back has got to, while Settings is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GoingBack {
    #[default]
    Not,
    /// The releases are being looked at.
    Looking,
    /// The question, with the release it would go back to.
    Asking(Earlier),
    /// There's none to go back to here, and why, in English.
    Refused(String),
}

/// The button was pressed: finds the release, looking at the list first if
/// there's none yet.
pub(super) fn ask(app: &mut App) {
    let Some(updates) = desktop::desktop().updates() else {
        return;
    };
    let Some(settings) = app.win.settings.get_mut() else {
        return;
    };
    settings.going_back = GoingBack::Looking;
    if updates.earlier(&super::choices(&app.layout)).is_none() {
        super::look_for_updates(app, false);
    }
    looked(app);
}

/// The releases may be known now: the question, if it waits for them.
pub(super) fn looked(app: &mut App) {
    let Some(updates) = desktop::desktop().updates() else {
        return;
    };
    let Some(settings) = app.win.settings.get_mut() else {
        return;
    };
    if settings.going_back != GoingBack::Looking {
        return;
    }
    let choices = super::choices(&app.layout);
    let shown = updates.shown(&choices);
    if shown.status != UpdateStatus::Checking {
        settings.going_back = found(updates.earlier(&choices), shown.error);
    }
}

/// What the look comes to: `failed` says why it has no list.
fn found(earlier: Option<Result<Earlier, String>>, failed: String) -> GoingBack {
    match earlier {
        Some(Ok(earlier)) => GoingBack::Asking(earlier),
        Some(Err(why)) => GoingBack::Refused(why),
        None => GoingBack::Refused(failed),
    }
}

/// The question's yes: the release it named is downloaded and checked.
pub(super) fn go(app: &mut App) {
    let Some(updates) = desktop::desktop().updates() else {
        return;
    };
    let Some(settings) = app.win.settings.get_mut() else {
        return;
    };
    if let GoingBack::Asking(earlier) = std::mem::take(&mut settings.going_back) {
        updates.go_back(&earlier.tag, &super::choices(&app.layout));
    }
}

/// The question's no.
pub(super) fn stay(app: &mut App) {
    if let Some(settings) = app.win.settings.get_mut() {
        settings.going_back = GoingBack::Not;
    }
}

/// Another version is about to take this one's place. An update notes this
/// one, as the one to go back to, once it's in place ([`ran_before`]): it may
/// still fail. An earlier one won't notify of this one, just left, nor put its
/// banner up; its Updates page still offers it. With a newer one out
/// (`newer`), it tells of that as ever.
pub(super) fn note_leaving(app: &mut App, leaving: Leaving, newer: bool) {
    let root = app.client.root();
    let prefs = &mut app.layout.prefs;
    if leaving.back && !newer {
        crate::layout::store(root, "announced_update", &leaving.tag);
        crate::layout::store(root, "dismissed_update", &leaving.tag);
        prefs.announced_update = Some(leaving.tag.clone());
        prefs.dismissed_update = Some(leaving.tag);
    }
}

/// Notes that the version `tag` ran here before the one now in place, in
/// `layout.json` at once: before the window reads it, or after it's gone.
pub fn ran_before(root: &std::path::Path, tag: &str) {
    crate::layout::store(root, "ran_before", tag);
    crate::layout::flush_all();
}

/// Notes that the version `tag` was left by itself, as it kept failing
/// (`src/update/trial.rs`): the one before, which reads this as it starts,
/// takes it for skipped. Only these keys change, so what else the version left
/// wrote stays for whichever reads it.
pub fn left_behind(root: &std::path::Path, tag: &str) {
    for key in ["skipped_update", "announced_update", "dismissed_update"] {
        crate::layout::store(root, key, tag);
    }
    crate::layout::flush_all();
}

/// The page's part: the button, or the question it asks.
pub fn part<'a>(theme: &Theme, state: &GoingBack) -> Element<'a, Message> {
    let tr = backcord_iced_kit::i18n::tr;
    let t = backcord_iced_kit::i18n::t;
    let GoingBack::Asking(earlier) = state else {
        let looking = *state == GoingBack::Looking;
        form::note_name(tr("Go back one version"));
        let mut words = column![
            text(tr("Go back one version"))
                .size(16)
                .font(BOLD)
                .color(theme.text),
            form::note(
                theme,
                tr(
                    "If this version gives you trouble, BACKCORD can return to the one before. It asks you first."
                )
            ),
        ]
        .spacing(4);
        if looking {
            words = words.push(form::note(theme, tr("Looking for the version before…")));
        }
        if let GoingBack::Refused(why) = state {
            words = words.push(form::error(theme, t(why.clone())));
        }
        return form::beside(
            words,
            action(
                theme,
                tr("Go back…"),
                Kind::Plain,
                (!looking).then_some(Message::Updates(Event::AskGoBack)),
            ),
        );
    };
    let mut question = column![
        text(t(format!("Go back to BACKCORD {}?", earlier.tag)))
            .size(16)
            .font(BOLD)
            .color(theme.text),
        form::note(
            theme,
            tr(if earlier.ran_here {
                "It's the version this PC ran before."
            } else {
                "It's the release before this one. BACKCORD doesn't know whether it ran on this PC."
            })
        ),
        form::note(
            theme,
            t(format!(
                "{} MB, with its signature checked as an update's is. BACKCORD restarts when it's done.",
                earlier.megabytes
            ))
        ),
        form::note(
            theme,
            tr(
                "Your login and settings stay. The settings that version doesn't have are kept for when you update again."
            )
        ),
    ]
    .spacing(8);
    if !earlier.unread.is_empty() {
        question = question.push(
            text(tr("What changes until you update again"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text),
        );
        for &words in &earlier.unread {
            question = question.push(form::note(theme, format!("\u{2022} {}", tr(words))));
        }
    }
    question
        .push(form::buttons([
            action(
                theme,
                tr("Go back and restart"),
                Kind::Primary,
                Some(Message::Updates(Event::GoBack)),
            )
            .into(),
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(Message::Updates(Event::Stay)),
            )
            .into(),
        ]))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earlier() -> Earlier {
        Earlier {
            tag: "v1.9.8".into(),
            ran_here: true,
            megabytes: 60,
            unread: vec!["Stalking's logs are sealed."],
        }
    }

    #[test]
    fn the_look_ends_in_a_question_or_a_reason() {
        assert_eq!(
            found(Some(Ok(earlier())), String::new()),
            GoingBack::Asking(earlier())
        );
        assert_eq!(
            found(Some(Err("none".into())), String::new()),
            GoingBack::Refused("none".into())
        );
        assert_eq!(
            found(None, "no network".into()),
            GoingBack::Refused("no network".into())
        );
    }

    /// The messages a click on `label` of the part sends.
    fn clicked(state: &GoingBack, label: &str) -> Vec<Message> {
        let theme = crate::themes::theme("backdoor", &backcord_core::theme::BACKDOOR);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(640.0, 600.0),
            part(&theme, state),
        );
        ui.click(label).expect("its button");
        ui.into_messages().collect()
    }

    #[test]
    fn only_the_questions_yes_goes_back() {
        assert!(matches!(
            clicked(&GoingBack::Not, "Go back…").as_slice(),
            [Message::Updates(Event::AskGoBack)]
        ));
        assert!(clicked(&GoingBack::Looking, "Go back…").is_empty());
        let asking = GoingBack::Asking(earlier());
        assert!(matches!(
            clicked(&asking, "Go back and restart").as_slice(),
            [Message::Updates(Event::GoBack)]
        ));
        assert!(matches!(
            clicked(&asking, "Cancel").as_slice(),
            [Message::Updates(Event::Stay)]
        ));
    }

    #[test]
    fn an_update_notes_the_version_it_leaves_once_in_place() {
        let folder = tempfile::tempdir().unwrap();
        ran_before(folder.path(), "v1.9.8");
        let prefs = crate::layout::Layout::read(folder.path()).prefs;
        assert_eq!(prefs.ran_before.as_deref(), Some("v1.9.8"));
    }

    /// What the version left wrote stays, and the one before reads it: a key
    /// it doesn't know is no reason to lose the others.
    #[test]
    fn a_version_left_by_itself_is_skipped_and_the_settings_stay() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("layout.json");
        std::fs::write(
            &file,
            r#"{"update_nightlies": true, "from_a_newer_version": {"a": [1]}}"#,
        )
        .unwrap();
        left_behind(folder.path(), "v2.0.0");
        let prefs = crate::layout::Layout::read(folder.path()).prefs;
        assert_eq!(prefs.skipped_update.as_deref(), Some("v2.0.0"));
        assert_eq!(prefs.announced_update.as_deref(), Some("v2.0.0"));
        assert_eq!(prefs.dismissed_update.as_deref(), Some("v2.0.0"));
        assert!(prefs.update_nightlies);
        let kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(kept["from_a_newer_version"]["a"][0], 1);
    }

    #[test]
    fn a_ready_update_notes_nothing_and_going_back_quiets_the_one_left() {
        let (mut app, _folder) = crate::tests::preview();
        app.layout.prefs.ran_before = Some("v1.9.8".into());
        let leaving = |back| Leaving {
            tag: "v1.9.9".into(),
            back,
        };
        note_leaving(&mut app, leaving(false), false);
        let prefs = &app.layout.prefs;
        assert_eq!(
            prefs.ran_before.as_deref(),
            Some("v1.9.8"),
            "it may still fail"
        );
        assert_eq!(prefs.dismissed_update, None);

        note_leaving(&mut app, leaving(true), true);
        assert_eq!(
            app.layout.prefs.dismissed_update, None,
            "a newer one is out"
        );
        note_leaving(&mut app, leaving(true), false);
        let prefs = &app.layout.prefs;
        assert_eq!(prefs.ran_before.as_deref(), Some("v1.9.8"));
        assert_eq!(prefs.dismissed_update.as_deref(), Some("v1.9.9"));
        assert_eq!(prefs.announced_update.as_deref(), Some("v1.9.9"));
        assert_eq!(prefs.skipped_update, None, "Updates still offers it");
    }
}
