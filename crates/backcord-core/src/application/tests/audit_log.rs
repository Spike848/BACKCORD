//! Audit Log in a Discord server's settings.

use serde_json::{Value, json};

use super::*;
use crate::chat::{
    AuditChange, AuditEntry, AuditLog, AuditQuery, AuditUser, ServerSettingsPage, SettingsSection,
};
use backcord_discord::ready::permission;

const SERVER: &str = "discord:10";

/// A snowflake made `minutes` after a fixed time.
fn at(minutes: u64) -> String {
    ((1_790_000_000_000 + minutes * 60_000 - 1_420_070_400_000) << 22).to_string()
}

fn entry(minutes: u64, action: u16, target: Option<&str>, user: &str) -> AuditEntry {
    AuditEntry {
        id: at(minutes),
        action,
        target: target.map(str::to_owned),
        user: Some(user.to_owned()),
        reason: None,
        changes: vec![],
        options: Value::Null,
    }
}

fn changed(key: &str, old: Value, new: Value) -> AuditChange {
    AuditChange {
        key: key.into(),
        old,
        new,
    }
}

fn log(entries: Vec<AuditEntry>) -> AuditLog {
    let user = |name: &str| AuditUser {
        name: name.into(),
        avatar: format!("https://cdn/{name}.png"),
    };
    AuditLog {
        entries,
        users: [("1", user("alice")), ("5", user("mallory"))]
            .into_iter()
            .map(|(id, user)| (id.to_owned(), user))
            .collect(),
        names: Default::default(),
    }
}

/// Audit Log open, for Alice holding View Audit Log.
fn open() -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_role(&json!({"id": "20", "name": "Mods", "position": 2,
                                "permissions": permission::VIEW_AUDIT_LOG.to_string()}));
    });
    app.dispatch(Action::OpenServerSettings(SERVER.into()));
    app
}

fn page(app: &Application) -> &AuditLogPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::AuditLog(page)) => page,
        _ => panic!("Audit Log isn't open"),
    }
}

/// A sentence as plain text, bold in `**`.
fn words(words: &AuditWords) -> String {
    words
        .spans()
        .map(|span| match span {
            AuditSpan::Text(text) => text.to_owned(),
            AuditSpan::Bold(text) | AuditSpan::Own(text) => format!("**{text}**"),
            AuditSpan::Time(seconds) => format!("**<{seconds}>**"),
        })
        .collect()
}

fn titles(app: &Application) -> Vec<String> {
    page(app).rows.iter().map(|row| words(&row.title)).collect()
}

fn lines(row: &AuditRow) -> Vec<String> {
    row.lines.iter().map(|line| words(&line.words)).collect()
}

fn asked(effects: &[Effect]) -> Option<&AuditQuery> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::AuditLog { server, query }))]
            if server == SERVER =>
        {
            Some(query)
        }
        _ => None,
    }
}

#[test]
fn audit_log_opens_with_view_audit_log_before_bans_and_the_board() {
    let mut app = open();
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::AuditLog,
            SettingsSection::Bans,
            SettingsSection::ModBoard
        ]
    );
    assert!(app.state.server_settings.as_ref().unwrap().immediate());
    // The first page comes as the section's.
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(vec![]))),
    });
    assert!(page(&app).rows.is_empty() && !page(&app).older && !page(&app).failed);
}

/// The log's own words in bold ("3 users") and an occurrence's time come
/// apart from names, for the window to write in its language.
#[test]
fn the_logs_own_words_and_times_are_apart_from_names() {
    let mut app = open();
    let mut moved = entry(50, 26, None, "1");
    moved.options = json!({"channel_id": "14", "count": "3"});
    let mut skipped = entry(5, 200, Some("88"), "1");
    skipped.options = json!({"event_exception_id": at(120)});
    let mut listed = log(vec![moved, skipped]);
    listed.names.insert("88".into(), "Party".into());
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(listed)),
    });
    let rows = &page(&app).rows;
    let moved: Vec<AuditSpan<'_>> = rows[0].title.spans().collect();
    assert_eq!(moved[0], AuditSpan::Bold("alice"));
    assert_eq!(moved[2], AuditSpan::Own("3 users"));
    let skipped = rows[1].title.spans().last();
    assert_eq!(skipped, Some(AuditSpan::Time(1_790_000_000 + 120 * 60)));
}

