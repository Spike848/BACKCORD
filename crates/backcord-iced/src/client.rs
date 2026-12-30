//! The application and its backend: actions go to the application, its
//! effects to the backend, and the backend's events back to the
//! application.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::{
    application::{Action, AppState, Application, Effect},
    backend::Backend,
    chat::Event,
    discord_link::Progress,
    runtime::{BackgroundRuntime, BackgroundTask},
};
use tokio::sync::mpsc::UnboundedReceiver;

/// Rows reported beyond each end of those in view, so the core decodes
/// their previews before they show.
const VISIBLE_MARGIN: usize = 6;

/// The least time between two reports of the rows in view.
pub const REPORT_EVERY: Duration = Duration::from_millis(50);

pub struct Client {
    runtime: Arc<BackgroundRuntime>,
    root: PathBuf,
    pub app: Application,
    backend: Option<Backend>,
    events: Option<UnboundedReceiver<Event>>,
    last_visible: Option<Instant>,
    /// Linking a Discord account, while it runs: dropping it stops it. Its
    /// progress goes to the window once ([`Client::take_linking`]); a stop
    /// is noted for the window to let go of its listener.
    linking: Linking,
    /// Linking by QR code, beside the sign-in form's: its progress goes
    /// to [`Client::linking_qr`].
    qr: Linking,
    /// A username's check while registering, beside the form's sending:
    /// its answer goes to [`Client::linking`] too.
    username_check: Linking,
    /// Sounds the core asked for, for the window to play; new messages to
    /// tell of; a picture to put on the clipboard.
    sounds: Vec<backcord_core::sounds::Sound>,
    alerts: Vec<backcord_core::chat::Alert>,
    /// The window to bring forward for an RPC program, with the link it
    /// opens, until the shell takes it.
    shown: Option<Option<String>>,
    copied_picture: Option<Vec<u8>>,
    /// An attachment's link signed anew, and what it was wanted for, until
    /// the shell takes it.
    renewed_link: Option<(String, backcord_core::chat::LinkUse)>,
    /// Others see when this account types, as Messages' settings say; off,
    /// the core's typing commands go nowhere.
    pub share_typing: bool,
    /// A backend started since the window last looked, as an account
    /// signing in starts one: the window hands the core what this device
    /// kept for it.
    pub started: bool,
    /// While a bulk action on many picked goes out, the deletions and
    /// changes to members it makes, held to go as paced jobs
    /// ([`Client::end_paced`]).
    pacing: Option<Vec<Effect>>,
    /// What the core sent its backend, for the tests to read.
    #[cfg(test)]
    pub sent: Vec<backcord_core::chat::Command>,
    /// The backend refuses what it's sent, as one that stopped does.
    #[cfg(test)]
    pub gone: bool,
}

/// A linking task while it runs: dropping it stops it. Its progress goes
/// to the window once; a stop is noted for the window to let go of its
/// listener.
#[derive(Default)]
struct Linking {
    task: Option<BackgroundTask<()>>,
    progress: Option<UnboundedReceiver<Progress>>,
    stopped: bool,
    /// Counts the tasks started, so the end of one replaced since isn't
    /// taken for the end of the one going.
    generation: u64,
}

impl Linking {
    /// A task started: it replaces the one going, stopped just before or
    /// not; its listener takes the place of the last.
    fn start(&mut self, (task, progress): (BackgroundTask<()>, UnboundedReceiver<Progress>)) {
        self.task = Some(task);
        self.progress = Some(progress);
        self.stopped = false;
        self.generation = self.generation.wrapping_add(1);
    }

    fn stop(&mut self) {
        self.task = None;
        self.progress = None;
        self.stopped = true;
    }
}

