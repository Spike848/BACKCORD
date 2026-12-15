//! Server Insights, read-only: its tabs, Overview first, each read from
//! Discord as it's first opened and kept while the page is open. See
//! "Server Insights" in docs/discord/server-settings.md.

use crate::chat::{Insights, InsightsTab};

/// Something done on Server Insights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightsInput {
    Tab(InsightsTab),
    /// Read the open tab again.
    Reload,
}

/// Server Insights: the tab shown and those read.
#[derive(Clone, Debug, Default)]
pub struct InsightsPage {
    pub tab: InsightsTab,
    pub read: Vec<Insights>,
    /// The tab being read.
    pub asked: Option<InsightsTab>,
    /// Why the open tab couldn't be read.
    pub error: Option<String>,
}

impl InsightsPage {
    pub fn new(overview: Insights) -> Self {
        Self {
            tab: overview.tab,
            read: vec![overview],
            ..Self::default()
        }
    }

    /// The open tab, once read.
    pub fn shown(&self) -> Option<&Insights> {
        self.read.iter().find(|read| read.tab == self.tab)
    }

    /// The tab to ask Discord for, if any.
    pub(super) fn input(&mut self, input: InsightsInput) -> Option<InsightsTab> {
        let tab = match input {
            InsightsInput::Tab(tab) => {
                self.tab = tab;
                self.error = None;
                if self.shown().is_some() {
                    return None;
                }
                tab
            }
            InsightsInput::Reload => {
                let tab = self.tab;
                self.read.retain(|read| read.tab != tab);
                self.error = None;
                tab
            }
        };
        if self.asked == Some(tab) {
            return None;
        }
        self.asked = Some(tab);
        Some(tab)
    }

    pub(super) fn loaded(&mut self, tab: InsightsTab, result: Result<Box<Insights>, String>) {
        if self.asked == Some(tab) {
            self.asked = None;
        }
        match result {
            Ok(read) => {
                self.read.retain(|kept| kept.tab != tab);
                self.read.push(*read);
            }
            Err(error) if tab == self.tab => self.error = Some(error),
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_asked_for_once_and_kept() {
        let mut page = InsightsPage::new(Insights::default());
        assert!(page.shown().is_some());
        assert_eq!(
            page.input(InsightsInput::Tab(InsightsTab::Growth)),
            Some(InsightsTab::Growth)
        );
        assert_eq!(
            page.input(InsightsInput::Tab(InsightsTab::Growth)),
            None,
            "on its way"
        );
        assert!(page.shown().is_none());
        page.loaded(
            InsightsTab::Growth,
            Ok(Box::new(Insights {
                tab: InsightsTab::Growth,
                ..Insights::default()
            })),
        );
        assert!(page.shown().is_some());
        assert_eq!(
            page.input(InsightsInput::Tab(InsightsTab::Overview)),
            None,
            "kept"
        );
        page.input(InsightsInput::Tab(InsightsTab::Audience));
        page.loaded(InsightsTab::Audience, Err("Missing Permissions".into()));
        assert_eq!(page.error.as_deref(), Some("Missing Permissions"));
        assert_eq!(
            page.input(InsightsInput::Reload),
            Some(InsightsTab::Audience)
        );
        assert!(page.error.is_none());
    }
}