#[test]
fn entries_read_as_discords_sentences_and_lines() {
    let mut app = open();
    let mut kick = entry(60, 20, Some("5"), "1");
    kick.reason = Some("spam".into());
    let mut role = entry(50, 31, Some("30"), "1");
    role.changes = vec![
        changed("name", json!("Helpers"), json!("Helpers+")),
        changed(
            "permissions",
            json!("0"),
            json!((permission::KICK_MEMBERS | permission::VIEW_CHANNEL).to_string()),
        ),
    ];
    // Two nickname changes close together read as one row.
    let mut nick = entry(40, 24, Some("5"), "1");
    nick.changes = vec![changed("nick", Value::Null, json!("Mal"))];
    let mut nick_again = entry(45, 24, Some("5"), "1");
    nick_again.changes = vec![
        changed("nick", json!("Mal"), json!("Mallory")),
        changed(
            "communication_disabled_until",
            Value::Null,
            json!("2026-10-21T16:20:00+00:00"),
        ),
    ];
    let mut overwrite = entry(30, 13, Some("11"), "1");
    overwrite.options = json!({"id": "30", "type": "0", "role_name": "Helpers"});
    overwrite.changes = vec![
        changed(
            "allow",
            Value::Null,
            json!(permission::MANAGE_CHANNELS.to_string()),
        ),
        changed("type", Value::Null, json!(0)),
    ];
    // A channel deleted later is named by what the deletion recorded.
    let mut renamed = entry(10, 11, Some("77"), "1");
    renamed.changes = vec![changed("topic", Value::Null, json!("cats"))];
    let mut deleted = entry(20, 12, Some("77"), "1");
    deleted.changes = vec![
        changed("name", json!("old-chat"), Value::Null),
        changed("type", json!(0), Value::Null),
    ];
    let mut moved = entry(5, 26, None, "1");
    moved.options =
        json!({"channel_id": "14", "count": "3", "unique_count": "1", "member_id": "5"});
    let unknown = entry(1, 999, None, "9");
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(vec![
            kick, role, nick_again, nick, overwrite, deleted, renamed, moved, unknown,
        ]))),
    });
    assert_eq!(
        titles(&app),
        [
            "**alice** kicked **mallory**",
            "**alice** updated the role **Helpers**",
            "**alice** updated **mallory**",
            "**alice** created channel overrides for **#general**",
            "**alice** removed **#old-chat**",
            "**alice** made changes to **#old-chat**",
            "**alice** moved **mallory** to **Lounge** (**3 actions**)",
            "**Unknown User** made changes",
        ]
    );
    let rows = &page(&app).rows;
    assert_eq!(lines(&rows[0]), ["With reason **spam**"]);
    assert_eq!(
        (rows[0].kind, rows[0].target),
        (AuditKind::Delete, AuditTarget::User)
    );
    let actor = rows[0]
        .actor
        .map(|index| &page(&app).actors[index as usize].1);
    assert_eq!(actor.unwrap().avatar, "https://cdn/alice.png");
    assert_eq!(
        lines(&rows[1]),
        [
            "Changed the name from **Helpers** to **Helpers+**",
            "**Granted** permissions",
        ]
    );
    assert_eq!(rows[1].lines[1].items, ["Kick Members", "View Channels"]);
    // Grouped: the oldest's id, both times, every change in order.
    assert_eq!(
        (rows[2].id.to_string(), rows[2].start < rows[2].end),
        (at(40), true)
    );
    assert_eq!(
        lines(&rows[2]),
        [
            "Set their nickname to **Mal**",
            "Changed their nickname from **Mal** to **Mallory**",
            "Set timeout for user until **<1792599600>**",
        ]
    );
    assert_eq!(
        lines(&rows[3]),
        ["**Granted** a permission for **Helpers**"]
    );
    assert_eq!(rows[3].lines[0].items, ["Manage Channel"]);
    // A deletion shows only its reason.
    assert!(rows[4].lines.is_empty());
    assert_eq!(lines(&rows[5]), ["Set the topic to **cats**"]);
}

