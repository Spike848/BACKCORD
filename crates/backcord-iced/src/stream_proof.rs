//! Stream Proof: while on, messages hide on this screen until one is
//! shown with a click (Local Blur), captures leave the window out on
//! Windows (Blackout Stream), and it comes on by itself while this account
//! goes live (Auto Stream Proof) or, where chosen, while OBS or XSplit
//! runs here. A button on the title bar, by the Inbox,
//! or on the chat bar or the header turns it on and off; Extra Features
//! say which and what it does.
//!
//! No screen or window is shared before the chats are hidden for real:
//! [`App::share_hidden`] keeps the order to share it until each window of
//! BACKCORD's that shows chats, the chat windows' and the accounts' too, has
//! presented a frame drawn since they hid. Whichever of them it's shared from:
//! a chat window and an account's window ask the one above for theirs and the
//! others' ([`App::proof_asks`], [`App::hear_asks`]). One that hasn't after
//! [`HELD_AFTER`], as under a game in full screen or with the graphics card
//! busy, is left out of captures until it does, and the share goes on.
//! Where captures can't leave a window out, or a window answers nothing, the
//! share is called off after [`LIMIT`], and the window says so.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use backcord_core::{
    application::Action,
    stream_worker::{self, Source},
    voice::Command,
};
use iced::{Task, window::Id};
use iced_runtime::work;

use crate::{
    after,
    app::{App, Message},
    chatwin::Proof,
};

/// How long the windows have to hide their chats before a share is called off.
const LIMIT: Duration = Duration::from_secs(2);
/// How long a window has to show its chats hidden before captures leave it out.
const HELD_AFTER: Duration = Duration::from_millis(400);
/// How often one left out is looked at once nothing waits for it any more.
const LOOK_LATER: Duration = Duration::from_secs(1);
/// How often that's looked at meanwhile. Each look draws the windows again.
const LOOK_AGAIN: Duration = Duration::from_millis(20);
/// How long after a window presented its frame the desktop surely shows it,
/// rather than the one before.
const SETTLES: Duration = Duration::from_millis(100);
/// How long after the order to share a screen what the core says is surely
/// of after it.
const TOLD_BY: Duration = Duration::from_secs(5);
/// How often it's looked whether an account's window that asked still runs,
/// while one does.
const CHECKS: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub enum Event {
    Toggle,
    /// OBS or XSplit started or closed (`broadcasts`).
    Broadcasting(bool),
    /// Time to see whether what waits may go on.
    Look,
    /// Time to see whether a window left out of captures may come back.
    LookLater,
    /// Whether captures leave that window out now, as asked.
    HeldOut(Id, bool),
    /// Time to see whether the accounts' windows that asked still run.
    Check,
}

/// A window that shares, or waits to, of another BACKCORD than this one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asker {
    /// The chat window of that conversation.
    Chat(String),
    /// The account's window on that folder.
    Account(PathBuf),
}

/// What one of them asked of this BACKCORD's windows.
struct Below {
    from: Asker,
    proof: Proof,
    /// It was told they're hidden, or that took too long.
    answered: bool,
    until: Instant,
    /// Stream Proof was turned off here by hand since.
    off: bool,
}

/// Whether captures leave a window out for what it may still show, whatever
/// Blackout Stream says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Out {
    No,
    Asked,
    Held,
    /// They can't here.
    Failed,
}

/// One of this BACKCORD's windows while the chats hide.
struct Hiding {
    window: Id,
    /// When it was first seen to have presented them hidden.
    drawn: Option<Instant>,
    out: Out,
}

/// A screen, a window or a camera to share once the chats are hidden.
struct Waits {
    command: Command,
    /// What was picked for it; none for what was picked last.
    source: Option<Source>,
    /// The call it was asked in.
    room: Option<String>,
    until: Instant,
}

/// Whoever told this window to hide its chats hears once they are.
struct Answer {
    /// The other end's [`StreamProof::turn`].
    turn: u64,
    /// The main window of another account, rather than a chat window's.
    account: bool,
    until: Instant,
}