impl Client {
    pub fn new(runtime: Arc<BackgroundRuntime>, root: PathBuf) -> Self {
        let mut app = Application::default();
        app.keep_relationship_alerts_in(&root);
        Self {
            runtime,
            root,
            app,
            backend: None,
            events: None,
            last_visible: None,
            linking: Linking::default(),
            qr: Linking::default(),
            username_check: Linking::default(),
            started: false,
            sounds: Vec::new(),
            alerts: Vec::new(),
            shown: None,
            copied_picture: None,
            renewed_link: None,
            share_typing: false,
            pacing: None,
            #[cfg(test)]
            sent: Vec::new(),
            #[cfg(test)]
            gone: false,
        }
    }

    /// Asks the backend what its memory is taken by: it adds that to the
    /// sheet when it gets to it. One that isn't there holds nothing.
    pub fn weigh(&self, sheet: &backcord_core::held::Sheet) {
        use backcord_core::chat::{Command, DiscordCommand};
        if let Some(backend) = &self.backend {
            drop(backend.send(Command::Discord(DiscordCommand::Weigh(sheet.clone()))));
        }
    }

    /// Has the backend let go of the messages' previews nothing used for
    /// `unused`.
    pub fn rest_previews(&self, unused: std::time::Duration) {
        use backcord_core::chat::{Command, DiscordCommand};
        if let Some(backend) = &self.backend {
            drop(backend.send(Command::Discord(DiscordCommand::RestPreviews(unused))));
        }
    }

    /// What tells the call how a stroke under way goes on, made a command by
    /// `command`, in its turn after what was dispatched; none without a
    /// backend that hears it.
    pub fn tells_ink(
        &self,
        command: impl Fn(Vec<backcord_core::ink::Spot>) -> backcord_core::voice::Command + 'static,
    ) -> Option<crate::call::stage::Tells> {
        let backend = self.backend.as_ref().filter(|_| !self.app.state.preview)?;
        let sender = backend.sender();
        Some(Box::new(move |spots| {
            let command = backcord_core::chat::Command::Voice(command(spots));
            sender.send(command).is_ok()
        }))
    }

    /// The backend's runtime, for what runs beside the window.
    pub fn runtime(&self) -> &BackgroundRuntime {
        &self.runtime
    }

