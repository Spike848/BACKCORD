//! What this account keeps about itself and is offered: the last avatars in
//! its profile editor, the lists of games on its board, and the people
//! Discord suggests as friends on the Add Friend page. See
//! docs/discord/people.md.

use super::*;
use crate::chat::{
    BOARD_TAGS, BoardChange, BoardList, FriendSuggestion, ListedGame, ProfileGame, ProfileWidget,
    RecentAvatars, SKILL_TAGS,
};

/// The games offered for the board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardGames {
    /// What was last asked for: a name, or empty for Discord's suggestions;
    /// none before the window opens.
    pub query: Option<String>,
    /// What came for it; none while it's on its way.
    pub found: Option<Result<Vec<ProfileGame>, String>>,
}

impl BoardGames {
    /// Asked for, and not come yet.
    pub fn waiting(&self) -> bool {
        self.query.is_some() && self.found.is_none()
    }
}

/// A change to the lists of games on this account's board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardEdit {
    /// Put a game at the end of a list, or in the place of the one a full
    /// list of one holds.
    Add {
        list: BoardList,
        game: ProfileGame,
    },
    Remove {
        list: BoardList,
        game: String,
    },
    /// Put a game at another place in its list, counted without it.
    Move {
        list: BoardList,
        game: String,
        to: usize,
    },
    /// What's said of the favourite game; empty for nothing.
    Comment(String),
    /// Give a game one of [`BOARD_TAGS`], or take it off.
    Tag {
        list: BoardList,
        game: String,
        tag: &'static str,
    },
}

/// The people Discord suggests as friends, on the Add Friend page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendSuggestions {
    /// None while they're on their way.
    pub people: Option<Result<Vec<FriendSuggestion>, String>>,
    /// Those being added or dismissed, by user id.
    pub busy: Vec<String>,
    /// Why the last of those didn't go through.
    pub error: Option<String>,
}

/// The longest comment on the favourite game the editor takes.
pub const COMMENT_LIMIT: usize = 100;

/// Said when the profile is saved while the board's order is.
pub(super) const BOARD_BUSY: &str = "Your Board is still being saved. Try again in a moment.";

/// The board of this account's own full profile being put in another order,
/// while it's saved.
#[derive(Clone, Debug)]
pub(super) struct BoardMove {
    list: BoardList,
    /// The games as they were before.
    before: Vec<ProfileGame>,
    /// The lists put in another order since, as they were and as they are
    /// now: each is sent once the one on its way is saved.
    next: Vec<(BoardList, Vec<ProfileGame>, Vec<ProfileGame>)>,
}

/// Puts `game` at `to` in `games`, counted without it.
fn move_game(games: &mut Vec<ProfileGame>, game: &str, to: usize) {
    if let Some(from) = games.iter().position(|known| known.id == game) {
        let game = games.remove(from);
        games.insert(to.min(games.len()), game);
    }
}

/// A list's games as Discord is sent them, on `board`.
fn listed(board: &[ProfileWidget], list: BoardList) -> Vec<ListedGame> {
    board
        .iter()
        .filter(|widget| BoardList::of(widget) == Some(list))
        .flat_map(|widget| &widget.games)
        .map(listed_game)
        .collect()
}

fn listed_game(game: &ProfileGame) -> ListedGame {
    let comment = game.comment.as_deref().map(str::trim);
    ListedGame {
        id: game.id.clone(),
        comment: comment
            .filter(|comment| !comment.is_empty())
            .map(str::to_owned),
        tags: game.tags.clone(),
    }
}

impl ProfileEditor {
    /// The main profile's board as it would be saved.
    pub fn board(&self) -> &[ProfileWidget] {
        match (&self.board, &self.profile) {
            (Some(board), _) => board,
            (None, Some(profile)) => &profile.fallback.widgets,
            (None, None) => &[],
        }
    }

    /// Whether the board may be changed: the main profile's, once its games
    /// have their names, and not while it's being saved.
    pub fn may_edit_board(&self) -> bool {
        self.main()
            && !self.saving
            && !self.refreshing
            && self.profile.as_ref().is_some_and(|profile| {
                !profile.fallback.board_asked || profile.fallback.board_named
            })
    }

