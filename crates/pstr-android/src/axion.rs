//! The Axion build's bridge: an account on a self-hosted Axion server, next
//! to the Proton one and kept apart from it. Only with the `axion` feature,
//! which the `axion` Android flavour builds; the Proton flavour's bindings
//! have none of this.

use std::sync::Arc;

use parking_lot::Mutex;
use pstr_core::account::{PendingSignIn, PlaceKind, SignIn};
use pstr_core::axion::{ServerIdentity, ServerLabel};
use pstr_core::config::AppDirs;
use pstr_core::shares::AccountFolder;
use pstr_core::sync::WatchSync;
use pstr_core::{Account, AccountKind, AccountStore, SecretStore};

use crate::{
    AndroidEngine, BridgeError, DriveEntryRecord, DrivePlaceRecord, PlaceType, ShareRecord,
    SignInOutcome, SyncRecord, drive_entry_record, node_uid, share_record, spawned,
};

/// A self-hosted server, as it describes itself.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AxionServerRecord {
    /// What the server calls itself; "Axion" unless renamed.
    pub name: String,
    pub host: String,
    pub url: String,
    /// Whether sign-in travels over plain http.
    pub plaintext: bool,
}

impl From<ServerLabel> for AxionServerRecord {
    fn from(label: ServerLabel) -> Self {
        Self {
            name: label.name,
            host: label.host,
            url: label.url,
            plaintext: label.plaintext,
        }
    }
}

/// The signed-in self-hosted account.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AxionAccountRecord {
    pub username: String,
    pub server: Option<AxionServerRecord>,
}

/// The self-hosted account's state in the engine.
pub(crate) struct Slot {
    store: AccountStore,
    account: Mutex<Option<Account>>,
    pending: Mutex<Option<PendingSignIn>>,
    /// The server the sign-in form last asked, which a sign-in goes to.
    probed: Mutex<Option<ServerIdentity>>,
    sync: Option<Arc<WatchSync>>,
}

impl Slot {
    pub(crate) fn open(dirs: &AppDirs, secrets: Arc<dyn SecretStore>) -> Self {
        let store = AccountStore::axion(secrets);
        let account = store.resume().unwrap_or_else(|error| {
            log::warn!("resume the self-hosted session: {error}");
            None
        });
        Self {
            store,
            account: Mutex::new(account),
            pending: Mutex::new(None),
            probed: Mutex::new(None),
            sync: WatchSync::open_for(dirs, AccountKind::Axion)
                .inspect_err(|error| log::warn!("self-hosted sync unavailable: {error}"))
                .ok()
                .map(Arc::new),
        }
    }

    pub(crate) fn account(&self) -> Option<Account> {
        self.account.lock().clone()
    }
}

impl AndroidEngine {
    /// The self-hosted account's half of `sync_watch_history`, after the
    /// Proton one's `proton`. Each syncs with its own Drive only; the two
    /// reports are added up for the screen.
    pub(crate) async fn sync_axion_history(
        &self,
        proton: Result<Option<SyncRecord>, BridgeError>,
    ) -> Result<Option<SyncRecord>, BridgeError> {
        let (Some(account), Some(sync)) = (self.axion.account(), self.axion.sync.clone()) else {
            return proton;
        };
        let axion = match sync.sync(&account, &self.catalog, &self.store).await {
            Ok(report) => self.took_sync(report),
            Err(error) if error.is_signed_out() => {
                let _ = self.axion.store.sign_out(None).await;
                self.axion_signed_out();
                let server = account
                    .server()
                    .map_or_else(|| "your server".to_owned(), |server| server.name);
                return Err(BridgeError::Failure {
                    reason: format!(
                        "Your session on {server} ended. Sign in again to keep syncing."
                    ),
                });
            }
            Err(error) => {
                log::warn!("sync the self-hosted history: {error}");
                return proton.or(Err(BridgeError::from_display(error)));
            }
        };
        Ok(Some(match proton? {
            None => axion,
            Some(proton) => SyncRecord {
                applied: proton.applied.saturating_add(axion.applied),
                uploaded: proton.uploaded || axion.uploaded,
                devices: proton.devices.max(axion.devices),
                shares_added: proton
                    .shares_added
                    .into_iter()
                    .chain(axion.shares_added)
                    .collect(),
                shares_removed: proton
                    .shares_removed
                    .into_iter()
                    .chain(axion.shares_removed)
                    .collect(),
                settings_changed: proton.settings_changed || axion.settings_changed,
                titles: proton.titles.saturating_add(axion.titles),
                list_changed: proton.list_changed || axion.list_changed,
            },
        }))
    }

    fn axion_step(&self, step: SignIn) -> SignInOutcome {
        match step {
            SignIn::Done(account) => {
                let username = account.username().to_owned();
                *self.axion.account.lock() = Some(account);
                if let Some(sync) = &self.axion.sync {
                    sync.reset();
                }
                self.invalidate_connection("");
                SignInOutcome::Done { username }
            }
            SignIn::SecondFactor(pending) => {
                *self.axion.pending.lock() = Some(pending);
                SignInOutcome::SecondFactor
            }
            SignIn::MailboxPassword(pending) => {
                *self.axion.pending.lock() = Some(pending);
                SignInOutcome::MailboxPassword
            }
        }
    }

