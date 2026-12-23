//! Discord's data package, the zip "Request all of my data" mails: which
//! DMs and group DMs this account has written in, open or closed, read
//! from its `messages/c<id>/channel.json` files, whatever the folder's name in
//! the account's language.

use std::{io::Read, path::Path};

/// A DM or group DM in a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageDm {
    /// Its channel id.
    pub channel: String,
    /// Who a one-to-one DM is with, by user id, this account among them,
    /// when the package says.
    pub people: Vec<String>,
}

/// The most read of a channel.json, which is a few KB: a zip made to unpack
/// into gigabytes can't fill the memory.
const LARGEST: u64 = 4 * 1024 * 1024;

/// The DM and group DM channels in the package at `path`.
pub fn dm_channels(path: &Path) -> anyhow::Result<Vec<PackageDm>> {
    let file = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let Ok(name) = entry.name() else {
            continue;
        };
        let name = name.replace('\\', "/").to_ascii_lowercase();
        if !is_channel(&name) {
            continue;
        }
        let mut text = String::new();
        if entry.take(LARGEST).read_to_string(&mut text).is_err() {
            continue;
        }
        if let Some(dm) = dm_channel(&text)
            && seen.insert(dm.channel.clone())
        {
            found.push(dm);
        }
    }
    if found.is_empty() && !has_messages(path)? {
        anyhow::bail!("this zip isn't a Discord data package with messages");
    }
    Ok(found)
}

/// Whether a file, by its lowercase path, is a channel's channel.json.
fn is_channel(path: &str) -> bool {
    let Some(folder) = path.strip_suffix("/channel.json") else {
        return false;
    };
    let folder = folder.rsplit('/').next().unwrap_or_default();
    let id = folder.strip_prefix('c').unwrap_or(folder);
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// A channel.json's DM or group DM, if it's one.
fn dm_channel(text: &str) -> Option<PackageDm> {
    let channel: serde_json::Value = serde_json::from_str(text).ok()?;
    let kind = channel["type"]
        .as_u64()
        .or_else(|| match channel["type"].as_str()? {
            "DM" => Some(1),
            "GROUP_DM" => Some(3),
            _ => None,
        })?;
    if kind != 1 && kind != 3 {
        return None;
    }
    let id = channel["id"].as_str()?;
    let people = channel["recipients"]
        .as_array()
        .filter(|_| kind == 1)
        .into_iter()
        .flatten()
        .filter_map(|person| person.as_str().map(str::to_owned))
        .collect();
    let written = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    written.then(|| PackageDm {
        channel: id.to_owned(),
        people,
    })
}

fn has_messages(path: &Path) -> anyhow::Result<bool> {
    let archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    Ok(archive
        .file_names()
        .filter_map(Result::ok)
        .map(|name| name.replace('\\', "/").to_ascii_lowercase())
        .any(|name| name.starts_with("messages/") || is_channel(&name)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_channels_whatever_the_folders_language() {
        assert!(super::is_channel("messages/c123/channel.json"));
        assert!(super::is_channel("messaggi/c123/channel.json"));
        assert!(!super::is_channel("messages/index.json"));
        assert!(!super::is_channel("servers/9/channel.json.bak"));
    }

    #[test]
    fn keeps_dms_and_groups_only() {
        let dm = super::dm_channel(r#"{"id":"123","type":"DM","recipients":["7","8"]}"#).unwrap();
        assert_eq!(dm.channel, "123");
        assert_eq!(dm.people, ["7", "8"]);
        let group = r#"{"id":"124","type":"GROUP_DM","recipients":["7","8"]}"#;
        let group = super::dm_channel(group).unwrap();
        assert_eq!(group.channel, "124");
        assert!(group.people.is_empty(), "their own DMs are others");
        assert_eq!(
            super::dm_channel(r#"{"id":"125","type":0,"guild":{"id":"9"}}"#),
            None
        );
    }
}
