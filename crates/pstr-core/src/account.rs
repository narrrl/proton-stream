//! Signing in to a Proton account, and keeping the session.
//!
//! The rest of the app works without one — public links need no account. A
//! signed-in account adds two things: folders of the viewer's own Drive (My
//! Files, other devices, what was shared with them) as library shares, and
//! watch history kept in their Drive so every device resumes where another
//! left off ([`crate::sync`]).
//!
//! ## What is kept, and where
//!
//! One JSON blob in the [`SecretStore`] holding the session tokens and, per
//! account key, the passphrase that unlocks it. Those passphrases are derived
//! at sign-in from the mailbox password and the key salts, and kept *instead*
//! of the password: they unlock the key chain just the same, but a store that
//! leaks gives away this app's access to the account rather than the password
//! — which, on a single-password account, is the login password itself.
//! Deriving them later is not an option either way: `core/v4/keys/salts`
//! needs a scope only a password sign-in grants, and answers 403 after the
//! first token refresh.
//!
//! Proton refresh tokens are single-use, so every refresh is written back
//! (see [`persist_refreshed_tokens`]). A refresh that is not leaves the store
//! holding a dead token and the next launch signed out. A refresh that lands
//! after a sign-out, or after another sign-in replaced the session, must *not*
//! be written: it would bring back the session the viewer just left, or
//! overwrite the new one with the old. [`Generation`] keeps those out.
//!
//! ## Signing in is several steps
//!
//! Password, then maybe a second-factor code, then — on an account with a
//! separate mailbox password — that. Each front end asks for them in its own
//! way, so [`AccountStore::sign_in`] returns a [`SignIn`] saying what it needs
//! next and holding the half-made session until it is given.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use proton_drive_rs::{NodeKind, ProtonDriveClient};
use proton_sdk::account::KeyPassphrases;
use proton_sdk::api::{HumanVerification, HumanVerificationCredential};
use proton_sdk::config::ProtonClientConfiguration;
use proton_sdk::ids::NodeUid;
use proton_sdk::login::{self, LoginError, Step};
use proton_sdk::session::{PasswordMode, ProtonApiSession, ResumeParameters};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::shares::{SecretStore, client_configuration};

/// Which account a session, a library folder or a share belongs to: the
/// viewer's Proton account, or (in a build with the `axion` feature) one on a
/// self-hosted Axion server.
///
/// The two never mix. Each has its own stored session, its own watch history
/// and its own synced profile, and a share of one is never opened, listed or
/// synced through the other. A build without the `axion` feature only ever
/// has the Proton one, and refuses anything tagged otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    #[default]
    Proton,
    Axion,
}

impl AccountKind {
    /// The secret-store key the kind's session is kept under. Share secrets
    /// are keyed by share id (`share-…`, `axion-share-…`), so none of them
    /// can collide. Proton's is the key the single account always had.
    pub(crate) fn session_key(self) -> &'static str {
        match self {
            Self::Proton => "proton-account",
            Self::Axion => "axion-account",
        }
    }
}

/// The signed-in accounts, by kind. Cheap to clone.
///
/// A build without the `axion` feature holds a Proton account at most.
#[derive(Clone, Default)]
pub struct Accounts {
    proton: Option<Account>,
    #[cfg(feature = "axion")]
    axion: Option<Account>,
}

impl Accounts {
    /// Just a Proton account, or none.
    pub fn proton(account: Option<Account>) -> Self {
        Self {
            proton: account,
            #[cfg(feature = "axion")]
            axion: None,
        }
    }

    /// The account of `kind`, if signed in.
    pub fn get(&self, kind: AccountKind) -> Option<&Account> {
        match kind {
            AccountKind::Proton => self.proton.as_ref(),
            #[cfg(feature = "axion")]
            AccountKind::Axion => self.axion.as_ref(),
            #[cfg(not(feature = "axion"))]
            AccountKind::Axion => None,
        }
    }

    /// Put `account` in its kind's place, or empty `kind`'s.
    #[cfg(feature = "axion")]
    pub fn set(&mut self, kind: AccountKind, account: Option<Account>) {
        debug_assert!(
            account
                .as_ref()
                .is_none_or(|account| account.kind() == kind)
        );
        match kind {
            AccountKind::Proton => self.proton = account,
            AccountKind::Axion => self.axion = account,
        }
    }

    /// Every signed-in account.
    pub fn iter(&self) -> impl Iterator<Item = &Account> {
        let axion: Option<&Account> = self.get(AccountKind::Axion);
        self.proton.iter().chain(axion)
    }
}

/// Blocks in flight for streaming from the account, as for a public link —
/// see `ShareStore::open`.
const MAX_INFLIGHT_BLOCKS: usize = 48;