    /// The games in one of the board's lists.
    pub fn board_list(&self, list: BoardList) -> &[ProfileGame] {
        self.board()
            .iter()
            .find(|widget| BoardList::of(widget) == Some(list))
            .map_or(&[], |widget| &widget.games)
    }

    /// The lists of the board that saving would change.
    pub(super) fn board_changes(&self) -> Vec<BoardChange> {
        let (Some(board), Some(profile), true) = (&self.board, &self.profile, self.main()) else {
            return Vec::new();
        };
        BoardList::ALL
            .into_iter()
            .filter_map(|list| {
                let games = listed(board, list);
                (games != listed(&profile.fallback.widgets, list))
                    .then_some(BoardChange { list, games })
            })
            .collect()
    }

    fn edit_board(&mut self, edit: BoardEdit) {
        let mut board = self.board().to_vec();
        let at = |board: &[ProfileWidget], list: BoardList| {
            board
                .iter()
                .position(|widget| BoardList::of(widget) == Some(list))
        };
        match edit {
            BoardEdit::Add { list, game } => {
                let at = at(&board, list).unwrap_or_else(|| {
                    board.push(ProfileWidget {
                        title: list.title().to_owned(),
                        application: None,
                        games: Vec::new(),
                        lists_games: true,
                    });
                    board.len() - 1
                });
                let games = &mut board[at].games;
                if games.iter().any(|known| known.id == game.id) {
                    return;
                }
                // The favourite is one: another takes its place.
                if list.most() == 1 {
                    games.clear();
                }
                if games.len() >= list.most() {
                    return;
                }
                games.push(game);
            }
            BoardEdit::Remove { list, game } => {
                let Some(at) = at(&board, list) else {
                    return;
                };
                board[at].games.retain(|known| known.id != game);
                if board[at].games.is_empty() {
                    board.remove(at);
                }
            }
            BoardEdit::Move { list, game, to } => {
                let Some(at) = at(&board, list) else {
                    return;
                };
                move_game(&mut board[at].games, &game, to);
            }
            BoardEdit::Comment(comment) => {
                let Some(game) =
                    at(&board, BoardList::Favorite).and_then(|at| board[at].games.first_mut())
                else {
                    return;
                };
                let comment: String = comment.chars().take(COMMENT_LIMIT).collect();
                game.comment = (!comment.is_empty()).then_some(comment);
            }
            BoardEdit::Tag { list, game, tag } => {
                let Some(game) = at(&board, list)
                    .and_then(|at| board[at].games.iter_mut().find(|known| known.id == game))
                else {
                    return;
                };
                if game.tags.iter().any(|known| known == tag) {
                    game.tags.retain(|known| known != tag);
                } else {
                    let skill =
                        |tag: &str| BOARD_TAGS[..SKILL_TAGS].iter().any(|(key, _)| *key == tag);
                    // Of those that say how well one plays, one at most.
                    if skill(tag) {
                        game.tags.retain(|known| !skill(known));
                    }
                    game.tags.push(tag.to_owned());
                }
            }
        }
        // Put back as Discord has it, it goes by Discord's again. A space at
        // the comment's end isn't a change to save, but stays to write on.
        let kept = self
            .profile
            .as_ref()
            .is_some_and(|profile| profile.fallback.widgets == board);
        self.board = (!kept).then_some(board);
    }
}

impl AppState {
    /// Whether the full profile that shows is this account's own, with its
    /// board as Discord has it, whose games may be put in another order.
    pub fn sorts_board(&self) -> bool {
        self.discord_online
            && self.profile.as_ref().is_some_and(|view| {
                view.large
                    && !view.loading
                    && !view.kept
                    && view.note.is_none()
                    && Some(&view.profile.id) == self.discord_user.as_ref()
                    && (!view.profile.board_asked || view.profile.board_named)
            })
    }

