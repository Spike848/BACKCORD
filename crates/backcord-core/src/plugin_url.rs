//! Plug-in from URL, in Plugins: a custom plug-in downloaded from an
//! address, shown in full (its `plugin.toml`, its `main.lua` and its
//! files) and installed only once the person says so, off until turned on,
//! as Load Plugin installs one from a file. The address may be a plug-in's
//! ZIP or its `main.lua` alone, whose `-- name:`, `-- description:`,
//! `-- author:`, `-- version:` and `-- permissions:` lines at its top make
//! its `plugin.toml`.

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

/// Downloads the plug-in at `address` to show it.
pub async fn fetch(address: String) -> Result<Fetched, String> {
    let address = plugin_fetch::raw_address(&address);
    let bytes = plugin_fetch::get(address.clone()).await?;
    read(address, bytes)
}

fn read(address: String, bytes: Vec<u8>) -> Result<Fetched, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        let preview = zip_preview(&bytes)?;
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
        preview: format!("plugin.toml\n{manifest}\nmain.lua\n{code}"),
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
            "permissions" => permissions.extend(
                value
                    .split([',', ' '])
                    .map(str::trim)
                    .filter(|word| !word.is_empty())
                    .map(|word| toml::Value::from(word.to_lowercase())),
            ),
            _ => {}
        }
    }
    table.insert("permissions".into(), toml::Value::Array(permissions));
    table.to_string()
}

/// A ZIP's `plugin.toml` and `main.lua`, then the list of its files.
fn zip_preview(bytes: &[u8]) -> Result<String, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.into_owned()))
        .collect();
    let mut preview = String::new();
    for wanted in ["plugin.toml", "main.lua"] {
        let Some(name) = names
            .iter()
            .filter(|name| {
                name.rsplit('/').next() == Some(wanted) && name.matches('/').count() <= 1
            })
            .min_by_key(|name| name.len())
        else {
            return Err(format!("The ZIP has no {wanted}."));
        };
        let mut text = String::new();
        archive
            .by_name(name)
            .map_err(|error| error.to_string())?
            .take(512 * 1024)
            .read_to_string(&mut text)
            .map_err(|error| error.to_string())?;
        let _ = write!(preview, "{name}\n{text}\n\n");
    }
    preview.push_str(&names.join("\n"));
    Ok(preview)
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
        assert!(fetched.preview.contains("print('hi')"));
    }

    #[test]
    fn a_page_or_a_blob_is_refused() {
        assert!(read("https://x.io/a".into(), b"<!doctype html>".to_vec()).is_err());
        assert!(read("https://x.io/a".into(), vec![0xff, 0xfe, 0x00]).is_err());
    }
}
