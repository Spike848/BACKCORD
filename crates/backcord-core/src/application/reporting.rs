//! Reporting a message or a person to Discord, from the message's menu, a
//! person's menu or their profile. Discord's client doesn't know the
//! questions of a report: it asks for the report menu (a tree of nodes) and
//! shows what the menu says, so this reads the menu as Discord sent it and
//! the window draws the node the person is at, its choices, answers and
//! button. What goes back is the way through the menu (the node ids), the
//! answers of the elements the menu says to send, and what is reported, as
//! docs.discord.food's Reports V3 has it, posted to the menu's own
//! `postback_url`. Once Discord takes it, the menu's success node shows,
//! with what more the person can do (block, ignore, delete the message).
//! See "Reports" in docs/discord/people.md.

use std::{collections::BTreeMap, sync::Arc};

use serde_json::{Value, json};

use super::*;
use crate::chat::{ReportAnswer, ReportAsk};

/// The report menu, as Discord sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    /// The type of report (`message`, `user`): what its postback is for.
    pub name: String,
    pub variant: String,
    pub version: String,
    pub language: Option<String>,
    pub postback: String,
    pub root: u32,
    pub success: u32,
    pub fail: u32,
    nodes: BTreeMap<u32, Node>,
}

/// A step of the menu: a question with choices, or answers to give and a
/// button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    pub header: String,
    pub subheader: Option<String>,
    pub info: Option<String>,
    /// The choices that lead on: their words and the node each goes to.
    pub children: Vec<(String, u32)>,
    pub elements: Vec<Element>,
    pub button: Option<Button>,
    /// A node that submits the report says what kind it is.
    pub report_type: Option<String>,
    /// At least one choice of each checkbox is needed to go on.
    pub multi_select_required: bool,
    /// The report is sent on arriving, with nothing more to do.
    pub auto_submit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// On to a node.
    Next(u32),
    Submit,
    /// Leaves, the report done.
    Done,
    /// Leaves without a report.
    Cancel,
}

/// Something a node shows or asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub kind: ElementKind,
    /// Its answer goes with the report.
    pub submit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElementKind {
    Checkbox(Vec<Choice>),
    Dropdown {
        title: String,
        /// Each option's value and label.
        options: Vec<(String, String)>,
    },
    FreeText(FreeText),
    Text {
        header: String,
        body: String,
    },
    /// A number to text for help.
    TextLine {
        title: String,
        body: String,
        sms: String,
        sms_body: Option<String>,
    },
    Link {
        url: String,
        text: String,
        about: Option<String>,
    },
    /// What the success and the fail nodes say.
    Success,
    Fail,
    /// The way the person came through the menu.
    Breadcrumbs,
    /// More the person can do, once the report is sent.
    Remedy(Remedy),
    /// The message or the person reported, as the node shows it.
    Preview(Preview),
    /// An element this client doesn't draw.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub label: String,
    pub about: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeText {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub placeholder: Option<String>,
    pub rows: u32,
    /// How many characters it takes; 0 for no limit said.
    pub limit: usize,
}

/// What the person can do besides reporting, as the success node offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    Block,
    Ignore,
    DeleteMessage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    Message,
    User,
}

/// Whether a remedy is on offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Not for this report, or no longer possible.
    No,
    Open,
    /// Already so.
    Taken,
}

fn string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn some(value: &Value) -> Option<String> {
    Some(string(value)).filter(|text| !text.is_empty())
}

