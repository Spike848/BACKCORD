//! How BACKCORD presents itself to Discord. The gateway and HTTP API both carry the
//! same description, matching Discord's own desktop app: its User-Agent,
//! version and properties. Sites other than Discord's are told a current
//! Firefox ([`browser_user_agent`]).

use std::{
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

/// A local fake Discord for tests and measurements, such as
/// `http://127.0.0.1:18400`; see testing/fake_discord.ts. While it is set,
/// BACKCORD talks only to it, with [`TEST_TOKEN`] instead of the saved login.
pub fn test_server() -> Option<&'static str> {
    static SERVER: OnceLock<Option<String>> = OnceLock::new();
    SERVER
        .get_or_init(|| {
            let server = std::env::var("BACKCORD_DISCORD_TEST_SERVER").ok()?;
            let server = server.trim().trim_end_matches('/');
            (!server.is_empty()).then(|| server.to_owned())
        })
        .as_deref()
}

/// The token BACKCORD uses with the test server.
pub const TEST_TOKEN: &str = "backcord-test-token";

/// The Firefox release BACKCORD claims to be: one behind the newest, as most
/// people's browsers are. Firefox 155 came on 1 September 2026, and one has
/// come every two weeks since; revisit this if Mozilla changes the cadence
/// again.
fn firefox_version() -> i64 {
    const FIRST: i64 = 155;
    let first = chrono::NaiveDate::from_ymd_opt(2026, 9, 1).expect("a real date");
    let days = (chrono::Utc::now().date_naive() - first).num_days();
    FIRST + days.max(0) / 14 - 1
}

/// The desktop app's version when BACKCORD last checked, for when Discord's
/// update server can't be read.
const DESKTOP_VERSION: &str = "1.0.9275";
/// The Electron, and its Chromium, the desktop app runs on: read from
/// 1.0.9275's own `Discord.exe`. Discord knows what each of its versions
/// ships, so a current version on an old Electron describes no real app;
/// bump these with [`DESKTOP_VERSION`] when Discord moves Electron.
const ELECTRON: &str = "44.13.2";
const CHROMIUM: &str = "152.0.7977.169";
const CHROMIUM_MAJOR: u32 = 152;
/// The desktop app's native build when BACKCORD last checked: the update
/// manifest's `metadata_version`, which the app's updater reports as
/// `native_build_number`. Read again each run, see [`native_build_number`].
const NATIVE_BUILD_NUMBER: u64 = 101988;
/// The native build read from Discord's update server, this run or the
/// last time it was read; 0 before.
static NATIVE: AtomicU64 = AtomicU64::new(0);
/// The desktop app's version read from Discord's update server, this run
/// or the last time it was read; empty before.
static DESKTOP: Mutex<String> = Mutex::new(String::new());
/// [`DESKTOP`] was read this run.
static DESKTOP_LEARNED: AtomicBool = AtomicBool::new(false);

/// The desktop app's version BACKCORD says it is, such as `1.0.9219`.
pub fn desktop_version() -> String {
    let known = DESKTOP.lock().unwrap_or_else(PoisonError::into_inner);
    if known.is_empty() {
        DESKTOP_VERSION.to_owned()
    } else {
        known.clone()
    }
}

/// The native build BACKCORD says the desktop app is.
pub fn native_build_number() -> u64 {
    match NATIVE.load(Ordering::Relaxed) {
        0 => NATIVE_BUILD_NUMBER,
        number => number,
    }
}

/// Takes the native build Discord's update manifest names. Returns whether
/// it was one.
pub(crate) fn learn_native_build_number(number: u64) -> bool {
    if number == 0 {
        return false;
    }
    NATIVE.store(number, Ordering::Relaxed);
    true
}

/// Takes the native build kept from the last time it was read, unless one
/// was read this run.
pub(crate) fn recall_native_build_number(number: u64) {
    let _ = NATIVE.compare_exchange(0, number, Ordering::Relaxed, Ordering::Relaxed);
}

