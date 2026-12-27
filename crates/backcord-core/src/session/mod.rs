mod store;

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use matrix_sdk::{
    Client,
    config::RequestConfig,
    cross_process_lock::CrossProcessLockConfig,
    encryption::{BackupDownloadStrategy, EncryptionSettings},
};
use matrix_sdk_ui::sync_service::SyncService;
use uuid::Uuid;

pub(crate) use store::StoreLocked;
use store::{SavedSession, SecretStorage, SessionStore};

#[derive(Clone)]
pub struct Session {
    pub client: Client,
    store: Arc<SessionStore>,
    id: Uuid,
    storage: SecretStorage,
    passphrase: String,
}

/// Keep the process lock alive wherever a background consumer owns the client.
pub(crate) struct SessionLease {
    pub client: Client,
    _store: Arc<SessionStore>,
}

impl Session {
    pub(crate) fn lease(&self) -> SessionLease {
        SessionLease {
            client: self.client.clone(),
            _store: self.store.clone(),
        }
    }
    pub fn storage_notice(&self) -> &'static str {
        self.storage.notice()
    }
    pub async fn login(
        root: PathBuf,
        homeserver: &str,
        username: &str,
        password: &str,
    ) -> Result<Self> {
        let store = open_store(root).await?;
        let check = store.clone();
        let storage = tokio::task::spawn_blocking(move || {
            if check.load()?.is_some() {
                bail!("this directory already has a session; restore it or log out first")
            }
            check.choose_storage()
        })
        .await??;
        println!("{}", storage.notice());
        let id = Uuid::new_v4();
        let passphrase = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let signed_in = Self::sign_in(
            &store,
            id,
            storage,
            &passphrase,
            homeserver,
            username,
            password,
        )
        .await;
        let client = match signed_in {
            Ok(client) => client,
            Err(error) => {
                // A login that failed leaves no store or store key behind.
                let check = store.clone();
                if let Ok(Err(cleanup)) =
                    tokio::task::spawn_blocking(move || check.discard_unused(id, storage)).await
                {
                    tracing::warn!(
                        error = format!("{cleanup:#}"),
                        "could not remove a failed sign-in's store"
                    );
                }
                return Err(error);
            }
        };
        let session = Self {
            client,
            store,
            id,
            storage,
            passphrase,
        };
        let session = session.kept().await?;
        session
            .client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        Ok(session)
    }

    /// Saves a new sign-in's credentials. When they can't be, the sign-in is
    /// undone: nothing here could use it again or sign it out, and it would
    /// stay among the account's devices.
    async fn kept(self) -> Result<Self> {
        let Err(error) = self.persist().await else {
            return Ok(self);
        };
        if self.client.matrix_auth().logout().await.is_err() {
            tracing::warn!("could not sign out a device whose credentials weren't saved");
        }
        let Self {
            client,
            store,
            id,
            storage,
            ..
        } = self;
        drop(client);
        // The SDK closes its files a moment after, and Windows removes none
        // that's open.
        for wait in [0, 100, 500, 1500] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let store = store.clone();
            let removed = tokio::task::spawn_blocking(move || {
                // What was saved before it failed.
                let _ = store.clear(id, storage);
                store.discard_unused(id, storage)
            })
            .await;
            if matches!(removed, Ok(Ok(()))) {
                return Err(error);
            }
        }
        tracing::warn!("could not remove the store of a sign-in that wasn't kept");
        Err(error)
    }

    /// Makes a new device's store and signs it in, for [`Self::login`].
    async fn sign_in(
        store: &Arc<SessionStore>,
        id: Uuid,
        storage: SecretStorage,
        passphrase: &str,
        homeserver: &str,
        username: &str,
        password: &str,
    ) -> Result<Client> {
        let check = store.clone();
        let key = passphrase.to_owned();
        let path = tokio::task::spawn_blocking(move || {
            let path = check.prepare_sdk_store(id)?;
            check.save_store_key(id, storage, &key)?;
            anyhow::Ok(path)
        })
        .await??;
        let client = build_client(homeserver, path, passphrase).await?;
        let flows = client
            .matrix_auth()
            .get_login_types()
            .await
            .map_err(|_| anyhow::anyhow!("could not check the homeserver's sign-in methods"))?;
        if !flows
            .flows
            .iter()
            .any(|flow| flow.login_type() == "m.login.password")
        {
            bail!(
                "this homeserver requires SSO or OAuth sign-in; this build supports password sign-in only"
            )
        }
        client
            .matrix_auth()
            .login_username(username, password)
            .initial_device_display_name("BACKCORD")
            .send()
            .await
            .map_err(|_| {
                anyhow::anyhow!("sign-in failed; check the homeserver, username and password")
            })?;
        Ok(client)
    }

    pub async fn restore(root: PathBuf) -> Result<Self> {
        Self::restore_from(root, None).await
    }

    pub(crate) async fn restore_local(root: PathBuf) -> Result<Self> {
        Self::restore_from(root, Some("http://localhost:18008")).await
    }

    async fn restore_from(root: PathBuf, expected_homeserver: Option<&str>) -> Result<Self> {
        let store = open_store(root).await?;
        let check = store.clone();
        let (id, storage, saved) = tokio::task::spawn_blocking(move || check.load())
            .await??
            .context("no saved session in this directory; sign in first")?;
        println!("{}", storage.notice());
        if let Some(expected) = expected_homeserver
            && saved.homeserver.trim_end_matches('/') != expected
        {
            bail!("the experiment accepts only local test-stack accounts")
        }
        let client = build_client(&saved.homeserver, store.sdk_path(id), &saved.passphrase).await?;
        client.matrix_auth().restore_session(saved.session, Default::default()).await.map_err(|_| anyhow::anyhow!("could not restore the saved device; preserve the crypto store before repairing the session"))?;
        client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        Ok(Self {
            client,
            store,
            id,
            storage,
            passphrase: saved.passphrase,
        })
    }

    /// A session signed in at `homeserver` without asking it, saved nowhere.
    #[cfg(test)]
    pub(crate) async fn signed_in_for_tests(root: PathBuf, homeserver: &str) -> Self {
        use matrix_sdk::{
            SessionMeta,
            authentication::{SessionTokens, matrix::MatrixSession},
            ruma::user_id,
        };
        let store = open_store(root).await.unwrap();
        let id = Uuid::new_v4();
        let path = store.prepare_sdk_store(id).unwrap();
        let client = build_client(homeserver, path, "key").await.unwrap();
        let session = MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:test").to_owned(),
                device_id: "TEST".into(),
            },
            tokens: SessionTokens {
                access_token: "test-access-token".into(),
                refresh_token: None,
            },
        };
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .unwrap();
        Self {
            client,
            store,
            id,
            storage: SecretStorage::Keyring,
            passphrase: "key".into(),
        }
    }

    pub async fn persist(&self) -> Result<()> {
        let saved = SavedSession {
            homeserver: self.client.homeserver().to_string(),
            passphrase: self.passphrase.clone(),
            session: self
                .client
                .matrix_auth()
                .session()
                .context("the client has no authenticated session")?,
        };
        let store = self.store.clone();
        let id = self.id;
        let storage = self.storage;
        tokio::task::spawn_blocking(move || store.save(id, storage, &saved)).await?
    }

    pub async fn synchronize(&self) -> Result<()> {
        let sync = self.start_sync().await?;
        let result = sync.wait_until_ready().await;
        sync.stop().await;
        result?;
        let user = self.client.user_id().context("not signed in")?;
        self.client
            .encryption()
            .request_user_identity(user)
            .await
            .map_err(|_| anyhow::anyhow!("could not refresh this account's encryption identity"))?;
        Ok(())
    }

    pub async fn start_sync(&self) -> Result<SessionSync> {
        // Offline mode keeps probing the homeserver after a network failure and
        // resumes by itself; BACKCORD then re-enables the paused send queue.
        let service = SyncService::builder(self.client.clone())
            .with_offline_mode()
            .build()
            .await
            .map_err(|_| {
                anyhow::anyhow!(
                    "could not start Matrix sync; this homeserver needs Simplified Sliding Sync"
                )
            })?;
        service.start().await;
        Ok(SessionSync {
            service: Arc::new(service),
            store: Some(self.store.clone()),
        })
    }

    pub async fn recover(&self, key: &str) -> Result<()> {
        self.client
            .encryption()
            .recovery()
            .recover(key)
            .await
            .map_err(|_| {
                anyhow::anyhow!("recovery failed; check the recovery key and homeserver connection")
            })?;
        self.synchronize().await?;
        self.persist().await
    }

    pub async fn device_is_trusted(&self) -> Result<bool> {
        let user = self.client.user_id().context("not signed in")?;
        let device = self.client.device_id().context("not signed in")?;
        let own = self.client.encryption().get_device(user, device).await?;
        Ok(own.is_some_and(|device| device.is_verified_with_cross_signing()))
    }

    pub async fn logout(&self) -> Result<()> {
        // Do not discard local credentials when server-side revocation failed,
        // unless the server says they're no longer valid (the device was
        // removed elsewhere): then there's nothing to revoke, and keeping
        // them would leave the account stuck signed in.
        if let Err(error) = self.client.matrix_auth().logout().await {
            let revoked = matches!(
                error.client_api_error_kind(),
                Some(matrix_sdk::ruma::api::error::ErrorKind::UnknownToken { .. })
            ) || error
                .as_client_api_error()
                .is_some_and(|error| error.status_code.as_u16() == 401);
            if !revoked {
                bail!("logout failed; credentials were kept so you can retry");
            }
        }
        let store = self.store.clone();
        let id = self.id;
        let storage = self.storage;
        tokio::task::spawn_blocking(move || store.clear(id, storage)).await??;
        Ok(())
    }
}