/// Everything needed to resume the session unattended.
#[derive(Serialize, Deserialize, Clone)]
struct StoredSession {
    session_id: String,
    username: String,
    user_id: String,
    access_token: String,
    refresh_token: String,
    scopes: Vec<String>,
    /// `1` single password, `2` separate mailbox password — Proton's values.
    password_mode: u8,
    /// Key id → the passphrase that unlocks it. ASCII: they are bcrypt output.
    key_passphrases: HashMap<String, String>,
    /// The server the session was made on, when it is not Proton.
    #[serde(flatten)]
    origin: Origin,
}

/// Where a session lives. Empty for Proton, which is also what every session
/// stored before there was anything else reads as.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origin {
    /// The self-hosted server, as `axion_client::Pinned` encodes it: its
    /// address, the SRP modulus key trusted on first use and where it serves
    /// public links. Opaque here; only the `axion` module reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) server: Option<String>,
    /// What that server calls itself, for showing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) server_name: Option<String>,
}

impl Origin {
    pub(crate) fn kind(&self) -> AccountKind {
        if self.server.is_some() {
            AccountKind::Axion
        } else {
            AccountKind::Proton
        }
    }
}

impl StoredSession {
    fn capture(
        params: ResumeParameters,
        key_passphrases: HashMap<String, String>,
        origin: &Origin,
    ) -> Self {
        Self {
            origin: origin.clone(),
            session_id: params.session_id.as_str().to_owned(),
            username: params.username,
            user_id: params.user_id.as_str().to_owned(),
            access_token: params.access_token,
            refresh_token: params.refresh_token,
            scopes: params.scopes,
            // Proton's numbers are 1 and 2.
            password_mode: params.password_mode.to_wire() as u8,
            key_passphrases,
        }
    }

    fn unlock(&self) -> KeyPassphrases {
        self.key_passphrases
            .iter()
            .map(|(id, passphrase)| (id.as_str(), passphrase.as_bytes()))
            .collect()
    }

    fn resume_parameters(&self) -> ResumeParameters {
        ResumeParameters {
            session_id: self.session_id.clone().into(),
            username: self.username.clone(),
            user_id: self.user_id.clone().into(),
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone(),
            scopes: self.scopes.clone(),
            is_waiting_for_second_factor_code: false,
            password_mode: PasswordMode::from_wire(self.password_mode.into()),
        }
    }
}

/// A signed-in account, ready for Drive work.
///
/// Cheap to clone; clones share one session and one set of caches.
#[derive(Clone)]
pub struct Account {
    session: ProtonApiSession,
    drive: ProtonDriveClient,
    pub(crate) origin: Origin,
}

impl Account {
    /// Whose account this is: Proton's, or a self-hosted server's.
    pub fn kind(&self) -> AccountKind {
        self.origin.kind()
    }

    /// The address the viewer signed in with.
    pub fn username(&self) -> &str {
        self.session.username()
    }

    /// The Drive client the account's folders and watch history go through.
    pub fn drive(&self) -> &ProtonDriveClient {
        &self.drive
    }

    /// Where a library folder can come from: My Files, each device, and each
    /// folder someone shared with the viewer.
    ///
    /// The device this app keeps watch history in is left out — it holds
    /// nothing to watch. A device or share whose name will not decrypt is
    /// still listed, under a placeholder, rather than hidden: it is the
    /// viewer's, and they can still open it.
    pub async fn places(&self) -> Result<Vec<DrivePlace>> {
        let mut places = Vec::new();
        let my_files = self.drive.get_my_files_folder().await?;
        places.push(DrivePlace {
            kind: PlaceKind::MyFiles,
            name: "My files".to_owned(),
            uid: my_files.uid,
        });

        let mut devices = self.drive.enumerate_devices().await?;
        devices.sort_by_key(|device| device.creation_time);
        for device in devices {
            let name = device.name.unwrap_or_else(|_| "Unnamed device".to_owned());
            if name == crate::sync::DEVICE_NAME {
                continue;
            }
            places.push(DrivePlace {
                kind: PlaceKind::Device,
                name,
                uid: device.root_folder_uid,
            });
        }

        let shared: Vec<NodeUid> = self
            .drive
            .enumerate_shared_with_me()
            .await?
            .into_iter()
            .map(|item| item.uid)
            .collect();
        if !shared.is_empty() {
            let mut nodes = self.drive.enumerate_nodes(&shared).await?;
            nodes.retain(|node| node.is_folder() && !node.trashed);
            nodes.sort_by_key(|node| node.name.to_lowercase());
            places.extend(nodes.into_iter().map(|node| DrivePlace {
                kind: PlaceKind::SharedWithMe,
                name: node.name,
                uid: node.uid,
            }));
        }
        Ok(places)
    }