    /// The data folder.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn state(&self) -> &AppState {
        &self.app.state
    }

    /// The owner of the selected room's server, whose member row wears a
    /// crown.
    pub fn server_owner(&self) -> Option<String> {
        self.app
            .state
            .selected
            .as_deref()
            .and_then(|room| self.app.server_owner(room))
    }

    /// The backend's events once it has started; the window receives them
    /// on its executor and hands each to [`Client::apply`].
    pub fn take_events(&mut self) -> Option<UnboundedReceiver<Event>> {
        self.events.take()
    }

    pub fn dispatch(&mut self, action: Action) {
        // Skip Confirmations and Confirm First may answer or hold it.
        for action in crate::writing_extras::guard(&self.app.state, action)
            .into_iter()
            .flatten()
        {
            let effects = self.app.dispatch(action);
            self.execute(effects);
        }
    }

    /// Starts holding the deletions and changes to members that actions
    /// make, until [`Client::end_paced`] sends them as paced jobs: a bulk
    /// action on many picked, so Discord takes every one.
    pub fn begin_paced(&mut self) {
        self.pacing.get_or_insert_with(Vec::new);
    }

    /// Sends what was held since [`Client::begin_paced`], paced.
    pub fn end_paced(&mut self) {
        if let Some(held) = self.pacing.take() {
            let effects = self.app.pace(held);
            self.execute(effects);
        }
    }

    pub fn apply(&mut self, event: Event) {
        if crate::writing_extras::quiet(&event) {
            return;
        }
        // Game Mentions: the games Discord answered with.
        crate::game_mentions::arrived(&event);
        // Auto-Save Files: the files that came with it, saved once it's in.
        let saves = crate::writing_extras::arrived(&self.app.state, &event);
        let effects = self.app.apply(event);
        self.execute(effects);
        if let (Some(saves), Some(backend)) = (saves, &self.backend) {
            saves.save(backend.sender());
        }
    }

    /// Linking's progress, once linking has started; the window hands each
    /// step to [`Client::linking`].
    pub fn take_linking(&mut self) -> Option<UnboundedReceiver<Progress>> {
        self.linking.progress.take()
    }

    /// Which task a linking's slot holds, the QR code's or the form's, for
    /// the end of its listener to be told from an older one's.
    pub fn link_generation(&self, qr: bool) -> u64 {
        if qr {
            self.qr.generation
        } else {
            self.linking.generation
        }
    }

    /// The QR code's linking's progress, once it has started; the window
    /// hands each step to [`Client::linking_qr`].
    pub fn take_qr(&mut self) -> Option<UnboundedReceiver<Progress>> {
        self.qr.progress.take()
    }

    /// A username check's answer, once one is asked; the window hands it
    /// to [`Client::linking`].
    pub fn take_username_check(&mut self) -> Option<UnboundedReceiver<Progress>> {
        self.username_check.progress.take()
    }

    /// The sounds the core asked for since this was last asked.
    pub fn take_sounds(&mut self) -> Vec<backcord_core::sounds::Sound> {
        std::mem::take(&mut self.sounds)
    }

    /// A notification of the window's own, as a custom plug-in's; the
    /// tests raise the core's alerts with it too.
    pub fn notify(&mut self, alert: backcord_core::chat::Alert) {
        self.alerts.push(alert);
    }

    /// The new messages to tell of since this was last asked.
    pub fn take_alerts(&mut self) -> Vec<backcord_core::chat::Alert> {
        std::mem::take(&mut self.alerts)
    }

    /// The window an RPC program asked to bring forward, with its link.
    pub fn take_shown(&mut self) -> Option<Option<String>> {
        self.shown.take()
    }

    /// The picture to put on the clipboard, since this was last asked.
    pub fn take_copied_picture(&mut self) -> Option<Vec<u8>> {
        self.copied_picture.take()
    }

    /// The attachment's link to use, since this was last asked.
    pub fn take_renewed_link(&mut self) -> Option<(String, backcord_core::chat::LinkUse)> {
        self.renewed_link.take()
    }

    /// Whether linking stopped since this was last asked.
    pub fn link_stopped(&mut self) -> bool {
        std::mem::take(&mut self.linking.stopped)
    }

    /// Whether the QR code's linking stopped since this was last asked.
    pub fn qr_stopped(&mut self) -> bool {
        std::mem::take(&mut self.qr.stopped)
    }

    pub fn linking_qr(&mut self, step: Progress) {
        let effects = self.app.linking_qr(step);
        self.execute(effects);
    }

    pub fn linking(&mut self, step: Progress) {
        let effects = self.app.linking(step);
        self.execute(effects);
    }

    /// The backend's events ended: it stopped.
    pub fn stopped(&mut self) {
        self.app.stopped();
        self.backend = None;
    }

    fn execute(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Start(start) => {
                    self.started = true;
                    self.backend = None;
                    let (backend, events) =
                        Backend::start(self.runtime.clone(), self.root.clone(), start);
                    self.backend = Some(backend);
                    self.events = Some(events);
                }
                Effect::Backend(backcord_core::chat::Command::Typing { .. })
                    if !self.share_typing => {}
                Effect::Backend(command)
                    if self.pacing.is_some()
                        && backcord_core::application::paced_step(&command).is_some() =>
                {
                    if let Some(held) = &mut self.pacing {
                        held.push(Effect::Backend(command));
                    }
                }
                Effect::Backend(command) => {
                    #[cfg(test)]
                    self.sent.push(command.clone());
                    let result = match &self.backend {
                        Some(backend) => backend.send(command),
                        // The tests run none: a command counts as taken, its
                        // answer the test's to give, as from a live one.
                        #[cfg(test)]
                        None if !self.gone => Ok(()),
                        None => Err(Box::new(command)),
                    };
                    if let Err(command) = result {
                        self.app.backend_failed(&command);
                    }
                }
                Effect::LinkDiscord => self
                    .qr
                    .start(backcord_core::discord_link::start(&self.runtime, None)),
                Effect::LinkDiscordToken(token) => self.link_discord(Some(token)),
                Effect::LinkDiscordPassword {
                    login,
                    password,
                    undelete,
                } => {
                    self.start_linking(backcord_core::discord_link::start_password(
                        &self.runtime,
                        login,
                        password,
                        undelete,
                    ));
                }
                Effect::RegisterDiscord(account) => {
                    self.start_linking(backcord_core::discord_link::start_register(
                        &self.runtime,
                        account,
                    ));
                }
                Effect::CheckUsername(name) => {
                    let check = backcord_core::discord_link::start_username(&self.runtime, name);
                    self.username_check.start(check);
                }
                Effect::LinkDiscordMfa {
                    ticket,
                    passkey,
                    code,
                    sms,
                    texted,
                    totp,
                    instance,
                } => {
                    let step = backcord_core::discord_link::MfaStep {
                        ticket,
                        passkey,
                        sms,
                        texted,
                        totp,
                        instance,
                    };
                    self.start_linking(backcord_core::discord_link::start_mfa(
                        &self.runtime,
                        step,
                        code,
                    ));
                }
                Effect::LinkDiscordMfaSms {
                    ticket,
                    passkey,
                    totp,
                    instance,
                } => {
                    let step = backcord_core::discord_link::MfaStep {
                        ticket,
                        passkey,
                        sms: true,
                        texted: None,
                        totp,
                        instance,
                    };
                    self.start_linking(backcord_core::discord_link::start_mfa_sms(
                        &self.runtime,
                        step,
                    ));
                }
                Effect::LinkDiscordPasskey => {
                    self.start_linking(backcord_core::discord_link::start_passkey(&self.runtime));
                }
                Effect::LinkDiscordStep(step) => {
                    self.start_linking(backcord_core::discord_link::start_step(
                        &self.runtime,
                        step,
                    ));
                }
                Effect::LinkDiscordSaved(id) => {
                    self.start_linking(backcord_core::discord_link::start_saved(&self.runtime, id));
                }
                // The credential store answers at once.
                Effect::ListSavedAccounts => {
                    self.app.state.saved_accounts = backcord_core::discord_link::saved_accounts();
                    self.app.state.signed_out_accounts =
                        backcord_core::discord_link::signed_out_accounts();
                }
                Effect::StopDiscordLink => self.linking.stop(),
                Effect::StopDiscordQr => self.qr.stop(),
                // Discord's captcha opens in a window of BACKCORD's where the
                // desktop has a web view; other pages in the browser.
                Effect::OpenPage(page) => {
                    let captcha =
                        page.starts_with("http://127.0.0.1:") && page.contains("/captcha/");
                    let folder = self.root().join("cache").join("captcha");
                    let shown = captcha && crate::desktop::desktop().open_captcha(&page, folder);
                    if !shown && (!captcha || crate::tunnel::browser_may_show(&page)) {
                        crate::browser::open(&page);
                    }
                }
                // The shell shows it (`shell.rs`); a later link replaces
                // one not opened yet.
                Effect::ShowWindow(link) => {
                    self.shown = Some(link.or(self.shown.take().flatten()));
                }
                // The window plays them, as loud as Voice's settings say.
                Effect::Sound(sound) => self.sounds.push(sound),
                // The window tells of them, as its focus and the settings
                // say (`shell.rs`).
                Effect::Notify(alert) => self.alerts.push(alert),
                Effect::CopyPicture(bytes) => self.copied_picture = Some(bytes),
                Effect::AttachmentLink(link, to) => self.renewed_link = Some((link, to)),
                // The preview's device lists and camera come with the parts
                // of the window that use them.
                _ => {}
            }
        }
    }

    /// Starts linking a Discord account, by QR code or with a pasted token,
    /// in place of any linking under way. The work runs on the backend's
    /// runtime.
    fn link_discord(&mut self, token: Option<String>) {
        self.start_linking(backcord_core::discord_link::start(&self.runtime, token));
    }

    /// A linking started: it replaces the one going, and its steps come
    /// through [`Client::take_linking`].
    fn start_linking(&mut self, started: (BackgroundTask<()>, UnboundedReceiver<Progress>)) {
        self.linking.start(started);
    }

    /// The rows from `first` to `last` of the open timeline are in view:
    /// report them with a margin, so the backend decodes their previews and
    /// lets go of distant ones, and ask for earlier history near the top,
    /// and newer near the end of a window of older messages.
    /// `reads` says whether someone reads the newest message: it's in view
    /// and the window is in front.
    /// Returns false when the last report was under [`REPORT_EVERY`] ago;
    /// the window reports again after.
    pub fn visible(&mut self, first: usize, last: usize, at_end: bool, reads: bool) -> bool {
        if self
            .last_visible
            .is_some_and(|last| last.elapsed() < REPORT_EVERY)
        {
            return false;
        }
        self.last_visible = Some(Instant::now());
        let state = &self.app.state;
        let Some(room) = state.selected.clone() else {
            return true;
        };
        let messages = &state.messages;
        if messages.is_empty() {
            return true;
        }
        let end = messages.len() - 1;
        let first = first.min(end);
        let last = last.max(first).min(end);
        let items = messages
            [first.saturating_sub(VISIBLE_MARGIN)..=(last + VISIBLE_MARGIN).min(end)]
            .iter()
            .map(|message| message.item.clone())
            .collect();
        self.dispatch(Action::VisibleMessages {
            room,
            items,
            at_end,
        });
        self.dispatch(Action::Reading(reads));
        // Near the top, the next page of history.
        let state = &self.app.state;
        if first < 5 && !state.loading_history && !state.history_start && !state.history_failed {
            self.dispatch(Action::Earlier);
        }
        let state = &self.app.state;
        if last + 5 >= end
            && state.detached
            && state.room_ready
            && !state.preview
            && !state.loading_later
            && !state.later_failed
        {
            self.dispatch(Action::Later);
        }
        true
    }

    /// Avatars and icons the rows show, which the backend downloads and
    /// decodes once; those already here are skipped.
    pub fn want_pictures(&mut self, urls: Vec<String>) {
        let urls: Vec<String> = urls
            .into_iter()
            .filter(|url| !url.is_empty() && !self.app.state.pictures.contains_key(url))
            .collect();
        if !urls.is_empty() {
            self.dispatch(Action::LoadPictures(urls));
        }
    }
}

#[cfg(test)]
mod linking_tests {
    use super::*;

    /// A task in a slot, from a runtime of the test's own.
    fn task(runtime: &BackgroundRuntime) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
        let (_, progress) = tokio::sync::mpsc::unbounded_channel();
        (runtime.spawn(async {}), progress)
    }

    /// "Not you? Start over" stops the code's task and starts another in
    /// one go: the new one's listener isn't let go of as the stop is seen,
    /// and the old one's end is told from the new one's.
    #[test]
    fn a_task_started_after_a_stop_keeps_its_listener() {
        let runtime = BackgroundRuntime::new().expect("runtime");
        let mut slot = Linking::default();
        slot.start(task(&runtime));
        let first = slot.generation;
        assert!(slot.progress.take().is_some());
        slot.stop();
        slot.start(task(&runtime));
        assert!(!slot.stopped, "the new task's listener stays");
        assert!(slot.progress.is_some());
        assert_ne!(
            slot.generation, first,
            "the old task's end is an older one's"
        );
        slot.stop();
        assert!(slot.stopped && slot.progress.is_none() && slot.task.is_none());
    }
}
