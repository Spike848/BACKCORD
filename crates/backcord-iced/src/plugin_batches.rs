//! The batches of plug-ins, in one list, and what's made of it. A batch is a
//! page of Settings (`settings/pages/*_page.rs`: the plug-ins' names,
//! switches and dialogs) and a module that does their work. Adding a plug-in
//! or a batch: `docs/client/plugins.md`.
//!
//! [`plugin_batches!`] hands the list to the macro named first in it, with
//! what follows the name. Those used in more than one place are here; the
//! others are beside what they make: `settings/pages/batches.rs` (the
//! preferences, the cards, the dialogs), `settings/backup/rules.rs` and
//! `settings/mod.rs`.

use iced::Task;

use crate::app::{App, Message};

/// The list, in the order the batches' cards show. Each line has:
/// - the batch's name: its plug-ins' enum in its page, and its variant of
///   `Pref`, `Extra` and `Message`;
/// - its page, in `settings/pages`;
/// - in brackets, the module whose `Event` and `update` do its work; empty
///   for a batch that needs no message of its own;
/// - the `settings::Page` method that makes its dialogs;
/// - the maps of `layout.json` that keep its switches and its settings,
///   which are fields of `layout::Prefs`: they never change, or what people
///   have set is lost.
macro_rules! plugin_batches {
    ($then:ident $($rest:tt)*) => {
        $then! {
            [
                TextExtras text_extras_page [writing_extras] text_extras_extra mp2_on mp2_text,
                ViewExtras view_extras_page [] view_extras_extra mp3_on mp3_text,
                CallRules call_rules_page [call_rules] call_rules_extra mp4_on mp4_text,
                GuardExtras guard_extras_page [] guard_extras_extra mp5_on mp5_text,
                SmallTools small_tools_page [small_tools] small_tools_extra mp6_on mp6_text,
                ImageExtras image_extras_page [image_extras] image_extras_extra mq1_on mq1_text,
                ComposeExtras compose_extras_page [compose_extras] compose_extras_extra mq2_on mq2_text,
                ReplyExtras reply_extras_page [reply_extras] reply_extras_extra mq3_on mq3_text,
                OutsideServices outside_services_page [outside_services] outside_services_extra mq4_on mq4_text,
                InspectTools inspect_tools_page [inspect_tools] inspect_tools_extra mq5_on mq5_text,
                CallExtras call_extras_page [call_extras] call_extras_extra mq6_on mq6_text,
                SoundExtras sound_extras_page [sound_extras] sound_extras_extra mq7_on mq7_text,
                ChannelExtras channel_extras_page [channel_extras] channel_extras_extra mq8b_on mq8b_text,
                AutomationExtras automation_extras_page [automation_extras] automation_extras_extra mq9_on mq9_text,
                LookExtras look_extras_page [look_extras] look_extras_extra mq10_on mq10_text,
                SystemTools system_tools_page [system_tools] system_tools_extra mq11_on mq11_text,
                WebExtras web_extras_page [web_extras] web_extras_extra mr2_on mr2_text,
                CallTools call_tools_page [call_tools] call_tools_extra mr1_on mr1_text,
                FunExtras fun_extras_page [fun_extras] fun_extras_extra mr3_on mr3_text,
                DeveloperTools developer_tools_page [developer_tools] developer_tools_extra mr5_on mr5_text,
                OutsideWindow outside_window_page [outside_window] outside_window_extra mr4_on mr4_text,
            ]
            $($rest)*
        }
    };
}

/// The enum or struct written in it, with one more variant for each batch,
/// which holds a change to its settings (`settings`), one of its plug-ins
/// (`plugins`) or its module's event (`events`), or with each batch's two
/// maps (`maps`).
macro_rules! with_batches {
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     settings $($item:tt)*) => {
        with_batches! { @add [$($batch(crate::settings::$page::Setting),)*] $($item)* }
    };
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     plugins $($item:tt)*) => {
        with_batches! { @add [$($batch(crate::settings::$page::$batch),)*] $($item)* }
    };
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     events $($item:tt)*) => {
        with_batches! { @add [$($($batch(crate::$work::Event),)?)*] $($item)* }
    };
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     maps $($item:tt)*) => {
        with_batches! { @add [$(
            pub $on: std::collections::BTreeMap<String, bool>,
            pub $text: std::collections::BTreeMap<String, String>,
        )*] $($item)* }
    };
    (@add [$($more:tt)*] $(#[$meta:meta])* pub $kind:tt $name:ident { $($own:tt)* }) => {
        $(#[$meta])* pub $kind $name { $($own)* $($more)* }
    };
}

/// The pattern of the batches' variants of the enum named after it, or, with
/// `messages`, of `Message`, where a batch may have none.
macro_rules! any_batch {
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     messages) => {
        $($(| Message::$batch(any_batch!(@event $work)))?)*
    };
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]
     $of:ident) => {
        $(| $of::$batch(..))*
    };
    (@event $work:ident) => {
        _
    };
}

macro_rules! batch_updates {
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]) => {
        /// Hands a batch's message to the module that does its work.
        pub fn update(app: &mut App, message: Message) -> Task<Message> {
            match message {
                $($(Message::$batch(event) => crate::$work::update(app, event),)?)*
                _ => unreachable!("only a batch's messages come here"),
            }
        }
    };
}
plugin_batches!(batch_updates);