#[test]
fn a_blocked_harmful_link_has_words() {
    let mut app = open();
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(vec![entry(
            1,
            180,
            Some("5"),
            "5",
        )]))),
    });
    assert_eq!(titles(&app), ["A message with a harmful link was blocked"]);
}

#[test]
fn a_full_page_without_rows_still_leads_to_the_older_ones() {
    let mut app = open();
    let nameless = |from: u64| -> Vec<AuditEntry> {
        (0..AUDIT_PAGE as u64)
            .rev()
            .map(|n| entry(from + n * 60, 22, None, "1"))
            .collect()
    };
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(nameless(100_000)))),
    });
    assert!(page(&app).rows.is_empty() && page(&app).older);
    let more = app.dispatch(Action::AuditLog(AuditInput::More));
    let query = asked(&more).cloned().unwrap();
    assert_eq!(query.before.as_deref(), Some(at(100_000).as_str()));
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(log(nameless(0))),
    });
    let more = app.dispatch(Action::AuditLog(AuditInput::More));
    let query = asked(&more).cloned().unwrap();
    assert_eq!(query.before.as_deref(), Some(at(0).as_str()));
}

#[test]
fn lines_name_what_was_deleted_and_keep_the_logs_own_words_apart() {
    let mut app = open();
    let mut gone = entry(9, 12, Some("77"), "1");
    gone.changes = vec![
        changed("name", json!("old-chat"), Value::Null),
        changed("type", json!(0), Value::Null),
    ];
    let mut widget = entry(5, 1, Some("10"), "1");
    widget.changes = vec![changed("widget_channel_id", Value::Null, json!("77"))];
    let mut rule = entry(1, 141, Some("90"), "1");
    rule.changes = vec![
        changed("name", json!("Words"), json!("Words 2")),
        changed("exempt_channels", json!(["77"]), json!([])),
        changed("exempt_roles", json!([]), json!(["20"])),
    ];
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(vec![gone, widget, rule]))),
    });
    let rows = &page(&app).rows;
    assert_eq!(lines(&rows[1]), ["Set the widget channel to **#old-chat**"]);
    let spans: Vec<_> = rows[2]
        .lines
        .iter()
        .flat_map(|line| line.words.spans())
        .collect();
    assert!(spans.contains(&AuditSpan::Own("None")));
    assert!(spans.contains(&AuditSpan::Bold("Mods")));
}

