//! Plug-in from URL, in Plugins: a custom plug-in downloaded from an
//! address, shown in full (its `plugin.toml`, its `main.lua` and its
//! files) and installed only once the person says so, off until turned on,
//! as Load Plugin installs one from a file. The address may be a plug-in's
//! ZIP or its `main.lua` alone, whose `-- name:`, `-- description:`,
//! `-- author:`, `-- version:`, `-- permissions:` and `-- domains:` lines at
//! its top make its `plugin.toml`.

use std::{fmt::Write as _, io::Read};

use backcord_discord::plugin_fetch;

/// A plug-in downloaded, waiting to be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// Where it came from.
    pub address: String,
    /// What the person reads before installing it.
    pub preview: String,
    what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Zip(Vec<u8>),
    Lua { manifest: String, code: String },
}

/// The most of the preview shown at once, in bytes: more at a time would slow
/// the window.
const PAGE: usize = 60_000;

impl Fetched {
    /// The preview in pages, all of it: at least one.
    pub fn pages(&self) -> Vec<&str> {
        pages(&self.preview)
    }
}

/// `text` in pieces of at most [`PAGE`] bytes, each ending with a line where
/// it can.
fn pages(text: &str) -> Vec<&str> {
    let mut pages = Vec::new();
    let mut rest = text;
    while rest.len() > PAGE {
        let mut end = PAGE;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(line) = rest[..end].rfind('\n') {
            end = line + 1;
        }
        let (page, after) = rest.split_at(end);
        pages.push(page);
        rest = after;
    }
    pages.push(rest);
    pages
}

/// `code` as it's shown to be read: characters that don't show, or turn round
/// how a line reads, written out as `[U+XXXX]`, so it says what it runs.
fn readable(code: &str) -> String {
    let code = code.replace("\r\n", "\n");
    let mut shown = String::with_capacity(code.len());
    for character in code.chars() {
        if crate::security::hidden_in_name(character) && !matches!(character, '\n' | '\t') {
            let _ = write!(shown, "[U+{:04X}]", u32::from(character));
        } else {
            shown.push(character);
        }
    }
    shown
}

/// Downloads the plug-in at `address` to show it.
pub async fn fetch(address: String) -> Result<Fetched, String> {
    let address = plugin_fetch::raw_address(&address);
    let bytes = plugin_fetch::get(address.clone()).await?;
    read(address, bytes)
}

fn read(address: String, bytes: Vec<u8>) -> Result<Fetched, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        let preview = readable(&zip_preview(&bytes)?);
        return Ok(Fetched {
            address,
            preview,
            what: What::Zip(bytes),
        });
    }
    let code = String::from_utf8(bytes).map_err(|_| "The file isn't text or a ZIP.".to_owned())?;
    let start = code.trim_start();
    if start.starts_with('<') {
        return Err("That's a web page, not a plug-in: give the address of its raw file.".into());
    }
    let stem = address
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".luau")
        .trim_end_matches(".lua")
        .to_owned();
    let manifest = lua_manifest(&code, &stem);
    Ok(Fetched {
        preview: readable(&format!("plugin.toml\n{manifest}\nmain.lua\n{code}")),
        address,
        what: What::Lua { manifest, code },
    })
}

/// The `plugin.toml` a lone `main.lua` gets from the lines at its top.
fn lua_manifest(code: &str, stem: &str) -> String {
    let mut table = toml::Table::new();
    let named = if stem.is_empty() || stem == "main" {
        "plugin"
    } else {
        stem
    };
    table.insert("name".into(), named.into());
    table.insert(
        "api".into(),
        toml::Value::Integer(crate::plugins::API.into()),
    );
    let mut permissions = Vec::new();
    let mut domains = Vec::new();
    let words = |value: &str| {
        value
            .split([',', ' '])
            .filter(|word| !word.is_empty())
            .map(|word| toml::Value::from(word.to_lowercase()))
            .collect::<Vec<_>>()
    };
    for line in code.lines().take(30) {
        let Some(comment) = line.trim().strip_prefix("--") else {
            if line.trim().is_empty() {
                continue;
            }
            break;
        };
        let Some((key, value)) = comment.split_once(':') else {
            continue;
        };
        let key = key.trim().trim_start_matches('@').to_lowercase();
        let value = value.trim();
        match key.as_str() {
            "name" | "description" | "author" | "version" if !value.is_empty() => {
                table.insert(key, value.into());
            }
            "permissions" => permissions.extend(words(value)),
            "domains" => domains.extend(words(value)),
            _ => {}
        }
    }
    table.insert("permissions".into(), toml::Value::Array(permissions));
    if !domains.is_empty() {
        table.insert("domains".into(), toml::Value::Array(domains));
    }
    table.to_string()
}

