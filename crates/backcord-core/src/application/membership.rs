//! A Discord server's rules and questions for its members: the form a new
//! member fills in before talking, such as agreeing to its rules, and its
//! onboarding questions, whose answers give roles and channels. Joining a
//! server opens the dialog when the server asks anything, and Channels &
//! Roles in a Community server's menu opens it to change the answers.

use super::*;
use crate::chat::{MemberAnswer, MemberFieldKind, Membership, ServerGuide};

/// A server's Server Guide, while its dialog is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideDialog {
    /// The server, by its id, and its name.
    pub server: String,
    pub name: String,
    /// The guide, once loaded; none while loading, or when the server has
    /// none.
    pub guide: Option<ServerGuide>,
    pub loading: bool,
    pub error: Option<String>,
}

/// Where the dialog is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MembershipStep {
    /// The server's form.
    Form,
    /// The form went to the server's moderators, who decide.
    Waiting,
    /// Withdraw's question, from `Waiting`.
    Withdraw,
    /// One of the questions, by index.
    Question(usize),
    /// The server asks nothing.
    Nothing,
}

/// The dialog of a server's rules and questions, while it's open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MembershipDialog {
    /// The server, by its id, and its name.
    pub server: String,
    pub name: String,
    /// From the server's menu rather than from joining: it shows while
    /// loading, and says so when the server asks nothing.
    pub asked: bool,
    /// Joining said the server has a form.
    pub form: bool,
    pub loading: bool,
    pub gate: Option<Membership>,
    pub step: MembershipStep,
    /// The answers to the form's fields, in order.
    pub answers: Vec<MemberAnswer>,
    /// The choices picked among the questions'.
    pub chosen: Vec<String>,
    /// This account's email address is verified, as a Verification field
    /// asks.
    pub email_verified: bool,
    pub sending: bool,
    pub error: Option<String>,
}

impl MembershipDialog {
    /// Whether it shows: from the menu at once, after joining once the
    /// server turned out to ask something.
    pub fn shown(&self) -> bool {
        self.asked || self.form || (!self.loading && self.gate.is_some())
    }

    /// Whether the form has every answer it needs.
    pub fn form_ready(&self) -> bool {
        let Some(gate) = &self.gate else {
            return false;
        };
        gate.form.iter().enumerate().all(|(at, field)| {
            let answer = self.answers.get(at).unwrap_or(&MemberAnswer::Nothing);
            match field.kind {
                MemberFieldKind::Rules => *answer == MemberAnswer::Agreed,
                _ if !field.required => true,
                MemberFieldKind::Short | MemberFieldKind::Paragraph => {
                    matches!(answer, MemberAnswer::Text(typed) if !typed.trim().is_empty())
                }
                MemberFieldKind::Choice => matches!(answer, MemberAnswer::Choice(_)),
                MemberFieldKind::Verification => self.email_verified,
                MemberFieldKind::Unknown => true,
            }
        })
    }

    /// Whether a question has what it needs to go on: a choice, when it
    /// requires one.
    pub fn answered(&self, question: usize) -> bool {
        let Some(question) = self
            .gate
            .as_ref()
            .and_then(|gate| gate.questions.get(question))
        else {
            return true;
        };
        !question.required
            || question
                .options
                .iter()
                .any(|option| self.chosen.contains(&option.id))
    }
}

/// No Onboarding's answers: those picked before, and the first choice of
/// each question that requires one and has none.
pub(crate) fn skipped_choices(gate: &Membership) -> Vec<String> {
    let mut chosen = gate.chosen.clone();
    for question in &gate.questions {
        let answered = question
            .options
            .iter()
            .any(|option| chosen.contains(&option.id));
        if question.required
            && !answered
            && let Some(first) = question.options.first()
        {
            chosen.push(first.id.clone());
        }
    }
    chosen
}

impl Application {
    /// Opens Channels & Roles of a Discord server, from its menu.
    pub(super) fn open_membership(&mut self, server: String) -> Vec<Effect> {
        self.ask_membership(server, true, false)
    }