fn id(value: &Value) -> Option<u32> {
    match value {
        Value::Number(number) => number.as_u64()?.try_into().ok(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

impl Menu {
    /// The menu in Discord's JSON, or none when it hasn't what a walk needs:
    /// the root, success and fail nodes.
    pub fn parse(value: &Value) -> Option<Self> {
        let nodes: BTreeMap<u32, Node> = value
            .get("nodes")?
            .as_object()?
            .iter()
            .filter_map(|(key, node)| {
                let node = Node::parse(node, key.parse().ok())?;
                Some((node.id, node))
            })
            .collect();
        let menu = Self {
            name: some(&value["name"])?,
            variant: string(&value["variant"]),
            version: string(&value["version"]),
            language: some(&value["language"]),
            postback: some(&value["postback_url"])?,
            root: id(&value["root_node_id"])?,
            success: id(&value["success_node_id"])?,
            fail: id(&value["fail_node_id"])?,
            nodes,
        };
        [menu.root, menu.success, menu.fail]
            .iter()
            .all(|node| menu.nodes.contains_key(node))
            .then_some(menu)
    }

    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.get(&id)
    }
}

impl Node {
    fn parse(value: &Value, key: Option<u32>) -> Option<Self> {
        let id = id(&value["id"]).or(key)?;
        let children = value["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|child| match child {
                Value::Array(pair) => Some((string(pair.first()?), id_of(pair.get(1)?)?)),
                Value::Object(_) => {
                    Some((string(&child["name"]), id_of(&child["target_node_id"])?))
                }
                _ => None,
            })
            .collect();
        let target = id_of(&value["button"]["target"]);
        let button = match value["button"]["type"].as_str() {
            Some("next") => target.map(Button::Next),
            Some("submit") => Some(Button::Submit),
            Some("done") => Some(Button::Done),
            Some("cancel") => Some(Button::Cancel),
            _ => None,
        };
        Some(Self {
            id,
            header: string(&value["header"]),
            subheader: some(&value["subheader"]),
            info: some(&value["info"]),
            children,
            elements: value["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Element::parse)
                .collect(),
            button,
            report_type: some(&value["report_type"]),
            multi_select_required: value["is_multi_select_required"].as_bool() == Some(true),
            auto_submit: value["is_auto_submit"].as_bool() == Some(true),
        })
    }

    /// The element called `name`.
    pub fn element(&self, name: &str) -> Option<&Element> {
        self.elements.iter().find(|element| element.name == name)
    }
}

fn id_of(value: &Value) -> Option<u32> {
    id(value)
}

impl Element {
    fn parse(value: &Value) -> Option<Self> {
        let data = &value["data"];
        let kind = match value["type"].as_str()? {
            "checkbox" => ElementKind::Checkbox(
                data.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|choice| match choice {
                        Value::Array(parts) => Some(Choice {
                            name: string(parts.first()?),
                            label: string(parts.get(1)?),
                            about: parts.get(2).and_then(some),
                        }),
                        Value::Object(_) => Some(Choice {
                            name: some(&choice["name"])?,
                            label: string(&choice["label"]),
                            about: some(&choice["description"]),
                        }),
                        _ => None,
                    })
                    .collect(),
            ),
            "dropdown" => ElementKind::Dropdown {
                title: string(&data["title"]),
                options: data["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|option| Some((some(&option["value"])?, string(&option["label"]))))
                    .collect(),
            },
            "free_text" => ElementKind::FreeText(FreeText {
                title: some(&data["title"]),
                subtitle: some(&data["subtitle"]),
                placeholder: some(&data["placeholder"]),
                rows: id(&data["rows"]).unwrap_or(1).clamp(1, 12),
                limit: id(&data["character_limit"]).unwrap_or(0) as usize,
            }),
            "text" => ElementKind::Text {
                header: string(&data["header"]),
                body: string(&data["body"]),
            },
            "text_line_resource" => ElementKind::TextLine {
                title: string(&data["title"]),
                body: string(&data["body"]),
                sms: string(&data["sms"]),
                sms_body: some(&data["sms_body"]),
            },
            "external_link" => ElementKind::Link {
                url: some(&data["url"])?,
                text: string(&data["link_text"]),
                about: some(&data["link_description"]),
            },
            "success" => ElementKind::Success,
            "fail" => ElementKind::Fail,
            "breadcrumbs" => ElementKind::Breadcrumbs,
            "block_users" => ElementKind::Remedy(Remedy::Block),
            "ignore_users" => ElementKind::Remedy(Remedy::Ignore),
            "delete_message" => ElementKind::Remedy(Remedy::DeleteMessage),
            "message_preview" => ElementKind::Preview(Preview::Message),
            "user_preview" => ElementKind::Preview(Preview::User),
            _ => ElementKind::Other,
        };
        Some(Self {
            name: string(&value["name"]),
            kind,
            submit: value["should_submit_data"].as_bool() == Some(true),
        })
    }
}

/// What is reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportTarget {
    /// A sent Discord message: its room and item, and Discord's ids of its
    /// channel and itself, and its author's.
    Message {
        room: String,
        item: String,
        channel: String,
        message: String,
        author: String,
    },
    /// A person, from a menu (`profile` false) or their profile.
    User { user: String, profile: bool },
}

impl ReportTarget {
    /// The type of report menu it takes.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message { .. } => "message",
            Self::User { .. } => "user",
        }
    }

    /// The person it concerns: who the message is from, or who's reported.
    pub fn subject(&self) -> &str {
        match self {
            Self::Message { author, .. } => author,
            Self::User { user, .. } => user,
        }
    }
}