pub struct SessionSync {
    service: Arc<SyncService>,
    store: Option<Arc<SessionStore>>,
}
impl SessionSync {
    pub fn states(
        &self,
    ) -> impl futures_util::Stream<Item = matrix_sdk_ui::sync_service::State> + use<> {
        use futures_util::StreamExt;
        let states = self.service.state();
        let initial = states.get();
        futures_util::stream::once(async move { initial }).chain(states)
    }
    pub async fn stop(mut self) {
        self.service.stop().await;
        self.store.take();
    }
    pub async fn wait_until_ready(&self) -> Result<()> {
        use matrix_sdk_ui::room_list_service::State;
        let rooms = self.service.room_list_service();
        let mut state = rooms.state();
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match state.get() {
                    State::SettingUp | State::Running => return Ok(()),
                    State::Error { .. } | State::Terminated { .. } => {
                        bail!("Matrix sync stopped; check homeserver support and connection")
                    }
                    _ => {}
                }
                if state.next().await.is_none() {
                    bail!("Matrix sync stopped before it loaded the account")
                }
            }
        })
        .await
        .context("Matrix sync did not load the account before its deadline")?
    }
}
impl Drop for SessionSync {
    fn drop(&mut self) {
        if let Some(store) = self.store.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let service = self.service.clone();
            runtime.spawn(async move {
                service.stop().await;
                drop(store);
            });
        }
    }
}

