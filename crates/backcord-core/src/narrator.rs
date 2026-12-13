//! Voice Narrator: a Windows voice says who joins and leaves the call, one
//! sentence after another, through PowerShell's System.Speech: Loquendo's
//! Roberto when installed, at about 1.5 times its speed, else the default.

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
    let spoken = std::process::Command::new(powershell_32())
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

/// Windows' 32-bit PowerShell, which sees the 32-bit SAPI voices too, as
/// Loquendo's Roberto is; the usual one without it.
#[cfg(windows)]
pub(crate) fn powershell_32() -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| {
            std::path::PathBuf::from(root).join(r"SysWOW64\WindowsPowerShell\v1.0\powershell.exe")
        })
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "powershell".into())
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

/// What Voice Narrator says of a change in the call: who joined and who
/// left, by name, in Italian, as BACKCORD's user reads it.
pub fn sentences(joined: &[String], left: &[String]) -> Vec<String> {
    let mut said: Vec<String> = joined
        .iter()
        .map(|name| format!("{name} è entrato"))
        .collect();
    said.extend(left.iter().map(|name| format!("{name} è uscito")));
    said
}

/// Loquendo TTS with its voice Roberto (© Loquendo S.p.A.), built into
/// this build of BACKCORD: an archive of its files; empty when it isn't.
static LOQUENDO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/loquendo.zip"));

/// Whether this build carries Loquendo's voice to install.
pub fn loquendo_built_in() -> bool {
    !LOQUENDO.is_empty()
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
    std::process::Command::new("reg")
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

/// Installs the built-in Loquendo voice in the background when Windows
/// doesn't have Roberto yet: once, unless `again` (the narrator just turned
/// on), so a refused administrator prompt isn't asked at every start.
pub fn ensure_loquendo(root: std::path::PathBuf, again: bool) {
    if !loquendo_built_in() {
        return;
    }
    std::thread::spawn(move || {
        if roberto_installed() {
            return;
        }
        let asked = root.join("loquendo").join(".asked");
        if asked.exists() && !again {
            return;
        }
        if let Some(folder) = asked.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(&asked, []);
        match install_loquendo(&root) {
            Ok(()) => tracing::info!("Loquendo's voice is installed"),
            Err(error) => tracing::warn!(%error, "could not install Loquendo's voice"),
        }
    });
}

/// Installs the built-in Loquendo voice: its files in `root`'s
/// `loquendo` folder, and Windows told of it as its own installer does,
/// once Windows' administrator prompt is allowed.
pub fn install_loquendo(root: &std::path::Path) -> Result<(), String> {
    if !loquendo_built_in() {
        return Err("This build doesn't carry Loquendo's voice.".to_owned());
    }
    let folder = root.join("loquendo");
    let license = unpack(&folder)?;
    let registry = registry_file(&folder, &license);
    let path = std::env::temp_dir().join("backcord-loquendo.reg");
    // A .reg file is UTF-16, little end first, after its mark.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(registry.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    let done = register(&path);
    let _ = std::fs::remove_file(&path);
    ROBERTO.store(0, std::sync::atomic::Ordering::Relaxed);
    done
}

/// The archive's files in `folder`, and its license's values.
fn unpack(folder: &std::path::Path) -> Result<Vec<(String, String)>, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(LOQUENDO)).map_err(|error| error.to_string())?;
    let mut license = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_dir() {
            continue;
        }
        // Windows' own archiver writes its paths with backslashes.
        let name = entry
            .name()
            .map_err(|error| error.to_string())?
            .replace('\\', "/");
        let parts: Vec<&str> = name.split('/').filter(|part| !part.is_empty()).collect();
        if parts.iter().any(|part| *part == ".." || part.contains(':')) {
            continue;
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|error| error.to_string())?;
        if parts == ["license.ini"] {
            license = String::from_utf8_lossy(&bytes)
                .lines()
                .filter_map(|line| line.trim_start_matches('\u{feff}').split_once('='))
                .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
                .collect();
            continue;
        }
        let path = parts
            .iter()
            .fold(folder.to_path_buf(), |path, part| path.join(part));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    }
    Ok(license)
}