    /// Asks what a server just joined asks of its new members.
    pub(super) fn ask_membership(
        &mut self,
        server: String,
        asked: bool,
        form: bool,
    ) -> Vec<Effect> {
        if self.state.preview || !self.state.discord_online {
            return vec![];
        }
        let name = self
            .state
            .servers
            .iter()
            .find(|listed| listed.id == server)
            .map(|listed| listed.name.clone())
            .unwrap_or_default();
        #[cfg(feature = "discord")]
        let email_verified = self
            .discord
            .as_ref()
            .and_then(|discord| discord.account.as_ref())
            .is_some_and(|account| account.email_verified);
        #[cfg(not(feature = "discord"))]
        let email_verified = false;
        self.state.membership = Some(MembershipDialog {
            server: server.clone(),
            name,
            asked,
            form,
            loading: true,
            gate: None,
            step: MembershipStep::Nothing,
            answers: vec![],
            chosen: vec![],
            email_verified,
            sending: false,
            error: None,
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Membership { server, form },
        ))]
    }

    pub(super) fn membership_loaded(
        &mut self,
        server: String,
        result: Result<Membership, String>,
    ) -> Vec<Effect> {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| dialog.loading && dialog.server == server)
        else {
            return vec![];
        };
        dialog.loading = false;
        let gate = match result {
            Ok(gate) => gate,
            Err(error) => {
                if dialog.shown() {
                    dialog.error = Some(error);
                } else {
                    self.state.membership = None;
                }
                return vec![];
            }
        };
        if dialog.name.is_empty()
            && let Some(listed) = self.state.servers.iter().find(|listed| listed.id == server)
        {
            dialog.name.clone_from(&listed.name);
        }
        dialog.step = if !gate.form.is_empty() {
            MembershipStep::Form
        } else if !gate.questions.is_empty() {
            MembershipStep::Question(0)
        } else {
            MembershipStep::Nothing
        };
        // With no question to answer, a server just joined still says which
        // channels its new members follow.
        let defaults = (!dialog.asked && gate.questions.is_empty() && !gate.defaults.is_empty())
            .then(|| gate.defaults.clone());
        if dialog.step == MembershipStep::Nothing && !dialog.asked {
            self.state.membership = None;
            return self.follow_defaults(server, defaults);
        }
        dialog.answers = vec![MemberAnswer::Nothing; gate.form.len()];
        dialog.chosen.clone_from(&gate.chosen);
        // No Onboarding (Testcord 490): a server just joined that only asks
        // its questions gets the first choice of each it requires, sent at
        // once, and the dialog doesn't wait for anyone.
        let skip = crate::extras::no_onboarding()
            && !dialog.asked
            && dialog.step == MembershipStep::Question(0);
        if skip {
            dialog.chosen = skipped_choices(&gate);
            dialog.sending = true;
        }
        dialog.gate = Some(gate);
        if !skip {
            return self.follow_defaults(server, defaults);
        }
        self.onboarding_answers()
    }

    /// Follows the channels a server without questions gives its new
    /// members.
    fn follow_defaults(&self, server: String, defaults: Option<Vec<String>>) -> Vec<Effect> {
        let Some((flags, follow)) =
            defaults.and_then(|channels| self.follow_given(&server, true, channels))
        else {
            return vec![];
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ShowAllChannels {
                server,
                flags,
                follow,
            },
        ))]
    }

    /// The server's flags and the channels' that put `channels` in the
    /// channel list, as Discord's client leaves a server once its
    /// onboarding is done: one just `joined` lists only those, Show All
    /// Channels off; one that lists only the channels followed gets the new
    /// ones too. None when nothing changes.
    fn follow_given(
        &self,
        server: &str,
        joined: bool,
        channels: Vec<String>,
    ) -> Option<(u64, Vec<(String, u64)>)> {
        #[cfg(feature = "discord")]
        {
            // One just joined may not be listed yet: its settings are
            // Discord's default ones.
            let settings = self
                .discord_place(server)
                .map(|(known, _, _)| known.marks.notifications.clone())
                .unwrap_or_default();
            if !joined && !settings.follows_only() {
                return None;
            }
            let mut follow: Vec<(String, u64)> = Vec::new();
            for channel in channels {
                let known = settings.of(&channel);
                if !known.followed() && follow.iter().all(|(listed, _)| *listed != channel) {
                    let flags = known.follow_flags(true);
                    follow.push((channel, flags));
                }
            }
            (!follow.is_empty()).then(|| (settings.show_all_flags(false), follow))
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (server, joined, channels);
            None
        }
    }

    /// Sends the choices of the dialog, and the channels they give to
    /// follow: for a server just joined its default ones too, and later
    /// only those of the choices not picked before.
    fn onboarding_answers(&self) -> Vec<Effect> {
        let Some(dialog) = &self.state.membership else {
            return vec![];
        };
        let joined = !dialog.asked;
        let channels: Vec<String> = dialog.gate.as_ref().map_or_else(Vec::new, |gate| {
            let given = gate
                .questions
                .iter()
                .flat_map(|question| &question.options)
                .filter(|option| {
                    dialog.chosen.contains(&option.id)
                        && (joined || !gate.chosen.contains(&option.id))
                })
                .flat_map(|option| &option.channels);
            gate.defaults
                .iter()
                .filter(|_| joined)
                .chain(given)
                .cloned()
                .collect()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::AnswerOnboarding {
                follow: self.follow_given(&dialog.server, joined, channels),
                server: dialog.server.clone(),
                chosen: dialog.chosen.clone(),
            },
        ))]
    }

    /// Answers a field of the form, by its index.
    pub(super) fn answer_member_field(&mut self, index: usize, answer: MemberAnswer) {
        if let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| !dialog.sending)
            && let Some(slot) = dialog.answers.get_mut(index)
        {
            *slot = answer;
        }
    }

    /// Sends the form, once it has every answer it needs.
    pub(super) fn send_member_form(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.state.membership.as_mut().filter(|dialog| {
            !dialog.sending && dialog.step == MembershipStep::Form && dialog.form_ready()
        }) else {
            return vec![];
        };
        dialog.sending = true;
        dialog.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SendMemberForm {
                server: dialog.server.clone(),
                answers: dialog.answers.clone(),
            },
        ))]
    }

    pub(super) fn member_form_sent(&mut self, server: String, result: Result<bool, String>) {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| dialog.sending && dialog.server == server)
        else {
            return;
        };
        dialog.sending = false;
        match result {
            Err(error) => dialog.error = Some(error),
            Ok(false) => dialog.step = MembershipStep::Waiting,
            Ok(true) => {
                if dialog
                    .gate
                    .as_ref()
                    .is_some_and(|gate| !gate.questions.is_empty())
                {
                    dialog.step = MembershipStep::Question(0);
                } else {
                    self.state.membership = None;
                }
            }
        }
    }

    /// Picks a question's choice, or takes it back; picking one of a
    /// single-choice question takes back the others.
    pub(super) fn toggle_member_choice(&mut self, question: usize, option: String) {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| !dialog.sending)
        else {
            return;
        };
        let Some(asked) = dialog
            .gate
            .as_ref()
            .and_then(|gate| gate.questions.get(question))
        else {
            return;
        };
        if let Some(at) = dialog.chosen.iter().position(|id| *id == option) {
            dialog.chosen.remove(at);
            return;
        }
        if !asked.options.iter().any(|known| known.id == option) {
            return;
        }
        if asked.single {
            dialog
                .chosen
                .retain(|id| !asked.options.iter().any(|known| known.id == *id));
        }
        dialog.chosen.push(option);
    }

    /// Goes to a question, by its index: back always, on only once the
    /// questions before it are answered.
    pub(super) fn go_to_member_question(&mut self, question: usize) {
        let Some(dialog) = self.state.membership.as_mut() else {
            return;
        };
        let count = dialog.gate.as_ref().map_or(0, |gate| gate.questions.len());
        if question < count && (0..question).all(|before| dialog.answered(before)) {
            dialog.step = MembershipStep::Question(question);
        }
    }

    /// Sends the choices, once the required questions are answered.
    pub(super) fn finish_onboarding(&mut self) -> Vec<Effect> {
        let Some(dialog) =
            self.state.membership.as_mut().filter(|dialog| {
                !dialog.sending && matches!(dialog.step, MembershipStep::Question(_))
            })
        else {
            return vec![];
        };
        let count = dialog.gate.as_ref().map_or(0, |gate| gate.questions.len());
        if !(0..count).all(|question| dialog.answered(question)) {
            return vec![];
        }
        dialog.sending = true;
        dialog.error = None;
        self.onboarding_answers()
    }

    pub(super) fn onboarding_answered(&mut self, server: String, result: Result<(), String>) {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| dialog.sending && dialog.server == server)
        else {
            return;
        };
        dialog.sending = false;
        match result {
            Ok(()) => self.state.membership = None,
            Err(error) => dialog.error = Some(error),
        }
    }

    /// Withdraw, on the waiting step: its question, or back from it.
    pub(super) fn ask_withdraw(&mut self, ask: bool) {
        if let Some(dialog) = self.state.membership.as_mut().filter(|dialog| {
            !dialog.sending
                && matches!(
                    dialog.step,
                    MembershipStep::Waiting | MembershipStep::Withdraw
                )
        }) {
            dialog.step = if ask {
                MembershipStep::Withdraw
            } else {
                MembershipStep::Waiting
            };
        }
    }

    /// Takes the application back, once Withdraw's question is answered.
    pub(super) fn withdraw_application(&mut self) -> Vec<Effect> {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| !dialog.sending && dialog.step == MembershipStep::Withdraw)
        else {
            return vec![];
        };
        dialog.sending = true;
        dialog.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::WithdrawApplication {
                server: dialog.server.clone(),
            },
        ))]
    }

    pub(super) fn application_withdrawn(&mut self, server: String, result: Result<(), String>) {
        let Some(dialog) = self
            .state
            .membership
            .as_mut()
            .filter(|dialog| dialog.sending && dialog.server == server)
        else {
            return;
        };
        dialog.sending = false;
        match result {
            Ok(()) => self.state.membership = None,
            Err(error) => dialog.error = Some(error),
        }
    }

    /// Opens a server's Server Guide, by the server's id.
    pub(super) fn open_server_guide(&mut self, server: String) -> Vec<Effect> {
        if self.state.preview || !self.state.discord_online {
            return vec![];
        }
        let name = self
            .state
            .servers
            .iter()
            .find(|listed| listed.id == server)
            .map(|listed| listed.name.clone())
            .unwrap_or_default();
        self.state.server_guide = Some(GuideDialog {
            server: server.clone(),
            name,
            guide: None,
            loading: true,
            error: None,
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ServerGuide { server },
        ))]
    }

    pub(super) fn server_guide_loaded(
        &mut self,
        server: String,
        result: Result<Option<ServerGuide>, String>,
    ) {
        let Some(dialog) = self
            .state
            .server_guide
            .as_mut()
            .filter(|dialog| dialog.server == server)
        else {
            return;
        };
        if !dialog.loading {
            // The same guide, its authors named since.
            if let (Some(shown), Ok(Some(guide))) = (&mut dialog.guide, result) {
                shown.authors = guide.authors;
            }
            return;
        }
        dialog.loading = false;
        match result {
            Ok(guide) => dialog.guide = guide,
            Err(error) => dialog.error = Some(error),
        }
    }

    /// One of the Server Guide's tasks or resource pages: its channel,
    /// by Discord id, opened in place of the guide.
    pub(super) fn guide_channel(&mut self, channel: String) -> Vec<Effect> {
        let Some(dialog) = self.state.server_guide.take() else {
            return vec![];
        };
        let Some(guild) = discord::parse_server(&dialog.server) else {
            return vec![];
        };
        let room = discord::room_id(guild, &channel);
        // A task to visit a channel is done as it opens, one to talk there
        // once a message goes.
        let task = dialog.guide.as_ref().and_then(|guide| {
            guide
                .actions
                .iter()
                .find(|task| task.channel == channel && !task.done)
        });
        self.state.guide_task = task.filter(|task| task.chat).map(|_| room.clone());
        let visited = task.is_some_and(|task| !task.chat);
        let mut effects = self.dispatch(Action::Open(room.clone()));
        if visited && self.state.selected.as_deref() == Some(room.as_str()) {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GuideTaskDone {
                    server: dialog.server.clone(),
                    channel,
                },
            )));
        }
        effects
    }

    /// The Server Guide's task done by talking in `room`, if one waits for
    /// it, once `effects` send a message there.
    pub(super) fn guide_talked(&mut self, room: &str, effects: &mut Vec<Effect>) {
        let sends = |effect: &Effect| matches!(effect, Effect::Backend(Command::Send { room: to, .. }) if to == room);
        if self.state.guide_task.as_deref() != Some(room) || !effects.iter().any(sends) {
            return;
        }
        self.state.guide_task = None;
        if let Some((guild, channel)) = discord::parse_room(room) {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GuideTaskDone {
                    server: discord::server_id(guild),
                    channel: channel.to_owned(),
                },
            )));
        }
    }

    /// Opens the server in Discord's web app, where its form waits, when
    /// BACKCORD couldn't load it.
    pub(super) fn open_membership_in_browser(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.state.membership.take() else {
            return vec![];
        };
        let guild = discord::parse_server(&dialog.server).unwrap_or_default();
        vec![Effect::OpenPage(format!(
            "https://discord.com/channels/{guild}"
        ))]
    }
}

#[cfg(test)]
mod no_onboarding_tests {
    use super::*;
    use crate::chat::{MemberOption, MemberQuestion};

    fn question(id: &str, required: bool, options: &[&str]) -> MemberQuestion {
        MemberQuestion {
            id: id.into(),
            title: id.into(),
            single: false,
            required,
            dropdown: false,
            options: options
                .iter()
                .map(|option| MemberOption {
                    id: (*option).into(),
                    title: (*option).into(),
                    description: None,
                    emoji: None,
                    emoji_picture: None,
                    channels: vec![],
                    roles: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn required_questions_get_their_first_choice() {
        let gate = Membership {
            description: None,
            form: vec![],
            questions: vec![
                question("q1", true, &["a", "b"]),
                question("q2", false, &["c"]),
                question("q3", true, &["d", "e"]),
            ],
            chosen: vec!["e".into()],
            defaults: vec![],
        };
        assert_eq!(skipped_choices(&gate), ["e", "a"]);
    }
}
