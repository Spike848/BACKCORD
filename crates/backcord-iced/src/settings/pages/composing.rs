//! The plug-ins for writing and messages, in Extra Features: Quick Reply,
//! Message Click Actions, Reply Ping Control, Silent Message Toggle, Text
//! Replace and Scheduled Messages. Their switches and settings, kept in
//! `layout.json`, and what they hand the core; what they do in the window
//! is `crate::composing`.

use backcord_core::{
    application::{Action, ScheduleAction},
    extras::{ReplyPingMode, ReplyPings},
    text_replace::Rule,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use super::{Pref, pref};
use crate::{
    app::Message,
    controls::{Kind, action, choices},
    ctx::{Ctx, Cx},
    form::{self, switch},
    layout::Prefs,
    pictures::Icon,
    settings::Extra,
};

/// A change to one of them, as `Pref::Composing` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    QuickReply(bool),
    ClickActions(bool),
    /// Message Click Actions' double click, and its click with Backspace or
    /// Delete held.
    ClickDouble(bool),
    ClickDelete(bool),
    ReplyPings(bool),
    /// Reply Ping Control's mode, by its place in [`REPLY_MODES`], and its
    /// lists of ids as written.
    ReplyPingMode(usize),
    ReplyPingAlways(String),
    ReplyPingNever(String),
    SilentToggle(bool),
    SilentStays(bool),
    TextReplace(bool),
    /// Text Replace's new rule as written, its Add, a rule taken back into
    /// the fields to change it, or removed, and the text to try them on.
    RuleFind(String),
    RuleReplace(String),
    RuleRegex(bool),
    RuleAdd,
    RuleEdit(usize),
    RuleRemove(usize),
    RuleSample(String),
    Scheduled(bool),
    /// A scheduled message's Edit, which closes Settings for its dialog.
    EditScheduled(u64),
}

/// Text Replace's fields while Settings is open.
#[derive(Debug, Default)]
pub struct Drafts {
    find: String,
    replace: String,
    regex: bool,
    sample: String,
    /// The rule Edit loaded, which Add replaces; it stays in the list
    /// until then, so leaving Settings or editing another loses nothing.
    editing: Option<usize>,
}

/// Reply Ping Control's modes, as its dialog offers them.
const REPLY_MODES: [&str; 3] = ["As usual", "Always", "Never"];

/// The most rules Text Replace keeps.
const MOST_RULES: usize = 100;

/// Their fields' ids.
pub const RULE_FIND: &str = "text-replace-find";
pub const RULE_REPLACE: &str = "text-replace-replace";
pub const RULE_SAMPLE: &str = "text-replace-sample";
const PING_ALWAYS: &str = "reply-ping-always";
const PING_NEVER: &str = "reply-ping-never";

/// Hands the core what they do, as `prefs` keeps them, each with its
/// default.
pub fn apply(prefs: &Prefs) {
    backcord_core::extras::set_quick_reply(prefs.quick_reply.unwrap_or(true));
    backcord_core::extras::set_reply_pings(reply_pings(prefs));
    let rules: &[Rule] = match &prefs.text_replace_rules {
        Some(rules) if prefs.text_replace.unwrap_or(false) => rules,
        _ => &[],
    };
    backcord_core::text_replace::set_rules(rules);
}

/// Reply Ping Control as `prefs` keeps it.
fn reply_pings(prefs: &Prefs) -> ReplyPings {
    if !prefs.reply_ping_control.unwrap_or(false) {
        return ReplyPings::OFF;
    }
    let ids = |written: &Option<String>| {
        backcord_core::extras::user_ids(written.as_deref().unwrap_or_default())
    };
    ReplyPings {
        mode: match prefs.reply_ping_mode.unwrap_or(0) {
            1 => ReplyPingMode::Always,
            2 => ReplyPingMode::Never,
            _ => ReplyPingMode::Usual,
        },
        always: ids(&prefs.reply_ping_always),
        never: ids(&prefs.reply_ping_never),
    }
}