/// Whether the desktop version was read this run.
pub(crate) fn knows_desktop_version() -> bool {
    DESKTOP_LEARNED.load(Ordering::Relaxed)
}

/// Takes the desktop version kept from the last time it was read, unless
/// one was read this run.
pub(crate) fn recall_desktop_version(version: &str) {
    if !valid_desktop_version(version) {
        return;
    }
    let mut known = DESKTOP.lock().unwrap_or_else(PoisonError::into_inner);
    if known.is_empty() {
        version.clone_into(&mut known);
    }
}

/// Takes the version Discord's update server names, such as `1.0.9220`.
/// Returns whether it was one.
pub(crate) fn learn_desktop_version(version: &str) -> bool {
    let version = version.trim();
    if !valid_desktop_version(version) {
        return false;
    }
    version.clone_into(&mut DESKTOP.lock().unwrap_or_else(PoisonError::into_inner));
    DESKTOP_LEARNED.store(true, Ordering::Relaxed);
    true
}

/// Three dot-separated numbers, as the desktop app's versions are.
fn valid_desktop_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 6 && part.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Whether BACKCORD tells Discord it is Discord's desktop app, as Questify's
/// heartbeats need; off, it is the web client in Firefox, as through 1.7.4.
const PRESENT_AS_DESKTOP: bool = true;

/// The `User-Agent` every request to Discord says: a current Firefox's,
/// or the desktop app's with [`PRESENT_AS_DESKTOP`].
pub fn user_agent() -> String {
    if PRESENT_AS_DESKTOP {
        desktop_user_agent()
    } else {
        browser_user_agent().to_owned()
    }
}

/// The `User-Agent` of Discord's desktop app.
fn desktop_user_agent() -> String {
    let system = if cfg!(windows) {
        "Windows NT 10.0; Win64; x64"
    } else {
        "X11; Linux x86_64"
    };
    format!(
        "Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) discord/{} Chrome/{CHROMIUM} Electron/{ELECTRON} Safari/537.36",
        desktop_version()
    )
}

/// The client hints the desktop app's Chromium sends with each request:
/// `Sec-CH-UA`, `Sec-CH-UA-Mobile` and `Sec-CH-UA-Platform`.
pub fn client_hints() -> Vec<(&'static str, String)> {
    if !PRESENT_AS_DESKTOP {
        // Firefox sends none.
        return Vec::new();
    }
    vec![
        ("Sec-CH-UA", brands(CHROMIUM_MAJOR)),
        ("Sec-CH-UA-Mobile", "?0".to_owned()),
        (
            "Sec-CH-UA-Platform",
            if cfg!(windows) {
                "\"Windows\""
            } else {
                "\"Linux\""
            }
            .to_owned(),
        ),
    ]
}

/// The `User-Agent` of a current Firefox, for sites other than Discord's.
pub fn browser_user_agent() -> &'static str {
    static AGENT: OnceLock<String> = OnceLock::new();
    AGENT.get_or_init(|| {
        let version = firefox_version();
        if cfg!(windows) {
            format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:{version}.0) Gecko/20100101 Firefox/{version}.0"
            )
        } else {
            format!(
                "Mozilla/5.0 (X11; Linux x86_64; rv:{version}.0) Gecko/20100101 Firefox/{version}.0"
            )
        }
    })
}

/// The web client's language, sent in `X-Discord-Locale`: BACKCORD is in
/// English, as [`properties`]' `system_locale` says.
pub const LOCALE: &str = "en-US";

/// The `Accept-Language` the web client sends from an English Firefox's
/// `navigator.languages`, `["en-US", "en"]`.
pub const ACCEPT_LANGUAGE: &str = "en-US,en;q=0.9";

/// This machine's time zone, such as `Europe/Prague`, as the web client
/// sends it in `X-Discord-Timezone`; none when the system doesn't say.
pub fn timezone() -> Option<&'static str> {
    static ZONE: OnceLock<Option<String>> = OnceLock::new();
    ZONE.get_or_init(|| iana_time_zone::get_timezone().ok())
        .as_deref()
}

