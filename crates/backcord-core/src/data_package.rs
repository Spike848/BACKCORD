//! Discord's data package, the zip "Request all of my data" mails: which
//! DMs and group DMs this account has written in, open or closed, read
//! from its `messages/c<id>/channel.json` files.

use std::{io::Read, path::Path};

/// The ids of the DM and group DM channels in the package at `path`.
pub fn dm_channels(path: &Path) -> anyhow::Result<Vec<String>> {
    let file = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Ok(name) = entry.name() else {
            continue;
        };
        let name = name.replace('\\', "/").to_ascii_lowercase();
        if !(name.starts_with("messages/") && name.ends_with("/channel.json")) {
            continue;
        }
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_err() {
            continue;
        }
        if let Some(id) = dm_channel(&text)
            && seen.insert(id.clone())
        {
            found.push(id);
        }
    }
    if found.is_empty() && !has_messages(path)? {
        anyhow::bail!("this zip isn't a Discord data package with messages");
    }
    Ok(found)
}

/// A channel.json's id, if it's a DM's or a group DM's.
fn dm_channel(text: &str) -> Option<String> {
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
    id.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| id.to_owned())
}

fn has_messages(path: &Path) -> anyhow::Result<bool> {
    let archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    Ok(archive
        .file_names()
        .any(|name| name.is_ok_and(|name| name.to_ascii_lowercase().starts_with("messages/"))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_dms_and_groups_only() {
        assert_eq!(
            super::dm_channel(r#"{"id":"123","type":1}"#).as_deref(),
            Some("123")
        );
        assert_eq!(
            super::dm_channel(r#"{"id":"124","type":"GROUP_DM"}"#).as_deref(),
            Some("124")
        );
        assert_eq!(
            super::dm_channel(r#"{"id":"125","type":0,"guild":{"id":"9"}}"#),
            None
        );
    }
}
