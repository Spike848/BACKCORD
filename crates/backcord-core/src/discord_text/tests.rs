use super::{open_channel::*, render::*, waiting::Sends, *};
use crate::chat::{self, ForwardFailure};
use backcord_discord::ready::Deletes;

fn message(id: &str, nonce: Option<&str>) -> Message {
    Message {
        id: id.into(),
        channel_id: "11".into(),
        nonce: nonce.map(Into::into),
        author_id: "1".into(),
        content: id.into(),
        ..Default::default()
    }
}

/// A notification of a message without text says what it carries in words
/// the window translates.
#[test]
fn a_message_without_text_says_what_it_carries() {
    let file = |image: bool, shown: Shown| Message {
        attachments: vec![backcord_discord::message::Attachment {
            image,
            shown,
            ..Default::default()
        }],
        ..message("5", None)
    };
    assert_eq!(carried(&message("5", None)), None);
    assert_eq!(carried(&file(false, Shown::Message)), Some("Sent a file"));
    assert_eq!(carried(&file(true, Shown::Message)), Some("Sent a picture"));
    assert_eq!(carried(&file(true, Shown::Sticker)), Some("Sent a sticker"));
}

#[test]
fn unavailable_discord_fails_the_interaction_with_its_nonce() {
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    without(
        Command::Discord(DiscordCommand::Interact(Box::new(
            crate::chat::Interaction::Modal {
                nonce: "click".into(),
                guild: None,
                channel: "1".into(),
                application: "2".into(),
                id: "3".into(),
                custom_id: "form".into(),
                components: serde_json::json!([]),
                files: Vec::new(),
            },
        ))),
        "Offline",
        &events,
    );
    assert!(
        matches!(received.try_recv(), Ok(Event::InteractionFailed { nonce, reason }) if nonce == "click" && reason == "Offline")
    );
}

#[test]
fn answers_discord_commands_while_discord_is_away() {
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let why = "Discord couldn't start: the credential store is locked";
    // What dialogs wait for fails, so they stop waiting.
    for command in [
        DiscordCommand::AddFriend {
            username: "ann".into(),
        },
        DiscordCommand::SetCustomStatus(None, crate::chat::StatusFrom::Mode),
        DiscordCommand::Profile {
            room: "discord:10:11".into(),
            user: "2".into(),
            effect: false,
            frame: false,
        },
    ] {
        without(Command::Discord(command), why, &events);
    }
    assert!(matches!(
        received.try_recv(),
        Ok(Event::FriendAdded(Err(error))) if error == why
    ));
    assert!(matches!(
        received.try_recv(),
        Ok(Event::CustomStatusSet(crate::chat::StatusFrom::Mode, Err(error))) if error == why
    ));
    assert!(matches!(
        received.try_recv(),
        Ok(Event::Profile { result: Err(error), .. }) if error == why
    ));
    // So does a window of older messages the timeline waits for.
    without(
        Command::Around {
            room: "discord:10:11".into(),
            item: "d:5".into(),
        },
        why,
        &events,
    );
    assert!(matches!(received.try_recv(), Ok(Event::RoomError { .. })));
    assert!(matches!(
        received.try_recv(),
        Ok(Event::HistoryLoaded {
            direction: Direction::Around,
            history: History::Failed,
            ..
        })
    ));
    // And a message to unpin, which the pins list again.
    without(
        Command::Pin {
            room: "discord:10:11".into(),
            item: "d:5".into(),
            pinned: false,
        },
        why,
        &events,
    );
    assert!(matches!(received.try_recv(), Ok(Event::RoomError { .. })));
    assert!(matches!(
        received.try_recv(),
        Ok(Event::UnpinRefused { item, .. }) if item == "d:5"
    ));
}

#[test]
fn live_events_echoes_and_failed_sends() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![message("3", None), message("5", None)]),
    );
    assert!(
        open.shown.complete,
        "a short first page is the whole channel"
    );
    assert!(open.live(&Live::Created(Arc::new(message("7", None)))));
    assert!(!open.live(&Live::Created(Arc::new(Message {
        channel_id: "12".into(),
        ..message("8", None)
    }))));
    assert!(open.live(&Live::Reaction {
        channel: "11".into(),
        message: "7".into(),
        key: "👍".into(),
        emoji: "👍".into(),
        animated: false,
        me: true,
        added: true,
        burst: None,
    }));
    let edited = Message {
        content: "changed".into(),
        edited: true,
        ..message("7", None)
    };
    open.edited(edited);
    let seven = &open.shown.messages[&7];
    assert_eq!(
        (seven.content.as_str(), seven.reactions.len()),
        ("changed", 1)
    );
    assert!(open.live(&Live::Deleted {
        channel: "11".into(),
        id: "3".into()
    }));
    let order: Vec<_> = open.shown.messages.keys().copied().collect();
    assert_eq!(order, [5, 7]);

    // A send that failed can be cancelled; one that arrives replaces its echo.
    for nonce in ["100", "101"] {
        open.sent.insert(nonce.into());
        open.pending.push(Pending {
            nonce: nonce.into(),
            body: "hi".into(),
            reply: None,
            options: Default::default(),
            files: vec![],
            failed: false,
            queued: None,
            offline: false,
            stop: Arc::default(),
            refused: None,
            upload: None,
            ticket: 0,
        });
    }
    assert!(!open.cancel("n:100"), "still sending");
    assert_eq!(
        open.sent("100", Err("refused".into())),
        Some(("refused".into(), "hi".into()))
    );
    assert!(open.cancel("n:100"));
    assert!(open.live(&Live::Created(Arc::new(message("9", Some("101"))))));
    assert!(open.pending.is_empty());
    assert_eq!(sent_id("d:9"), Some("9"));
    assert_eq!(sent_id("n:101"), None);
}

/// A message going with these files, as `start_send` leaves it.
fn going_with(open: &mut OpenChannel, nonce: &str, files: Vec<PendingFile>) {
    open.sent.insert(nonce.into());
    open.own.look(nonce, &files);
    open.pending.push(Pending {
        nonce: nonce.into(),
        body: "hi".into(),
        reply: None,
        options: Default::default(),
        files,
        failed: false,
        queued: None,
        offline: false,
        stop: Arc::default(),
        refused: None,
        upload: None,
        ticket: 0,
    });
}

/// A picture of 40 by 20 in `folder`, to send.
fn picture_file(folder: &std::path::Path) -> PendingFile {
    let path = folder.join("a.png");
    image::RgbImage::from_pixel(40, 20, image::Rgb([9, 90, 200]))
        .save(&path)
        .unwrap();
    PendingFile {
        size: std::fs::metadata(&path).unwrap().len(),
        path,
        name: "a.png".into(),
        spoiler: false,
        description: None,
        voice: None,
    }
}

/// Discord's message for the one sent under `nonce` with [`picture_file`].
fn with_picture(id: &str, nonce: &str) -> Message {
    Message {
        attachment_ids: vec!["1".into()],
        attachments: vec![backcord_discord::message::Attachment {
            name: "a.png".into(),
            image: true,
            dimensions: Some((40, 20)),
            preview_url: Some(format!("preview-{id}")),
            shown: Shown::Message,
            ..Default::default()
        }],
        ..message(id, Some(nonce))
    }
}

/// A picture sent from here is the person's own file's once Discord has it,
/// wherever it shows; one refused keeps it for Send again, and one cancelled
/// lets go of it.
#[test]
fn a_sent_picture_stays_its_own_files() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(vec![]));
    // A file each: one written again is another picture by then.
    let _folders = ["300", "301", "302"].map(|nonce| {
        let folder = tempfile::tempdir().unwrap();
        going_with(&mut open, nonce, vec![picture_file(folder.path())]);
        folder
    });
    let decoded = Arc::new(Picture::default());
    assert!(open.own_picture("300", 0, Some(decoded.clone())));
    open.sent("300", Ok(with_picture("9", "300")));
    let shared = |open: &OpenChannel, url: &str| open.previews.lock().unwrap().get(url);
    let shows = shared(&open, "preview-9").expect("shared");
    assert!(Arc::ptr_eq(&shows, &decoded));

    // One that came before its picture was decoded.
    assert!(open.live(&Live::Created(Arc::new(with_picture("10", "301")))));
    assert!(shared(&open, "preview-10").is_none());
    assert!(open.own_picture("301", 0, Some(decoded.clone())));
    assert!(shared(&open, "preview-10").is_some());

    assert!(open.own_picture("302", 0, Some(decoded.clone())));
    open.sent("302", Err("refused".into()));
    assert!(open.own.file("302", 0).unwrap().picture.is_some());
    assert!(open.cancel("n:302"));
    assert!(open.own.file("302", 0).is_none());
    assert!(!open.own_picture("302", 0, Some(decoded)), "too late");
}

/// The row of a picture going has its place and its pixels from the start,
/// and the same ones once Discord has it, whose copy isn't asked for.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_sent_pictures_row_doesnt_change_as_it_arrives() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let folder = tempfile::tempdir().unwrap();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(vec![]));
    going_with(&mut open, "300", vec![picture_file(folder.path())]);
    let going = open.publish(&discord, &done)[0].attachments[0].clone();
    assert!(going.image && going.preview.is_none());
    assert_eq!(going.dimensions, Some((40, 20)));
    let decoded = loop {
        let work = tokio::time::timeout(Duration::from_secs(10), finished.recv());
        if let Done::OwnPicture { picture, .. } = work.await.unwrap().unwrap() {
            break picture.expect("decoded");
        }
    };
    assert!(open.own_picture("300", 0, Some(decoded.clone())));
    let same = |row: &chat::Attachment| {
        assert_eq!(row.dimensions, Some((40, 20)));
        assert!(Arc::ptr_eq(row.preview.as_ref().unwrap(), &decoded));
    };
    same(&open.publish(&discord, &done)[0].attachments[0]);
    open.sent("300", Ok(with_picture("9", "300")));
    open.visible(vec!["d:9".into()]);
    let rows = open.publish(&discord, &done);
    assert_eq!((rows.len(), rows[0].item.as_str()), (1, "d:9"));
    same(&rows[0].attachments[0]);
    assert!(open.requested.is_empty(), "Discord's copy isn't asked for");
}

/// Two files are prepared at a time, given in their order; the first of them
/// that fails is the one told of, though a later one fails sooner.
#[tokio::test]
async fn files_are_prepared_two_at_a_time_in_order() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let prepare = |fails: &'static [usize]| {
        let (now, most) = (&now, &most);
        (0..6usize)
            .map(move |at| async move {
                most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
                // The earlier ones take longer.
                for _ in at..6 {
                    tokio::task::yield_now().await;
                }
                now.fetch_sub(1, SeqCst);
                if fails.contains(&at) {
                    Err(at.to_string())
                } else {
                    Ok(at)
                }
            })
            .collect::<Vec<_>>()
    };
    let all = two_at_a_time(prepare(&[])).await;
    assert_eq!(all, Ok(vec![0, 1, 2, 3, 4, 5]));
    assert_eq!(most.load(SeqCst), 2);
    assert_eq!(two_at_a_time(prepare(&[2, 3])).await, Err("2".into()));
}

/// A file changed between two tries isn't taken for the one that went.
#[test]
fn a_changed_file_is_made_from_something_else() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.txt");
    std::fs::write(&path, "one").unwrap();
    let before = made_from("a.txt", &path);
    std::fs::write(&path, "another").unwrap();
    assert_ne!(made_from("a.txt", &path), before);
}

/// A setting changed as a file is prepared, then put back, doesn't have the
/// next try take what went for what the setting asks.
#[tokio::test]
async fn a_setting_changed_as_a_file_is_prepared_sends_it_again() {
    use std::cell::{Cell, RefCell};
    let strips = Cell::new(true);
    // As `Kept::has`, each file prepared having gone.
    let noted = RefCell::new(String::new());
    let has = |made: &str| noted.replace(made.to_owned()) == made;
    let made = || std::future::ready(Ok(format!("strips {}", strips.get())));
    let changed = async {
        strips.set(false);
        Ok("raw")
    };
    assert_eq!(unless_went(has, made, changed).await, Ok(Some("raw")));
    strips.set(true);
    let again = async { Ok("stripped") };
    assert_eq!(unless_went(has, made, again).await, Ok(Some("stripped")));
    let kept = async { Ok("needless") };
    assert_eq!(unless_went(has, made, kept).await, Ok(None));
}

/// A picture still decoding as the display gets sharper has its row made anew,
/// for Discord's to be asked for: it stayed blank.
#[test]
fn a_picture_still_decoding_gives_way_on_a_sharper_display() {
    let folder = tempfile::tempdir().unwrap();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(vec![message("5", None)]));
    going_with(&mut open, "300", vec![picture_file(folder.path())]);
    open.sent("300", Ok(with_picture("9", "300")));
    open.rendered.insert(5, Arc::default());
    open.rendered.insert(9, Arc::default());
    open.hand_over_own();
    assert_eq!(open.rendered.keys().collect::<Vec<_>>(), [&5]);
}

#[test]
fn send_queue_waits_as_discord_asks_and_a_queued_send_can_be_cancelled() {
    use std::time::{Duration, SystemTime};
    let secs = Duration::from_secs;
    assert_eq!(queue_wait(true, 0, Some(secs(90))), Some(secs(90)));
    assert_eq!(queue_wait(false, 0, Some(secs(90))), None, "Send Queue off");
    assert_eq!(
        queue_wait(true, 0, None),
        None,
        "Discord didn't ask to wait"
    );
    assert_eq!(
        queue_wait(true, QUEUE_TRIES, Some(secs(5))),
        None,
        "waited enough times"
    );
    assert_eq!(
        queue_wait(true, 0, Some(QUEUE_LONGEST + secs(1))),
        None,
        "longer than Send Queue waits"
    );

    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.sent.insert("200".into());
    open.pending.push(Pending {
        nonce: "200".into(),
        body: "hi".into(),
        reply: None,
        options: Default::default(),
        files: vec![],
        failed: false,
        queued: None,
        offline: false,
        stop: Arc::default(),
        refused: None,
        upload: None,
        ticket: 0,
    });
    assert!(!open.cancel("n:200"), "still sending");
    let until = SystemTime::now() + secs(30);
    assert!(open.queued("200", Some(until)));
    assert!(!open.queued("200", Some(until)), "nothing changed");
    let stop = open.pending[0].stop.clone();
    assert!(open.cancel("n:200"), "a queued send can be cancelled");
    assert!(open.pending.is_empty());
    // Its send, waiting, wakes and gives up.
    let woke = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async { tokio::time::timeout(secs(5), stop.notified()).await });
    assert!(woke.is_ok());
    assert_eq!(
        open.sent("200", Err("held back".into())),
        None,
        "a cancelled send tells of no failure"
    );
}

#[test]
fn a_message_whose_files_are_going_can_be_cancelled() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.sent.insert("400".into());
    open.pending.push(super::open_channel::Pending {
        nonce: "400".into(),
        body: String::new(),
        reply: None,
        options: Default::default(),
        files: vec![super::open_channel::PendingFile {
            path: "clip.mp4".into(),
            name: "clip.mp4".into(),
            size: 9,
            spoiler: false,
            description: None,
            voice: None,
        }],
        failed: false,
        queued: None,
        offline: false,
        stop: Arc::default(),
        refused: None,
        upload: Some(crate::chat::UploadStage::Uploading { percent: 40 }),
        ticket: 0,
    });
    let stop = open.pending[0].stop.clone();
    assert!(open.cancel("n:400"));
    assert!(open.pending.is_empty());
    assert!(
        futures_util::FutureExt::now_or_never(stop.notified()).is_some(),
        "the upload is told to stop"
    );
    assert_eq!(open.sent("400", Err("Cancelled.".into())), None);
}

fn ids(open: &OpenChannel) -> Vec<u64> {
    open.shown.messages.keys().copied().collect()
}

/// A page as Discord sends it, when BACKCORD shows every message on it.
fn shown(messages: Vec<Message>) -> Page {
    Page {
        oldest: messages.first().map(Message::order),
        full: messages.len() >= backcord_discord::api::PAGE,
        newest: false,
        messages,
    }
}

/// A page of messages with these snowflakes, oldest first.
fn page(ids: impl IntoIterator<Item = u64>) -> Vec<Message> {
    ids.into_iter()
        .map(|id| message(&id.to_string(), None))
        .collect()
}

#[test]
fn the_latest_page_fits_what_was_kept() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    // Two full pages kept: 1000 to 1099.
    open.loaded(Load::Latest, shown(page(1050..1100)));
    open.loaded(Load::Earlier, shown(page(1000..1050)));
    assert!(!open.shown.complete);

    // Since then 1060 was deleted, 1099 edited, and 1100 to 1109 came.
    let mut latest = page((1060..1110).filter(|&id| id != 1060));
    latest.insert(0, message("1059", None));
    latest
        .iter_mut()
        .find(|message| message.id == "1099")
        .unwrap()
        .content = "edited".into();
    open.loaded(Load::Latest, shown(latest));
    assert_eq!(
        ids(&open),
        (1000..1110).filter(|&id| id != 1060).collect::<Vec<_>>()
    );
    assert_eq!(open.shown.messages[&1099].content, "edited");

    // A full page entirely newer than what's kept leaves a gap: only it stays.
    open.loaded(Load::Latest, shown(page(2000..2050)));
    assert_eq!(ids(&open), (2000..2050).collect::<Vec<_>>());
    assert!(!open.shown.complete);

    // A short page is the whole channel: what it lacks was deleted.
    open.loaded(Load::Latest, shown(page([2010, 2049])));
    assert_eq!(ids(&open), [2010, 2049]);
    assert!(open.shown.complete);
    open.loaded(Load::Latest, shown(vec![]));
    assert!(ids(&open).is_empty(), "every message deleted");
}

/// The latest page's own messages reached past what came live since the
/// connection was back, so those kept from before the outage stayed above
/// it, with nothing to tell what was missed between them.
#[test]
fn messages_missed_in_an_outage_leave_no_silent_gap() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1000..1050)));
    open.take_changes();
    open.missed();
    // Back online, one comes before the latest page does.
    open.live(&Live::Created(Arc::new(message("2050", None))));
    let (_, saved) = open.take_changes().unwrap();
    assert_eq!(
        saved.last().map(Message::order),
        Some(1049),
        "nothing past the gap goes to disk"
    );
    open.loaded(Load::Latest, shown(page(2001..2051)));
    assert_eq!(ids(&open), (2001..2051).collect::<Vec<_>>());
    assert!(!open.shown.complete, "the missed ones load above it");
    // Live events went in since: no gap to look for at the next page.
    open.loaded(Load::Earlier, shown(page(1951..2001)));
    open.loaded(Load::Latest, shown(page(2002..2052)));
    assert_eq!(ids(&open), (1951..2052).collect::<Vec<_>>());

    // Missing no more than the page holds, those kept stay.
    open.missed();
    open.live(&Live::Created(Arc::new(message("2060", None))));
    open.loaded(Load::Latest, shown(page(2011..2061)));
    assert_eq!(ids(&open), (1951..2061).collect::<Vec<_>>());

    // The page got while connecting is followed by a gap of its own.
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Early, shown(page(1000..1050)));
    open.live(&Live::Created(Arc::new(message("2050", None))));
    open.loaded(Load::Latest, shown(page(2001..2051)));
    assert_eq!(ids(&open), (2001..2051).collect::<Vec<_>>());
}

