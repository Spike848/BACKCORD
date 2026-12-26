//! Services & Privacy: its list has every address the code can reach, its
//! ways to the switches lead somewhere, and the problem report is shown
//! before it's copied.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use backcord_core::plugins::Permission;
use backcord_iced_kit::i18n;

use super::{change, present, preview, settings::open, shows};
use crate::{
    app::Message,
    settings::{
        Event, Section, index, plugin_switches,
        trust::{
            self, COLUMNS, Report, may_use,
            services::{LINKS, NOT_SERVICES, SERVICES, Stop},
        },
    },
};

/// How an address without a scheme ends, to tell it from a file's name or a
/// field. One that ends otherwise is found only with its scheme.
const ENDS: &[&str] = &[
    "com", "org", "net", "io", "gg", "media", "app", "co", "dev", "tv", "me", "fm", "moe", "li",
    "sh", "fun", "ink", "best", "chat", "gift", "ai", "eu", "it", "cloud", "link", "xyz", "to",
    "so",
];

/// The sources of the crates that ship, without their tests and tools.
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" && name != "bin" {
                sources(&path, found);
            }
        } else if name.ends_with(".rs")
            && name != "tests.rs"
            && !name.ends_with("_test.rs")
            && !name.ends_with("_tests.rs")
        {
            found.push(path);
        }
    }
}

/// The files `source`, at `path`, has only for its tests: `#[cfg(test)]` on
/// a `mod name;`.
fn test_files(path: &Path, source: &str) -> Vec<PathBuf> {
    let stem = path.file_stem().unwrap().to_string_lossy();
    let folder = if ["lib", "main", "mod"].contains(&stem.as_ref()) {
        path.parent().unwrap().to_owned()
    } else {
        path.with_extension("")
    };
    let lines: Vec<&str> = source.lines().collect();
    lines
        .windows(2)
        .filter(|pair| pair[0] == "#[cfg(test)]")
        .filter_map(|pair| pair[1].strip_prefix("mod ")?.strip_suffix(';'))
        .map(|name| folder.join(format!("{name}.rs")))
        .collect()
}

/// The code's lines, without its test modules and its comments.
fn code(source: &str) -> Vec<&str> {
    let lines: Vec<&str> = source.lines().collect();
    let mut kept = Vec::new();
    let mut in_tests = false;
    for (at, line) in lines.iter().enumerate() {
        let opens = |line: &&str| {
            let module = line
                .strip_prefix("pub(crate) ")
                .or_else(|| line.strip_prefix("pub "))
                .unwrap_or(line);
            module.starts_with("mod ") && module.ends_with('{')
        };
        if in_tests {
            in_tests = *line != "}";
        } else if line.starts_with("#[cfg(")
            && line.contains("test")
            && lines[at + 1..].iter().take(2).any(opens)
        {
            in_tests = true;
        } else if !line.trim_start().starts_with("//") {
            kept.push(*line);
        }
    }
    kept
}

/// The hosts written in `line`: after a scheme, or a whole piece of text by
/// themselves. What's put in as it runs (`{}`) can't be told.
fn hosts(line: &str, found: &mut BTreeSet<String>) {
    for scheme in ["http://", "https://", "ws://", "wss://"] {
        for (at, _) in line.match_indices(scheme) {
            let rest = &line[at + scheme.len()..];
            let end = rest
                .find(|letter: char| !(letter.is_ascii_alphanumeric() || "._-*{}".contains(letter)))
                .unwrap_or(rest.len());
            let host = rest[..end].rsplit('}').next().unwrap_or_default();
            let host = host.trim_matches('.').to_ascii_lowercase();
            if host.contains('.') {
                found.insert(host);
            }
        }
    }
    for text in line.split('"') {
        let host = match text.split_once(':') {
            Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => host,
            Some(_) => continue,
            None => text,
        };
        let host = host.strip_prefix('*').unwrap_or(host);
        let host = host.strip_prefix('.').unwrap_or(host);
        let parts: Vec<&str> = host.split('.').collect();
        let written = parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        });
        if parts.len() > 1 && written && parts.last().is_some_and(|end| ENDS.contains(end)) {
            found.insert(host.to_owned());
        }
    }
}

/// Every host in the code, and a file that has it.
fn in_the_code() -> BTreeMap<String, PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    for entry in std::fs::read_dir(root.join("crates")).expect("the crates") {
        let folder = entry.expect("a crate").path().join("src");
        if folder.is_dir() {
            sources(&folder, &mut files);
        }
    }
    assert!(files.len() > 500, "only {} files", files.len());
    let files: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|path| {
            let source = std::fs::read_to_string(&path).expect("a source");
            (path, source)
        })
        .collect();
    let tests: BTreeSet<PathBuf> = files
        .iter()
        .flat_map(|(path, source)| test_files(path, source))
        .collect();
    let mut all = BTreeMap::new();
    for (path, source) in files {
        // The list itself isn't the code that uses the address.
        if tests.contains(&path) || path.ends_with("settings/pages/trust/services.rs") {
            continue;
        }
        let mut found = BTreeSet::new();
        for line in code(&source) {
            hosts(line, &mut found);
        }
        for host in found {
            all.entry(host).or_insert_with(|| path.clone());
        }
    }
    all
}