/// The web client's build number when BACKCORD last checked, for when its page
/// can't be read.
const CLIENT_BUILD_NUMBER: u64 = 637268;
/// The build number read from the web client's page, this run or the last
/// time it was read, or 0.
static BUILD_NUMBER: AtomicU64 = AtomicU64::new(0);
/// [`BUILD_NUMBER`] was read from the page this run.
static LEARNED: AtomicBool = AtomicBool::new(false);

/// The build number BACKCORD sends: the web client's current one once it's
/// known.
fn build_number() -> u64 {
    match BUILD_NUMBER.load(Ordering::Relaxed) {
        0 => CLIENT_BUILD_NUMBER,
        number => number,
    }
}

/// Whether the current build number was read this run.
pub(crate) fn knows_build_number() -> bool {
    LEARNED.load(Ordering::Relaxed)
}

/// Whether a build number read from the page is known: this run, or kept
/// from the last time it was read.
pub(crate) fn has_build_number() -> bool {
    BUILD_NUMBER.load(Ordering::Relaxed) != 0
}

/// Takes the build number kept from the last time the page was read,
/// unless one was read this run.
pub(crate) fn recall_build_number(number: u64) {
    let _ = BUILD_NUMBER.compare_exchange(0, number, Ordering::Relaxed, Ordering::Relaxed);
}

/// Takes the build number from the start of the web client's page, which
/// sets it in `GLOBAL_ENV`. Returns whether the page had one.
pub(crate) fn learn_build_number(page: &[u8]) -> bool {
    const KEY: &[u8] = br#""BUILD_NUMBER":""#;
    let Some(at) = page.windows(KEY.len()).position(|window| window == KEY) else {
        return false;
    };
    let digits = &page[at + KEY.len()..];
    // Cut short, the rest of the number is still on its way.
    let Some(end) = digits.iter().position(|byte| !byte.is_ascii_digit()) else {
        return false;
    };
    let Some(number) = std::str::from_utf8(&digits[..end])
        .ok()
        .and_then(|digits| digits.parse::<u64>().ok())
        .filter(|&number| number > 0)
    else {
        return false;
    };
    BUILD_NUMBER.store(number, Ordering::Relaxed);
    LEARNED.store(true, Ordering::Relaxed);
    true
}

/// The build number known now: the one read from the page, or 0.
pub(crate) fn known_build_number() -> u64 {
    BUILD_NUMBER.load(Ordering::Relaxed)
}

/// `Sec-CH-UA` as a Chromium of `major` without a brand of its own, as
/// Electron is, says it: Chromium and a made-up "grease" brand, whose
/// punctuation, version and place Chromium picks from the major version
/// (`GenerateBrandVersionList` in its `user_agent_utils.cc`).
fn brands(major: u32) -> String {
    const CHARACTERS: [char; 11] = [' ', '(', ':', '-', '.', '/', ')', ';', '=', '?', '_'];
    const VERSIONS: [&str; 3] = ["8", "99", "24"];
    let seed = major as usize;
    let grease = format!(
        "\"Not{}A{}Brand\";v=\"{}\"",
        CHARACTERS[seed % CHARACTERS.len()],
        CHARACTERS[(seed + 1) % CHARACTERS.len()],
        VERSIONS[seed % VERSIONS.len()]
    );
    let chromium = format!("\"Chromium\";v=\"{major}\"");
    if seed.is_multiple_of(2) {
        format!("{grease}, {chromium}")
    } else {
        format!("{chromium}, {grease}")
    }
}

/// A random UUID, as the web client makes them.
pub(crate) fn random_uuid() -> String {
    uuid(0)
}

/// A random UUID, as the web client makes them, with `cleared` bits unset.
fn uuid(cleared: u128) -> String {
    let mut bits = rand::random::<u128>();
    // Version 4, variant 1.
    bits = (bits & !(0xf << 76)) | (0x4 << 76);
    bits = (bits & !(0x3 << 62)) | (0x2 << 62);
    bits &= !cleared;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Identifies this run of BACKCORD, as a launch of the client.
fn launch_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| uuid(0))
}

