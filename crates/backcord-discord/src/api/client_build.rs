//! The build and version of Discord's client, which BACKCORD says it is.

use super::*;

impl Api {
    /// Reads the web client's current build number from its page, as a
    /// browser loads that page before the client connects, and keeps it on
    /// disk for the next start. Once a run is enough; until then, and if the
    /// page can't be read, BACKCORD sends the last one it knew.
    pub async fn learn_build_number(&self) {
        /// The page sets it near the top; the whole page is about 75 KiB.
        const READ: usize = 256 << 10;
        // Bot Accounts: a bot says no client's build.
        if client::test_server().is_some() || crate::botlogin::is_bot(&self.token()) {
            return;
        }
        if client::knows_build_number() {
            self.learn_desktop_version().await;
            return;
        }
        let read = async {
            let mut response = self
                .http
                .now()
                .get(WEB_APP)
                .header(header::ACCEPT, "text/html")
                .send()
                .await?
                .error_for_status()?;
            let mut page = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                page.extend_from_slice(&chunk);
                if client::learn_build_number(&page) || page.len() >= READ {
                    break;
                }
            }
            anyhow::Ok(())
        };
        let page = async {
            match tokio::time::timeout(std::time::Duration::from_secs(10), read).await {
                Ok(Ok(())) if client::knows_build_number() => {
                    let number = client::known_build_number();
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::cache::keep_build_number(number);
                    })
                    .await;
                }
                Ok(Ok(())) => tracing::warn!("Discord's web page gave no build number"),
                Ok(Err(error)) => tracing::warn!(%error, "could not read Discord's web page"),
                Err(_) => tracing::warn!("Discord's web page didn't load"),
            }
        };
        // Together: a first start, and a sign-in's code, wait for both.
        tokio::join!(page, self.learn_desktop_version());
    }

    /// Reads the desktop app's current version from Discord's update
    /// server, as the app itself asks it, and keeps it on disk for the
    /// next start. Once a run is enough; until then BACKCORD says the last
    /// one it knew.
    async fn learn_desktop_version(&self) {
        if client::test_server().is_some() || client::knows_desktop_version() {
            return;
        }
        // The app updates through the distributions' manifest on Windows and
        // Linux alike, asked as its updater asks it, with this install's id:
        // only then does the manifest carry `metadata_version`, the native
        // build the app's properties say. The old endpoint still answers for
        // Windows, with a version from 2021.
        let install = tokio::task::spawn_blocking(crate::cache::install_id)
            .await
            .unwrap_or_else(|_| client::random_uuid());
        let platform = if cfg!(windows) { "win" } else { "linux" };
        let url = format!(
            "https://updates.discord.com/distributions/app/manifests/latest?install_id={install}&channel=stable&platform={platform}&arch=x64"
        );
        let read = async {
            let answer: Value = self
                .http
                .now()
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
                .map(|body| serde_json::from_slice(&body).unwrap_or(Value::Null))?;
            anyhow::Ok((manifest_version(&answer), manifest_native_build(&answer)))
        };
        match tokio::time::timeout(std::time::Duration::from_secs(10), read).await {
            Ok(Ok((Some(version), native))) if client::learn_desktop_version(&version) => {
                let native = native.filter(|&native| client::learn_native_build_number(native));
                tracing::info!(%version, native, "Discord's desktop app, as its update server names it");
                let _ = tokio::task::spawn_blocking(move || {
                    crate::cache::keep_desktop_version(&version);
                    if let Some(native) = native {
                        crate::cache::keep_native_build_number(native);
                    }
                })
                .await;
            }
            Ok(Ok(_)) => tracing::warn!("Discord's update server gave no desktop version"),
            Ok(Err(error)) => tracing::warn!(%error, "could not read Discord's update server"),
            Err(_) => tracing::warn!("Discord's update server didn't answer"),
        }
    }
}

/// The desktop app's version an update answer names: the manifest's host
/// version, as `[1, 0, 9271]`, or the old endpoint's `name`.
fn manifest_version(answer: &Value) -> Option<String> {
    let joined = |host: &Value| {
        let parts = host.as_array()?;
        let parts: Option<Vec<String>> = parts
            .iter()
            .map(|part| part.as_u64().map(|part| part.to_string()))
            .collect();
        Some(parts?.join("."))
    };
    if let Some(version) = joined(&answer["full"]["host_version"]) {
        return Some(version);
    }
    if let Some(modules) = answer["modules"].as_object()
        && let Some(version) = modules
            .values()
            .find_map(|module| joined(&module["full"]["host_version"]))
    {
        return Some(version);
    }
    answer["name"].as_str().map(str::to_owned)
}

/// The native build an update manifest names, its `metadata_version`: the
/// number Discord's updater gives the app as `native_build_number`.
fn manifest_native_build(answer: &Value) -> Option<u64> {
    answer["metadata_version"]
        .as_u64()
        .filter(|&number| number > 0)
}

#[cfg(test)]
mod desktop_version_tests {
    use super::*;

    #[test]
    fn reads_the_host_version_from_the_manifest() {
        let manifest =
            json!({"modules": {"discord_modules": {"full": {"host_version": [1, 0, 9271]}}}});
        assert_eq!(manifest_version(&manifest).as_deref(), Some("1.0.9271"));
        let top = json!({"full": {"host_version": [1, 0, 9300]}});
        assert_eq!(manifest_version(&top).as_deref(), Some("1.0.9300"));
        assert_eq!(
            manifest_version(&json!({"name": "1.0.172"})).as_deref(),
            Some("1.0.172")
        );
        assert_eq!(manifest_version(&json!({})), None);
    }

    #[test]
    fn reads_the_native_build_from_the_manifest() {
        let manifest = json!({"full": {"host_version": [1, 0, 9275]}, "metadata_version": 101988});
        assert_eq!(manifest_native_build(&manifest), Some(101988));
        // Asked without an install's id, the manifest names none.
        assert_eq!(
            manifest_native_build(&json!({"metadata_version": null})),
            None
        );
        assert_eq!(manifest_native_build(&json!({"metadata_version": 0})), None);
    }
}
