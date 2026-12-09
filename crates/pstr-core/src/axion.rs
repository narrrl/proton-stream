//! Self-hosted Axion servers. Only in a build with the `axion` feature.
//!
//! Axion is a self-hosted drive server that speaks Proton's Drive API for
//! files and links. It is not Proton and has nothing to do with Proton AG:
//! this module is the only place that knows it exists, and a build without
//! the feature has neither this module nor `axion-client`.
//!
//! What it adds:
//!
//! - an account of its own ([`AccountStore::axion`]), next to the Proton one
//!   and never mixed with it: its session, folders, watch history and synced
//!   profile are kept apart (see [`AccountKind`]);
//! - share links on an Axion server, which open there instead of on Proton.
//!
//! ## Trust
//!
//! A server is asked who it is (`axion/v1/server`) the first time it is used,
//! and what it answers is remembered in the secret store: its address, where
//! it serves public links, and the key it signs its own SRP modulus with. A
//! later sign-in to a server whose key changed is refused
//! (trust on first use), and a link or a session on a remembered server opens
//! without asking it again. Human verification is never sent to Proton's page
//! for one of these servers: the SDK leaves such a configuration without one.

use axion_client::{Pinned, Pins, Resumed};
pub use axion_client::{Server, ServerIdentity};
use proton_drive_rs::ProtonDriveClient;
use proton_sdk::api::HumanVerificationCredential;
use proton_sdk::config::ProtonClientConfiguration;

use crate::account::{Account, AccountKind, AccountStore, Origin, SignIn};
use crate::error::{Error, Result};
use crate::shares::{SecretStore, client_configuration};

/// The secret-store key the remembered servers ([`Pins`]) are kept under.
const SERVERS_KEY: &str = "axion-servers";

/// A self-hosted server as a front end shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerLabel {
    /// What the server calls itself; "Axion" unless its operator renamed it.
    pub name: String,
    /// Its host, so two servers of one name can be told apart.
    pub host: String,
    /// The address signed in to.
    pub url: String,
    /// Whether the session's tokens travel over plain `http://`.
    pub plaintext: bool,
}

impl ServerLabel {
    fn new(server: &Server, name: Option<&str>) -> Self {
        Self {
            name: name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(axion_client::PRODUCT)
                .to_owned(),
            host: server.host().to_owned(),
            url: server.base_url().to_owned(),
            plaintext: server.is_plaintext(),
        }
    }

    /// What a server said about itself, for the sign-in form.
    pub fn of(identity: &ServerIdentity) -> Self {
        Self::new(identity.server(), Some(identity.name()))
    }
}

/// Read an address as typed and ask the server there who it is.
///
/// Proton's own addresses are refused: the Proton account signs in to
/// Proton, and an address on Proton's domains is never treated as a
/// self-hosted server.
pub async fn probe_address(address: &str) -> Result<ServerIdentity> {
    let server = Server::parse(address).map_err(error)?.ok_or_else(|| {
        Error::Config(
            "that is Proton's address; sign in to Proton with the Proton account".to_owned(),
        )
    })?;
    ServerIdentity::probe(&server, &client_configuration())
        .await
        .map_err(error)
}

/// The configuration for `server`: the one remembered for it, offline, or
/// the first time, what it says about itself, which is then remembered.
pub(crate) async fn server_configuration(
    secrets: &dyn SecretStore,
    server: &Server,
) -> Result<ProtonClientConfiguration> {
    if let Some(pinned) = pins(secrets)?.get(server) {
        return pinned.configure(client_configuration()).map_err(error);
    }
    let connection = axion_client::connect(server, client_configuration(), None)
        .await
        .map_err(error)?;
    remember(secrets, connection.pinned);
    Ok(connection.config)
}

/// The configuration a stored session on a self-hosted server resumes with,
/// made without contacting it.
pub(crate) fn resume_configuration(origin: &Origin) -> Result<ProtonClientConfiguration> {
    Ok(resumed(origin)?.config)
}

/// `drive` building public-link URLs on the server the account is on.
pub(crate) fn drive_client(drive: ProtonDriveClient, origin: &Origin) -> ProtonDriveClient {
    match resumed(origin) {
        Ok(resumed) => drive.with_public_link_base(&resumed.pinned.public_link_base),
        Err(_) => drive,
    }
}

/// A sign-in on a self-hosted server finished: remember the server as it
/// was trusted, for its links and the next sign-in.
pub(crate) fn signed_in(secrets: &dyn SecretStore, origin: &Origin) {
    if let Ok(resumed) = resumed(origin) {
        remember(secrets, resumed.pinned);
    }
}

/// The session `origin` describes, on the server it was pinned for.
fn resumed(origin: &Origin) -> Result<Resumed> {
    let saved = origin
        .server
        .as_deref()
        .ok_or_else(|| Error::Config("the session is Proton's".to_owned()))?;
    let pinned = Pinned::decode(saved).map_err(error)?;
    let server = Server::parse(&pinned.server)
        .map_err(error)?
        .ok_or_else(|| Error::Config("a saved self-hosted server is Proton's".to_owned()))?;
    axion_client::resume(&server, client_configuration(), Some(saved)).map_err(error)
}

/// The servers signed in to so far, with the keys first trusted there.
fn pins(secrets: &dyn SecretStore) -> Result<Pins> {
    Ok(secrets
        .get(SERVERS_KEY)?
        .map(|saved| Pins::decode(&saved))
        .unwrap_or_default())
}