/// Why the person can't go on, or the report didn't go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportProblem {
    /// A dropdown is still unanswered.
    Choose,
    /// A checkbox needs at least one choice.
    AtLeastOne,
    /// The menu isn't the report's kind, or the report has no ids.
    Unsendable,
    /// Discord didn't take the report.
    Refused(String),
}

/// How far the walk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Asking,
    /// The report is on its way.
    Sending,
    /// Discord took it: the menu's success node shows.
    Sent,
    /// Discord didn't: the menu's fail node shows.
    Refused,
}

/// The person's way through the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Walk {
    pub menu: Arc<Menu>,
    /// The nodes passed, the root first and the one shown last.
    pub path: Vec<u32>,
    /// What's answered, by the element's name: the checkboxes ticked, the
    /// dropdown's value or the text typed.
    pub answers: BTreeMap<String, Vec<String>>,
    pub step: Step,
    pub problem: Option<ReportProblem>,
    /// What the person did of what the success node offers.
    pub done: Vec<Remedy>,
}

impl Walk {
    fn new(menu: Menu) -> Self {
        Self {
            path: vec![menu.root],
            menu: Arc::new(menu),
            answers: BTreeMap::new(),
            step: Step::Asking,
            problem: None,
            done: Vec::new(),
        }
    }

    /// The node shown: where the person is, or the success or fail node
    /// once the report is answered.
    pub fn node(&self) -> Option<&Node> {
        let id = match self.step {
            Step::Sent => self.menu.success,
            Step::Refused => self.menu.fail,
            Step::Asking | Step::Sending => *self.path.last()?,
        };
        self.menu.node(id)
    }

    /// The choices of the shown node's checkbox or dropdown, answered.
    pub fn answer(&self, element: &str) -> &[String] {
        self.answers.get(element).map_or(&[], Vec::as_slice)
    }