/// Whether it's on, and whether this account was going live as the core
/// last said, to follow its start and end.
#[derive(Default)]
pub struct StreamProof {
    pub active: bool,
    streaming: bool,
    /// A screen waits to be shared: it's on already.
    waits: Option<Waits>,
    /// A screen was ordered shared then, and what the core says may still be
    /// of before.
    pub(crate) sent: Option<Instant>,
    /// Instant Screenshare's order, given in the middle of a sync.
    soon: Option<Command>,
    /// Since when chats hide as they do now, while they do.
    since: Option<Instant>,
    /// Counts the times they were asked to, for the other windows to answer
    /// the last one. Never one of another start's.
    turn: u64,
    /// When this window was last asked to hide them for a share.
    asked: Option<Instant>,
    /// Its windows, while they hide.
    windows: Vec<Hiding>,
    /// When every window was first known to show none, or to be out of
    /// captures.
    all_drawn: Option<Instant>,
    answer: Option<Answer>,
    /// An account's window: the main window's Stream Proof, while it's on.
    lent: Option<Proof>,
    /// The chat windows and accounts' windows that share.
    below: Vec<Below>,
    /// Counts the times the window above was asked for a share from here or
    /// below, apart from `turn`: its answer hides the chats here again.
    asks: u64,
    /// A chat window: the main one takes what's asked, and the last time it
    /// said all are hidden.
    pub(crate) above: bool,
    pub(crate) heard: Option<u64>,
    /// A look at the accounts' windows is on its way.
    checking: bool,
    /// A look is on its way, and one of those a second apart.
    looking: bool,
    looking_later: bool,
    /// Whether OBS or XSplit runs, as last looked; false while that's not
    /// asked for.
    broadcasting: bool,
    /// It came on by itself: only then does it go off by itself.
    by_itself: bool,
}

/// Where its button is, as Extra Features' choice lists them. The title
/// bar came last, so a place chosen before it keeps its number.
pub const LOCATIONS: [&str; 4] = ["Chat bar", "Header bar", "Disabled", "Title bar"];

/// The places in `LOCATIONS` the code asks about.
pub const CHAT_BAR: usize = 0;
pub const HEADER_BAR: usize = 1;
pub const TITLE_BAR: usize = 3;

/// Where its button is unless the person chose: the title bar, by the
/// Inbox and Help.
pub const DEFAULT_LOCATION: usize = TITLE_BAR;

/// Where its button shows now, or nowhere: the place chosen, but the
/// header while BACKCORD doesn't draw the title bar, where it has none.
pub fn location(prefs: &crate::layout::Prefs, own_title_bar: bool) -> Option<usize> {
    if !prefs.stream_proof.unwrap_or(true) {
        return None;
    }
    match prefs.stream_proof_location.unwrap_or(DEFAULT_LOCATION) {
        TITLE_BAR if !own_title_bar => Some(HEADER_BAR),
        place @ (CHAT_BAR | HEADER_BAR | TITLE_BAR) => Some(place),
        _ => None,
    }
}

/// What `revealed` holds for a message shown though Stream Proof hides it.
pub fn reveal_key(item: &str) -> String {
    format!("{item}/stream")
}