/// The latest page asked for once a connection is back failed with it still
/// settling, and what was missed stayed missing until the channel was
/// opened again.
#[tokio::test]
async fn a_failed_latest_page_is_asked_for_again() {
    use std::cell::{Cell, RefCell};
    let brief = Duration::from_millis(1);
    let (asked, told) = (Cell::new(0), RefCell::new(vec![]));
    let run = async |fails: u32, wanted: u32| {
        asked.set(0);
        told.borrow_mut().clear();
        let ask = || {
            asked.set(asked.get() + 1);
            let came = asked.get() > fails;
            async move {
                if came {
                    Ok(shown(page(1..3)))
                } else {
                    Err(anyhow::anyhow!("Can't reach Discord."))
                }
            }
        };
        let tell = |result: Result<Page, String>| told.borrow_mut().push(result.is_ok());
        ask_latest(brief, ask, || asked.get() < wanted, tell).await;
        (asked.get(), told.borrow().clone())
    };
    assert_eq!(run(2, 99).await, (3, vec![true]), "nothing said of two");
    assert_eq!(run(5, 99).await, (6, vec![false, true]), "said once");
    assert_eq!(run(5, 2).await, (2, vec![]), "closed or offline meanwhile");
}

#[test]
fn the_latest_page_is_asked_for_again_later_each_time() {
    let secs = Duration::from_secs;
    let again = |failed| latest_again(&anyhow::anyhow!("No answer."), failed, secs(1));
    assert_eq!(
        [again(1), again(2), again(3)],
        [1, 2, 4].map(|s| Some(secs(s)))
    );
    assert_eq!(again(u32::MAX), Some(secs(60)));
}

/// The newest page took the place of older messages being read when more
/// came in an outage than it holds.
#[test]
fn older_messages_being_read_stay_after_an_outage() {
    let mut channels = Channels::default();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1000..1050)));
    open.visible((1010..=1020).map(|id| format!("d:{id}")).collect());
    open.missed();
    open.live(&Live::Created(Arc::new(message("2050", None))));
    channels.open = Some(open);
    let (done, _) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut came = |channels: &mut Channels, ids: std::ops::Range<u64>| {
        finished(
            Done::History {
                room: "discord:10:11".into(),
                load: Load::Latest,
                generation: channels.open.as_ref().unwrap().generation,
                result: Ok(shown(page(ids))),
            },
            None,
            channels,
            &done,
            &events,
        );
        std::iter::from_fn(|| received.try_recv().ok()).any(|event| {
            matches!(
                event,
                Event::HistoryLoaded {
                    direction: Direction::Later,
                    history: History::Loaded { present: false, .. },
                    ..
                }
            )
        })
    };
    assert!(came(&mut channels, 2001..2051), "the window is said");
    let open = channels.open.as_mut().unwrap();
    assert!(open.detached());
    assert_eq!(ids(open), (1000..1050).collect::<Vec<_>>());
    open.present();
    assert_eq!(ids(open), (2001..2051).collect::<Vec<_>>());

    // Following the newest message, the page shows at once.
    open.visible((2040..=2050).map(|id| format!("d:{id}")).collect());
    open.missed();
    assert!(!came(&mut channels, 3001..3051));
    let open = channels.open.as_ref().unwrap();
    assert!(!open.detached());
    assert_eq!(ids(open), (3001..3051).collect::<Vec<_>>());
}

/// After an edit, its embed or a page that says no nonce, the message's row
/// went by another name, as a new one.
#[test]
fn a_sent_message_keeps_its_nonce_through_edits_and_pages() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1000..1050)));
    open.live(&Live::Created(Arc::new(message("1050", Some("77")))));
    let nonce = |open: &OpenChannel| open.shown.messages[&1050].nonce.clone();
    open.edited(Message {
        content: "changed".into(),
        edited: true,
        ..message("1050", None)
    });
    assert_eq!(nonce(&open).as_deref(), Some("77"));
    open.loaded(Load::Latest, shown(page(1001..1051)));
    assert_eq!(nonce(&open).as_deref(), Some("77"));
}

#[test]
fn messages_backcord_does_not_show_still_fill_a_page() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    // Discord sent fifty, the oldest a boost that BACKCORD doesn't show.
    let boosted = |messages| Page {
        messages,
        oldest: Some(1050),
        full: true,
        newest: false,
    };
    open.loaded(Load::Latest, boosted(page(1051..1100)));
    assert!(
        !open.shown.complete,
        "a full page with a boost isn't the start"
    );
    assert_eq!(
        open.earliest(),
        Some(1050),
        "earlier ones load from before the boost"
    );

    // A whole page of boosts moves on past them.
    open.loaded(
        Load::Earlier,
        Page {
            messages: vec![],
            oldest: Some(1000),
            full: true,
            newest: false,
        },
    );
    assert!(!open.shown.complete);
    assert_eq!(open.earliest(), Some(1000));
    open.loaded(Load::Earlier, shown(page(990..1000)));
    assert!(open.shown.complete);
    assert_eq!(open.earliest(), Some(990));

    // The latest page starting at a boost after what's kept leaves no gap.
    open.loaded(Load::Latest, boosted(page(1051..1100)));
    assert_eq!(open.earliest(), Some(990));
}

#[test]
fn closed_channels_keep_metadata_without_pinning_previews() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let with_image = |id: u64| Message {
        attachments: vec![backcord_discord::message::Attachment {
            name: "a.png".into(),
            size: None,
            url: "".into(),
            image: true,
            dimensions: None,
            preview_url: Some(format!("preview/{id}")),
            view_url: None,
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: None,
            shown: Shown::Message,
            link_url: None,
            animated: false,
            spoiler: false,
            description: None,
            ..Default::default()
        }],
        ..message(&id.to_string(), None)
    };
    // Fifty more than it keeps, the newest page with pictures.
    let total = KEPT_MESSAGES as u64 + 50;
    open.loaded(
        Load::Latest,
        shown((total - 50..total).map(with_image).collect()),
    );
    for start in (0..(total - 50) / 50).rev().map(|page| page * 50) {
        open.loaded(Load::Earlier, shown(page(start..start + 50)));
    }
    for id in total - 50..total {
        let url = format!("preview/{id}");
        open.requested.insert(url.clone());
        open.picture(url, None);
    }
    open.shelve();
    assert_eq!(ids(&open), (50..total).collect::<Vec<_>>());
    assert!(!open.shown.complete, "the oldest went, so they load again");
    assert!(
        open.pictures.is_empty(),
        "closed channels do not own decoded pixels"
    );
    open.picture(format!("preview/{}", total - 30), None);
    assert!(
        open.pictures.is_empty(),
        "a preview it gave up arrives late"
    );
}

#[test]
fn changes_render_again_only_the_messages_they_change() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let with_image = Message {
        attachments: vec![backcord_discord::message::Attachment {
            name: "a.png".into(),
            size: None,
            url: "".into(),
            image: true,
            dimensions: None,
            preview_url: Some("preview/9".into()),
            view_url: None,
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: None,
            shown: Shown::Message,
            link_url: None,
            animated: false,
            spoiler: false,
            description: None,
            ..Default::default()
        }],
        ..message("9", None)
    };
    open.loaded(
        Load::Latest,
        shown([page([3, 5, 7]), vec![with_image]].concat()),
    );
    let show = |open: &mut OpenChannel| {
        for order in [3, 5, 7, 9] {
            open.rendered.insert(order, Arc::default());
        }
    };
    let kept = |open: &OpenChannel| {
        let mut kept: Vec<u64> = open.rendered.keys().copied().collect();
        kept.sort();
        kept
    };
    show(&mut open);
    open.live(&Live::Reaction {
        channel: "11".into(),
        message: "5".into(),
        key: "👍".into(),
        emoji: "👍".into(),
        animated: false,
        me: false,
        added: true,
        burst: None,
    });
    assert_eq!(kept(&open), [3, 7, 9]);
    show(&mut open);
    open.edited(Message {
        content: "changed".into(),
        ..message("7", None)
    });
    open.live(&Live::Created(Arc::new(message("11", None))));
    assert_eq!(kept(&open), [3, 5, 9], "an edit, and a new message");
    show(&mut open);
    open.requested.insert("preview/9".into());
    open.picture("preview/9".into(), None);
    assert_eq!(kept(&open), [3, 5, 7], "its preview arrived");
    open.live(&Live::Names);
    assert_eq!(kept(&open), [3, 5, 7], "publishing checks for new names");
    open.take_changes();
    open.live(&Live::Names);
    assert!(!open.unsaved(), "its file says no names");
    open.shelve();
    assert!(open.rendered.is_empty(), "closed, it keeps fewer previews");
}

#[test]
fn votes_count_live_and_last_through_an_update_without_them() {
    use backcord_discord::message::{Poll, PollAnswer};
    let poll = |counted, votes: [usize; 2]| Poll {
        question: "Lunch?".into(),
        answers: votes
            .iter()
            .zip(1..)
            .map(|(votes, id)| PollAnswer {
                id,
                votes: *votes,
                ..Default::default()
            })
            .collect(),
        counted,
        ..Default::default()
    };
    let asked = |poll| Message {
        poll: Some(Box::new(poll)),
        ..message("5", None)
    };
    let votes = |open: &OpenChannel| -> Vec<(usize, bool)> {
        open.shown.messages[&5]
            .poll
            .as_ref()
            .unwrap()
            .answers
            .iter()
            .map(|answer| (answer.votes, answer.me))
            .collect()
    };
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(vec![asked(poll(true, [1, 0]))]));
    let vote = |answer, me, added| Live::Vote {
        channel: "11".into(),
        message: "5".into(),
        answer,
        me,
        added,
    };
    assert!(open.live(&vote(2, true, true)));
    assert!(open.live(&vote(1, false, false)));
    assert_eq!(votes(&open), [(0, false), (1, true)]);
    // An update without the votes keeps those counted; one with them
    // takes them, as when the poll closes.
    assert!(open.live(&Live::Updated(Arc::new(asked(poll(false, [0, 0]))))));
    assert_eq!(votes(&open), [(0, false), (1, true)]);
    assert!(open.live(&Live::Updated(Arc::new(asked(poll(true, [4, 2]))))));
    assert_eq!(votes(&open), [(4, false), (2, false)]);
}

#[test]
fn a_reply_keeps_its_original_through_an_update_that_leaves_it_out() {
    use backcord_discord::message::Reply;
    let reply = |reply, content: &str| Message {
        reply: Some(reply),
        content: content.into(),
        ..message("5", None)
    };
    let original = Reply::Message {
        id: "4".into(),
        author_id: "2".into(),
        author: "ann".into(),
        content: "lunch?".into(),
    };
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(vec![reply(original.clone(), "a gif")]));
    // The update that brings a link's preview doesn't say what became of the
    // original; it's still there.
    let unknown = Reply::Unknown { id: "4".into() };
    assert!(open.live(&Live::Updated(Arc::new(reply(unknown, "a gif, previewed")))));
    assert_eq!(open.shown.messages[&5].reply, Some(original));
    assert_eq!(open.shown.messages[&5].content, "a gif, previewed");
    // One that says it was deleted is believed.
    assert!(open.live(&Live::Updated(Arc::new(reply(
        Reply::Deleted,
        "a gif, previewed"
    )))));
    assert_eq!(open.shown.messages[&5].reply, Some(Reply::Deleted));
}

#[test]
fn a_reply_stops_quoting_an_original_deleted_meanwhile() {
    use backcord_discord::message::Reply;
    let quoting = |id: &str, original: &str| Message {
        reply: Some(Reply::Message {
            id: original.into(),
            author_id: "2".into(),
            author: "ann".into(),
            content: "secret".into(),
        }),
        ..message(id, None)
    };
    let deleted = |id: &str| Live::Deleted {
        channel: "11".into(),
        id: id.into(),
    };
    let reply = |open: &OpenChannel, order: u64| open.shown.messages[&order].reply.clone();
    crate::extras::test_message_logger(false);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![
            message("4", None),
            quoting("5", "4"),
            quoting("6", "3"),
        ]),
    );
    assert!(open.live(&deleted("4")));
    assert_eq!(reply(&open, 5), Some(Reply::Deleted));
    assert_eq!(reply(&open, 6), quoting("6", "3").reply, "another's stays");
    // One too old to be loaded goes from its quotes as well.
    assert!(open.live(&deleted("3")));
    assert_eq!(reply(&open, 6), Some(Reply::Deleted));

    // What Message Logger keeps stays quoted, loaded or not.
    crate::extras::test_message_logger(true);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![
            message("4", None),
            quoting("5", "4"),
            quoting("6", "3"),
        ]),
    );
    open.live(&deleted("4"));
    open.live(&deleted("3"));
    assert_eq!(reply(&open, 5), quoting("5", "4").reply);
    assert_eq!(reply(&open, 6), quoting("6", "3").reply);
    crate::extras::test_message_logger(false);
}

#[test]
fn a_reply_on_screen_looks_its_original_up_once() {
    use backcord_discord::message::Reply;
    let unknown = |id: &str, original: &str| Message {
        reply: Some(Reply::Unknown {
            id: original.into(),
        }),
        ..message(id, None)
    };
    let shows = |open: &OpenChannel, order: u64| open.shown.messages[&order].reply.clone();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![
            message("4", None),
            unknown("5", "4"),
            unknown("6", "1"),
            unknown("7", "1"),
            unknown("8", "2"),
            unknown("9", ""),
        ]),
    );
    // Nothing is asked for until a reply shows.
    assert!(open.originals_wanted().is_empty());
    open.visible(["5", "6", "7"].map(|id| format!("d:{id}")).to_vec());
    // The one loaded is quoted without asking; two replies share one question.
    assert_eq!(open.originals_wanted(), ["1"]);
    assert!(matches!(shows(&open, 5), Some(Reply::Message { id, .. }) if id == "4"));
    assert!(open.originals_wanted().is_empty(), "asked once");
    // The answer quotes it in every reply to it, and no other.
    let original = Reply::Message {
        id: "1".into(),
        author_id: "2".into(),
        author: "ann".into(),
        content: "lunch?".into(),
    };
    open.original("1", Ok(Some(original.clone())));
    assert_eq!(shows(&open, 6), Some(original.clone()));
    assert_eq!(shows(&open, 7), Some(original));
    assert_eq!(shows(&open, 8), Some(Reply::Unknown { id: "2".into() }));
    // A reply to it that comes later isn't left waiting.
    assert!(open.live(&Live::Created(Arc::new(unknown("10", "1")))));
    open.visible(["10"].map(|id| format!("d:{id}")).to_vec());
    assert_eq!(open.originals_wanted(), ["1"]);
    open.original("1", Err("refused".into()));
    // One that's gone says so; a failure leaves the reply as it was, unasked again.
    open.visible(["8", "9"].map(|id| format!("d:{id}")).to_vec());
    assert_eq!(open.originals_wanted(), ["2"], "not one with no id");
    open.original("2", Err("refused".into()));
    assert_eq!(shows(&open, 8), Some(Reply::Unknown { id: "2".into() }));
    assert!(open.originals_wanted().is_empty());
    open.original("2", Ok(None));
    assert_eq!(shows(&open, 8), Some(Reply::Deleted));
}

