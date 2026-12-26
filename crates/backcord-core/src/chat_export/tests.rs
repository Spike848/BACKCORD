use super::*;

#[test]
fn the_file_is_named_for_its_place_and_day() {
    let day = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
    assert_eq!(
        file_name("general", ExportFormat::Text, day),
        "general-2026-11-25.txt"
    );
    assert_eq!(
        file_name("#a/b: c?", ExportFormat::Html, day),
        "a_b_ c_-2026-11-25.html"
    );
    assert_eq!(
        file_name("  ", ExportFormat::Json, day),
        "chat-2026-11-25.json"
    );
}

#[test]
fn a_day_is_typed_as_in_italy_or_as_iso() {
    let day = NaiveDate::from_ymd_opt(2026, 3, 7);
    assert_eq!(parse_day("07/03/2026"), day);
    assert_eq!(parse_day(" 7-3-2026 "), day);
    assert_eq!(parse_day("2026-03-07"), day);
    assert_eq!(parse_day("31/02/2026"), None);
    assert_eq!(parse_day("ieri"), None);
}

#[cfg(feature = "discord")]
mod rendering {
    use super::*;
    use backcord_discord::message::snowflake_at;
    use serde_json::json;

    /// 25 November 2026, 14:05 UTC, and a minute later.
    const AT: u64 = 1_795_615_500_000;

    fn messages() -> Vec<serde_json::Value> {
        vec![
            json!({
                "id": snowflake_at(AT).to_string(), "type": 0, "channel_id": "11",
                "author": {"id": "1", "username": "ann", "global_name": "Ann"},
                "content": "Hi <@2>, look <:wave:123> & <b>this</b>",
                "mentions": [{"id": "2", "username": "bob", "global_name": null}],
                "attachments": [{
                    "id": "9", "filename": "cat.png", "size": 10,
                    "url": "https://cdn.discordapp.com/attachments/11/9/cat.png",
                    "proxy_url": "https://media.discordapp.net/attachments/11/9/cat.png",
                    "content_type": "image/png", "width": 4, "height": 4
                }],
                "embeds": [],
            }),
            json!({
                "id": snowflake_at(AT + 60_000).to_string(), "type": 6, "channel_id": "11",
                "author": {"id": "2", "username": "bob"},
                "content": "", "attachments": [], "embeds": [], "mentions": [],
            }),
        ]
    }

    /// What an export of `messages`, oldest first, writes, and the files it
    /// saves, each message a page of its own.
    fn exported<Tz: TimeZone>(
        messages: &[serde_json::Value],
        title: &str,
        format: ExportFormat,
        attachments: bool,
        zone: &Tz,
    ) -> (String, Vec<(String, String)>)
    where
        Tz::Offset: std::fmt::Display,
    {
        let folder = tempfile::tempdir().unwrap();
        let mut spool = Spool::new(folder.path()).unwrap();
        for message in messages.iter().rev() {
            spool.add(vec![message.clone()]).unwrap();
        }
        assert_eq!(spool.count(), messages.len());
        let export = ChatExport {
            room: String::new(),
            title: title.into(),
            format,
            range: ExportRange::All,
            attachments,
            save_files: true,
            path: PathBuf::new(),
        };
        let mut out = Vec::new();
        let media = spool.write_in(&export, &mut out, zone).unwrap();
        (String::from_utf8(out).unwrap(), media)
    }

    fn render_in<Tz: TimeZone>(
        messages: &[serde_json::Value],
        title: &str,
        format: ExportFormat,
        attachments: bool,
        zone: &Tz,
    ) -> String
    where
        Tz::Offset: std::fmt::Display,
    {
        exported(messages, title, format, attachments, zone).0
    }

    #[test]
    fn a_page_of_many_and_an_empty_chat_are_written_whole() {
        let folder = tempfile::tempdir().unwrap();
        let mut spool = Spool::new(folder.path()).unwrap();
        let mut newest_first = messages();
        newest_first.reverse();
        spool.add(newest_first).unwrap();
        let mut seen = Vec::new();
        spool
            .each(|value, _| {
                seen.push(value);
                Ok(())
            })
            .unwrap();
        assert_eq!(seen, messages());
        let none = render_in(&[], "general", ExportFormat::Json, true, &chrono::Utc);
        assert_eq!(none, "[]\n");
    }