impl App {
    pub fn stream_proof_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Toggle => {
                let on = !self.stream_proof_on();
                self.stream_proof.by_itself = false;
                // Off by hand, it's off, whatever the other windows share.
                if !on {
                    self.stream_proof.lent = None;
                    for below in &mut self.stream_proof.below {
                        below.off = true;
                    }
                    if !self.stream_proof.active {
                        return self.refresh_stream_proof();
                    }
                }
                self.set_stream_proof(on)
            }
            Event::Broadcasting(running) => {
                let running = running && follows_programs(&self.layout.prefs);
                if running == self.stream_proof.broadcasting {
                    return Task::none();
                }
                self.stream_proof.broadcasting = running;
                self.follow(running)
            }
            // The rest of it follows each message (`follow_covered`).
            Event::Look => {
                self.stream_proof.looking = false;
                self.follow_stream()
            }
            Event::LookLater => {
                self.stream_proof.looking_later = false;
                Task::none()
            }
            Event::HeldOut(window, held) => {
                let mut windows = self.stream_proof.windows.iter_mut();
                if let Some(hiding) = windows.find(|hiding| hiding.window == window)
                    && matches!(hiding.out, Out::Asked | Out::Held)
                {
                    hiding.out = if held { Out::Held } else { Out::Failed };
                }
                Task::none()
            }
            Event::Check => {
                self.stream_proof.checking = false;
                let root = self.client.root();
                crate::account_lock::forget_gone(root);
                let left = self
                    .stream_proof
                    .lent
                    .is_some_and(|lent| lent.asked && !crate::account_lock::still_asked(root));
                let asks = self.hear_asks();
                if left {
                    return Task::batch([asks, self.lent_stream_proof(Proof::default())]);
                }
                asks
            }
        }
    }

    /// Whether it's on here, or for another window that shares.
    pub(crate) fn stream_proof_on(&self) -> bool {
        self.stream_proof.active || self.lent_proofs().next().is_some()
    }

    /// How the chats hide for the main window's sake, and for that of the
    /// chat windows and the accounts' windows that share.
    fn lent_proofs(&self) -> impl Iterator<Item = Proof> {
        let below = self.stream_proof.below.iter().filter(|below| !below.off);
        self.stream_proof
            .lent
            .into_iter()
            .chain(below.map(|below| below.proof))
    }

    /// Whether messages hide now: it's on, and Local Blur with it.
    pub fn stream_hidden(&self) -> bool {
        self.lent_proofs().any(|lent| lent.blur) || self.own_blur()
    }

    fn own_blur(&self) -> bool {
        let prefs = &self.layout.prefs;
        self.stream_proof.active
            && prefs.stream_proof.unwrap_or(true)
            && prefs.stream_proof_blur.unwrap_or(true)
    }

    /// Whether anything keeps the chats from who watches this screen.
    fn hides_chats(&self) -> bool {
        self.stream_hidden() || self.capture_hidden()
    }

    /// A chat window: the main one says whether it's on, and how it hides.
    /// It hears once the chats here are hidden.
    pub(crate) fn told_stream_proof(&mut self, on: bool, turn: u64) -> Task<Message> {
        self.stream_proof.by_itself = false;
        let told = if self.stream_proof.active == on {
            self.refresh_stream_proof()
        } else {
            self.set_stream_proof(on)
        };
        self.answer_later(on, turn, false);
        told
    }

    /// An account's window: the main one shares this screen, or no longer
    /// does. The person's own choice here stays as it is.
    pub(crate) fn lent_stream_proof(&mut self, proof: Proof) -> Task<Message> {
        self.stream_proof.lent = proof.active.then_some(proof);
        self.close_panels();
        let told = self.refresh_stream_proof();
        self.answer_later(proof.active, proof.turn, true);
        told
    }

    /// The same as this window starts, with what the accounts' windows open
    /// already ask: its first picture hides them already.
    pub(crate) fn start_lent(&mut self, lent: Option<Proof>, asks: Vec<(PathBuf, Proof)>) {
        self.stream_proof.lent = lent.filter(|proof| proof.active);
        let accounts = asks.into_iter();
        self.take_asks(accounts.map(|(folder, proof)| (Asker::Account(folder), proof)));
        let hides = self.hides_chats();
        self.stream_proof.since = hides.then(Instant::now);
        if hides {
            self.stream_proof.turn = next_turn(self.stream_proof.turn);
        }
        crate::desktop::desktop().hide_curtain(hides);
        if let Some(proof) = lent {
            self.answer_later(proof.active, proof.turn, true);
        }
    }

    /// Reads what the chat windows and the accounts' windows ask now: whether
    /// they share, and how the chats hide for it. They hide here and in every
    /// other window until the last of them no longer does.
    pub(crate) fn hear_asks(&mut self) -> Task<Message> {
        let chats = crate::chatwin::asks().into_iter();
        let accounts = crate::account_lock::asks(self.client.root()).into_iter();
        let chats = chats.map(|(room, proof)| (Asker::Chat(room), proof));
        let accounts = accounts.map(|(folder, proof)| (Asker::Account(folder), proof));
        if !self.take_asks(chats.chain(accounts)) {
            return Task::none();
        }
        self.close_panels();
        self.refresh_stream_proof()
    }

    /// Whether they changed.
    fn take_asks(&mut self, asks: impl Iterator<Item = (Asker, Proof)>) -> bool {
        let proof = &mut self.stream_proof;
        let now = Instant::now();
        let mut again = false;
        let below: Vec<Below> = asks
            .filter(|(_, asked)| asked.active)
            .map(|(from, asked)| {
                let mut before = proof.below.iter();
                let before = before
                    .find(|below| below.from == from)
                    .filter(|below| below.proof.turn == asked.turn);
                again |= before.is_none();
                Below {
                    from,
                    proof: asked,
                    answered: before.is_some_and(|below| below.answered),
                    until: before.map_or_else(|| now + LIMIT, |below| below.until),
                    off: before.is_some_and(|below| below.off),
                }
            })
            .collect();
        let same = below.len() == proof.below.len()
            && below
                .iter()
                .zip(&proof.below)
                .all(|(now, before)| now.from == before.from && now.proof == before.proof);
        if same {
            return false;
        }
        proof.below = below;
        if again {
            // The window above is asked for them in turn.
            proof.asks = next_turn(proof.asks);
            proof.asked = Some(now);
        }
        true
    }

    /// What this window asks of the one above, the main one's of an account's
    /// or a chat window: that every other hides its chats too while a screen
    /// is shared from here, or from a window below, or waits to be.
    pub(crate) fn proof_asks(&self) -> Proof {
        let proof = &self.stream_proof;
        // Once it's shared, only what's this window's own holds the others:
        // what they lend it would hold them for good.
        let (mut blur, mut blackout) = if proof.waits.is_some() {
            (self.stream_hidden(), self.capture_hidden())
        } else {
            (
                proof.streaming && self.own_blur(),
                proof.streaming && self.own_blackout(),
            )
        };
        for below in proof.below.iter().filter(|below| !below.off) {
            blur |= below.proof.blur;
            blackout |= below.proof.blackout;
        }
        Proof {
            active: blur || blackout,
            offered: true,
            blur,
            blackout,
            turn: proof.asks,
            listens: true,
            asked: true,
        }
    }

    /// Whether every window above and beside this one hides its chats, as it
    /// was last asked to.
    fn above_covered(&self) -> bool {
        let proof = &self.stream_proof;
        if !self.proof_asks().active {
            return true;
        }
        if crate::chatwin::is_child() {
            // One of an earlier version takes nothing.
            return !proof.above || proof.heard == Some(proof.asks);
        }
        crate::account_lock::above_covered(self.client.root(), proof.asks)
    }

    /// Whether a share here, or a window that asked, waits for the chats to
    /// hide.
    pub(crate) fn hiding_waited(&self) -> bool {
        let proof = &self.stream_proof;
        proof.waits.is_some()
            || proof.answer.is_some()
            || proof.below.iter().any(|below| !below.answered)
    }

    fn answer_later(&mut self, on: bool, turn: u64, account: bool) {
        self.stream_proof.asked = Some(Instant::now());
        self.stream_proof.answer = on.then(|| Answer {
            turn,
            account,
            until: Instant::now() + LIMIT,
        });
    }

    /// What the chat windows and the accounts' windows are told.
    pub(crate) fn proof_told(&self) -> Proof {
        let prefs = &self.layout.prefs;
        let lent = self.lent_proofs().next().is_some();
        Proof {
            active: self.stream_proof.active || lent,
            offered: lent || prefs.stream_proof.unwrap_or(true),
            blur: if lent {
                self.stream_hidden()
            } else {
                prefs.stream_proof_blur.unwrap_or(true)
            },
            blackout: if lent {
                self.capture_hidden()
            } else {
                prefs.stream_proof_blackout.unwrap_or(false)
            },
            turn: self.stream_proof.turn,
            listens: true,
            asked: false,
        }
    }

    /// Whether the chats hide, for the accounts' windows.
    pub(crate) fn proof_lent(&self) -> Proof {
        Proof {
            active: self.hides_chats(),
            offered: true,
            blur: self.stream_hidden(),
            blackout: self.capture_hidden(),
            turn: self.stream_proof.turn,
            listens: true,
            asked: self.lent_proofs().any(|lent| lent.asked),
        }
    }

    /// None of these panels hides its messages one by one.
    fn close_panels(&mut self) {
        if self.stream_hidden() {
            self.missed = None;
            crate::media_wall::wall_sync(self);
            crate::ways_around::let_go(self);
        }
    }

    fn set_stream_proof(&mut self, on: bool) -> Task<Message> {
        if self.stream_proof.active == on {
            return Task::none();
        }
        self.stream_proof.active = on;
        // Shown messages hide again next time.
        if !on {
            self.stream_proof.by_itself = false;
            self.timeline
                .revealed
                .retain(|key| !key.ends_with("/stream"));
        }
        self.close_panels();
        self.refresh_stream_proof()
    }

    /// Applies what Extra Features say now: its rows, and the window to
    /// captures; off while the feature is.
    pub fn refresh_stream_proof(&mut self) -> Task<Message> {
        let prefs = &self.layout.prefs;
        if !prefs.stream_proof.unwrap_or(true) && self.stream_proof.active {
            self.stream_proof.broadcasting = false;
            return self.set_stream_proof(false);
        }
        // No longer to follow OBS and XSplit: what they turned on goes off.
        if self.stream_proof.broadcasting && !follows_programs(prefs) {
            self.stream_proof.broadcasting = false;
            if self.stream_proof.by_itself && !self.has_reason() {
                return self.set_stream_proof(false);
            }
        }
        let hidden = self.capture_hidden();
        let hides = self.hides_chats();
        let proof = &mut self.stream_proof;
        proof.since = hides.then(Instant::now);
        proof.all_drawn = None;
        if hides {
            proof.turn = next_turn(proof.turn);
            // One left out stays so until it draws again.
            for hiding in &mut proof.windows {
                hiding.drawn = None;
            }
        } else {
            proof.windows.clear();
        }
        crate::desktop::desktop().hide_curtain(hides);
        // LarpCord shows the real profiles while it's on, but for the
        // email and phone.
        let larpcord = crate::larpcord::refresh(self);
        self.measure(&crate::app::Messages::default(), true);
        self.dirty = true;
        // Every window that shows what BACKCORD does; the game overlay's is
        // always left out.
        let windows = self.own_windows().into_iter();
        let capture = Task::batch(windows.map(|id| leave_out(id, hidden || self.held_out(id))));
        Task::batch([capture, larpcord, self.ask()])
    }

    /// The main window, Picture in Picture's, those popped out of a call and
    /// the panels'.
    pub(crate) fn own_windows(&self) -> Vec<Id> {
        let pip = self.playback.pip.as_ref().map(|pip| pip.id);
        let popouts = self.call.popouts.iter().map(|popout| popout.id);
        let main = self.shell.window.into_iter();
        main.chain(pip)
            .chain(popouts)
            .chain(self.panels.ids())
            .collect()
    }

    /// Whether captures leave that window out until it shows its chats hidden.
    pub(crate) fn held_out(&self, window: Id) -> bool {
        let mut windows = self.stream_proof.windows.iter();
        windows
            .any(|hiding| hiding.window == window && matches!(hiding.out, Out::Asked | Out::Held))
    }

    /// Whether captures leave BACKCORD's windows out now: it's on, and
    /// Blackout Stream with it.
    pub(crate) fn capture_hidden(&self) -> bool {
        self.lent_proofs().any(|lent| lent.blackout) || self.own_blackout()
    }

    fn own_blackout(&self) -> bool {
        let prefs = &self.layout.prefs;
        self.stream_proof.active
            && prefs.stream_proof.unwrap_or(true)
            && prefs.stream_proof_blackout.unwrap_or(false)
    }

    /// What `opened`, a window just asked for beside the main one, needs
    /// once it's there: out of captures while the others are.
    pub(crate) fn hide_opened(&self, opened: Task<iced::window::Id>) -> Task<Message> {
        if !self.capture_hidden() {
            return opened.discard();
        }
        opened.then(|id| {
            iced::window::run(id, |window| {
                crate::desktop::desktop().hide_from_capture(window, true);
            })
            .discard()
        })
    }

    /// Auto Stream Proof: on as this account goes live, off as it stops
    /// unless it was turned on by hand. A whiteboard or a video file shows
    /// nothing of this window, so needs none.
    pub fn follow_stream(&mut self) -> Task<Message> {
        let sharing = self.client.state().voice.sharing.as_ref();
        let live = sharing.is_some();
        let apart = sharing.is_some_and(|sharing| sharing.showing.apart);
        let proof = &mut self.stream_proof;
        // A board still shown may wait for the screen's own dialog.
        if !(live && apart) && proof.sent.is_some_and(|at| at.elapsed() >= TOLD_BY) {
            proof.sent = None;
        }
        let streaming = proof.waits.is_some() || proof.sent.is_some() || (live && !apart);
        if streaming == self.stream_proof.streaming {
            return Task::none();
        }
        self.stream_proof.streaming = streaming;
        self.follow(streaming)
    }

    /// Goes live, or switches what's shared, with `command`: every order to
    /// share passes here. At once with a whiteboard or a video file, or when
    /// the person has nothing hide the chats; else they hide now, and it goes
    /// once no window shows them (`follow_covered`). `source` is what was just
    /// picked, or none for what was before. The last one asked for counts.
    pub(crate) fn share_hidden(
        &mut self,
        command: Command,
        source: Option<Source>,
    ) -> Task<Message> {
        let apart = source
            .as_ref()
            .map_or_else(stream_worker::picked_apart, Source::apart);
        let waits = Waits {
            command,
            source,
            room: self.client.state().voice.room.clone(),
            until: Instant::now() + LIMIT,
        };
        if apart {
            self.stream_proof.waits = None;
            let follow = self.follow_stream();
            return Task::batch([follow, self.share_now(waits, false)]);
        }
        self.stream_proof.waits = Some(waits);
        let hides = self.follow_stream();
        if self.hides_chats() {
            // Asked again, also of windows that hid them before.
            self.stream_proof.turn = next_turn(self.stream_proof.turn);
            self.stream_proof.asks = next_turn(self.stream_proof.asks);
            self.stream_proof.asked = Some(Instant::now());
            self.stream_proof.all_drawn = None;
            return hides;
        }
        let shares = match self.stream_proof.waits.take() {
            Some(waits) => self.share_now(waits, true),
            None => Task::none(),
        };
        Task::batch([hides, shares])
    }

    /// The same for what was picked last, after the message being taken in.
    pub(crate) fn share_soon(&mut self, command: Command) {
        self.stream_proof.soon = Some(command);
    }

    /// Lets go of a share still waiting for the chats to hide, if one is.
    pub(crate) fn call_off_share(&mut self) -> Option<Task<Message>> {
        self.stream_proof.waits.take()?;
        Some(self.follow_stream())
    }

    /// What waits for the chats to hide, for the tests.
    #[cfg(test)]
    pub(crate) fn share_waits(&self) -> Option<&Command> {
        self.stream_proof.waits.as_ref().map(|waits| &waits.command)
    }

    /// As if the windows had been asked to hide their chats long enough ago to
    /// leave them out of captures, for the tests.
    #[cfg(test)]
    pub(crate) fn share_slow(&mut self) {
        self.stream_proof.asked = Instant::now().checked_sub(HELD_AFTER);
    }

    /// As if what waits had waited as long as it may.
    #[cfg(test)]
    pub(crate) fn share_late(&mut self) {
        if let Some(waits) = &mut self.stream_proof.waits {
            waits.until = Instant::now();
        }
    }

    fn share_now(&mut self, waits: Waits, screen: bool) -> Task<Message> {
        let voice = &self.client.state().voice;
        let live = voice.sharing.is_some();
        let switches = matches!(waits.command, Command::SwitchLive);
        // Its call or its stream ended meanwhile, or one began.
        if voice.room != waits.room || live != switches {
            return self.follow_stream();
        }
        if let Some(source) = waits.source {
            // Only now: nothing else may share it before.
            stream_worker::pick(source);
            self.call.shared_before |= !switches;
        }
        if !switches {
            crate::game_rules::going_live(self);
        }
        self.client.dispatch(Action::Voice(waits.command));
        if !screen {
            return Task::none();
        }
        self.stream_proof.sent = Some(Instant::now());
        after(TOLD_BY + LOOK_AGAIN, Message::StreamProof(Event::Look))
    }

    /// After each message: shares what waited for the chats to hide once
    /// they are, answers who asked this window to hide them, and lets
    /// captures have a window back once it shows them hidden.
    pub(crate) fn follow_covered(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(command) = self.stream_proof.soon.take() {
            tasks.push(self.share_hidden(command, None));
        }
        // A chat window that shared may have closed.
        let gone = self.asked_by(|from| match from {
            Asker::Chat(room) => !crate::chatwin::is_open(room),
            Asker::Account(_) => false,
        });
        if gone {
            tasks.push(self.hear_asks());
        }
        tasks.push(self.follow_windows());
        if self.hiding_waited() {
            tasks.push(self.follow_waiting());
        }
        // Whoever asked says when it's over, unless it ends first.
        if !self.stream_proof.checking
            && (self.asked_by(|from| matches!(from, Asker::Account(_)))
                || self.stream_proof.lent.is_some_and(|lent| lent.asked))
        {
            self.stream_proof.checking = true;
            tasks.push(after(CHECKS, Message::StreamProof(Event::Check)));
        }
        let waited = self.hiding_waited();
        // Neither draws: what brings them back is a message.
        let away = self.shell.minimized || self.shell.unseen;
        let away = self.shell.window.filter(|_| away);
        let proof = &mut self.stream_proof;
        let mut held = proof
            .windows
            .iter()
            .filter(|hiding| matches!(hiding.out, Out::Asked | Out::Held));
        let comes_back = held.clone().any(|hiding| hiding.drawn.is_some());
        let later = held.any(|hiding| Some(hiding.window) != away);
        if waited || comes_back {
            if !proof.looking {
                proof.looking = true;
                tasks.push(after(LOOK_AGAIN, Message::StreamProof(Event::Look)));
            }
        } else if later && !proof.looking_later {
            proof.looking_later = true;
            tasks.push(after(LOOK_LATER, Message::StreamProof(Event::LookLater)));
        }
        Task::batch(tasks)
    }

    fn asked_by(&self, whose: impl Fn(&Asker) -> bool) -> bool {
        let mut below = self.stream_proof.below.iter();
        below.any(|below| whose(&below.from))
    }

    /// Notes when each window first shows its chats hidden. One that waits too
    /// long for that, and the main window minimized, which draws nothing and
    /// comes back with its last picture for an instant, are left out of
    /// captures until they have drawn another.
    fn follow_windows(&mut self) -> Task<Message> {
        let Some(since) = self.stream_proof.since else {
            return Task::none();
        };
        let windows = self.own_windows();
        let hidden = self.capture_hidden();
        let minimized = self.shell.window.filter(|_| self.shell.minimized);
        let now = Instant::now();
        let waited = self.hiding_waited();
        let proof = &mut self.stream_proof;
        let slow = waited
            && proof
                .asked
                .is_some_and(|asked| now.duration_since(asked) >= HELD_AFTER);
        proof
            .windows
            .retain(|hiding| windows.contains(&hiding.window));
        for window in windows {
            if !proof.windows.iter().any(|hiding| hiding.window == window) {
                proof.windows.push(Hiding {
                    window,
                    drawn: None,
                    out: Out::No,
                });
            }
        }
        let mut tasks = Vec::new();
        for hiding in &mut proof.windows {
            if hiding.drawn.is_none() && drawn_since(hiding.window, since) {
                hiding.drawn = Some(now);
            }
            match (hiding.drawn, hiding.out) {
                (None, Out::No) if slow || minimized == Some(hiding.window) => {
                    hiding.out = Out::Asked;
                    tasks.push(hold_out(hiding.window));
                }
                (Some(at), Out::Asked | Out::Held) if now.duration_since(at) >= SETTLES => {
                    hiding.out = Out::No;
                    tasks.push(leave_out(hiding.window, hidden));
                }
                _ => {}
            }
        }
        Task::batch(tasks)
    }

    /// Whether captures show no chat in any of this BACKCORD's own windows.
    fn own_covered(&self) -> bool {
        let minimized = self.shell.window.filter(|_| self.shell.minimized);
        let mut windows = self.stream_proof.windows.iter();
        self.stream_proof.since.is_none()
            || windows.all(|hiding| {
                hiding.drawn.is_some()
                    || hiding.out == Out::Held
                    // Nothing of it shows, and nothing better can be done.
                    || (hiding.out == Out::Failed && minimized == Some(hiding.window))
            })
    }

    /// Whether leaving one of them out of captures wasn't tried yet, or its
    /// answer is on its way: this thread was held up meanwhile.
    fn still_tries(&self) -> bool {
        let mut windows = self.stream_proof.windows.iter();
        windows.any(|hiding| hiding.drawn.is_none() && matches!(hiding.out, Out::No | Out::Asked))
    }

    fn follow_waiting(&mut self) -> Task<Message> {
        let turn = self.stream_proof.turn;
        let hides = self.hides_chats();
        // This window and those below: all that one above asks for.
        let below = !hides
            || (self.own_covered()
                && crate::chatwin::all_covered(turn)
                && crate::account_lock::all_covered(self.client.root(), turn));
        // And those above and beside.
        let drawn = below && self.above_covered();
        let now = Instant::now();
        let more = if self.still_tries() {
            LIMIT
        } else {
            Duration::ZERO
        };
        // Once all hide, only the moment that takes to show is left.
        let late = |until: Instant, drawn: bool| !drawn && now >= until + more;
        let proof = &mut self.stream_proof;
        if !drawn {
            proof.all_drawn = None;
        }
        let since = drawn.then(|| *proof.all_drawn.get_or_insert(now));
        if let Some(answer) = proof
            .answer
            .take_if(|answer| below || late(answer.until, below))
            && below
        {
            if answer.account {
                crate::account_lock::say_covered(self.client.root(), answer.turn);
            } else {
                crate::chatwin::say_covered(answer.turn);
            }
        }
        let asked = proof.below.iter_mut().filter(|below| !below.answered);
        for below in asked.filter(|below| drawn || late(below.until, drawn)) {
            below.answered = true;
            match &below.from {
                _ if !drawn => {}
                Asker::Chat(room) => crate::chatwin::say_heard(room, below.proof.turn),
                Asker::Account(folder) => {
                    crate::account_lock::say_heard(folder, below.proof.turn);
                }
            }
        }
        // Turned off by hand meanwhile, there's nothing to wait for.
        let ready = !hides || since.is_some_and(|since| now.duration_since(since) >= SETTLES);
        let proof = &mut self.stream_proof;
        let Some(waits) = proof
            .waits
            .take_if(|waits| ready || late(waits.until, drawn))
        else {
            return Task::none();
        };
        let task = if ready {
            self.share_now(waits, true)
        } else {
            tracing::warn!("a window didn't hide its chats in time: nothing is shared");
            self.client.dispatch(Action::Notice(
                backcord_iced_kit::i18n::tr(
                    "Your screen wasn't shared: one of BACKCORD's windows didn't hide its chats in time. Bring BACKCORD's windows into view, or close them, and try again.",
                )
                .to_owned(),
            ));
            self.follow_stream()
        };
        Task::batch([task, self.sync()])
    }

    /// Whether something it follows goes on now: this account's stream, or
    /// OBS or XSplit.
    fn has_reason(&self) -> bool {
        let prefs = &self.layout.prefs;
        let proof = &self.stream_proof;
        prefs.stream_proof.unwrap_or(true)
            && ((proof.streaming && prefs.stream_proof_auto.unwrap_or(true))
                || (proof.broadcasting && follows_programs(prefs)))
    }

    /// Something it follows started or ended: on with the first, off after
    /// the last. What was turned on by hand stays on, and what was turned
    /// off by hand stays off until the next start.
    fn follow(&mut self, started: bool) -> Task<Message> {
        let reason = self.has_reason();
        if started && reason && !self.stream_proof.active {
            self.stream_proof.by_itself = true;
            return self.set_stream_proof(true);
        }
        if !started && !reason && self.stream_proof.by_itself {
            return self.set_stream_proof(false);
        }
        Task::none()
    }
}

