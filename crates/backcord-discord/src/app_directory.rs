//! Discord's App Directory, as its client's App Directory and App Launcher
//! read it: the categories (`GET /application-directory-static/categories`),
//! a search, by words and category, a page at a time
//! (`GET /application-directory-static/search`), and an app's own entry
//! (`GET /application-directory-static/applications/{id}`): its
//! description, screenshots, popular commands, links and how it installs.
//! See <https://docs.discord.food/resources/application-directory>.

use serde_json::Value;

/// How many apps a page of a search holds, as the client asks.
pub const PAGE_SIZE: u32 = 24;
/// The longest search Discord takes.
pub const QUERY_LENGTH: usize = 100;

/// A category of the directory, such as Games or Moderation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: u64,
    pub name: String,
}

/// An app as a search lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub id: String,
    pub name: String,
    /// Its icon's address, 128 px.
    pub icon: Option<String>,
    /// Its short description.
    pub summary: String,
    /// About how many servers have it.
    pub servers: Option<u64>,
    /// The names of its categories.
    pub categories: Vec<String>,
}

/// A page of a search, and how many there are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub apps: Vec<Listing>,
    pub pages: u32,
}

/// A command an app's page shows among its popular ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub description: String,
}

/// How an app may be added: to a server (its scopes and a bot's
/// permissions), to the account (its scopes), or only through its own page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Install {
    pub server: Option<(Vec<String>, u64)>,
    pub account: Option<Vec<String>>,
    pub custom_url: Option<String>,
}

impl Install {
    /// The authorization query that adds it, as the client's Add App
    /// builds it from the app's install settings: to a server, or to this
    /// account. None when it isn't offered that way.
    pub fn query(&self, application: &str, account: bool) -> Option<String> {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("client_id", application);
        if account {
            let scopes = self.account.as_ref().filter(|scopes| !scopes.is_empty())?;
            query.append_pair("scope", &scopes.join(" "));
            query.append_pair("integration_type", "1");
        } else {
            let (scopes, permissions) = self
                .server
                .as_ref()
                .filter(|(scopes, _)| !scopes.is_empty())?;
            query.append_pair("scope", &scopes.join(" "));
            if scopes.iter().any(|scope| scope == "bot") {
                query.append_pair("permissions", &permissions.to_string());
            }
            query.append_pair("integration_type", "0");
        }
        Some(query.finish())
    }
}

/// An app's page in the directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub listing: Listing,
    /// Its long description, Markdown, or its short one.
    pub description: String,
    /// Its screenshots' addresses; videos are left out.
    pub pictures: Vec<String>,
    pub commands: Vec<Command>,
    /// Its own links: a name and an address.
    pub links: Vec<(String, String)>,
    pub install: Install,
}

/// The categories, in Discord's order.
pub fn categories(value: &Value) -> Vec<Category> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|category| {
            Some(Category {
                id: category["id"].as_u64()?,
                name: text(&category["name"])?,
            })
        })
        .collect()
}

/// A search's page: its apps, from `results` (each `{type, data}`, or an
/// app itself), and `num_pages`.
pub fn page(value: &Value) -> Page {
    let apps = value["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|result| {
            let app = if result.get("data").is_some() {
                // A link or a banner among them isn't an app.
                if result["type"].as_u64().is_some_and(|kind| kind != 1) {
                    return None;
                }
                &result["data"]
            } else {
                result
            };
            listing(app)
        })
        .collect();
    Page {
        apps,
        pages: value["num_pages"]
            .as_u64()
            .and_then(|pages| u32::try_from(pages).ok())
            .unwrap_or(1)
            .max(1),
    }
}

/// An app's directory entry, from its own object or a `directory_entry`
/// in it.
fn entry(app: &Value) -> &Value {
    match app.get("directory_entry") {
        Some(entry) if entry.is_object() => entry,
        _ => app,
    }
}