#[test]
fn messages_render_again_once_what_they_show_changes() {
    use backcord_discord::marked::{ChannelMarks, MarkedServer, ServerMarks};
    let server = |name: &str, unread: bool| {
        let server = backcord_discord::ready::Server {
            id: "10".into(),
            text_channels: vec![backcord_discord::ready::Channel {
                id: "11".into(),
                name: name.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        Some(MarkedServer::marked(server, ServerMarks::default(), |_| {
            ChannelMarks {
                unread,
                ..Default::default()
            }
        }))
    };
    let rendering = |names: u64, server| Rendering {
        names,
        me: "1".into(),
        blocked: vec![].into(),
        server,
        may_pin: false,
        may_forward: false,
        deletes: Deletes::Own,
        publishes: Publishes::None,
        scams: 0,
        secrets: 0,
        role_colors: false,
    };
    let shown = rendering(1, server("general", false));
    assert!(
        shown.alike(&rendering(1, server("general", true))),
        "unread"
    );
    assert!(
        !shown.alike(&rendering(1, server("chat", false))),
        "renamed"
    );
    // This account's roles decide which mentions call on it.
    let mut roles = shown.server.clone().unwrap();
    Arc::make_mut(&mut roles.marks).roles = vec!["20".into()];
    assert!(!shown.alike(&rendering(1, Some(roles))), "roles");
    assert!(
        !shown.alike(&rendering(2, server("general", false))),
        "names"
    );
    assert!(!shown.alike(&Rendering {
        blocked: vec!["2".into()].into(),
        ..rendering(1, server("general", false))
    }));
    assert!(
        !shown.alike(&Rendering {
            may_pin: true,
            ..rendering(1, server("general", false))
        }),
        "may pin"
    );
    assert!(
        !shown.alike(&Rendering {
            may_forward: true,
            ..rendering(1, server("general", false))
        }),
        "may forward"
    );
    assert!(
        !shown.alike(&Rendering {
            deletes: Deletes::Any,
            ..rendering(1, server("general", false))
        }),
        "may delete others' messages"
    );
    assert!(
        !shown.alike(&Rendering {
            role_colors: true,
            ..rendering(1, server("general", false))
        }),
        "Role Colors Everywhere"
    );
}

fn attachment(url: &str, shown: Shown) -> backcord_discord::message::Attachment {
    backcord_discord::message::Attachment {
        name: "a.png".into(),
        size: None,
        url: url.into(),
        image: true,
        dimensions: None,
        preview_url: Some(url.into()),
        view_url: None,
        still_url: None,
        placeholder: None,
        shown_size: None,
        video_url: None,
        shown,
        link_url: None,
        animated: false,
        spoiler: false,
        description: None,
        ..Default::default()
    }
}

#[test]
fn the_inbox_counts_only_attached_files() {
    let (picture, more) = super::account::inbox_files(&[
        attachment("embed", Shown::Embed(0)),
        attachment("sticker", Shown::Sticker),
        attachment("file", Shown::Message),
    ]);
    assert_eq!(picture.map(|(url, ..)| url).as_deref(), Some("file"));
    assert_eq!(more, 0, "a link's preview and a sticker aren't files");
}

#[test]
fn found_messages_preview_the_pictures_fake_nitro_left() {
    crate::extras::test_fake_nitro(crate::extras::FakeNitro {
        on: true,
        ..crate::extras::FakeNitro::OFF
    });
    let link = "https://cdn.discordapp.com/emojis/5.webp?size=48&name=talk";
    let emoji = "https://media.discordapp.net/emojis/5.webp?size=48&name=talk";
    let file = "https://cdn.discordapp.com/attachments/1/2/cat.png";
    let sent = Message {
        content: format!("look {link}"),
        attachments: vec![
            attachment(emoji, Shown::Message),
            attachment(file, Shown::Message),
        ],
        ..message("1", None)
    };
    // As `found` shows it: the cat alone.
    let shown = ChatMessage {
        attachments: vec![chat::Attachment {
            name: "cat.png".into(),
            size: None,
            image: true,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: chat::Placement::Message,
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(
        wanted_previews(&[sent], &[shown]),
        [(0, 0, file.to_owned())]
    );
    crate::extras::test_fake_nitro(crate::extras::FakeNitro::OFF);
}

#[test]
fn channels_go_to_disk_once_they_change() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    assert!(open.take_changes().is_none(), "nothing to save yet");
    open.loaded(Load::Latest, shown(page(1..=3)));
    let (channel, saved) = open.take_changes().unwrap();
    assert_eq!(channel, "11");
    assert_eq!(saved.len(), 3);
    assert!(open.take_changes().is_none(), "saved, and unchanged since");
    assert!(!open.live(&Live::Deleted {
        channel: "11".into(),
        id: "9".into()
    }));
    assert!(open.take_changes().is_none(), "a message it didn't have");
    open.deleted("2");
    let (_, saved) = open.take_changes().unwrap();
    assert_eq!(
        saved
            .iter()
            .map(|message| message.id.as_str())
            .collect::<Vec<_>>(),
        ["1", "3"]
    );
}

#[test]
fn the_thread_beside_the_channel_goes_to_disk_too() {
    let mut channels = super::channels::Channels::default();
    let mut aside = OpenChannel::new("discord:10:12").unwrap();
    aside.loaded(Load::Latest, shown(page(1..=2)));
    channels.aside = Some(aside);
    let changed = channels.take_changes();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, "12");
}

#[test]
fn an_answer_only_this_account_sees_stays_off_disk_and_goes_when_dismissed() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=3)));
    open.take_changes();
    let ephemeral = |id: &str, loading: bool| Message {
        ephemeral: true,
        loading,
        content: if loading {
            String::new()
        } else {
            "Noted".into()
        },
        ..message(id, None)
    };
    // The app thinks, then answers, only to this account.
    assert!(open.live(&Live::Created(Arc::new(ephemeral("4", true)))));
    assert!(open.live(&Live::Updated(Arc::new(ephemeral("4", false)))));
    let (_, saved) = open.take_changes().unwrap();
    assert_eq!(
        saved
            .iter()
            .map(|message| message.id.as_str())
            .collect::<Vec<_>>(),
        ["1", "2", "3"],
        "never on disk"
    );
    // Discord's history never lists it; it stays till dismissed.
    open.loaded(Load::Latest, shown(page([1, 2, 3, 5])));
    assert!(open.message(4).is_some_and(|kept| kept.content == "Noted"));
    assert!(!open.dismiss("d:3"), "only an ephemeral one is dismissed");
    assert!(open.dismiss("d:4"));
    assert!(open.message(4).is_none());
    // An update the app sends after doesn't bring it back.
    assert!(!open.live(&Live::Updated(Arc::new(ephemeral("4", false)))));
    assert!(open.message(4).is_none());
}

#[test]
fn a_page_asked_for_before_a_delete_doesnt_bring_the_message_back() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=3)));
    // Someone deletes one, and this account another, while a page asked
    // for before is on its way.
    open.live(&Live::Deleted {
        channel: "11".into(),
        id: "2".into(),
    });
    open.deleted("3");
    open.loaded(Load::Latest, shown(page(1..=4)));
    assert!(open.shown.messages.keys().eq(&[1, 4]));
}

#[test]
fn a_pin_marks_its_message_and_goes_to_disk() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=3)));
    open.take_changes();
    open.pinned("2", true);
    assert!(open.message(2).unwrap().pinned);
    let (_, saved) = open.take_changes().unwrap();
    assert!(
        saved
            .iter()
            .any(|message| message.id == "2" && message.pinned)
    );
    open.pinned("2", true);
    assert!(open.take_changes().is_none(), "pinned already");
    open.pinned("2", false);
    assert!(!open.message(2).unwrap().pinned);
}

/// A deleted message's video or voice message stops with it, unless Message
/// Logger keeps the message; another one's deletion stops nothing.
#[test]
fn what_plays_goes_with_its_deleted_message_unless_its_kept() {
    let room = "discord:10:11";
    let deleted = |id: &str, playing: &str| {
        let mut channels = Channels::default();
        let mut open = OpenChannel::new(room).unwrap();
        open.loaded(Load::Latest, shown(page([3, 5])));
        open.live(&Live::Deleted {
            channel: "11".into(),
            id: id.into(),
        });
        channels.open = Some(open);
        went(&mut channels, id, room, playing)
    };
    crate::extras::test_message_logger(false);
    assert!(deleted("5", "d:5"));
    assert!(!deleted("3", "d:5"), "another message");
    // Scrolled out of what's loaded, it plays on as others are deleted.
    assert!(!deleted("3", "d:1"));
    assert!(!deleted("5", "recorded:5"), "one not sent yet");
    crate::extras::test_message_logger(true);
    assert!(!deleted("5", "d:5"), "kept, it plays on");
    crate::extras::test_message_logger(false);
}

#[test]
fn closed_channels_follow_live_events_and_open_again() {
    let mut channels = Channels::default();
    let mut first = OpenChannel::new("discord:10:11").unwrap();
    first.loaded(Load::Latest, shown(page([3, 5])));
    channels.open = Some(first);
    channels.close();
    assert!(channels.open.is_none());
    channels.follow(&Live::Created(Arc::new(message("7", None))));
    assert!(channels.get_mut("discord:10:11").is_some());
    let again = channels.reopen("discord:10:11").unwrap();
    assert_eq!(ids(&again), [3, 5, 7]);
    assert!(again.loaded);
    assert!(channels.reopen("discord:10:11").is_none(), "taken out");
    for channel in 0..=KEPT_CHANNELS as u64 {
        channels.open = OpenChannel::new(&format!("discord:10:{channel}"));
        channels.close();
    }
    assert_eq!(channels.recent.len(), KEPT_CHANNELS);
    assert!(
        channels.get_mut("discord:10:0").is_none(),
        "the oldest went"
    );
}

/// With its first page on its way and nothing kept on disk, a channel shows
/// neither as empty nor with the one message that came live meanwhile.
#[test]
fn a_channel_whose_first_page_is_on_its_way_shows_none_of_it() {
    let opened = || {
        let mut open = OpenChannel::new("discord:10:11").unwrap();
        open.awaited = true;
        open
    };
    let came = |id: &str| Live::Created(Arc::new(message(id, None)));
    let mut open = opened();
    assert!(open.holds_back(), "its start would show");
    assert!(open.live(&came("5")));
    assert!(open.holds_back(), "a message alone would");
    open.loaded(Load::Latest, shown(page(1..=5)));
    assert!(!open.holds_back(), "all of it is there");
    // Refused, what comes live shows, but no start that isn't known.
    let mut open = opened();
    open.awaited = false;
    assert!(open.holds_back());
    assert!(open.live(&came("5")));
    assert!(!open.holds_back());
}

#[test]
fn a_busy_closed_channel_keeps_only_its_newest_messages() {
    let mut channels = Channels::default();
    let mut busy = OpenChannel::new("discord:10:11").unwrap();
    busy.loaded(Load::Latest, shown(page([1, 2])));
    channels.open = Some(busy);
    channels.close();
    let total = KEPT_MESSAGES as u64 + 50;
    for id in 3..=total {
        channels.follow(&Live::Created(Arc::new(message(&id.to_string(), None))));
    }
    let busy = channels.reopen("discord:10:11").unwrap();
    assert_eq!(ids(&busy), (51..=total).collect::<Vec<_>>());
    assert!(!busy.shown.complete, "the oldest went, so they load again");
}

/// Going through channels keeps all of the last few's messages, and of the
/// others as many as the disk does, live events or not.
#[test]
fn channels_closed_long_ago_keep_fewer_messages() {
    let mut channels = Channels::default();
    let total = KEPT_MESSAGES as u64;
    for channel in 11..=11 + FULL_CHANNELS as u64 {
        let mut open = OpenChannel::new(&format!("discord:10:{channel}")).unwrap();
        open.loaded(Load::Latest, shown(page(1..=total)));
        channels.open = Some(open);
        channels.close();
    }
    let kept = |channels: &Channels| {
        channels
            .recent
            .iter()
            .map(|channel| channel.shown.messages.len())
            .collect::<Vec<_>>()
    };
    let mut expected = vec![KEPT_MESSAGES; FULL_CHANNELS + 1];
    expected[0] = AGED_MESSAGES;
    assert_eq!(kept(&channels), expected);
    // `message` writes in channel 11, the one closed first.
    channels.follow(&Live::Created(Arc::new(message(
        &(total + 1).to_string(),
        None,
    ))));
    assert_eq!(kept(&channels), expected);
    let aged = channels.reopen("discord:10:11").unwrap();
    assert_eq!(ids(&aged).last(), Some(&(total + 1)));
    assert!(!aged.shown.complete, "the older ones load again");
}

#[test]
fn a_message_sent_while_older_ones_show_joins_the_newest() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1000..1050)));
    open.loaded(Load::Around(900), shown(page(875..925)));
    assert_eq!(open.sent("7", Ok(message("1050", Some("7")))), None);
    assert_eq!(ids(&open).last(), Some(&924));
    open.loaded(Load::Later, shown(page(925..975)));
    assert!(open.detached(), "975 to 999 are still to come");
    assert!(open.latest.as_ref().unwrap().messages.contains_key(&1050));
}

/// The save's timer runs only while there's something to save.
#[test]
fn nothing_waits_to_be_saved_once_it_was() {
    let mut channels = Channels::default();
    assert!(!channels.unsaved());
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=3)));
    channels.open = Some(open);
    assert!(channels.unsaved());
    for channel in channels.every_mut() {
        channel.take_changes();
    }
    assert!(!channels.unsaved());
    // The open one takes its messages itself; `follow` is for the others.
    channels.close();
    channels.follow(&Live::Created(Arc::new(message("4", None))));
    assert!(channels.unsaved(), "a live message is");
}

/// Each of the channels kept held the picture the pointer last came onto in
/// it, decoded at the viewer's size.
#[tokio::test]
async fn closing_lets_the_picture_fetched_ahead_go() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let picture = Arc::new(Picture::default());
    let weak = Arc::downgrade(&picture);
    let task = open.tasks.spawn(std::future::pending());
    *open.ahead.lock().unwrap() = Some(super::open_channel::Ahead {
        item: "d:1".into(),
        index: 0,
        picture: Some(picture),
        wanted: Arc::default(),
        now: Arc::default(),
        task,
    });
    open.shelve();
    assert!(weak.upgrade().is_none());
}

#[test]
fn closing_drops_an_earlier_page_that_would_leave_a_gap() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let start = 1000;
    let end = start + KEPT_MESSAGES as u64 + 50;
    open.loaded(Load::Latest, shown(page(start..end)));
    open.loading_earlier = true;
    let asked = open.generation;
    open.shelve();
    assert_eq!(ids(&open).first(), Some(&(start + 50)), "the oldest went");
    assert_ne!(open.generation, asked, "the page before them is dropped");
    assert!(!open.loading_earlier, "it's asked for anew from here");

    // As when the latest page starts after everything kept.
    open.loading_earlier = true;
    let asked = open.generation;
    open.loaded(Load::Latest, shown(page(5000..5050)));
    assert_eq!(ids(&open).first(), Some(&5000));
    assert_ne!(open.generation, asked);
    assert!(!open.loading_earlier);
}

#[test]
fn a_channel_with_a_message_not_sent_isnt_let_go() {
    let mut channels = Channels::default();
    let mut failed = OpenChannel::new("discord:10:11").unwrap();
    let nonce = failed.new_nonce();
    failed.pending.push(super::open_channel::Pending {
        nonce,
        body: "hello".into(),
        reply: None,
        options: Default::default(),
        files: Vec::new(),
        failed: true,
        queued: None,
        offline: false,
        stop: Arc::default(),
        refused: None,
        upload: None,
        ticket: 0,
    });
    channels.open = Some(failed);
    channels.close();
    for channel in 100..=100 + KEPT_CHANNELS as u64 {
        channels.open = OpenChannel::new(&format!("discord:10:{channel}"));
        channels.close();
    }
    assert_eq!(channels.recent.len(), KEPT_CHANNELS);
    assert!(channels.get_mut("discord:10:11").is_some());
}

#[test]
fn messages_with_no_connection_wait_in_order_and_can_be_cancelled() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    for nonce in ["300", "301", "302"] {
        open.sent.insert(nonce.into());
        open.pending.push(super::open_channel::Pending {
            nonce: nonce.into(),
            body: "hi".into(),
            reply: None,
            options: Default::default(),
            files: Vec::new(),
            failed: false,
            queued: None,
            offline: false,
            stop: Arc::default(),
            refused: None,
            upload: None,
            ticket: 0,
        });
    }
    assert!(open.offline("301", true));
    assert!(!open.offline("301", true), "nothing changed");
    assert!(!open.cancel("n:300"), "before it, still sending");
    let behind = open.pending[2].stop.clone();
    assert!(open.cancel("n:302"), "behind it, waiting for its turn");
    // Its send finds that it was cancelled once its turn comes.
    assert!(futures_util::FutureExt::now_or_never(behind.notified()).is_some());
    assert!(open.cancel("n:301"));
    assert!(!open.offline("301", false), "gone");
    assert_eq!(open.pending.len(), 1);
}

/// A message with a file, not sent before its chat's password was set.
fn failed_in_the_clear(nonce: &str, body: &str, path: std::path::PathBuf) -> Pending {
    Pending {
        nonce: nonce.into(),
        body: body.into(),
        reply: None,
        options: Default::default(),
        files: vec![super::open_channel::PendingFile {
            path,
            name: "plan.txt".into(),
            size: 4,
            spoiler: false,
            description: None,
            voice: None,
        }],
        failed: true,
        queued: None,
        offline: false,
        stop: Arc::default(),
        refused: Some(crate::security::WRITTEN_CLEAR.into()),
        upload: None,
        ticket: 0,
    }
}

/// Retry sent it as it was, which was refused each time.
#[test]
fn a_message_written_before_its_chats_password_is_encrypted_to_go_again() {
    use backcord_discord::secret;
    let room = "discord:10:424246";
    let clear = |body: &str| failed_in_the_clear("600", body, "plan.txt".into());
    let mut before = clear("at nine");
    crate::security::test_encrypted_messages(true);
    let unset = before.seal(room, MAX_CHARS);
    crate::security::told_secret_chat(room, Some("a shared secret".into()), true);
    let mut written = clear("at nine");
    let sealed = written.seal(room, MAX_CHARS);
    let once = written.body.clone();
    let again = written.seal(room, MAX_CHARS);
    let long = "a".repeat(MAX_CHARS);
    let mut too_long = clear(&long);
    let refused = too_long.seal(room, MAX_CHARS);
    let mut gif = clear("https://tenor.com/view/1");
    gif.options.gif = true;
    let public = gif.seal(room, MAX_CHARS);
    crate::security::test_passwords_unread(true);
    let unread = clear("at nine").seal(room, MAX_CHARS);
    crate::security::test_passwords_unread(false);
    let opened = secret::key("424246").and_then(|key| secret::open(&key, "424246", &once));
    crate::security::told_secret_chat(room, None, false);
    crate::security::test_encrypted_messages(false);
    assert_eq!((unset, before.body.as_str()), (Ok(()), "at nine"));
    assert_eq!((sealed, again), (Ok(()), Ok(())));
    assert!(secret::is_sealed(&once));
    assert_eq!(opened.as_deref(), Some("at nine"));
    assert_eq!(written.body, once, "encrypted once");
    assert_eq!(refused, Err(crate::security::SEALED_TOO_LONG));
    assert_eq!(too_long.body, long, "still there to be read");
    assert_eq!(unread, Err(crate::security::PASSWORDS_UNREAD));
    assert_eq!(public, Ok(()));
    assert_eq!(gif.body, "https://tenor.com/view/1");
}

/// A text written while files go, or while Send Queue holds one back, may
/// wait long for its turn: it can be cancelled. Only one whose turn comes
/// first holds it.
#[test]
fn a_text_behind_files_can_be_cancelled() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    for (nonce, ticket) in [("500", 1), ("501", 2), ("502", 0)] {
        open.pending.push(super::open_channel::Pending {
            nonce: nonce.into(),
            body: "hi".into(),
            reply: None,
            options: Default::default(),
            files: Vec::new(),
            failed: false,
            queued: None,
            offline: false,
            stop: Arc::default(),
            refused: None,
            upload: None,
            ticket,
        });
    }
    assert!(!open.cancel("n:501"), "nothing holds it");
    open.pending[0]
        .files
        .push(super::open_channel::PendingFile {
            path: "clip.mp4".into(),
            name: "clip.mp4".into(),
            size: 9,
            spoiler: false,
            description: None,
            voice: None,
        });
    assert!(!open.cancel("n:502"), "its turn came before");
    assert!(open.cancel("n:501"));
    assert_eq!(open.pending.len(), 2);
}

/// Send Queue's waits don't count as time without a connection, unless
/// Discord may have the message already.
#[tokio::test]
async fn a_queued_wait_adds_to_the_hour_and_lost_files_go_again_a_few_times() {
    use backcord_discord::api::Lost;
    let hour = Duration::from_secs(60 * 60);
    let now = tokio::time::Instant::now();
    let (_states, seen) = watch::channel(Arc::new(Snapshot::default()));
    let mut offline = Offline::new(seen.clone(), Sends::default());
    assert!(offline.held(hour));
    assert!(offline.left() > hour);
    offline.lost(Lost::Unsure, now);
    assert!(!offline.held(hour), "it could post it twice");
    assert!(offline.held(Duration::from_secs(5)));
    let mut offline = Offline::new(seen, Sends::default());
    for _ in 0..5 {
        offline.lost(Lost::Upload, now);
    }
    assert!(!offline.left().is_zero());
    offline.lost(Lost::Upload, now);
    assert_eq!(offline.wait().await, After::TooLate);
}

