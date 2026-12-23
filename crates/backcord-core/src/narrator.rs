//! Voice Narrator: a Windows voice says who joins and leaves the call, one
//! sentence after another, through PowerShell's System.Speech: Loquendo's
//! Roberto when Windows has it, at about 1.5 times its speed, else the
//! default. BACKCORD never installs a voice: Windows' voices are for every
//! program of the PC, so their files must be where only an administrator
//! writes.

/// How loud Voice Narrator speaks over people talking in the call: 32 of
/// 100, about 10 dB under its usual 100.
const OVER_TALK: u8 = 32;

/// Says `sentence` aloud, after what's being said; nothing off Windows.
/// With `talked_over`, someone in the call is speaking: it's quieter.
pub fn say(sentence: String, talked_over: bool) {
    let volume = if talked_over { OVER_TALK } else { 100 };
    #[cfg(windows)]
    {
        use std::sync::{OnceLock, mpsc};
        // One thread speaks the sentences in the order they were said.
        static QUEUE: OnceLock<mpsc::Sender<(String, u8)>> = OnceLock::new();
        let queue = QUEUE.get_or_init(|| {
            let (sender, sentences) = mpsc::channel::<(String, u8)>();
            let spawned = std::thread::Builder::new()
                .name("backcord-narrator".into())
                .spawn(move || {
                    for (sentence, volume) in sentences {
                        speak(sentence, volume);
                    }
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "Voice Narrator couldn't start");
            }
            sender
        });
        let _ = queue.send((sentence, volume));
    }
    #[cfg(not(windows))]
    let _ = (sentence, volume);
}

/// Says `sentence` at `volume`, waiting until it's said.
#[cfg(windows)]
fn speak(sentence: String, volume: u8) {
    use std::os::windows::process::CommandExt;
    /// CREATE_NO_WINDOW: no console flashes up.
    const NO_WINDOW: u32 = 0x0800_0000;
    // The sentence goes in the environment, never in the script.
    let spoken = std::process::Command::new(crate::system_program::powershell_32())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Add-Type -AssemblyName System.Speech; \
             $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             try { $voice.SelectVoice('Roberto') } catch {}; \
             $voice.Rate = 2; \
             $voice.Volume = [int]$env:BACKCORD_SAY_VOLUME; \
             $voice.Speak($env:BACKCORD_SAY)",
        ])
        .env("BACKCORD_SAY", sentence)
        .env("BACKCORD_SAY_VOLUME", volume.to_string())
        .creation_flags(NO_WINDOW)
        .status();
    if let Err(error) = spoken {
        tracing::warn!(%error, "Voice Narrator couldn't speak");
    }
}

/// `name` as a voice can read it: fancy letters (𝓐, Ａ, Ⓐ) as plain ones,
/// `_`, `.` and `-` as spaces, and nothing else but letters with their
/// accents, digits and spaces; none without two letters left.
pub fn readable(name: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let plain: String = name
        .nfkc()
        .map(|letter| match letter {
            '_' | '.' | '-' => ' ',
            other => other,
        })
        .filter(|letter| {
            letter.is_ascii_alphanumeric()
                || *letter == ' '
                // Latin letters with an accent, as à, é, ñ.
                || (letter.is_alphabetic()
                    && std::iter::once(*letter)
                        .nfd()
                        .next()
                        .is_some_and(|base| base.is_ascii_alphabetic()))
        })
        .collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    (plain
        .chars()
        .filter(|letter| letter.is_alphabetic())
        .count()
        >= 2)
        .then_some(plain)
}

/// Voice Narrator speaks Italian rather than English.
static ITALIAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Voice Narrator speaks Italian from now on, or English: the window's
/// language, which `clock::set_italian_dates` hands on.
pub(crate) fn set_italian(on: bool) {
    ITALIAN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What Voice Narrator says of a change in the call: who joined and who
/// left, by name, in the window's language.
pub fn sentences(joined: &[String], left: &[String]) -> Vec<String> {
    sentences_in(
        ITALIAN.load(std::sync::atomic::Ordering::Relaxed),
        joined,
        left,
    )
}

/// [`sentences`], in Italian or in English.
fn sentences_in(italian: bool, joined: &[String], left: &[String]) -> Vec<String> {
    let (came, went) = if italian {
        ("è entrato", "è uscito")
    } else {
        ("joined", "left")
    };
    let mut said: Vec<String> = joined.iter().map(|name| format!("{name} {came}")).collect();
    said.extend(left.iter().map(|name| format!("{name} {went}")));
    said
}

/// Whether Windows has Loquendo's Roberto, as last looked: 0 not looked,
/// 1 no, 2 yes.
static ROBERTO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Whether Windows has Loquendo's Roberto among its voices.
pub fn roberto_installed() -> bool {
    use std::sync::atomic::Ordering;
    match ROBERTO.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let found = roberto_registered();
            ROBERTO.store(if found { 2 } else { 1 }, Ordering::Relaxed);
            found
        }
    }
}

#[cfg(windows)]
fn roberto_registered() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(crate::system_program::system("reg.exe"))
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Speech\Voices\Tokens\LQRoberto",
            "/reg:32",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(not(windows))]
fn roberto_registered() -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_names_plainly() {
        assert_eq!(super::readable("𝓐𝓵𝓮𝔁 ✨").as_deref(), Some("Alex"));
        assert_eq!(super::readable("Niccolò_99").as_deref(), Some("Niccolò 99"));
        assert_eq!(super::readable("ＧＩＵＬＩＡ").as_deref(), Some("GIULIA"));
        assert_eq!(super::readable("★彡☆"), None);
    }

    #[test]
    fn says_who_joined_and_left() {
        let (joined, left) = (["Ada".to_owned()], ["Bob".to_owned()]);
        assert_eq!(
            super::sentences_in(true, &joined, &left),
            vec!["Ada è entrato", "Bob è uscito"]
        );
        assert_eq!(
            super::sentences_in(false, &joined, &left),
            vec!["Ada joined", "Bob left"]
        );
    }
}