/// The launch signature: a random UUID with the bits that report client
/// modifications unset.
fn launch_signature() -> &'static str {
    const MODIFICATIONS: u128 = 0x0080_1010_0810_0800_2081_0040_0100_0800;
    static SIGNATURE: OnceLock<String> = OnceLock::new();
    SIGNATURE.get_or_init(|| uuid(MODIFICATIONS))
}

/// The analytics heartbeat session, which the web client starts again every
/// 30 minutes.
fn heartbeat_session_id() -> String {
    const AGE: Duration = Duration::from_secs(30 * 60);
    static SESSION: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    if session
        .as_ref()
        .is_none_or(|(started, _)| started.elapsed() >= AGE)
    {
        *session = Some((Instant::now(), uuid(0)));
    }
    session
        .as_ref()
        .map(|(_, id)| id.clone())
        .unwrap_or_default()
}

/// The `properties` object sent when identifying on the gateway, and in
/// each API request's `X-Super-Properties`: the web client's in Firefox, or
/// the desktop app's with [`PRESENT_AS_DESKTOP`].
pub fn properties() -> Value {
    if PRESENT_AS_DESKTOP {
        desktop_properties()
    } else {
        web_properties()
    }
}

/// The web client's properties in a current Firefox.
fn web_properties() -> Value {
    json!({
        "os": if cfg!(windows) { "Windows" } else { "Linux" },
        "browser": "Firefox",
        "device": "",
        "system_locale": "en-US",
        "has_client_mods": false,
        "browser_user_agent": browser_user_agent(),
        "browser_version": format!("{}.0", firefox_version()),
        "os_version": if cfg!(windows) { "10" } else { "" },
        "referrer": "",
        "referring_domain": "",
        "referrer_current": "",
        "referring_domain_current": "",
        "release_channel": "stable",
        "client_build_number": build_number(),
        "client_event_source": null,
        "client_launch_id": launch_id(),
        "launch_signature": launch_signature(),
        "client_heartbeat_session_id": heartbeat_session_id(),
    })
}

/// The desktop app's properties.
fn desktop_properties() -> Value {
    let mut properties = json!({
        "os": if cfg!(windows) { "Windows" } else { "Linux" },
        "browser": "Discord Client",
        "release_channel": "stable",
        "client_version": desktop_version(),
        "os_version": if cfg!(windows) { "10.0.26100" } else { "" },
        "os_arch": "x64",
        "app_arch": "x64",
        "system_locale": "en-US",
        "has_client_mods": false,
        "client_launch_id": launch_id(),
        "browser_user_agent": desktop_user_agent(),
        "browser_version": ELECTRON,
        "client_build_number": build_number(),
        "native_build_number": native_build_number(),
        "client_event_source": null,
        "launch_signature": launch_signature(),
        "client_heartbeat_session_id": heartbeat_session_id(),
        "client_app_state": "focused",
    });
    if cfg!(windows)
        && let Some(properties) = properties.as_object_mut()
    {
        properties.insert("os_sdk_version".to_owned(), "26100".into());
    }
    properties
}

/// What only the desktop app's properties have, which the web client's
/// leave out.
#[cfg(test)]
const DESKTOP_ONLY: [&str; 7] = [
    "client_version",
    "os_arch",
    "app_arch",
    "os_sdk_version",
    "native_build_number",
    "client_app_state",
    "browser_version",
];

/// The platforms Emulate Platforms can say BACKCORD is when it identifies
/// on the gateway, in its list's order; Discord shows the others where this
/// account is online from what it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emulated {
    Windows,
    Linux,
    MacOs,
    Android,
    Ios,
    Xbox,
    PlayStation,
    Vr,
    Web,
}

impl Emulated {
    pub const ALL: [Self; 9] = [
        Self::Windows,
        Self::Linux,
        Self::MacOs,
        Self::Android,
        Self::Ios,
        Self::Xbox,
        Self::PlayStation,
        Self::Vr,
        Self::Web,
    ];
}