#[tokio::test]
async fn a_message_goes_again_once_the_connection_is_back_and_not_after_the_account_left() {
    use backcord_discord::api::Lost;
    assert_eq!(offline_pause(0), Duration::from_secs(1));
    assert_eq!(offline_pause(1), Duration::from_secs(2));
    assert_eq!(offline_pause(40), Duration::from_secs(30));
    let now = tokio::time::Instant::now();
    let (states, seen) = watch::channel(Arc::new(Snapshot::default()));
    let sends = Sends::default();
    let mut offline = Offline::new(seen.clone(), sends.clone());
    offline.lost(Lost::Unreached, now);
    let (back, ()) = tokio::join!(offline.wait(), async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        states.send_replace(Arc::new(Snapshot {
            status: Status::Online,
            ..Snapshot::default()
        }));
    });
    assert_eq!(back, After::Again);
    // One Discord may have taken goes again only while its nonce counts.
    if let Some(long_ago) = now.checked_sub(Duration::from_secs(180)) {
        let mut offline = Offline::new(seen.clone(), sends.clone());
        offline.lost(Lost::Unsure, long_ago);
        assert_eq!(offline.wait().await, After::TooLate);
    }
    // Once the account left, the next start shows it as not sent.
    let keeper = super::waiting::Keeper::default();
    let mut offline = Offline::new(seen.clone(), keeper.sends());
    drop(keeper);
    assert_eq!(offline.wait().await, After::Left);
    drop(states);
    let mut offline = Offline::new(seen, sends);
    assert_eq!(offline.wait().await, After::TooLate);
}

/// The computer slept through a message's pause and the time Discord knows
/// its nonce: the wait says to go again, and it must not.
#[tokio::test]
async fn a_message_slept_through_its_nonce_doesnt_go_again() {
    use backcord_discord::api::Lost;
    let now = tokio::time::Instant::now();
    let (_states, seen) = watch::channel(Arc::new(Snapshot {
        status: Status::Online,
        ..Snapshot::default()
    }));
    let mut offline = Offline::new(seen, Sends::default());
    offline.lost(Lost::Unreached, now);
    assert!(!offline.too_late(), "nothing went");
    // Two seconds of its nonce's time are left.
    let Some(earlier) = now.checked_sub(Duration::from_secs(118)) else {
        return;
    };
    offline.lost(Lost::Unsure, earlier);
    assert!(!offline.too_late());
    let (after, ()) = tokio::join!(offline.wait(), async {
        std::thread::sleep(Duration::from_secs(4));
    });
    assert_ne!(after, After::Left);
    assert!(offline.too_late(), "Discord could post it twice");
}

/// The same where the clock its time is counted by stood still meanwhile, as
/// Linux's does while the computer sleeps.
#[tokio::test]
async fn a_sleep_the_clock_leaves_out_counts_for_a_nonce() {
    use backcord_discord::api::Lost;
    let (_states, seen) = watch::channel(Arc::new(Snapshot::default()));
    let mut unsure = Offline::new(seen.clone(), Sends::default());
    let attempted = unsure.attempt();
    unsure.lost(Lost::Unsure, attempted);
    let mut unreached = Offline::new(seen, Sends::default());
    let attempted = unreached.attempt();
    unreached.lost(Lost::Unreached, attempted);
    crate::clock::pretend_slept(Duration::from_secs(300));
    assert!(unsure.too_late(), "Discord could post it twice");
    assert!(!unsure.held(Duration::from_secs(1)));
    // One that never went still waits.
    assert!(!unreached.too_late() && !unreached.left().is_zero());
}

/// What the last start left shows as not sent, with why, to be sent again
/// under its nonce or let go. It used to go by itself, up to an hour later.
#[tokio::test]
async fn a_message_left_by_the_last_start_shows_as_not_sent() {
    use super::waiting::{CLOSED, Waiting};
    let room = "discord:10:11";
    let mut open = OpenChannel::new(room).unwrap();
    let left = Waiting::new(room, "700", "hi", Some("9"), Default::default());
    let left = left.by_another_run();
    let why = left.why_not().expect("another process left it");
    open.sends.add(left.clone(), true);
    assert!(open.left_unsent(&left, &why), "it's told of");
    let pending = &open.pending[0];
    assert_eq!(
        (pending.nonce.as_str(), pending.body.as_str()),
        ("700", "hi")
    );
    assert_eq!(pending.reply.as_deref(), Some("9"));
    assert!(pending.failed && !pending.offline);
    assert_eq!(pending.refused.as_deref(), Some(CLOSED));
    // Discord had it after all: its row goes, not to be sent twice.
    let mut taken = message("701", None);
    taken.nonce = Some("700".into());
    open.loaded(Load::Latest, shown(vec![taken]));
    assert!(open.pending.is_empty());
    // Let go, it's gone.
    assert!(open.left_unsent(&left, &why));
    assert!(open.cancel("n:700"));
    assert!(open.pending.is_empty());
}

#[test]
fn messages_queued_at_once_have_nonces_of_their_own() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let nonces: HashSet<String> = (0..500).map(|_| open.new_nonce()).collect();
    assert_eq!(nonces.len(), 500);
}

#[test]
fn a_busy_open_channel_lets_go_of_messages_well_above_the_view() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page([1, 2])));
    let view = |open: &mut OpenChannel, from: u64, to: u64| {
        open.visible((from..=to).map(|id| format!("d:{id}")).collect());
    };
    // The timeline follows its newest message, and says so as each comes.
    let come = |open: &mut OpenChannel, ids: std::ops::RangeInclusive<u64>| {
        for id in ids {
            open.live(&Live::Created(Arc::new(message(&id.to_string(), None))));
            open.let_go_above_view();
        }
    };
    // Without a view, nothing is known to be off screen.
    come(&mut open, 3..=400);
    assert_eq!(open.shown.messages.len(), 400);
    // Following the newest, it keeps the newest it keeps when closed.
    view(&mut open, 390, 400);
    come(&mut open, 401..=401);
    assert_eq!(ids(&open), (202..=401).collect::<Vec<_>>());
    assert!(!open.shown.complete, "the oldest went, so they load again");
    come(&mut open, 402..=500);
    assert_eq!(open.shown.messages.len(), 299, "not each time one comes");
    // Those in view and some above them stay, wherever the view is.
    view(&mut open, 220, 230);
    come(&mut open, 501..=600);
    assert_eq!(ids(&open).first(), Some(&202));
    view(&mut open, 400, 410);
    come(&mut open, 601..=601);
    assert_eq!(ids(&open).first(), Some(&350));
}

#[test]
fn a_channel_read_far_above_its_newest_becomes_a_window() {
    let newest = |open: &OpenChannel| -> Vec<u64> {
        open.latest
            .as_ref()
            .map(|latest| latest.messages.keys().copied().collect())
            .unwrap_or_default()
    };
    let view = |open: &mut OpenChannel, from: u64, to: u64| {
        open.visible((from..=to).map(|id| format!("d:{id}")).collect());
    };

    // Scrolled up a page at a time, the newest leave the run.
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(10_000..10_050)));
    for start in (9_450..10_000).rev().step_by(50).map(|last| last - 49) {
        view(&mut open, start + 50, start + 60);
        open.loaded(Load::Earlier, shown(page(start..start + 50)));
        assert!(!open.let_go_below_view(), "not until it holds many");
    }
    assert_eq!(open.shown.messages.len(), 600);
    view(&mut open, 9_450, 9_460);
    open.loaded(Load::Earlier, shown(page(9_400..9_450)));
    assert!(open.let_go_below_view());
    assert!(open.detached());
    assert_eq!(ids(&open), (9_400..9_600).collect::<Vec<_>>());
    assert_eq!(newest(&open), (9_850..10_050).collect::<Vec<_>>());
    assert!(!open.let_go_below_view(), "once");
    // Jump to present shows them, as they were kept.
    open.present();
    assert_eq!(ids(&open), (9_850..10_050).collect::<Vec<_>>());
    assert!(!open.shown.complete);

    // Left scrolled up while messages come, it grows no more.
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..51)));
    view(&mut open, 10, 20);
    let mut became = 0;
    for id in 51..=2_000 {
        open.live(&Live::Created(Arc::new(message(&id.to_string(), None))));
        became += usize::from(open.let_go_below_view());
    }
    assert_eq!(became, 1);
    assert_eq!(ids(&open), (1..=200).collect::<Vec<_>>());
    assert_eq!(newest(&open), (1_801..=2_000).collect::<Vec<_>>());

    // Read on downwards, the window lets go of what's well above the view.
    view(&mut open, 190, 199);
    open.loaded(Load::Later, shown(page(201..251)));
    open.loaded(Load::Later, shown(page(251..301)));
    assert_eq!(ids(&open).first(), Some(&1), "not at each page");
    view(&mut open, 290, 299);
    open.loaded(Load::Later, shown(page(301..351)));
    assert_eq!(ids(&open), (151..=350).collect::<Vec<_>>());
    assert!(open.detached() && !open.shown.complete);

    // Near the newest, or with nothing known to be in view, it stays whole.
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..701)));
    assert!(!open.let_go_below_view());
    view(&mut open, 400, 410);
    assert!(!open.let_go_below_view());
}

#[test]
fn a_window_of_older_messages_shows_in_place_of_the_newest_until_it_reaches_them() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let newest = |open: &OpenChannel| -> Vec<u64> {
        open.latest
            .as_ref()
            .map(|latest| latest.messages.keys().copied().collect())
            .unwrap_or_default()
    };
    assert!(!open.synced);
    open.loaded(Load::Latest, shown(page(1000..1050)));
    assert!(open.synced, "the latest page came");
    // Around a message among the newest shown, they're what shows around
    // it, without asking.
    assert!(open.reaches(1020) && open.reaches(1000));
    assert!(!open.reaches(999));
    open.loaded(Load::Around(900), shown(page(875..925)));
    assert!(!open.reaches(900), "not while a window shows");
    assert!(open.detached());
    assert!(!open.shown.complete, "a whole half before the snowflake");
    assert_eq!(ids(&open), (875..925).collect::<Vec<_>>());
    assert_eq!(newest(&open), (1000..1050).collect::<Vec<_>>(), "kept");

    // New messages join the newest kept, not the window; edits show in both.
    assert!(!open.live(&Live::Created(Arc::new(message("1050", None)))));
    assert_eq!(newest(&open).last(), Some(&1050));
    assert_eq!(ids(&open).last(), Some(&924));
    assert!(open.live(&Live::Updated(Arc::new(Message {
        content: "edited".into(),
        ..message("900", None)
    }))));
    assert_eq!(open.shown.messages[&900].content, "edited");
    let (_, saved) = open.take_changes().unwrap();
    assert_eq!(
        saved.last().map(|message| message.id.as_str()),
        Some("1050"),
        "the newest go to disk, not the window"
    );

    // Earlier pages grow it up to what a closed channel keeps, letting go
    // of its newest messages, which load again.
    for start in [825, 775, 725, 675] {
        open.loaded(Load::Earlier, shown(page(start..start + 50)));
    }
    assert_eq!(ids(&open), (675..875).collect::<Vec<_>>());
    // Newer pages keep the oldest, above what's on screen.
    open.loaded(Load::Later, shown(page(875..925)));
    open.loaded(Load::Later, shown(page(925..975)));
    assert_eq!(ids(&open), (675..975).collect::<Vec<_>>());
    assert!(open.detached());
    // One that reaches the newest kept shows them with it, as they are.
    open.loaded(Load::Later, shown(page(975..1025)));
    assert!(!open.detached());
    assert_eq!(ids(&open).last(), Some(&1050));
    assert_eq!(open.shown.messages[&1050].content, "1050");
    assert!(open.live(&Live::Created(Arc::new(message("1051", None)))));

    // Back to the present, the newest show again as they were kept.
    open.loaded(Load::Around(500), shown(page(475..525)));
    let generation = open.generation;
    open.present();
    assert!(!open.detached());
    assert_eq!(ids(&open).first(), Some(&675), "the window went");
    assert_ne!(
        open.generation, generation,
        "pages for the window are dropped"
    );

    // A short page after a window is the newest, even with nothing kept.
    let mut fresh = OpenChannel::new("discord:10:11").unwrap();
    fresh.loaded(Load::Around(10), shown(page(5..15)));
    assert!(fresh.detached());
    assert!(
        fresh.shown.complete,
        "too few before the snowflake: the start"
    );
    fresh.loaded(Load::Later, shown(page(15..20)));
    assert!(!fresh.detached());
    assert_eq!(ids(&fresh), (5..20).collect::<Vec<_>>());

    // Less than half a page from the snowflake on reaches the newest
    // message, so it isn't a window, and the newest kept join it.
    let mut opened = OpenChannel::new("discord:10:11").unwrap();
    opened.loaded(Load::Latest, shown(page(100..150)));
    opened.loaded(
        Load::Around(130),
        Page {
            newest: true,
            ..shown(page(105..140))
        },
    );
    assert!(!opened.detached());
    assert_eq!(ids(&opened), (100..150).collect::<Vec<_>>());

    // Closing lets the window go.
    fresh.loaded(Load::Latest, shown(page(100..150)));
    fresh.loaded(Load::Around(7), shown(page(5..55)));
    assert!(fresh.detached());
    fresh.shelve();
    assert!(!fresh.detached());
    assert_eq!(ids(&fresh), (100..150).collect::<Vec<_>>());
}

#[test]
fn pages_for_what_showed_before_are_dropped() {
    let mut channels = Channels::default();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(100..150)));
    open.loading_earlier = true;
    open.present();
    open.generation += 1;
    channels.open = Some(open);
    let (done, _) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    finished(
        Done::History {
            room: "discord:10:11".into(),
            load: Load::Earlier,
            generation: 0,
            result: Ok(shown(page(50..100))),
        },
        None,
        &mut channels,
        &done,
        &events,
    );
    assert!(received.try_recv().is_err(), "nothing is said of it");
    assert_eq!(
        ids(channels.open.as_ref().unwrap()),
        (100..150).collect::<Vec<_>>()
    );
}

#[test]
fn the_newest_page_shows_while_connecting_and_the_latest_is_still_due() {
    let mut channels = Channels::default();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    // Kept on disk.
    for message in page(100..110) {
        open.insert(message);
    }
    channels.open = Some(open);
    let (done, _) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut came = |load, result| {
        finished(
            Done::History {
                room: "discord:10:11".into(),
                load,
                generation: 0,
                result,
            },
            None,
            &mut channels,
            &done,
            &events,
        );
        let mut loaded = 0;
        while let Ok(event) = received.try_recv() {
            assert!(!matches!(event, Event::RoomError { .. }), "no error shows");
            loaded += usize::from(matches!(event, Event::HistoryLoaded { .. }));
        }
        let open = channels.open.as_ref().unwrap();
        (ids(open), open.synced, loaded)
    };
    let kept = (100..110).collect::<Vec<_>>();
    assert_eq!(
        came(Load::Early, Err("no connection".into())),
        (kept, false, 0),
        "failed, what was kept shows on"
    );
    assert_eq!(
        came(Load::Early, Ok(shown(page(105..155)))),
        ((100..155).collect(), false, 0)
    );
    assert_eq!(
        came(Load::Latest, Ok(shown(page(106..156)))),
        ((100..156).collect(), true, 1)
    );
    // One that comes after it knows less.
    assert_eq!(
        came(Load::Early, Ok(shown(page(105..155)))),
        ((100..156).collect(), true, 0)
    );
}

/// The fake Discord's server and its #general.
const FAKE_GUILD: &str = "1400000000000000100";
const FAKE_GENERAL: &str = "1400000000000000102";

/// Held to read by the tests that count on Bob being a Mod in the fake's
/// server, and to write by the one that takes his role away for a while:
/// the tests share the fake and run side by side.
static BOB_A_MOD: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

/// Discord connected to the fake server, once it's online. Run the tests
/// that use it with scripts/test-fake-discord.
async fn fake_discord() -> Discord {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut snapshots = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        snapshots.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    discord
}

/// Applies finished work until `found` picks an event it led to.
async fn until<T>(
    discord: &Discord,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    finished: &mut UnboundedReceiver<Done>,
    events: &mut UnboundedReceiver<Event>,
    found: impl Fn(&Event) -> Option<T>,
) -> T {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            while let Ok(event) = events.try_recv() {
                if let Some(found) = found(&event) {
                    return found;
                }
                if let Event::RoomError { message, .. } = event {
                    panic!("{message}");
                }
            }
            let work = finished.recv().await.expect("work goes on");
            let (to, mut from) = tokio::sync::mpsc::unbounded_channel();
            super::finished(work, Some(discord), channels, done, &to);
            drop(to);
            while let Some(event) = from.recv().await {
                if let Some(found) = found(&event) {
                    return found;
                }
                if let Event::RoomError { message, .. } = event {
                    panic!("{message}");
                }
            }
        }
    })
    .await
    .expect("timed out waiting for Discord")
}

/// Asks one of the fake's controls, and returns its whole answer, in lower
/// case.
async fn crowd_control(method: &str, path: &str, body: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let server = backcord_discord::client::test_server().unwrap();
    let address = server.trim_start_matches("http://").trim_end_matches('/');
    let mut control = tokio::net::TcpStream::connect(address).await.unwrap();
    let length = body.len();
    let asked = format!(
        "{method} /_control/{path} HTTP/1.1\r\nHost: {address}\r\n\
         Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    );
    control.write_all(asked.as_bytes()).await.unwrap();
    // By its length: Bun can leave the connection open a while after.
    let mut answer = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&answer).to_lowercase();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|length| length.trim().parse::<usize>().ok());
            if length.is_some_and(|length| body.len() >= length) {
                assert!(text.starts_with("http/1.1 200"), "{text}");
                return text;
            }
        }
        let read = control.read_buf(&mut answer).await.unwrap();
        assert!(read > 0, "cut short: {text}");
    }
}