/// Remember `pinned`. Best-effort: failing to remember means the server is
/// asked again next time, which is slower but no less safe.
fn remember(secrets: &dyn SecretStore, pinned: Pinned) {
    let written = pins(secrets).and_then(|mut pins| {
        pins.remember(pinned);
        Ok(secrets.set(SERVERS_KEY, &pins.encode())?)
    });
    if let Err(error) = written {
        tracing::warn!(%error, "a self-hosted server could not be remembered");
    }
}

impl AccountStore {
    /// The self-hosted account's store.
    pub fn axion(secrets: std::sync::Arc<dyn SecretStore>) -> Self {
        Self::of_kind(secrets, AccountKind::Axion)
    }

    /// Start signing in on the server `identity` describes (see
    /// [`probe_address`]). The next steps are the Proton account's:
    /// [`SignIn`] says what is needed.
    ///
    /// The server is asked again, and its SRP modulus key must be the one
    /// remembered from the first sign-in there, if any; a server whose key
    /// changed is refused. Such a
    /// server has no human-verification page this app can show, so a
    /// sign-in it gates behind one fails with a message saying so.
    pub async fn sign_in_axion(
        &self,
        identity: &ServerIdentity,
        username: &str,
        password: &str,
    ) -> Result<SignIn> {
        if self.kind() != AccountKind::Axion {
            return Err(Error::SignIn(
                "the Proton account signs in to Proton only".to_owned(),
            ));
        }
        let server = identity.server();
        let pins = pins(self.secrets.as_ref())?;
        let connection = axion_client::connect(server, client_configuration(), pins.get(server))
            .await
            .map_err(error)?;
        let origin = Origin {
            server: Some(connection.pinned.encode()),
            server_name: Some(connection.name.clone()),
        };
        let verification: Option<HumanVerificationCredential> = None;
        match self
            .sign_in_with(connection.config, origin, username, password, verification)
            .await
        {
            Err(Error::HumanVerification(_)) => Err(Error::SignIn(format!(
                "{} asked to confirm you are human, which this app cannot show for a \
                 self-hosted server. Sign in on its web page once, then try again.",
                connection.name
            ))),
            other => other,
        }
    }

    /// The server of the stored account, without touching the network.
    pub fn server(&self) -> Result<Option<ServerLabel>> {
        Ok(self.stored_origin()?.and_then(|origin| label(&origin)))
    }
}

impl Account {
    /// The self-hosted server the account is on; `None` for Proton.
    pub fn server(&self) -> Option<ServerLabel> {
        label(&self.origin)
    }
}

fn label(origin: &Origin) -> Option<ServerLabel> {
    let resumed = resumed(origin).ok()?;
    let server = Server::parse(&resumed.pinned.server).ok().flatten()?;
    Some(ServerLabel::new(&server, origin.server_name.as_deref()))
}

/// An Axion client error, in this crate's terms.
fn error(error: axion_client::Error) -> Error {
    match error {
        axion_client::Error::Proton(error) => Error::Drive(error),
        axion_client::Error::ModulusKeyChanged { pinned, served } => Error::SignIn(format!(
            "The server's sign-in key changed since you last signed in there (was {pinned}, \
             now {}). Someone may be impersonating it, or its operator replaced the key: \
             check with them before you trust it.",
            served.as_deref().unwrap_or("none")
        )),
        other => Error::Config(format!("{} ({other})", other.user_message())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned_at(url: &str) -> Pinned {
        Pinned {
            server: url.to_owned(),
            modulus_key: None,
            public_link_base: url.trim_end_matches('/').to_owned(),
        }
    }

    #[test]
    fn a_session_resumes_on_its_own_server_and_never_asks_proton_to_verify() {
        let origin = Origin {
            server: Some(pinned_at("https://drive.example.org/").encode()),
            server_name: Some("Home".to_owned()),
        };
        let config = resume_configuration(&origin).unwrap();
        assert_eq!(config.base_url, "https://drive.example.org/");
        assert_eq!(config.verification_base(), None);
        let label = label(&origin).unwrap();
        assert_eq!(label.name, "Home");
        assert_eq!(label.host, "drive.example.org");
    }

    #[test]
    fn a_session_whose_server_reads_as_proton_does_not_resume() {
        let origin = Origin {
            server: Some(pinned_at("https://drive-api.proton.me/").encode()),
            server_name: None,
        };
        assert!(resume_configuration(&origin).is_err());
        assert!(resume_configuration(&Origin::default()).is_err());
    }

    #[test]
    fn servers_remembered_before_the_shared_pin_book_still_read() {
        // What `remember` wrote before `axion_client::Pins`: a map of
        // `Pinned` by its own `server`, the base URL.
        let mut map = std::collections::BTreeMap::new();
        let pinned = Pinned {
            modulus_key: Some("KEY".to_owned()),
            ..pinned_at("https://drive.example.org/")
        };
        map.insert(pinned.server.clone(), pinned.clone());
        let saved = serde_json::to_string(&map).unwrap();
        let pins = Pins::decode(&saved);
        let server = Server::parse("https://drive.example.org").unwrap().unwrap();
        assert_eq!(pins.get(&server), Some(&pinned));
        assert_eq!(pins.encode(), saved);
    }

    #[tokio::test]
    async fn proton_addresses_are_not_probed_as_servers() {
        let error = probe_address("https://drive.proton.me").await.unwrap_err();
        assert!(error.to_string().contains("Proton"), "{error}");
    }
}