/// Makes a change, keeps it, and hands the core what it changed.
pub fn change(drafts: &mut Drafts, setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::QuickReply(on) => {
            prefs.quick_reply = Some(on);
            cx.keep("quick_reply", on);
        }
        Setting::ClickActions(on) => {
            prefs.click_actions = Some(on);
            cx.keep("click_actions", on);
        }
        Setting::ClickDouble(on) => {
            prefs.click_double = Some(on);
            cx.keep("click_double", on);
        }
        Setting::ClickDelete(on) => {
            prefs.click_delete = Some(on);
            cx.keep("click_delete", on);
        }
        Setting::ReplyPings(on) => {
            prefs.reply_ping_control = Some(on);
            cx.keep("reply_ping_control", on);
        }
        Setting::ReplyPingMode(at) => {
            let mode = at.min(REPLY_MODES.len() - 1) as u8;
            prefs.reply_ping_mode = Some(mode);
            cx.keep("reply_ping_mode", mode);
        }
        Setting::ReplyPingAlways(written) => {
            prefs.reply_ping_always = Some(written.clone());
            cx.keep("reply_ping_always", written);
        }
        Setting::ReplyPingNever(written) => {
            prefs.reply_ping_never = Some(written.clone());
            cx.keep("reply_ping_never", written);
        }
        Setting::SilentToggle(on) => {
            prefs.silent_toggle = Some(on);
            cx.keep("silent_toggle", on);
            if !on {
                cx.dispatch(Action::SilentSend(false));
            }
        }
        Setting::SilentStays(on) => {
            prefs.silent_toggle_stays = Some(on);
            cx.keep("silent_toggle_stays", on);
        }
        Setting::TextReplace(on) => {
            prefs.text_replace = Some(on);
            cx.keep("text_replace", on);
        }
        Setting::RuleFind(find) => drafts.find = find,
        Setting::RuleReplace(replace) => drafts.replace = replace,
        Setting::RuleRegex(regex) => drafts.regex = regex,
        Setting::RuleAdd => {
            let rule = Rule {
                find: drafts.find.clone(),
                replace: drafts.replace.clone(),
                regex: drafts.regex,
            };
            let rules = prefs.text_replace_rules.get_or_insert_default();
            let editing = drafts.editing.filter(|&at| at < rules.len());
            if rule.find.is_empty()
                || backcord_core::text_replace::problem(&rule).is_some()
                || (editing.is_none() && rules.len() >= MOST_RULES)
            {
                return;
            }
            match editing {
                Some(at) => rules[at] = rule,
                None => rules.push(rule),
            }
            let kept = rules.clone();
            cx.keep("text_replace_rules", kept);
            *drafts = Drafts {
                sample: std::mem::take(&mut drafts.sample),
                ..Drafts::default()
            };
        }
        Setting::RuleEdit(at) => {
            // The rule stays saved: Add replaces it in place.
            let Some(rule) = prefs
                .text_replace_rules
                .as_ref()
                .and_then(|rules| rules.get(at))
            else {
                return;
            };
            drafts.find.clone_from(&rule.find);
            drafts.replace.clone_from(&rule.replace);
            drafts.regex = rule.regex;
            drafts.editing = Some(at);
        }
        Setting::RuleRemove(at) => {
            let rules = prefs.text_replace_rules.get_or_insert_default();
            if at >= rules.len() {
                return;
            }
            rules.remove(at);
            drafts.editing = match drafts.editing {
                Some(editing) if editing == at => None,
                Some(editing) if editing > at => Some(editing - 1),
                editing => editing,
            };
            let kept = rules.clone();
            cx.keep("text_replace_rules", kept);
        }
        Setting::RuleSample(sample) => drafts.sample = sample,
        Setting::Scheduled(on) => {
            prefs.scheduled_messages = Some(on);
            cx.keep("scheduled_messages", on);
        }
        Setting::EditScheduled(id) => {
            cx.request(crate::ctx::Request::Close(crate::ctx::Screen::Settings));
            cx.dispatch(Action::Schedule(ScheduleAction::Edit(id)));
        }
    }
    apply(&cx.layout.prefs);
}

fn set(setting: Setting) -> Message {
    pref(Pref::Composing(setting))
}

/// Their switches on Extra Features: each card's name, what it does,
/// whether it's on, what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> [(&'static str, &'static str, bool, Pref, Option<Extra>); 6] {
    let on = |kept: Option<bool>| kept.unwrap_or(false);
    // On until turned off.
    let quick = prefs.quick_reply.unwrap_or(true);
    let clicks = prefs.click_actions.unwrap_or(true);
    let pings = on(prefs.reply_ping_control);
    let silent = on(prefs.silent_toggle);
    let replace = on(prefs.text_replace);
    let scheduled = on(prefs.scheduled_messages);
    [
        (
            tr("Quick Reply"),
            tr(
                "Ctrl+Up and Ctrl+Down pick the message to reply to, from the newest up, lit as it's picked; Escape lets go. Ctrl+Shift+Up and Ctrl+Shift+Down pick one of yours to edit.",
            ),
            quick,
            Pref::Composing(Setting::QuickReply(!quick)),
            None,
        ),
        (
            tr("Message Click Actions"),
            tr(
                "Double-click a message to reply to it, or to edit it if it's yours. Hold Backspace or Delete and click one of your messages to delete it without being asked.",
            ),
            clicks,
            Pref::Composing(Setting::ClickActions(!clicks)),
            Some(Extra::ClickActions),
        ),
        (
            tr("Reply Ping Control"),
            tr(
                "Chooses whether your replies mention the person you reply to: as usual, always or never, with people you always or never mention whatever the rest.",
            ),
            pings,
            Pref::Composing(Setting::ReplyPings(!pings)),
            Some(Extra::ReplyPings),
        ),
        (
            tr("Silent Message Toggle"),
            tr(
                "A bell beside the composer: struck through, what you send notifies nobody, as @silent does.",
            ),
            silent,
            Pref::Composing(Setting::SilentToggle(!silent)),
            Some(Extra::SilentToggle),
        ),
        (
            tr("Text Replace"),
            tr(
                "Rules that change what you write before it's sent or saved: a text, or a regular expression, and what goes in its place.",
            ),
            replace,
            Pref::Composing(Setting::TextReplace(!replace)),
            Some(Extra::TextReplace),
        ),
        (
            tr("Scheduled Messages"),
            tr(
                "A calendar beside the composer schedules what you wrote to be sent at a time you choose. They're kept on this computer until then; those due while BACKCORD was closed wait for you to send or discard them.",
            ),
            scheduled,
            Pref::Composing(Setting::Scheduled(!scheduled)),
            Some(Extra::ScheduledMessages),
        ),
    ]
}