    /// Whether the person may go on from the shown node.
    fn ready(&self) -> Result<(), ReportProblem> {
        let node = self.node().ok_or(ReportProblem::Unsendable)?;
        for element in &node.elements {
            match &element.kind {
                ElementKind::Dropdown { .. } if self.answer(&element.name).is_empty() => {
                    return Err(ReportProblem::Choose);
                }
                ElementKind::Checkbox(_)
                    if node.multi_select_required && self.answer(&element.name).is_empty() =>
                {
                    return Err(ReportProblem::AtLeastOne);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The report's body, as docs.discord.food's Submit Report Menu has it:
    /// what the menu says came back, the nodes passed, the answers of the
    /// elements of those nodes that the menu says to send, and what is
    /// reported, by the id its type needs.
    fn body(&self, target: &ReportTarget) -> Result<Value, ReportProblem> {
        let menu = &self.menu;
        let mut body = json!({
            "version": menu.version,
            "variant": menu.variant,
            "name": menu.name,
            "language": menu.language.as_deref().unwrap_or("en"),
            "breadcrumbs": self.path,
        });
        let elements: serde_json::Map<String, Value> = self
            .path
            .iter()
            .filter_map(|node| menu.node(*node))
            .flat_map(|node| &node.elements)
            .filter(|element| element.submit)
            .filter_map(|element| {
                let answered: Vec<String> = match element.kind {
                    ElementKind::FreeText(_) => self
                        .answer(&element.name)
                        .iter()
                        .map(|text| text.trim().to_owned())
                        .filter(|text| !text.is_empty())
                        .collect(),
                    _ => self.answer(&element.name).to_vec(),
                };
                (!answered.is_empty()).then(|| (element.name.clone(), json!(answered)))
            })
            .collect();
        body["elements"] = Value::Object(elements);
        match (menu.name.as_str(), target) {
            (
                "message",
                ReportTarget::Message {
                    channel, message, ..
                },
            ) => {
                body["channel_id"] = json!(channel);
                body["message_id"] = json!(message);
            }
            // Discord's UserProfileReportSubmission refuses a report without
            // `user_id` ("none is not an allowed value"); docs.discord.food
            // names only `reported_user_id`, which Discord takes as well.
            ("user", ReportTarget::User { user, .. }) => {
                body["user_id"] = json!(user);
                body["reported_user_id"] = json!(user);
            }
            _ => return Err(ReportProblem::Unsendable),
        }
        Ok(body)
    }
}

/// Where the report dialog is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportStage {
    /// Asking Discord for the menu.
    Loading,
    /// The menu didn't come, or isn't one this client can walk.
    Failed(String),
    Walking(Walk),
}

/// The report dialog, while it's open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDialog {
    pub target: ReportTarget,
    /// The message's author or the person reported, as the dialog names
    /// them.
    pub name: String,
    pub stage: ReportStage,
}

/// What's done in the report dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportInput {
    /// The choice of the node, by its place.
    Choose(usize),
    /// The node's Next button.
    Next,
    Back,
    /// A dropdown's option, by its value.
    Pick {
        element: String,
        value: String,
    },
    /// A checkbox's choice, by its name.
    Toggle {
        element: String,
        name: String,
    },
    Text {
        element: String,
        text: String,
    },
    /// The node's Submit Report button.
    Submit,
    /// One of the success node's offers.
    Remedy(Remedy),
    Close,
}

impl AppState {
    /// Whether a message's menu offers Report Message: a message another
    /// person sent, delivered, in a Discord channel or DM, while signed in
    /// to Discord.
    pub fn may_report_message(&self, item: &str) -> bool {
        self.report_target_of(item).is_some()
    }

    /// Whether a person's menu or profile offers a report: another
    /// Discord user, while signed in to Discord.
    pub fn may_report_user(&self, user: &str) -> bool {
        !self.preview
            && self.discord_user.is_some()
            && !user.starts_with('@')
            && user.bytes().all(|byte| byte.is_ascii_digit())
            && !user.is_empty()
            && self.relation(user) != Relation::Me
    }

    fn report_target_of(&self, item: &str) -> Option<ReportTarget> {
        if self.preview || self.discord_user.is_none() {
            return None;
        }
        let (_, id) = self.message_link(item)?;
        let message = self.message(item)?;
        let author = discord::sender_user(&message.sender)?;
        if message.own || author.is_empty() || Some(author) == self.discord_user.as_deref() {
            return None;
        }
        let room = self.room_of(item)?;
        Some(ReportTarget::Message {
            room: room.to_owned(),
            item: item.to_owned(),
            channel: network_id(room).to_owned(),
            message: id,
            author: author.to_owned(),
        })
    }

    /// Whether the success node's offer is on, taken or not for this
    /// report.
    pub fn report_offer(&self, remedy: Remedy) -> Offer {
        let Some(dialog) = &self.report else {
            return Offer::No;
        };
        let taken =
            matches!(&dialog.stage, ReportStage::Walking(walk) if walk.done.contains(&remedy));
        let subject = dialog.target.subject();
        match remedy {
            Remedy::Block if taken || self.is_blocked(subject) => Offer::Taken,
            Remedy::Block => Offer::Open,
            Remedy::Ignore if taken || self.discord_ignored.iter().any(|one| one == subject) => {
                Offer::Taken
            }
            Remedy::Ignore if self.is_blocked(subject) => Offer::No,
            Remedy::Ignore => Offer::Open,
            Remedy::DeleteMessage => match &dialog.target {
                ReportTarget::Message { item, .. } => match self.message(item) {
                    _ if taken => Offer::Taken,
                    Some(message) if message.can_delete && !message.deleted => Offer::Open,
                    Some(message) if message.deleted => Offer::Taken,
                    _ => Offer::No,
                },
                ReportTarget::User { .. } => Offer::No,
            },
        }
    }
}

impl Application {
    /// Opens the dialog for a message, and asks Discord for the message
    /// report menu.
    pub(super) fn ask_report_message(&mut self, item: String) -> Vec<Effect> {
        let Some(target) = self.state.report_target_of(&item) else {
            return vec![];
        };
        let name = self
            .state
            .message(&item)
            .map(|message| message.author.clone())
            .unwrap_or_default();
        self.open_report(target, name)
    }