/// Sixty people moved from one voice channel to another, by a limit of 10
/// each second and a half: every one goes, in about the time that takes,
/// and Discord refuses none.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn sixty_people_move_as_fast_as_the_limit_lets() {
    use crate::chat::{MemberChange, PacedKind, PacedStep};
    const CROWD: &str = "1400000000000000109";
    const HALL: &str = "1400000000000000108";
    let discord = fake_discord().await;
    crowd_control("POST", "move-limit", r#"{"limit":10,"window":1.5}"#).await;
    crowd_control("POST", "voice-crowd", "60").await;
    let in_voice = |channel: &'static str, count: usize| {
        let mut snapshots = discord.snapshots();
        async move {
            let there = snapshots.wait_for(|snapshot| {
                snapshot
                    .voice
                    .get(channel)
                    .is_some_and(|people| people.len() == count)
            });
            let there = tokio::time::timeout(Duration::from_secs(10), there).await;
            assert!(there.is_ok(), "{count} in {channel}");
        }
    };
    in_voice(CROWD, 60).await;
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let steps = (0..60_u64)
        .map(|at| PacedStep::Member {
            server: discord::server_id(FAKE_GUILD),
            user: (1_400_000_000_000_100_000 + at).to_string(),
            change: MemberChange::Move(Some(discord::room_id(FAKE_GUILD, HALL))),
        })
        .collect();
    let began = std::time::Instant::now();
    let left = paced::command(
        Command::Discord(DiscordCommand::Paced {
            kind: PacedKind::Move,
            steps,
        }),
        Ok(&discord),
        &done,
        &events,
    );
    assert!(left.is_none());
    let ended = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Event::PacedDone {
                done,
                total,
                failures,
                ..
            } = received.recv().await.expect("the job goes on")
            {
                return (done, total, failures);
            }
        }
    })
    .await
    .expect("the job ends");
    let took = began.elapsed();
    assert_eq!(ended, (60, 60, Vec::new()));
    in_voice(HALL, 60).await;
    // Five waits of 1.5 s, and little more.
    assert!(took >= Duration::from_secs(7), "{took:?}");
    assert!(took < Duration::from_secs(12), "{took:?}");
    let limit = crowd_control("GET", "move-limit", "").await;
    assert!(limit.contains(r#""refused":0"#), "{limit}");
    crowd_control("POST", "voice-crowd", "0").await;
    crowd_control("POST", "move-limit", "{}").await;
}

/// The sign-in card's "Log in with token": the window's click links with
/// the token through `discord_link`, and the fake's token signs in.
#[test]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
fn the_sign_in_cards_token_links_the_account() {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let token = backcord_discord::token::load().expect("the fake's token");
    let runtime = crate::runtime::BackgroundRuntime::new().expect("a runtime");
    let (_task, mut progress) = crate::discord_link::start(&runtime, Some(token));
    assert_eq!(
        progress.blocking_recv(),
        Some(crate::discord_link::Progress::Linked)
    );
}

/// The profile beside a DM with Dave, who wears a frame: the panel's
/// command asks for it, and its layers come with the profile or after it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_dm_panels_profile_brings_its_frame() {
    const DAVE: &str = "1400000000000000004";
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    command(
        Command::Discord(DiscordCommand::Profile {
            room: discord::room_id(discord::DM_GUILD, "1400000000000000122"),
            user: DAVE.into(),
            effect: false,
            frame: true,
        }),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    // The profile's task sends straight to the window, with no work to finish.
    let frame = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match received.recv().await.expect("the profile answers") {
                Event::Profile {
                    user,
                    result: Ok(profile),
                    ..
                } if user == DAVE && !profile.frame.is_empty() => break profile.frame,
                Event::ProfileFrame { user, frame } if user == DAVE => break frame,
                Event::Profile {
                    result: Err(error), ..
                } => panic!("{error}"),
                _ => {}
            }
        }
    })
    .await
    .expect("timed out waiting for the frame");
    let kinds: Vec<_> = frame
        .iter()
        .map(|layer| (layer.kind.as_str(), layer.front))
        .collect();
    assert_eq!(kinds, [("border", false), ("staple", true)]);
    assert!(frame.iter().all(|layer| {
        layer
            .src
            .contains("/collectibles-shop/1500000000000000011/")
    }));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn the_sticker_picker_lists_the_servers_own_stickers() {
    // READY gives each server's own stickers, as Discord's client reads them
    // there: the picker asks for no server's list.
    let discord = fake_discord().await;
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == FAKE_GUILD)
        .expect("the fake's server");
    assert!(
        server.stickers.iter().any(|sticker| sticker.name == "Wave"),
        "the server's own stickers come with it: {:?}",
        server.stickers
    );
}

/// A role copied without all Discord was asked for is said to be there: told
/// that it didn't work, somebody would copy it again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_role_copied_in_part_is_said_to_be_there() {
    use crate::chat::{RoleAction, RoleChange, ServerSettingsPage};
    const CREW: &str = "1400000000000000112";
    const LEADS: &str = "1400000000000000113";
    let discord = fake_discord().await;
    let copied = async |role: &str, name: &str, permissions: u64| {
        let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let mut channels = Channels::default();
        let role = RoleChange {
            id: role.into(),
            name: name.into(),
            permissions,
            color: 0,
            secondary_color: None,
            tertiary_color: None,
            hoist: false,
            mentionable: false,
            icon: None,
            unicode_emoji: None,
        };
        command(
            Command::Discord(DiscordCommand::RoleAction {
                server: discord::server_id(FAKE_GUILD),
                action: RoleAction::Duplicate {
                    role: Box::new(role),
                    name: name.into(),
                },
            }),
            Ok(&discord),
            &mut channels,
            &done,
            &events,
        );
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Event::ServerSettingsSaved { result, .. } =
                    received.recv().await.expect("it answers")
                {
                    break result;
                }
            }
        })
        .await
        .expect("it ends");
        // What Discord made, taken away again for the other tests.
        let page = discord.roles_page(FAKE_GUILD).await.unwrap();
        let made: Vec<_> = page
            .roles
            .into_iter()
            .filter(|role| role.name == name)
            .collect();
        for role in &made {
            discord.delete_role(FAKE_GUILD, &role.id).await.unwrap();
        }
        (result, made)
    };

    // Administrator isn't Alice's to give: the copy never gets it.
    let (result, made) = copied(CREW, "Refused copy", 8).await;
    let why = result.expect_err("its settings were refused");
    assert!(why.starts_with("The role was copied, but without"), "{why}");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].permissions, 0);

    // Below Leads is above her: the copy stays where it was made, and opens.
    let (result, made) = copied(LEADS, "Unmoved copy", 0).await;
    assert_eq!(made.len(), 1);
    let Ok(ServerSettingsPage::Roles(page)) = result else {
        panic!("the roles");
    };
    assert_eq!(page.open.as_deref(), Some(made[0].id.as_str()));
}

/// Delete all DMs passes over a chat Discord refuses, and ends saying which.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn delete_all_dms_skips_a_chat_it_cant_reach() {
    use crate::application::{WipeQueue, WipeTarget};
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let user = discord.snapshots().borrow().user_id.clone().unwrap();
    let gone = [
        WipeTarget::Channel("999999999999999998".into()),
        WipeTarget::User("999999999999999999".into()),
    ];
    command(
        Command::Discord(DiscordCommand::WipeDms(Box::new(WipeQueue {
            user,
            total: gone.len(),
            left: gone.clone().into(),
            ..WipeQueue::default()
        }))),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let end = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Event::WipedDms(report) = received.recv().await.expect("it answers")
                && report.ended
            {
                break report;
            }
        }
    })
    .await
    .expect("it ends");
    assert_eq!((end.done, end.deleted), (2, 0));
    // The two are tried side by side: either may fail first.
    assert_eq!(end.missed.len(), gone.len());
    assert!(gone.iter().all(|chat| end.missed.contains(chat)));
    assert_eq!(end.error, None);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn export_chat_writes_a_channels_history_to_a_file() {
    use crate::chat_export::{ChatExport, ExportEnd, ExportFormat, ExportRange};
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.local/export-chat-test");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("general.txt");
    let _ = std::fs::remove_file(&path);
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Discord(DiscordCommand::ExportChat(Box::new(ChatExport {
            save_files: false,
            room: room.clone(),
            title: "general".into(),
            format: ExportFormat::Text,
            range: ExportRange::All,
            attachments: true,
            path: path.clone(),
        }))),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let mut counts = vec![];
    let end = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Event::ChatExported {
                room: exported,
                messages,
                end,
            } = received.recv().await.expect("the export answers")
            {
                assert_eq!(exported, room);
                match end {
                    Some(end) => break (messages, end),
                    None => counts.push(messages),
                }
            }
        }
    })
    .await
    .expect("timed out waiting for the export");
    assert_eq!(end.1, ExportEnd::Saved(path.clone()));
    assert!(end.0 >= 60, "#general's sixty at least: {}", end.0);
    assert!(!counts.is_empty() && counts.windows(2).all(|pair| pair[0] < pair[1]));
    let text = std::fs::read_to_string(&path).unwrap();
    let first = text.lines().next().unwrap();
    assert!(first.starts_with('['), "{first}");
    assert!(
        text.lines()
            .any(|line| line.contains(": Welcome to **BACKCORD**")),
        "the channel's first message"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn earlier_history_loads_a_page_at_a_time_until_the_first_message() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let first = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Timeline { messages, .. } => Some(messages.len()),
            _ => None,
        },
    )
    .await;
    // The fake's boost is on it, unless the service tests have posted since.
    let page = backcord_discord::api::PAGE;
    assert!(
        (page - 1..=page).contains(&first),
        "the latest page, less a boost on it"
    );
    let mut pages = 0;
    let history = loop {
        // Asking twice while a page loads loads it once.
        for _ in 0..2 {
            command(
                Command::Earlier(room.clone()),
                Ok(&discord),
                &mut channels,
                &done,
                &events,
            );
        }
        let history = until(
            &discord,
            &mut channels,
            &done,
            &mut finished,
            &mut received,
            |event| match event {
                Event::HistoryLoaded {
                    direction: Direction::Earlier,
                    history,
                    ..
                } => Some(*history),
                _ => None,
            },
        )
        .await;
        pages += 1;
        tokio::time::sleep(Duration::from_millis(200)).await;
        while let Ok(work) = finished.try_recv() {
            assert!(
                !matches!(
                    work,
                    Done::History {
                        load: Load::Earlier,
                        ..
                    }
                ),
                "no second page was asked for"
            );
            super::finished(work, Some(&discord), &mut channels, &done, &events);
        }
        let more = History::Loaded {
            start: false,
            present: true,
        };
        if history != more || pages > 20 {
            break history;
        }
    };
    let start = History::Loaded {
        start: true,
        present: true,
    };
    assert_eq!(history, start);
    let open = channels.open.as_ref().unwrap();
    assert!(open.shown.complete);
    assert!(
        open.shown
            .messages
            .values()
            .next()
            .unwrap()
            .content
            .starts_with("Welcome to **BACKCORD**"),
        "the channel's first message is loaded"
    );
    // Once it is, asking again says so at once.
    while received.try_recv().is_ok() {}
    command(
        Command::Earlier(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    assert!(matches!(
        received.try_recv(),
        Ok(Event::HistoryLoaded { history, .. }) if history == start
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_channel_reopened_in_step_with_live_events_asks_for_nothing() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let run = |command: Command, channels: &mut Channels| {
        super::command(command, Ok(&discord), channels, &done, &events);
    };
    run(Command::Open(room.clone()), &mut channels);
    until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::HistoryLoaded {
                direction: Direction::Latest,
                ..
            } => Some(()),
            _ => None,
        },
    )
    .await;
    // Closed and opened again, it shows what it kept and says its newest
    // messages are in, without asking Discord.
    let reopen = |channels: &mut Channels, received: &mut UnboundedReceiver<Event>| {
        run(Command::CloseRoom, channels);
        while received.try_recv().is_ok() {}
        run(Command::Open(room.clone()), channels);
        std::iter::from_fn(|| received.try_recv().ok()).any(|event| {
            matches!(
                event,
                Event::HistoryLoaded {
                    direction: Direction::Latest,
                    history: History::Loaded { present: true, .. },
                    ..
                }
            )
        })
    };
    assert!(reopen(&mut channels, &mut received), "said at once");
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(work) = finished.try_recv() {
        assert!(
            !matches!(
                work,
                Done::History {
                    load: Load::Latest,
                    ..
                }
            ),
            "the latest page wasn't asked for again"
        );
    }
    // Once live events may have gone by without it, it asks again.
    run(Command::CloseRoom, &mut channels);
    channels.missed();
    assert!(!reopen(&mut channels, &mut received), "not until it came");
    let work = tokio::time::timeout(Duration::from_secs(5), finished.recv())
        .await
        .expect("the latest page loads")
        .unwrap();
    assert!(matches!(
        work,
        Done::History {
            load: Load::Latest,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_thread_beside_the_open_channel_shows_its_own_pages() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let general = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let plans = discord
        .snapshots()
        .borrow()
        .servers
        .iter()
        .flat_map(|server| &server.threads)
        .find(|thread| thread.name == "Plans")
        .map(|thread| discord::room_id(FAKE_GUILD, &thread.id))
        .expect("the fake's Plans thread");
    command(
        Command::Open(general.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    command(
        Command::Aside(Some(plans.clone())),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    // What was kept on disk shows at once; the page Discord sends follows.
    while received.try_recv().is_ok() {}
    let authors = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Timeline { room, messages } if *room == plans => Some(
                messages
                    .iter()
                    .map(|message| message.author.clone())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        },
    )
    .await;
    assert!(
        authors.iter().any(|author| author == "Carol"),
        "{authors:?}"
    );
    assert_eq!(channels.open.as_ref().unwrap().room, general);
    command(
        Command::Aside(None),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    assert!(channels.aside.is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_thread_beside_the_open_channel_plays_its_videos() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut chat = Chat::start().unwrap().expect("the fake's account");
    let mut snapshots = chat.discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        snapshots.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let general = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let (plans, plans_id) = chat
        .discord
        .snapshots()
        .borrow()
        .servers
        .iter()
        .flat_map(|server| &server.threads)
        .find(|thread| thread.name == "Plans")
        .map(|thread| (discord::room_id(FAKE_GUILD, &thread.id), thread.id.clone()))
        .expect("the fake's Plans thread");
    // The clip is there before the thread opens, so its first page has it.
    let server = backcord_discord::client::test_server().unwrap();
    let address = server.trim_start_matches("http://").trim_end_matches('/');
    let mut control = tokio::net::TcpStream::connect(address).await.unwrap();
    control
        .write_all(
            format!(
                "POST /_control/clip?channel={plans_id} HTTP/1.1\r\nHost: {address}\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut answer = String::new();
    control.read_to_string(&mut answer).await.unwrap();
    assert!(answer.contains("video posted"), "{answer}");

    chat.command(Command::Open(general), &events);
    chat.command(Command::Aside(Some(plans.clone())), &events);
    let (item, index) = until(
        &chat.discord,
        &mut chat.channels,
        &chat.done,
        &mut chat.finished,
        &mut received,
        |event| match event {
            Event::Timeline { room, messages } if *room == plans => {
                messages.iter().find_map(|message| {
                    let index = message
                        .attachments
                        .iter()
                        .position(|attachment| attachment.video)?;
                    Some((message.item.clone(), index))
                })
            }
            _ => None,
        },
    )
    .await;
    // A test binary can't be the video's worker, which is no matter here: what
    // this asks is whether the thread's video was found.
    chat.command(
        Command::PlayVideo {
            room: plans.clone(),
            item: item.clone(),
            index,
            width: 320,
            height: 180,
            speakers: None,
        },
        &events,
    );
    let playing = std::iter::from_fn(|| received.try_recv().ok())
        .find_map(|event| match event {
            Event::Video(video) => video,
            _ => None,
        })
        .expect("the video started");
    assert_eq!(
        (playing.room.as_str(), playing.item.as_str()),
        (plans.as_str(), item.as_str())
    );
    assert_ne!(
        playing.error.as_deref(),
        Some("This video is no longer available.")
    );

    // Closing the thread stops its video.
    chat.command(Command::Aside(None), &events);
    assert!(chat.video.is_none());
    assert!(
        std::iter::from_fn(|| received.try_recv().ok())
            .any(|event| matches!(event, Event::Video(None)))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_jump_shows_the_messages_around_one_then_newer_pages_to_the_present() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    // Opened by hand, without its latest page, so the window of the fake's
    // short history doesn't reach the newest messages kept at once.
    channels.open = OpenChannel::new(&room);
    let welcome = discord
        .pins(FAKE_GUILD, FAKE_GENERAL)
        .await
        .unwrap()
        .into_iter()
        .find(|message| message.content.starts_with("Welcome to **BACKCORD**"))
        .expect("the fake pins Bob's welcome")
        .id;
    let run = |command: Command, channels: &mut Channels| {
        super::command(command, Ok(&discord), channels, &done, &events);
    };
    run(
        Command::Around {
            room: room.clone(),
            item: format!("d:{welcome}"),
        },
        &mut channels,
    );
    // Said before the window is published, which then shows the message.
    let said = std::cell::Cell::new(false);
    let window = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::HistoryLoaded {
                direction: Direction::Around,
                history,
                ..
            } => {
                // The window starts at the first message, which Discord
                // tells by sending less than half a page from before it.
                assert_eq!(
                    *history,
                    History::Loaded {
                        start: true,
                        present: false
                    }
                );
                said.set(true);
                None
            }
            Event::Timeline { messages, .. } => {
                assert!(said.get(), "the window comes after it's said");
                Some(messages.clone())
            }
            _ => None,
        },
    )
    .await;
    assert_eq!(window[0].item, format!("d:{welcome}"), "the first message");
    assert!(
        window.len() <= backcord_discord::api::PAGE / 2 + 1,
        "half a page of newer messages, and nothing before the first"
    );
    assert!(channels.open.as_ref().unwrap().detached());
    // Newer pages load as the window scrolls down, until the newest.
    let mut pages = 0;
    let history = loop {
        run(Command::Later(room.clone()), &mut channels);
        let history = until(
            &discord,
            &mut channels,
            &done,
            &mut finished,
            &mut received,
            |event| match event {
                Event::HistoryLoaded {
                    direction: Direction::Later,
                    history,
                    ..
                } => Some(*history),
                _ => None,
            },
        )
        .await;
        pages += 1;
        if history
            != (History::Loaded {
                start: true,
                present: false,
            })
            || pages > 5
        {
            break history;
        }
    };
    assert!(
        matches!(history, History::Loaded { present: true, .. }),
        "{history:?}"
    );
    let open = channels.open.as_ref().unwrap();
    assert!(!open.detached());
    let ids: Vec<u64> = open.shown.messages.keys().copied().collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(ids.len() > window.len(), "the newer pages joined it");
    // Asked again, it says at once that it's at the present.
    run(Command::Later(room.clone()), &mut channels);
    assert!(
        std::iter::from_fn(|| received.try_recv().ok()).any(|event| matches!(
            event,
            Event::HistoryLoaded {
                direction: Direction::Later,
                history: History::Loaded { present: true, .. },
                ..
            }
        ))
    );
}

#[test]
fn spoilers_go_to_discord_named_as_spoilers() {
    assert_eq!(upload_name("cat.png", true), "SPOILER_cat.png");
    assert_eq!(upload_name("SPOILER_cat.png", true), "SPOILER_cat.png");
    assert_eq!(upload_name("cat.png", false), "cat.png");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_file_marked_as_a_spoiler_arrives_as_one() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| matches!(event, Event::Timeline { .. }).then_some(()),
    )
    .await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plot.txt");
    std::fs::write(&path, "the butler did it").unwrap();
    command(
        Command::Send {
            room: room.clone(),
            body: String::new(),
            reply: None,
            options: Default::default(),
            files: vec![OutgoingFile {
                path,
                spoiler: true,
                name: None,
                description: None,
                voice: None,
            }],
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    // Covered while it sends, and once Discord has it.
    let spoiler = |delivery: Delivery| {
        move |event: &Event| match event {
            Event::Timeline { messages, .. } => messages
                .iter()
                .find(|message| {
                    message.delivery == delivery
                        && message
                            .attachments
                            .iter()
                            .any(|file| file.name.ends_with("plot.txt"))
                })
                .map(|message| message.attachments[0].clone()),
            _ => None,
        }
    };
    let sending = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        spoiler(Delivery::Sending),
    )
    .await;
    assert!(sending.spoiler);
    let sent = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        spoiler(Delivery::Sent),
    )
    .await;
    assert!(sent.spoiler && sent.name == "SPOILER_plot.txt");
}

/// Its row shows what it says while it goes, and Discord gets it encrypted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn retry_encrypts_a_message_written_before_its_chats_password() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut live = discord.live();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| matches!(event, Event::Timeline { .. }).then_some(()),
    )
    .await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.txt");
    std::fs::write(&path, "plan").unwrap();
    let open = channels.open.as_mut().unwrap();
    let nonce = open.new_nonce();
    open.pending
        .push(failed_in_the_clear(&nonce, "at nine", path));
    let item = format!("n:{nonce}");
    crate::security::test_encrypted_messages(true);
    crate::security::told_secret_chat(&room, Some("a shared secret".into()), true);
    command(
        Command::Retry {
            room: room.clone(),
            item: item.clone(),
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let shown = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Timeline { messages, .. } => messages
                .iter()
                .find(|message| message.item == item && message.delivery != Delivery::Failed)
                .map(|message| message.body.clone()),
            _ => None,
        },
    )
    .await;
    let sent = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Live::Created(message)) = live.recv().await
                && message.nonce.as_deref() == Some(nonce.as_str())
            {
                return message.content.clone();
            }
        }
    })
    .await;
    crate::security::told_secret_chat(&room, None, false);
    crate::security::test_encrypted_messages(false);
    assert_eq!(shown, "at nine");
    assert!(backcord_discord::secret::is_sealed(
        &sent.expect("Discord has it")
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_sent_picture_has_a_link_and_downloads_to_copy() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| matches!(event, Event::Timeline { .. }).then_some(()),
    )
    .await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("copied.png");
    let picture = b"\x89PNG not really".to_vec();
    std::fs::write(&path, &picture).unwrap();
    command(
        Command::Send {
            room: room.clone(),
            body: String::new(),
            reply: None,
            options: Default::default(),
            files: vec![OutgoingFile {
                path,
                spoiler: false,
                name: None,
                description: None,
                voice: None,
            }],
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let (item, url) = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Timeline { messages, .. } => messages
                .iter()
                .find(|message| {
                    message.delivery == Delivery::Sent
                        && message
                            .attachments
                            .iter()
                            .any(|file| file.name == "copied.png")
                })
                .map(|message| (message.item.clone(), message.attachments[0].url.clone())),
            _ => None,
        },
    )
    .await;
    assert!(url.is_some_and(|url| url.ends_with("copied.png")));
    command(
        Command::CopyAttachment {
            room,
            item,
            index: 0,
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let copied = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Copied(copied) => Some(copied.clone()),
            _ => None,
        },
    )
    .await;
    assert_eq!(copied, Ok(picture));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_sent_text_file_previews_its_start() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| matches!(event, Event::Timeline { .. }).then_some(()),
    )
    .await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("notes.rs");
    let picture = b"fn main() {}\n".to_vec();
    std::fs::write(&path, &picture).unwrap();
    command(
        Command::Send {
            room: room.clone(),
            body: String::new(),
            reply: None,
            options: Default::default(),
            files: vec![OutgoingFile {
                path,
                spoiler: false,
                name: None,
                description: None,
                voice: None,
            }],
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let (item, url) = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::Timeline { messages, .. } => messages
                .iter()
                .find(|message| {
                    message.delivery == Delivery::Sent
                        && message
                            .attachments
                            .iter()
                            .any(|file| file.name == "notes.rs")
                })
                .map(|message| (message.item.clone(), message.attachments[0].url.clone())),
            _ => None,
        },
    )
    .await;
    assert!(url.is_some_and(|url| url.ends_with("notes.rs")));
    command(
        Command::PreviewFile {
            room,
            item,
            index: 0,
        },
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let copied = until(
        &discord,
        &mut channels,
        &done,
        &mut finished,
        &mut received,
        |event| match event {
            Event::FilePreview { text, .. } => Some(text.clone()),
            _ => None,
        },
    )
    .await;
    assert_eq!(copied, Ok(("fn main() {}\n".to_owned(), false)));
}

#[test]
fn changing_the_view_drops_old_previews_and_ignores_late_downloads() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![
            Message {
                attachments: vec![backcord_discord::message::Attachment {
                    name: "a.png".into(),
                    size: None,
                    url: "image".into(),
                    image: true,
                    dimensions: Some((1, 1)),
                    preview_url: Some("preview".into()),
                    view_url: None,
                    still_url: None,
                    placeholder: None,
                    shown_size: None,
                    video_url: None,
                    shown: Shown::Message,
                    link_url: None,
                    animated: false,
                    spoiler: false,
                    description: None,
                    ..Default::default()
                }],
                ..message("1", None)
            },
            message("2", None),
        ]),
    );
    assert!(open.visible(vec!["d:1".into()]));
    assert!(!open.visible(vec!["d:1".into()]));
    open.requested.insert("preview".into());
    let picture = Arc::new(Picture {
        width: 1,
        height: 1,
        rgba: crate::chat::Pixels::new(1, 1, vec![0; 4]),
        ..Default::default()
    });
    let weak = Arc::downgrade(&picture);
    open.picture("preview".into(), Some(picture));
    assert!(open.pictures["preview"].is_some());
    open.rendered.insert(1, Arc::default());
    open.rendered.insert(2, Arc::default());
    assert!(open.visible(vec!["d:2".into()]));
    assert!(open.pictures.is_empty() && open.requested.is_empty());
    assert_eq!(
        open.rendered.keys().collect::<Vec<_>>(),
        [&2],
        "a row without a preview shows the same anywhere"
    );
    open.picture("preview".into(), Some(Arc::new(Picture::default())));
    assert!(
        open.pictures.is_empty(),
        "a late download cannot repopulate old rows"
    );
    let cached = open.previews.lock().unwrap().get("preview").unwrap();
    assert!(Arc::ptr_eq(&cached, &weak.upgrade().unwrap()));
    drop(cached);
    assert_eq!(
        weak.strong_count(),
        1,
        "only the shared cache owns the decoded pixels"
    );
    open.shelve();
    assert_eq!(weak.strong_count(), 1);
}

