//! Settings' search: every setting worth finding by its own name and by
//! the words people call it, in English and Italian, and what a result's
//! click does: its page, scrolled to it.

use backcord_core::name_search::fold;
use backcord_iced_kit::i18n::tr;
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{self, Outcome, scrollable::AbsoluteOffset},
    },
};

use super::Section;
use crate::app::Message;

/// A setting: its page, its label or heading as the page has it (in
/// English), and other words for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub section: Section,
    pub label: &'static str,
    words: &'static str,
    /// The page has it only with its advanced settings shown.
    advanced: bool,
}

/// An [`entry`] among its page's advanced settings.
const fn advanced(section: Section, label: &'static str, words: &'static str) -> Entry {
    Entry {
        section,
        label,
        words,
        advanced: true,
    }
}

const fn entry(section: Section, label: &'static str, words: &'static str) -> Entry {
    Entry {
        section,
        label,
        words,
        advanced: false,
    }
}

/// The most of a page's settings listed under its row.
pub const LISTED: usize = 3;

/// The settings `query` finds, in the pages' order: each word of it is in
/// the setting's name or its other words, whatever the accents and capitals.
pub fn find(query: &str) -> Vec<&'static Entry> {
    let query = fold(query);
    let wanted: Vec<&str> = query.split_whitespace().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    ENTRIES
        .iter()
        .filter(|entry| {
            let known = fold(&format!(
                "{} {} {}",
                tr(entry.label),
                entry.label,
                entry.words
            ));
            wanted.iter().all(|word| known.contains(word))
        })
        .collect()
}

/// Whether `label` is among the advanced settings of the page `section`,
/// which has it only while they show.
pub fn is_advanced(section: Section, label: &str) -> bool {
    ENTRIES
        .iter()
        .any(|entry| entry.advanced && entry.section == section && entry.label == label)
}

/// A label as a result reads it: a heading in capitals as a sentence, its
/// initials kept.
pub fn quiet(label: &str) -> String {
    if label.chars().any(char::is_lowercase) {
        return label.to_owned();
    }
    let mut quiet = String::with_capacity(label.len());
    for (index, word) in label.split(' ').enumerate() {
        if index > 0 {
            quiet.push(' ');
        }
        if matches!(word, "DNS" | "SMS" | "GIF" | "DISCORD" | "GPU") {
            quiet.push_str(if word == "DISCORD" { "Discord" } else { word });
            continue;
        }
        let word = word.to_lowercase();
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if index == 0 => {
                quiet.extend(first.to_uppercase());
                quiet.push_str(letters.as_str());
            }
            _ => quiet.push_str(&word),
        }
    }
    quiet
}

/// The page `page` scrolled so the words `label` are near its top, and told
/// where on it they are ([`super::Event::Landed`]).
pub fn reveal(page: &'static str, label: &'static str) -> Task<Message> {
    iced::advanced::widget::operate(Reveal {
        page: Id::new(page),
        label: tr(label),
        view: None,
        at: None,
        spot: Rectangle::default(),
    })
    .map(|spot| Message::Settings(super::Event::Landed(spot)))
}

/// How far under the page's top what was found shows.
const ABOVE: f32 = 24.0;

/// Looks for the words on the page.
struct Reveal {
    page: Id,
    label: &'static str,
    /// The page's scrollable and all it holds, once met.
    view: Option<(Rectangle, Rectangle)>,
    at: Option<f32>,
    /// Where the words are on the page, from the top of all it holds.
    spot: Rectangle,
}

impl Operation<Rectangle> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Rectangle>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.page) {
            self.view = Some((bounds, content));
        }
    }

    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        if self.at.is_none()
            && text == self.label
            && let Some((view, content)) = self.view
            && content.contains(bounds.center())
        {
            self.at = Some((bounds.y - view.y - ABOVE).max(0.0));
            self.spot = Rectangle {
                x: bounds.x - content.x,
                y: bounds.y - content.y,
                ..bounds
            };
        }
    }

    fn finish(&self) -> Outcome<Rectangle> {
        match self.at {
            Some(at) => Outcome::Chain(Box::new(Scroll {
                page: self.page.clone(),
                at,
                spot: self.spot,
            })),
            None => Outcome::None,
        }
    }
}

/// Scrolls the page there, and says where the words are.
struct Scroll {
    page: Id,
    at: f32,
    spot: Rectangle,
}

