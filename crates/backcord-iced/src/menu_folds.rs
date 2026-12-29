//! Context menus' folded sections: a long menu (more than [`FLAT`] rows)
//! keeps its most used rows on top and its destructive one at its foot,
//! and puts the rest under headers (Notifications, Server, Moderation,
//! More…) that unfold in place, their rows indented under them, with a
//! click, Enter or Right, and fold again with a click, Enter or Left. A
//! section of one row shows that row instead; a section with none isn't
//! there. Which sections were open is kept for the session, per kind of
//! menu (`Window::menu_open`), and a menu opens with them open again.
//!
//! A row's section follows from what it does ([`fold_of`]), so rows a menu
//! gains while open (a link's, a picture's, the apps' commands) go into
//! theirs as the menu folds again ([`refold`]).

use std::collections::{BTreeMap, HashSet};

use backcord_core::application::MenuChoice;

use crate::{
    app::App,
    controls::Check,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
};

/// A menu with this many rows or fewer stays as it is: a message's
/// with View Raw, on from the start, among its usual rows.
pub const FLAT: usize = 8;

/// Where a row goes: on top, in a section, or at the foot. Sections show
/// in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fold {
    Top,
    Notifications,
    Manage,
    Server,
    Social,
    Voice,
    Message,
    Media,
    Link,
    Apps,
    Moderation,
    Copy,
    More,
    Bottom,
}

impl Fold {
    /// Its header's words, icon and the name it's kept by.
    fn header(self) -> (&'static str, Icon, &'static str) {
        match self {
            Fold::Notifications => ("Notifications", Icon::Bell, "notifications"),
            Fold::Manage => ("Manage", Icon::Settings, "manage"),
            Fold::Server => ("Server", Icon::Settings, "server"),
            Fold::Social => ("Friends", Icon::Users, "social"),
            Fold::Voice => ("Voice", Icon::Mic, "voice"),
            Fold::Message => ("Message", Icon::MessageCircle, "message"),
            Fold::Media => ("Media", Icon::Media, "media"),
            Fold::Link => ("Link", Icon::Link, "link"),
            Fold::Apps => ("Apps", Icon::Slash, "apps"),
            Fold::Moderation => ("Moderation", Icon::Lock, "moderation"),
            Fold::Copy => ("Copy", Icon::Copy, "copy"),
            Fold::Top | Fold::More | Fold::Bottom => ("More", Icon::Ellipsis, "more"),
        }
    }
}