/// A feature's settings dialog: its name, what it does, and its settings.
pub fn dialog<'a>(
    ctx: Ctx<'a>,
    drafts: &'a Drafts,
    extra: Extra,
) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let prefs = &ctx.layout.prefs;
    match extra {
        Extra::ClickActions => {
            let double = prefs.click_double.unwrap_or(true);
            let delete = prefs.click_delete.unwrap_or(true);
            (
                tr("Message Click Actions"),
                tr("What a click on a message does, beside what it always does."),
                vec![
                    switch(tr("Double-click to reply or edit"), double, Some(set(Setting::ClickDouble(!double))))
                        .description(tr("A double click on someone's message replies to it; on yours, it edits it."))
                        .view(look),
                    switch(tr("Click to delete while holding Backspace"), delete, Some(set(Setting::ClickDelete(!delete))))
                        .description(tr("While Backspace or Delete is held, a click on one of your messages deletes it at once, without asking."))
                        .view(look),
                ],
            )
        }
        Extra::ReplyPings => {
            let mode = usize::from(prefs.reply_ping_mode.unwrap_or(0)).min(REPLY_MODES.len() - 1);
            let field = |id: &'static str,
                         written: &'a Option<String>,
                         make: fn(String) -> Setting|
             -> Element<'a, Message> {
                form::field(
                    theme,
                    id,
                    tr("IDs, separated by commas"),
                    written.as_deref().unwrap_or_default(),
                )
                .padding([8.0, 10.0])
                .on_input(move |typed| set(make(typed)))
                .into()
            };
            (
                tr("Reply Ping Control"),
                tr(
                    "Whether your replies mention the person you reply to. The reply bar's @ still switches it for one reply.",
                ),
                vec![
                    form::heading(theme, tr("MENTION IN REPLIES")),
                    choices(theme, &REPLY_MODES.map(tr), mode, |at| {
                        set(Setting::ReplyPingMode(at))
                    }),
                    form::heading(theme, tr("ALWAYS MENTION")),
                    field(
                        PING_ALWAYS,
                        &prefs.reply_ping_always,
                        Setting::ReplyPingAlways,
                    ),
                    form::heading(theme, tr("NEVER MENTION")),
                    field(PING_NEVER, &prefs.reply_ping_never, Setting::ReplyPingNever),
                    form::note(
                        theme,
                        tr("Discord user IDs. Someone in both lists is never mentioned."),
                    ),
                ],
            )
        }
        Extra::SilentToggle => {
            let stays = prefs.silent_toggle_stays.unwrap_or(false);
            (
                tr("Silent Message Toggle"),
                tr(
                    "A bell beside the composer: struck through, what you send notifies nobody, as @silent does.",
                ),
                vec![
                    switch(
                        tr("Stay on after sending"),
                        stays,
                        Some(set(Setting::SilentStays(!stays))),
                    )
                    .description(tr(
                        "Off, the bell turns back on by itself once a message is sent silently.",
                    ))
                    .view(look),
                ],
            )
        }
        Extra::TextReplace => (
            tr("Text Replace"),
            tr(
                "Each rule changes what you write, in this order, before a message is sent or an edit saved.",
            ),
            text_replace(ctx, drafts),
        ),
        Extra::ScheduledMessages => (
            tr("Scheduled Messages"),
            tr(
                "Messages waiting to be sent. They go only while BACKCORD is open and this plug-in is on.",
            ),
            scheduled_list(ctx, true),
        ),
        _ => (tr("Plugins"), "", Vec::new()),
    }
}

