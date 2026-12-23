//! Discord's App Directory, a screen of the DM list: apps searched by
//! words and category a page at a time, and an app's page (its
//! description, screenshots, popular commands and links) with Add to
//! Server and Add to My Apps, which open the authorization dialog of an
//! authorization link (`oauth.rs`), so nothing is added before its own
//! Authorize. An app that installs only from its own page opens that page.
//! See "App Directory" in docs/discord/README.md.

use super::*;
use crate::chat::{
    DirectoryAnswer, DirectoryApp, DirectoryAsk, DirectoryCategory, DirectoryListing, DirectoryPage,
};

/// The App Directory, as its screen shows it.
#[derive(Clone, Debug, Default)]
pub struct AppDirectory {
    pub categories: Loaded<Vec<DirectoryCategory>>,
    /// What's typed in its search, sent with Enter.
    pub query: String,
    /// The category shown, or all.
    pub category: Option<u64>,
    /// The search the results are of: its words, category and page.
    pub asked: Option<(String, Option<u64>, u32)>,
    pub results: Loaded<DirectoryPage>,
    /// The app whose page is open, by id, and its page once read.
    pub app: Option<(String, Loaded<DirectoryApp>)>,
}

impl AppDirectory {
    /// The page of the results shown, from 1.
    pub fn page(&self) -> u32 {
        self.asked.as_ref().map_or(1, |(_, _, page)| *page)
    }

    /// The words the results are of, which its pages keep whatever is
    /// typed since.
    fn asked_words(&self) -> String {
        self.asked
            .as_ref()
            .map_or_else(String::new, |(words, _, _)| words.clone())
    }
}

/// Input of the App Directory's screen.
#[derive(Clone, Debug)]
pub enum DirectoryInput {
    /// Read the categories and the first page, unless they're there.
    Load,
    /// The search's words, as typed.
    Type(String),
    /// Search for what's typed, from the first page.
    Search,
    Category(Option<u64>),
    /// Show this page of the results.
    Page(u32),
    /// Ask again for what didn't come: the open app's page, or the results.
    Retry,
    /// Open an app's page, by id, or go back to the results.
    Open(Option<String>),
    /// Add the open app to a server, or to this account.
    Add {
        account: bool,
    },
    /// Open the open app's own install page, or one of its links.
    Link(String),
}

fn ask(ask: DirectoryAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(
        DiscordCommand::AppDirectory(ask),
    ))]
}

impl Application {
    pub(super) fn directory_input(&mut self, input: DirectoryInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let directory = &mut self.state.app_directory;
        match input {
            DirectoryInput::Load => {
                let mut effects = vec![];
                if preview {
                    directory
                        .categories
                        .value
                        .get_or_insert_with(preview_categories);
                    if directory.results.value.is_none() {
                        directory.asked = Some((String::new(), None, 1));
                        directory.results.value = Some(preview_page(None));
                    }
                    return effects;
                }
                if directory.categories.value.is_none() && directory.categories.start() {
                    effects.extend(ask(DirectoryAsk::Categories));
                }
                if directory.asked.is_none() {
                    let words = directory.query.trim().to_owned();
                    effects.extend(self.directory_search(words, 1));
                }
                effects
            }
            DirectoryInput::Type(words) => {
                directory.query = words
                    .chars()
                    .take(backcord_discord::app_directory::QUERY_LENGTH)
                    .collect();
                vec![]
            }
            DirectoryInput::Search => {
                let words = directory.query.trim().to_owned();
                self.directory_search(words, 1)
            }
            DirectoryInput::Category(category) => {
                directory.category = category;
                let words = directory.query.trim().to_owned();
                self.directory_search(words, 1)
            }
            DirectoryInput::Page(page) => {
                let last = directory
                    .results
                    .value
                    .as_ref()
                    .map_or(1, |found| found.pages);
                if page == 0 || page > last {
                    return vec![];
                }
                let words = directory.asked_words();
                self.directory_search(words, page)
            }
            DirectoryInput::Retry => match &directory.app {
                Some((id, _)) => {
                    let id = id.clone();
                    self.directory_input(DirectoryInput::Open(Some(id)))
                }
                None => {
                    let (words, page) = (directory.asked_words(), directory.page());
                    let mut effects = self.directory_search(words, page);
                    effects.extend(self.directory_input(DirectoryInput::Load));
                    effects
                }
            },
            DirectoryInput::Open(None) => {
                directory.app = None;
                vec![]
            }
            DirectoryInput::Open(Some(id)) => {
                let mut page = Loaded::default();
                if preview {
                    page.value = preview_app(&id);
                    directory.app = Some((id, page));
                    return vec![];
                }
                page.start();
                directory.app = Some((id.clone(), page));
                ask(DirectoryAsk::App(id))
            }
            DirectoryInput::Add { account } => {
                let Some((id, page)) = directory.app.as_ref() else {
                    return vec![];
                };
                let Some(app) = page.value.as_ref() else {
                    return vec![];
                };
                match app.install.query(id, account) {
                    Some(query) => self.open_oauth_link(query),
                    None => app
                        .install
                        .custom_url
                        .clone()
                        .map(Effect::OpenPage)
                        .into_iter()
                        .collect(),
                }
            }
            DirectoryInput::Link(url) => {
                // Only the open app's own addresses, which are https.
                let known = directory
                    .app
                    .as_ref()
                    .and_then(|(_, page)| page.value.as_ref())
                    .is_some_and(|app| {
                        app.install.custom_url.as_deref() == Some(url.as_str())
                            || app.links.iter().any(|(_, link)| *link == url)
                    });
                if known {
                    vec![Effect::OpenPage(url)]
                } else {
                    vec![]
                }
            }
        }
    }