    /// What one folder of the account holds: folders first, then files, each
    /// by name. Trashed nodes are left out.
    pub async fn folder_children(&self, folder: &NodeUid) -> Result<Vec<DriveEntry>> {
        let uids = self
            .drive
            .enumerate_folder_children_node_uids(folder)
            .await?;
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut entries: Vec<DriveEntry> = self
            .drive
            .enumerate_nodes(&uids)
            .await?
            .into_iter()
            .filter(|node| !node.trashed)
            .map(|node| {
                let (size, media_type) = match &node.kind {
                    NodeKind::File {
                        media_type,
                        claimed_size,
                        ..
                    } => (*claimed_size, Some(media_type.clone())),
                    _ => (None, None),
                };
                DriveEntry {
                    is_folder: node.is_folder(),
                    uid: node.uid,
                    name: node.name,
                    size,
                    media_type,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            b.is_folder
                .cmp(&a.is_folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    /// End the session on Proton's side. Best-effort: a session that is
    /// already dead has nothing to end.
    async fn end(&self) {
        if let Err(error) = self.session.end().await {
            tracing::debug!(%error, "ending the Proton session failed");
        }
    }
}

/// Which kind of place a [`DrivePlace`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    MyFiles,
    Device,
    SharedWithMe,
}

/// A top-level place in the account's Drive.
#[derive(Debug, Clone)]
pub struct DrivePlace {
    pub kind: PlaceKind,
    pub name: String,
    pub uid: NodeUid,
}

/// One node of a folder listing.
#[derive(Debug, Clone)]
pub struct DriveEntry {
    pub uid: NodeUid,
    pub name: String,
    pub is_folder: bool,
    /// Plaintext size, when the uploader recorded one.
    pub size: Option<i64>,
    pub media_type: Option<String>,
}

/// Where a sign-in stands.
pub enum SignIn {
    /// Signed in; the session is stored.
    Done(Account),
    /// The account has two-factor authentication: ask for a code and pass it to
    /// [`PendingSignIn::second_factor`].
    SecondFactor(PendingSignIn),
    /// The account has a separate mailbox password: ask for it and pass it to
    /// [`PendingSignIn::mailbox_password`].
    MailboxPassword(PendingSignIn),
}

/// Which stored session the token write-back may touch.
///
/// Every sign-in and sign-out starts a new generation. A session's refresh
/// callback remembers the generation it was installed under and writes only
/// while that is still current, checked under the same lock a sign-out holds
/// while it deletes — so no refresh can slip in between and store again.
///
/// A sign-out on a plane cannot end the session on Proton's side, and copies
/// of the account held by the sync and crawl tasks keep refreshing it; this is
/// what stops them signing the viewer back in on the next launch.
#[derive(Clone, Default)]
struct Generation(Arc<Mutex<u64>>);

impl Generation {
    fn current(&self) -> u64 {
        *self.0.lock()
    }

    /// Start a new generation and run `then` before any write-back of the old
    /// one can run. Returns the new generation with `then`'s result.
    fn advance<T>(&self, then: impl FnOnce() -> T) -> (u64, T) {
        let mut generation = self.0.lock();
        *generation += 1;
        (*generation, then())
    }

    /// Run `write` if `generation` is still current.
    fn write_if_current(&self, generation: u64, write: impl FnOnce()) {
        let current = self.0.lock();
        if *current == generation {
            write();
        }
    }
}

/// What a finished sign-in writes to.
#[derive(Clone)]
struct Sink {
    secrets: Arc<dyn SecretStore>,
    generation: Generation,
    origin: Origin,
}

impl Sink {
    fn key(&self) -> &'static str {
        self.origin.kind().session_key()
    }
}

/// A sign-in waiting on the viewer.
pub struct PendingSignIn {
    sink: Sink,
    pending: login::Pending,
}

impl PendingSignIn {
    /// Submit a second-factor code.
    ///
    /// A wrong code fails here and leaves nothing behind; the front end starts
    /// the sign-in over, because Proton does not accept a second try on the
    /// same half-made session.
    pub async fn second_factor(self, code: &str) -> Result<SignIn> {
        let step = self
            .pending
            .second_factor(code)
            .await
            .map_err(sign_in_error)?;
        advance(self.sink, step).await
    }

    /// Submit the mailbox password, on an account that has one.
    ///
    /// By reference, unlike the code: a mistyped mailbox password is checked
    /// on this side, the session survives it, and the viewer can try again
    /// without starting over.
    pub async fn mailbox_password(&self, mailbox_password: &str) -> Result<Account> {
        let unlocked = self
            .pending
            .mailbox_password(mailbox_password)
            .await
            .map_err(sign_in_error)?;
        finish(self.sink.clone(), unlocked).await
    }
}

/// One kind's signed-in account, if any, and signing in and out.
///
/// Each kind has a store of its own, with its own stored session and its own
/// generation, so signing out of one never touches the other.
#[derive(Clone)]
pub struct AccountStore {
    pub(crate) secrets: Arc<dyn SecretStore>,
    generation: Generation,
    kind: AccountKind,
}

impl AccountStore {
    /// The Proton account's store.
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self::of_kind(secrets, AccountKind::Proton)
    }

    pub(crate) fn of_kind(secrets: Arc<dyn SecretStore>, kind: AccountKind) -> Self {
        Self {
            secrets,
            generation: Generation::default(),
            kind,
        }
    }

    /// Whose account this store keeps.
    pub fn kind(&self) -> AccountKind {
        self.kind
    }

    fn sink(&self, origin: Origin) -> Sink {
        Sink {
            secrets: Arc::clone(&self.secrets),
            generation: self.generation.clone(),
            origin,
        }
    }

    /// Where the stored account lives, without touching the network.
    #[cfg(feature = "axion")]
    pub(crate) fn stored_origin(&self) -> Result<Option<Origin>> {
        Ok(self.load()?.map(|stored| stored.origin))
    }

    /// The address of the stored account, without touching the network.
    pub fn username(&self) -> Result<Option<String>> {
        Ok(self.load()?.map(|stored| stored.username))
    }

    /// Start signing in.
    ///
    /// `verification` is the token from a solved CAPTCHA, after a first try
    /// failed with [`Error::HumanVerification`]; the sign-in starts over with
    /// it, because the gated attempt's SRP handshake is spent.
    pub async fn sign_in(
        &self,
        username: &str,
        password: &str,
        verification: Option<HumanVerificationCredential>,
    ) -> Result<SignIn> {
        if self.kind != AccountKind::Proton {
            return Err(Error::SignIn(
                "this account signs in to its own server, not to Proton".to_owned(),
            ));
        }
        self.sign_in_with(
            client_configuration(),
            Origin::default(),
            username,
            password,
            verification,
        )
        .await
    }

    /// Start signing in with `config`, storing the session as made on
    /// `origin`.
    pub(crate) async fn sign_in_with(
        &self,
        config: ProtonClientConfiguration,
        origin: Origin,
        username: &str,
        password: &str,
        verification: Option<HumanVerificationCredential>,
    ) -> Result<SignIn> {
        debug_assert_eq!(origin.kind(), self.kind);
        let step = login::begin(config, username, password, verification.as_ref())
            .await
            .map_err(sign_in_error)?;
        advance(self.sink(origin), step).await
    }

    /// The stored account, resumed, or `None` when nobody is signed in.
    ///
    /// Makes no request: a session whose refresh token has died is found out
    /// by the first call that uses it, as [`Error::is_signed_out`].
    pub fn resume(&self) -> Result<Option<Account>> {
        let Some(stored) = self.load()? else {
            return Ok(None);
        };
        let config = self.configuration(&stored.origin)?;
        let session = ProtonApiSession::resume(config, stored.resume_parameters())?;
        persist_refreshed_tokens(
            &self.sink(stored.origin.clone()),
            self.generation.current(),
            &session,
            stored.key_passphrases.clone(),
        );
        let drive = ProtonDriveClient::with_key_passphrases(&session, stored.unlock());
        Ok(Some(account(session, drive, stored.origin)))
    }

    /// The client configuration a stored session resumes with: Proton's, or
    /// its own server's. A session whose origin is not this store's kind is
    /// refused, never resumed somewhere else: its tokens must only ever go
    /// back to the server that issued them.
    fn configuration(&self, origin: &Origin) -> Result<ProtonClientConfiguration> {
        if origin.kind() != self.kind {
            return Err(Error::SignedOut(
                "the stored session belongs to another server; sign in again".to_owned(),
            ));
        }
        match self.kind {
            AccountKind::Proton => Ok(client_configuration()),
            #[cfg(feature = "axion")]
            AccountKind::Axion => crate::axion::resume_configuration(origin),
            #[cfg(not(feature = "axion"))]
            AccountKind::Axion => Err(Error::SignedOut(
                "this build signs in to Proton only".to_owned(),
            )),
        }
    }

    /// Forget the account: end its session and delete what was stored.
    ///
    /// The stored session goes even when ending it fails — signing out on a
    /// plane must still sign out — and stays gone: a refresh the session
    /// still makes afterwards is not written back.
    pub async fn sign_out(&self, account: Option<&Account>) -> Result<()> {
        // Before ending it: ending the session can itself refresh the token.
        self.generation
            .advance(|| self.secrets.delete(self.kind.session_key()))
            .1?;
        if let Some(account) = account {
            account.end().await;
        }
        Ok(())
    }

    /// The stored session, or `None` for none — or for one this build cannot
    /// read, such as the shape development builds before 1.2.0 stored, which
    /// kept the mailbox password. Signing in again is the only fix for either,
    /// and it replaces what is there.
    fn load(&self) -> Result<Option<StoredSession>> {
        let Some(encoded) = self.secrets.get(self.kind.session_key())? else {
            return Ok(None);
        };
        Ok(serde_json::from_str(&encoded)
            .inspect_err(|error| {
                tracing::warn!(%error, "the stored Proton session is unreadable; sign in again");
            })
            .ok())
    }
}

/// Where the shared sign-in stands, in this app's terms.
async fn advance(sink: Sink, step: Step) -> Result<SignIn> {
    Ok(match step {
        Step::SecondFactor(pending) => SignIn::SecondFactor(PendingSignIn { sink, pending }),
        Step::MailboxPassword(pending) => SignIn::MailboxPassword(PendingSignIn { sink, pending }),
        Step::Unlock(pending) => {
            let unlocked = pending.unlock().await.map_err(sign_in_error)?;
            SignIn::Done(finish(sink, unlocked).await?)
        }
    })
}

/// Store a finished sign-in and hand back the account.
///
/// Only the key passphrases are stored; the passwords go no further.
async fn finish(sink: Sink, unlocked: login::Unlocked) -> Result<Account> {
    let key_passphrases = unlocked
        .key_passphrases
        .iter()
        .map(|(id, passphrase)| {
            std::str::from_utf8(passphrase)
                .map(|passphrase| (id.to_owned(), passphrase.to_owned()))
                .map_err(|_| Error::Config("a derived key passphrase is not text".to_owned()))
        })
        .collect::<Result<HashMap<_, _>>>()?;

    let stored = StoredSession::capture(
        unlocked.resume_parameters().await,
        key_passphrases.clone(),
        &sink.origin,
    );
    let encoded = serde_json::to_string(&stored)
        .map_err(|e| Error::Config(format!("serialize the Proton session: {e}")))?;
    // A new generation: the session this one replaces, if any, must not
    // write its refreshes over it.
    let (generation, stored_it) = sink
        .generation
        .advance(|| sink.secrets.set(sink.key(), &encoded));
    stored_it?;
    persist_refreshed_tokens(&sink, generation, &unlocked.session, key_passphrases);
    #[cfg(feature = "axion")]
    crate::axion::signed_in(sink.secrets.as_ref(), &sink.origin);

    let drive = ProtonDriveClient::with_key_passphrases(&unlocked.session, stored.unlock());
    Ok(account(unlocked.session, drive, sink.origin))
}

fn account(session: ProtonApiSession, drive: ProtonDriveClient, origin: Origin) -> Account {
    let drive = drive
        .with_max_inflight_blocks(MAX_INFLIGHT_BLOCKS)
        // A watch-history file is one small block; the single-request upload
        // is one failure point where the draft dance is three.
        .with_small_file_upload(true);
    #[cfg(feature = "axion")]
    let drive = crate::axion::drive_client(drive, &origin);
    Account {
        session,
        drive,
        origin,
    }
}

/// Write every refreshed token pair back to the secret store.
///
/// Refresh tokens are single-use: once the HTTP client has spent the stored
/// one, only the pair it got back can resume the session.
///
/// Only while `generation` is current: see [`Generation`].
fn persist_refreshed_tokens(
    sink: &Sink,
    generation: u64,
    session: &ProtonApiSession,
    key_passphrases: HashMap<String, String>,
) {
    let sink = sink.clone();
    let template = session.clone();
    session.http().set_on_tokens_refreshed(move |tokens| {
        let stored = StoredSession::capture(
            template.resume_parameters_with(tokens),
            key_passphrases.clone(),
            &sink.origin,
        );
        store_refreshed(&sink, generation, &stored);
    });
}

/// Write one refreshed session, if its generation is still current.
fn store_refreshed(sink: &Sink, generation: u64, stored: &StoredSession) {
    sink.generation.write_if_current(generation, || {
        let written = serde_json::to_string(stored)
            .map_err(|e| Error::Config(e.to_string()))
            .and_then(|encoded| Ok(sink.secrets.set(sink.key(), &encoded)?));
        if let Err(error) = written {
            tracing::warn!(%error, "the refreshed Proton session could not be stored");
        }
    });
}

/// A failed sign-in step as this app's error. Only a CAPTCHA gate keeps its
/// own variant, because the front ends open the verification page for it;
/// every other refusal is a message to show.
fn sign_in_error(error: LoginError) -> Error {
    match error {
        LoginError::HumanVerification(challenge) => Error::HumanVerification(challenge),
        LoginError::Proton(error) => error.into(),
        refused => Error::SignIn(refused.to_string()),
    }
}

/// The token out of a message posted by Proton's verification page, or `None`
/// for anything that is not a completion.
pub fn verification_token(raw: &str) -> Option<String> {
    HumanVerification::token_from_message(raw)
}

/// The credential to retry a sign-in with, out of a completion message posted
/// by Proton's verification page, or `None` for anything else.
///
/// The page offers every method the challenge allows and reports the one the
/// viewer used in `payload.type` (`captcha`, `email`, `sms`). Proton checks
/// the answer against that method, so a code sent by email and retried as a
/// CAPTCHA is refused. A completion without a usable type is a CAPTCHA, which
/// is what the page reported before it named one.
pub fn verification_answer(raw: &str) -> Option<HumanVerificationCredential> {
    let token = HumanVerification::token_from_message(raw)?;
    let method = completion_method(raw).unwrap_or_else(|| "captcha".to_owned());
    Some(HumanVerificationCredential { token, method })
}

/// Proton's verification page for the viewer's own browser, for when this app
/// cannot show it in a window of its own.
///
/// The full page, not the embedded one: a browser tab has no host to post the
/// answer to, so the page tells the viewer they are done instead. Proton Mail
/// Bridge opens the same URL.
pub fn browser_verification_url(challenge: &HumanVerification) -> String {
    let token: String = challenge
        .token
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!(
        "https://verify.proton.me/?methods={}&token={token}",
        challenge.methods.join(","),
    )
}

/// The credential to retry with once the viewer has solved the challenge in
/// their browser.
///
/// The browser keeps the page's own answer, so the retry carries the challenge
/// token: solving the page marks it verified on Proton's side. The method is
/// every offered one, as Proton Mail Bridge sends it, since the viewer may have
/// used any of them.
pub fn browser_verified(challenge: &HumanVerification) -> HumanVerificationCredential {
    HumanVerificationCredential {
        token: challenge.token.clone(),
        method: challenge.methods.join(","),
    }
}

/// `payload.type` of a page message, accepting the same double encoding as
/// [`HumanVerification::token_from_message`]. Only a plain method name: it
/// goes into a request header.
fn completion_method(raw: &str) -> Option<String> {
    let mut value: serde_json::Value = serde_json::from_str(raw).ok()?;
    if let Some(inner) = value.as_str()
        && let Ok(parsed) = serde_json::from_str(inner)
    {
        value = parsed;
    }
    let method = value.get("payload")?.get("type")?.as_str()?;
    let plain = !method.is_empty()
        && method.len() <= 32
        && method.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    plain.then(|| method.to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use parking_lot::Mutex;

    use super::*;

    #[derive(Default)]
    struct MemorySecrets(Mutex<HashMap<String, String>>);

    impl SecretStore for MemorySecrets {
        fn set(&self, key: &str, value: &str) -> proton_auth_rs::Result<()> {
            self.0.lock().insert(key.to_owned(), value.to_owned());
            Ok(())
        }
        fn get(&self, key: &str) -> proton_auth_rs::Result<Option<String>> {
            Ok(self.0.lock().get(key).cloned())
        }
        fn delete(&self, key: &str) -> proton_auth_rs::Result<()> {
            self.0.lock().remove(key);
            Ok(())
        }
    }

    fn stored() -> StoredSession {
        StoredSession {
            session_id: "session".to_owned(),
            username: "viewer@proton.me".to_owned(),
            user_id: "user".to_owned(),
            access_token: "access".to_owned(),
            refresh_token: "refresh".to_owned(),
            scopes: vec!["drive".to_owned()],
            password_mode: 2,
            key_passphrases: HashMap::from([("key-1".to_owned(), "derived".to_owned())]),
            origin: Origin::default(),
        }
    }

    const SESSION_KEY: &str = "proton-account";

    #[test]
    fn nobody_is_signed_in_until_a_session_is_stored() {
        let store = AccountStore::new(Arc::new(MemorySecrets::default()));
        assert_eq!(store.username().expect("read"), None);
        assert!(store.resume().expect("resume").is_none());
    }

    #[test]
    fn a_stored_session_resumes_as_its_account_without_a_request() {
        let secrets = Arc::new(MemorySecrets::default());
        secrets
            .set(SESSION_KEY, &serde_json::to_string(&stored()).unwrap())
            .unwrap();
        let store = AccountStore::new(secrets);
        assert_eq!(
            store.username().expect("read").as_deref(),
            Some("viewer@proton.me")
        );
        let account = store.resume().expect("resume").expect("signed in");
        assert_eq!(account.username(), "viewer@proton.me");
    }

    #[tokio::test]
    async fn signing_out_forgets_the_stored_session() {
        let secrets = Arc::new(MemorySecrets::default());
        secrets
            .set(SESSION_KEY, &serde_json::to_string(&stored()).unwrap())
            .unwrap();
        let store = AccountStore::new(secrets);
        store.sign_out(None).await.expect("sign out");
        assert_eq!(store.username().expect("read"), None);
    }

    #[tokio::test]
    async fn a_refresh_after_signing_out_does_not_sign_the_viewer_back_in() {
        let store = AccountStore::new(Arc::new(MemorySecrets::default()));
        let (generation, _) = store.generation.advance(|| ());
        store_refreshed(&store.sink(Origin::default()), generation, &stored());
        assert!(store.username().expect("read").is_some());

        store.sign_out(None).await.expect("sign out");
        store_refreshed(&store.sink(Origin::default()), generation, &stored());
        assert_eq!(store.username().expect("read"), None);
    }

    #[test]
    fn a_refresh_of_a_replaced_session_does_not_overwrite_the_new_one() {
        let store = AccountStore::new(Arc::new(MemorySecrets::default()));
        let (old, _) = store.generation.advance(|| ());
        let (new, _) = store.generation.advance(|| ());
        let mut newer = stored();
        newer.username = "other@proton.me".to_owned();
        store_refreshed(&store.sink(Origin::default()), new, &newer);

        store_refreshed(&store.sink(Origin::default()), old, &stored());
        assert_eq!(
            store.username().expect("read").as_deref(),
            Some("other@proton.me")
        );
    }

    #[test]
    fn the_stored_session_holds_no_password() {
        let encoded = serde_json::to_string(&stored()).unwrap();
        assert!(!encoded.contains("password\""), "{encoded}");
        assert!(!encoded.contains("key_salts"), "{encoded}");
    }

    #[test]
    fn a_session_stored_by_an_older_build_reads_as_signed_out() {
        let secrets = Arc::new(MemorySecrets::default());
        secrets
            .set(
                SESSION_KEY,
                r#"{"session_id":"s","username":"u","user_id":"i","access_token":"a",
                    "refresh_token":"r","scopes":[],"password_mode":1,
                    "mailbox_password":"hunter2","key_salts":[]}"#,
            )
            .unwrap();
        let store = AccountStore::new(secrets);
        assert_eq!(store.username().expect("read"), None);
        assert!(store.resume().expect("resume").is_none());
    }

    #[test]
    fn a_stored_session_unlocks_with_its_passphrases() {
        let unlock = stored().unlock();
        assert_eq!(unlock.len(), 1);
        assert_eq!(unlock.get("key-1"), Some(b"derived".as_slice()));
    }

    #[test]
    fn a_blocked_sign_in_does_not_claim_the_app_is_outdated() {
        let error = sign_in_error(LoginError::Blocked(proton_sdk::error::ProtonApiError {
            code: proton_sdk::api::ResponseCode::Blocked,
            http_status: 422,
            message: "This version of the app is no longer supported".to_owned(),
            details: None,
        }));
        assert!(
            matches!(&error, Error::SignIn(text) if text.contains("blocked sign-ins")),
            "{error}"
        );
    }

    #[test]
    fn a_captcha_gate_stays_its_own_error() {
        let challenge = proton_sdk::api::HumanVerification {
            token: "t".to_owned(),
            methods: vec!["captcha".to_owned()],
        };
        let error = sign_in_error(LoginError::HumanVerification(Box::new(challenge)));
        assert!(matches!(error, Error::HumanVerification(_)), "{error}");
    }

    #[test]
    fn a_stored_session_keeps_its_password_mode() {
        let params = stored().resume_parameters();
        assert_eq!(
            params.password_mode,
            proton_sdk::session::PasswordMode::Dual
        );
        assert!(!params.is_waiting_for_second_factor_code);
    }

    #[test]
    fn a_verification_completion_yields_its_token() {
        let raw =
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok-1","type":"captcha"}}"#;
        assert_eq!(verification_token(raw).as_deref(), Some("tok-1"));
        let twice = r#""{\"type\":\"HUMAN_VERIFICATION_SUCCESS\",\"payload\":{\"token\":\"tok-1\",\"type\":\"captcha\"}}""#;
        assert_eq!(verification_token(twice).as_deref(), Some("tok-1"));
    }

    #[test]
    fn a_verification_answer_keeps_the_method_the_page_reported() {
        let email =
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok-2","type":"email"}}"#;
        let answer = verification_answer(email).expect("a completion");
        assert_eq!(
            (answer.token.as_str(), answer.method.as_str()),
            ("tok-2", "email")
        );
        let twice = r#""{\"type\":\"HUMAN_VERIFICATION_SUCCESS\",\"payload\":{\"token\":\"tok-3\",\"type\":\"sms\"}}""#;
        assert_eq!(
            verification_answer(twice).expect("a completion").method,
            "sms"
        );
    }

    #[test]
    fn a_verification_answer_without_a_plain_method_is_a_captcha() {
        for raw in [
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok-4"}}"#,
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok-4","type":""}}"#,
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok-4","type":"x\r\ny"}}"#,
        ] {
            let answer = verification_answer(raw).expect("a completion");
            assert_eq!(
                (answer.token.as_str(), answer.method.as_str()),
                ("tok-4", "captcha"),
                "{raw}"
            );
        }
        assert!(verification_answer(r#"{"type":"RESIZE"}"#).is_none());
    }

    #[test]
    fn a_challenge_solved_in_the_browser_retries_with_its_own_token_and_every_method() {
        let challenge = HumanVerification {
            token: "a+b/c=".to_owned(),
            methods: vec!["captcha".to_owned(), "email".to_owned()],
        };
        assert_eq!(
            browser_verification_url(&challenge),
            "https://verify.proton.me/?methods=captcha,email&token=a%2Bb%2Fc%3D"
        );
        let credential = browser_verified(&challenge);
        assert_eq!(
            (credential.token.as_str(), credential.method.as_str()),
            ("a+b/c=", "captcha,email")
        );
    }

    #[test]
    fn messages_that_are_not_a_verification_completion_are_ignored() {
        for raw in [
            r#"{"type":"resize","payload":{"height":400}}"#,
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS"}"#,
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":""}}"#,
            "not json",
            "",
        ] {
            assert!(verification_token(raw).is_none(), "accepted: {raw}");
        }
    }

    #[test]
    fn a_session_on_another_server_never_resumes_as_proton() {
        let secrets = Arc::new(MemorySecrets::default());
        let mut elsewhere = stored();
        elsewhere.origin.server = Some(r#"{"server":"https://drive.example.org/"}"#.to_owned());
        secrets
            .set(SESSION_KEY, &serde_json::to_string(&elsewhere).unwrap())
            .unwrap();
        assert!(AccountStore::new(secrets).resume().is_err());
    }

    #[test]
    fn a_session_from_before_there_were_kinds_is_protons() {
        let encoded = serde_json::to_string(&stored()).unwrap();
        assert!(!encoded.contains("server"), "{encoded}");
        let secrets = Arc::new(MemorySecrets::default());
        secrets.set(SESSION_KEY, &encoded).unwrap();
        let account = AccountStore::new(secrets).resume().unwrap().unwrap();
        assert_eq!(account.kind(), AccountKind::Proton);
        assert_eq!(Accounts::proton(Some(account)).iter().count(), 1);
    }

    #[test]
    fn the_proton_store_keeps_the_key_its_session_always_had() {
        assert_eq!(AccountKind::Proton.session_key(), SESSION_KEY);
        assert_ne!(AccountKind::Axion.session_key(), SESSION_KEY);
        assert!(Accounts::default().get(AccountKind::Axion).is_none());
    }

    #[cfg(feature = "axion")]
    #[tokio::test]
    async fn the_two_accounts_keep_separate_sessions() {
        let secrets: Arc<MemorySecrets> = Arc::new(MemorySecrets::default());
        let proton = AccountStore::new(secrets.clone());
        let axion = AccountStore::axion(secrets.clone());
        let mut on_axion = stored();
        on_axion.username = "viewer@home".to_owned();
        on_axion.origin = Origin {
            server: Some(
                axion_client::Pinned {
                    server: "https://drive.example.org/".to_owned(),
                    modulus_key: None,
                    public_link_base: "https://drive.example.org".to_owned(),
                }
                .encode(),
            ),
            server_name: Some("Home".to_owned()),
        };
        let (generation, _) = axion.generation.advance(|| ());
        store_refreshed(&axion.sink(on_axion.origin.clone()), generation, &on_axion);

        assert_eq!(proton.username().unwrap(), None);
        assert!(proton.resume().unwrap().is_none());
        let account = axion.resume().unwrap().expect("signed in");
        assert_eq!(account.kind(), AccountKind::Axion);
        assert_eq!(account.server().unwrap().name, "Home");

        // Signing out of Proton leaves the other account signed in.
        proton.sign_out(None).await.unwrap();
        assert!(axion.resume().unwrap().is_some());
        let mut accounts = Accounts::default();
        accounts.set(AccountKind::Axion, Some(account));
        assert!(accounts.get(AccountKind::Proton).is_none());
        assert!(accounts.get(AccountKind::Axion).is_some());
    }
}