/// An app as a search lists it; none without an id and a name.
pub fn listing(app: &Value) -> Option<Listing> {
    let id = app["id"].as_str()?.to_owned();
    let name = text(&app["name"])?;
    let entry = entry(app);
    Some(Listing {
        icon: app["icon"]
            .as_str()
            .map(|hash| format!("https://cdn.discordapp.com/app-icons/{id}/{hash}.png?size=128")),
        summary: text(&entry["short_description"])
            .or_else(|| text(&app["description"]))
            .unwrap_or_default(),
        servers: entry["guild_count"].as_u64(),
        categories: app["categories"]
            .as_array()
            .or_else(|| entry["categories"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|category| text(&category["name"]))
            .collect(),
        id,
        name,
    })
}

/// An app's page.
pub fn details(app: &Value) -> Option<Details> {
    let listing = listing(app)?;
    let entry = entry(app);
    let words = |value: &Value| {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|scope| scope.as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let permissions = |params: &Value| {
        params["permissions"]
            .as_str()
            .and_then(|bits| bits.parse().ok())
            .or_else(|| params["permissions"].as_u64())
            .unwrap_or_default()
    };
    let config = &app["integration_types_config"];
    let server_params = config["0"]["oauth2_install_params"]
        .as_object()
        .map(|_| &config["0"]["oauth2_install_params"])
        .or_else(|| {
            app["install_params"]
                .as_object()
                .map(|_| &app["install_params"])
        });
    let account_params = config["1"]["oauth2_install_params"]
        .as_object()
        .map(|_| &config["1"]["oauth2_install_params"]);
    let install = Install {
        server: server_params.map(|params| (words(&params["scopes"]), permissions(params))),
        account: account_params.map(|params| words(&params["scopes"])),
        custom_url: app["custom_install_url"]
            .as_str()
            .filter(|url| url.starts_with("https://"))
            .map(str::to_owned),
    };
    Some(Details {
        description: text(&entry["detailed_description"])
            .or_else(|| text(&app["description"]))
            .unwrap_or_else(|| listing.summary.clone()),
        pictures: entry["carousel_items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["type"].as_u64() == Some(1))
            .filter_map(|item| {
                item["proxy_url"]
                    .as_str()
                    .or_else(|| item["url"].as_str())
                    .map(str::to_owned)
            })
            .collect(),
        commands: entry["popular_application_commands"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|command| {
                Some(Command {
                    name: text(&command["name"])?,
                    description: text(&command["description"]).unwrap_or_default(),
                })
            })
            .collect(),
        links: entry["external_urls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|link| {
                let url = link["url"]
                    .as_str()
                    .filter(|url| url.starts_with("https://"))?;
                Some((text(&link["name"])?, url.to_owned()))
            })
            .collect(),
        install,
        listing,
    })
}

/// A string with something in it, trimmed.
fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn app() -> Value {
        json!({
            "id": "42", "name": "Dicey", "icon": "abc", "description": "Rolls dice",
            "categories": [{"id": 1, "name": "Games"}],
            "install_params": {"scopes": ["bot", "applications.commands"], "permissions": "2048"},
            "integration_types_config": {"1": {"oauth2_install_params": {"scopes": ["applications.commands"], "permissions": "0"}}},
            "directory_entry": {
                "guild_count": 1200, "short_description": "Roll dice with friends",
                "detailed_description": "# Dicey\nRolls **any** dice.",
                "carousel_items": [
                    {"type": 1, "url": "https://example.org/a.png", "proxy_url": "https://media.discordapp.net/a.png"},
                    {"type": 2, "url": "https://youtube.com/x", "proxy_url": "https://youtube.com/x"},
                ],
                "popular_application_commands": [{"name": "roll", "description": "Rolls a die"}],
                "external_urls": [{"name": "Website", "url": "https://dicey.example"}, {"name": "Bad", "url": "javascript:x"}],
            },
        })
    }

    #[test]
    fn reads_an_apps_page_and_the_queries_that_add_it() {
        let found = details(&app()).unwrap();
        assert_eq!(found.listing.name, "Dicey");
        assert_eq!(found.listing.summary, "Roll dice with friends");
        assert_eq!(found.listing.servers, Some(1200));
        assert_eq!(found.listing.categories, ["Games"]);
        assert_eq!(
            found.listing.icon.as_deref(),
            Some("https://cdn.discordapp.com/app-icons/42/abc.png?size=128")
        );
        assert!(found.description.starts_with("# Dicey"));
        assert_eq!(found.pictures, ["https://media.discordapp.net/a.png"]);
        assert_eq!(found.commands[0].name, "roll");
        assert_eq!(
            found.links,
            [("Website".to_owned(), "https://dicey.example".to_owned())]
        );
        assert_eq!(
            found.install.query("42", false).as_deref(),
            Some(
                "client_id=42&scope=bot+applications.commands&permissions=2048&integration_type=0"
            )
        );
        assert_eq!(
            found.install.query("42", true).as_deref(),
            Some("client_id=42&scope=applications.commands&integration_type=1")
        );
        let only_page = details(
            &json!({"id": "7", "name": "Site", "custom_install_url": "https://site.example/add"}),
        )
        .unwrap();
        assert_eq!(only_page.install.query("7", false), None);
        assert_eq!(
            only_page.install.custom_url.as_deref(),
            Some("https://site.example/add")
        );
    }

    #[test]
    fn reads_a_search_page_and_the_categories() {
        let found = page(&json!({
            "results": [{"type": 1, "data": app()}, {"type": 2, "data": {"id": "1", "name": "A link"}}],
            "num_pages": 3,
        }));
        assert_eq!(found.pages, 3);
        assert_eq!(found.apps.len(), 1);
        assert_eq!(found.apps[0].id, "42");
        assert_eq!(
            categories(&json!([{"id": 1, "name": "Games"}, {"name": "No id"}])),
            [Category {
                id: 1,
                name: "Games".into()
            }]
        );
    }
}