    /// Opens the dialog for a person, and asks Discord for the user report
    /// menu; `profile` when it's from their profile.
    pub(super) fn ask_report_user(&mut self, user: String, profile: bool) -> Vec<Effect> {
        if !self.state.may_report_user(&user) {
            return vec![];
        }
        let name = self
            .state
            .person(&user)
            .map(|person| person.name)
            .or_else(|| {
                self.state
                    .friends
                    .iter()
                    .find(|friend| friend.id == user)
                    .map(|friend| friend.name.clone())
            })
            .unwrap_or_else(|| user.clone());
        self.open_report(ReportTarget::User { user, profile }, name)
    }

    fn open_report(&mut self, target: ReportTarget, name: String) -> Vec<Effect> {
        let kind = target.kind().to_owned();
        self.state.report = Some(ReportDialog {
            target,
            name,
            stage: ReportStage::Loading,
        });
        vec![Effect::Backend(Command::Discord(DiscordCommand::Report(
            ReportAsk::Menu(kind),
        )))]
    }

    pub(super) fn report_input(&mut self, input: ReportInput) -> Vec<Effect> {
        if input == ReportInput::Close {
            self.state.report = None;
            return vec![];
        }
        if let ReportInput::Remedy(remedy) = input {
            return self.report_remedy(remedy);
        }
        let Some(ReportDialog {
            stage: ReportStage::Walking(walk),
            ..
        }) = &mut self.state.report
        else {
            return vec![];
        };
        // A report on its way, or answered, takes only Back after a refusal.
        match (walk.step, &input) {
            (Step::Asking, _) => {}
            (Step::Refused, ReportInput::Back) => {
                walk.step = Step::Asking;
                walk.problem = None;
                return vec![];
            }
            _ => return vec![],
        }
        walk.problem = None;
        let Some(node) = walk.node().cloned() else {
            return vec![];
        };
        let arrived = match input {
            ReportInput::Choose(index) => node.children.get(index).map(|(_, to)| *to),
            ReportInput::Next => match node.button {
                Some(Button::Next(to)) => match walk.ready() {
                    Ok(()) => Some(to),
                    Err(problem) => {
                        walk.problem = Some(problem);
                        None
                    }
                },
                _ => None,
            },
            ReportInput::Back => {
                if walk.path.len() > 1 {
                    walk.path.pop();
                    for element in &node.elements {
                        walk.answers.remove(&element.name);
                    }
                }
                None
            }
            ReportInput::Pick { element, value } => {
                if let Some(Element {
                    kind: ElementKind::Dropdown { options, .. },
                    ..
                }) = node.element(&element)
                    && options.iter().any(|(option, _)| *option == value)
                {
                    walk.answers.insert(element, vec![value]);
                }
                None
            }
            ReportInput::Toggle { element, name } => {
                if let Some(Element {
                    kind: ElementKind::Checkbox(choices),
                    ..
                }) = node.element(&element)
                    && choices.iter().any(|choice| choice.name == name)
                {
                    let ticked = walk.answers.entry(element).or_default();
                    match ticked.iter().position(|one| *one == name) {
                        Some(at) => {
                            ticked.remove(at);
                        }
                        None => ticked.push(name),
                    }
                }
                None
            }
            ReportInput::Text { element, text } => {
                if let Some(Element {
                    kind: ElementKind::FreeText(free),
                    ..
                }) = node.element(&element)
                {
                    let text: String = match free.limit {
                        0 => text,
                        limit => text.chars().take(limit).collect(),
                    };
                    walk.answers.insert(element, vec![text]);
                }
                None
            }
            ReportInput::Submit => {
                if node.button != Some(Button::Submit) {
                    return vec![];
                }
                return self.submit_report();
            }
            ReportInput::Remedy(_) | ReportInput::Close => None,
        };
        let Some(to) = arrived.filter(|to| walk.menu.node(*to).is_some()) else {
            return vec![];
        };
        walk.path.push(to);
        if walk.node().is_some_and(|node| node.auto_submit) {
            return self.submit_report();
        }
        vec![]
    }