    fn axion_signed_out(&self) {
        self.axion.account.lock().take();
        if let Some(sync) = &self.axion.sync {
            sync.reset();
        }
        self.invalidate_connection("");
    }

    fn axion_signed_in(&self) -> Result<Account, BridgeError> {
        self.axion.account().ok_or_else(|| BridgeError::Failure {
            reason: "not signed in to your server".to_owned(),
        })
    }
}

#[uniffi::export]
impl AndroidEngine {
    /// Ask the server at `address` who it is, before any password is typed.
    /// A sign-in goes to the server last asked.
    pub async fn axion_probe(
        self: Arc<Self>,
        address: String,
    ) -> Result<AxionServerRecord, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let identity = pstr_core::axion::probe_address(&address)
                .await
                .map_err(BridgeError::from_display)?;
            let record = ServerLabel::of(&identity).into();
            *self.axion.probed.lock() = Some(identity);
            Ok(record)
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// The signed-in self-hosted account, if any.
    pub fn axion_account(&self) -> Option<AxionAccountRecord> {
        self.axion.account().map(|account| AxionAccountRecord {
            username: account.username().to_owned(),
            server: account.server().map(Into::into),
        })
    }

    /// Start signing in on the server last probed.
    pub async fn axion_sign_in(
        self: Arc<Self>,
        username: String,
        password: String,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let identity =
                self.axion
                    .probed
                    .lock()
                    .clone()
                    .ok_or_else(|| BridgeError::Failure {
                        reason: "enter your server's address first".to_owned(),
                    })?;
            let step = self
                .axion
                .store
                .sign_in_axion(&identity, &username, &password)
                .await
                .map_err(BridgeError::from_display)?;
            Ok(self.axion_step(step))
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub async fn axion_submit_second_factor(
        self: Arc<Self>,
        code: String,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let pending = self
                .axion
                .pending
                .lock()
                .take()
                .ok_or_else(|| BridgeError::Failure {
                    reason: "that sign-in expired; start again".to_owned(),
                })?;
            let step = pending
                .second_factor(&code)
                .await
                .map_err(BridgeError::from_display)?;
            Ok(self.axion_step(step))
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub async fn axion_submit_mailbox_password(
        self: Arc<Self>,
        password: String,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let pending = self
                .axion
                .pending
                .lock()
                .take()
                .ok_or_else(|| BridgeError::Failure {
                    reason: "that sign-in expired; start again".to_owned(),
                })?;
            match pending.mailbox_password(&password).await {
                Ok(account) => Ok(self.axion_step(SignIn::Done(account))),
                Err(error) => {
                    *self.axion.pending.lock() = Some(pending);
                    Err(BridgeError::from_display(error))
                }
            }
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub fn axion_cancel_sign_in(&self) {
        self.axion.pending.lock().take();
    }

    /// Sign out of the self-hosted account and forget its session. The
    /// Proton account is untouched.
    pub async fn axion_sign_out(self: Arc<Self>) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.axion.account.lock().take();
            let result = self.axion.store.sign_out(account.as_ref()).await;
            self.axion_signed_out();
            result.map_err(BridgeError::from_display)
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// The self-hosted account's top-level places.
    pub async fn axion_drive_places(self: Arc<Self>) -> Result<Vec<DrivePlaceRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.axion_signed_in()?;
            let places = account.places().await.map_err(BridgeError::from_display)?;
            Ok(places
                .into_iter()
                .map(|place| DrivePlaceRecord {
                    kind: match place.kind {
                        PlaceKind::MyFiles => PlaceType::MyFiles,
                        PlaceKind::Device => PlaceType::Device,
                        PlaceKind::SharedWithMe => PlaceType::SharedWithMe,
                    },
                    name: place.name,
                    volume_id: place.uid.volume_id.as_str().to_owned(),
                    link_id: place.uid.link_id.as_str().to_owned(),
                })
                .collect())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// One folder of the self-hosted account.
    pub async fn axion_drive_folder(
        self: Arc<Self>,
        volume_id: String,
        link_id: String,
    ) -> Result<Vec<DriveEntryRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.axion_signed_in()?;
            let entries = account
                .folder_children(&node_uid(&volume_id, &link_id))
                .await
                .map_err(BridgeError::from_display)?;
            Ok(entries.into_iter().map(drive_entry_record).collect())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Add a folder of the self-hosted account as a share. Crawl it next.
    pub fn axion_add_folder(
        &self,
        name: String,
        volume_id: String,
        link_id: String,
    ) -> Result<ShareRecord, BridgeError> {
        let share = self
            .store
            .add_folder(
                &name,
                AccountFolder {
                    volume_id,
                    link_id,
                    account: AccountKind::Axion,
                },
            )
            .map_err(BridgeError::from_display)?;
        self.invalidate_connection(&share.id);
        Ok(share_record(share))
    }
}
