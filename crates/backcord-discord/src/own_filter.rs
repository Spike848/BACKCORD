//! What "Delete my messages in servers" looks for: which searches to ask
//! Discord for, and the check each message a search brings must pass here
//! before it's deleted. A search is only a hint; [`OwnFilter::matches`]
//! decides, and says no to whatever it can't tell.

use serde_json::Value;

/// Which of this account's messages go. Dates are message ids, as
/// [`crate::search::snowflake`] makes them of a time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnFilter {
    /// The oldest id that goes; `None` from the first message on.
    pub min_id: Option<u64>,
    /// The first id that stays, so what's sent after the count stays.
    pub max_id: u64,
    /// The message has all of these, in any case.
    pub words: Vec<String>,
    /// The message has a file. With `links` too, either one will do.
    pub files: bool,
    /// The message has a link.
    pub links: bool,
    /// Pinned messages stay.
    pub skip_pinned: bool,
}

impl OwnFilter {
    /// The searches that find these messages, each with its parameters
    /// beside the author, the newest id and where to look: two when files
    /// and links are both wanted, as Discord would look for both at once.
    pub fn passes(&self) -> Vec<Vec<(&'static str, String)>> {
        // Nothing is older than Discord itself.
        if self.max_id == 0 {
            return Vec::new();
        }
        let mut common = Vec::new();
        if !self.words.is_empty() {
            common.push(("content", self.words.join(" ")));
        }
        if self.skip_pinned {
            common.push(("pinned", "false".to_owned()));
        }
        // Discord looks for what's newer than `min_id`, not that one too.
        if let Some(min) = self.min_id.filter(|min| *min > 0) {
            common.push(("min_id", (min - 1).to_string()));
        }
        let has: Vec<&str> = [(self.files, "file"), (self.links, "link")]
            .into_iter()
            .filter_map(|(on, what)| on.then_some(what))
            .collect();
        if has.is_empty() {
            return vec![common];
        }
        has.into_iter()
            .map(|what| {
                let mut pass = common.clone();
                pass.push(("has", what.to_owned()));
                pass
            })
            .collect()
    }

    /// Whether `message`, as Discord sends it, is one `me` wrote and this
    /// filter takes. Anything missing from it counts against deleting it.
    pub fn matches(&self, message: &Value, me: &str) -> bool {
        if me.is_empty() || message["author"]["id"].as_str() != Some(me) {
            return false;
        }
        // What someone wrote, not what Discord says happened.
        if !matches!(message["type"].as_u64(), Some(0 | 19)) {
            return false;
        }
        let Some(id) = message["id"].as_str().and_then(|id| id.parse::<u64>().ok()) else {
            return false;
        };
        if id >= self.max_id || self.min_id.is_some_and(|min| id < min) {
            return false;
        }
        if self.skip_pinned && message["pinned"].as_bool() != Some(false) {
            return false;
        }
        let content = message["content"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase();
        if !self
            .words
            .iter()
            .all(|word| content.contains(&word.to_lowercase()))
        {
            return false;
        }
        if !self.files && !self.links {
            return true;
        }
        let file = message["attachments"]
            .as_array()
            .is_some_and(|files| !files.is_empty());
        let link = content.contains("http://") || content.contains("https://");
        (self.files && file) || (self.links && link)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn any() -> OwnFilter {
        OwnFilter {
            max_id: 1_000,
            ..Default::default()
        }
    }

    fn mine(id: &str, content: &str) -> Value {
        json!({
            "id": id, "type": 0, "author": {"id": "1"}, "content": content,
            "attachments": [], "pinned": false,
        })
    }

    #[test]
    fn never_matches_someone_elses_message() {
        let mut message = mine("5", "hello");
        assert!(any().matches(&message, "1"));
        message["author"]["id"] = json!("2");
        assert!(!any().matches(&message, "1"));
    }

    #[test]
    fn a_message_without_an_author_never_matches() {
        let mut message = mine("5", "hello");
        message.as_object_mut().unwrap().remove("author");
        assert!(!any().matches(&message, "1"));
        // Nor does one while the account isn't known.
        message["author"] = json!({"id": ""});
        assert!(!any().matches(&message, ""));
    }

    #[test]
    fn what_discord_tells_stays() {
        let mut message = mine("5", "");
        message["type"] = json!(7);
        assert!(!any().matches(&message, "1"));
        message.as_object_mut().unwrap().remove("type");
        assert!(!any().matches(&message, "1"));
        message["type"] = json!(19);
        assert!(any().matches(&message, "1"));
    }

    #[test]
    fn dates_take_the_first_and_leave_the_last() {
        let filter = OwnFilter {
            min_id: Some(10),
            max_id: 20,
            ..Default::default()
        };
        let goes = |id: &str| filter.matches(&mine(id, "x"), "1");
        assert!(!goes("9") && goes("10") && goes("19") && !goes("20"));
        assert!(!goes("not an id"));
        assert_eq!(filter.passes(), [vec![("min_id", "9".to_owned())]]);
    }

    #[test]
    fn every_word_must_be_there() {
        let filter = OwnFilter {
            words: vec!["Big".into(), "cat".into()],
            ..any()
        };
        assert!(filter.matches(&mine("5", "a CAT, a big one"), "1"));
        assert!(!filter.matches(&mine("5", "a big dog"), "1"));
    }

    #[test]
    fn files_or_links_takes_either() {
        let filter = OwnFilter {
            files: true,
            links: true,
            ..any()
        };
        let mut file = mine("5", "");
        file["attachments"] = json!([{"id": "9"}]);
        assert!(filter.matches(&file, "1"));
        assert!(filter.matches(&mine("5", "see https://example.com"), "1"));
        assert!(!filter.matches(&mine("5", "neither"), "1"));
        let has: Vec<_> = filter.passes().into_iter().flatten().collect();
        assert_eq!(
            has,
            [("has", "file".to_owned()), ("has", "link".to_owned())]
        );
    }

    #[test]
    fn pinned_stays_when_skipped() {
        let filter = OwnFilter {
            skip_pinned: true,
            ..any()
        };
        let mut message = mine("5", "hello");
        assert!(filter.matches(&message, "1"));
        message["pinned"] = json!(true);
        assert!(!filter.matches(&message, "1") && any().matches(&message, "1"));
        // Not said: it might be.
        message.as_object_mut().unwrap().remove("pinned");
        assert!(!filter.matches(&message, "1"));
    }
}