/// A channel whose one message has a picture and a GIF, on screen.
fn with_previews_on_screen(room: &str) -> OpenChannel {
    let attachment = |preview: &str, still: Option<&str>| backcord_discord::message::Attachment {
        image: true,
        preview_url: Some(preview.into()),
        still_url: still.map(Into::into),
        shown: Shown::Message,
        ..Default::default()
    };
    let mut open = OpenChannel::new(room).unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![Message {
            attachments: vec![
                attachment("photo", None),
                attachment("video", Some("still")),
            ],
            ..message("1", None)
        }]),
    );
    open.visible(vec!["d:1".into()]);
    open
}

/// Data Saver's lighter copy still on its way as it goes off shows until the
/// whole comes, and never takes its place.
#[test]
fn a_lighter_preview_that_comes_after_data_saver_is_asked_for_whole() {
    let kept = |open: &OpenChannel, url: &str| open.previews.lock().unwrap().get(url);
    let light = || Some(Arc::new(Picture::default()));
    crate::data_saver::set(true);
    let mut open = with_previews_on_screen("discord:10:11");
    assert!(open.saver_went_off().is_empty() && open.saving);
    for url in ["photo", "video", "still"] {
        open.requested.insert(url.into());
    }
    open.light_picture("still".into(), light());
    assert!(kept(&open, "still").is_some(), "kept while it's on");
    crate::data_saver::set(false);
    open.light_picture("photo".into(), light());
    open.light_picture("video".into(), None);
    assert!(open.pictures["photo"].is_some(), "it shows meanwhile");
    assert!(kept(&open, "photo").is_none() && kept(&open, "still").is_none());
    assert!(
        !open.pictures.contains_key("video") && !open.requested.contains("video"),
        "held back, not failed: publishing asks for it"
    );
    let again = open.saver_went_off();
    assert_eq!(again, HashSet::from(["photo".into(), "still".into()]));
    assert!(open.requested.is_empty() && open.pictures["photo"].is_some());
    assert!(open.saver_went_off().is_empty(), "asked for once");
    // One told of only after the whole was asked for.
    open.requested.insert("photo".into());
    let shows = open.pictures["photo"].clone().unwrap();
    open.light_picture("photo".into(), light());
    assert!(Arc::ptr_eq(
        open.pictures["photo"].as_ref().unwrap(),
        &shows
    ));
    assert!(kept(&open, "photo").is_none() && open.requested.contains("photo"));
    let whole = Arc::new(Picture::default());
    open.picture("photo".into(), Some(whole.clone()));
    assert!(Arc::ptr_eq(
        open.pictures["photo"].as_ref().unwrap(),
        &whole
    ));
    assert!(Arc::ptr_eq(&kept(&open, "photo").unwrap(), &whole));
}

/// Lighter copies a row took from the previews the channels share, as one
/// scrolled back to or opened again does, are asked for whole too, and show
/// until those come.
#[test]
fn lighter_previews_from_the_shared_cache_are_asked_for_whole() {
    crate::data_saver::set(true);
    let mut open = with_previews_on_screen("discord:10:11");
    assert!(open.saver_went_off().is_empty());
    let picture = || Arc::new(Picture::default());
    let (photo, still) = (picture(), picture());
    let row = |previews: [&Arc<Picture>; 2]| ChatMessage {
        attachments: previews
            .map(|preview| crate::chat::Attachment {
                preview: Some(preview.clone()),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    {
        let mut previews = open.previews.lock().unwrap();
        previews.insert_light("photo".into(), photo.clone());
        previews.insert_light("still".into(), still.clone());
    }
    open.rendered.insert(1, Arc::new(row([&photo, &still])));
    assert!(open.pictures.is_empty(), "the row alone has them");
    crate::data_saver::set(false);
    let again = open.saver_went_off();
    assert_eq!(again, HashSet::from(["photo".into(), "still".into()]));
    assert!(open.rendered.is_empty(), "made anew, it asks for the video");
    for (url, shows) in [("photo", &photo), ("still", &still)] {
        assert!(Arc::ptr_eq(open.pictures[url].as_ref().unwrap(), shows));
        assert!(open.previews.lock().unwrap().get(url).is_none());
    }
    assert!(!open.pictures.contains_key("video"), "not marked as failed");
    let whole = picture();
    open.requested.insert("photo".into());
    open.picture("photo".into(), Some(whole.clone()));
    assert!(Arc::ptr_eq(
        open.pictures["photo"].as_ref().unwrap(),
        &whole
    ));
}

/// Data Saver going off has the open channel and the thread beside it ask
/// for whole previews at once, with nothing new in either.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn data_saver_going_off_publishes_the_open_channels() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut told) = tokio::sync::mpsc::unbounded_channel();
    crate::data_saver::set(true);
    let mut channels = Channels {
        open: Some(with_previews_on_screen("discord:10:11")),
        aside: Some(with_previews_on_screen("discord:10:12")),
        ..Channels::default()
    };
    follow_saver(&mut channels, &discord, &done, &events);
    for channel in channels.open.iter_mut().chain(&mut channels.aside) {
        channel.light_picture("photo".into(), Some(Arc::default()));
        assert!(!channel.fetching.contains_key("photo"));
    }
    while told.try_recv().is_ok() {}
    crate::data_saver::set(false);
    follow_saver(&mut channels, &discord, &done, &events);
    let mut rooms = Vec::new();
    while let Ok(event) = told.try_recv() {
        if let Event::Timeline { room, .. } = event {
            rooms.push(room);
        }
    }
    assert_eq!(rooms, ["discord:10:11", "discord:10:12"]);
    for channel in channels.open.iter().chain(&channels.aside) {
        assert!(!channel.saving && channel.fetching.contains_key("photo"));
        assert!(channel.pictures["photo"].is_some(), "it shows meanwhile");
    }
}

/// A preview an outage failed is asked for again once the connection is
/// back; those that came stay.
#[test]
fn failed_previews_are_asked_for_again() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    for (url, picture) in [("failed", None), ("came", Some(Arc::default()))] {
        open.requested.insert(url.into());
        open.picture(url.into(), picture);
    }
    assert!(open.retry_failed());
    assert!(!open.pictures.contains_key("failed") && !open.requested.contains("failed"));
    assert!(open.pictures["came"].is_some() && open.requested.contains("came"));
    assert!(!open.retry_failed(), "nothing failed since");
}

/// A reply's or forward's original an outage failed stayed unknown until the
/// channel was opened again, and a forward's for as long as BACKCORD ran.
#[test]
fn failed_originals_are_asked_for_again() {
    use backcord_discord::message::Reply;
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let reply = Message {
        reply: Some(Reply::Unknown { id: "1".into() }),
        ..message("5", None)
    };
    open.loaded(Load::Latest, shown(vec![reply]));
    open.visible(vec!["d:5".into()]);
    assert_eq!(open.originals_wanted(), ["1"]);
    open.original("1", Err("the connection broke".into()));
    open.source("2", ForwardAuthor::Failed);
    open.source("3", ForwardAuthor::Unsaid);
    open.source("4", ForwardAuthor::By("ann".into()));
    open.rendered.insert(5, Arc::default());
    assert!(open.retry_failed());
    assert!(open.rendered.is_empty(), "it no longer says it couldn't");
    assert_eq!(open.originals_wanted(), ["1"]);
    assert!(!open.sources.contains_key("2"), "asked again");
    assert_eq!(open.sources["3"], ForwardAuthor::Unsaid, "a refusal lasts");
    assert_eq!(open.sources["4"], ForwardAuthor::By("ann".into()));

    // One that fails once the channel closed is asked for as it opens.
    open.sources.insert("6".into(), ForwardAuthor::Asked);
    open.shelve();
    open.source("6", ForwardAuthor::Failed);
    assert!(!open.sources.contains_key("6"));
}

/// A preview scrolled past, or of a channel closed, stops downloading, so it
/// holds no turn those on screen wait for.
#[tokio::test]
async fn previews_out_of_view_are_called_off() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..3)));
    let ways: [fn(&mut OpenChannel); 2] = [OpenChannel::shelve, |open| {
        open.visible(vec!["d:2".into()]);
    }];
    for gone in ways {
        let task = open.tasks.spawn(std::future::pending());
        open.requested.insert("preview".into());
        let fetch = super::open_channel::Fetch {
            task,
            most_in: Arc::default(),
            frame: None,
        };
        open.fetching.insert("preview".into(), fetch);
        gone(&mut open);
        assert!(open.fetching.is_empty() && open.requested.is_empty());
        let ended = open.tasks.join_next().await.unwrap();
        assert!(ended.unwrap_err().is_cancelled());
    }
}

/// Large previews nearly in go on downloading out of view, two at most, and
/// stop with the channel.
#[tokio::test]
async fn a_few_large_previews_nearly_in_finish_out_of_view() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..3)));
    for url in ["a", "b", "c"] {
        let task = open.tasks.spawn(std::future::pending());
        let fetch = super::open_channel::Fetch {
            task,
            most_in: Arc::new(true.into()),
            frame: None,
        };
        open.requested.insert(url.into());
        open.fetching.insert(url.into(), fetch);
    }
    open.visible(vec!["d:2".into()]);
    assert_eq!(open.fetching.len(), 2);
    assert!(open.requested.is_empty());
    open.shelve();
    assert!(open.fetching.is_empty());
    while let Some(ended) = open.tasks.join_next().await {
        assert!(ended.unwrap_err().is_cancelled());
    }
}

/// A GIF that plays from a video shows its still while the video comes, as
/// Discord's poster does, then the video.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_gifs_still_shows_while_its_video_comes() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![Message {
            attachments: vec![backcord_discord::message::Attachment {
                name: "cat.mp4".into(),
                size: None,
                url: "video".into(),
                image: true,
                dimensions: Some((498, 280)),
                preview_url: Some("video".into()),
                view_url: Some("video".into()),
                still_url: Some("still".into()),
                placeholder: None,
                shown_size: None,
                video_url: None,
                shown: Shown::Message,
                link_url: Some("https://tenor.com/view/cat".into()),
                animated: true,
                spoiler: false,
                description: None,
                ..Default::default()
            }],
            ..message("1", None)
        }]),
    );
    open.visible(vec!["d:1".into()]);
    let row = &open.publish(&discord, &done)[0].attachments[0];
    assert!(row.preview.is_none() && !row.preview_failed);
    assert!(open.requested.contains("video") && open.requested.contains("still"));
    let picture = |width| {
        Arc::new(Picture {
            width,
            height: 1,
            rgba: crate::chat::Pixels::new(width, 1, vec![0; width as usize * 4]),
            ..Default::default()
        })
    };
    open.picture("still".into(), Some(picture(2)));
    let row = &open.publish(&discord, &done)[0].attachments[0];
    assert_eq!(row.preview.as_ref().map(|still| still.width), Some(2));
    assert!(!row.preview_failed);
    open.picture("video".into(), Some(picture(3)));
    let row = &open.publish(&discord, &done)[0].attachments[0];
    assert_eq!(row.preview.as_ref().map(|video| video.width), Some(3));
}