/// What Loquendo's installer writes to the registry, for its files in
/// `folder`, as a .reg file's text.
fn registry_file(folder: &std::path::Path, license: &[(String, String)]) -> String {
    let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
    let mut place = folder.display().to_string();
    if !place.ends_with('\\') {
        place.push('\\');
    }
    let place = quoted(&place);
    let engine = "{93443cf0-90b5-4167-a60a-fe80045086a9}";
    let token = r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\Tokens\LQRoberto";
    let class = format!(r"HKEY_LOCAL_MACHINE\SOFTWARE\Classes\CLSID\{engine}");
    let ltts = r"HKEY_LOCAL_MACHINE\SOFTWARE\Loquendo\LTTS";
    let session = |key: &str| {
        format!(
            "[{ltts}\\{key}]\r\n\"DataPath\"=\"{place}\"\r\n\"LoadingMode\"=\"Disk\"\r\n\"LogFile\"=\"NUL\"\r\n\"TraceFile\"=\"NUL\"\r\n\r\n"
        )
    };
    let mut text = vec![String::from("Windows Registry Editor Version 5.00\r\n\r\n")];
    text.push(format!(
        "[{token}]\r\n@=\"Roberto\"\r\n\"CLSID\"=\"{engine}\"\r\n\"410\"=\"Loquendo Roberto\"\r\n\"409\"=\"Loquendo Roberto\"\r\n\"VoiceName\"=\"Roberto\"\r\n\"VoicePath\"=\"{place}\"\r\n\r\n"
    ));
    text.push(format!(
        "[{token}\\Attributes]\r\n\"Age\"=\"Adult\"\r\n\"Gender\"=\"Male\"\r\n\"Language\"=\"410\"\r\n\"Name\"=\"Roberto\"\r\n\"Vendor\"=\"Loquendo\"\r\n\r\n"
    ));
    text.push(format!("[{class}]\r\n@=\"TTSEngine Class\"\r\n\r\n"));
    text.push(format!(
        "[{class}\\InprocServer32]\r\n@=\"{place}loqsapi5.dll\"\r\n\"ThreadingModel\"=\"Both\"\r\n\r\n"
    ));
    text.push(format!(
        "[{class}\\ProgID]\r\n@=\"Loqsapi5.TTSEngine.1\"\r\n\r\n"
    ));
    text.push(format!(
        "[{class}\\TypeLib]\r\n@=\"{{861A2D42-845D-4232-BAE1-7E40BCC97B34}}\"\r\n\r\n"
    ));
    text.push(format!(
        "[{class}\\VersionIndependentProgID]\r\n@=\"Loqsapi5.TTSEngine\"\r\n\r\n"
    ));
    text.push(session("default.session"));
    text.push(session("LoqSapi5"));
    text.push(format!("[{ltts}\\LicenseCode]\r\n"));
    for (key, value) in license {
        text.push(format!("\"{}\"=\"{}\"\r\n", quoted(key), quoted(value)));
    }
    text.push("\r\n".to_owned());
    text.concat()
}

/// Imports the .reg file at `path` into the registry's 32-bit view, as
/// administrator: Windows asks first.
#[cfg(windows)]
fn register(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let status = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$p = Start-Process -FilePath reg.exe -ArgumentList @('import', ('\"' + $env:BACKCORD_REG + '\"'), '/reg:32') -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode",
        ])
        .env("BACKCORD_REG", path)
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Windows didn't let BACKCORD install the voice.".to_owned())
    }
}

#[cfg(not(windows))]
fn register(_path: &std::path::Path) -> Result<(), String> {
    Err("Loquendo's voice installs on Windows only.".to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_the_registry_for_the_folder() {
        let text = super::registry_file(
            std::path::Path::new(r"C:\Data\loquendo"),
            &[("Code".to_owned(), "AB".to_owned())],
        );
        assert!(text.contains(r#""VoicePath"="C:\\Data\\loquendo\\""#));
        assert!(text.contains(r#"@="C:\\Data\\loquendo\\loqsapi5.dll""#));
        assert!(text.contains(r#""Code"="AB""#));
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
        assert_eq!(
            super::sentences(&["Ada".into()], &["Bob".into()]),
            vec!["Ada è entrato", "Bob è uscito"]
        );
    }
}