async fn open_store(root: PathBuf) -> Result<Arc<SessionStore>> {
    tokio::task::spawn_blocking(move || SessionStore::open(root).map(Arc::new)).await?
}

async fn build_client(homeserver: &str, path: PathBuf, passphrase: &str) -> Result<Client> {
    let url = url::Url::parse(homeserver).context("invalid homeserver URL")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        bail!("homeservers require HTTPS; HTTP is allowed only for the local development stack")
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("homeserver URLs must not contain credentials")
    }
    // As the rest of BACKCORD connects: the window says how beside the saved
    // session's reading, and the client keeps it for as long as it lives.
    tokio::task::spawn_blocking(backcord_discord::net::wait_released).await?;
    // The agent and the time the SDK gives a client of its own.
    let http = backcord_discord::net::matrix_client(&url)
        .user_agent("matrix-rust-sdk")
        .timeout(Duration::from_secs(30))
        .build()
        .context("could not make the client that asks the homeserver")?;
    // Keep the URL checked above: a login response must not move BACKCORD to
    // another, possibly plain-HTTP, homeserver address. The session lock keeps
    // the stores to this process, so the SDK's cross-process lock, which
    // rewrites its lease in the crypto store every 50 ms, stays off.
    Client::builder().http_client(http).homeserver_url(homeserver).respect_login_well_known(false).sqlite_store(path, Some(passphrase))
        .cross_process_store_config(CrossProcessLockConfig::SingleProcess)
        .request_config(RequestConfig::new().timeout(Duration::from_secs(15)).retry_limit(1))
        .with_room_key_recipient_strategy(matrix_sdk_crypto::CollectStrategy::IdentityBasedStrategy)
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: true,
            auto_enable_backups: false,
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
        })
        .build().await.map_err(|_| anyhow::anyhow!("could not open the Matrix client and encrypted stores; check the homeserver URL and preserve existing stores"))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// A server that gives every request `answer`: its address, and the
    /// first lines of the requests it had.
    async fn answering(answer: String) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let had = Arc::new(Mutex::new(Vec::new()));
        let keeps = had.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut head = vec![0u8; 8192];
                let read = stream.read(&mut head).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..read]).into_owned();
                keeps
                    .lock()
                    .unwrap()
                    .push(head.lines().next().unwrap_or_default().to_owned());
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        (address, had)
    }

    #[tokio::test]
    async fn a_sign_in_that_cant_be_saved_is_signed_out_again() {
        let body = r#"{"versions":["v1.11"]}"#;
        let (homeserver, asked) = answering(format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        ))
        .await;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("a");
        let mut session = Session::signed_in_for_tests(root.clone(), &homeserver).await;
        // Never the system's credential store.
        session.storage = SecretStorage::PrivateFile;
        let kept = session.store.sdk_path(session.id);
        assert!(kept.is_dir());
        // Nothing can be saved over a folder.
        std::fs::create_dir(root.join("active.json")).unwrap();
        assert!(session.kept().await.is_err());
        let asked = asked.lock().unwrap();
        assert!(asked.iter().any(|line| line.contains("/logout")));
        assert!(!kept.exists(), "its store goes too");
    }

    /// The SDK asks with BACKCORD's client: one of its own would follow the
    /// homeserver to another server.
    #[tokio::test]
    async fn the_sdk_asks_with_backcords_client() {
        let (elsewhere, sent_on) = answering(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_owned(),
        )
        .await;
        let (homeserver, asked) = answering(format!(
            "HTTP/1.1 307 X\r\nLocation: {elsewhere}/\r\nContent-Length: 0\r\n\
             Connection: close\r\n\r\n"
        ))
        .await;
        let folder = tempfile::tempdir().unwrap();
        let client = build_client(&homeserver, folder.path().join("sdk"), "key")
            .await
            .unwrap();
        assert!(client.matrix_auth().get_login_types().await.is_err());
        assert!(
            !asked.lock().unwrap().is_empty(),
            "the homeserver was asked"
        );
        assert!(sent_on.lock().unwrap().is_empty(), "and no other");
    }
}