/// The platform emulated, one past its index in [`Emulated::ALL`]; 0 for
/// none.
static EMULATED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Fake mute and fake deafen: what this account's voice state says to
/// others over what it is, the call sending and playing as it does.
static FAKE_MUTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FAKE_DEAF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Has this account's voice state show others it's muted, or deafened,
/// while the call still sends its microphone, or plays what others say.
pub fn set_fake_voice(mute: bool, deaf: bool) {
    FAKE_MUTE.store(mute, Ordering::Relaxed);
    FAKE_DEAF.store(deaf, Ordering::Relaxed);
}

/// Fake Camera: this account's voice state shows its camera on to others,
/// while nothing is filmed.
static FAKE_VIDEO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Has this account's voice state show its camera on, or not.
pub fn set_fake_video(on: bool) {
    FAKE_VIDEO.store(on, Ordering::Relaxed);
}

/// The camera this account's voice state says: its own, or faked.
pub fn shown_video(video: bool) -> bool {
    video || FAKE_VIDEO.load(Ordering::Relaxed)
}

/// Fake mute and fake deafen, as [`set_fake_voice`] left them.
pub fn fake_voice() -> (bool, bool) {
    (
        FAKE_MUTE.load(Ordering::Relaxed),
        FAKE_DEAF.load(Ordering::Relaxed),
    )
}

/// The mute and deafen this account's voice state says: its own, or
/// faked; deafened, it's muted too, as Discord's are.
pub fn shown_voice(mute: bool, deaf: bool) -> (bool, bool) {
    let (fake_mute, fake_deaf) = fake_voice();
    let deaf = deaf || fake_deaf;
    (mute || fake_mute || deaf, deaf)
}

/// Emulate Platforms: the platform the next identify says, or none for
/// BACKCORD's own description.
pub fn set_emulation(platform: Option<Emulated>) {
    let index = platform.map_or(0, |platform| {
        Emulated::ALL
            .iter()
            .position(|known| *known == platform)
            .unwrap_or(0)
            + 1
    });
    EMULATED.store(index as u8, Ordering::Relaxed);
}

/// The platform Emulate Platforms has the next identify say, if any.
pub fn emulated() -> Option<Emulated> {
    let index = EMULATED.load(Ordering::Relaxed) as usize;
    Emulated::ALL.get(index.checked_sub(1)?).copied()
}

/// The system and client a platform's own client names itself with, as
/// Testcord's PlatformEmulator says each.
fn named(platform: Emulated) -> (&'static str, &'static str) {
    match platform {
        Emulated::Windows => ("Windows", "Discord Client"),
        Emulated::Linux => ("Linux", "Discord Client"),
        Emulated::MacOs => ("Mac OS X", "Discord Client"),
        Emulated::Android => ("Android", "Discord Android"),
        Emulated::Ios => ("iOS", "Discord iOS"),
        Emulated::Xbox => ("Xbox", "Discord Embedded"),
        Emulated::PlayStation => ("PlayStation", "Discord Embedded"),
        Emulated::Vr => ("VR", "Discord VR"),
        Emulated::Web => ("Web", "Discord Web"),
    }
}

/// `properties` as Emulate Platforms has them say `platform`: only `os`
/// and `browser` change, as Testcord's do. Everything else, the user agent,
/// versions, build numbers, device and locale, stays the desktop app's,
/// since Discord invalidates a login whose description doesn't hold
/// together.
fn emulate(properties: &mut Value, platform: Emulated) {
    let (os, browser) = named(platform);
    if let Some(properties) = properties.as_object_mut() {
        properties.insert("os".to_owned(), os.into());
        properties.insert("browser".to_owned(), browser.into());
    }
}

/// The `properties` the gateway's identify sends: [`properties`], as
/// Emulate Platforms has them say another platform. HTTP requests keep
/// BACKCORD's own, which match the user agent they're sent with.
pub fn identify_properties() -> Value {
    identify_properties_as(emulated())
}