    /// Posts the report the walk has come to.
    fn submit_report(&mut self) -> Vec<Effect> {
        let Some(ReportDialog {
            target,
            stage: ReportStage::Walking(walk),
            ..
        }) = &mut self.state.report
        else {
            return vec![];
        };
        if let Err(problem) = walk.ready() {
            walk.problem = Some(problem);
            return vec![];
        }
        let body = match walk.body(target) {
            Ok(body) => body,
            Err(problem) => {
                walk.problem = Some(problem);
                return vec![];
            }
        };
        walk.step = Step::Sending;
        self.report_asks += 1;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Report(
            ReportAsk::Submit {
                postback: walk.menu.postback.clone(),
                kind: walk.menu.name.clone(),
                body,
                ask: self.report_asks,
            },
        )))]
    }

    /// Does one of what the success node offers: blocks or ignores the
    /// person, or deletes the message.
    fn report_remedy(&mut self, remedy: Remedy) -> Vec<Effect> {
        if self.state.report_offer(remedy) != Offer::Open {
            return vec![];
        }
        let Some(ReportDialog {
            target,
            stage: ReportStage::Walking(walk),
            ..
        }) = &mut self.state.report
        else {
            return vec![];
        };
        // Only what the success node shows.
        let offered = walk.step == Step::Sent
            && walk.node().is_some_and(|node| {
                node.elements
                    .iter()
                    .any(|element| element.kind == ElementKind::Remedy(remedy))
            });
        if !offered {
            return vec![];
        }
        walk.done.push(remedy);
        let (subject, item) = match target {
            ReportTarget::Message { author, item, .. } => (author.clone(), Some(item.clone())),
            ReportTarget::User { user, .. } => (user.clone(), None),
        };
        match (remedy, item) {
            (Remedy::Block, _) => {
                self.change_relationship(subject, chat::RelationshipChange::Block, "ContextMenu")
            }
            (Remedy::Ignore, _) => {
                self.change_relationship(subject, chat::RelationshipChange::Ignore, "ContextMenu")
            }
            (Remedy::DeleteMessage, Some(item)) => self.delete_now(item),
            (Remedy::DeleteMessage, None) => vec![],
        }
    }

    /// Takes in Discord's answer: the menu to walk, or whether the report
    /// went.
    pub(super) fn report_answered(&mut self, answer: ReportAnswer) {
        let last = self.report_asks;
        let Some(dialog) = &mut self.state.report else {
            return;
        };
        match (answer, &mut dialog.stage) {
            (ReportAnswer::Menu { kind, result }, stage @ ReportStage::Loading)
                if kind == dialog.target.kind() =>
            {
                *stage = match result {
                    Ok(value) => match Menu::parse(&value) {
                        Some(menu) if menu.name == kind => ReportStage::Walking(Walk::new(menu)),
                        _ => ReportStage::Failed("Discord's report menu wasn't understood.".into()),
                    },
                    Err(why) => {
                        tracing::info!(why, "the report menu didn't come");
                        ReportStage::Failed(why)
                    }
                };
            }
            // An earlier dialog's report isn't this one's.
            (ReportAnswer::Sent { ask, result }, ReportStage::Walking(walk))
                if walk.step == Step::Sending && ask == last =>
            {
                match result {
                    Ok(()) => walk.step = Step::Sent,
                    Err(why) => {
                        tracing::info!(why, "Discord didn't take the report");
                        walk.step = Step::Refused;
                        walk.problem = Some(ReportProblem::Refused(why));
                    }
                }
            }
            _ => {}
        }
    }
}