/// A moving preview's first frame shows while the rest of its file comes,
/// then gives way to the whole; one that comes late, or whose row left the
/// view, changes nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_previews_first_frame_shows_until_the_whole_comes() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let mut with_gif = message("1", None);
    with_gif
        .attachments
        .push(backcord_discord::message::Attachment {
            name: "cat.gif".into(),
            size: None,
            url: "gif".into(),
            image: true,
            dimensions: Some((498, 280)),
            preview_url: Some("gif".into()),
            view_url: None,
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: None,
            shown: Shown::Message,
            link_url: None,
            animated: true,
            spoiler: false,
            description: None,
            ..Default::default()
        });
    open.loaded(Load::Latest, shown(vec![with_gif]));
    open.visible(vec!["d:1".into()]);
    assert!(
        open.publish(&discord, &done)[0].attachments[0]
            .preview
            .is_none()
    );
    let picture = |width| {
        Arc::new(Picture {
            width,
            height: 1,
            rgba: crate::chat::Pixels::new(width, 1, vec![0; width as usize * 4]),
            ..Default::default()
        })
    };
    let width = |open: &mut OpenChannel| {
        let row = &open.publish(&discord, &done)[0].attachments[0];
        row.preview.as_ref().map(|preview| preview.width)
    };
    assert!(open.first_frame("gif".into(), picture(2)));
    assert_eq!(width(&mut open), Some(2), "its first frame");
    assert!(open.requested.contains("gif"), "the rest is still coming");
    open.picture("gif".into(), Some(picture(3)));
    assert_eq!(width(&mut open), Some(3), "the whole");
    assert!(!open.first_frame("gif".into(), picture(2)), "too late");
    open.visible(vec![]);
    assert!(!open.first_frame("gif".into(), picture(2)), "out of view");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn previews_follow_the_view_and_share_cache_across_channels() {
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let previews = channels::SharedPreviews::default();
    let with_image = |id: &str| Message {
        attachments: vec![backcord_discord::message::Attachment {
            name: "a.png".into(),
            size: None,
            url: "".into(),
            image: true,
            dimensions: Some((720, 540)),
            preview_url: Some(format!(
                "{}/external/viewport-{id}/720x540.png",
                backcord_discord::client::test_server().unwrap()
            )),
            view_url: None,
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: None,
            shown: Shown::Message,
            link_url: None,
            animated: false,
            spoiler: false,
            description: None,
            ..Default::default()
        }],
        ..message(id, None)
    };
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.previews = previews.clone();
    open.loaded(Load::Latest, shown(vec![with_image("1"), with_image("2")]));
    assert!(
        open.publish(&discord, &done)
            .iter()
            .all(|row| row.attachments[0].preview.is_none())
    );
    assert!(
        open.requested.is_empty(),
        "loading history alone does not download images"
    );
    open.visible(vec!["d:1".into()]);
    open.publish(&discord, &done);
    assert_eq!(open.requested.len(), 1);
    let work = tokio::time::timeout(Duration::from_secs(10), finished.recv())
        .await
        .unwrap()
        .unwrap();
    let Done::Picture { url, picture, .. } = work else {
        panic!("expected the visible preview")
    };
    let source = picture.as_ref().unwrap().clone();
    open.picture(url, picture);
    let rows = open.publish(&discord, &done);
    assert!(Arc::ptr_eq(
        rows[0].attachments[0].preview.as_ref().unwrap(),
        &source
    ));
    assert!(rows[1].attachments[0].preview.is_none());
    drop(rows);
    open.shelve();
    assert!(open.pictures.is_empty() && open.rendered.is_empty());
    // A different chat using the same URL also reuses the cached allocation.
    let mut other = OpenChannel::new("discord:10:12").unwrap();
    other.previews = previews;
    other.loaded(Load::Latest, shown(vec![with_image("1")]));
    other.visible(vec!["d:1".into()]);
    let rows = other.publish(&discord, &done);
    assert!(Arc::ptr_eq(
        rows[0].attachments[0].preview.as_ref().unwrap(),
        &source
    ));
    assert!(
        other.requested.is_empty(),
        "cache hits do not start another download"
    );
    other.visible(vec![]);
    assert!(
        other.publish(&discord, &done)[0].attachments[0]
            .preview
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_members_mention_has_no_colour_of_its_own_but_a_roles_has() {
    let _bob_a_mod = BOB_A_MOD.read().await;
    let discord = fake_discord().await;
    // The channel's history tells whose roles Bob's are.
    discord
        .history(
            FAKE_GUILD,
            FAKE_GENERAL,
            backcord_discord::api::Span::Latest,
        )
        .await
        .unwrap();
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == FAKE_GUILD)
        .expect("the fake's server");
    let bob = "1400000000000000002";
    let mods = "1400000000000000110";
    // Bob's name is in the Mods colour, which his mention doesn't take.
    assert_eq!(discord.color(server, bob), Some(0x3498db), "Bob is a Mod");
    let (_, mentions) = rendered(&discord, Some(server), &format!("<@{bob}> and <@&{mods}>"));
    let colour = |target: &Target| {
        mentions
            .iter()
            .find(|mention| &mention.target == target)
            .map(|mention| mention.color)
    };
    assert_eq!(colour(&Target::User(bob.into())), Some(None));
    assert_eq!(colour(&Target::Role(mods.into())), Some(Some(0x3498db)));
}

/// A role taken or given shows at once in the open channel: GUILD_MEMBER_UPDATE
/// comes as Live::Names, and Bob's messages lose the Mods colour, then take
/// it again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn an_authors_colour_follows_a_role_taken_and_given_back() {
    const MODS_COLOUR: u32 = 0x3498db;
    // Bob is no Mod for a while: the tests that count on it wait.
    let _bob_a_mod = BOB_A_MOD.write().await;
    let discord = fake_discord().await;
    let (done, mut finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut live = discord.live();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let (bob, mods) = ("1400000000000000002", "1400000000000000110");
    let sender = discord::sender_id(bob);
    command(
        Command::Open(room.clone()),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    // Bob's newest message in a timeline published, once its colour is as
    // wanted; the live events and the background work go on meanwhile.
    let mut bobs_colour = async |wanted: Option<u32>| {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                while let Ok(event) = received.try_recv() {
                    if let Event::Timeline {
                        room: shown,
                        messages,
                    } = &event
                        && *shown == room
                        && let Some(message) =
                            messages.iter().rfind(|message| message.sender == sender)
                        && message.color == wanted
                    {
                        return;
                    }
                }
                tokio::select! {
                    event = live.recv() => {
                        super::commands::live(event, &discord, &mut channels, &done, &events);
                    }
                    Some(work) = finished.recv() => {
                        super::finished(work, Some(&discord), &mut channels, &done, &events);
                    }
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("Bob's messages never showed {wanted:?}"));
    };
    bobs_colour(Some(MODS_COLOUR)).await;
    discord
        .member_role(FAKE_GUILD, bob, mods, false)
        .await
        .unwrap();
    bobs_colour(None).await;
    discord
        .member_role(FAKE_GUILD, bob, mods, true)
        .await
        .unwrap();
    bobs_colour(Some(MODS_COLOUR)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_message_link_brings_the_message_it_links_to() {
    let _bob_a_mod = BOB_A_MOD.read().await;
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    // The pins come twice, the second time with their pictures: an answer
    // is the next of the kind asked for.
    let mut run = async |command: Command| {
        let pins = matches!(command, Command::Discord(DiscordCommand::Pins { .. }));
        self::command(command, Ok(&discord), &mut channels, &done, &events);
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let event = received.recv().await.expect("events go on");
                match event {
                    Event::Pins { .. } if pins => return event,
                    Event::LinkedMessage { .. } if !pins => return event,
                    _ => {}
                }
            }
        })
        .await
        .expect("timed out waiting for Discord")
    };
    // The welcome, pinned, is linked to.
    let Event::Pins {
        result: Ok(pins), ..
    } = run(Command::Discord(DiscordCommand::Pins {
        room: room.clone(),
    }))
    .await
    else {
        panic!("the pins came")
    };
    let id = pins[0].item.trim_start_matches("d:").to_owned();
    let Event::LinkedMessage {
        id: came,
        result: Ok(Some(linked)),
    } = run(Command::Discord(DiscordCommand::LinkedMessage {
        room: room.clone(),
        id: id.clone(),
    }))
    .await
    else {
        panic!("the linked message came")
    };
    assert_eq!(came, id);
    assert_eq!(linked.author, "Bob");
    assert_eq!(linked.color, Some(0x3498db), "Bob is a Mod");
    assert_eq!(linked.body, pins[0].body);
    // One gone is none; one in a channel it can't see, refused.
    let gone = (id.parse::<u64>().unwrap() - 1).to_string();
    assert!(matches!(
        run(Command::Discord(DiscordCommand::LinkedMessage {
            room: room.clone(),
            id: gone,
        }))
        .await,
        Event::LinkedMessage {
            result: Ok(None),
            ..
        }
    ));
    assert!(matches!(
        run(Command::Discord(DiscordCommand::LinkedMessage {
            room: discord::room_id(FAKE_GUILD, "1"),
            id,
        }))
        .await,
        Event::LinkedMessage { result: Err(_), .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_server_channels_pins_and_search_show_its_members() {
    let _bob_a_mod = BOB_A_MOD.read().await;
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    // These answer straight from the account, with no channel work; with
    // no command, the next answer comes.
    let mut run = async |command: Option<Command>| {
        let searched = match &command {
            Some(Command::Discord(DiscordCommand::Search { query, .. })) => Some(query.clone()),
            _ => None,
        };
        if let Some(command) = command {
            self::command(command, Ok(&discord), &mut channels, &done, &events);
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let event = received.recv().await.expect("events go on");
                // Discord indexing the server first goes by.
                if matches!(
                    event,
                    Event::Found {
                        result: Ok(chat::Searched::Indexing { again: true }),
                        ..
                    }
                ) {
                    continue;
                }
                // The last search's results again, with their pictures.
                if matches!(&event, Event::Found { query, .. } if searched.as_ref() != Some(query))
                {
                    continue;
                }
                if matches!(event, Event::Pins { .. } | Event::Found { .. }) {
                    return event;
                }
            }
        })
        .await
        .expect("timed out waiting for Discord")
    };
    let Event::Pins {
        result: Ok(pins), ..
    } = run(Some(Command::Discord(DiscordCommand::Pins {
        room: room.clone(),
    })))
    .await
    else {
        panic!("the pins came")
    };
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].author, "Bob");
    assert_eq!(pins[0].color, Some(0x3498db), "Bob is a Mod");
    // Then again with their pictures, of which the welcome has none.
    let Event::Pins {
        result: Ok(again), ..
    } = run(None).await
    else {
        panic!("the pins came again")
    };
    assert_eq!(again, pins);

    // A search of the whole server, each result with its channel.
    let search = |query: &str| {
        Command::Discord(DiscordCommand::Search {
            place: discord::server_id(FAKE_GUILD),
            query: query.into(),
            sort: chat::SearchSort::Newest,
            offset: 0,
        })
    };
    let found = |event| match event {
        Event::Found {
            result: Ok(chat::Searched::Page { total, hits, .. }),
            ..
        } => Ok((total, hits)),
        Event::Found { result, .. } => Err(format!("{result:?}")),
        _ => panic!("expected search results"),
    };
    let (total, hits) = found(run(Some(search("welcome"))).await).unwrap();
    assert_eq!(total, 2);
    assert_eq!(hits[0].room, room);
    let first = &hits[0].message;
    assert_eq!(first.body, "The welcome has the plan");
    assert_eq!(first.author, "Bob");
    assert_eq!(first.color, Some(0x3498db));
    assert!(
        first
            .avatar
            .as_deref()
            .is_some_and(|avatar| avatar.contains("/avatars/1400000000000000002/"))
    );

    // Filters name people and channels, which BACKCORD finds by id.
    let (total, hits) =
        found(run(Some(search("welcome from:bob in:#general has:link"))).await).unwrap();
    assert_eq!(total, 1, "Bob's welcome carries a link");
    assert!(hits[0].message.body.starts_with("Welcome to **BACKCORD**"));
    // Someone or somewhere unknown is words, as in Discord's box.
    let (total, _) = found(run(Some(search("from:nobody"))).await).unwrap();
    assert_eq!(total, 0);
    let (total, _) = found(run(Some(search("welcome in:nowhere"))).await).unwrap();
    assert_eq!(total, 0, "no welcome says nowhere");
}

/// A message for a channel not on screen, as a reply from a notification
/// sends, goes straight to Discord without opening it: the answer comes at
/// once and Discord's MESSAGE_CREATE carries it. One Discord refuses comes
/// back as a message that failed to send, then why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_message_to_a_channel_not_open_goes_straight_to_discord() {
    let discord = fake_discord().await;
    let (done, mut finished_work) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut live = discord.live();
    let send = |room: &str, body: &str| Command::Send {
        room: room.into(),
        body: body.into(),
        reply: None,
        options: Default::default(),
        files: Vec::new(),
    };
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let text = format!("from a notification {}", backcord_discord::message::nonce());
    command(
        send(&room, &text),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    assert!(matches!(
        received.try_recv(),
        Ok(Event::SendResult { result: Ok(()), .. })
    ));
    assert!(channels.open.is_none(), "it opened nothing");
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Live::Created(message)) = live.recv().await
                && message.content == text
            {
                return;
            }
        }
    })
    .await
    .expect("Discord has it");
    // A channel Discord doesn't know refuses it.
    let nowhere = discord::room_id(FAKE_GUILD, "1400000000000009999");
    let mut lost = send(&nowhere, "lost");
    if let Command::Send { options, .. } = &mut lost {
        options.report = Some(5);
    }
    command(lost, Ok(&discord), &mut channels, &done, &events);
    let mut answers = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while answers.len() < 4 {
            tokio::select! {
                answer = received.recv() => answers.push(answer.expect("events go on")),
                Some(work) = finished_work.recv() => {
                    finished(work, Some(&discord), &mut channels, &done, &events);
                }
            }
        }
    })
    .await
    .expect("Discord answers");
    // It stays there, to be sent again or not.
    assert_eq!(channels.unsent(&discord).len(), 1);
    assert!(matches!(
        &answers[0],
        Event::SendResult { result: Ok(()), .. }
    ));
    assert!(matches!(
        &answers[1],
        Event::SendEnded {
            report: 5,
            sent: false,
            unsure: false
        }
    ));
    assert!(
        matches!(&answers[2], Event::SendFailed { room, body } if *room == nowhere && body == "lost")
    );
    assert!(matches!(&answers[3], Event::RoomError { room, .. } if *room == nowhere));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn forwards_with_the_message_added_and_refuses_what_cant_go() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut live = discord.live();
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    let latest = discord
        .history(
            FAKE_GUILD,
            FAKE_GENERAL,
            backcord_discord::api::Span::Latest,
        )
        .await
        .unwrap();
    let original = latest
        .messages
        .iter()
        .rfind(|message| message.forwardable && !message.content.is_empty())
        .unwrap();
    let mut forward = |item: String, target: &str, note: Option<String>| {
        let command = Command::Forward {
            room: room.clone(),
            items: vec![item],
            target: target.into(),
            note,
            silent: false,
        };
        self::command(command, Ok(&discord), &mut channels, &done, &events);
    };
    let mut answer = async || {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Event::Forwarded { result, .. } = received.recv().await.unwrap() {
                    return result;
                }
            }
        })
        .await
        .expect("timed out waiting for Discord")
    };
    forward(
        format!("d:{}", original.id),
        &room,
        Some("look at this".into()),
    );
    assert_eq!(answer().await, Ok(()));
    // The forward first, then the message added; other tests post too.
    let mut shown = vec![];
    while shown.len() < 2 {
        match live.recv().await {
            Ok(Live::Created(message))
                if message.forwarded && message.content == original.content =>
            {
                shown.push(message);
            }
            Ok(Live::Created(message)) if message.content == "look at this" => shown.push(message),
            _ => {}
        }
    }
    assert!(shown[0].forwarded && shown[0].content == original.content);
    assert_eq!(shown[1].content, "look at this");
    // Nothing goes with a message added too long, nor into Matrix.
    forward(
        format!("d:{}", original.id),
        &room,
        Some("a".repeat(MAX_CHARS_NITRO + 1)),
    );
    assert!(matches!(answer().await, Err(ForwardFailure::Forward(_))));
    forward(format!("d:{}", original.id), "!room:example.org", None);
    assert!(matches!(answer().await, Err(ForwardFailure::Forward(_))));
    // Nor a message Discord doesn't have.
    forward("d:1".into(), &room, None);
    assert!(matches!(answer().await, Err(ForwardFailure::Forward(_))));
    // A friend with no DM yet: the DM opens, then takes the forward.
    const CAROL: &str = "1400000000000000003";
    forward(
        format!("d:{}", original.id),
        &discord::person_target(CAROL),
        None,
    );
    assert_eq!(answer().await, Ok(()));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_servers_card_shows_how_many_of_its_members_are_online() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let server = discord::server_id(FAKE_GUILD);
    command(
        Command::Discord(DiscordCommand::ServerPreview {
            server: server.clone(),
        }),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let answer = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Event::ServerPreview {
                server: asked,
                result,
            } = received.recv().await.unwrap()
                && asked == server
            {
                return result;
            }
        }
    })
    .await
    .expect("timed out waiting for Discord");
    let preview = answer.expect("what the server's card shows");
    assert_eq!(preview.online, Some(3), "Dave is offline");
    assert!(!preview.discoverable, "the fake lists no DISCOVERABLE");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_server_tags_card_shows_its_servers_profile() {
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let server = discord::server_id(FAKE_GUILD);
    command(
        Command::Discord(DiscordCommand::TagServer {
            server: server.clone(),
        }),
        Ok(&discord),
        &mut channels,
        &done,
        &events,
    );
    let answer = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Event::TagServer {
                server: asked,
                result,
            } = received.recv().await.unwrap()
                && asked == server
            {
                return result;
            }
        }
    })
    .await
    .expect("timed out waiting for Discord");
    let shown = answer
        .expect("what the tag's card shows")
        .expect("its profile");
    assert_eq!(shown.name, "Server");
    assert!(shown.icon.is_some());
    assert_eq!(shown.online, Some(3), "Dave is offline");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn an_apps_answer_says_who_used_which_command() {
    use backcord_discord::message::{CHAT_INPUT, Interaction, USER_COMMAND};
    let discord = fake_discord().await;
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == FAKE_GUILD)
        .map(|server| &*server.server);
    let answer = |interaction: Interaction| Message {
        interaction: Some(Box::new(interaction)),
        ..message("9", None)
    };
    // Names come from the server, not the interaction's own copy.
    let used = |interaction| {
        found(&discord, server, &answer(interaction))
            .used
            .expect("a line above it")
    };
    let slash = used(Interaction {
        id: "8".into(),
        user_id: "1400000000000000001".into(),
        user: "alice".into(),
        name: Some("config set".into()),
        command_type: Some(CHAT_INPUT),
        ..Default::default()
    });
    assert_eq!(
        (
            slash.user.as_str(),
            slash.name.as_str(),
            slash.slash.as_deref()
        ),
        ("Alice", "/config set", Some("config"))
    );
    assert_eq!(slash.sender, discord::sender_id("1400000000000000001"));
    let user = used(Interaction {
        id: "8".into(),
        user_id: "1400000000000000001".into(),
        user: "alice".into(),
        name: Some("High five".into()),
        command_type: Some(USER_COMMAND),
        target_user: Some(("1400000000000000002".into(), "bob".into())),
        ..Default::default()
    });
    assert_eq!(
        (user.name.as_str(), user.slash, user.target.as_deref()),
        ("High five", None, Some("Bob"))
    );
    // A button's answer, or one that quotes a message, has none.
    let button = answer(Interaction {
        id: "8".into(),
        ..Default::default()
    });
    assert!(found(&discord, server, &button).used.is_none());
    let quoting = Message {
        reply: Some(backcord_discord::message::Reply::Deleted),
        ..answer(Interaction {
            name: Some("Quote".into()),
            ..Default::default()
        })
    };
    assert!(found(&discord, server, &quoting).used.is_none());
}