/// [`identify_properties`] saying `platform`, or BACKCORD's own for none.
pub fn identify_properties_as(platform: Option<Emulated>) -> Value {
    let mut sent = properties();
    if let Some(platform) = platform {
        emulate(&mut sent, platform);
    }
    sent
}

/// The same properties for HTTP requests' `X-Super-Properties` header.
pub fn super_properties() -> String {
    STANDARD.encode(properties().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faked_mute_and_deafen_show_over_the_real_ones() {
        set_fake_voice(false, false);
        assert_eq!(shown_voice(false, false), (false, false));
        set_fake_voice(true, false);
        assert_eq!(shown_voice(false, false), (true, false));
        set_fake_voice(false, true);
        assert_eq!(shown_voice(false, false), (true, true));
        set_fake_voice(false, false);
        assert_eq!(shown_voice(true, false), (true, false));
    }

    #[test]
    fn emulating_a_platform_changes_only_its_system_and_client() {
        let desktop = desktop_properties();
        let expected = [
            (Emulated::Windows, "Windows", "Discord Client"),
            (Emulated::Linux, "Linux", "Discord Client"),
            (Emulated::MacOs, "Mac OS X", "Discord Client"),
            (Emulated::Android, "Android", "Discord Android"),
            (Emulated::Ios, "iOS", "Discord iOS"),
            (Emulated::Xbox, "Xbox", "Discord Embedded"),
            (Emulated::PlayStation, "PlayStation", "Discord Embedded"),
            (Emulated::Vr, "VR", "Discord VR"),
            (Emulated::Web, "Web", "Discord Web"),
        ];
        assert_eq!(expected.len(), Emulated::ALL.len());
        for (platform, os, browser) in expected {
            let mut sent = desktop.clone();
            emulate(&mut sent, platform);
            assert_eq!(sent["os"], os, "{platform:?}");
            assert_eq!(sent["browser"], browser, "{platform:?}");
            let mut rest = sent.clone();
            rest["os"] = desktop["os"].clone();
            rest["browser"] = desktop["browser"].clone();
            assert_eq!(
                rest, desktop,
                "{platform:?} keeps the rest the desktop app's"
            );
        }
        // None is BACKCORD's own: the desktop app.
        set_emulation(None);
        assert_eq!(emulated(), None);
        assert_eq!(identify_properties()["browser"], "Discord Client");
    }

    /// Held by a test that changes the build number, which is the process's,
    /// and by one that reads it twice.
    static BUILD_TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn reads_the_build_number_from_the_web_page() {
        let _turn = BUILD_TURN.lock().unwrap_or_else(PoisonError::into_inner);
        // One kept from the last start is sent until the page is read.
        recall_build_number(600000);
        assert!(has_build_number() && !knows_build_number());
        assert_eq!(build_number(), 600000);
        assert!(!learn_build_number(
            b"<script>window.GLOBAL_ENV = {}</script>"
        ));
        assert!(!learn_build_number(br#"{"BUILD_NUMBER":""}"#));
        assert!(
            !learn_build_number(br#"{"BUILD_NUMBER":"6372"#),
            "cut short"
        );
        assert_eq!(build_number(), 600000);
        assert!(learn_build_number(
            br#"GLOBAL_ENV = {"NODE_ENV":"production","BUILD_NUMBER":"637268","PROJECT_ENV":"production"}"#
        ));
        assert_eq!(build_number(), 637268);
        assert!(knows_build_number());
        recall_build_number(600000);
        assert_eq!(build_number(), 637268, "the one read this run stays");
    }

    #[test]
    fn the_header_and_the_identify_say_the_same() {
        let _turn = BUILD_TURN.lock().unwrap_or_else(PoisonError::into_inner);
        set_emulation(None);
        // The desktop version is the process's, read once and kept: the
        // version test beside this one learns the same, so neither of the
        // two reads below sees it change between them.
        learn_desktop_version(" 1.0.9300\n");
        let decoded = STANDARD.decode(super_properties()).unwrap();
        let header: Value = serde_json::from_slice(&decoded).unwrap();
        assert_eq!(header, identify_properties());
        assert_eq!(
            decoded,
            serde_json::to_vec(&header).unwrap(),
            "compact JSON"
        );
        let mut fields = vec![
            "os",
            "browser",
            "release_channel",
            "client_version",
            "os_version",
            "os_arch",
            "app_arch",
            "system_locale",
            "has_client_mods",
            "browser_user_agent",
            "browser_version",
            "client_build_number",
            "native_build_number",
            "client_event_source",
            "client_launch_id",
            "launch_signature",
            "client_heartbeat_session_id",
            "client_app_state",
        ];
        if cfg!(windows) {
            fields.push("os_sdk_version");
        }
        for key in fields {
            assert!(header.get(key).is_some(), "{key} is missing");
        }
    }

    /// The grease brand Chromium sends beside its own, by major version:
    /// 138's as Discord's Electron 37 sent it, then 152's.
    #[test]
    fn client_hints_name_chromium_as_it_greases_them() {
        assert_eq!(
            brands(138),
            "\"Not)A;Brand\";v=\"8\", \"Chromium\";v=\"138\""
        );
        assert_eq!(
            brands(152),
            "\"Not?A_Brand\";v=\"24\", \"Chromium\";v=\"152\""
        );
        // An odd major puts Chromium first.
        assert!(brands(131).starts_with("\"Chromium\""));
    }

    /// The user agent, the client hints and the properties name the same
    /// Electron and Chromium, and the native build the update server gave.
    #[test]
    fn the_desktop_app_is_described_one_way() {
        let agent = desktop_user_agent();
        assert!(
            agent.contains(&format!("Chrome/{CHROMIUM} Electron/{ELECTRON}")),
            "{agent}"
        );
        assert!(CHROMIUM.starts_with(&format!("{CHROMIUM_MAJOR}.")));
        let hints = client_hints();
        assert!(
            hints[0]
                .1
                .contains(&format!("\"Chromium\";v=\"{CHROMIUM_MAJOR}\""))
        );
        let properties = desktop_properties();
        assert_eq!(properties["browser_version"], ELECTRON);
        assert_eq!(properties["native_build_number"], native_build_number());
    }

    #[test]
    fn launch_signatures_report_no_modifications() {
        let signature = launch_signature().replace('-', "");
        let bits = u128::from_str_radix(&signature, 16).unwrap();
        assert_eq!(bits & 0x0080_1010_0810_0800_2081_0040_0100_0800, 0);
        assert_eq!(launch_id().len(), 36);
        assert_eq!(&launch_id()[14..15], "4");
    }

    #[test]
    fn claims_a_firefox_from_this_year_elsewhere() {
        assert!(firefox_version() >= 157);
        assert!(browser_user_agent().contains(&format!("Firefox/{}.0", firefox_version())));
    }

    #[test]
    fn says_the_desktop_app_at_its_current_version() {
        assert!(!learn_desktop_version("nope"));
        assert!(!learn_desktop_version("1.0"));
        assert!(!learn_desktop_version("1.0.x"));
        assert!(learn_desktop_version(" 1.0.9300\n"));
        assert_eq!(desktop_version(), "1.0.9300");
        recall_desktop_version("1.0.9000");
        assert_eq!(desktop_version(), "1.0.9300", "the one read this run stays");
        assert!(desktop_user_agent().contains("discord/1.0.9300"));
        assert!(desktop_user_agent().contains("Electron/"));
        let sent = desktop_properties();
        assert_eq!(sent["browser"], "Discord Client");
        assert_eq!(sent["client_version"], "1.0.9300");
        assert_eq!(sent["browser_user_agent"], desktop_user_agent());
    }

    #[test]
    fn the_web_client_in_firefox_has_none_of_the_desktop_apps_fields() {
        let sent = web_properties();
        assert_eq!(sent["browser"], "Firefox");
        assert_eq!(sent["browser_user_agent"], browser_user_agent());
        for key in DESKTOP_ONLY.iter().filter(|key| **key != "browser_version") {
            assert!(sent.get(key).is_none(), "{key} is the desktop app's");
        }
    }
}