impl Operation<Rectangle> for Scroll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Rectangle>)) {
        operate(self);
    }

    fn finish(&self) -> Outcome<Rectangle> {
        Outcome::Some(self.spot)
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        _: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.page) {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.at),
            });
        }
    }
}

const ENTRIES: &[Entry] = &[
    entry(
        Section::PasswordSecurity,
        "PASSWORD",
        "change login cambia accesso",
    ),
    entry(
        Section::PasswordSecurity,
        "AUTHENTICATOR APP",
        "2fa two factor mfa totp code verifica in due passaggi codice",
    ),
    entry(
        Section::PasswordSecurity,
        "SMS AUTHENTICATION",
        "2fa phone text message telefono messaggio",
    ),
    entry(
        Section::PasswordSecurity,
        "BACKUP CODES",
        "2fa recovery recupero",
    ),
    entry(
        Section::PasswordSecurity,
        "SECURITY KEYS",
        "passkey yubikey fido webauthn chiave accesso",
    ),
    entry(
        Section::FamilyCenter,
        "LINKED ACCOUNTS",
        "family center parent teen guardian child genitore figlio adolescente famiglia collegati",
    ),
    entry(
        Section::FamilyCenter,
        "LAST 7 DAYS",
        "family center activity week friends servers attività settimana genitore famiglia",
    ),
    entry(
        Section::Devices,
        "Approve a Login",
        "qr code another device logged in computers phones codice altro dispositivo collegati",
    ),
    entry(
        Section::Devices,
        "Log out all known devices",
        "sessions sign out everywhere sessioni esci ovunque disconnetti",
    ),
    entry(
        Section::Account,
        "Edit profile",
        "avatar banner bio pronouns name pronomi nome foto",
    ),
    entry(
        Section::Account,
        "Change custom status",
        "status text emoji stato",
    ),
    entry(
        Section::Account,
        "AGE GROUP",
        "birthday adult teen compleanno nascita",
    ),
    entry(
        Section::Account,
        "ACCOUNT REMOVAL",
        "delete disable close elimina disattiva cancella",
    ),
    entry(
        Section::Account,
        "Sign out",
        "log out exit esci disconnetti",
    ),
    entry(
        Section::Voice,
        "MICROPHONE",
        "input device mic ingresso dispositivo",
    ),
    entry(
        Section::Voice,
        "Microphone volume",
        "input gain mic loudness guadagno ingresso",
    ),
    entry(
        Section::Voice,
        "SPEAKERS",
        "output device headphones headset uscita cuffie casse",
    ),
    entry(
        Section::Voice,
        "Speaker volume",
        "output loudness headphones uscita cuffie",
    ),
    entry(
        Section::Voice,
        "INPUT MODE",
        "push to talk ptt voice activity vad premi per parlare attività vocale",
    ),
    entry(
        Section::Voice,
        "MIC TEST",
        "microphone check hear myself prova microfono sentirmi",
    ),
    entry(Section::Voice, "CAMERA", "webcam video videocamera"),
    entry(
        Section::Voice,
        "Always preview video",
        "webcam camera videocamera anteprima",
    ),
    entry(
        Section::Voice,
        "SCREEN SHARE",
        "stream go live cursor condivisione schermo diretta cursore",
    ),
    entry(
        Section::Voice,
        "Show Stream Previews",
        "thumbnail go live anteprime dirette",
    ),
    entry(
        Section::Voice,
        "NOISE SUPPRESSION IN DISCORD CALLS",
        "krisp background noise rnnoise rumore di fondo",
    ),
    entry(
        Section::Voice,
        "ECHO REDUCTION",
        "cancellation aec eco cancellazione",
    ),
    advanced(
        Section::Voice,
        "Voice limiter",
        "loud volume cap volume massimo",
    ),
    advanced(
        Section::Voice,
        "Voice gate",
        "quiet noise threshold soglia rumore",
    ),
    advanced(Section::Voice, "VOICE COMPRESSOR", "level loudness livella"),
    entry(
        Section::Voice,
        "Quality of Service",
        "qos dscp packets router priority connection pacchetti priorità connessione",
    ),
    entry(
        Section::Voice,
        "Persistent verification codes",
        "dave encryption e2ee key verify privacy crittografia chiave verifica",
    ),
    entry(
        Section::Voice,
        "LEAVE WHEN ALONE",
        "afk disconnect call disconnetti chiamata",
    ),
    entry(
        Section::Voice,
        "ENTRANCE SOUNDS",
        "join sound soundboard suono entrata",
    ),
    entry(
        Section::Voice,
        "Soundboard volume",
        "sound effects effetti sonori",
    ),
    advanced(
        Section::Voice,
        "Studio mode",
        "quality bitrate stereo hifi qualità audio",
    ),
    entry(
        Section::Messages,
        "CHAT MESSAGE DISPLAY",
        "compact cozy density layout compatta densità",
    ),
    entry(
        Section::Messages,
        "TEXT SIZE",
        "font scale bigger letters carattere grandezza ingrandire",
    ),
    entry(
        Section::Messages,
        "CLOCK",
        "time format 12 hour 24 hour am pm formato ora orario",
    ),
    entry(Section::Messages, "Show seconds", "time clock orologio ora"),
    entry(
        Section::Messages,
        "DATE FORMAT",
        "day month year giorno mese anno",
    ),
    entry(
        Section::Messages,
        "PLAY GIFS, EMOJI AND STICKERS",
        "animation autoplay animated animazioni animate",
    ),
    entry(
        Section::Messages,
        "SHOW SPOILER CONTENT",
        "hidden reveal nascosti",
    ),
    entry(Section::Messages, "Show emoji reactions", "react reazioni"),
    entry(
        Section::Messages,
        "Show link previews",
        "embeds cards website anteprime siti",
    ),
    entry(
        Section::Messages,
        "Spellcheck",
        "spelling typos dictionary grammar ortografia errori dizionario correttore",
    ),
    entry(
        Section::Messages,
        "Collapse long messages",
        "fold show more comprimi",
    ),
    entry(
        Section::Messages,
        "Code block colours",
        "syntax highlight programming colors sintassi codice",
    ),
    entry(
        Section::Messages,
        "Mention people you reply to",
        "ping reply menziona rispondi",
    ),
    entry(
        Section::Messages,
        "Mark messages read on Discord",
        "sync unread receipts sincronizza letti",
    ),
    entry(
        Section::Messages,
        "Remove tracking from links you send",
        "utm privacy url tracciamento",
    ),
    entry(
        Section::Notifications,
        "Show desktop notifications",
        "toast popup alerts banner windows avvisi popup",
    ),
    entry(
        Section::Notifications,
        "Show in-app notifications",
        "toast popup alerts avvisi popup",
    ),
    entry(
        Section::Notifications,
        "Enable Unread Message Badge",
        "taskbar icon red dot count barra applicazioni pallino rosso numero",
    ),
    entry(
        Section::Notifications,
        "Enable Taskbar Flashing",
        "blink window attention lampeggia lampeggio barra",
    ),
    entry(
        Section::Notifications,
        "Focus Mode",
        "do not disturb dnd quiet silence non disturbare silenzio concentrazione",
    ),
    entry(
        Section::Notifications,
        "Send a test notification",
        "try check not working toast prova verifica non funziona avvisi",
    ),
    entry(
        Section::Notifications,
        "HOW LONG NOTIFICATIONS SHOW",
        "toast duration time seconds popup durata tempo secondi avvisi",
    ),
    #[cfg(windows)]
    entry(
        Section::Notifications,
        "Read notifications aloud",
        "speak voice narrator tts blind leggi voce sintesi parla",
    ),
    #[cfg(windows)]
    entry(
        Section::Notifications,
        "Recent conversations in the taskbar's menu",
        "jump list windows right click icon barra applicazioni tasto destro",
    ),
    entry(
        Section::Notifications,
        "Friend Gaming Activity",
        "friends playing game started amici giocano",
    ),
    entry(
        Section::Notifications,
        "Someone reacts to my messages",
        "reaction notifications reazioni notifiche",
    ),
    entry(
        Section::Notifications,
        "NEW SERVERS",
        "mute suppress everyone default silenzia predefinite",
    ),
    entry(
        Section::Notifications,
        "EMAIL NOTIFICATIONS",
        "mail newsletter unsubscribe posta",
    ),
    entry(
        Section::Notifications,
        "SOUNDS",
        "message ping ringtone audio volume suoneria audio",
    ),
    entry(
        Section::Notifications,
        "Disable All Notification Sounds",
        "mute silence quiet silenzia muto",
    ),
    entry(
        Section::Accessibility,
        "REDUCED MOTION",
        "animations accessibility motion sickness animazioni accessibilità movimento",
    ),
    entry(
        Section::Accessibility,
        "HIGH CONTRAST",
        "readable visibility colors dark leggibile visibilità",
    ),
    entry(
        Section::Accessibility,
        "Saturation",
        "colors grey colorblind daltonic colori grigio daltonici",
    ),
    entry(
        Section::Accessibility,
        "ROLE COLORS",
        "name colours next to names colorblind colori nomi ruoli daltonici",
    ),
    entry(
        Section::Accessibility,
        "Always underline links",
        "url sottolinea",
    ),
    entry(
        Section::Accessibility,
        "Show marks on switches",
        "toggle icons colorblind interruttori simboli daltonici",
    ),
    entry(
        Section::Accessibility,
        "SPACE BETWEEN MESSAGE GROUPS",
        "density spacing gap compact densità spaziatura",
    ),
    entry(
        Section::Accessibility,
        "LIST DENSITY",
        "compact cozy rows channels members spacing densità compatto righe canali membri",
    ),
    entry(
        Section::Accessibility,
        "ZOOM LEVEL",
        "scale bigger larger interface size ingrandire scala interfaccia dimensione",
    ),
    entry(
        Section::Appearance,
        "Theme",
        "dark light mode colors skin amoled black scuro chiaro modalità colori nero",
    ),
    entry(
        Section::Appearance,
        "Default Discord themes",
        "phoenix light ash onyx chiaro scuro predefiniti",
    ),
    entry(
        Section::Appearance,
        "Color themes",
        "gradient blend customize your theme sfumature gradiente personalizza colori",
    ),
    entry(
        Section::Appearance,
        "Colours",
        "accent colors palette accento tavolozza",
    ),
    entry(
        Section::Appearance,
        "Shapes and rounding",
        "corners radius round square angoli rotondi",
    ),
    entry(
        Section::Appearance,
        "Transparency and blur",
        "glass opacity see-through vetro opacità sfocatura",
    ),
    entry(
        Section::Appearance,
        "Background",
        "wallpaper picture image immagine sfondo",
    ),
    entry(
        Section::Appearance,
        "Reduce motion",
        "animations animazioni",
    ),
    entry(
        Section::Appearance,
        "Window",
        "title bar dynamic island barra del titolo",
    ),
    entry(
        Section::Appearance,
        "Layout",
        "arrange move panels sidebar disponi sposta pannelli",
    ),
    entry(
        Section::Performance,
        "Use the system title bar",
        "window frame native finestra cornice",
    ),
    entry(
        Section::Performance,
        "Play profile effects",
        "cosmetics slow lag cosmetici lento",
    ),
    entry(
        Section::Performance,
        "Show avatar decorations",
        "cosmetics cosmetici",
    ),
    entry(
        Section::Performance,
        "Show nameplates",
        "cosmetics member list targhette cosmetici",
    ),
    entry(
        Section::Performance,
        "Show server tags",
        "guild clan etichette",
    ),
    entry(
        Section::Privacy,
        "Allow DMs from other server members",
        "direct messages strangers messaggi diretti sconosciuti privati",
    ),
    entry(
        Section::Privacy,
        "FRIEND REQUESTS",
        "who can add me chi può aggiungermi amicizia",
    ),
    entry(Section::Privacy, "SPAM FILTERS", "dm junk indesiderati"),
    entry(
        Section::Privacy,
        "SENSITIVE CONTENT FILTERS",
        "nsfw explicit media blur espliciti sfoca adulti",
    ),
    entry(
        Section::Privacy,
        "PROFILE PRIVACY",
        "who sees my profile chi vede il mio profilo",
    ),
    entry(
        Section::Privacy,
        "Age-restricted app commands in direct messages",
        "nsfw adult bot commands comandi adulti età",
    ),
    entry(
        Section::DataPrivacy,
        "HOW DISCORD USES MY DATA",
        "telemetry analytics gdpr telemetria dati",
    ),
    entry(
        Section::DataPrivacy,
        "Request all of my data",
        "gdpr download package export scarica pacchetto",
    ),
    entry(
        Section::Messages,
        "Automatically convert emoticons in your messages to emoji",
        "smiley :) faccine emoticon",
    ),
    entry(
        Section::StreamerMode,
        "Enable Streamer Mode",
        "obs streaming privacy trasmissione diretta nascondi",
    ),
    entry(
        Section::StreamerMode,
        "Hide Personal Information",
        "email phone invite links telefono inviti",
    ),
    entry(
        Section::StreamerMode,
        "Hold Back Notifications",
        "streaming popups quiet silenzia",
    ),
    entry(
        Section::Games,
        "Share the game you play",
        "playing activity rich presence gioco attività",
    ),
    entry(
        Section::Games,
        "Status while playing",
        "dnd do not disturb game non disturbare gioco",
    ),
    entry(
        Section::Games,
        "CUSTOM GAMES",
        "add detect program aggiungi rileva programma",
    ),
    entry(
        Section::ActivityPrivacy,
        "SHARE IN",
        "servers activity who sees server attività chi vede",
    ),
    entry(
        Section::ActivityPrivacy,
        "Allow friends to join my game",
        "party amici entrare gioco",
    ),
    entry(
        Section::Clips,
        "Clipping",
        "record save replay registra salva",
    ),
    entry(
        Section::Clips,
        "Clip Length",
        "seconds duration durata secondi",
    ),
    entry(
        Section::Clips,
        "Storage Location",
        "folder save path cartella salvataggio",
    ),
    entry(
        Section::Clips,
        "Clip Quality",
        "bitrate size sharp dimensione qualità nitidezza",
    ),
    entry(
        Section::Clips,
        "Screenshot Keybind",
        "capture picture shortcut hotkey cattura schermata scorciatoia",
    ),
    entry(
        Section::StreamerMode,
        "Auto Stream Proof",
        "automatic go live streaming automatico diretta",
    ),
    entry(
        Section::StreamerMode,
        "Turn On with OBS or XSplit",
        "automatic broadcast program automatico trasmissione programma",
    ),
    entry(
        Section::StreamerMode,
        "Local Blur",
        "hide messages my screen nascondi messaggi schermo",
    ),
    entry(
        Section::StreamerMode,
        "Blackout Stream",
        "hide window capture black screenshot nascondi finestra cattura nero",
    ),
    entry(
        Section::Connections,
        "ADD CONNECTION",
        "link spotify steam twitch youtube github account collega",
    ),
    entry(
        Section::Messages,
        "SPELLCHECK LANGUAGES",
        "dictionary spelling dizionario ortografia lingue",
    ),
    entry(
        Section::Advanced,
        "PORTABLE MODE",
        "usb folder portable chiavetta portatile",
    ),
    entry(
        Section::Overlay,
        "Enable Overlay",
        "in game hud fullscreen in gioco",
    ),
    entry(
        Section::Overlay,
        "Voice Widget",
        "who is speaking names chi parla nomi",
    ),
    entry(
        Section::Overlay,
        "Show text chat notifications",
        "in game messages messaggi in gioco",
    ),
    entry(
        Section::Keybinds,
        "Add a Keybind",
        "shortcut hotkey push to talk mute deafen global keys scorciatoia tasti rapidi muto cuffie",
    ),
    entry(
        Section::Language,
        "SELECT A LANGUAGE",
        "english italian locale inglese italiano",
    ),
    entry(
        Section::Language,
        "TRANSLATE MESSAGES",
        "translation deepl google libretranslate traduzione traduttore",
    ),
    entry(
        Section::Language,
        "Translate before sending",
        "translation traduzione",
    ),
    entry(
        Section::Advanced,
        "Start when you sign in",
        "autostart startup boot launch open with windows avvio automatico accensione apri con",
    ),
    entry(
        Section::Advanced,
        "Close to tray",
        "minimize background quit system tray icon riduci chiudi sfondo area di notifica icona",
    ),
    entry(
        Section::Advanced,
        "Allow multiple windows",
        "second instance seconda finestra",
    ),
    entry(
        Section::Advanced,
        "Enable Game Mode",
        "fps lag performance prestazioni gioco",
    ),
    entry(
        Section::Advanced,
        "Render with the GPU",
        "hardware acceleration graphics card accelerazione scheda video",
    ),
    entry(
        Section::Advanced,
        "Encode streams with the GPU",
        "hardware nvenc go live accelerazione diretta",
    ),
    #[cfg(windows)]
    entry(
        Section::Advanced,
        "Decode streams with the GPU",
        "hardware video watch cpu accelerazione dirette guardare",
    ),
    entry(
        Section::Advanced,
        "Trim memory when away",
        "ram usage memoria consumo",
    ),
    entry(
        Section::Advanced,
        "LOCAL ACCESS",
        "ports programs connected rpc disconnect security porte programmi collegati sicurezza",
    ),
    entry(
        Section::Advanced,
        "PICTURE CACHE",
        "clear storage disk space svuota spazio disco",
    ),
    entry(
        Section::Advanced,
        "CONNECTION",
        "ping gateway offline reconnect session connessione rete sessione",
    ),
    entry(Section::Advanced, "APP ICON", "logo taskbar logo"),
    entry(
        Section::Advanced,
        "FOLDERS",
        "logs data cache open registri dati",
    ),
    entry(
        Section::Advanced,
        "Developer Mode",
        "copy id copia id sviluppatore",
    ),
    entry(
        Section::Advanced,
        "Detailed logs",
        "debug support registri assistenza",
    ),
    entry(
        Section::Security,
        "Use a proxy",
        "socks5 http vpn network rete",
    ),
    entry(
        Section::Security,
        "ENCRYPTED DNS",
        "doh cloudflare network rete",
    ),
    entry(
        Section::Security,
        "App Lock",
        "password pin lock screen blocco",
    ),
    entry(
        Section::Security,
        "Scam Links",
        "phishing malicious truffe pericolosi",
    ),
    entry(
        Section::Security,
        "Suspicious Files",
        "virus malware exe sospetti pericolosi",
    ),
    entry(
        Section::Security,
        "Encrypted Messages",
        "e2ee secret end to end segreti cifrati",
    ),
    entry(
        Section::Security,
        "Image Metadata",
        "exif gps location photo posizione foto",
    ),
    entry(
        Section::About,
        "Check for updates",
        "version upgrade new release versione aggiorna",
    ),
    entry(
        Section::About,
        "Check for updates automatically",
        "auto update aggiornamento automatico",
    ),
    entry(Section::About, "Update nightlies", "beta preview anteprima"),
    entry(Section::About, "Copy version", "build number numero"),
    entry(
        Section::Discord,
        "Hide messages from people you blocked",
        "ignore blocked bloccati nascondi",
    ),
    entry(
        Section::Discord,
        "Search blocked accounts",
        "unblock sblocca bloccati",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<(Section, &'static str)> {
        find(query)
            .into_iter()
            .map(|entry| (entry.section, entry.label))
            .collect()
    }

    #[test]
    fn a_setting_is_found_by_the_words_people_call_it() {
        assert!(found("autostart").contains(&(Section::Advanced, "Start when you sign in")));
        assert!(found("hotkey").contains(&(Section::Keybinds, "Add a Keybind")));
        assert!(found("krisp").contains(&(Section::Voice, "NOISE SUPPRESSION IN DISCORD CALLS")));
        assert!(
            found("size text").contains(&(Section::Messages, "TEXT SIZE")),
            "any order"
        );
        assert!(
            found("ATTIVITA").contains(&(Section::Voice, "INPUT MODE")),
            "no accents"
        );
        assert!(found("").is_empty() && found("zzqx").is_empty());
    }

    #[test]
    fn a_heading_reads_as_a_sentence() {
        assert_eq!(quiet("ENCRYPTED DNS"), "Encrypted DNS");
        assert_eq!(quiet("TEXT SIZE"), "Text size");
        assert_eq!(quiet("Voice gate"), "Voice gate");
    }

    #[test]
    fn the_words_met_on_the_page_say_how_far_to_scroll() {
        let at = |y: f32| Rectangle {
            x: 0.0,
            y,
            width: 100.0,
            height: 20.0,
        };
        let mut reveal = Reveal {
            page: Id::new("page"),
            label: "CLOCK",
            view: Some((
                at(100.0),
                Rectangle {
                    height: 900.0,
                    ..at(100.0)
                },
            )),
            at: None,
            spot: Rectangle::default(),
        };
        reveal.text(None, at(40.0), "CLOCK");
        assert_eq!(reveal.at, None, "the result's own row, outside the page");
        reveal.text(None, at(600.0), "CLOCK");
        assert_eq!(reveal.at, Some(476.0));
        assert_eq!(reveal.spot.y, 500.0);
    }

    #[test]
    fn a_setting_shown_only_in_advanced_mode_says_so() {
        assert!(is_advanced(Section::Voice, "Voice gate"));
        assert!(is_advanced(Section::Voice, "Studio mode"));
        assert!(!is_advanced(Section::Voice, "INPUT MODE"));
    }
}
