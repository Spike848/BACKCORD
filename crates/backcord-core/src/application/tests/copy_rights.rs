//! Copy to Other Channels: a channel's rights added to others' or put in
//! their place, what each would change, and those that can't take them.

use super::*;
use crate::chat::{ChannelOverwrite, PacedKind, PacedStep};
use backcord_discord::ready::{Overwrite, permission};

const NEWS: &str = "discord:10:12";
const GENERAL: &str = "discord:10:11";
const MEMES: &str = "discord:10:13";
const LOUNGE: &str = "discord:10:14";

fn right(id: &str, allow: u64, deny: u64) -> Overwrite {
    Overwrite {
        id: id.into(),
        member: false,
        allow,
        deny,
    }
}

/// #news's Permissions, once each of these channels has these rights.
fn opened(rights: &[(&str, Vec<Overwrite>)]) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        for (id, rights) in rights {
            let channel = server
                .text_channels
                .iter_mut()
                .chain(&mut server.voice_channels)
                .find(|channel| channel.id == *id)
                .expect("the channel");
            channel.overwrites = Arc::new(rights.clone());
        }
    });
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    copy(&mut app, CopyRightsInput::Open);
    app
}

fn copy(app: &mut Application, input: CopyRightsInput) -> Vec<Effect> {
    app.dispatch(Action::ChannelSettings(ChannelInput::Copy(input)))
}

fn target(app: &Application, room: &str) -> CopyTarget {
    app.copy_groups()
        .into_iter()
        .flat_map(|group| group.targets)
        .find(|target| target.room == room)
        .expect("the channel is listed")
}