/// Whether what the window `id` shows was drawn after `since`.
fn drawn_since(id: Id, since: Instant) -> bool {
    work::presented_at(id).is_some_and(|drawn| drawn > since)
}

/// Has captures leave the window `id` out, or not.
fn leave_out(id: Id, hidden: bool) -> Task<Message> {
    iced::window::run(id, move |window| {
        crate::desktop::desktop().hide_from_capture(window, hidden);
    })
    .discard()
}

/// The same until it shows its chats hidden; it's told whether they do.
fn hold_out(window: Id) -> Task<Message> {
    iced::window::run(window, |window| {
        crate::desktop::desktop().hide_from_capture(window, true)
    })
    .map(move |held| Message::StreamProof(Event::HeldOut(window, held)))
}

/// The number after `last`, past any an earlier start gave.
fn next_turn(last: u64) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_millis() as u64);
    now.max(last + 1)
}

/// Whether it comes on while OBS or XSplit runs: only where chosen.
fn follows_programs(prefs: &crate::layout::Prefs) -> bool {
    prefs.stream_proof.unwrap_or(true) && prefs.stream_proof_programs.unwrap_or(false)
}

/// How often the running programs are looked at.
const LOOK: std::time::Duration = std::time::Duration::from_secs(15);

/// Looks for OBS and XSplit while that's asked for: at once, then every
/// `LOOK`. The window hears only of a change.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    follows_programs(&app.layout.prefs).then(|| {
        iced::Subscription::run(broadcasts)
            .map(|running| Message::StreamProof(Event::Broadcasting(running)))
    })
}