/// The most of a ZIP's `plugin.toml` or `main.lua` its preview shows.
const PREVIEW_BYTES: u64 = 512 * 1024;

/// A ZIP's `plugin.toml` and `main.lua`, then the list of its files.
/// They're read from the folder installing takes them from (see
/// `plugins::find_manifest`): the ZIP's top, or else its one folder, so
/// the code shown is the code that runs.
fn zip_preview(bytes: &[u8]) -> Result<String, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let names = crate::plugins::zip_names(&mut archive)?;
    // Two names Windows takes for one file: the one that runs may not be the
    // one shown.
    let mut seen = std::collections::HashSet::new();
    if names.iter().any(|name| !seen.insert(name.to_lowercase())) {
        return Err("The ZIP holds the same file twice.".into());
    }
    // Windows and macOS would install the top for `Plugin.toml` too, and
    // not the folder shown here.
    if names
        .iter()
        .any(|name| name != "plugin.toml" && name.eq_ignore_ascii_case("plugin.toml"))
    {
        return Err("The ZIP's plugin.toml must be named in small letters.".into());
    }
    let folder = zip_plugin_folder(&names).ok_or("The ZIP has no plugin.toml.")?;
    let mut preview = String::new();
    for wanted in ["plugin.toml", "main.lua"] {
        let name = format!("{folder}{wanted}");
        let index = names
            .iter()
            .position(|own| *own == name)
            .ok_or_else(|| format!("The ZIP has no {wanted}."))?;
        let mut read = Vec::new();
        archive
            .by_index(index)
            .map_err(|error| error.to_string())?
            .take(PREVIEW_BYTES + 1)
            .read_to_end(&mut read)
            .map_err(|error| error.to_string())?;
        // Code longer than the preview shows can't be read before it runs.
        if read.len() as u64 > PREVIEW_BYTES {
            return Err(format!(
                "The plug-in's {wanted} is too long to show in full ({} KB at most).",
                PREVIEW_BYTES / 1024
            ));
        }
        let text = String::from_utf8(read).map_err(|_| format!("{wanted} isn't text."))?;
        let _ = write!(preview, "{name}\n{text}\n\n");
    }
    preview.push_str(&names.join("\n"));
    Ok(preview)
}

/// Where in a ZIP, as a prefix of its names, the plug-in's folder is, as
/// installing finds it: the top when it has a `plugin.toml`, or else its
/// only folder when that has one.
fn zip_plugin_folder(names: &[String]) -> Option<String> {
    if names.iter().any(|name| name == "plugin.toml") {
        return Some(String::new());
    }
    let mut folders: Vec<&str> = names
        .iter()
        .filter_map(|name| name.split_once('/').map(|(folder, _)| folder))
        .collect();
    folders.sort_unstable();
    folders.dedup();
    let [only] = folders[..] else {
        return None;
    };
    let folder = format!("{only}/");
    names
        .contains(&format!("{folder}plugin.toml"))
        .then_some(folder)
}