/// The section of a place's or someone's choice, in a menu of `kind`.
fn choice_fold(choice: MenuChoice, kind: &str) -> Fold {
    use MenuChoice as C;
    match choice {
        C::OpenInNewTab
        | C::OpenInNewWindow
        | C::OpenBeside
        | C::MarkRead
        | C::Invite
        | C::JoinVoice
        | C::JoinQuietly
        | C::OpenChat
        | C::Profile
        | C::Message
        | C::Mention
        | C::Call
        | C::AddFriend
        | C::AcceptFriend
        | C::CancelFriendRequest
        | C::Pin
        | C::Unpin
        | C::JoinThread
        | C::ChannelsRoles
        | C::CollapseAllCategories
        | C::CloseAllFolders => Fold::Top,
        C::Mute
        | C::Unmute
        | C::ChannelMute
        | C::ChannelNotifications
        | C::MuteServer
        | C::UnmuteServer
        | C::ServerNotifications
        | C::ShowAllChannels
        | C::HideMuted
        | C::PrivacySettings => Fold::Notifications,
        C::ServerSettings | C::EditServerProfile | C::CreateChannel | C::CreateCategory
            if kind == "server" =>
        {
            Fold::Server
        }
        C::ServerSettings
        | C::EditServerProfile
        | C::CreateChannel
        | C::CreateCategory
        | C::EditChannel
        | C::DuplicateChannel
        | C::SetChannelStatus
        | C::PinChannel
        | C::UnpinChannel
        | C::AddToChannelList
        | C::RemoveFromChannelList
        | C::UnfollowCategory
        | C::EditGroup
        | C::NewDmFolder
        | C::RemoveFromDmFolder
        | C::RenameDmFolder
        | C::DeleteDmFolder
        | C::FolderColour
        | C::ServerNickname
        | C::Roles
        | C::CloseThread(_)
        | C::OpenThread(_)
        | C::LockThread(_)
        | C::UnlockThread(_) => Fold::Manage,
        C::InviteToServer
        | C::AddToGroup
        | C::AddNote
        | C::AddNickname
        | C::EditNickname
        | C::Unfriend
        | C::Ignore
        | C::Unignore
        | C::Block
        | C::Unblock
        | C::AlwaysNotify
        | C::SilencePings
        | C::BypassDnd
        | C::VoiceAlert
        | C::ReportUser => Fold::Social,
        // Someone's voice menu in a call is about their voice.
        C::LocalMute
        | C::SoundboardMute
        | C::DisableVideo
        | C::BypassEffects
        | C::SelfMute
        | C::SelfDeafen
        | C::MoveTo
        | C::FollowVoice
            if kind == "voice" =>
        {
            Fold::Top
        }
        C::LocalMute
        | C::SoundboardMute
        | C::DisableVideo
        | C::BypassEffects
        | C::SelfMute
        | C::SelfDeafen
        | C::MoveTo
        | C::FollowVoice => Fold::Voice,
        C::ModView
        | C::Timeout
        | C::RemoveTimeout
        | C::Kick
        | C::Ban
        | C::TransferOwnership
        | C::RemoveFromGroup
        | C::MakeGroupOwner
        | C::ServerMute
        | C::ServerDeafen
        | C::Disconnect => Fold::Moderation,
        C::Apps => Fold::Apps,
        C::LeaveServer | C::LeaveGroup | C::CloseDm | C::DeleteChannel | C::LeaveThread => {
            Fold::Bottom
        }
        _ => Fold::More,
    }
}