fn broadcasts() -> impl iced::futures::Stream<Item = bool> {
    iced::futures::stream::unfold(None, |mut last: Option<bool>| async move {
        loop {
            if last.is_some() {
                tokio::time::sleep(LOOK).await;
            }
            let running = tokio::task::spawn_blocking(
                backcord_core::backcord_discord::game_detection::broadcasting,
            )
            .await
            .unwrap_or(false);
            if last != Some(running) {
                last = Some(running);
                return Some((running, last));
            }
        }
    })
}

/// How far a blurred piece is drawn off its place, at most, in pixels.
const BLUR_REACH: f32 = 10.0;

/// The offsets a blurred piece is drawn at: three rings round its place,
/// eight each and turned from one another, so its strokes run into one
/// smear wider than a letter.
fn blur_offsets() -> impl Iterator<Item = iced::Vector> {
    (0..24).map(|step| {
        let ring = (step / 8) as f32;
        let radius = BLUR_REACH * (ring + 1.0) / 3.0;
        let angle = (step % 8) as f32 * std::f32::consts::FRAC_PI_4
            + ring * std::f32::consts::FRAC_PI_4 / 3.0;
        iced::Vector::new(radius * angle.cos(), radius * angle.sin())
    })
}

/// `content` blurred: laid out once and drawn at each of [`blur_offsets`],
/// so what's drawn in a faint ink runs into a smear nobody reads.
pub fn blurred<'a>(content: impl Into<iced::Element<'a, Message>>) -> iced::Element<'a, Message> {
    crate::widgets::Wrap::new(content, Blur).into()
}

struct Blur;

impl crate::widgets::Hooks<Message> for Blur {
    type State = crate::widgets::Stateless;

    fn draw(
        &self,
        _state: &crate::widgets::Stateless,
        renderer: &mut crate::widgets::Renderer,
        _at: crate::widgets::At,
        child: &mut dyn FnMut(&mut crate::widgets::Renderer),
    ) {
        use iced::advanced::Renderer as _;
        for offset in blur_offsets() {
            renderer.with_translation(offset, |renderer| child(renderer));
        }
    }
}
