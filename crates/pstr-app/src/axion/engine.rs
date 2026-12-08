//! The self-hosted account's half of the engine: signing in to an Axion
//! server, its watch history, and browsing its folders.

use std::sync::Arc;

use parking_lot::Mutex;
use pstr_core::account::{DriveEntry, DrivePlace, PendingSignIn, SignIn};
use pstr_core::axion::{ServerIdentity, ServerLabel};
use pstr_core::config::AppDirs;
use pstr_core::proton_sdk::ids::NodeUid;
use pstr_core::sync::{SyncReport, WatchSync};
use pstr_core::{Account, AccountKind, AccountStore};

use crate::engine::{AccountStatus, Engine};

/// What the self-hosted account's side of the shares page asks for.
#[derive(Debug, Clone)]
pub enum Action {
    /// Ask the server at this address who it is, before any password.
    Probe(String),
    /// Sign in on the server last probed.
    SignIn {
        username: String,
        password: String,
    },
    SubmitSecondFactor(String),
    SubmitMailboxPassword(String),
    CancelSignIn,
    SignOut,
    BrowsePlaces,
    BrowseFolder(NodeUid),
    AddFolder {
        name: String,
        uid: NodeUid,
    },
}

/// What the engine says about the self-hosted account.
#[derive(Debug, Clone)]
pub enum Event {
    /// What the typed address answered: the server, or why it is none.
    Probed(Result<ServerLabel, String>),
    /// Signed in, out, or a step wanting more; the server when signed in.
    Account(AccountStatus, Option<ServerLabel>),
    SignInFailed(String),
    Synced(SyncReport),
    SyncFailed(String),
    Places(Vec<DrivePlace>),
    Folder {
        uid: NodeUid,
        entries: Vec<DriveEntry>,
    },
    BrowseFailed(String),
}

/// The self-hosted account: its store, the account once signed in, a
/// sign-in half done, and its own watch-history sync.
pub struct Slot {
    store: AccountStore,
    account: Mutex<Option<Account>>,
    pending: Mutex<Option<PendingSignIn>>,
    /// The server the sign-in form last asked, which a sign-in goes to.
    probed: Mutex<Option<ServerIdentity>>,
    /// `None` when this installation's sync identity could not be written.
    sync: Option<Arc<WatchSync>>,
}

impl Slot {
    pub fn open(dirs: &AppDirs) -> Self {
        Self {
            store: AccountStore::axion(pstr_core::keyring_secrets()),
            account: Mutex::new(None),
            pending: Mutex::new(None),
            probed: Mutex::new(None),
            sync: WatchSync::open_for(dirs, AccountKind::Axion)
                .inspect_err(|error| tracing::warn!("self-hosted sync unavailable: {error}"))
                .ok()
                .map(Arc::new),
        }
    }

    /// The signed-in account, if any.
    pub fn account(&self) -> Option<Account> {
        self.account.lock().clone()
    }
}

impl Engine {
    fn emit_axion(&self, event: Event) {
        self.emit(crate::engine::Event::Axion(event));
    }

    /// Read the stored session. Called off the UI thread with the Proton one.
    pub(crate) fn load_axion_account(&self) {
        match self.axion.store.resume() {
            Ok(Some(account)) => {
                let status = AccountStatus::SignedIn(account.username().to_owned());
                let server = account.server();
                *self.axion.account.lock() = Some(account);
                self.emit_axion(Event::Account(status, server));
            }
            Ok(None) => self.emit_axion(Event::Account(AccountStatus::SignedOut, None)),
            Err(error) => {
                self.emit_axion(Event::Account(AccountStatus::SignedOut, None));
                self.fail("read the self-hosted session", error);
            }
        }
    }

    /// Carry out one of the self-hosted account's actions.
    pub(crate) fn axion(&self, action: Action) {
        match action {
            Action::Probe(address) => self.axion_probe(address),
            Action::SignIn { username, password } => self.axion_sign_in(username, password),
            Action::SubmitSecondFactor(code) => self.axion_second_factor(code),
            Action::SubmitMailboxPassword(password) => self.axion_mailbox_password(password),
            Action::CancelSignIn => {
                self.axion.pending.lock().take();
                self.emit_axion(Event::Account(AccountStatus::SignedOut, None));
            }
            Action::SignOut => self.axion_sign_out(),
            Action::BrowsePlaces => self.axion_places(),
            Action::BrowseFolder(uid) => self.axion_folder(uid),
            Action::AddFolder { name, uid } => self.add_folder_of(AccountKind::Axion, name, uid),
        }
    }

    fn axion_probe(&self, address: String) {
        let engine = self.clone();
        self.runtime.spawn(async move {
            let answer = pstr_core::axion::probe_address(&address).await;
            let label = answer.as_ref().ok().map(ServerLabel::of);
            *engine.axion.probed.lock() = answer.as_ref().ok().cloned();
            engine.emit_axion(Event::Probed(label.ok_or_else(|| {
                answer
                    .err()
                    .map(|error| error.to_string())
                    .unwrap_or_default()
            })));
        });
    }

    fn axion_sign_in(&self, username: String, password: String) {
        let Some(identity) = self.axion.probed.lock().clone() else {
            return self.emit_axion(Event::SignInFailed(
                "Enter your server's address first.".to_owned(),
            ));
        };
        let engine = self.clone();
        self.runtime.spawn(async move {
            match engine
                .axion
                .store
                .sign_in_axion(&identity, &username, &password)
                .await
            {
                Ok(step) => engine.axion_step(step),
                Err(error) => engine.emit_axion(Event::SignInFailed(error.to_string())),
            }
        });
    }

