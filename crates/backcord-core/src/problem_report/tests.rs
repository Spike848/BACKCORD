use super::*;

fn names(names: &[&str]) -> Names {
    Names::new(
        &names
            .iter()
            .map(|&name| name.to_owned())
            .collect::<Vec<_>>(),
    )
}

fn cleaned(text: &str) -> String {
    clean(text, &names(&[]))
}

/// The words BACKCORD's errors are written with stay, as do the numbers that
/// say what went wrong.
#[test]
fn an_error_still_says_what_went_wrong() {
    for whole in [
        "could not save a clip error=Access is denied. (os error 5)",
        "couldn't reach Spotify's socket error=timed out",
        "Discord refused a request status=404",
        "could not start the device (0x80070005)",
    ] {
        assert_eq!(cleaned(whole), whole);
    }
    assert_eq!(
        cleaned("could not read C:\\Users\\Mario Rossi\\note.txt: Access is denied. (os error 5)"),
        "could not read [removed] Access is denied. (os error 5)"
    );
}

/// Each secret, in each way a line may say it, leaves nothing behind.
#[test]
fn nothing_private_stays() {
    // Put together here, so that no scanner takes them for real ones.
    let token = [
        "MTIzNDU2Nzg5MDEyMzQ1Njc4",
        "GaBcDe",
        "xYz0123456789abcdefghijklmnopqrstuvwx",
    ]
    .join(".");
    let secrets = [
        token.as_str(),
        "mfa.VkO_2G4Qv3T--NO--lWetW_tjND",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
        "hunter2",
        "Tr0ub4dor&3",
        "123456789012345678",
        "discord:1111111111:2222222222",
        "<@123456789012345678>",
        "mario.rossi@example.com",
        "+39 333 123 4567",
        "333 1234567",
        "482913",
        "4111 1111 1111 1111",
        "12/05/1990",
        "192.168.1.23",
        "10.0.0.7:8080",
        "[2001:db8::7334]:443",
        "2001:db8::7334",
        "myhomeserver.example",
        "https://mario:pass99@files.example.org/a/b?sig=99aabb&x=1#frag",
        "wss://gateway.example.net/?v=10",
        "C:\\Users\\Mario Rossi\\Documents\\diario segreto.txt",
        "D:/Giochi/Mario Rossi/save.dat",
        "\\\\NAS-Rossi\\famiglia\\foto estate.jpg",
        "/home/mrossi/Scrivania/diario segreto.txt",
        "~/Scrivania/diario.txt",
        "Mario Rossi",
        "mrossi",
        "Żółć",
        "Мария",
        "田中太郎",
        "ma\u{200b}rio",
        "ci vediamo domani alle otto",
        "DESKTOP-4F7QK2L",
        "00:1A:2B:3C:4D:5E",
        "550e8400-e29b-41d4-a716-446655440000",
        "deadbeefcafebabe",
        "0xdeadbeefcafe",
    ];
    let ways: [fn(&str) -> String; 16] = [
        |it| it.to_owned(),
        |it| format!("could not open {it}"),
        |it| format!("could not open {it}: Access is denied. (os error 5)"),
        |it| format!("Discord refused error={it}"),
        |it| format!("Discord refused error=the server said {it} (status 403)"),
        |it| format!("\"{it}\""),
        |it| format!("could not read \"{it}"),
        |it| format!("could not read '{it}' again"),
        |it| format!("could not read `{it}`"),
        |it| format!("could not read “{it}”"),
        |it| format!("name={it} error=timed out"),
        |it| format!("token={it}"),
        |it| format!("access_token: {it}"),
        |it| format!("Authorization: Bearer {it}"),
        |it| format!("({it}), [{it}]; {{{it}}}!"),
        |it| format!("Os {{ code: 5, kind: PermissionDenied, message: {it:?} }}"),
    ];
    for secret in secrets {
        for way in ways {
            let line = way(secret);
            let said = cleaned(&line);
            // What the line without the secret says anyway.
            let fair = way("");
            for part in secret.split(|letter: char| !letter.is_alphanumeric()) {
                if part.chars().count() < 2 || fair.contains(part) {
                    continue;
                }
                assert!(!said.contains(part), "{part:?} of {line:?} in {said:?}");
            }
        }
    }
}