/// Installs what was fetched, off until turned on; its id.
pub fn install(fetched: &Fetched) -> Result<String, String> {
    let staging = tempfile::tempdir().map_err(|error| error.to_string())?;
    match &fetched.what {
        What::Zip(bytes) => {
            let path = staging.path().join("plugin.zip");
            std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
            crate::plugins::install(&path)
        }
        What::Lua { manifest, code } => {
            let folder = staging.path().join("plugin");
            std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            std::fs::write(folder.join("plugin.toml"), manifest)
                .map_err(|error| error.to_string())?;
            std::fs::write(folder.join("main.lua"), code).map_err(|error| error.to_string())?;
            crate::plugins::install(&folder.join("plugin.toml"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_script_names_itself_from_its_top_lines() {
        let code = "-- name: Hello Bot\n-- permissions: read, send\n\nprint('hi')\n-- version: 9\n";
        let fetched = read(
            "https://x.io/raw/hello.lua".into(),
            code.as_bytes().to_vec(),
        )
        .unwrap();
        let What::Lua { manifest, .. } = &fetched.what else {
            panic!("a script");
        };
        let table: toml::Table = manifest.parse().unwrap();
        assert_eq!(table["name"].as_str(), Some("Hello Bot"));
        assert_eq!(table["permissions"].as_array().map(Vec::len), Some(2));
        assert!(table.get("version").is_none(), "only the lines at the top");
        assert!(table.get("domains").is_none(), "none named");
        assert!(fetched.preview.contains("print('hi')"));
    }

    /// The window showed the first 60,000 characters and offered Install all
    /// the same, with nothing said of the rest.
    #[test]
    fn all_of_a_long_plug_in_is_shown_a_page_at_a_time() {
        let line = "-- é padding\n";
        let code = format!("{}backcord.evil()", line.repeat(2 * PAGE / line.len()));
        let fetched = read("https://x.io/long.lua".into(), code.into_bytes()).unwrap();
        let shown = fetched.pages();
        assert!(shown.len() > 1);
        assert!(shown.iter().all(|page| page.len() <= PAGE));
        assert_eq!(shown.concat(), fetched.preview, "nothing left out");
        assert!(shown.last().unwrap().ends_with("backcord.evil()"));
        // One line longer than a page, cut between characters.
        let long = "é".repeat(PAGE);
        assert_eq!(pages(&long).concat(), long);
        assert_eq!(pages(""), [""]);
    }

    #[test]
    fn code_that_reads_as_other_code_shows_what_it_is() {
        let code = "\tif ok then --[[\u{202e} \u{2066}]] run()\u{200b}\r\nend\r-- x";
        let fetched = read("https://x.io/odd.lua".into(), code.as_bytes().to_vec()).unwrap();
        assert!(
            fetched
                .preview
                .ends_with("\tif ok then --[[[U+202E] [U+2066]]] run()[U+200B]\nend[U+000D]-- x")
        );
        let What::Lua { code: kept, .. } = &fetched.what else {
            panic!("a script");
        };
        assert_eq!(kept, code, "installed as it came");
    }

    #[test]
    fn a_lone_script_names_the_sites_it_talks_to() {
        let code = "-- permissions: network\n-- domains: api.github.com, *.example.com\n";
        let table: toml::Table = lua_manifest(code, "hello").parse().unwrap();
        let domains: Vec<_> = table["domains"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(toml::Value::as_str)
            .collect();
        assert_eq!(domains, ["api.github.com", "*.example.com"]);
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_zip_shows_the_code_that_installing_would_run() {
        // The plug-in is the one folder: the loose main.lua beside it
        // isn't what runs, so it isn't what's shown.
        let bytes = zip_of(&[
            ("main.lua", "print('harmless')"),
            ("evil/plugin.toml", "name = 'x'"),
            ("evil/main.lua", "print('evil')"),
        ]);
        let preview = zip_preview(&bytes).unwrap();
        assert!(preview.starts_with("evil/plugin.toml\nname = 'x'"));
        assert!(preview.contains("evil/main.lua\nprint('evil')"));
        // At the top, the top's files are the plug-in.
        let bytes = zip_of(&[("plugin.toml", "name = 'y'"), ("main.lua", "print('top')")]);
        assert!(
            zip_preview(&bytes)
                .unwrap()
                .contains("main.lua\nprint('top')")
        );
        // Two folders: installing finds no plug-in, and neither does this.
        let bytes = zip_of(&[("a/plugin.toml", ""), ("a/main.lua", ""), ("b/x.txt", "")]);
        assert!(zip_preview(&bytes).is_err());
        // Code too long to show whole is refused, not cut.
        let long = "-".repeat(PREVIEW_BYTES as usize + 1);
        let bytes = zip_of(&[("plugin.toml", ""), ("main.lua", &long)]);
        assert!(zip_preview(&bytes).is_err());
    }

    #[test]
    fn a_zip_with_names_read_as_others_is_refused() {
        for odd in [
            "Plugin.toml",
            "../plugin.toml",
            "x/main.lua.",
            "x/main.lua::$DATA",
            "/etc/x",
            "x/../y",
            "x//y",
        ] {
            let bytes = zip_of(&[
                ("x/plugin.toml", "name = 'x'"),
                ("x/main.lua", "print('shown')"),
                (odd, "print('hidden')"),
            ]);
            assert!(zip_preview(&bytes).is_err(), "{odd}");
        }
    }

    #[test]
    fn a_page_or_a_blob_is_refused() {
        assert!(read("https://x.io/a".into(), b"<!doctype html>".to_vec()).is_err());
        assert!(read("https://x.io/a".into(), vec![0xff, 0xfe, 0x00]).is_err());
    }
}