    fn axion_second_factor(&self, code: String) {
        let Some(pending) = self.axion.pending.lock().take() else {
            return self.emit_axion(Event::Account(AccountStatus::SignedOut, None));
        };
        let engine = self.clone();
        self.runtime.spawn(async move {
            match pending.second_factor(&code).await {
                Ok(step) => engine.axion_step(step),
                Err(error) => {
                    engine.emit_axion(Event::Account(AccountStatus::SignedOut, None));
                    engine.emit_axion(Event::SignInFailed(error.to_string()));
                }
            }
        });
    }

    fn axion_mailbox_password(&self, password: String) {
        let engine = self.clone();
        self.runtime.spawn(async move {
            let Some(pending) = engine.axion.pending.lock().take() else {
                return engine.emit_axion(Event::Account(AccountStatus::SignedOut, None));
            };
            match pending.mailbox_password(&password).await {
                Ok(account) => engine.axion_signed_in(account),
                Err(error) => {
                    *engine.axion.pending.lock() = Some(pending);
                    engine.emit_axion(Event::SignInFailed(error.to_string()));
                }
            }
        });
    }

    fn axion_step(&self, step: SignIn) {
        match step {
            SignIn::Done(account) => self.axion_signed_in(account),
            SignIn::SecondFactor(pending) => {
                *self.axion.pending.lock() = Some(pending);
                self.emit_axion(Event::Account(AccountStatus::SecondFactor, None));
            }
            SignIn::MailboxPassword(pending) => {
                *self.axion.pending.lock() = Some(pending);
                self.emit_axion(Event::Account(AccountStatus::MailboxPassword, None));
            }
        }
    }

    fn axion_signed_in(&self, account: Account) {
        let status = AccountStatus::SignedIn(account.username().to_owned());
        let server = account.server();
        *self.axion.account.lock() = Some(account);
        if let Some(sync) = &self.axion.sync {
            sync.reset();
        }
        self.connection.lock().take();
        self.emit_axion(Event::Account(status, server));
        self.connect();
        self.sync_axion_history();
    }

    fn axion_sign_out(&self) {
        let engine = self.clone();
        self.runtime.spawn(async move {
            let account = engine.axion.account.lock().take();
            if let Err(error) = engine.axion.store.sign_out(account.as_ref()).await {
                engine.fail("forget the self-hosted session", error);
            }
            engine.axion_signed_out();
        });
    }

    fn axion_signed_out(&self) {
        self.axion.account.lock().take();
        if let Some(sync) = &self.axion.sync {
            sync.reset();
        }
        self.connection.lock().take();
        self.emit_axion(Event::Account(AccountStatus::SignedOut, None));
    }

    /// Sync the self-hosted account's watch history and profile with its own
    /// Drive, if it is signed in.
    pub(crate) fn sync_axion_history(&self) {
        let (Some(account), Some(sync)) = (self.axion.account(), self.axion.sync.clone()) else {
            return;
        };
        let engine = self.clone();
        self.runtime.spawn(async move {
            match sync.sync(&account, &engine.catalog, &engine.store).await {
                Ok(report) => {
                    engine.take_synced_profile(&report.profile).await;
                    if report.applied > 0 || report.profile.titles > 0 {
                        engine.load_library();
                    }
                    engine.emit_axion(Event::Synced(report));
                }
                Err(error) if error.is_signed_out() => {
                    let _ = engine.axion.store.sign_out(None).await;
                    engine.axion_signed_out();
                    let server = account
                        .server()
                        .map_or_else(|| "your server".to_owned(), |server| server.name);
                    engine.emit(crate::engine::Event::Error(format!(
                        "Your session on {server} ended. Sign in again to keep syncing \
                         watch history there."
                    )));
                }
                Err(error) => {
                    tracing::warn!("sync the self-hosted watch history: {error}");
                    engine.emit_axion(Event::SyncFailed(error.to_string()));
                }
            }
        });
    }

    pub(crate) fn sync_axion_before_exit(&self, timeout: std::time::Duration) {
        let (Some(account), Some(sync)) = (self.axion.account(), self.axion.sync.clone()) else {
            return;
        };
        let catalog = Arc::clone(&self.catalog);
        let store = Arc::clone(&self.store);
        self.runtime.block_on(async move {
            match tokio::time::timeout(timeout, sync.sync(&account, &catalog, &store)).await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => tracing::warn!("sync the self-hosted history on exit: {error}"),
                Err(_) => tracing::warn!("sync the self-hosted history on exit: timed out"),
            }
        });
    }

    fn axion_places(&self) {
        let Some(account) = self.axion.account() else {
            return self.emit_axion(Event::BrowseFailed("not signed in".to_owned()));
        };
        let engine = self.clone();
        self.runtime.spawn(async move {
            match account.places().await {
                Ok(places) => engine.emit_axion(Event::Places(places)),
                Err(error) => engine.emit_axion(Event::BrowseFailed(error.to_string())),
            }
        });
    }

    fn axion_folder(&self, uid: NodeUid) {
        let Some(account) = self.axion.account() else {
            return self.emit_axion(Event::BrowseFailed("not signed in".to_owned()));
        };
        let engine = self.clone();
        self.runtime.spawn(async move {
            match account.folder_children(&uid).await {
                Ok(entries) => engine.emit_axion(Event::Folder { uid, entries }),
                Err(error) => engine.emit_axion(Event::BrowseFailed(error.to_string())),
            }
        });
    }
}