    /// The games of one of the shown profile's lists.
    fn shown_games(&mut self, list: BoardList) -> Option<&mut Vec<ProfileGame>> {
        let view = std::sync::Arc::make_mut(self.profile.as_mut()?);
        let mut widgets = view.profile.widgets.iter_mut();
        widgets
            .find(|widget| BoardList::of(widget) == Some(list))
            .map(|widget| &mut widget.games)
    }
}

impl Application {
    /// Puts a game at another place in its list on this account's own
    /// profile: it shows at once, and is saved, one save at a time.
    pub(super) fn move_board_game(
        &mut self,
        list: BoardList,
        game: &str,
        to: usize,
    ) -> Vec<Effect> {
        // Not while the editor saves the same profile: Discord's answers
        // don't say which save they're for.
        let saving = |editor: &mut ProfileEditor| editor.saving && editor.main();
        if !self.state.sorts_board() || self.state.edited_profile().is_some_and(saving) {
            return vec![];
        }
        let Some(games) = self.state.shown_games(list) else {
            return vec![];
        };
        let before = games.clone();
        move_game(games, game, to);
        if *games == before {
            return vec![];
        }
        let sent = games.clone();
        if let Some(view) = &mut self.state.profile {
            let view = std::sync::Arc::make_mut(view);
            view.board_moved = view.refreshing;
        }
        if let Some(saving) = &mut self.board_move {
            match saving.next.iter_mut().find(|(known, ..)| *known == list) {
                Some((.., wanted)) => *wanted = sent,
                None => saving.next.push((list, before, sent)),
            }
            return vec![];
        }
        self.save_board_order(list, before, sent)
    }