#[test]
fn a_new_address_in_the_code_must_be_listed() {
    let code = in_the_code();
    let listed: BTreeSet<&str> = SERVICES
        .iter()
        .flat_map(|service| service.hosts)
        .chain(LINKS)
        .chain(NOT_SERVICES)
        .copied()
        .collect();
    let new: Vec<_> = code
        .iter()
        .filter(|(host, _)| !listed.contains(host.as_str()))
        .collect();
    assert!(
        new.is_empty(),
        "BACKCORD's code has addresses Services & Privacy doesn't tell of. Add each to \
         settings/pages/trust/services.rs: to SERVICES if BACKCORD talks to it, with what it's \
         sent and its switch, to LINKS if it doesn't: {new:#?}"
    );
    let gone: Vec<_> = listed
        .iter()
        .filter(|host| !code.contains_key(**host))
        .collect();
    assert!(gone.is_empty(), "no longer in the code: {gone:?}");
}

#[test]
fn addresses_are_told_from_the_rest() {
    let of = |line: &str| {
        let mut found = BTreeSet::new();
        hosts(line, &mut found);
        found.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(
        of(r#"get("https://New.Example.com:8443/a?b")"#),
        ["new.example.com"]
    );
    assert_eq!(
        of(r#"format!("wss://{id}.sample.io/{path}")"#),
        ["sample.io"]
    );
    assert_eq!(
        of(r#"["stun.sample.org:3478", ".sample.net"]"#),
        ["sample.net", "stun.sample.org"]
    );
    for none in [
        r#""main.lua""#,
        r#"format!("https://{host}/x")"#,
        r#"("a: b.com")"#,
    ] {
        assert_eq!(of(none), Vec::<String>::new(), "{none}");
    }
    let source = "let a = 1;\n// https://a.com\n#[cfg(test)]\nmod tests {\n    b\n}\nlet c = 2;";
    assert_eq!(code(source), ["let a = 1;", "let c = 2;"]);
}

/// Each way to a switch leads to one that's there, by the name it has.
#[test]
fn every_way_to_a_switch_leads_to_it() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    let plugins = plugin_switches(app.ctx());
    let index = index(Default::default(), app.ctx());
    let rows = index.rows();
    for service in SERVICES {
        match service.stop {
            Stop::Plugin(name) => assert!(
                plugins.iter().any(|plugin| plugin.name == name),
                "no plug-in {name}"
            ),
            Stop::Setting(section, label) => assert!(
                rows.iter()
                    .any(|row| row.section == section && row.label == label),
                "no {label} on {section:?}"
            ),
            Stop::Needed | Stop::Page(_) | Stop::Never(_) => {}
        }
    }
    let needed = SERVICES
        .iter()
        .filter(|service| matches!(service.stop, Stop::Needed));
    assert_eq!(needed.map(|one| one.name).collect::<Vec<_>>(), ["Discord"]);

    open(&mut app, Section::Services);
    assert!(shows(&app, "NEEDED TO WORK"));
    let _ = app.update(Message::Settings(Event::ToPlugin("Unlock Embeds")));
    assert!(shows(&app, "Unlock Embeds"));
}

/// Names of services that read the same in both languages.
const SAME: &[&str] = &[
    "7TV, BetterTTV and FrankerFaceZ",
    "Anon.li",
    "DISBOARD",
    "DeArrow",
    "Google Fonts",
    "Invidious",
    "Last.fm and ListenBrainz",
    "Matrix",
    "Pinterest",
];

#[test]
fn every_word_of_the_list_has_its_italian() {
    let mut words: Vec<&str> = COLUMNS.to_vec();
    for service in SERVICES {
        words.extend([service.name, service.sends, service.when]);
        if let Stop::Never(why) = service.stop {
            words.push(why);
        }
    }
    words.retain(|words| !SAME.contains(words));
    let missing: BTreeSet<&str> = words
        .into_iter()
        .filter(|words| !i18n::known(words))
        .collect();
    assert!(missing.is_empty(), "no Italian for {missing:#?}");
}

#[test]
fn the_table_says_what_a_plugin_may_use() {
    use Permission::{Files, FullAccess, Gateway, Network, Read, Send};
    let sites = ["api.example.com".to_owned()];
    assert_eq!(may_use(&[], &sites), ["No", "No", "No", "No"]);
    assert_eq!(
        may_use(&[Read, Send, Files, Network], &sites),
        [
            "api.example.com",
            "Only its own folder",
            "No",
            "Reads messages, Sends messages"
        ]
    );
    assert_eq!(
        may_use(&[FullAccess, Gateway, Read], &[]),
        ["Any site", "Any file", "Any program", "Sees everything"]
    );
}

/// Nothing is copied before it's been shown.
#[test]
fn the_report_shows_before_it_is_copied() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Services);
    // At the page's foot, past the window's.
    assert!(present(&app, "Prepare Report") && !present(&app, "Copy report"));
    let send = |event| Message::Settings(Event::Trust(event));
    let ready = |app: &crate::app::App| match &app.win.settings.get().expect("Settings").report {
        Report::Ready(report) => Some(report.clone()),
        Report::None | Report::Making => None,
    };
    let _ = app.update(send(trust::Event::Make));
    assert_eq!(ready(&app), None);
    let _ = app.update(send(trust::Event::Made("BACKCORD report".into())));
    assert!(present(&app, "BACKCORD report") && present(&app, "Copy report"));
    let _ = app.update(send(trust::Event::Discard));
    assert_eq!(ready(&app), None);
    assert!(!present(&app, "BACKCORD report"));
}

/// What the report takes out has the names of the account's own servers,
/// channels and people; what it says of the settings is BACKCORD's own words.
#[test]
fn the_report_knows_the_names_to_take_out() {
    let (app, _folder) = preview();
    let state = app.client.state();
    let names = trust::names(state);
    for server in &state.servers {
        assert!(names.contains(&server.name), "{}", server.name);
    }
    for room in &state.rooms {
        assert!(names.contains(&room.name), "{}", room.name);
    }
    let settings = trust::matter(&app.layout);
    assert!(settings.contains(&("Graphics card draws the window", "on")));
}