    /// Asks for a page of the apps `query` finds, in the category chosen.
    fn directory_search(&mut self, query: String, page: u32) -> Vec<Effect> {
        let preview = self.state.preview;
        let directory = &mut self.state.app_directory;
        let asked = (query.clone(), directory.category, page);
        directory.app = None;
        directory.asked = Some(asked);
        directory.results = Loaded::default();
        if preview {
            let mut found = preview_page(directory.category);
            let words = query.to_lowercase();
            found.apps.retain(|app| {
                app.name.to_lowercase().contains(&words)
                    || app.summary.to_lowercase().contains(&words)
            });
            directory.results.value = Some(found);
            return vec![];
        }
        directory.results.start();
        ask(DirectoryAsk::Search {
            query,
            category: directory.category,
            page,
        })
    }

    pub(super) fn directory_answered(&mut self, answer: DirectoryAnswer) -> Vec<Effect> {
        let directory = &mut self.state.app_directory;
        match answer {
            DirectoryAnswer::Categories(result) => directory.categories.finish(result),
            DirectoryAnswer::Searched {
                query,
                category,
                page,
                result,
            } => {
                // Only the newest search's answer shows.
                if directory.asked == Some((query, category, page)) {
                    directory.results.finish(result);
                }
            }
            DirectoryAnswer::App { id, result } => {
                if let Some((open, page)) = directory.app.as_mut()
                    && *open == id
                {
                    page.finish(*result);
                }
            }
        }
        vec![]
    }
}

/// The preview's categories.
fn preview_categories() -> Vec<DirectoryCategory> {
    vec![
        DirectoryCategory {
            id: 1,
            name: "Games".into(),
        },
        DirectoryCategory {
            id: 2,
            name: "Moderation".into(),
        },
    ]
}

/// The preview's apps, in a category or all.
fn preview_page(category: Option<u64>) -> DirectoryPage {
    let app = |id: &str, name: &str, summary: &str, servers, category: &str| DirectoryListing {
        id: id.into(),
        name: name.into(),
        icon: None,
        summary: summary.into(),
        servers: Some(servers),
        categories: vec![category.into()],
    };
    let mut apps = vec![
        app(
            "1450000000000000001",
            "Dicey",
            "Roll dice with friends",
            1200,
            "Games",
        ),
        app(
            "1450000000000000003",
            "Dice Guard",
            "Keeps dice fair",
            9,
            "Moderation",
        ),
    ];
    let names = preview_categories();
    if let Some(category) = category {
        let name = names
            .iter()
            .find(|each| each.id == category)
            .map(|each| each.name.clone());
        apps.retain(|app| Some(&app.categories[0]) == name.as_ref());
    }
    DirectoryPage { apps, pages: 1 }
}

/// The preview's page of an app.
fn preview_app(id: &str) -> Option<DirectoryApp> {
    let listing = preview_page(None)
        .apps
        .into_iter()
        .find(|app| app.id == id)?;
    Some(DirectoryApp {
        description: format!("**{}** — {}", listing.name, listing.summary),
        pictures: Vec::new(),
        commands: vec![crate::chat::DirectoryCommand {
            name: "roll".into(),
            description: "Rolls a die".into(),
        }],
        links: vec![("Website".into(), "https://dicey.example".into())],
        install: backcord_discord::app_directory::Install {
            server: Some((vec!["bot".into(), "applications.commands".into()], 2048)),
            account: Some(vec!["applications.commands".into()]),
            custom_url: None,
        },
        listing,
    })
}
