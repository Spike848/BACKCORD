//! The icons of the applications activities show, whose addresses Discord
//! gives by application. Those that come on screen together, as a member list
//! of people playing does, are asked for in one request.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use anyhow::Result;
use serde_json::Value;

use crate::activity;

/// How long applications gather before Discord is asked for them together.
const TOGETHER: Duration = Duration::from_millis(40);
/// The most asked for in one request.
const MOST_TOGETHER: usize = 20;

#[derive(Default)]
pub(crate) struct ApplicationIcons {
    /// The icons' addresses by application; none for one without an icon.
    known: Mutex<HashMap<String, Option<String>>>,
    /// The applications no answer came for yet.
    wanted: Mutex<BTreeSet<String>>,
    /// Held by the request going, whose answer may hold what others want.
    turn: tokio::sync::Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl ApplicationIcons {
    /// The address of an application's icon, asked of Discord once with
    /// `ask`, which gets the applications' public objects.
    pub(crate) async fn find<F: Future<Output = Result<Value>>>(
        &self,
        application: &str,
        ask: impl Fn(Vec<String>) -> F,
    ) -> Result<Option<String>> {
        let known = || lock(&self.known).get(application).cloned();
        if let Some(known) = known() {
            return Ok(known);
        }
        lock(&self.wanted).insert(application.to_owned());
        tokio::time::sleep(TOGETHER).await;
        let _turn = self.turn.lock().await;
        if let Some(known) = known() {
            return Ok(known);
        }
        let mut ids = vec![application.to_owned()];
        ids.extend(
            lock(&self.wanted)
                .iter()
                .filter(|wanted| *wanted != application)
                .take(MOST_TOGETHER - 1)
                .cloned(),
        );
        // One that fails leaves them wanted, for the next to ask, unless
        // Discord refused one of them: then each is asked for alone, as
        // the one it refuses would spoil every request it's in.
        let answer = match ask(ids.clone()).await {
            Err(error) if !crate::api::may_work_later(&error) => {
                lock(&self.wanted).retain(|wanted| !ids.contains(wanted));
                if ids.len() == 1 {
                    return Err(error);
                }
                ids.truncate(1);
                ask(ids.clone()).await?
            }
            answer => answer?,
        };
        for id in &ids {
            let found = answer
                .as_array()
                .into_iter()
                .flatten()
                .find(|found| found["id"] == id.as_str());
            if let Some(found) = found {
                activity::learn_application(found);
            }
            let icon = found.and_then(activity::icon_url);
            lock(&self.known).insert(id.clone(), icon);
            lock(&self.wanted).remove(id);
        }
        Ok(known().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Each icon that came on screen took a request of its own.
    #[tokio::test]
    async fn icons_wanted_together_take_one_request() {
        let icons = ApplicationIcons::default();
        let asked = Mutex::new(Vec::new());
        let (icons, noted) = (&icons, &asked);
        let find = move |id: &'static str| {
            icons.find(id, move |ids| {
                lock(noted).push(ids.join(","));
                let answer = json!([{"id": "901", "icon": "a"}, {"id": "902", "icon": "b"}]);
                std::future::ready(Ok(answer))
            })
        };
        let (one, same, two, none) =
            tokio::join!(find("901"), find("901"), find("902"), find("903"));
        assert!(one.as_ref().unwrap().as_ref().unwrap().contains("/901/a"));
        assert_eq!(one.unwrap(), same.unwrap());
        assert!(two.unwrap().unwrap().contains("/902/b"));
        assert_eq!(none.unwrap(), None);
        assert_eq!(find("903").await.unwrap(), None);
        assert_eq!(*lock(&asked), ["901,902,903"]);
    }

    #[tokio::test]
    async fn a_request_that_fails_leaves_the_icon_to_ask_for_again() {
        let icons = ApplicationIcons::default();
        let failed = icons
            .find("911", |_| {
                std::future::ready(Err(anyhow::anyhow!("no network")))
            })
            .await;
        assert!(failed.is_err());
        let found = icons
            .find("911", |_| {
                std::future::ready(Ok(json!([{"id": "911", "icon": "a"}])))
            })
            .await;
        assert!(found.unwrap().is_some());
    }

    /// An id Discord refuses stayed among those wanted, and every icon
    /// asked for after was refused with it.
    #[tokio::test]
    async fn one_application_refused_stops_no_other() {
        let icons = ApplicationIcons::default();
        let ask = |ids: Vec<String>| {
            std::future::ready(if ids.iter().any(|id| id == "1") {
                Err(anyhow::anyhow!("refused"))
            } else {
                Ok(json!([{"id": "942", "icon": "a"}]))
            })
        };
        let (bad, good) = tokio::join!(icons.find("1", ask), icons.find("942", ask));
        assert!(bad.is_err());
        assert!(good.unwrap().is_some());
        assert!(icons.find("942", ask).await.unwrap().is_some());
    }
}