/// Text Replace's rules, the fields for a new one, and a text to try them
/// on.
fn text_replace<'a>(ctx: Ctx<'a>, drafts: &'a Drafts) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let rules: &'a [Rule] = ctx
        .layout
        .prefs
        .text_replace_rules
        .as_deref()
        .unwrap_or_default();
    let mut options = vec![form::heading(theme, tr("RULES"))];
    if rules.is_empty() {
        options.push(form::note(theme, tr("No rules yet.")));
    }
    for (at, rule) in rules.iter().enumerate() {
        let shown = if rule.regex {
            format!("/{}/  \u{2192}  {}", rule.find, rule.replace)
        } else {
            format!("{}  \u{2192}  {}", rule.find, rule.replace)
        };
        options.push(
            row![
                text(shown)
                    .size(14)
                    .color(theme.text)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
                look.icon_button(Icon::Pencil, tr("Edit"), set(Setting::RuleEdit(at)))
                    .size(32.0, 18),
                look.icon_button(Icon::Trash, tr("Remove"), set(Setting::RuleRemove(at)))
                    .size(32.0, 18),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    let draft = Rule {
        find: drafts.find.clone(),
        replace: drafts.replace.clone(),
        regex: drafts.regex,
    };
    let problem = backcord_core::text_replace::problem(&draft);
    let editing = drafts.editing.filter(|&at| at < rules.len());
    let adding = !draft.find.is_empty()
        && problem.is_none()
        && (editing.is_some() || rules.len() < MOST_RULES);
    options.push(form::heading(theme, tr("ADD A RULE")));
    options.push(
        form::field(theme, RULE_FIND, tr("Find"), &drafts.find)
            .on_input(|typed| set(Setting::RuleFind(typed)))
            .on_submit(set(Setting::RuleAdd))
            .into(),
    );
    options.push(form::beside(
        form::field(theme, RULE_REPLACE, tr("Replace with"), &drafts.replace)
            .on_input(|typed| set(Setting::RuleReplace(typed)))
            .on_submit(set(Setting::RuleAdd)),
        action(
            theme,
            if editing.is_some() {
                tr("Save")
            } else {
                tr("Add")
            },
            Kind::Primary,
            adding.then(|| set(Setting::RuleAdd)),
        ),
    ));
    options.push(
        switch(
            tr("Regular expression"),
            drafts.regex,
            Some(set(Setting::RuleRegex(!drafts.regex))),
        )
        .description(tr(
            "Find is a regular expression; the replacement may use its groups, as $1.",
        ))
        .view(look),
    );
    if let Some(problem) = problem {
        options.push(form::error(theme, problem).into());
    }
    options.push(form::heading(theme, tr("TRY THEM")));
    options.push(
        form::field(
            theme,
            RULE_SAMPLE,
            tr("Write something to see what the rules make of it"),
            &drafts.sample,
        )
        .on_input(|typed| set(Setting::RuleSample(typed)))
        .into(),
    );
    if !drafts.sample.is_empty() {
        let mut tried = rules.to_vec();
        if adding {
            match editing {
                Some(at) => tried[at] = draft,
                None => tried.push(draft),
            }
        }
        let shown: Element<'a, Message> =
            match backcord_core::text_replace::try_rules(&tried, &drafts.sample) {
                Ok(changed) => text(changed).size(14).color(theme.text).into(),
                Err((_, why)) => form::error(theme, why).into(),
            };
        options.push(shown);
    }
    options
}

/// The scheduled messages waiting, the soonest first: where, when and what,
/// with Edit and Cancel; `settings`, as Settings lists them, where Edit
/// closes Settings for the dialog.
pub fn scheduled_list<'a>(ctx: Ctx<'a>, settings: bool) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let scheduled = &ctx.state.scheduled;
    let mut rows: Vec<Element<'a, Message>> = vec![form::heading(theme, tr("WAITING"))];
    let waiting = scheduled
        .list
        .iter()
        .filter(|message| !scheduled.missed.contains(&message.id));
    let mut none = true;
    for message in waiting {
        none = false;
        let edit = if settings {
            set(Setting::EditScheduled(message.id))
        } else {
            crate::composing::schedule(ScheduleAction::Edit(message.id))
        };
        rows.push(
            row![
                column![
                    text(format!("#{}  \u{b7}  {}", message.place, message.when()))
                        .size(12)
                        .color(theme.secondary),
                    text(message.text.as_str())
                        .size(14)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(2)
                .width(Length::Fill),
                look.icon_button(Icon::Pencil, tr("Edit"), edit)
                    .size(32.0, 18),
                look.icon_button(
                    Icon::Trash,
                    tr("Cancel"),
                    crate::composing::schedule(ScheduleAction::Remove(message.id))
                )
                .size(32.0, 18),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    if none {
        rows.push(form::note(
            theme,
            if scheduled.elsewhere {
                tr("Scheduled messages are open in another BACKCORD window.")
            } else {
                tr("Nothing is scheduled.")
            },
        ));
    }
    rows
}
