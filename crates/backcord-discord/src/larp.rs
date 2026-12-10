//! LarpCord: the name, username, avatar and decoration this computer shows
//! for one of its own accounts, in place of the real ones, wherever
//! BACKCORD draws that account: its messages, the member list, calls and
//! the account's card. The window chooses them (`backcord-iced`'s
//! `larpcord.rs`) and hands them here; they're kept in its `layout.json`,
//! and nothing of them is ever sent to Discord.

#[cfg(not(test))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    collections::HashMap,
    sync::{PoisonError, RwLock},
};

/// What one account shows in place of its own: each part left out shows
/// the real one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub name: Option<String>,
    pub username: Option<String>,
    /// An `https://` link, or a picture file on this computer as
    /// `file://` and its path.
    pub avatar: Option<String>,
    /// The SKU of the avatar decoration worn.
    pub decoration: Option<u64>,
}

/// A look as it's lent: its texts leaked once, so lookups can lend them
/// for as long as the names they stand in for, as `local_names` does.
#[derive(Clone, Copy)]
struct Kept {
    name: Option<&'static str>,
    username: Option<&'static str>,
    avatar: Option<&'static str>,
    decoration: Option<u64>,
}

/// The looks, by user id, and the pictures they and the open panel show,
/// which BACKCORD may download from wherever they are.
#[derive(Default)]
struct Looks {
    by_user: HashMap<u64, (Look, Kept)>,
    pictures: Vec<String>,
}

static LOOKS: RwLock<Option<Looks>> = RwLock::new(None);
/// Counts the changes to what the looks show, which
/// [`crate::message::Names::version`] adds in.
#[cfg(not(test))]
static GENERATION: AtomicU64 = AtomicU64::new(0);

// Each test counts its own, so one test's changes don't show in another's
// [`crate::message::Names::version`].
#[cfg(test)]
thread_local! {
    static GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(not(test))]
fn changed() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
fn changed() {
    GENERATION.with(|count| count.set(count.get() + 1));
}

/// A text kept for as long as the process: the one kept before when it
/// reads the same, so saving again leaks nothing new.
fn leaked(text: Option<&str>, before: Option<&'static str>) -> Option<&'static str> {
    let text = text.map(str::trim).filter(|text| !text.is_empty())?;
    match before {
        Some(before) if before == text => Some(before),
        _ => Some(Box::leak(text.to_owned().into_boxed_str())),
    }
}

/// Shows each account by its look, `(user id, look)`, in place of its own;
/// those left out show as they are.
pub fn set(looks: Vec<(String, Look)>) {
    let mut kept = LOOKS.write().unwrap_or_else(PoisonError::into_inner);
    let kept = kept.get_or_insert_with(Looks::default);
    let mut by_user = HashMap::new();
    for (user, look) in looks {
        let Ok(id) = user.parse::<u64>() else {
            continue;
        };
        let before = kept.by_user.get(&id).map(|(_, kept)| *kept);
        let lent = Kept {
            name: leaked(look.name.as_deref(), before.and_then(|kept| kept.name)),
            username: leaked(
                look.username.as_deref(),
                before.and_then(|kept| kept.username),
            ),
            avatar: leaked(
                look.avatar
                    .as_deref()
                    .filter(|link| picture_link(link).is_some()),
                before.and_then(|kept| kept.avatar),
            ),
            decoration: look.decoration,
        };
        by_user.insert(id, (look, lent));
    }
    let changed = by_user.len() != kept.by_user.len()
        || by_user
            .iter()
            .any(|(id, (look, _))| kept.by_user.get(id).map(|(was, _)| was) != Some(look));
    kept.by_user = by_user;
    if changed {
        self::changed();
    }
}

/// The pictures the window shows for LarpCord beyond the looks' avatars:
/// banners, and those its panel previews before they're saved.
pub fn set_pictures(pictures: Vec<String>) {
    let mut kept = LOOKS.write().unwrap_or_else(PoisonError::into_inner);
    kept.get_or_insert_with(Looks::default).pictures = pictures
        .into_iter()
        .filter(|link| picture_link(link).is_some())
        .collect();
}

fn kept(user: u64) -> Option<Kept> {
    LOOKS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .by_user
        .get(&user)
        .map(|(_, kept)| *kept)
}

/// How many times what the looks show changed.
#[cfg(not(test))]
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// How many times what the looks show changed.
#[cfg(test)]
pub fn generation() -> u64 {
    GENERATION.with(std::cell::Cell::get)
}

/// The name the user with this id shows with, if LarpCord gives one.
pub fn name(user: u64) -> Option<&'static str> {
    kept(user)?.name
}