    #[test]
    fn text_has_a_line_a_message_with_its_files_under_it() {
        let text = render_in(
            &messages(),
            "general",
            ExportFormat::Text,
            true,
            &chrono::Utc,
        );
        assert_eq!(
            text,
            "[25/11/2026 14:05] Ann: Hi @bob, look :wave: & <b>this</b>\n\
             \x20   cat.png: https://cdn.discordapp.com/attachments/11/9/cat.png\n\
             [25/11/2026 14:06] bob pinned a message.\n"
        );
        let bare = render_in(
            &messages(),
            "general",
            ExportFormat::Text,
            false,
            &chrono::Utc,
        );
        assert!(!bare.contains("cat.png"), "files left out");
    }

    /// Channels, roles, commands and the server's pages were left as their
    /// raw tags.
    #[test]
    fn no_tag_is_written_raw() {
        let folder = tempfile::tempdir().unwrap();
        let mut spool = Spool::new(folder.path()).unwrap();
        let server = backcord_discord::ready::Server {
            text_channels: vec![backcord_discord::ready::Channel {
                id: "11".into(),
                name: "off-topic".into(),
                ..Default::default()
            }],
            threads: vec![backcord_discord::ready::Channel {
                id: "13".into(),
                name: "a thread".into(),
                ..Default::default()
            }],
            role_names: std::collections::HashMap::from([("30".into(), "Mods".into())]).into(),
            ..Default::default()
        };
        spool.know(&server);
        assert_eq!(
            readable(
                "<#11> <#12> <#13> <@&30> <@&31> </role add:77> <id:guide> <@$4> <id:no> a < b",
                &spool.names
            ),
            "#off-topic #unknown #a thread @Mods @unknown-role /role add Server Guide @game <id:no> a < b"
        );
    }

    #[test]
    fn the_page_is_escaped_with_pictures_as_links() {
        let page = render_in(
            &messages(),
            "<general>",
            ExportFormat::Html,
            true,
            &chrono::Utc,
        );
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains("<title>&lt;general&gt;</title>"));
        assert!(page.contains("&amp; &lt;b&gt;this&lt;/b&gt;"), "{page}");
        assert!(page.contains(
            "<a href=\"https://cdn.discordapp.com/attachments/11/9/cat.png\">cat.png</a>"
        ));
        assert!(!page.contains("<img"), "pictures are links");
        assert!(page.contains("25/11/2026 14:05"));
    }

    #[test]
    fn a_messages_files_of_one_name_are_saved_apart() {
        let mut messages = messages();
        let id = messages[0]["id"].as_str().unwrap().to_owned();
        let mut second = messages[0]["attachments"][0].clone();
        second["id"] = json!("10");
        second["filename"] = json!("Cat.png");
        second["url"] = json!("https://cdn.discordapp.com/attachments/11/10/Cat.png");
        messages[0]["attachments"]
            .as_array_mut()
            .unwrap()
            .push(second);
        let (_, media) = exported(&messages, "general", ExportFormat::Text, true, &chrono::Utc);
        let names: Vec<String> = media.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, [format!("{id}-cat.png"), format!("{id}-2-Cat.png")]);
    }

    #[test]
    fn json_keeps_discords_objects_oldest_first() {
        let all: Vec<serde_json::Value> = serde_json::from_str(&render_in(
            &messages(),
            "general",
            ExportFormat::Json,
            true,
            &chrono::Utc,
        ))
        .unwrap();
        assert_eq!(all, messages());
        let bare: Vec<serde_json::Value> = serde_json::from_str(&render_in(
            &messages(),
            "general",
            ExportFormat::Json,
            false,
            &chrono::Utc,
        ))
        .unwrap();
        assert!(bare[0].get("attachments").is_none());
        assert_eq!(bare[0]["content"], messages()[0]["content"]);
    }
}