#[test]
fn message_logger_keeps_deleted_messages_and_what_edited_ones_said() {
    crate::extras::test_message_logger(true);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![message("3", None), message("5", None)]),
    );
    // Deleted, it stays, marked, with nothing left to do on it.
    assert!(open.live(&Live::Deleted {
        channel: "11".into(),
        id: "3".into()
    }));
    let three = &open.shown.messages[&3];
    assert!(three.deleted && !three.editable && three.undeletable);
    // Edited twice, it keeps both earlier versions, oldest first.
    for content in ["first edit", "second edit"] {
        assert!(open.live(&Live::Updated(Arc::new(Message {
            content: content.into(),
            ..message("5", None)
        }))));
    }
    let five = &open.shown.messages[&5];
    assert_eq!(five.content, "second edit");
    assert_eq!(five.history, ["5", "first edit"]);
    // An update that leaves the words alone, as an embed's, adds none.
    assert!(open.live(&Live::Updated(Arc::new(Message {
        content: "second edit".into(),
        ..message("5", None)
    }))));
    assert_eq!(open.shown.messages[&5].history.len(), 2);

    // Off, a deleted message goes, as in Discord.
    crate::extras::test_message_logger(false);
    assert!(open.live(&Live::Deleted {
        channel: "11".into(),
        id: "5".into()
    }));
    assert!(!open.shown.messages.contains_key(&5));
}

#[test]
fn message_logger_keeps_what_it_marked_through_the_latest_page() {
    crate::extras::test_message_logger(true);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=4)));
    open.live(&Live::Deleted {
        channel: "11".into(),
        id: "2".into(),
    });
    open.live(&Live::Updated(Arc::new(Message {
        content: "edited".into(),
        ..message("3", None)
    })));
    // Reconnected: Discord's latest page lacks the deleted one and the
    // edited one's earlier words.
    open.loaded(
        Load::Latest,
        shown(vec![
            message("1", None),
            Message {
                content: "edited".into(),
                ..message("3", None)
            },
            message("4", None),
        ]),
    );
    assert!(open.shown.messages[&2].deleted);
    assert_eq!(open.shown.messages[&3].history, ["3"]);
    crate::extras::test_message_logger(false);
}

#[test]
fn every_deleted_message_message_logger_kept_goes_from_the_chat_at_once() {
    crate::extras::test_message_logger(true);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(Load::Latest, shown(page(1..=4)));
    assert!(!open.dismiss_deleted(), "nothing deleted, nothing goes");
    for id in ["2", "4"] {
        open.live(&Live::Deleted {
            channel: "11".into(),
            id: id.into(),
        });
    }
    assert!(open.dismiss_deleted());
    assert!(open.shown.messages.keys().eq(&[1, 3]));
    // A page asked for before doesn't bring them back.
    open.loaded(Load::Latest, shown(page(1..=4)));
    assert!(open.shown.messages.keys().eq(&[1, 3]));
    crate::extras::test_message_logger(false);
}

#[test]
fn message_logger_leaves_out_the_bots_people_and_places_settings_name() {
    use crate::message_log::{Settings, test_settings};
    crate::extras::test_message_logger(true);
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    let bot = Message {
        bot: true,
        ..message("7", None)
    };
    open.loaded(
        Load::Latest,
        shown(vec![message("3", None), message("5", None), bot]),
    );
    let deleted = |open: &mut OpenChannel, id: &str| {
        open.live(&Live::Deleted {
            channel: "11".into(),
            id: id.into(),
        });
        open.shown
            .messages
            .get(&id.parse().unwrap())
            .map(|kept| kept.deleted)
    };
    // Bots ignored, a bot's deleted message goes as in Discord.
    test_settings(Settings {
        ignore_bots: true,
        ..Settings::START
    });
    assert_eq!(deleted(&mut open, "7"), None);
    // So does one in a server left out, and its edits keep no history.
    test_settings(Settings {
        servers: vec!["10".into()],
        ..Settings::START
    });
    open.live(&Live::Updated(Arc::new(Message {
        content: "edited".into(),
        ..message("5", None)
    })));
    assert!(open.shown.messages[&5].history.is_empty());
    assert_eq!(deleted(&mut open, "5"), None);
    // Someone else left out leaves this author's kept.
    test_settings(Settings {
        users: vec!["2".into()],
        ..Settings::START
    });
    assert_eq!(deleted(&mut open, "3"), Some(true));
    test_settings(Settings::START);
    crate::extras::test_message_logger(false);
}

/// Bob mentions Alice with a picture and deletes it at once: Message
/// Logger logs it as a ghost ping, with its picture's file, which Discord's
/// CDN still serves, and Alice is told.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn message_logger_logs_a_ghost_ping_and_tells_of_it() {
    crate::extras::test_message_logger(true);
    let discord = fake_discord().await;
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut live = discord.live();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let server = backcord_discord::client::test_server().unwrap();
    let address = server.trim_start_matches("http://").trim_end_matches('/');
    let mut control = tokio::net::TcpStream::connect(address).await.unwrap();
    control
        .write_all(
            format!(
                "POST /_control/ghost-ping HTTP/1.1\r\nHost: {address}\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut answer = String::new();
    control.read_to_string(&mut answer).await.unwrap();
    assert!(answer.contains("ghost pinged"), "{answer}");
    let deleted = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = live.recv().await;
            let gone = match &event {
                Ok(Live::Deleted { id, .. }) => Some(id.clone()),
                _ => None,
            };
            super::commands::live(event, &discord, &mut channels, &done, &events);
            if let Some(gone) = gone {
                return gone;
            }
        }
    })
    .await
    .expect("Bob's message is deleted");
    // After the mention's own notification.
    let told = std::iter::from_fn(|| received.try_recv().ok())
        .find_map(|event| match event {
            Event::Notify(told) if told.english_body => Some(told),
            _ => None,
        })
        .expect("the ghost ping is told of");
    assert_eq!(told.room, discord::room_id(FAKE_GUILD, FAKE_GENERAL));
    assert!(told.mention && told.english_body);
    assert!(told.body.starts_with("Ghost ping: "), "{}", told.body);
    assert!(told.body.ends_with("look at this"), "{}", told.body);
    let entry = crate::message_log::entries()
        .into_iter()
        .rfind(|entry| entry.id == deleted)
        .expect("logged");
    assert_eq!(entry.kind, crate::message_log::Kind::Deleted);
    assert!(entry.ghost_ping);
    assert_eq!(entry.place, "#general");
    assert_eq!(entry.guild.as_deref(), Some(FAKE_GUILD));
    assert_eq!(entry.files.len(), 1);
    assert_eq!(entry.files[0].name, "proof.png");
    // The file the log downloads to keep is still there to download.
    let picture = discord
        .download_now(&entry.files[0].url, 1 << 20)
        .await
        .unwrap();
    assert!(picture.starts_with(b"\x89PNG"));
    crate::extras::test_message_logger(false);
}

/// Mod View on Carol and Bob: the member search for each id says how
/// they joined, and the server's search finds what each wrote there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn mod_view_finds_how_a_member_joined_and_what_they_wrote() {
    use crate::chat::{JoinMethod, ListedMember, ModViewMessages};
    const BOB: &str = "1400000000000000002";
    const CAROL: &str = "1400000000000000003";
    let discord = fake_discord().await;
    let (done, _finished) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let mut mod_view = async |who: &str| -> (ListedMember, ModViewMessages) {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        command(
            Command::Discord(DiscordCommand::ModView {
                server: discord::server_id(FAKE_GUILD),
                user: who.into(),
            }),
            Ok(&discord),
            &mut channels,
            &done,
            &events,
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Event::ModViewLoaded {
                    user,
                    member,
                    messages,
                    ..
                } = received.recv().await.expect("Mod View answers")
                {
                    assert_eq!(user, who);
                    break (member.unwrap().expect("a member"), messages.unwrap());
                }
            }
        })
        .await
        .expect("timed out waiting for Mod View")
    };
    let (carol, _) = mod_view(CAROL).await;
    assert_eq!(carol.person.id, CAROL);
    assert_eq!(carol.joined_by, JoinMethod::Invite("carol1".into()));
    assert!(carol.joined > 0);
    // Bob's in the server's channels, not his group DM's.
    let (bob, messages) = mod_view(BOB).await;
    assert_eq!(bob.person.id, BOB);
    assert!(!messages.recent.is_empty());
    assert!(messages.recent.len() <= messages.total as usize);
    assert!(messages.recent.iter().all(|message| {
        discord::parse_room(&message.room).is_some_and(|(guild, _)| guild == FAKE_GUILD)
    }));
}

#[test]
fn a_super_reactions_colours_read_with_or_without_alpha() {
    assert_eq!(burst_color("#f0ca59"), Some(0xF0_CA_59));
    assert_eq!(burst_color("#F0CA59FF"), Some(0xF0_CA_59));
    assert_eq!(burst_color("#fff"), None);
    assert_eq!(burst_color("nothing"), None);
}

#[test]
fn a_servers_lottie_sticker_has_its_picture_as_the_others_do() {
    use backcord_discord::{ready, server_settings::GuildSticker};
    let picture = |format| {
        super::expressions::server_sticker(GuildSticker {
            id: "9".into(),
            format,
            ..GuildSticker::default()
        })
        .picture
        .expect("an address")
    };
    assert!(ready::lottie_sticker(&picture(3)), "drawn as Lottie");
    assert!(!ready::lottie_sticker(&picture(1)));
}

/// Discord took what was made: a refusal of the list after it is asked over
/// once, and never told as a refusal of the change.
#[tokio::test]
async fn a_refused_list_leaves_what_was_made() {
    let asked = std::cell::Cell::new(0);
    // Refused until the `from`th time.
    let list = |from: u32| {
        asked.set(asked.get() + 1);
        let refused = asked.get() < from;
        async move {
            if refused {
                Err(anyhow::anyhow!("no"))
            } else {
                Ok("all")
            }
        }
    };
    let after = |made: Option<&'static str>, from| {
        asked.set(0);
        listed_after(made, Duration::ZERO, move || list(from))
    };
    assert!(matches!(
        after(Some("new"), 9).await,
        Ok(Listed::Only("new"))
    ));
    assert_eq!(asked.get(), 2);
    assert!(matches!(
        after(Some("new"), 2).await,
        Ok(Listed::All("all"))
    ));
    assert!(after(None, 9).await.is_err(), "nothing was made");
    assert_eq!(asked.get(), 1);
}

/// Posts to one of the fake Discord's controls, and gives its whole answer.
async fn fake_control(path: &str, body: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let server = backcord_discord::client::test_server().unwrap();
    let address = server.trim_start_matches("http://").trim_end_matches('/');
    let mut control = tokio::net::TcpStream::connect(address).await.unwrap();
    let length = body.len();
    control
        .write_all(
            format!(
                "POST {path} HTTP/1.1\r\nHost: {address}\r\n\
                 Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut answer = String::new();
    control.read_to_string(&mut answer).await.unwrap();
    answer
}

/// How often a text came to the fake Discord since `send-break` named it, and
/// how many messages have it.
async fn sends_of(text: &str) -> (u64, u64) {
    let answer = fake_control("/_control/sends", text).await;
    let counts = answer
        .find('{')
        .zip(answer.rfind('}'))
        .map(|(from, to)| &answer[from..=to])
        .expect("the counts");
    let counts: serde_json::Value = serde_json::from_str(counts).unwrap();
    (
        counts["tries"].as_u64().unwrap(),
        counts["posted"].as_u64().unwrap(),
    )
}

/// Applies finished work until `text` came to the fake `tries` times and
/// `stands` holds of the channels.
async fn works_until(
    discord: &Discord,
    channels: &mut Channels,
    (done, finished_work): (&UnboundedSender<Done>, &mut UnboundedReceiver<Done>),
    (text, tries): (&str, u64),
    stands: impl Fn(&Channels) -> bool,
) {
    let (events, _received) = tokio::sync::mpsc::unbounded_channel();
    tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            while let Ok(work) = finished_work.try_recv() {
                finished(work, Some(discord), channels, done, &events);
            }
            if sends_of(text).await.0 >= tries && stands(channels) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{text}: never came {tries} times, or stands otherwise"));
}

/// Why the messages of `room` that failed did.
fn refusals(channels: &mut Channels, room: &str) -> Vec<Option<String>> {
    channels
        .every_mut()
        .filter(|channel| channel.room == room)
        .flat_map(|channel| &channel.pending)
        .filter(|pending| pending.failed)
        .map(|pending| pending.refused.clone())
        .collect()
}

/// Sends `text` to the fake's #general, not open.
fn send_to_general(
    text: &str,
    options: chat::SendOptions,
    discord: &Discord,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
) {
    let (events, _received) = tokio::sync::mpsc::unbounded_channel();
    command(
        Command::Send {
            room: discord::room_id(FAKE_GUILD, FAKE_GENERAL),
            body: text.into(),
            reply: None,
            options,
            files: Vec::new(),
        },
        Ok(discord),
        channels,
        done,
        &events,
    );
}

/// Discord took the message and the connection broke before its answer: it
/// goes again under its nonce, which posts nothing new, and once the nonce no
/// longer counts it fails as one that may have been sent, and stays so.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_send_whose_connection_breaks_is_never_posted_twice() {
    use std::sync::atomic::Ordering;
    let _alone = crate::clock::ALONE.lock().await;
    /// Puts Discord's own time back, however the test ends.
    struct Kept;
    impl Drop for Kept {
        fn drop(&mut self) {
            NONCE_KEPT_HERE.store(0, Ordering::Relaxed);
        }
    }
    let discord = fake_discord().await;
    let (done, mut work) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();

    let text = format!("breaks once {}", backcord_discord::message::nonce());
    fake_control("/_control/send-break?count=1", &text).await;
    send_to_general(&text, Default::default(), &discord, &mut channels, &done);
    works_until(
        &discord,
        &mut channels,
        (&done, &mut work),
        (&text, 2),
        |channels| channels.unsent(&discord).is_empty(),
    )
    .await;
    assert_eq!(sends_of(&text).await, (2, 1), "posted once");

    // Every try breaks, for longer than its nonce counts.
    let _kept = Kept;
    NONCE_KEPT_HERE.store(15_000, Ordering::Relaxed);
    let text = format!("always breaks {}", backcord_discord::message::nonce());
    fake_control("/_control/send-break?count=all", &text).await;
    send_to_general(&text, Default::default(), &discord, &mut channels, &done);
    works_until(
        &discord,
        &mut channels,
        (&done, &mut work),
        (&text, 1),
        |channels| {
            channels
                .unsent(&discord)
                .iter()
                .any(|message| message.delivery == Delivery::Failed)
        },
    )
    .await;
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    assert_eq!(
        refusals(&mut channels, &room),
        [Some(chat::STOPPED_UNANSWERED.to_owned())]
    );
    let (tries, posted) = sends_of(&text).await;
    assert_eq!(posted, 1);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(sends_of(&text).await, (tries, 1), "it doesn't go by itself");
}

/// The chat stops and starts again in the same BACKCORD: a message that never
/// went waits on and goes once, and one on its way, which Discord may have,
/// shows as such and doesn't go by itself.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_chat_started_again_keeps_what_waited() {
    let _alone = crate::clock::ALONE.lock().await;
    let discord = fake_discord().await;
    let (done, mut work) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    let unique = backcord_discord::message::nonce();
    let (going, waits) = (format!("going {unique}"), format!("waits {unique}"));
    fake_control("/_control/send-break?count=1", &going).await;
    fake_control("/_control/send-break?count=0", &waits).await;
    send_to_general(&going, Default::default(), &discord, &mut channels, &done);
    works_until(
        &discord,
        &mut channels,
        (&done, &mut work),
        (&going, 1),
        |_| true,
    )
    .await;
    // Written during a slowmode, with Send Queue.
    let held = chat::SendOptions {
        not_before: std::time::SystemTime::now().checked_add(Duration::from_secs(3)),
        ..Default::default()
    };
    send_to_general(&waits, held, &discord, &mut channels, &done);
    let left = channels.waiting.hand_over();
    assert_eq!(left.len(), 2, "both are handed on");

    let (done, mut work) = tokio::sync::mpsc::unbounded_channel();
    let mut channels = Channels::default();
    done.send(Done::Waiting(left)).expect("heard");
    works_until(
        &discord,
        &mut channels,
        (&done, &mut work),
        (&waits, 1),
        |channels| channels.unsent(&discord).len() == 1,
    )
    .await;
    let room = discord::room_id(FAKE_GUILD, FAKE_GENERAL);
    assert_eq!(
        refusals(&mut channels, &room),
        [Some(chat::STOPPED_UNANSWERED.to_owned())]
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(sends_of(&waits).await, (1, 1), "it went once");
    assert_eq!(sends_of(&going).await, (1, 1), "it didn't go again");
}

/// The row leaves the emoji's picture out, and its places are the window's:
/// Save on the cat's took the emoji.
#[test]
fn a_picture_after_an_emojis_link_is_the_one_acted_on() {
    crate::extras::test_fake_nitro(crate::extras::FakeNitro {
        on: true,
        received: true,
        ..crate::extras::FakeNitro::OFF
    });
    let link = "https://cdn.discordapp.com/emojis/5.webp?size=48&name=talk";
    let emoji = "https://media.discordapp.net/emojis/5.webp?size=48&name=talk";
    let cat = "https://example.com/cat.png";
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![Message {
            content: format!("look {link} {cat}"),
            attachments: vec![
                attachment(emoji, Shown::Message),
                attachment(cat, Shown::Message),
            ],
            ..message("1", None)
        }]),
    );
    let url = |open: &OpenChannel, at| open.attachment("d:1", at).map(|file| file.url.clone());
    assert_eq!(url(&open, 0).as_deref(), Some(cat));
    assert_eq!(url(&open, 1), None);
    crate::extras::test_fake_nitro(crate::extras::FakeNitro::OFF);
    assert_eq!(url(&open, 0).as_deref(), Some(emoji));
}

/// Its failure came once the channel was closed: opened again, it's asked
/// for again.
#[test]
fn an_original_that_failed_behind_a_closed_channel_is_asked_for_again() {
    let mut open = OpenChannel::new("discord:10:11").unwrap();
    open.loaded(
        Load::Latest,
        shown(vec![Message {
            reply: Some(backcord_discord::message::Reply::Unknown { id: "1".into() }),
            ..message("6", None)
        }]),
    );
    open.visible(vec!["d:6".into()]);
    assert_eq!(open.originals_wanted(), ["1"]);
    open.shelve();
    open.original("1", Err("the connection broke".into()));
    open.visible(vec!["d:6".into()]);
    assert_eq!(open.originals_wanted(), ["1"]);
}