#[test]
fn filters_and_older_pages_ask_discord_and_drop_what_came_too_late() {
    let mut app = open();
    let full: Vec<AuditEntry> = (0..AUDIT_PAGE as u64)
        .rev()
        .map(|n| entry(n * 60, 22, Some("5"), "1"))
        .collect();
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(full))),
    });
    assert!(page(&app).older);
    assert_eq!(page(&app).actors.len(), 1);

    // Older entries start from the last row.
    let more = app.dispatch(Action::AuditLog(AuditInput::More));
    let older = asked(&more).cloned().unwrap();
    assert_eq!(older.before.as_deref(), Some(at(0).as_str()));
    assert!(
        app.dispatch(Action::AuditLog(AuditInput::More)).is_empty(),
        "one at a time"
    );
    assert!(
        app.dispatch(Action::AuditLog(AuditInput::Action(Some(20))))
            .is_empty(),
        "filters wait, as in Discord's client"
    );
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query: older,
        result: Ok(log(vec![entry(0, 20, Some("5"), "5")])),
    });
    assert_eq!(page(&app).rows.len(), AUDIT_PAGE + 1);
    assert!(!page(&app).older);
    assert_eq!(page(&app).actors.len(), 2);

    // A filter starts again from the newest.
    let filtered = app.dispatch(Action::AuditLog(AuditInput::User(Some("5".into()))));
    let query = asked(&filtered).cloned().unwrap();
    assert_eq!(
        query,
        AuditQuery {
            before: None,
            user: Some("5".into()),
            ..AuditQuery::default()
        }
    );
    assert!(page(&app).rows.is_empty() && page(&app).fetching());
    // An answer to another query is dropped.
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query: AuditQuery::default(),
        result: Ok(log(vec![entry(0, 20, Some("5"), "1")])),
    });
    assert!(page(&app).fetching());
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Err("no".into()),
    });
    assert!(page(&app).failed && !page(&app).fetching());

    // Try Again asks for the same, and older entries that don't come leave
    // those listed.
    let again = app.dispatch(Action::AuditLog(AuditInput::Retry));
    let query = asked(&again).cloned().unwrap();
    assert_eq!(
        (query.before.as_ref(), query.user.as_deref()),
        (None, Some("5"))
    );
    assert!(!page(&app).failed);
    let first: Vec<_> = (0..AUDIT_PAGE as u64)
        .map(|n| entry(1000 + n, 20, Some("5"), &n.to_string()))
        .collect();
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(log(first)),
    });
    let listed = page(&app).rows.len();
    let more = app.dispatch(Action::AuditLog(AuditInput::More));
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query: asked(&more).cloned().unwrap(),
        result: Err("no".into()),
    });
    assert!(page(&app).older_failed && page(&app).older && !page(&app).failed);
    assert_eq!(page(&app).rows.len(), listed);
    let more = app.dispatch(Action::AuditLog(AuditInput::More));
    assert!(asked(&more).is_some() && !page(&app).older_failed);
}

#[test]
fn opened_from_mod_view_only_what_was_done_to_its_member_shows() {
    let mut app = open();
    let effects = app.open_audit_log_of(SERVER.into(), "5".into(), "mallory".into());
    let query = asked(&effects).cloned().unwrap();
    assert_eq!(query.target.as_deref(), Some("5"));
    assert!(page(&app).fetching() && page(&app).of.is_some());
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(log(vec![entry(0, 20, Some("5"), "1")])),
    });
    assert_eq!(page(&app).rows.len(), 1);
    // The filters keep to them, until everyone shows again.
    let filtered = app.dispatch(Action::AuditLog(AuditInput::Action(Some(20))));
    let query = asked(&filtered).cloned().unwrap();
    assert_eq!(
        (query.target.as_deref(), query.action),
        (Some("5"), Some(20))
    );
    app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(log(vec![])),
    });
    let everyone = app.dispatch(Action::AuditLog(AuditInput::Anyone));
    assert_eq!(asked(&everyone).unwrap().target, None);
    assert!(page(&app).of.is_none());
}

#[test]
fn a_row_opens_its_lines_one_at_a_time() {
    let mut app = open();
    let mut first = entry(10, 20, Some("5"), "1");
    first.reason = Some("spam".into());
    let mut second = entry(5, 22, Some("5"), "1");
    second.reason = Some("more spam".into());
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AuditLog,
        result: Ok(ServerSettingsPage::AuditLog(log(vec![
            first,
            second,
            entry(1, 23, Some("5"), "1"),
        ]))),
    });
    let toggle = |app: &mut Application, row| {
        app.dispatch(Action::AuditLog(AuditInput::Toggle(row)));
    };
    toggle(&mut app, 0);
    assert_eq!(page(&app).open, Some(0));
    toggle(&mut app, 1);
    assert_eq!(page(&app).open, Some(1));
    // A row with nothing to show doesn't open.
    toggle(&mut app, 2);
    assert_eq!(page(&app).open, Some(1));
    toggle(&mut app, 1);
    assert_eq!(page(&app).open, None);
}