/// The rooms whose rights change, whose they are, and whether they replace
/// the channels' own.
fn sent(effects: &[Effect]) -> Vec<(&str, Vec<&str>, bool)> {
    match effects {
        [
            Effect::Backend(Command::Discord(DiscordCommand::Paced {
                kind: PacedKind::Channels,
                steps,
            })),
        ] => steps
            .iter()
            .filter_map(|step| match step {
                PacedStep::Overwrites {
                    room,
                    rights,
                    replace,
                    ..
                } => {
                    let whose = rights.iter().map(|right| right.id.as_str()).collect();
                    Some((room.as_str(), whose, *replace))
                }
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

#[test]
fn rights_added_leave_the_others_and_rights_put_in_place_do_not() {
    let own = |id: &str, allow, deny| ChannelOverwrite {
        id: id.into(),
        member: false,
        allow,
        deny,
    };
    let theirs = [own("10", 0, 1), own("30", 4, 0)];
    let ours = [own("10", 0, 2), own("20", 8, 0)];
    assert_eq!(
        copied_rights(&theirs, &ours, false),
        [own("10", 0, 2), own("30", 4, 0), own("20", 8, 0)]
    );
    assert_eq!(copied_rights(&theirs, &ours, true), ours);
    // Nothing set is as good as none, in any order.
    let empty = [own("20", 8, 0), own("40", 0, 0), own("10", 0, 2)];
    assert!(same_rights(&ours, &empty) && !same_rights(&ours, &theirs));
}

#[test]
fn a_channels_rights_go_to_those_ticked_that_differ() {
    let send = permission::SEND_MESSAGES;
    let mut app = opened(&[("13", vec![right("10", 0, send)])]);
    let groups = app.copy_groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].category.as_deref(), Some("Talk"));
    let listed: Vec<&str> = groups[0]
        .targets
        .iter()
        .map(|target| target.room.as_str())
        .collect();
    assert_eq!(listed, [GENERAL, MEMES, LOUNGE], "not #news itself");
    let general = target(&app, GENERAL);
    assert_eq!((general.changes, general.blocked), (1, None));
    assert!(general.unlinked && general.private.is_none());
    assert_eq!(target(&app, MEMES).changes, 0, "the same already");

    assert!(
        sent(&copy(&mut app, CopyRightsInput::Go)).is_empty(),
        "none ticked"
    );
    let all = [GENERAL, MEMES, LOUNGE].map(str::to_owned).to_vec();
    copy(&mut app, CopyRightsInput::Tick(all));
    // What's ticked goes, though the search no longer finds it.
    copy(&mut app, CopyRightsInput::Find("lou".into()));
    let (groups, going) = app.copy_lists();
    assert_eq!(groups[0].targets.len(), 1);
    assert_eq!(going, 2, "counted though it no longer finds it");
    // A category's name finds all it holds, and none is found by another.
    copy(&mut app, CopyRightsInput::Find(" TALK ".into()));
    let (groups, going) = app.copy_lists();
    assert_eq!((groups[0].targets.len(), going), (3, 2));
    copy(&mut app, CopyRightsInput::Find("nowhere".into()));
    assert_eq!(app.copy_lists(), (vec![], 2));
    copy(&mut app, CopyRightsInput::Find("lou".into()));
    let effects = copy(&mut app, CopyRightsInput::Go);
    assert_eq!(
        sent(&effects),
        [(GENERAL, vec!["10"], false), (LOUNGE, vec!["10"], false)]
    );
    let page = &app.state.channel_settings.as_ref().unwrap().permissions;
    assert!(page.copying.is_none());
    let run = app.state.paced.as_ref().unwrap();
    assert_eq!((run.kind, run.total), (PacedKind::Channels, 2));
    app.apply(Event::PacedDone {
        kind: PacedKind::Channels,
        done: 1,
        total: 2,
        failures: vec!["Missing Permissions".into()],
        stopped: false,
        jobs: 1,
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("1 of 2 channels changed. Not done: Missing Permissions")
    );
}

#[test]
fn a_channel_that_cant_take_the_rights_says_why() {
    let (view, manage) = (permission::VIEW_CHANNEL, permission::MANAGE_ROLES);
    let mut app = opened(&[
        ("12", vec![right("10", 0, view), right("20", view, 0)]),
        ("14", vec![right("20", 0, manage)]),
    ]);
    // With the role that lets her in, it only becomes private.
    let general = target(&app, GENERAL);
    assert_eq!((general.blocked, general.private), (None, Some(true)));
    assert_eq!(target(&app, LOUNGE).blocked, Some(CopyBlock::NotAllowed));
    copy(&mut app, CopyRightsInput::Who("20".into()));
    assert_eq!(target(&app, GENERAL).blocked, Some(CopyBlock::ShutsOut));
    let ticked = vec![GENERAL.to_owned(), LOUNGE.to_owned()];
    copy(&mut app, CopyRightsInput::Tick(ticked));
    assert!(sent(&copy(&mut app, CopyRightsInput::Go)).is_empty());
    // Replacing takes them all, whoever is ticked.
    copy(&mut app, CopyRightsInput::Replace(true));
    assert_eq!(
        sent(&copy(&mut app, CopyRightsInput::Go)),
        [(GENERAL, vec!["10", "20"], true)]
    );

    // A permission she doesn't have isn't hers to give.
    let app = opened(&[("12", vec![right("30", permission::MANAGE_CHANNELS, 0)])]);
    assert_eq!(target(&app, GENERAL).blocked, Some(CopyBlock::NotHeld));
}

/// #general is private because @everyone's role itself can't see channels:
/// rights that let @everyone in open it, and it says so.
#[test]
fn a_copy_that_opens_a_private_channel_says_so() {
    let view = permission::VIEW_CHANNEL;
    let mut app = opened(&[
        ("11", vec![right("20", view, 0)]),
        ("12", vec![right("10", view, 0)]),
        ("13", vec![right("10", view, 0)]),
    ]);
    change_server(&mut app, |server| {
        let bits = server.roles.get("10").copied().unwrap_or_default();
        Arc::make_mut(&mut server.roles).insert("10".into(), bits & !view);
    });
    assert_eq!(target(&app, GENERAL).private, Some(false));
    assert_eq!(target(&app, MEMES).private, None, "open already");
}

#[test]
fn an_unsaved_draft_isnt_copied() {
    let mut app = opened(&[]);
    copy(&mut app, CopyRightsInput::Close);
    let bit = permission::SEND_MESSAGES.trailing_zeros();
    app.dispatch(Action::ChannelSettings(ChannelInput::Set(
        bit,
        OverwriteState::Neutral,
    )));
    copy(&mut app, CopyRightsInput::Open);
    let page = &app.state.channel_settings.as_ref().unwrap().permissions;
    assert!(page.changed() && page.copying.is_none());
}
