//! Chat: how messages show, the clock and the date.

use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{ANIMATES, Pref, message_size, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::choices,
    fonts::BOLD,
    form::{self, switch},
};

pub(super) const DATE_FORMATS: [&str; 3] = ["Day/Month/Year", "Month/Day/Year", "Year-Month-Day"];

impl<'a> Page<'a> {
    pub(in crate::settings) fn messages_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let size = message_size(prefs.text_size);
        let twelve = prefs.twelve_hour_clock;
        let clock = format!(
            "{}{}{}",
            if twelve { "9:41" } else { "21:41" },
            if prefs.clock_seconds { ":05" } else { "" },
            if twelve { " PM" } else { "" }
        );
        let edge = theme.line;
        // BACKCORD's logo, as the theme shows it, as the sample's picture.
        let avatar: Element<'a, Message> = match crate::rail::app_logo(&theme.id, 40) {
            Some(logo) => crate::widgets::Pic::square(logo, 40.0).radius(20.0).into(),
            None => self.cx.avatar(None, "Spike84", 40.0, 20.0, 1.0),
        };
        let preview = container(
            row![
                container(avatar).align_top(Length::Shrink),
                column![
                    row![
                        text("Spike84").size(size).font(BOLD).color(theme.text),
                        text(clock).size(size - 3.0).color(theme.muted)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(backcord_iced_kit::i18n::tr(
                        "Thinking of joining backdoor, discord.gg/backdoor666"
                    ))
                    .size(size)
                    .color(theme.text)
                ]
                .spacing(3)
                .width(Length::Fill)
            ]
            .spacing(16),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            border: crate::style::edge(edge, 8.0),
            ..Default::default()
        });
        let text_size = prefs.text_size.unwrap_or(1).clamp(0, 2) as usize;
        let date = prefs
            .date_format
            .and_then(|index| usize::try_from(index).ok())
            .unwrap_or(usize::from(twelve));
        let animate = ANIMATES
            .iter()
            .position(|kind| *kind == prefs.animate)
            .unwrap_or(0);
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Chat")),
            preview.into(),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("CHAT MESSAGE DISPLAY")),
                choices(theme, &[backcord_iced_kit::i18n::tr("Default"), backcord_iced_kit::i18n::tr("Compact")], usize::from(prefs.compact), |index| {
                    pref(Pref::Compact(index == 1))
                }),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("TEXT SIZE")),
                choices(theme, &[backcord_iced_kit::i18n::tr("Small"), backcord_iced_kit::i18n::tr("Default"), backcord_iced_kit::i18n::tr("Large")], text_size, |index| {
                    pref(Pref::TextSize(index))
                }),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("CLOCK")),
                choices(theme, &[backcord_iced_kit::i18n::tr("24-hour"), backcord_iced_kit::i18n::tr("12-hour")], usize::from(twelve), |index| {
                    pref(Pref::TwelveHour(index == 1))
                }),
                switch(
                    backcord_iced_kit::i18n::tr("Show seconds"),
                    prefs.clock_seconds,
                    Some(pref(Pref::Seconds(!prefs.clock_seconds))),
                )
                .description(backcord_iced_kit::i18n::tr("Message times show them, as 21:41:05."))
                .view(self.cx.look),
                switch(
                    backcord_iced_kit::i18n::tr("Message Preview"),
                    prefs.message_preview.unwrap_or(true),
                    Some(pref(Pref::MessagePreview(!prefs.message_preview.unwrap_or(true)))),
                )
                .description(backcord_iced_kit::i18n::tr("Above the composer, what you're writing shows as it'll look sent: bold, italics, code, quotes, headings, lists and spoilers already formatted."))
                .view(self.cx.look),
                form::heading(theme, backcord_iced_kit::i18n::tr("DATE FORMAT")),
                choices(theme, &DATE_FORMATS.map(backcord_iced_kit::i18n::tr), date, |index| {
                    pref(Pref::DateFormat(index))
                }),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("PLAY GIFS, EMOJI AND STICKERS")),
                choices(
                    theme,
                    &[backcord_iced_kit::i18n::tr("While BACKCORD is focused"), backcord_iced_kit::i18n::tr("Always"), backcord_iced_kit::i18n::tr("Never"), backcord_iced_kit::i18n::tr("Only the message under the pointer")],
                    animate,
                    |index| pref(Pref::Animate(index)),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("SHOW SPOILER CONTENT")),
                choices(
                    theme,
                    &[backcord_iced_kit::i18n::tr("On click"), backcord_iced_kit::i18n::tr("On servers I moderate"), backcord_iced_kit::i18n::tr("Always")],
                    usize::from(prefs.spoilers.min(2)),
                    |index| pref(Pref::Spoilers(index)),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("OFFICIAL MESSAGE STYLE")),
                choices(
                    theme,
                    &[
                        backcord_iced_kit::i18n::tr("Default"),
                        backcord_iced_kit::i18n::tr("No text color"),
                        backcord_iced_kit::i18n::tr("No background color"),
                        backcord_iced_kit::i18n::tr("No styling"),
                    ],
                    usize::from(prefs.official_style.min(3)),
                    |index| pref(Pref::OfficialStyle(index)),
                ),
            ]),
            form::rule(theme),
            self.flip(
                backcord_iced_kit::i18n::tr("Show emoji reactions"),
                backcord_iced_kit::i18n::tr("Reactions under messages. Hidden, you can still react from a message's menu."),
                prefs.reactions.unwrap_or(true),
                Pref::Reactions,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Show link previews"),
                backcord_iced_kit::i18n::tr("Cards for links, videos and bots under messages. Linked pictures still show."),
                prefs.link_previews.unwrap_or(true),
                Pref::LinkPreviews,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Spellcheck"),
                backcord_iced_kit::i18n::tr("Words the dictionary doesn't know are underlined as you write. Right-click one for suggestions, or to add it to the dictionary."),
                crate::spelling::on(prefs),
                Pref::Spellcheck,
            ),
            self.spelling_languages(),
            self.flip(
                backcord_iced_kit::i18n::tr("Collapse long messages"),
                backcord_iced_kit::i18n::tr("Long messages and code show their first lines, with Show more to see the rest."),
                self.cx.layout.collapse_long,
                Pref::CollapseLong,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Fold long code and quotes"),
                backcord_iced_kit::i18n::tr("A long code block or quote shows its first 12 lines, and Show more under it opens it. Each one folds by itself: the rest of the message shows."),
                prefs.fold_blocks.unwrap_or(false),
                Pref::FoldBlocks,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Code block colours"),
                backcord_iced_kit::i18n::tr("Code in a block whose fence names its language, such as ```rust, ```py or ```json, shows its keywords, strings, comments and numbers in colour, as a code editor does."),
                prefs.code_colours.unwrap_or(true),
                Pref::CodeColours,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Markdown tables"),
                backcord_iced_kit::i18n::tr("A table written as on GitHub, its cells between | and a row of dashes under the first, shows as a table, its columns aligned as the dashes say (:-: centred, --: right). One that isn't well made shows as typed."),
                prefs.markdown_tables.unwrap_or(true),
                Pref::MarkdownTables,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Show boost gems"),
                backcord_iced_kit::i18n::tr("A gem by the name of each member boosting their Discord server, in the member list."),
                prefs.boost_gems.unwrap_or(true),
                Pref::BoostGems,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Mention people you reply to"),
                backcord_iced_kit::i18n::tr("They get notified of your reply. Switch it for one reply with @ On on the reply bar."),
                prefs.reply_ping.unwrap_or(true),
                Pref::ReplyPing,
            ),
            {
                // Discord keeps it in the account's settings.
                let on = self.cx.state.discord_privacy.stickers_in_autocomplete;
                switch(
                    backcord_iced_kit::i18n::tr("Show stickers in autocomplete results"),
                    on,
                    self.linked().then(|| {
                        Message::Settings(crate::settings::Event::Privacy(
                            super::privacy::PrivacyEvent::Change(
                                backcord_core::chat::PrivacyChange::StickersInAutocomplete(!on),
                            ),
                        ))
                    }),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "Typing :word in the message box suggests the stickers named for it too, to send at once.",
                ))
                .locked(backcord_iced_kit::i18n::tr("Link a Discord account first."))
                .view(self.cx.look)
            },
            {
                // The account's too.
                let on = self.cx.state.discord_privacy.convert_emoticons;
                switch(
                    backcord_iced_kit::i18n::tr(
                        "Automatically convert emoticons in your messages to emoji",
                    ),
                    on,
                    self.linked().then(|| {
                        Message::Settings(crate::settings::Event::Privacy(
                            super::privacy::PrivacyEvent::Change(
                                backcord_core::chat::PrivacyChange::ConvertEmoticons(!on),
                            ),
                        ))
                    }),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "A :) you type is sent as its emoji. Your Discord account keeps this setting.",
                ))
                .locked(backcord_iced_kit::i18n::tr("Link a Discord account first."))
                .view(self.cx.look)
            },
            self.flip(
                backcord_iced_kit::i18n::tr("Mark messages read on Discord"),
                backcord_iced_kit::i18n::tr(
                    "Channels you read in BACKCORD show as read in the Discord apps too.",
                ),
                prefs.sync_discord_reads.unwrap_or(true),
                Pref::SyncReads,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Remove tracking from links you send"),
                backcord_iced_kit::i18n::tr("Takes out tags like utm_source and fbclid, and share ids from YouTube, Spotify and X. The links still go to the same page."),
                prefs.strip_tracking.unwrap_or(true),
                Pref::StripTracking,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Search on This PC"),
                backcord_iced_kit::i18n::tr("A search shows what the messages already kept on this computer have, On this PC, while Discord's own results load and when there's no connection. Channels you never opened here aren't in it, nor are locked chats; one deleted while BACKCORD was closed can still show until its chat opens."),
                prefs.search_here.unwrap_or(false),
                Pref::SearchHere,
            ),
            {
                let on = prefs.search_files_here.unwrap_or(false);
                switch(
                    backcord_iced_kit::i18n::tr("Search Inside Files"),
                    on,
                    prefs
                        .search_here
                        .unwrap_or(false)
                        .then(|| pref(Pref::SearchFilesHere(!on))),
                )
                .description(backcord_iced_kit::i18n::tr("Search on This PC also looks in the text of files BACKCORD already has here: the previews open in the chat, and the text files Message Logger saved of deleted messages. Each result shows the file and the line. No file is downloaded for it; PDFs aren't looked in."))
                .locked(backcord_iced_kit::i18n::tr("Turn on Search on This PC first."))
                .view(self.cx.look)
            },
            self.flip(
                backcord_iced_kit::i18n::tr("Pin for Me"),
                backcord_iced_kit::i18n::tr("Right-click a message and pick Pin for me: it stays on top of its chat for you alone, kept on this computer. Discord and the others in the chat hear nothing of it."),
                prefs.pin_for_me.unwrap_or(false),
                Pref::PinForMe,
            ),
            self.flip(
                backcord_iced_kit::i18n::tr("Bookmark Folders"),
                backcord_iced_kit::i18n::tr("Folders over the inbox's Bookmarks, kept on this computer: make one there, and put a bookmark in it with the folder button on its card."),
                prefs.bookmark_folders.unwrap_or(false),
                Pref::BookmarkFolders,
            ),
        ];
        parts.extend(self.homed_plugins(crate::settings::Section::Messages));
        parts.push(self.page_reset(crate::settings::Section::Messages));
        form::page(parts)
    }

    /// The languages the spellcheck checks, each a switch, while it's on.
    fn spelling_languages(self) -> Element<'a, Message> {
        let prefs = &self.cx.layout.prefs;
        if !crate::spelling::on(prefs) {
            return column![].into();
        }
        let theme = self.cx.look.theme;
        let chosen = crate::spelling::languages(prefs);
        let mut rows = vec![form::heading(
            theme,
            backcord_iced_kit::i18n::tr("SPELLCHECK LANGUAGES"),
        )];
        for language in backcord_core::spelling::Language::ALL {
            let on = chosen.contains(&language);
            rows.push(
                switch(
                    backcord_iced_kit::i18n::tr(language.name()),
                    on,
                    Some(pref(Pref::SpellcheckLanguage(language, !on))),
                )
                .view(self.cx.look),
            );
        }
        form::group(rows)
    }
}