/// The section of a row, in a menu of `kind`.
pub fn fold_of(row: &MenuRow, kind: &str) -> Fold {
    match row.act {
        MenuAct::Place(choice) | MenuAct::Person(choice) => choice_fold(choice, kind),
        MenuAct::Notify(_)
        | MenuAct::MuteDm(_)
        | MenuAct::ShowAll
        | MenuAct::ServerPrivacy(_)
        | MenuAct::BundleAlerts
        | MenuAct::MuteTopics => Fold::Notifications,
        MenuAct::Role => Fold::Manage,
        MenuAct::InviteTo | MenuAct::AddTo => Fold::Social,
        MenuAct::App => Fold::Apps,
        MenuAct::MoveTo if kind == "voice" => Fold::Top,
        MenuAct::MoveTo => Fold::Voice,
        MenuAct::AddReaction
        | MenuAct::Reply
        | MenuAct::Repeat(_)
        | MenuAct::Edit
        | MenuAct::CopyText
        | MenuAct::CopyExpressions
        | MenuAct::Translate
        | MenuAct::Forward
        | MenuAct::ForwardSelection
        | MenuAct::ServerArchive
        | MenuAct::MessageWords(_)
        | MenuAct::ReplyChain
        | MenuAct::CopySelection
        | MenuAct::SearchWeb(_)
        | MenuAct::CopyWords
        | MenuAct::Field(..)
        | MenuAct::Upload
        | MenuAct::UploadText
        | MenuAct::VoiceFile
        | MenuAct::AnonLi
        | MenuAct::FileHost
        | MenuAct::NewPoll
        | MenuAct::InviteListenAlong
        | MenuAct::UseApps
        | MenuAct::UsedCommand
        | MenuAct::UseCommand
        | MenuAct::MuteStream
        | MenuAct::FreezeStream
        | MenuAct::StillOfStream
        | MenuAct::SideBySide
        | MenuAct::Upscale
        | MenuAct::AiUpscale
        | MenuAct::Smooth
        | MenuAct::Grid
        | MenuAct::PopOut
        | MenuAct::PanelWindow(..)
        | MenuAct::VerifyEncryption
        | MenuAct::StopWatchingStream
        | MenuAct::AutomationExtras => Fold::Top,
        MenuAct::ViewReactions
        | MenuAct::NewThread
        | MenuAct::ViewThread
        | MenuAct::Pin
        | MenuAct::Publish
        | MenuAct::MarkUnread
        | MenuAct::EndPoll => Fold::Message,
        MenuAct::CopyImage
        | MenuAct::SaveMedia
        | MenuAct::SetAsAvatar
        | MenuAct::SetAsBanner
        | MenuAct::CopyMediaLink
        | MenuAct::OpenMediaLink
        | MenuAct::CoverMedia
        | MenuAct::SearchImage(_)
        | MenuAct::SmallToolsPickColour
        | MenuAct::OutsideServicesReadText
        | MenuAct::ImageComparePick
        | MenuAct::ImageCompareWith
        | MenuAct::DrawAndReply
        | MenuAct::GifTag
        | MenuAct::SaveAllAttachments
        | MenuAct::QuoteImage
        | MenuAct::TextExtras
        | MenuAct::ComposeExtras
        | MenuAct::TextTool(_)
        | MenuAct::PersonWall
        | MenuAct::CheckLinks => Fold::Media,
        MenuAct::CopyTextLink
        | MenuAct::OpenTextLink
        | MenuAct::PreviewPage
        | MenuAct::DownloadVideo => Fold::Link,
        MenuAct::CopyLink | MenuAct::CopyId => Fold::Copy,
        MenuAct::Delete
        | MenuAct::DeleteNow
        | MenuAct::Forget
        | MenuAct::ForgetDeleted
        | MenuAct::RemoveReactions
        | MenuAct::RemoveAllReactions => Fold::Bottom,
        _ => Fold::More,
    }
}

/// The rows of a menu of `kind` as it shows them folded: as they are for
/// one of [`FLAT`] rows or fewer.
pub fn arrange(rows: Vec<MenuRow>, kind: &str) -> Vec<MenuRow> {
    if rows.len() <= FLAT {
        return rows;
    }
    let mut folds: BTreeMap<Fold, Vec<MenuRow>> = BTreeMap::new();
    for mut row in rows {
        row.separated = false;
        row.inside = false;
        folds.entry(fold_of(&row, kind)).or_default().push(row);
    }
    let mut shown = folds.remove(&Fold::Top).unwrap_or_default();
    let bottom = folds.remove(&Fold::Bottom).unwrap_or_default();
    let mut first = !shown.is_empty();
    for (fold, mut rows) in folds {
        let mut row = if rows.len() == 1 {
            rows.remove(0)
        } else {
            let (label, icon, key) = fold.header();
            MenuRow {
                folded: rows,
                check: Check::Fold(false),
                ..MenuRow::new(MenuAct::Fold, backcord_iced_kit::i18n::tr(label), icon).key(key)
            }
        };
        row.separated = std::mem::take(&mut first);
        shown.push(row);
    }
    let foot = !shown.is_empty();
    for (index, mut row) in bottom.into_iter().enumerate() {
        row.separated = index == 0 && foot;
        shown.push(row);
    }
    shown
}

/// The rows as they'd be with every section unfolded and its header gone.
fn flatten(rows: Vec<MenuRow>) -> Vec<MenuRow> {
    let mut flat = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.inside = false;
        if row.act == MenuAct::Fold {
            if row.unfolded == 0 {
                flat.extend(row.folded.into_iter().map(|mut inner| {
                    inner.inside = false;
                    inner
                }));
            }
            continue;
        }
        flat.push(row);
    }
    flat
}

/// Whether row `index` is a header whose section is open.
pub fn open(menu: &Menu, index: usize) -> bool {
    menu.rows
        .get(index)
        .is_some_and(|row| row.act == MenuAct::Fold && row.unfolded > 0)
}