/// The username the user with this id shows with, if LarpCord gives one.
pub fn username(user: u64) -> Option<&'static str> {
    kept(user)?.username
}

/// The avatar's address the user with this id shows with, if any.
pub fn avatar(user: &str) -> Option<String> {
    kept(user.parse().ok()?)?.avatar.map(str::to_owned)
}

/// The decoration the user with this id wears here, if LarpCord gives one.
pub fn decoration(user: u64) -> Option<u64> {
    kept(user)?.decoration
}

/// A picture's address as LarpCord takes it: an `https://` link with no
/// spaces, or `file://` and the path of a picture file.
pub fn picture_link(text: &str) -> Option<&str> {
    let text = text.trim();
    if let Some(path) = text.strip_prefix(crate::localedit::FILE) {
        let kind = std::path::Path::new(path)
            .extension()?
            .to_str()?
            .to_lowercase();
        return crate::localedit::PICTURES
            .contains(&kind.as_str())
            .then_some(text);
    }
    (text.starts_with("https://") && text.len() > 8 && !text.contains(char::is_whitespace))
        .then_some(text)
}

/// Whether `url` is a picture LarpCord shows: chosen on this computer, so
/// BACKCORD may download it from wherever it is. Nothing is sent with it.
pub fn picture_allowed(url: &str) -> bool {
    let kept = LOOKS.read().unwrap_or_else(PoisonError::into_inner);
    kept.as_ref().is_some_and(|kept| {
        kept.pictures.iter().any(|link| link == url)
            || kept
                .by_user
                .values()
                .any(|(_, lent)| lent.avatar == Some(url))
    })
}

/// The file a `file://` address names, when LarpCord shows that picture:
/// nothing else on this computer is read for an address.
pub fn local_file(address: &str) -> Option<std::path::PathBuf> {
    let path = address.strip_prefix(crate::localedit::FILE)?;
    (picture_link(address).is_some() && picture_allowed(address))
        .then(|| std::path::PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_shows_for_its_account_alone_until_taken_away() {
        let before = generation();
        set(vec![(
            "4242".into(),
            Look {
                name: Some(" Fake Me ".into()),
                username: Some("fake_me".into()),
                avatar: Some("https://example.com/me.png".into()),
                decoration: Some(7),
            },
        )]);
        assert_ne!(generation(), before, "what shows changed");
        assert_eq!(name(4242), Some("Fake Me"));
        assert_eq!(username(4242), Some("fake_me"));
        assert_eq!(
            avatar("4242").as_deref(),
            Some("https://example.com/me.png")
        );
        assert_eq!(decoration(4242), Some(7));
        assert_eq!(name(4243), None, "others show as they are");
        assert!(picture_allowed("https://example.com/me.png"));
        assert!(!picture_allowed("https://example.com/other.png"));
        set(Vec::new());
        assert_eq!(name(4242), None);
        assert!(!picture_allowed("https://example.com/me.png"));
    }

    #[test]
    fn only_https_links_and_picture_files_are_taken() {
        assert!(picture_link("https://example.com/a.gif").is_some());
        assert!(picture_link("http://example.com/a.gif").is_none());
        assert!(picture_link("https://example.com/a b.gif").is_none());
        assert!(picture_link("file:///home/me/a.png").is_some());
        assert!(picture_link("file:///etc/passwd").is_none());
        assert_eq!(local_file("file:///etc/passwd"), None);
    }
}