/// A name made of common words goes where it's known, whole and in any case.
#[test]
fn known_names_go_even_when_theyre_common_words() {
    let names = names(&["Music", "The Voice Server", "a", "", "!!"]);
    assert_eq!(
        clean("could not open music: timed out", &names),
        "could not open [removed] timed out"
    );
    assert_eq!(
        clean("left the voice server. again", &names),
        "left [removed] again"
    );
    assert_eq!(
        clean("the voice stopped", &names),
        "the voice stopped",
        "part of a name is no name"
    );
    assert_eq!(clean("a server closed", &names), "a server closed");
}

/// A password of common words goes with all that follows what names it.
#[test]
fn after_a_secrets_name_nothing_stays() {
    for line in [
        "refused password=correct server open",
        "refused password: correct server open",
        "refused api_key=correct error=server open",
        "refused client_secret: correct server open",
    ] {
        assert_eq!(cleaned(line), "refused [removed]", "{line}");
    }
    assert_eq!(cleaned("Bearer server closed"), "[removed] closed");
    assert_eq!(
        cleaned("path=the server file error=closed"),
        "[removed] error=closed"
    );
}

/// Only whole warnings and errors of BACKCORD's are taken: not the rest of
/// one said on several lines, which may be anyone's words.
#[test]
fn only_warnings_and_errors_are_taken() {
    let log = "\
2026-12-26T10:00:00.000001Z  INFO backcord: started for mario
2026-12-26T10:00:01.000001Z  WARN backcord_core::voice: could not save a clip error=line one
the server password is closed
2026-12-26T10:00:02.000001Z ERROR mario: hello
2026-12-26T10:00:03.000001Z  WARN backcord::update: timed out
2026-12-26T10:00:04.000001Z  WARN backcord::update: timed out
WARN backcord: closed
";
    assert_eq!(
        last_errors(log, &names(&[])),
        [
            "2026-12-26T10:00:01.000001Z WARN backcord_core::voice: could not save a clip error=line one",
            "2026-12-26T10:00:02.000001Z ERROR [removed]: [removed]",
            "2026-12-26T10:00:04.000001Z WARN backcord::update: timed out (2 times)",
        ]
    );
    let many = (0..99)
        .map(|at| format!("2026-12-26T10:00:00.000001Z  WARN backcord: closed {at}"))
        .collect::<Vec<_>>()
        .join("\n");
    let last = last_errors(&many, &names(&[]));
    assert_eq!(last.len(), LINES);
    assert!(last[LINES - 1].ends_with("closed 98"));
}

/// The whole report, from a log on disk longer than what's read of it.
#[test]
fn the_report_holds_what_it_should_and_no_more() {
    let root = tempfile::tempdir().unwrap();
    let mut log = "2026-12-26T09:00:00.000001Z  WARN backcord: too old\n".to_owned();
    while log.len() < TAIL as usize {
        log.push_str("2026-12-26T09:30:00.000001Z  INFO backcord: nothing\n");
    }
    log.push_str(
        "2026-12-26T10:00:00.000001Z ERROR backcord_core::voice: lost Mario in C:\\Users\\mrossi\n",
    );
    std::fs::write(root.path().join("backcord.log"), &log).unwrap();
    let facts = Facts {
        version: "1.9.8 (Stable)".into(),
        settings: vec![("Graphics card draws the window", "on")],
        names: vec!["Mario".into()],
    };
    let report = make(root.path(), &facts);
    for line in [
        "Version: 1.9.8 (Stable)",
        "Graphics card draws the window: on",
        "2026-12-26T10:00:00.000001Z ERROR backcord_core::voice: lost [removed] in [removed]",
    ] {
        assert!(report.lines().any(|one| one == line), "{line}: {report}");
    }
    for gone in ["Mario", "mrossi", "too old", "nothing"] {
        assert!(!report.contains(gone), "{gone}: {report}");
    }
    // No log is no error.
    let none = tempfile::tempdir().unwrap();
    let quiet = make(none.path(), &facts);
    assert!(quiet.contains("none in the log"));
    assert!(quiet.contains("Times the window stopped answering\nnone kept"));
}

/// The list holds words alone, once each: no name, number or address slips
/// in with it.
#[test]
fn the_words_that_stay_are_words() {
    let mut seen = HashSet::new();
    for word in include_str!("words.txt").split_whitespace() {
        assert!(seen.insert(word), "{word} twice");
        assert!(word.len() <= 20, "{word}");
        assert!(
            word.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"'-".contains(&byte)),
            "{word}"
        );
    }
    for name in ["mario", "Mario", "alice", "Alice", "bob", "Bob"] {
        assert!(!seen.contains(name), "{name}");
    }
}
