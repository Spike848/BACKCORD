//! Voice Narrator: a Windows voice says who joins and leaves the call, one
//! sentence after another, through PowerShell's System.Speech: Loquendo's
//! Roberto when Windows has it, at about 1.5 times its speed, else the
//! default. BACKCORD never installs a voice: Windows' voices are for every
//! program of the PC, so their files must be where only an administrator
//! writes.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// How loud Voice Narrator speaks over people talking in the call: 32 of
/// 100, about 10 dB under its usual 100.
const OVER_TALK: u8 = 32;

/// The most sentences that wait their turn. Each takes seconds to say, and
/// in a busy call they'd pile up and be told minutes late.
const MOST_WAITING: usize = 3;

struct Sentence {
    text: String,
    volume: u8,
    /// Of who joined or left the call: nothing to say once it's left.
    of_call: bool,
}

/// The sentences waiting, and whether a thread says them.
struct Queue {
    waiting: VecDeque<Sentence>,
    saying: bool,
}

impl Queue {
    const fn new() -> Self {
        Self {
            waiting: VecDeque::new(),
            saying: false,
        }
    }

    /// Puts `sentence` last, the oldest past [`MOST_WAITING`] left out;
    /// whether a thread is to be started to say it.
    fn push(&mut self, sentence: Sentence) -> bool {
        self.waiting.push_back(sentence);
        while self.waiting.len() > MOST_WAITING {
            self.waiting.pop_front();
        }
        !std::mem::replace(&mut self.saying, true)
    }

    /// The next to say; with none, the thread that asks ends.
    fn take_next(&mut self) -> Option<Sentence> {
        let next = self.waiting.pop_front();
        self.saying = next.is_some();
        next
    }

    /// Leaves out what waits of the call.
    fn leave_call(&mut self) {
        self.waiting.retain(|sentence| !sentence.of_call);
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says `sentence` aloud, after what's being said; nothing off Windows.
/// With `talked_over`, someone in the call is speaking: it's quieter.
pub fn say(sentence: String, talked_over: bool) {
    enqueue(sentence, talked_over, false);
}

/// As [`say`], of who joined or left the call: what still waits as it's left
/// is never said.
pub(crate) fn say_of_call(sentence: String, talked_over: bool) {
    enqueue(sentence, talked_over, true);
}

/// The call was left, or another taken: who came and went in it is no news
/// any more.
pub(crate) fn leave_call() {
    queue().leave_call();
}

fn enqueue(text: String, talked_over: bool, of_call: bool) {
    if !cfg!(windows) {
        return;
    }
    let volume = if talked_over { OVER_TALK } else { 100 };
    let starts = queue().push(Sentence {
        text,
        volume,
        of_call,
    });
    if !starts {
        return;
    }
    // One thread speaks the sentences in the order they were said, and ends
    // once none wait.
    let spawned = std::thread::Builder::new()
        .name("backcord-narrator".into())
        .spawn(|| {
            loop {
                // Apart, so the queue isn't held while it's said.
                let next = queue().take_next();
                let Some(sentence) = next else {
                    return;
                };
                // Disable All Sounds silences the voice too.
                if !crate::sounds::silenced() {
                    speak(&sentence.text, sentence.volume);
                }
            }
        });
    if let Err(error) = spawned {
        queue().saying = false;
        tracing::warn!(%error, "Voice Narrator couldn't start");
    }
}

#[cfg(not(windows))]
fn speak(_sentence: &str, _volume: u8) {}

/// Says `sentence` at `volume`, waiting until it's said.
#[cfg(windows)]
fn speak(sentence: &str, volume: u8) {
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
    crate::registry::machine_has_32(r"SOFTWARE\Microsoft\Speech\Voices\Tokens\LQRoberto")
}

#[cfg(not(windows))]
fn roberto_registered() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{MOST_WAITING, Queue, Sentence};

    fn sentence(text: &str, of_call: bool) -> Sentence {
        Sentence {
            text: text.to_owned(),
            volume: 100,
            of_call,
        }
    }

    /// In a busy call every join and leave waited its turn, seconds each:
    /// the voice went on telling them long after, the call left too.
    #[test]
    fn only_the_latest_wait_and_none_of_a_call_that_was_left() {
        let mut queue = Queue::new();
        assert!(queue.push(sentence("0", true)), "the first starts it");
        for number in 1..10 {
            assert!(!queue.push(sentence(&number.to_string(), true)));
        }
        assert_eq!(queue.waiting.len(), MOST_WAITING);
        assert_eq!(
            queue.take_next().map(|next| next.text).as_deref(),
            Some("7")
        );
        queue.push(sentence("a message", false));
        queue.leave_call();
        let next = queue.take_next().map(|next| next.text);
        assert_eq!(next.as_deref(), Some("a message"));
        assert!(queue.take_next().is_none());
        assert!(queue.push(sentence("later", false)), "started again");
    }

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