    fn save_board_order(
        &mut self,
        list: BoardList,
        before: Vec<ProfileGame>,
        sent: Vec<ProfileGame>,
    ) -> Vec<Effect> {
        let games = sent.iter().map(listed_game).collect();
        self.board_move = Some(BoardMove {
            list,
            before,
            next: Vec::new(),
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveProfile {
                server: None,
                change: Box::new(crate::chat::ProfileChange {
                    board: vec![BoardChange { list, games }],
                    ..Default::default()
                }),
            },
        ))]
    }

    /// The order was saved: one changed since goes next. Refused, the list
    /// goes back as it was.
    pub(super) fn board_move_saved(
        &mut self,
        mut moved: BoardMove,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        if let Err(error) = result {
            moved.next.retain(|(list, ..)| *list != moved.list);
            let own = self.state.sorts_board();
            if let Some(games) = self.state.shown_games(moved.list).filter(|_| own) {
                *games = moved.before;
            }
            // Read again too: it may have changed elsewhere meanwhile.
            if let Some(view) = self.state.profile.as_mut().filter(|_| own) {
                std::sync::Arc::make_mut(view).changed = true;
            }
            self.state.notice = Some(error);
        }
        if moved.next.is_empty() {
            return vec![];
        }
        let (list, before, wanted) = moved.next.remove(0);
        let effects = self.save_board_order(list, before, wanted);
        if let Some(saving) = &mut self.board_move {
            saving.next = moved.next;
        }
        effects
    }

    /// No answer to the board's save can come any more: left waiting, it
    /// kept every later save of the profile from going. The lists go back
    /// as they were.
    pub(super) fn board_move_stopped(&mut self) {
        let Some(moved) = self.board_move.take() else {
            return;
        };
        let own = self.state.discord_user.is_some()
            && self.state.profile.as_ref().map(|view| &view.profile.id)
                == self.state.discord_user.as_ref();
        if !own {
            return;
        }
        // The one on its way goes last: it was as it is before any since.
        let lists = moved
            .next
            .into_iter()
            .map(|(list, before, _)| (list, before));
        for (list, before) in lists.chain([(moved.list, moved.before)]) {
            if let Some(games) = self.state.shown_games(list) {
                *games = before;
            }
        }
        // Discord may have taken it before the stop: read again once back.
        if let Some(view) = &mut self.state.profile {
            std::sync::Arc::make_mut(view).changed = true;
        }
    }

    /// Opens the avatar's menu: the last avatars are asked for the first
    /// time, and again after a failure. Only the main profile keeps them.
    pub(super) fn open_recent_avatars(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return vec![];
        };
        if matches!(
            editor.recent_avatars,
            RecentAvatars::Loading | RecentAvatars::Loaded(_)
        ) {
            return vec![];
        }
        if preview {
            editor.recent_avatars = RecentAvatars::Loaded(Vec::new());
            return vec![];
        }
        editor.recent_avatars = RecentAvatars::Loading;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RecentAvatars,
        ))]
    }

    pub(super) fn recent_avatars_loaded(&mut self, avatars: RecentAvatars) {
        if let Some(editor) = self.state.edited_profile() {
            editor.recent_avatars = avatars;
        }
    }

    /// Chooses one of the last avatars to wear again, once saved.
    pub(super) fn choose_recent_avatar(&mut self, id: &str) {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.main() && !editor.saving)
        else {
            return;
        };
        let RecentAvatars::Loaded(avatars) = &editor.recent_avatars else {
            return;
        };
        let Some(avatar) = avatars.iter().find(|avatar| avatar.id == id).cloned() else {
            return;
        };
        if avatar.animated && !editor.animated() {
            editor.error = Some("An animated avatar takes Nitro.".into());
            return;
        }
        // The one worn already is no change.
        let worn = editor
            .profile
            .as_ref()
            .is_some_and(|profile| profile.avatar.as_deref() == Some(&*avatar.picture));
        editor.avatar = PictureEdit::Keep;
        editor.recent_avatar = (!worn).then_some(avatar);
        editor.picture_edits += 1;
        editor.reading = None;
        editor.error = None;
    }

    /// Takes one of the last avatars off the list, one at a time.
    pub(super) fn delete_recent_avatar(&mut self, id: String) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.main() && !editor.saving && editor.deleting_avatar.is_none())
        else {
            return vec![];
        };
        editor.deleting_avatar = Some(id.clone());
        editor.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::DeleteRecentAvatar { id },
        ))]
    }

    pub(super) fn recent_avatar_deleted(&mut self, id: &str, result: Result<(), String>) {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.deleting_avatar.as_deref() == Some(id))
        else {
            return;
        };
        editor.deleting_avatar = None;
        match result {
            Ok(()) => {
                if let RecentAvatars::Loaded(avatars) = &mut editor.recent_avatars {
                    avatars.retain(|avatar| avatar.id != id);
                }
                if editor
                    .recent_avatar
                    .as_ref()
                    .is_some_and(|recent| recent.id == id)
                {
                    editor.recent_avatar = None;
                    editor.picture_edits += 1;
                }
            }
            Err(error) => editor.error = Some(format!("Couldn't delete the avatar: {error}")),
        }
    }

    /// Looks for games to put on the board: named like `query`, or Discord's
    /// suggestions with none.
    pub(super) fn find_board_games(&mut self, query: &str) -> Vec<Effect> {
        let preview = self.state.preview;
        let query = query.trim().to_owned();
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return vec![];
        };
        let games = &mut editor.board_games;
        // The same again only after a failure.
        if games.query.as_ref() == Some(&query) && !matches!(games.found, Some(Err(_))) {
            return vec![];
        }
        games.query = Some(query.clone());
        if preview {
            games.found = Some(Ok(Vec::new()));
            return vec![];
        }
        games.found = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::BoardGames { query },
        ))]
    }

    /// What came for a search no longer on screen is dropped.
    pub(super) fn board_games_found(
        &mut self,
        query: &str,
        found: Result<Vec<ProfileGame>, String>,
    ) {
        if let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.board_games.query.as_deref() == Some(query))
        {
            editor.board_games.found = Some(found);
        }
    }

    pub(super) fn edit_board(&mut self, edit: BoardEdit) {
        if let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.may_edit_board())
        {
            editor.edit_board(edit);
            editor.error = None;
        }
    }

    /// Asks whom Discord suggests as friends, for the Add Friend page: as it
    /// opens, and again after a failure.
    pub(super) fn load_friend_suggestions(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(page) = self.state.add_friend.as_mut() else {
            return vec![];
        };
        page.suggestions = FriendSuggestions::default();
        if preview {
            page.suggestions.people = Some(Ok(Vec::new()));
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::FriendSuggestions,
        ))]
    }

    pub(super) fn friend_suggestions_loaded(
        &mut self,
        people: Result<Vec<FriendSuggestion>, String>,
    ) {
        if let Some(page) = self.state.add_friend.as_mut() {
            page.suggestions.people = Some(people);
        }
    }

    /// Discord suggests someone new while the Add Friend page is open: they
    /// come first.
    pub(super) fn friend_suggested(&mut self, person: FriendSuggestion) {
        if let Some(page) = self.state.add_friend.as_mut()
            && let Some(Ok(people)) = &mut page.suggestions.people
        {
            people.retain(|known| known.id != person.id);
            people.insert(0, person);
        }
    }

    /// Discord no longer suggests someone: answered on another device, say.
    pub(super) fn suggestion_gone(&mut self, user: &str) {
        if let Some(page) = self.state.add_friend.as_mut()
            && let Some(Ok(people)) = &mut page.suggestions.people
        {
            people.retain(|person| person.id != user);
        }
    }

    /// Sends someone suggested a friend request, or dismisses them.
    pub(super) fn answer_suggestion(&mut self, user: String, add: bool) -> Vec<Effect> {
        let Some(suggestions) = self
            .state
            .add_friend
            .as_mut()
            .map(|page| &mut page.suggestions)
            .filter(|suggestions| {
                !suggestions.busy.contains(&user)
                    && matches!(&suggestions.people, Some(Ok(people))
                        if people.iter().any(|person| person.id == user))
            })
        else {
            return vec![];
        };
        suggestions.busy.push(user.clone());
        suggestions.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::AnswerSuggestion { user, add },
        ))]
    }

    /// One added or dismissed leaves the list; one that wasn't stays.
    pub(super) fn suggestion_answered(
        &mut self,
        user: &str,
        add: bool,
        result: Result<(), String>,
    ) {
        let Some(suggestions) = self
            .state
            .add_friend
            .as_mut()
            .map(|page| &mut page.suggestions)
        else {
            return;
        };
        suggestions.busy.retain(|busy| busy != user);
        match result {
            Ok(()) => {
                if let Some(Ok(people)) = &mut suggestions.people {
                    people.retain(|person| person.id != user);
                }
            }
            Err(error) => {
                suggestions.error = Some(if add {
                    format!("Could not send the friend request: {error}")
                } else {
                    format!("Couldn't dismiss the suggestion: {error}")
                });
            }
        }
    }

    /// The group DM that already holds just this account and those the
    /// friends picker would put together, by room id and name: a new group
    /// of the same people may not be what's wanted.
    pub fn same_group(&self) -> Option<(String, String)> {
        let picker = self.state.add_people.as_ref()?;
        let other = self.state.one_to_one()?.person.as_deref()?;
        if picker.chosen.is_empty() {
            return None;
        }
        #[cfg(feature = "discord")]
        {
            let wanted: HashSet<&str> = picker
                .chosen
                .iter()
                .map(String::as_str)
                .chain([other])
                .collect();
            let snapshot = self.discord.as_ref()?;
            let group = snapshot.conversations.iter().find(|dm| {
                dm.group
                    && !dm.request
                    && dm.recipients.len() == wanted.len()
                    && dm
                        .recipients
                        .iter()
                        .all(|person| wanted.contains(person.as_str()))
            })?;
            let room = discord::room_id(backcord_discord::ready::PRIVATE, &group.id);
            let known = self.state.rooms.iter().find(|known| known.id == room)?;
            Some((room, known.name.clone()))
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = other;
            None
        }
    }

    /// How many people this account blocked are in the group DM `room`.
    pub fn blocked_in_group(&self, room: &str) -> usize {
        #[cfg(feature = "discord")]
        if let (Some(snapshot), Some((_, channel))) =
            (self.discord.as_ref(), discord::parse_room(room))
        {
            return snapshot
                .conversations
                .iter()
                .find(|dm| dm.group && dm.id == channel)
                .map_or(0, |dm| {
                    dm.recipients
                        .iter()
                        .filter(|person| self.state.is_blocked(person))
                        .count()
                });
        }
        let _ = room;
        0
    }
}
