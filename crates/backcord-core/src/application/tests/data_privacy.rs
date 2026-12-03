//! The Discord account's data request, consents and email settings.

use super::*;
use crate::application::{DataInput, REQUEST_KINDS, RequestBlock};
use crate::chat::{AccountInfo, Consent, Consents, DataAnswer, DataAsk, EmailSettings, Harvest};

fn input(app: &mut Application, input: DataInput) -> Vec<Effect> {
    app.dispatch(Action::Data(input))
}

fn asked(effects: Vec<Effect>) -> Option<DataAsk> {
    match <[_; 1]>::try_from(effects).ok()? {
        [Effect::Backend(Command::Discord(DiscordCommand::Data(ask)))] => Some(ask),
        _ => None,
    }
}

fn harvest(again_at: Option<u64>) -> Harvest {
    Harvest {
        pending: true,
        delivered: false,
        email: "alice@example.org".into(),
        again_at,
        staff: false,
    }
}

#[test]
fn the_privacy_page_reads_the_request_and_the_consents_once_at_a_time() {
    let mut app = discord_server();
    let effects = input(&mut app, DataInput::LoadPrivacy);
    assert_eq!(effects.len(), 2);
    assert!(input(&mut app, DataInput::LoadPrivacy).is_empty());
    app.apply(Event::Data(DataAnswer::Harvest(Ok(None))));
    app.apply(Event::Data(DataAnswer::Consents(Ok(Consents {
        personalization: true,
        usage_statistics: false,
    }))));
    let data = &app.state.data_privacy;
    assert_eq!(data.harvest.value, Some(None));
    assert!(data.consents.value.unwrap().personalization);
    assert!(!data.consents.loading);
}

#[test]
fn asking_for_the_data_takes_the_kinds_chosen_and_then_holds_off_the_next() {
    let mut app = discord_server();
    input(&mut app, DataInput::LoadPrivacy);
    app.apply(Event::Data(DataAnswer::Harvest(Ok(None))));
    input(&mut app, DataInput::Request(true));
    let dialog = app.state.data_privacy.request.clone().unwrap();
    assert_eq!(dialog.chosen, [true; REQUEST_KINDS.len()]);
    input(&mut app, DataInput::Kind(0));
    input(&mut app, DataInput::Kind(4));
    let effects = input(&mut app, DataInput::SubmitRequest);
    assert_eq!(
        asked(effects),
        Some(DataAsk::RequestHarvest(vec![
            "guilds".into(),
            "activities".into(),
            "analytics".into()
        ]))
    );
    assert!(app.state.data_privacy.request.as_ref().unwrap().busy);
    assert!(input(&mut app, DataInput::SubmitRequest).is_empty(), "once");
    let until = crate::clock::now_ms() + 1_000_000;
    app.apply(Event::Data(DataAnswer::Requested(Ok(harvest(Some(until))))));
    let dialog = app.state.data_privacy.request.clone().unwrap();
    assert!(dialog.done && !dialog.busy);
    input(&mut app, DataInput::Request(false));
    assert!(app.state.data_privacy.request.is_none());
    assert_eq!(
        app.state.data_request_block(),
        Some(RequestBlock::Until(until))
    );
    input(&mut app, DataInput::Request(true));
    assert!(app.state.data_privacy.request.is_none(), "held off");
}

#[test]
fn a_refused_request_says_why_and_nothing_chosen_sends_nothing() {
    let mut app = discord_server();
    input(&mut app, DataInput::Request(true));
    for index in 0..REQUEST_KINDS.len() {
        input(&mut app, DataInput::Kind(index));
    }
    assert!(input(&mut app, DataInput::SubmitRequest).is_empty());
    input(&mut app, DataInput::Kind(1));
    assert!(asked(input(&mut app, DataInput::SubmitRequest)).is_some());
    app.apply(Event::Data(DataAnswer::Requested(Err("Cooldown.".into()))));
    let dialog = app.state.data_privacy.request.clone().unwrap();
    assert!(!dialog.busy && !dialog.done);
    assert_eq!(dialog.error.as_deref(), Some("Cooldown."));
}

