//! The "mp4" plug-ins' part in the core: Change HypeSquad.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn changing_the_hypesquad_house_goes_to_discord_and_says_how_it_went() {
    let mut app = connected();
    assert!(
        app.dispatch(Action::SetHypesquad(Some(1))).is_empty(),
        "not signed in to Discord"
    );
    app.state.discord_user = Some("1".into());
    assert!(matches!(
        app.dispatch(Action::SetHypesquad(Some(2))).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::Hypesquad(Some(2))
        ))]
    ));
    assert!(matches!(
        app.dispatch(Action::SetHypesquad(None)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::Hypesquad(None)
        ))]
    ));
    assert!(
        app.dispatch(Action::SetHypesquad(Some(4))).is_empty(),
        "no such house"
    );
    let _ = app.apply(Event::HypesquadSet {
        house: Some(2),
        error: None,
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("You're now in HypeSquad Brilliance.")
    );
    let _ = app.apply(Event::HypesquadSet {
        house: None,
        error: Some("no".into()),
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't change your HypeSquad house: no")
    );
}