/// The header of the open section row `index` is in, if it's in one.
pub fn header_of(menu: &Menu, index: usize) -> Option<usize> {
    if !menu.rows.get(index)?.inside {
        return None;
    }
    (0..index)
        .rev()
        .find(|&at| open(menu, at) && at + menu.rows[at].unfolded >= index)
}

/// Unfolds the section of header `index`, or folds it, remembering which
/// for menus of its kind; the menu keeps its width and the header its
/// light.
pub fn toggle(menu: &mut Menu, memory: &mut HashSet<String>, index: usize) {
    let Some(header) = menu.rows.get(index).filter(|row| row.act == MenuAct::Fold) else {
        return;
    };
    let kept = format!("{}/{}", menu.folds.unwrap_or_default(), header.key);
    if header.unfolded > 0 {
        fold(menu, index);
        memory.remove(&kept);
    } else {
        unfold(menu, index);
        memory.insert(kept);
    }
    menu.sub = None;
    menu.sub_lit = None;
    menu.lit = Some(index);
    menu.fits = Default::default();
}

fn unfold(menu: &mut Menu, index: usize) {
    let header = &mut menu.rows[index];
    let mut rows = std::mem::take(&mut header.folded);
    for row in &mut rows {
        row.inside = true;
    }
    header.unfolded = rows.len();
    header.check = Check::Fold(true);
    menu.rows.splice(index + 1..index + 1, rows);
}

fn fold(menu: &mut Menu, index: usize) {
    let count = menu.rows[index].unfolded;
    let rows: Vec<MenuRow> = menu
        .rows
        .drain(index + 1..index + 1 + count)
        .map(|mut row| {
            row.inside = false;
            row
        })
        .collect();
    let header = &mut menu.rows[index];
    header.folded = rows;
    header.unfolded = 0;
    header.check = Check::Fold(false);
}

/// Folds the open menu into its sections, if it's a kind that has them,
/// the sections last open for its kind open again; after it gained rows,
/// they go into theirs, and the row lit stays lit, as does an open submenu
/// whose row still shows.
pub fn refold(app: &mut App) {
    let crate::app::Window {
        menu, menu_open, ..
    } = &mut app.win;
    let Some(menu) = menu.as_mut() else {
        return;
    };
    let Some(kind) = menu.folds else {
        return;
    };
    let identity = |at: Option<usize>, rows: &[MenuRow]| {
        at.and_then(|at| rows.get(at))
            .map(|row| (row.act, row.label.clone(), row.key.clone()))
    };
    let lit = identity(menu.lit, &menu.rows);
    let sub = identity(menu.sub, &menu.rows);
    menu.rows = arrange(flatten(std::mem::take(&mut menu.rows)), kind);
    let mut index = 0;
    while index < menu.rows.len() {
        let row = &menu.rows[index];
        if row.act == MenuAct::Fold
            && row.unfolded == 0
            && menu_open.contains(&format!("{kind}/{}", row.key))
        {
            unfold(menu, index);
        }
        index += 1;
    }
    let find = |(act, label, key): (MenuAct, _, _)| {
        menu.rows
            .iter()
            .position(|row| row.act == act && row.label == label && row.key == key)
    };
    menu.lit = lit.and_then(find);
    menu.sub = sub.and_then(find);
    if menu.sub.is_none() {
        menu.sub_lit = None;
    }
    menu.fits = Default::default();
}

/// Unfolds every section of the open menu, for tests that look for a row
/// inside one.
#[cfg(test)]
pub fn unfold_all(app: &mut App) {
    let Some(menu) = app.win.menu.as_mut() else {
        return;
    };
    let mut index = 0;
    while index < menu.rows.len() {
        if menu.rows[index].act == MenuAct::Fold && menu.rows[index].unfolded == 0 {
            unfold(menu, index);
        }
        index += 1;
    }
    menu.fits = Default::default();
}