#[test]
fn an_unverified_email_or_a_staff_account_cant_ask() {
    let mut app = discord_server();
    app.state.security.info.value = Some(AccountInfo {
        verified: false,
        ..Default::default()
    });
    assert_eq!(
        app.state.data_request_block(),
        Some(RequestBlock::NotVerified)
    );
    input(&mut app, DataInput::Request(true));
    assert!(app.state.data_privacy.request.is_none());
    app.state.security.info.value = Some(AccountInfo {
        verified: true,
        ..Default::default()
    });
    assert_eq!(app.state.data_request_block(), None);
    let mut staff = harvest(None);
    staff.staff = true;
    app.state.data_privacy.harvest.value = Some(Some(staff));
    assert_eq!(app.state.data_request_block(), Some(RequestBlock::Staff));
}

#[test]
fn consents_change_at_once_and_switching_improvement_off_asks_first() {
    let mut app = discord_server();
    app.state.data_privacy.consents.value = Some(Consents {
        personalization: false,
        usage_statistics: true,
    });
    let effects = input(&mut app, DataInput::Consent(Consent::Personalization, true));
    assert_eq!(
        asked(effects),
        Some(DataAsk::SetConsent(Consent::Personalization, true))
    );
    assert!(
        app.state
            .data_privacy
            .consents
            .value
            .unwrap()
            .personalization
    );

    assert!(
        input(
            &mut app,
            DataInput::Consent(Consent::UsageStatistics, false)
        )
        .is_empty()
    );
    assert!(app.state.data_privacy.asking_statistics);
    assert!(
        app.state
            .data_privacy
            .consents
            .value
            .unwrap()
            .usage_statistics
    );
    assert!(input(&mut app, DataInput::AnswerStatistics(false)).is_empty());
    assert!(!app.state.data_privacy.asking_statistics);
    assert!(
        app.state
            .data_privacy
            .consents
            .value
            .unwrap()
            .usage_statistics
    );
    input(
        &mut app,
        DataInput::Consent(Consent::UsageStatistics, false),
    );
    let effects = input(&mut app, DataInput::AnswerStatistics(true));
    assert_eq!(
        asked(effects),
        Some(DataAsk::SetConsent(Consent::UsageStatistics, false))
    );
    assert!(
        !app.state
            .data_privacy
            .consents
            .value
            .unwrap()
            .usage_statistics
    );

    // Discord refuses: back as it was.
    app.apply(Event::Data(DataAnswer::ConsentSet {
        consent: Consent::UsageStatistics,
        on: false,
        result: Err("No.".into()),
    }));
    assert!(
        app.state
            .data_privacy
            .consents
            .value
            .unwrap()
            .usage_statistics
    );
    assert_eq!(app.state.data_privacy.error.as_deref(), Some("No."));
}

#[test]
fn email_settings_change_at_once_and_come_back_when_refused() {
    let mut app = discord_server();
    assert!(input(&mut app, DataInput::Email("tips".into(), false)).is_empty());
    let effects = input(&mut app, DataInput::LoadEmail);
    assert_eq!(asked(effects), Some(DataAsk::EmailSettings));
    let settings = EmailSettings {
        categories: vec![("tips".into(), true), ("social".into(), false)],
    };
    app.apply(Event::Data(DataAnswer::EmailSettings(Ok(settings))));
    assert!(input(&mut app, DataInput::Email("spam".into(), true)).is_empty());
    let effects = input(&mut app, DataInput::Email("tips".into(), false));
    assert_eq!(
        asked(effects),
        Some(DataAsk::SetEmail("tips".into(), false))
    );
    assert!(
        !app.state
            .data_privacy
            .email
            .value
            .as_ref()
            .unwrap()
            .on("tips")
    );
    app.apply(Event::Data(DataAnswer::EmailSet {
        category: "tips".into(),
        on: false,
        result: Err("No.".into()),
    }));
    assert!(
        app.state
            .data_privacy
            .email
            .value
            .as_ref()
            .unwrap()
            .on("tips")
    );
}
