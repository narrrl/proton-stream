//! Kotlin-facing Android host for the portable proton-stream crates.
//!
//! This boundary deliberately exposes screen-shaped immutable records rather
//! than the catalog's internal Rust types. Kotlin owns lifecycle and drawing;
//! Rust remains the sole owner of Proton sessions, SQLite and decrypted bytes.

#[cfg(feature = "axion")]
mod axion;
mod files;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{CString, c_char, c_void};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use pstr_core::account::{DriveEntry, PendingSignIn, PlaceKind, SignIn};
use pstr_core::appearance::{Accent, Appearance, Flavor, Palette};
use pstr_core::browse::{Filter, Sort};
use pstr_core::catalog::{
    Catalog, OfflineFile, TitleTrackPrefs, WatchState, build_rows, build_sidecars,
};
use pstr_core::chapters::{Chapter, ChapterRole};
use pstr_core::config::AppDirs;
use pstr_core::details::Known;
use pstr_core::library::{Episode, Library, Title, TitleKind};
use pstr_core::metadata::{
    EpisodeGuide, MetadataConfig, MetadataRecord, ProviderId, TitleMetadata, TitleNames,
};
use pstr_core::prefs::PlaybackPrefs;
use pstr_core::proton_sdk::api::HumanVerificationCredential;
use pstr_core::proton_sdk::ids::{LinkId, VolumeId};
use pstr_core::shares::AccountFolder;
use pstr_core::subtitles::SubtitleTrack;
use pstr_core::sync::WatchSync;
use pstr_core::{
    Account, AccountStore, SecretStore, Share, ShareClient, ShareStore, SharedLibrary,
};
use pstr_stream::{
    BlockSource, COPY_BLOCKS_IN_FLIGHT, DiskCacheConfig, FileBlocks, LibraryOpener, NodeUid,
    StreamConfig, StreamSource, VideoStream,
};
use serde::{Deserialize, Serialize};

/// Supplies rustls-platform-verifier with the Android application context
/// before the SDK creates its first HTTPS client.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_narl_protonstream_native_NativeRuntime_initTls(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JObject<'_>,
    context: jni::objects::JObject<'_>,
) -> jni::sys::jboolean {
    android_logger::init_once(
        android_logger::Config::default()
            // A shipped APK writing rustls handshake internals to logcat is
            // both noise and a disclosure; trace is for a build that asked for
            // it.
            .with_max_level(if cfg!(debug_assertions) {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            })
            .with_tag("protonstream-rust"),
    );
    match rustls_platform_verifier::android::init_with_env(&mut env, context) {
        Ok(()) => jni::sys::JNI_TRUE,
        Err(error) => {
            // Every later HTTPS request will fail certificate validation, and
            // without this the viewer only sees that much later and without a
            // reason.
            log::error!("certificate verifier init: {error}");
            jni::sys::JNI_FALSE
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum BridgeError {
    #[error("{reason}")]
    Failure { reason: String },
}

impl BridgeError {
    fn from_display(error: impl std::fmt::Display) -> Self {
        Self::Failure {
            reason: error.to_string(),
        }
    }
}

/// Without this, uniffi routes an unmapped exception thrown by a Kotlin
/// callback into `handle_callback_unexpected_error`, which panics
/// unconditionally — on whichever thread happened to be calling, including a
/// tokio worker in the middle of a download. Every such exception is now an
/// ordinary `BridgeError` the caller can decide about.
impl From<uniffi::UnexpectedUniFFICallbackError> for BridgeError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failure {
            reason: error.reason,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AndroidPaths {
    pub config: String,
    pub data: String,
    pub cache: String,
}

/// A subtitle file beside an episode, opened and published for the native
/// player like the episode itself. The player releases `handle` when mpv
/// closes it; one never handed to mpv goes back through
/// `pstr_android_stream_release`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SubtitleFileRecord {
    pub handle: u64,
    /// What else the file name says — "forced", "SDH" — or "External".
    pub title: String,
    pub language: Option<String>,
}

/// An episode's subtitle files, and which to turn on when the episode has
/// none of its own playing.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct SubtitleFilesRecord {
    pub files: Vec<SubtitleFileRecord>,
    pub preferred: Option<u32>,
}

/// Episodes of one title that a background crawl found, for a notification.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NewEpisodesRecord {
    pub title_key: String,
    pub title: String,
    pub count: u32,
    /// The first new episode's label — "S01E04" — when there is one.
    pub first: Option<String>,
}

/// Android implements this with an AES-GCM key held by Android Keystore.
#[uniffi::export(callback_interface)]
pub trait AndroidSecretStore: Send + Sync {
    fn set(&self, key: String, value: String) -> Result<(), BridgeError>;
    fn get(&self, key: String) -> Result<Option<String>, BridgeError>;
    fn delete(&self, key: String) -> Result<(), BridgeError>;
}

struct SecretAdapter(Box<dyn AndroidSecretStore>);

impl SecretStore for SecretAdapter {
    fn set(&self, key: &str, value: &str) -> pstr_core::proton_auth_rs::Result<()> {
        self.0
            .set(key.to_owned(), value.to_owned())
            .map_err(|error| pstr_core::proton_auth_rs::Error::Store(error.to_string()))
    }

    fn get(&self, key: &str) -> pstr_core::proton_auth_rs::Result<Option<String>> {
        self.0
            .get(key.to_owned())
            .map_err(|error| pstr_core::proton_auth_rs::Error::Store(error.to_string()))
    }

    fn delete(&self, key: &str) -> pstr_core::proton_auth_rs::Result<()> {
        self.0
            .delete(key.to_owned())
            .map_err(|error| pstr_core::proton_auth_rs::Error::Store(error.to_string()))
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ShareRecord {
    pub id: String,
    pub name: String,
    pub has_custom_password: bool,
    /// A folder of the signed-in account rather than a public link.
    #[uniffi(default = false)]
    pub from_account: bool,
    /// When the last crawl here finished, Unix seconds. `None` before one has.
    #[uniffi(default = None)]
    pub crawled_at: Option<i64>,
    /// Playable files that crawl stored.
    #[uniffi(default = None)]
    pub crawl_files: Option<u64>,
    /// Of those, how many no earlier crawl had seen.
    #[uniffi(default = None)]
    pub crawl_added: Option<u64>,
    /// Why the last attempt failed, until one succeeds.
    #[uniffi(default = None)]
    pub crawl_error: Option<String>,
}

fn share_record(share: Share) -> ShareRecord {
    ShareRecord {
        from_account: share.folder.is_some(),
        id: share.id,
        name: share.name,
        has_custom_password: share.has_custom_password,
        crawled_at: None,
        crawl_files: None,
        crawl_added: None,
        crawl_error: None,
    }
}

/// Where the Proton account stands.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AccountState {
    SignedOut,
    SignedIn {
        username: String,
    },
    /// A sign-in is waiting for a second-factor code.
    SecondFactor,
    /// A sign-in is waiting for the mailbox password.
    MailboxPassword,
}

/// What a sign-in step led to.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SignInOutcome {
    Done {
        username: String,
    },
    SecondFactor,
    MailboxPassword,
    /// Proton wants a CAPTCHA first. Show `url` in a WebView, read the token
    /// out of its messages with [`verification_token`], and sign in again with
    /// it.
    HumanVerification {
        url: String,
    },
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncRecord {
    /// Episodes whose position another device had newer.
    pub applied: u32,
    pub uploaded: bool,
    /// Other installations whose history was read.
    pub devices: u32,
    /// Shares another device added or changed, configured here and not yet
    /// crawled. Crawl each.
    pub shares_added: Vec<String>,
    /// Shares another device removed, gone here with their offline files.
    /// Drop any download state kept for them.
    pub shares_removed: Vec<String>,
    /// Whether settings changed: repaint, and re-read the metadata settings.
    pub settings_changed: bool,
    /// Hand-picked matches and per-show track choices taken.
    pub titles: u32,
    /// Whether My List changed: reload the library.
    #[uniffi(default = false)]
    pub list_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlaceType {
    MyFiles,
    Device,
    SharedWithMe,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DrivePlaceRecord {
    pub kind: PlaceType,
    pub name: String,
    pub volume_id: String,
    pub link_id: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DriveEntryRecord {
    pub name: String,
    pub volume_id: String,
    pub link_id: String,
    pub is_folder: bool,
    pub size: Option<u64>,
    pub is_video: bool,
}

fn drive_entry_record(entry: DriveEntry) -> DriveEntryRecord {
    DriveEntryRecord {
        is_video: entry
            .media_type
            .as_deref()
            .is_some_and(|media| media.starts_with("video/")),
        name: entry.name,
        volume_id: entry.uid.volume_id.as_str().to_owned(),
        link_id: entry.uid.link_id.as_str().to_owned(),
        is_folder: entry.is_folder,
        size: entry.size.and_then(|size| u64::try_from(size).ok()),
    }
}

/// The answer in a message the verification page posted, or `None` for one of
/// its other messages. See [`SignInOutcome::HumanVerification`].
///
/// The answer is opaque to the caller: pass it to `sign_in` unchanged. It is
/// the completion message itself, because the retry needs the method the
/// viewer used (`captcha`, `email`, `sms`) as well as the token.
#[uniffi::export]
pub fn verification_token(message: String) -> Option<String> {
    pstr_core::account::verification_token(&message).map(|_| message)
}

/// The credential for an answer from [`verification_token`]. A bare token, as
/// older callers passed, is a CAPTCHA token.
fn verification_credential(answer: String) -> HumanVerificationCredential {
    pstr_core::account::verification_answer(&answer)
        .unwrap_or_else(|| HumanVerificationCredential::captcha(answer))
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum TitleType {
    Series,
    Film,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum MetadataProvider {
    AniList,
    Tmdb,
    /// Never chosen in the settings: what AniList hands a show it does not
    /// have. Seen on a [`MatchRecord`] from a hand search.
    TvMaze,
}

/// A palette family. The shared `pstr_core::appearance::Flavor`; Axion's two
/// only in the Axion build, listed first there as the settings page shows them.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FlavorChoice {
    #[cfg(feature = "axion")]
    Axion,
    #[cfg(feature = "axion")]
    AxionLight,
    Proton,
    ProtonLight,
    Latte,
    Frappe,
    Macchiato,
    Mocha,
}

/// The one strong colour. The shared `pstr_core::appearance::Accent`.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum AccentChoice {
    Mauve,
    Pink,
    Sky,
    PinkSky,
    Lavender,
    Blue,
    Teal,
    Peach,
    Copper,
    Red,
}

/// What the viewer chose, stored where the desktop client reads it too.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AppearanceRecord {
    pub flavor: FlavorChoice,
    pub accent: AccentChoice,
    pub gradients: bool,
    /// Which name a title goes by. Shared with the desktop.
    pub names: TitleNamesChoice,
}

/// The shared `pstr_core::metadata::TitleNames`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TitleNamesChoice {
    /// The share's folder name.
    Library,
    English,
    Romaji,
}

/// What a genre, studio or director chip opens: the shared
/// `pstr_core::discover::Facet`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum BrowseFacet {
    Genre { name: String },
    Studio { name: String },
    Person { name: String },
}

/// One episode a search found by its provider name.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EpisodeMatchRecord {
    pub title_key: String,
    pub link_id: String,
    /// `S01E05`.
    pub label: String,
    pub name: String,
}

/// A genre, studio or person a search named, with how many titles carry it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FacetCountRecord {
    pub facet: BrowseFacet,
    pub count: u32,
}

/// What a search found besides titles; the shared
/// `pstr_core::discover::Found`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchExtrasRecord {
    pub episodes: Vec<EpisodeMatchRecord>,
    /// Directors and studios.
    pub people: Vec<FacetCountRecord>,
    pub genres: Vec<FacetCountRecord>,
    /// The library these came from; see [`AndroidEngine::library_revision`].
    #[uniffi(default = 0)]
    pub revision: u64,
}

impl From<pstr_core::discover::Facet> for BrowseFacet {
    fn from(facet: pstr_core::discover::Facet) -> Self {
        use pstr_core::discover::Facet;
        match facet {
            Facet::Genre(name) => Self::Genre { name },
            Facet::Studio(name) => Self::Studio { name },
            Facet::Person(name) => Self::Person { name },
        }
    }
}

impl BrowseFacet {
    fn core(&self) -> pstr_core::discover::Facet {
        use pstr_core::discover::Facet;
        match self {
            Self::Genre { name } => Facet::Genre(name.clone()),
            Self::Studio { name } => Facet::Studio(name.clone()),
            Self::Person { name } => Facet::Person(name.clone()),
        }
    }
}

/// The shared `pstr_core::browse::Filter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryFilter {
    All,
    MyList,
    Series,
    Films,
    Watching,
    Unwatched,
    Downloaded,
}

/// The shared `pstr_core::browse::Sort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibrarySort {
    Name,
    Recent,
    Added,
    Release,
    Rating,
    Popularity,
}

/// One tile of the library grid.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TileRecord {
    /// The title drawn.
    pub key: String,
    /// How many other titles of its franchise it stands for.
    pub folded: u32,
}

/// One row of titles that share a director, studio or genre.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ShelfRecord {
    pub label: String,
    pub keys: Vec<String>,
}

/// The library grid, ordered and folded, and the shelves above it — what
/// `pstr_core::browse` and `pstr_core::shelves` make of the library, as keys
/// into [`AndroidEngine::library`]'s titles.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ArrangementRecord {
    pub tiles: Vec<TileRecord>,
    /// Empty while searching: a shelf of titles the search did not find reads
    /// as the search not working.
    pub shelves: Vec<ShelfRecord>,
    /// The library the keys are into; see [`AndroidEngine::library_revision`].
    /// A client holding titles of another revision fetches them again.
    #[uniffi(default = 0)]
    pub revision: u64,
    /// The search this arrangement answers, as it was asked.
    #[uniffi(default = "")]
    pub query: String,
}

/// One flavour and accent resolved into colours, packed as `0xAARRGGBB`.
///
/// Resolved in Rust rather than in Kotlin on purpose: the ramps, the accent
/// pairings and the contrast rule that picks readable ink are one
/// implementation shared with the desktop client, so a flavour looks like
/// itself on both.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PaletteRecord {
    pub background: u32,
    pub surface: u32,
    pub sunken: u32,
    pub card: u32,
    pub card_hover: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_alt: u32,
    pub accent_dim: u32,
    pub accent_ink: u32,
    pub on_accent: u32,
    pub danger: u32,
    /// One step further from the page than `card_hover`.
    ///
    /// Not a colour the palette names, and not one the desktop needs: Material's
    /// containment ladder has five rungs where the palette has three, and the
    /// top one is what `Card` fills with. Derived here rather than in Kotlin so
    /// that the blend is still the shared one — mixing in sRGB rather than in
    /// linear light would put this rung on a different curve to every other
    /// colour in the app.
    pub elevated: u32,
    /// `danger` taken down towards the page, for an error *container* rather
    /// than error ink.
    pub danger_dim: u32,
    /// The small warm colour: badges, a rating star, a focus ring's inner edge.
    pub highlight: u32,
    pub light: bool,
}

/// The stored palette, read without building an engine.
///
/// [`AndroidEngine`] opens SQLite, spins a Tokio runtime and unlocks a Keystore
/// key — far too much to block an activity's `onCreate` on, and blocking it is
/// the point: a palette that arrives one frame late is a flash of the wrong
/// theme on every cold start. The choice is one small JSON file, so this reads
/// exactly that and resolves it.
///
/// Infallible on purpose. A theme file that will not parse falls back to the
/// defaults here exactly as it does everywhere else — it must never be a reason
/// the library does not open.
#[uniffi::export]
pub fn stored_palette(paths: AndroidPaths) -> PaletteRecord {
    let appearance = AppDirs::from_paths(paths.config, paths.data, paths.cache)
        .and_then(|dirs| pstr_core::appearance::load(&dirs))
        .unwrap_or_default();
    palette_record(&appearance_record(appearance))
}

/// The colour a picture leaves behind, as `0xAARRGGBB`, opaque: the shared
/// `pstr_core::appearance::mood` over [`pixels`], which are `0xAARRGGBB` too —
/// what `Bitmap.getPixels` hands back. `None` for nothing opaque.
///
/// The client squeezes the picture to a few hundred pixels first; this is the
/// weighting, kept in one place so every client lands on the same colour.
#[uniffi::export]
pub fn picture_mood(pixels: Vec<u32>) -> Option<u32> {
    pstr_core::appearance::mood(pixels.into_iter().map(|argb| {
        let channel = |shift: u32| ((argb >> shift) & 0xff) as u8;
        (
            pstr_core::appearance::Rgb::new(channel(16), channel(8), channel(0)),
            channel(24),
        )
    }))
    .map(pstr_core::appearance::Rgb::argb)
}

/// What an airing show's tile says about its next episode, `Ep 8 · in 2 d`;
/// see `pstr_core::news::countdown`.
#[uniffi::export]
pub fn airing_countdown(episode: u32, at: i64, now: i64) -> String {
    pstr_core::news::countdown(episode, at, now)
}

/// What kind of thing a [`BrowseFacet`] names — `Genre`, `Studio`,
/// `Person` — for over the heading of its page.
#[uniffi::export]
pub fn facet_kind(facet: BrowseFacet) -> String {
    facet.core().kind().to_owned()
}

/// The page colour `background` tinted by a picture's [`picture_mood`], for
/// the veils over that picture. All `0xAARRGGBB`; see
/// `pstr_core::appearance::mood_veil`.
#[uniffi::export]
pub fn mood_veil(background: u32, mood: u32, light: bool) -> u32 {
    let rgb = |argb: u32| {
        pstr_core::appearance::Rgb::new((argb >> 16) as u8, (argb >> 8) as u8, argb as u8)
    };
    pstr_core::appearance::mood_veil(rgb(background), rgb(mood), light).argb()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MetadataSettingsRecord {
    pub enabled: bool,
    pub provider: MetadataProvider,
    pub language: String,
    pub ready: bool,
}

/// What one enrichment pass did, for the viewer who pressed the button.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct MatchSummary {
    pub matched: u32,
    pub unmatched: u32,
    pub failed: u32,
    pub episodes: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MatchRecord {
    pub provider: MetadataProvider,
    pub remote_id: String,
    pub name: String,
    pub original_name: Option<String>,
    pub overview: Option<String>,
    pub year: Option<u32>,
    pub kind: TitleType,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    pub episode_count: Option<u32>,
    pub external_url: Option<String>,
    /// `TitleDetails` as JSON, opaque to Kotlin: carried so that a match
    /// picked by hand keeps the studios, relations and dates search found,
    /// rather than losing them on the way back across the bridge.
    pub details: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EpisodeRecord {
    pub share_id: String,
    pub volume_id: String,
    pub link_id: String,
    pub name: String,
    pub label: String,
    pub detail: String,
    pub season: Option<u32>,
    pub number: Option<u32>,
    pub size: Option<u64>,
    pub progress: Option<f64>,
    pub resume_at: Option<f64>,
    pub watched: bool,
    pub offline: bool,
    /// What the metadata provider calls this episode, if it named it.
    pub provider_name: Option<String>,
    pub provider_overview: Option<String>,
    pub still_url: Option<String>,
    pub air_date: Option<String>,
    /// When this episode was last played, as a Unix timestamp; 0 if never.
    ///
    /// What a continue-watching shelf orders by — "where I was last" is a
    /// question about time, and progress alone cannot answer it.
    pub last_played: i64,
    /// The provider's running time, in minutes.
    #[uniffi(default = None)]
    pub runtime: Option<u32>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SeasonRecord {
    pub number: Option<u32>,
    pub label: String,
    pub episodes: Vec<EpisodeRecord>,
    /// The season's own provider entry, where it is one — see
    /// `pstr_core::metadata::SeasonArt`. Shown in place of the title's while
    /// the season is picked; `None` keeps the title's.
    #[uniffi(default = None)]
    pub entry_name: Option<String>,
    #[uniffi(default = None)]
    pub poster_url: Option<String>,
    #[uniffi(default = None)]
    pub overview: Option<String>,
    #[uniffi(default = None)]
    pub year: Option<u32>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TitleRecord {
    pub key: String,
    pub name: String,
    pub year: Option<u32>,
    pub kind: TitleType,
    pub watched_count: u64,
    pub episode_count: u64,
    pub canonical_name: Option<String>,
    pub original_name: Option<String>,
    pub overview: Option<String>,
    pub metadata_provider: Option<MetadataProvider>,
    pub metadata_id: Option<String>,
    pub metadata_year: Option<u32>,
    pub metadata_kind: Option<TitleType>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    pub provider_episode_count: Option<u32>,
    pub external_url: Option<String>,
    pub manual_match: bool,
    pub seasons: Vec<SeasonRecord>,
    /// The name to show, as the viewer's name setting has it.
    pub display_name: String,
    /// The widest art there is: fanart, else the provider's banner.
    pub wide_url: Option<String>,
    /// `TV`, `Film`, `OVA` — the provider's format, said for a person.
    pub format_label: Option<String>,
    /// `Spring 2013`.
    pub season_label: Option<String>,
    pub studios: Vec<String>,
    pub directors: Vec<String>,
    pub tags: Vec<String>,
    /// Still airing.
    pub airing: bool,
    /// The next episode to air and when, Unix seconds — only while that is
    /// still ahead.
    pub next_episode: Option<u32>,
    pub next_airing_at: Option<i64>,
    /// Every season, film and special of its franchise in the order they came
    /// out, its own included; empty for a title that is all there is. The one
    /// list a title's page shows: see `pstr_core::franchise::parts`.
    pub franchise: Vec<FranchisePartRecord>,
    /// Where Continue watching picks this title up, as an index into its
    /// episodes in display order: the part-watched one, or the one after the
    /// episode finished last. `None` keeps it off the shelf. See
    /// `pstr_core::library::Title::continue_with`.
    pub continue_index: Option<u32>,
    /// The title's name as lettering, a transparent PNG with its source's
    /// padding still around it — trim it before drawing.
    #[uniffi(default = None)]
    pub logo_url: Option<String>,
    /// Minutes: an episode's length for a series, the running time of a film.
    #[uniffi(default = None)]
    pub runtime: Option<u32>,
    /// What most of its files' names say about them — `4K`, `HDR`, `10-bit`,
    /// `Dual audio` — in that order. Never a release group's name.
    #[uniffi(default = [])]
    pub quality: Vec<String>,
    /// The languages of its audio and its subtitles, in a line, once a file of
    /// it has been read.
    #[uniffi(default = None)]
    pub languages: Option<String>,
    /// `Airing`, `Finished`, `Upcoming`, `On hiatus` or `Cancelled`: the
    /// shared `TitleDetails::status_label`.
    #[uniffi(default = None)]
    pub status: Option<String>,
    /// On My List.
    #[uniffi(default = false)]
    pub on_list: bool,
    /// `New`, or `3 new` on a show being watched; see `pstr_core::news`.
    #[uniffi(default = None)]
    pub badge: Option<String>,
    /// The characters, main ones first, with who voices them.
    #[uniffi(default = [])]
    pub cast: Vec<CastRecord>,
    /// The trailer's page, to open in the browser; see
    /// `pstr_core::metadata::Trailer::url`.
    #[uniffi(default = None)]
    pub trailer_url: Option<String>,
    /// The folders this title was joined from, first season first; empty for
    /// one that is a single folder. Each has a match of its own to change.
    #[uniffi(default = [])]
    pub parts: Vec<TitlePartRecord>,
}

/// One entry of a franchise's list: `pstr_core::franchise::Part`. The page
/// numbers them by their place in it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FranchisePartRecord {
    /// The title it is on the page of, and which of its seasons it is.
    pub key: String,
    pub season: u32,
    /// `Season 2`, `Dawn of the Deep Soul`.
    pub name: String,
    /// `Film · Recap · 2019`.
    pub facts: String,
    pub poster_url: Option<String>,
    /// How much of it is seen, `1.0` for all of it; `None` when not started.
    pub progress: Option<f64>,
    /// The part to go on to after this one, as an index into the list.
    pub next: Option<u32>,
}

/// One folder of a joined title: `pstr_core::library::TitlePart`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TitlePartRecord {
    /// What `search_matches`, `choose_match` and `forget_match` take.
    pub key: String,
    pub name: String,
}

/// One character and who voices them: the shared
/// `pstr_core::metadata::CastMember`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CastRecord {
    pub character: String,
    pub character_image: Option<String>,
    pub actor: Option<String>,
    pub actor_image: Option<String>,
}

/// Playback preferences that outlive one file, one title and one launch.
///
/// The bridge shape of [`pstr_core::prefs::PlaybackPrefs`] — deliberately the
/// same store the desktop client uses, so there is one definition of what a
/// viewer's language and volume choices are rather than one per front end.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaybackPrefsRecord {
    /// 0–100.
    pub volume: f64,
    pub muted: bool,
    /// The language tag of the audio track to prefer — "jpn", "eng". `None`
    /// leaves the choice to the container's default.
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub subtitles: bool,
    pub autoplay_next: bool,
    pub auto_skip: bool,
    /// 1.0 is the file's own rate; the bridge clamps to what mpv can play.
    pub speed: f64,
}

/// How subtitles look: the part of [`pstr_core::prefs::SubtitleStyle`] a
/// remote or a thumb can set. What it leaves out (font, outline, shadow, blur)
/// is kept as stored, so a style made on the desktop survives a change here.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SubtitleStyleRecord {
    /// Relative to mpv's own size, 0.5–2.5.
    pub scale: f64,
    pub bold: bool,
    pub italic: bool,
    /// The text's colour, `0xRRGGBBAA`.
    pub colour: u32,
    /// A box behind each line rather than an outline round each letter.
    pub boxed: bool,
    /// The box's colour, `0xRRGGBBAA`; its alpha is the box's opacity.
    pub box_colour: u32,
    /// Percent of the picture's height from the top; 100 is the bottom edge.
    pub position: f64,
    /// Whether styled (ASS) tracks are drawn in this style too.
    pub restyle_styled: bool,
}

/// One mpv option, by name, as the player sets it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MpvOptionRecord {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WatchStateRecord {
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub watched: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TrackPreferencesRecord {
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub subtitles: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct OfflineRecord {
    pub share_id: String,
    pub link_id: String,
    pub revision_id: String,
    pub size: u64,
    /// Catalog metadata for display/grouping. `None` only when a retained row
    /// no longer has a catalog node; `library()` prunes that state on refresh.
    pub episode: Option<EpisodeRecord>,
}

/// One chapter as the JNI adapter read it out of mpv's `chapter-list`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ChapterRecord {
    pub index: i64,
    pub title: Option<String>,
    pub start: f64,
}

/// What a chapter is, once the rest of the file has been taken into account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChapterKind {
    Opening,
    Ending,
    Preview,
    Content,
}

/// A chapter with everything the player needs to draw and jump to it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChapterEntry {
    pub index: i64,
    /// Never empty: an unnamed chapter is still a place in the file.
    pub label: String,
    pub start: f64,
    /// The next chapter's start, or the end of the file. `None` while the
    /// duration is still unknown and this is the last chapter — there is
    /// nowhere to skip to, and a button that seeks to zero is worse than none.
    pub end: Option<f64>,
    pub kind: ChapterKind,
}

/// Every chapter of the open file, resolved.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ChapterPlan {
    pub entries: Vec<ChapterEntry>,
    /// Where the run of chapters that ends the episode begins — the point an
    /// "up next" countdown starts from. `None` for a file that ends on content.
    pub credits_start: Option<f64>,
}

/// A stretch AniSkip says is the opening or the ending of the open file.
/// See `pstr_core::chapters::with_skip_ranges`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SkipRangeRecord {
    /// `Opening` or `Ending`.
    pub kind: ChapterKind,
    pub start: f64,
    pub end: f64,
}

/// What the player may offer to skip right now.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SkipOffer {
    pub label: String,
    /// Where skipping lands, which is the end of the chapter it skips.
    pub target: f64,
}

/// Resolve a file's chapters through the same rules the desktop player uses
/// (`pstr_core::chapters`), so an opening called `Intro` is read identically on
/// both. Kotlin reads the list out of mpv; the verdict is reached here.
///
/// `skips` is what AniSkip said about the file, empty until it has: cut into
/// the chapters when the file's own name no opening or ending.
#[uniffi::export]
pub fn chapter_plan(
    chapters: Vec<ChapterRecord>,
    duration: Option<f64>,
    skips: Vec<SkipRangeRecord>,
) -> ChapterPlan {
    let duration = duration.filter(|duration| *duration > 0.0);
    let chapters: Vec<Chapter> = chapters
        .into_iter()
        .map(|chapter| Chapter {
            index: chapter.index,
            title: chapter
                .title
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty()),
            start: chapter.start,
        })
        .collect();
    let skips: Vec<pstr_core::chapters::SkipRange> = skips
        .into_iter()
        .filter_map(|skip| {
            let role = match skip.kind {
                ChapterKind::Opening => ChapterRole::Opening,
                ChapterKind::Ending => ChapterRole::Ending,
                ChapterKind::Preview | ChapterKind::Content => return None,
            };
            Some(pstr_core::chapters::SkipRange {
                role,
                start: skip.start,
                end: skip.end,
            })
        })
        .collect();
    let chapters = pstr_core::chapters::with_skip_ranges(&chapters, &skips, duration);
    let roles = pstr_core::chapters::roles(&chapters, duration);
    ChapterPlan {
        credits_start: pstr_core::chapters::credits_start(&chapters, &roles),
        entries: chapters
            .iter()
            .zip(&roles)
            .enumerate()
            .map(|(index, (chapter, role))| ChapterEntry {
                index: chapter.index,
                label: chapter.label(),
                start: chapter.start,
                end: pstr_core::chapters::chapter_end(&chapters, index, duration),
                kind: chapter_kind(*role),
            })
            .collect(),
    }
}

/// The one thing worth offering to skip at this position, if any.
///
/// Nothing is offered once the end of the chapter is behind the playhead: the
/// last chapter of a file "ends" at the duration, and a skip button that sits
/// there through the credits is one that never goes away.
#[uniffi::export]
pub fn skip_offer(plan: &ChapterPlan, position: f64) -> Option<SkipOffer> {
    let entry = plan
        .entries
        .iter()
        .rposition(|entry| position + f64::EPSILON >= entry.start)
        .and_then(|index| plan.entries.get(index))?;
    let label = match entry.kind {
        ChapterKind::Opening => "Skip opening",
        ChapterKind::Ending => "Skip ending",
        ChapterKind::Preview => "Skip preview",
        ChapterKind::Content => return None,
    };
    let target = entry.end.filter(|end| *end > position)?;
    Some(SkipOffer {
        label: label.to_owned(),
        target,
    })
}

fn chapter_kind(role: ChapterRole) -> ChapterKind {
    match role {
        ChapterRole::Opening => ChapterKind::Opening,
        ChapterRole::Ending => ChapterKind::Ending,
        ChapterRole::Preview => ChapterKind::Preview,
        ChapterRole::Content => ChapterKind::Content,
    }
}

/// One subtitle track as the player read it out of mpv's `track-list`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SubtitleTrackRecord {
    pub id: i64,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
    pub selected: bool,
}

/// The dialogue track to play in place of the subtitle track mpv chose, when
/// mpv chose the signs and songs (`pstr_core::subtitles`). Asked once per file,
/// as soon as mpv has loaded it and made its own pick.
#[uniffi::export]
pub fn full_subtitles_instead(tracks: Vec<SubtitleTrackRecord>) -> Option<i64> {
    let tracks: Vec<SubtitleTrack> = tracks
        .into_iter()
        .map(|track| SubtitleTrack {
            id: track.id,
            language: track
                .language
                .filter(|language| !language.trim().is_empty()),
            title: track.title.filter(|title| !title.trim().is_empty()),
            default: track.default,
            forced: track.forced,
            selected: track.selected,
        })
        .collect();
    pstr_core::subtitles::full_instead(&tracks)
}

/// What the app is holding on disk. Offline episodes are the viewer's, the
/// block cache is not: only the latter may be reclaimed without asking.
#[derive(Debug, Clone, uniffi::Record)]
pub struct StorageUsageRecord {
    pub offline_bytes: u64,
    pub offline_count: u64,
    /// Bytes in `.part` files of downloads that were paused or interrupted.
    pub partial_bytes: u64,
    pub cache_bytes: u64,
}

/// Implemented by a WorkManager worker. Cancellation is polled only between
/// complete Proton blocks, so a retained `.part` file is always resumable.
///
/// Both are fallible because the implementation is Android's: `setForegroundAsync`
/// throws routinely on API 31+ when the app is backgrounded, and a throw that
/// cannot be reported is a panic on the tokio worker carrying the download.
#[uniffi::export(callback_interface)]
pub trait DownloadObserver: Send + Sync {
    fn on_progress(&self, downloaded: u64, total: u64) -> Result<(), BridgeError>;
    fn is_cancelled(&self) -> Result<bool, BridgeError>;
}

/// A spawned task that dies with the caller that is waiting on it.
///
/// UniFFI cancellation drops the Rust future, and dropping a bare `JoinHandle`
/// *detaches* the task rather than aborting it — so backing out of a screen
/// leaves its provider requests and SQLite writes running, and a cancelled
/// download keeps calling back into a `DownloadObserver` WorkManager considers
/// dead. Abort points are await points, so a blocking SQLite statement always
/// completes; what is abandoned is the work after it.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Why a link could not be added, in words a viewer can act on.
///
/// A link that is already in the library and one that is not a link at all
/// say so themselves; anything else failed at the handshake, where a wrong
/// custom password and an expired link look the same from here.
fn add_share_failure(error: &pstr_core::Error) -> String {
    match error {
        pstr_core::Error::Config(reason) => reason.clone(),
        pstr_core::Error::Drive(_) => format!(
            "Could not open that link: {error}. Check that it is complete, \
             still shared, and that the password is right."
        ),
        other => other.to_string(),
    }
}

/// `runtime.spawn(task)`, with the handle wrapped so the task is aborted if the
/// caller stops waiting. Awaits to exactly what `JoinHandle` does.
fn spawned<T: Send + 'static>(
    runtime: &tokio::runtime::Runtime,
    task: impl std::future::Future<Output = T> + Send + 'static,
) -> AbortOnDrop<T> {
    AbortOnDrop(runtime.spawn(task))
}

impl<T> std::future::Future for AbortOnDrop<T> {
    type Output = std::result::Result<T, tokio::task::JoinError>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut self.get_mut().0).poll(context)
    }
}

/// A progress report that could not be delivered is not a reason to abandon a
/// transfer: the bytes are on disk either way, and the UI it feeds is
/// rebuildable from `DownloadStateStore`.
fn report(observer: &dyn DownloadObserver, downloaded: u64, total: u64) {
    if let Err(error) = observer.on_progress(downloaded, total) {
        log::warn!("download progress could not be reported: {error}");
    }
}

/// An unanswerable cancellation question is answered "no": the download keeps
/// going, WorkManager stops the worker on its own schedule, and the retained
/// `.part` file makes the next attempt a resume rather than a restart.
fn cancelled(observer: &dyn DownloadObserver) -> bool {
    observer.is_cancelled().unwrap_or(false)
}

/// A seekable revision for libmpv's Android stream callback.
#[derive(uniffi::Object)]
pub struct AndroidStream {
    runtime: Arc<tokio::runtime::Runtime>,
    stream: VideoStream,
    /// Tripped by libmpv's `cancel_fn`, through
    /// [`pstr_android_stream_cancel`].
    ///
    /// A block fetch is a network round trip on a 4 MiB body, and the demuxer
    /// thread parked inside one cannot be joined until it returns. That thread
    /// is what `mpv_terminate_destroy` waits on, so without a way to interrupt
    /// the read, closing the player on a degraded connection blocks for a whole
    /// block — and a seek issued during one does not take effect until it
    /// finishes.
    cancel: tokio::sync::Notify,
    /// libmpv's reads that failed and are to be tried again.
    outage: pstr_stream::Outage,
    /// Set for good once nobody wants the file's fonts any more; see
    /// [`pstr_android_stream_fonts`].
    fonts_unwanted: tokio::sync::watch::Sender<bool>,
    /// The registry id this stream was published under, once it has been.
    native_id: Mutex<Option<u64>>,
    /// How many of libmpv's streams have it open. mpv opens one file twice
    /// when it checks an ordered-chapters episode for a second segment, and
    /// closes that one at once: the release it makes must not take the
    /// stream the episode is still playing from.
    opens: AtomicUsize,
}

#[uniffi::export]
impl AndroidStream {
    pub fn size(&self) -> u64 {
        self.stream.size()
    }

    pub fn revision_id(&self) -> String {
        self.stream.revision_id().to_owned()
    }

    /// Publish this stream to the in-process libmpv adapter. The returned
    /// token contains no secret and is meaningful only in this process.
    pub fn native_handle(self: Arc<Self>) -> u64 {
        // One id per stream: a second call must not mint a second registry
        // entry, which nothing would ever release.
        let mut published = self.native_id.lock();
        if let Some(id) = *published {
            return id;
        }
        let id = NEXT_NATIVE_STREAM.fetch_add(1, Ordering::Relaxed);
        native_streams().lock().insert(id, Arc::clone(&self));
        *published = Some(id);
        id
    }
}

impl AndroidStream {
    fn new(runtime: Arc<tokio::runtime::Runtime>, stream: VideoStream) -> Self {
        Self {
            runtime,
            stream,
            cancel: tokio::sync::Notify::new(),
            outage: pstr_stream::Outage::default(),
            fonts_unwanted: tokio::sync::watch::Sender::new(false),
            native_id: Mutex::new(None),
            opens: AtomicUsize::new(0),
        }
    }

    /// Remember whether the last read failed for good; see
    /// [`pstr_android_stream_failed`].
    fn set_failed(&self, failed: bool) {
        let Some(id) = *self.native_id.lock() else {
            return;
        };
        let mut streams = failed_streams().lock();
        if failed {
            streams.insert(id);
        } else {
            streams.remove(&id);
        }
    }

    /// Read decrypted bytes strictly inside the native boundary. This is not a
    /// UniFFI export: only `pstr_android_stream_read` may move these bytes, and
    /// it copies them directly into libmpv-owned memory.
    ///
    /// One attempt. The caller makes the next one, because only it knows for
    /// certain whether libmpv still wants the bytes: a cancel that arrives
    /// between two reads reaches nobody here.
    fn read_range_for_native(&self, offset: u64, length: u64) -> NativeRead {
        self.runtime.block_on(async {
            let attempt = async {
                let error = match self.stream.read_range(offset, length).await {
                    Ok(bytes) => {
                        self.outage.end();
                        self.set_failed(false);
                        return NativeRead::Bytes(bytes);
                    }
                    Err(error) => error,
                };
                let Some(pause) = self.outage.pause(&error) else {
                    log::warn!("a stream read failed for good: {error}");
                    self.set_failed(true);
                    return NativeRead::Failed;
                };
                log::info!("a stream read failed, trying again: {error}");
                tokio::time::sleep(pause).await;
                NativeRead::Again
            };
            tokio::select! {
                read = attempt => read,
                () = self.cancel.notified() => NativeRead::Failed,
            }
        })
    }
}

/// What one attempt at a read came to.
enum NativeRead {
    Bytes(Vec<u8>),
    /// The connection is gone, and may come back.
    Again,
    Failed,
}

/// What [`pstr_android_stream_read`] returns for [`NativeRead::Again`].
const READ_AGAIN: i64 = -2;

/// Takes one attached font: `context`, its file name (UTF-8, terminated), its
/// bytes and their count. Name and bytes are borrowed for the call.
type TakeFont = unsafe extern "C" fn(*mut c_void, *const c_char, *const u8, usize);

static NEXT_NATIVE_STREAM: AtomicU64 = AtomicU64::new(1);
static NATIVE_STREAMS: OnceLock<Mutex<HashMap<u64, Arc<AndroidStream>>>> = OnceLock::new();

fn native_streams() -> &'static Mutex<HashMap<u64, Arc<AndroidStream>>> {
    NATIVE_STREAMS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The ids of streams whose last read failed for good. Apart from the streams,
/// because libmpv closes a file before it says how the file ended.
fn failed_streams() -> &'static Mutex<HashSet<u64>> {
    static FAILED: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    FAILED.get_or_init(Mutex::default)
}

/// Blocking C ABI used only by libmpv's demuxer thread. Kotlin never receives
/// plaintext media bytes, and the handle cannot be resolved outside this
/// process.
///
/// # Safety
///
/// `buffer` must point to at least `length` bytes of writable memory for the
/// duration of this call. The caller must keep the published stream token alive
/// until this call returns; releasing the token concurrently is supported, but
/// may make this read fail with `-1` if release wins the lookup.
///
/// Returns `-2` when the connection was lost: the caller is to read again,
/// unless libmpv has cancelled the stream. The pause in between is made here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pstr_android_stream_read(
    handle: u64,
    offset: u64,
    buffer: *mut c_void,
    length: usize,
) -> i64 {
    if buffer.is_null() || length == 0 {
        return if length == 0 { 0 } else { -1 };
    }
    let Some(stream) = native_streams().lock().get(&handle).cloned() else {
        return -1;
    };
    let Ok(length) = u64::try_from(length) else {
        return -1;
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stream.read_range_for_native(offset, length)
    }));
    let bytes = match result {
        Ok(NativeRead::Bytes(bytes)) => bytes,
        Ok(NativeRead::Again) => return READ_AGAIN,
        Ok(NativeRead::Failed) => return -1,
        Err(_) => {
            stream.set_failed(true);
            return -1;
        }
    };
    // SAFETY: libmpv supplied `length` writable bytes for the duration of this
    // call, and read_range cannot return more than requested.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.cast(), bytes.len()) };
    i64::try_from(bytes.len()).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_size(handle: u64) -> i64 {
    std::panic::catch_unwind(|| {
        native_streams()
            .lock()
            .get(&handle)
            .and_then(|stream| i64::try_from(stream.stream.size()).ok())
            .unwrap_or(-1)
    })
    .unwrap_or(-1)
}

/// Whether libmpv is waiting for this stream's connection to come back.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_waiting(handle: u64) -> bool {
    std::panic::catch_unwind(|| {
        let stream = native_streams().lock().get(&handle).cloned();
        stream.is_some_and(|stream| stream.outage.lasts())
    })
    .unwrap_or(false)
}

/// Whether this stream's last read failed for good, also once it is released.
/// libmpv reports that as a file that ended, which would mark it as watched and
/// start the next one.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_failed(handle: u64) -> bool {
    std::panic::catch_unwind(|| failed_streams().lock().contains(&handle)).unwrap_or(false)
}

/// Interrupt whatever read is in flight for this stream, from libmpv's
/// `cancel_fn`.
///
/// Only an in-flight read is affected: a cancel that arrives with no reader
/// waiting is dropped, which is what makes this safe to call speculatively. The
/// read it aborts fails, and libmpv reissues it if it still wants those bytes —
/// a seek and a teardown both want the request slot back rather than the data.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_cancel(handle: u64) {
    let _ = std::panic::catch_unwind(|| {
        let stream = native_streams().lock().get(&handle).cloned();
        if let Some(stream) = stream {
            stream.cancel.notify_waiters();
        }
    });
}

/// Read the fonts attached to a published video, handing each to `take`, on the
/// calling thread. Blocks for as long as that takes; ends early once
/// [`pstr_android_stream_fonts_cancel`] is called for the stream or libmpv
/// closes it. libmpv's own reads, and its cancel of them, are not affected.
///
/// Returns `false` when not every font could be read. Those that were have been
/// handed over.
///
/// # Safety
///
/// `take` must be callable with `context` until this returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pstr_android_stream_fonts(
    handle: u64,
    take: TakeFont,
    context: *mut c_void,
) -> bool {
    let Some(stream) = native_streams().lock().get(&handle).cloned() else {
        return false;
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut unwanted = stream.fonts_unwanted.subscribe();
        let video = &stream.stream;
        let reading = pstr_stream::files::read_fonts(
            video.size(),
            |offset, length| video.read_range(offset, length),
            |name, bytes| {
                let name = CString::new(name).unwrap_or_default();
                // SAFETY: the caller vouches for `take` and `context`; the name
                // and the bytes outlive the call.
                unsafe { take(context, name.as_ptr(), bytes.as_ptr(), bytes.len()) };
            },
        );
        stream.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = unwanted.wait_for(|unwanted| *unwanted) => false,
                result = reading => match result {
                    Ok(()) => true,
                    Err(error) => {
                        log::warn!("reading a video's fonts failed: {error}");
                        false
                    }
                },
            }
        })
    }));
    result.unwrap_or(false)
}

/// Stop reading a stream's fonts, now and later.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_fonts_cancel(handle: u64) {
    let _ = std::panic::catch_unwind(|| {
        let stream = native_streams().lock().get(&handle).cloned();
        if let Some(stream) = stream {
            stream.fonts_unwanted.send_replace(true);
        }
    });
}

/// libmpv opened the stream: its size, or `-1` for a handle that is not
/// published. Counted, so that [`pstr_android_stream_release`] from the close
/// of one open does not end another.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_open(handle: u64) -> i64 {
    std::panic::catch_unwind(|| {
        native_streams()
            .lock()
            .get(&handle)
            .and_then(|stream| {
                stream.opens.fetch_add(1, Ordering::AcqRel);
                i64::try_from(stream.stream.size()).ok()
            })
            .unwrap_or(-1)
    })
    .unwrap_or(-1)
}

/// libmpv closed the stream, or the app is handing back one it never gave
/// libmpv. Unpublished once nothing has it open.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_release(handle: u64) {
    let _ = std::panic::catch_unwind(|| {
        // Destructors may transitively release the runtime. Never run them
        // while the global registry mutex is held.
        let stream = {
            let mut streams = native_streams().lock();
            // Under the registry lock, as every change to `opens` is.
            let last = streams.get(&handle).is_some_and(|stream| {
                let before = stream.opens.load(Ordering::Acquire);
                stream
                    .opens
                    .store(before.saturating_sub(1), Ordering::Release);
                before <= 1
            });
            if last { streams.remove(&handle) } else { None }
        };
        if let Some(stream) = &stream {
            stream.fonts_unwanted.send_replace(true);
        }
        drop(stream);
    });
}

/// Hand back a stream libmpv was offered but has not opened — an
/// ordered-chapters part of a file that was replaced before mpv looked for
/// it. One it has open is left to its close.
#[unsafe(no_mangle)]
pub extern "C" fn pstr_android_stream_release_unopened(handle: u64) {
    let _ = std::panic::catch_unwind(|| {
        let stream = {
            let mut streams = native_streams().lock();
            let unopened = streams
                .get(&handle)
                .is_some_and(|stream| stream.opens.load(Ordering::Acquire) == 0);
            if unopened {
                streams.remove(&handle)
            } else {
                None
            }
        };
        drop(stream);
    });
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PartialMarker {
    revision_id: String,
    block_sizes: Vec<u64>,
}

struct Connection {
    generation: u64,
    library: Arc<SharedLibrary>,
    open_failures: Vec<String>,
    source: StreamSource,
}

#[derive(uniffi::Object)]
pub struct AndroidEngine {
    runtime: Arc<tokio::runtime::Runtime>,
    /// Crawls run here, at a lower priority; see [`crawl_runtime`].
    crawl_runtime: Arc<tokio::runtime::Runtime>,
    dirs: AppDirs,
    store: Arc<ShareStore>,
    secrets: Arc<dyn SecretStore>,
    catalog: Arc<Mutex<Catalog>>,
    /// The live connection, if one has been built for the current generation.
    ///
    /// Deliberately a sync mutex rather than the single-flight lock below: the
    /// share mutations that invalidate it are sync `&self` methods called from
    /// the JNI thread, and dropping a stale connection must happen *in* them
    /// rather than being deferred to whoever next asks for a connection.
    connection: Mutex<Option<Connection>>,
    /// Held across the open handshakes so concurrent callers share one build.
    connecting: tokio::sync::Mutex<()>,
    /// Clients carried over from a retired connection, for the next build.
    reusable_clients: Mutex<Option<BTreeMap<String, ShareClient>>>,
    /// The whole library as bridge records, behind the catalog's write counter.
    library_cache: Mutex<Option<Arc<CachedLibrary>>>,
    /// The last revision a rebuilt library was given.
    library_revisions: AtomicU64,
    /// Advanced by [`AndroidEngine::stop_crawl`]; a crawl watching it stops.
    crawl_stop: tokio::sync::watch::Sender<u64>,
    /// Serializes offline publication with share removal cleanup.
    share_publication: Mutex<()>,
    /// Advances after every successful share-store mutation. A connection is
    /// reusable only while it describes this exact generation of the store.
    share_generation: AtomicU64,
    /// Pictures and details out of the videos themselves.
    files: pstr_stream::files::Files,
    /// The streaming cache's budget in bytes, for the next connection and,
    /// through [`AndroidEngine::set_stream_cache_budget`], the open one.
    cache_budget: AtomicU64,
    accounts: AccountStore,
    /// The signed-in Proton account, if any.
    account: Mutex<Option<Account>>,
    /// A sign-in waiting for a code or the mailbox password.
    pending_sign_in: Mutex<Option<PendingSignIn>>,
    /// `None` when this installation's sync identity could not be written.
    watch_sync: Option<Arc<WatchSync>>,
    /// The self-hosted account, kept apart from the Proton one above.
    #[cfg(feature = "axion")]
    axion: axion::Slot,
    /// How many offline downloads may transfer at once.
    ///
    /// WorkManager starts every queued worker whose constraints are met, so
    /// "Download season" on twelve episodes was twelve transfers splitting one
    /// link: each crawled, and none reported progress for long enough to look
    /// stuck. The rest wait here, reported as queued, and start as one ends.
    download_permits: Arc<tokio::sync::Semaphore>,
    /// How far the crawls and the matching run have got, for the banner;
    /// see [`Self::work_progress`].
    progress: Arc<Mutex<WorkProgress>>,
}

/// What the long jobs have done so far.
#[derive(Debug, Default)]
struct WorkProgress {
    /// Files and folders found so far, by share id, for each crawl running.
    crawls: BTreeMap<String, u64>,
    /// Titles looked up, and how many there are, while matching runs.
    matching: Option<(u32, u32)>,
}

/// Takes a share's crawl off [`WorkProgress`] when the crawl ends.
struct ProgressEntry {
    progress: Arc<Mutex<WorkProgress>>,
    share_id: String,
}

impl Drop for ProgressEntry {
    fn drop(&mut self) {
        self.progress.lock().crawls.remove(&self.share_id);
    }
}

/// Takes the matching run off [`WorkProgress`] when it ends.
struct MatchingEntry(Arc<Mutex<WorkProgress>>);

impl Drop for MatchingEntry {
    fn drop(&mut self) {
        self.0.lock().matching = None;
    }
}

/// How far the long jobs have got, as the app's banner shows it, the way the
/// desktop's status line does: "Reading anime… 1,204 found".
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct WorkProgressRecord {
    /// Shares being read now.
    pub crawling: u32,
    /// Files and folders those crawls have found so far.
    pub found: u64,
    /// Titles looked up so far in the matching run, if one runs.
    pub matched: u32,
    /// Titles that run has to look up; 0 when none runs.
    pub to_match: u32,
}

/// A QR code: `width` × `width` modules, row by row, `true` for dark. See
/// `pstr_core::handoff::Qr`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct QrRecord {
    pub width: u32,
    pub dark: Vec<bool>,
}

/// One share a `pstr://` invite adds; see `pstr_core::invite`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InvitedShareRecord {
    /// What the sender calls it; empty takes the shared folder's own name.
    pub name: String,
    /// The full share URL, fragment included. A secret.
    pub url: String,
    pub custom_password: Option<String>,
    /// The library already has this share.
    pub already_added: bool,
}

/// An invite link to hand out, and how many account folders it left out.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InviteRecord {
    /// The `pstr://add?…` link. A secret: it carries every password.
    pub link: String,
    pub left_out: u32,
}

/// The first `pstr://` invite in `text` — a message, the clipboard — if any.
#[uniffi::export]
pub fn find_invite(text: String) -> Option<String> {
    pstr_core::invite::find(&text).map(str::to_owned)
}

/// Whether `text` is a `pstr://` invite rather than a bare share link.
#[uniffi::export]
pub fn is_invite(text: String) -> bool {
    pstr_core::invite::is_invite(&text)
}

/// The QR code for `text`, an invite link.
#[uniffi::export]
pub fn qr_code(text: String) -> Result<QrRecord, BridgeError> {
    let qr = pstr_core::handoff::Qr::encode(&text).map_err(BridgeError::from_display)?;
    Ok(QrRecord {
        width: u32::try_from(qr.width).map_err(BridgeError::from_display)?,
        dark: qr.dark,
    })
}

/// A TV listening for a share link from a phone; see `pstr_core::handoff`.
/// [`Self::stop`] it when the screen showing its code goes away.
#[derive(uniffi::Object)]
pub struct ShareHandoff {
    handoff: Arc<pstr_core::handoff::Handoff>,
    runtime: Arc<tokio::runtime::Runtime>,
}

#[uniffi::export]
impl ShareHandoff {
    /// The address the code carries, for showing as text beside it.
    pub fn url(&self) -> String {
        self.handoff.url().to_owned()
    }

    pub fn qr(&self) -> Result<QrRecord, BridgeError> {
        let qr = self.handoff.qr().map_err(BridgeError::from_display)?;
        Ok(QrRecord {
            width: u32::try_from(qr.width).map_err(BridgeError::from_display)?,
            dark: qr.dark,
        })
    }

    /// The next link a phone sends, or `None` once the code has expired or
    /// been closed. Answer it with [`HandoffOffer::reply`].
    pub async fn next_offer(self: Arc<Self>) -> Option<Arc<HandoffOffer>> {
        let handoff = Arc::clone(&self.handoff);
        let offer = spawned(&self.runtime, async move { handoff.next().await })
            .await
            .ok()
            .flatten()?;
        Some(Arc::new(HandoffOffer {
            name: offer.name.clone(),
            url: offer.url.clone(),
            custom_password: offer.custom_password.clone(),
            offer: Mutex::new(Some(offer)),
        }))
    }

    /// Stop listening. Not `close`: that is `AutoCloseable`'s in Kotlin.
    pub fn stop(&self) {
        self.handoff.close();
    }
}

/// A phone remote listening; see `pstr_core::remote`. [`Self::stop`] it when
/// the remote is turned off or the app leaves the screen.
#[derive(uniffi::Object)]
pub struct PhoneRemote {
    remote: Arc<pstr_core::remote::Remote>,
    runtime: Arc<tokio::runtime::Runtime>,
}

/// A key on the phone remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
}

/// A volume button on the phone remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteVolume {
    Up,
    Down,
    Mute,
}

/// What a phone asked for. See `pstr_core::remote::Command`.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RemoteCommand {
    Key { key: RemoteKey },
    PlayPause,
    SeekBy { seconds: f64 },
    SeekTo { seconds: f64 },
    NextEpisode,
    PreviousEpisode,
    Skip,
    Volume { change: RemoteVolume },
    Audio { id: i64 },
    Subtitle { id: i64 },
    Search { text: String },
    Type { field: String, text: String },
    Play { title: String, episode: String },
    Open { title: String },
}

/// One track as the phone lists it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteTrackRecord {
    pub id: i64,
    pub label: String,
    pub selected: bool,
}

/// A title the phone can start or open. See `pstr_core::remote::Card`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteCardRecord {
    pub title: String,
    pub episode: Option<String>,
    pub name: String,
    pub line: String,
    pub progress: Option<f64>,
}

/// The text field with the focus. See `pstr_core::remote::Field`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteFieldRecord {
    pub label: String,
    pub secret: bool,
}

/// What a search found. See `pstr_core::remote::Found`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteFoundRecord {
    pub query: String,
    pub cards: Vec<RemoteCardRecord>,
}

/// What is playing, for the phone. See `pstr_core::remote::State`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteStateRecord {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub paused: bool,
    pub position: f64,
    pub duration: Option<f64>,
    pub audio: Vec<RemoteTrackRecord>,
    pub subtitles: Vec<RemoteTrackRecord>,
    pub has_next: bool,
    pub has_previous: bool,
    pub skip: Option<String>,
    pub volume: bool,
    pub field: Option<RemoteFieldRecord>,
    pub shelf: Vec<RemoteCardRecord>,
    pub found: Option<RemoteFoundRecord>,
}

#[uniffi::export]
impl PhoneRemote {
    /// The address the code carries, for showing as text beside it.
    pub fn url(&self) -> String {
        self.remote.url().to_owned()
    }

    pub fn qr(&self) -> Result<QrRecord, BridgeError> {
        let qr = self.remote.qr().map_err(BridgeError::from_display)?;
        Ok(QrRecord {
            width: u32::try_from(qr.width).map_err(BridgeError::from_display)?,
            dark: qr.dark,
        })
    }

    /// What is playing now; the phone shows it at its next poll.
    pub fn set_state(&self, state: RemoteStateRecord) {
        let track = |track: RemoteTrackRecord| pstr_core::remote::Track {
            id: track.id,
            label: track.label,
            selected: track.selected,
        };
        let cards = |cards: Vec<RemoteCardRecord>| {
            cards
                .into_iter()
                .map(|card| pstr_core::remote::Card {
                    title: card.title,
                    episode: card.episode,
                    name: card.name,
                    line: card.line,
                    progress: card.progress,
                })
                .collect()
        };
        self.remote.set_state(pstr_core::remote::State {
            title: state.title,
            subtitle: state.subtitle,
            paused: state.paused,
            position: state.position,
            duration: state.duration,
            audio: state.audio.into_iter().map(track).collect(),
            subtitles: state.subtitles.into_iter().map(track).collect(),
            has_next: state.has_next,
            has_previous: state.has_previous,
            skip: state.skip,
            volume: state.volume,
            field: state.field.map(|field| pstr_core::remote::Field {
                label: field.label,
                secret: field.secret,
            }),
            shelf: cards(state.shelf),
            found: state.found.map(|found| pstr_core::remote::Found {
                query: found.query,
                cards: cards(found.cards),
            }),
        });
    }

    /// Whether a phone has the page open now.
    pub fn connected(&self) -> bool {
        self.remote.connected()
    }

    /// The next thing a phone asks for, or `None` once stopped.
    pub async fn next_command(self: Arc<Self>) -> Option<RemoteCommand> {
        use pstr_core::remote::{Command, Key, Volume};
        let remote = Arc::clone(&self.remote);
        let command = spawned(&self.runtime, async move { remote.next().await })
            .await
            .ok()
            .flatten()?;
        Some(match command {
            Command::Key { key } => RemoteCommand::Key {
                key: match key {
                    Key::Up => RemoteKey::Up,
                    Key::Down => RemoteKey::Down,
                    Key::Left => RemoteKey::Left,
                    Key::Right => RemoteKey::Right,
                    Key::Ok => RemoteKey::Ok,
                    Key::Back => RemoteKey::Back,
                    Key::Home => RemoteKey::Home,
                    Key::Menu => RemoteKey::Menu,
                },
            },
            Command::PlayPause => RemoteCommand::PlayPause,
            Command::SeekBy { seconds } => RemoteCommand::SeekBy { seconds },
            Command::SeekTo { seconds } => RemoteCommand::SeekTo { seconds },
            Command::NextEpisode => RemoteCommand::NextEpisode,
            Command::PreviousEpisode => RemoteCommand::PreviousEpisode,
            Command::Skip => RemoteCommand::Skip,
            Command::Volume { change } => RemoteCommand::Volume {
                change: match change {
                    Volume::Up => RemoteVolume::Up,
                    Volume::Down => RemoteVolume::Down,
                    Volume::Mute => RemoteVolume::Mute,
                },
            },
            Command::Audio { id } => RemoteCommand::Audio { id },
            Command::Subtitle { id } => RemoteCommand::Subtitle { id },
            Command::Search { text } => RemoteCommand::Search { text },
            Command::Type { field, text } => RemoteCommand::Type { field, text },
            Command::Play { title, episode } => RemoteCommand::Play { title, episode },
            Command::Open { title } => RemoteCommand::Open { title },
        })
    }

    /// Stop listening; every phone is shut out. Not `close`: that is
    /// `AutoCloseable`'s in Kotlin.
    pub fn stop(&self) {
        self.remote.close();
    }
}

/// A link a phone sent. See `pstr_core::handoff::Offer`.
#[derive(uniffi::Object)]
pub struct HandoffOffer {
    name: String,
    url: String,
    custom_password: Option<String>,
    offer: Mutex<Option<pstr_core::handoff::Offer>>,
}

#[uniffi::export]
impl HandoffOffer {
    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn url(&self) -> String {
        self.url.clone()
    }

    pub fn custom_password(&self) -> Option<String> {
        self.custom_password.clone()
    }

    /// Tell the phone: `None` once the share is added, otherwise why not,
    /// which its page shows over the form. Only the first reply counts.
    pub fn reply(&self, refusal: Option<String>) {
        if let Some(offer) = self.offer.lock().take() {
            offer.reply(refusal);
        }
    }
}

/// How many offline downloads transfer at once. See
/// [`AndroidEngine::download_permits`]; the desktop runs three, a phone link
/// is better served by two.
const OFFLINE_DOWNLOAD_CONCURRENCY: usize = 2;
/// Shares crawled at once by one `crawl`; see `AndroidEngine::crawl_inner`.
const CRAWL_CONCURRENCY: usize = 3;

/// The nice value of the threads that fetch and decrypt. Filling the buffer
/// takes every core of a weak TV for the first seconds of an episode, and the
/// picture and the sound that are already playing come before it.
#[cfg(target_os = "android")]
const STREAM_NICE: libc::c_int = 4;

/// The nice value of the crawl runtime's threads; see [`crawl_runtime`].
#[cfg(target_os = "android")]
const CRAWL_NICE: libc::c_int = 10;

/// The runtime crawls run on, apart from the one that streams.
///
/// A crawl is mostly key unlocks, pure CPU that spreads over every core. On
/// a weak TV box that starved the player: audio underran while a crawl ran
/// beside a video. Its threads, and the blocking threads its unlocks run on,
/// run at a lower priority, so the decoder and the stream come first and the
/// crawl gets the cores only while they are idle. The streaming runtime is in
/// between; see [`STREAM_NICE`].
fn crawl_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("pstr-crawl")
        .on_thread_start(|| {
            // SAFETY: plain libc call. On Linux, `PRIO_PROCESS` with `who`
            // 0 sets the nice value of the calling thread only.
            #[cfg(target_os = "android")]
            unsafe {
                libc::setpriority(libc::PRIO_PROCESS, 0, CRAWL_NICE);
            }
        })
        .enable_all()
        .build()
}

/// How often a download waiting for a slot asks whether it was cancelled.
const DOWNLOAD_WAIT_POLL: std::time::Duration = std::time::Duration::from_millis(500);

#[uniffi::export]
impl AndroidEngine {
    #[uniffi::constructor]
    pub fn new(
        paths: AndroidPaths,
        secrets: Box<dyn AndroidSecretStore>,
    ) -> Result<Arc<Self>, BridgeError> {
        let dirs = AppDirs::from_paths(paths.config, paths.data, paths.cache)
            .map_err(BridgeError::from_display)?;
        let secret_store: Arc<dyn SecretStore> = Arc::new(SecretAdapter(secrets));
        let store = Arc::new(ShareStore::with_secret_store(
            dirs.clone(),
            Arc::clone(&secret_store),
        ));
        let catalog = Catalog::open(&dirs.catalog_db()).map_err(BridgeError::from_display)?;
        let accounts = AccountStore::new(Arc::clone(&secret_store));
        // An unreadable session is a signed-out app, not one that will not
        // start: the library is the point, and the account is an extra.
        let account = accounts.resume().unwrap_or_else(|error| {
            log::warn!("resume the Proton session: {error}");
            None
        });
        let watch_sync = WatchSync::open(&dirs)
            .inspect_err(|error| log::warn!("watch-history sync unavailable: {error}"))
            .ok()
            .map(Arc::new);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .on_thread_start(|| {
                // SAFETY: as in `crawl_runtime`.
                #[cfg(target_os = "android")]
                unsafe {
                    libc::setpriority(libc::PRIO_PROCESS, 0, STREAM_NICE);
                }
            })
            .enable_all()
            .build()
            .map(Arc::new)
            .map_err(BridgeError::from_display)?;
        let crawl_runtime = crawl_runtime()
            .map(Arc::new)
            .map_err(BridgeError::from_display)?;
        let catalog = Arc::new(Mutex::new(catalog));
        let files = pstr_stream::files::Files::new(
            Arc::clone(&catalog),
            Arc::new(dirs.thumbnail_store()),
            THUMBNAIL_CONCURRENCY,
        );
        // Until the app has said which connection this is.
        files.set_reading(pstr_stream::files::Reading::Paused);
        #[cfg(feature = "axion")]
        let axion = axion::Slot::open(&dirs, Arc::clone(&secret_store));

        Ok(Arc::new(Self {
            runtime,
            crawl_runtime,
            dirs,
            store,
            secrets: secret_store,
            catalog,
            connection: Mutex::new(None),
            connecting: tokio::sync::Mutex::new(()),
            reusable_clients: Mutex::new(None),
            library_cache: Mutex::new(None),
            library_revisions: AtomicU64::new(0),
            crawl_stop: tokio::sync::watch::channel(0).0,
            share_publication: Mutex::new(()),
            share_generation: AtomicU64::new(0),
            files,
            cache_budget: AtomicU64::new(DiskCacheConfig::DEFAULT_BUDGET_BYTES),
            download_permits: Arc::new(tokio::sync::Semaphore::new(OFFLINE_DOWNLOAD_CONCURRENCY)),
            progress: Arc::default(),
            accounts,
            account: Mutex::new(account),
            pending_sign_in: Mutex::new(None),
            watch_sync,
            #[cfg(feature = "axion")]
            axion,
        }))
    }

    pub fn account_state(&self) -> AccountState {
        if let Some(account) = self.account.lock().as_ref() {
            return AccountState::SignedIn {
                username: account.username().to_owned(),
            };
        }
        // A pending sign-in is only ever reached through `sign_in`, whose
        // outcome already said which of the two it is waiting for; the
        // distinction is not kept, and a screen rebuilt mid-sign-in starts it
        // over.
        AccountState::SignedOut
    }

    /// Whether any account is signed in, so watch history has somewhere to
    /// sync: the Proton one, or another a build adds.
    pub fn any_signed_in(&self) -> bool {
        #[cfg(feature = "axion")]
        if self.axion.account().is_some() {
            return true;
        }
        self.account.lock().is_some()
    }

    /// Start signing in. `verification_token` is the answer from
    /// [`verification_token`], after a first attempt came back
    /// [`SignInOutcome::HumanVerification`].
    pub async fn sign_in(
        self: Arc<Self>,
        username: String,
        password: String,
        verification_token: Option<String>,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let verification = verification_token.map(verification_credential);
            match self
                .accounts
                .sign_in(&username, &password, verification)
                .await
            {
                Ok(step) => Ok(self.sign_in_step(step)),
                Err(pstr_core::Error::HumanVerification(challenge)) => {
                    Ok(SignInOutcome::HumanVerification {
                        url: challenge.verification_url(),
                    })
                }
                Err(error) => Err(BridgeError::from_display(error)),
            }
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// A wrong code ends the attempt: the half-made session is spent, and the
    /// viewer signs in again from the start.
    pub async fn submit_second_factor(
        self: Arc<Self>,
        code: String,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let pending =
                self.pending_sign_in
                    .lock()
                    .take()
                    .ok_or_else(|| BridgeError::Failure {
                        reason: "that sign-in expired; start again".to_owned(),
                    })?;
            let step = pending
                .second_factor(&code)
                .await
                .map_err(BridgeError::from_display)?;
            Ok(self.sign_in_step(step))
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// A wrong mailbox password keeps the sign-in, so it can be typed again.
    pub async fn submit_mailbox_password(
        self: Arc<Self>,
        password: String,
    ) -> Result<SignInOutcome, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let pending =
                self.pending_sign_in
                    .lock()
                    .take()
                    .ok_or_else(|| BridgeError::Failure {
                        reason: "that sign-in expired; start again".to_owned(),
                    })?;
            match pending.mailbox_password(&password).await {
                Ok(account) => Ok(self.sign_in_step(SignIn::Done(account))),
                Err(error) => {
                    *self.pending_sign_in.lock() = Some(pending);
                    Err(BridgeError::from_display(error))
                }
            }
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub fn cancel_sign_in(&self) {
        self.pending_sign_in.lock().take();
    }

    /// Sign out and forget the stored session. The library keeps everything;
    /// the account's folders stop opening until the next sign-in.
    pub async fn sign_out(self: Arc<Self>) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.account.lock().take();
            let result = self.accounts.sign_out(account.as_ref()).await;
            self.signed_out();
            result.map_err(BridgeError::from_display)
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Sync watch history with the account's Drive. `None` when nobody is
    /// signed in.
    ///
    /// A session that has ended — revoked elsewhere, or idle too long — signs
    /// the app out and fails with why, rather than failing the same way on
    /// every later call.
    pub async fn sync_watch_history(self: Arc<Self>) -> Result<Option<SyncRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let proton = self.sync_proton_history().await;
            #[cfg(feature = "axion")]
            let proton = self.sync_axion_history(proton).await;
            proton
        })
        .await
        .map_err(BridgeError::from_display)?
    }
}

impl AndroidEngine {
    /// Act on what a sync brought, and say so in the bridge's terms.
    fn took_sync(&self, report: pstr_core::sync::SyncReport) -> SyncRecord {
        let profile = report.profile;
        for id in profile.shares_added.iter().chain(&profile.shares_changed) {
            self.invalidate_connection(id);
        }
        for id in &profile.shares_removed {
            if let Err(error) = self.forget_synced_share(id) {
                log::warn!("files of {id}, a share removed elsewhere: {error}");
            }
        }
        SyncRecord {
            applied: u32::try_from(report.applied).unwrap_or(u32::MAX),
            uploaded: report.uploaded,
            devices: u32::try_from(report.devices).unwrap_or(u32::MAX),
            shares_added: profile
                .shares_added
                .into_iter()
                .chain(profile.shares_changed)
                .collect(),
            shares_removed: profile.shares_removed,
            settings_changed: profile.settings,
            titles: u32::try_from(profile.titles).unwrap_or(u32::MAX),
            list_changed: profile.list,
        }
    }

    /// The Proton account's half of [`Self::sync_watch_history`].
    async fn sync_proton_history(&self) -> Result<Option<SyncRecord>, BridgeError> {
        {
            let (Some(account), Some(sync)) =
                (self.account.lock().clone(), self.watch_sync.clone())
            else {
                return Ok(None);
            };
            match sync.sync(&account, &self.catalog, &self.store).await {
                Ok(report) => Ok(Some(self.took_sync(report))),
                Err(error) if error.is_signed_out() => {
                    let _ = self.accounts.sign_out(None).await;
                    self.signed_out();
                    Err(BridgeError::Failure {
                        reason: "Your Proton session ended. Sign in again to keep syncing."
                            .to_owned(),
                    })
                }
                Err(error) => Err(BridgeError::from_display(error)),
            }
        }
    }
}

#[uniffi::export]
impl AndroidEngine {
    /// The account's top-level places: My Files, devices, shared with me.
    pub async fn drive_places(self: Arc<Self>) -> Result<Vec<DrivePlaceRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.signed_in_account()?;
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

    /// One folder of the account: folders first, then files.
    pub async fn drive_folder(
        self: Arc<Self>,
        volume_id: String,
        link_id: String,
    ) -> Result<Vec<DriveEntryRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let account = self.signed_in_account()?;
            let entries = account
                .folder_children(&node_uid(&volume_id, &link_id))
                .await
                .map_err(BridgeError::from_display)?;
            Ok(entries.into_iter().map(drive_entry_record).collect())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Add a folder of the account as a share. Crawl it next, as after
    /// [`Self::add_share`].
    pub fn add_account_folder(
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
                    account: pstr_core::AccountKind::Proton,
                },
            )
            .map_err(BridgeError::from_display)?;
        self.invalidate_connection(&share.id);
        Ok(share_record(share))
    }

    /// Configured shares due a crawl: never crawled here — brought in by sync,
    /// possibly while the app was in the background, or added and never
    /// crawled to the end — or not looked at for
    /// [`pstr_core::catalog::CRAWL_STALE_AFTER_SECS`], so a share grows
    /// without anyone pressing Refresh. Crawl each.
    pub fn uncrawled_shares(&self) -> Result<Vec<String>, BridgeError> {
        let shares = self.store.list().map_err(BridgeError::from_display)?;
        let crawls = self
            .catalog
            .lock()
            .crawls()
            .map_err(BridgeError::from_display)?;
        let now = now();
        Ok(shares
            .into_iter()
            .filter(|share| {
                crawls.get(&share.id).is_none_or(|record| {
                    record.is_stale(now, pstr_core::catalog::CRAWL_STALE_AFTER_SECS)
                })
            })
            .map(|share| share.id)
            .collect())
    }

    /// Crawl the shares due a look and say which titles gained episodes, for
    /// a notification from a background job.
    ///
    /// Only shares crawled here before: the first crawl of one finds every
    /// file new, and "312 new episodes" is not news. A share that fails is
    /// skipped, so one revoked link does not hide another's episodes.
    pub async fn crawl_for_news(self: Arc<Self>) -> Result<Vec<NewEpisodesRecord>, BridgeError> {
        let runtime = Arc::clone(&self.crawl_runtime);
        spawned(&runtime, async move {
            let crawls = self
                .catalog
                .lock()
                .crawls()
                .map_err(BridgeError::from_display)?;
            let due: Vec<String> = self
                .uncrawled_shares()?
                .into_iter()
                .filter(|id| crawls.get(id).is_some_and(|record| record.crawled_at > 0))
                .collect();
            if due.is_empty() {
                return Ok(Vec::new());
            }
            let since = now();
            for id in due {
                if let Err(error) = self.crawl_inner(Some(id)).await {
                    log::debug!("background crawl failed: {error}");
                }
            }
            self.with_library(|cached| {
                let mut news = news_since(&cached.library, &cached.first_seen, since);
                // By the name the library shows, which may be the provider's.
                for item in &mut news {
                    if let Some(record) = cached.titles.iter().find(|t| t.key == item.title_key) {
                        item.title.clone_from(&record.display_name);
                    }
                }
                news
            })
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Shares from the account's own Drive that changed since their last crawl
    /// here, by Drive's change feed. Crawl each.
    ///
    /// Only the open connection knows where its crawls left the feed, so with
    /// none this is empty: a fresh start crawls what is due through
    /// [`AndroidEngine::uncrawled_shares`] anyway, and that crawl starts the
    /// watch. Public links have no feed and are never listed here.
    pub async fn changed_shares(self: Arc<Self>) -> Vec<String> {
        let Some(opened) = self.cached_connection() else {
            return Vec::new();
        };
        let runtime = Arc::clone(&self.runtime);
        spawned(
            &runtime,
            async move { opened.library.changed_shares().await },
        )
        .await
        .unwrap_or_default()
    }

    /// Every configured share, with what its last crawl here came to.
    pub fn shares(&self) -> Result<Vec<ShareRecord>, BridgeError> {
        let shares = self.store.list().map_err(BridgeError::from_display)?;
        let crawls = self
            .catalog
            .lock()
            .crawls()
            .map_err(BridgeError::from_display)?;
        Ok(shares
            .into_iter()
            .map(|share| {
                let crawl = crawls.get(&share.id).cloned();
                let mut record = share_record(share);
                if let Some(crawl) = crawl {
                    record.crawled_at = (crawl.crawled_at > 0).then_some(crawl.crawled_at);
                    record.crawl_files = (crawl.crawled_at > 0).then_some(crawl.files);
                    record.crawl_added = (crawl.crawled_at > 0).then_some(crawl.added);
                    record.crawl_error = crawl.error;
                }
                record
            })
            .collect())
    }

    /// Add a public link, once it has opened with the password given. A link
    /// that will not open is refused and leaves nothing behind. Crawl the
    /// returned share next.
    pub async fn add_share(
        self: Arc<Self>,
        name: String,
        url: String,
        custom_password: Option<String>,
    ) -> Result<ShareRecord, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let (share, client) = self
                .store
                .add_verified(&name, &url, custom_password.as_deref())
                .await
                .map_err(|error| BridgeError::Failure {
                    reason: add_share_failure(&error),
                })?;
            self.invalidate_connection(&share.id);
            // The handshake that proved the link is the one the crawl uses.
            self.reusable_clients
                .lock()
                .get_or_insert_with(Default::default)
                .insert(share.id.clone(), client);
            Ok(share_record(share))
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// The shares a `pstr://` invite, or a bare share link, adds, each marked
    /// when the library already has it. See `pstr_core::invite`.
    pub fn decode_invite(&self, text: String) -> Result<Vec<InvitedShareRecord>, BridgeError> {
        let invited = pstr_core::invite::decode(&text).map_err(BridgeError::from_display)?;
        Ok(invited
            .into_iter()
            .map(|share| InvitedShareRecord {
                already_added: self.store.contains_link(&share.url).unwrap_or(false),
                name: share.name,
                url: share.url,
                custom_password: share.password,
            })
            .collect())
    }

    /// The invite for `share_ids`, or for every share when empty. Folders of
    /// the account have no link and are left out.
    pub fn invite_link(&self, share_ids: Vec<String>) -> Result<InviteRecord, BridgeError> {
        let ids: Vec<&str> = share_ids.iter().map(String::as_str).collect();
        let (link, left_out) = self.store.invite(&ids).map_err(BridgeError::from_display)?;
        Ok(InviteRecord {
            link,
            left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
        })
    }

    /// Listen on `host`, this device's address on its home network, for a
    /// share link from a phone. See `pstr_core::handoff`.
    pub fn start_share_handoff(&self, host: String) -> Result<Arc<ShareHandoff>, BridgeError> {
        let host: std::net::IpAddr = host.parse().map_err(BridgeError::from_display)?;
        let _runtime = self.runtime.enter();
        let handoff =
            pstr_core::handoff::Handoff::start(host).map_err(BridgeError::from_display)?;
        Ok(Arc::new(ShareHandoff {
            handoff: Arc::new(handoff),
            runtime: Arc::clone(&self.runtime),
        }))
    }

    /// Turn the phone remote on: listen on `host`, this device's address on
    /// its home network. See `pstr_core::remote`.
    pub fn start_phone_remote(&self, host: String) -> Result<Arc<PhoneRemote>, BridgeError> {
        let host: std::net::IpAddr = host.parse().map_err(BridgeError::from_display)?;
        let _runtime = self.runtime.enter();
        let remote = pstr_core::remote::Remote::start(host).map_err(BridgeError::from_display)?;
        Ok(Arc::new(PhoneRemote {
            remote: Arc::new(remote),
            runtime: Arc::clone(&self.runtime),
        }))
    }

    /// Re-supply the link behind a share whose stored secret is unreadable.
    ///
    /// The way back from an invalidated Keystore key, which otherwise makes
    /// every share permanently unopenable and takes the catalog and the offline
    /// files with it if the answer is Remove-and-re-add.
    pub fn repair_share(
        &self,
        share_id: String,
        url: String,
        custom_password: Option<String>,
    ) -> Result<ShareRecord, BridgeError> {
        let share = self
            .store
            .replace_secrets(&share_id, &url, custom_password.as_deref())
            .map_err(BridgeError::from_display)?;
        self.invalidate_connection(&share.id);
        Ok(share_record(share))
    }

    /// Call a share something else; see `ShareStore::rename`.
    pub fn rename_share(&self, share_id: String, name: String) -> Result<ShareRecord, BridgeError> {
        self.store
            .rename(&share_id, &name)
            .map(share_record)
            .map_err(BridgeError::from_display)
    }

    pub fn remove_share(&self, share_id: String) -> Result<(), BridgeError> {
        let _publication = self.share_publication.lock();
        let catalog = self.catalog.lock();
        let offline = catalog
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let links: Vec<String> = catalog
            .files(&share_id)
            .map_err(BridgeError::from_display)?
            .into_iter()
            .map(|node| node.link_id)
            .collect();
        drop(catalog);

        let store_result = self.store.remove(&share_id);
        let share_still_present = self
            .store
            .list()
            .map_err(BridgeError::from_display)?
            .iter()
            .any(|share| share.id == share_id);
        if share_still_present {
            return store_result.map_err(BridgeError::from_display);
        }
        // ShareStore removes the config row before deleting its secret. Even
        // when secret cleanup fails, old authenticated clients and catalog
        // rows must not remain usable.
        self.invalidate_connection(&share_id);
        self.forget_share_files(&share_id, offline, links)?;
        store_result.map_err(BridgeError::from_display)
    }

    /// Drop catalog rows for offline files whose bytes are gone or truncated.
    ///
    /// Its own entry point rather than a side effect of reading the library:
    /// four table scans and a `stat` per offline file is not what a keystroke
    /// in the search box should cost, and a query that writes cannot be cached.
    pub fn prune_offline_files(&self) -> Result<u32, BridgeError> {
        let catalog = self.catalog.lock();
        let offline = catalog
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let mut pruned = 0;
        for ((share_id, link_id), file) in offline {
            let path = self
                .dirs
                .offline_file(&share_id, &link_id, &file.revision_id);
            let valid = std::fs::metadata(path)
                .is_ok_and(|metadata| metadata.len() == file.block_sizes.iter().sum::<u64>());
            if !valid {
                catalog
                    .remove_offline_file(&share_id, &link_id)
                    .map_err(BridgeError::from_display)?;
                pruned += 1;
            }
        }
        Ok(pruned)
    }

    /// The library, filtered by `search`.
    ///
    /// The whole conversion is cached behind the catalog's write counter, so a
    /// search is a filter over records that already exist rather than four
    /// table scans, a `Library::build` and a full record conversion per
    /// keystroke.
    pub fn library(&self, search: Option<String>) -> Result<Vec<TitleRecord>, BridgeError> {
        let query = search.unwrap_or_default();
        self.with_library(|cached| {
            if query.trim().is_empty() {
                return cached.titles.clone();
            }
            let found: std::collections::HashSet<&str> =
                pstr_core::browse::search(&cached.library, &cached.metadata, &query)
                    .into_iter()
                    .map(|title| title.key.as_str())
                    .collect();
            cached
                .titles
                .iter()
                .filter(|title| found.contains(title.key.as_str()))
                .cloned()
                .collect()
        })
    }

    /// Which build of the library [`AndroidEngine::library`] would return now:
    /// it moves whenever anything a title record shows has changed, and only
    /// then, so a client holding the titles of this revision need not fetch
    /// them again.
    pub fn library_revision(&self) -> Result<u64, BridgeError> {
        self.with_library(|cached| cached.revision)
    }

    /// The library grid for `search`, narrowed by `filter`, in `sort` order,
    /// each franchise folded into one tile when `grouped` — and the shelves
    /// above it. Keys into [`AndroidEngine::library`]'s titles, so the records
    /// cross the bridge once.
    pub fn arrangement(
        &self,
        search: Option<String>,
        filter: LibraryFilter,
        sort: LibrarySort,
        grouped: bool,
    ) -> Result<ArrangementRecord, BridgeError> {
        let query = search.unwrap_or_default();
        let filter = filter_choice(filter);
        self.with_library(|cached| {
            let titles: Vec<&Title> =
                pstr_core::browse::search(&cached.library, &cached.metadata, &query)
                    .into_iter()
                    .filter(|title| {
                        filter.admits(
                            title,
                            |node| {
                                cached
                                    .offline
                                    .contains(&(node.share_id.clone(), node.link_id.clone()))
                            },
                            &cached.listed,
                        )
                    })
                    .collect();
            let tiles = pstr_core::browse::arrange(
                &titles,
                pstr_core::browse::Order {
                    sort: sort_choice(sort),
                    grouped,
                    names: cached.names,
                    metadata: &cached.metadata,
                    added: &cached.added,
                },
            );
            // Shelves are the whole library's, and only when it is shown
            // whole.
            let shelves = if query.trim().is_empty() && filter == Filter::All {
                pstr_core::shelves::home(
                    &cached.library.titles,
                    &cached.metadata,
                    cached.names,
                    &cached.listed,
                    &cached.first_seen,
                    now(),
                    SHELVES,
                )
                .into_iter()
                .map(|shelf| ShelfRecord {
                    label: shelf.label,
                    keys: shelf.keys,
                })
                .collect()
            } else {
                Vec::new()
            };
            ArrangementRecord {
                tiles: tiles
                    .iter()
                    .map(|tile| TileRecord {
                        key: titles[tile.lead].key.clone(),
                        folded: (tile.members.len() - 1) as u32,
                    })
                    .collect(),
                shelves,
                revision: cached.revision,
                query: query.clone(),
            }
        })
    }

    /// The keys of the titles most like `key`, best first: a title page's
    /// "More like this" row. Worked out on asking rather than for every
    /// record, since it compares the title with the whole library.
    pub fn more_like(&self, key: String) -> Result<Vec<String>, BridgeError> {
        self.with_library(|cached| {
            pstr_core::discover::more_like(&key, &cached.library.titles, &cached.metadata, SIMILAR)
        })
    }

    /// What `search` finds besides titles: episodes by name, and the people,
    /// studios and genres it names.
    pub fn search_extras(&self, search: String) -> Result<SearchExtrasRecord, BridgeError> {
        self.with_library(|cached| {
            let found = pstr_core::discover::find(
                &cached.library,
                &cached.metadata,
                &cached.guides,
                &search,
            );
            let facets = |facets: Vec<(pstr_core::discover::Facet, usize)>| {
                facets
                    .into_iter()
                    .map(|(facet, count)| FacetCountRecord {
                        facet: BrowseFacet::from(facet),
                        count: count as u32,
                    })
                    .collect()
            };
            SearchExtrasRecord {
                episodes: found
                    .episodes
                    .into_iter()
                    .map(|hit| EpisodeMatchRecord {
                        title_key: hit.title_key,
                        link_id: hit.link_id,
                        label: hit.label,
                        name: hit.name,
                    })
                    .collect(),
                people: facets(found.people),
                genres: facets(found.genres),
                revision: cached.revision,
            }
        })
    }

    /// The last few searches on this device, newest first.
    pub fn recent_searches(&self) -> Result<Vec<String>, BridgeError> {
        pstr_core::recent::load(&self.dirs)
            .map(|recent| recent.queries)
            .map_err(BridgeError::from_display)
    }

    /// Put `query` at the front of the recent searches. Refused when the
    /// file would not parse, rather than writing a new list over it.
    pub fn remember_search(&self, query: String) -> Result<(), BridgeError> {
        let mut recent = pstr_core::recent::load(&self.dirs).map_err(BridgeError::from_display)?;
        if recent.remember(&query) {
            pstr_core::recent::save(&self.dirs, &recent).map_err(BridgeError::from_display)?;
        }
        Ok(())
    }

    /// Forget every recent search.
    pub fn forget_searches(&self) -> Result<(), BridgeError> {
        pstr_core::recent::load(&self.dirs).map_err(BridgeError::from_display)?;
        pstr_core::recent::save(&self.dirs, &Default::default()).map_err(BridgeError::from_display)
    }

    /// The keys of every title `facet` stands for, in library order.
    pub fn browse(&self, facet: BrowseFacet) -> Result<Vec<String>, BridgeError> {
        let facet = facet.core();
        self.with_library(|cached| facet.titles(&cached.library.titles, &cached.metadata))
    }

    /// Put a title on My List or take it off. Refused when the list on disk
    /// would not parse, rather than writing an empty one over it.
    ///
    /// A joined title is on the list when any of its folders is, so taking it
    /// off takes them all.
    pub fn set_on_list(&self, key: String, on: bool) -> Result<(), BridgeError> {
        let keys: Vec<String> = self.with_library(|cached| match cached.library.get(&key) {
            Some(title) => title.keys().map(str::to_owned).collect(),
            None => vec![key.clone()],
        })?;
        let mut list = pstr_core::mylist::load(&self.dirs).map_err(BridgeError::from_display)?;
        if on {
            list.add(&key, now());
        } else {
            keys.iter().for_each(|key| list.remove(key));
        }
        pstr_core::mylist::save(&self.dirs, &list).map_err(BridgeError::from_display)
    }

    pub fn metadata_settings(&self) -> Result<MetadataSettingsRecord, BridgeError> {
        let config = pstr_meta::settings::load(&self.dirs).map_err(BridgeError::from_display)?;
        let ready = !config.provider.needs_api_key()
            || pstr_meta::settings::api_key_in(self.secrets.as_ref(), config.provider).is_some();
        Ok(MetadataSettingsRecord {
            enabled: config.enabled,
            provider: metadata_provider(config.provider).unwrap_or(MetadataProvider::AniList),
            language: config.language,
            ready,
        })
    }

    /// Persist the privacy opt-in and provider choice. Disabling enrichment or
    /// changing provider also removes the stored third-party answers, matching
    /// the desktop client's semantics.
    pub fn set_metadata_settings(
        &self,
        settings: MetadataSettingsRecord,
    ) -> Result<(), BridgeError> {
        let previous = pstr_meta::settings::load(&self.dirs).map_err(BridgeError::from_display)?;
        let config = MetadataConfig {
            enabled: settings.enabled,
            provider: provider_id(settings.provider),
            language: settings.language.trim().to_owned(),
        };
        pstr_meta::settings::save(&self.dirs, &config).map_err(BridgeError::from_display)?;
        if !config.enabled || config.provider != previous.provider {
            self.catalog
                .lock()
                .clear_metadata()
                .map_err(BridgeError::from_display)?;
        }
        Ok(())
    }

    /// Store a provider credential through Android Keystore, never config or
    /// SharedPreferences. An empty key forgets it.
    pub fn set_metadata_api_key(
        &self,
        provider: MetadataProvider,
        key: String,
    ) -> Result<(), BridgeError> {
        pstr_meta::settings::set_api_key_in(self.secrets.as_ref(), provider_id(provider), &key)
            .map_err(BridgeError::from_display)
    }

    /// How far the crawls and the matching run have got. Cheap: the app
    /// polls it while its banner is up.
    pub fn work_progress(&self) -> WorkProgressRecord {
        let progress = self.progress.lock();
        let (matched, to_match) = progress.matching.unwrap_or((0, 0));
        WorkProgressRecord {
            crawling: u32::try_from(progress.crawls.len()).unwrap_or(u32::MAX),
            found: progress.crawls.values().sum(),
            matched,
            to_match,
        }
    }

    pub async fn match_titles(self: Arc<Self>, force: bool) -> Result<MatchSummary, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(
            &runtime,
            async move { self.match_titles_inner(force).await },
        )
        .await
        .map_err(BridgeError::from_display)?
    }

    pub async fn search_matches(
        self: Arc<Self>,
        title_key: String,
        term: String,
    ) -> Result<Vec<MatchRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let service = self.metadata_service()?;
            let title = self.title(&title_key)?;
            service
                .search(&term, title.kind)
                .await
                .map_err(BridgeError::from_display)
                .map(|matches| matches.into_iter().map(match_record).collect())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Where AniSkip says the opening and ending of one episode are, in a
    /// file `duration` seconds long. Empty when the episode's provider entry
    /// has no MyAnimeList id or nobody has marked it; an error with enrichment
    /// off, like every other metadata call.
    pub async fn skip_times(
        self: Arc<Self>,
        title_key: String,
        share_id: String,
        link_id: String,
        duration: f64,
    ) -> Result<Vec<SkipRangeRecord>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let service = self.metadata_service()?;
            let found = self.with_library(|cached| {
                let title = cached
                    .library
                    .titles
                    .iter()
                    .find(|title| title.key == title_key)?;
                let episode = title.episodes().find(|episode| {
                    episode.node.share_id == share_id && episode.node.link_id == link_id
                })?;
                let number = episode.node.parsed.episode?;
                let found = cached
                    .guides
                    .get(&title.key)?
                    .get(episode.node.parsed.season, number)?;
                Some((found.mal_id?, found.entry_number?))
            })?;
            let Some((mal_id, number)) = found else {
                return Ok(Vec::new());
            };
            let ranges = service
                .skip_times(mal_id, number, duration)
                .await
                .map_err(BridgeError::from_display)?;
            Ok(ranges
                .into_iter()
                .map(|range| SkipRangeRecord {
                    kind: chapter_kind(range.role),
                    start: range.start,
                    end: range.end,
                })
                .collect())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Pin a title to the entry the viewer picked, then fetch that entry's
    /// episodes, backdrop and franchise chain — the same enrichment a match run
    /// does, so the title page shows the new match's episodes as soon as this
    /// returns rather than after the next run.
    pub async fn choose_match(
        self: Arc<Self>,
        title_key: String,
        found: MatchRecord,
    ) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let service = self.metadata_service()?;
            let metadata = title_metadata(found);
            if !service.chain().contains(&metadata.provider) {
                return Err(BridgeError::Failure {
                    reason: "match came from a different metadata provider".to_owned(),
                });
            }
            let title = self.title(&title_key)?;
            let outcome = service.choose(&title, metadata).await;
            if let Some(record) = &outcome.record {
                self.catalog
                    .lock()
                    .set_metadata(record)
                    .map_err(BridgeError::from_display)?;
            }
            if let Some(enrichment) = &outcome.enrichment {
                let stored = self.catalog.lock().set_enrichment(
                    &title_key,
                    outcome.provider,
                    now(),
                    enrichment,
                );
                if let Err(error) = stored {
                    log::warn!("store enrichment for {title_key}: {error}");
                }
            }
            Ok(())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub fn forget_match(&self, title_key: String) -> Result<(), BridgeError> {
        self.catalog
            .lock()
            .forget_metadata(&title_key)
            .map_err(BridgeError::from_display)
    }

    pub fn watch_state(
        &self,
        share_id: String,
        link_id: String,
    ) -> Result<Option<WatchStateRecord>, BridgeError> {
        self.catalog
            .lock()
            .watch_state(&share_id, &link_id)
            .map_err(BridgeError::from_display)
            .map(|state| state.map(watch_state_record))
    }

    /// Put one file's watch state back exactly as [`Self::watch_state`] read
    /// it — what Undo does. Unlike [`Self::save_watch_state`] it keeps the
    /// original time, so an undone change sorts where it did before. `None`,
    /// a file that had never been played, becomes a reset older than anything,
    /// which every later state outranks.
    pub fn restore_watch_state(
        &self,
        share_id: String,
        link_id: String,
        state: Option<WatchStateRecord>,
    ) -> Result<(), BridgeError> {
        let state = state.map_or(
            WatchState {
                position_secs: 0.0,
                duration_secs: None,
                watched: false,
                updated_at: 0,
            },
            |state| WatchState {
                position_secs: state.position_secs,
                duration_secs: state.duration_secs,
                watched: state.watched,
                updated_at: state.updated_at,
            },
        );
        self.catalog
            .lock()
            .set_watch_state(&share_id, &link_id, &state)
            .map_err(BridgeError::from_display)
    }

    pub fn save_watch_state(
        &self,
        share_id: String,
        link_id: String,
        position_secs: f64,
        duration_secs: Option<f64>,
        watched: bool,
    ) -> Result<(), BridgeError> {
        if !position_secs.is_finite()
            || position_secs < 0.0
            || duration_secs.is_some_and(|duration| !duration.is_finite() || duration < 0.0)
            || duration_secs.is_some_and(|duration| position_secs > duration)
        {
            return Err(BridgeError::Failure {
                reason: "watch times must be finite, non-negative, and position must not exceed duration"
                    .to_owned(),
            });
        }
        self.catalog
            .lock()
            .set_watch_state(
                &share_id,
                &link_id,
                &WatchState {
                    position_secs,
                    duration_secs,
                    watched,
                    updated_at: now(),
                },
            )
            .map_err(BridgeError::from_display)
    }

    /// What this title was last watched as, if anything was ever chosen for it.
    ///
    /// `None` is not the same as the defaults: a title with no choice of its own
    /// falls back to [`Self::playback_prefs`], which is how a language picked on
    /// one show carries to the next.
    pub fn title_track_preferences(
        &self,
        title_key: String,
    ) -> Result<Option<TrackPreferencesRecord>, BridgeError> {
        self.catalog
            .lock()
            .title_track_prefs(&title_key)
            .map_err(BridgeError::from_display)
            .map(|prefs| prefs.map(track_preferences_record))
    }

    pub fn set_title_track_preferences(
        &self,
        title_key: String,
        preferences: TrackPreferencesRecord,
    ) -> Result<(), BridgeError> {
        let catalog = self.catalog.lock();
        let existing = catalog
            .title_track_prefs(&title_key)
            .map_err(BridgeError::from_display)?
            .unwrap_or_default();
        let audio_language = normalized_language(preferences.audio_language);
        let subtitle_language = normalized_language(preferences.subtitle_language);
        // This bridge carries languages only. A track title stored beside one
        // stays for as long as the language it was picked under does.
        let preferences = TitleTrackPrefs {
            audio_title: existing
                .audio_title
                .filter(|_| existing.audio_language == audio_language),
            subtitle_title: existing
                .subtitle_title
                .filter(|_| existing.subtitle_language == subtitle_language),
            audio_language,
            subtitle_language,
            subtitles: preferences.subtitles,
        };
        catalog
            .set_title_track_prefs(&title_key, &preferences)
            .map_err(BridgeError::from_display)
    }

    /// The preferences that hold across titles and launches.
    ///
    /// A per-title choice (`title_track_preferences`) overrides these for the
    /// title it was made on; these are what a title with no choice of its own
    /// starts from, and what the desktop client reads from the same file.
    pub fn playback_prefs(&self) -> Result<PlaybackPrefsRecord, BridgeError> {
        pstr_core::prefs::load(&self.dirs)
            .map_err(BridgeError::from_display)
            .map(playback_prefs_record)
    }

    pub fn set_playback_prefs(&self, prefs: PlaybackPrefsRecord) -> Result<(), BridgeError> {
        // Sanitized rather than trusted: the volume arrives from a slider, and
        // a language from a text field that can hold spaces and nothing else.
        // Onto what is stored, not the defaults: the record has no subtitle
        // style yet, and saving one without it would reset the desktop's and,
        // through sync, every other installation's.
        let stored = pstr_core::prefs::load(&self.dirs).unwrap_or_default();
        let prefs = playback_prefs(prefs, stored).sanitized();
        pstr_core::prefs::save(&self.dirs, &prefs).map_err(BridgeError::from_display)
    }

    /// How subtitles look, from the store the desktop client shares.
    pub fn subtitle_style(&self) -> Result<SubtitleStyleRecord, BridgeError> {
        pstr_core::prefs::load(&self.dirs)
            .map_err(BridgeError::from_display)
            .map(|prefs| subtitle_style_record(&prefs.subtitle_style))
    }

    pub fn set_subtitle_style(&self, style: SubtitleStyleRecord) -> Result<(), BridgeError> {
        let mut prefs = pstr_core::prefs::load(&self.dirs).unwrap_or_default();
        prefs.subtitle_style = subtitle_style(style, prefs.subtitle_style);
        let prefs = prefs.sanitized();
        pstr_core::prefs::save(&self.dirs, &prefs).map_err(BridgeError::from_display)
    }

    /// The mpv options that draw the stored style, in the order to set them:
    /// the same list the desktop's player sets. If `sub-border-style` is
    /// refused, what follows it is to be skipped.
    pub fn subtitle_options(&self) -> Result<Vec<MpvOptionRecord>, BridgeError> {
        let prefs = pstr_core::prefs::load(&self.dirs).map_err(BridgeError::from_display)?;
        Ok(pstr_core::prefs::subtitle_options(&prefs.subtitle_style)
            .into_iter()
            .map(|(name, value)| MpvOptionRecord {
                name: name.to_owned(),
                value,
            })
            .collect())
    }

    pub fn appearance(&self) -> Result<AppearanceRecord, BridgeError> {
        pstr_core::appearance::load(&self.dirs)
            .map_err(BridgeError::from_display)
            .map(appearance_record)
    }

    pub fn set_appearance(&self, appearance: AppearanceRecord) -> Result<(), BridgeError> {
        // The record has no grid shape — Android's is always covers — so the
        // desktop's is kept as it was stored.
        let stored = pstr_core::appearance::load(&self.dirs).unwrap_or_default();
        let appearance = Appearance {
            tiles: stored.tiles,
            ..appearance_choice(appearance)
        };
        pstr_core::appearance::save(&self.dirs, &appearance).map_err(BridgeError::from_display)
    }

    /// The colours the stored choice resolves to.
    pub fn palette(&self) -> Result<PaletteRecord, BridgeError> {
        self.appearance().map(|record| palette_record(&record))
    }

    /// The colours a choice *would* resolve to, without storing it — what a
    /// picker previews as the viewer moves through the flavours.
    pub fn preview_palette(&self, appearance: AppearanceRecord) -> PaletteRecord {
        palette_record(&appearance)
    }

    pub fn offline_files(&self) -> Result<Vec<OfflineRecord>, BridgeError> {
        let catalog = self.catalog.lock();
        let files = catalog
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let joined = pstr_core::seasons::read(&catalog).map_err(BridgeError::from_display)?;
        let mut episodes = std::collections::HashMap::new();
        for title in &joined.library.titles {
            for episode in title.episodes() {
                episodes.insert(
                    (episode.node.share_id.clone(), episode.node.link_id.clone()),
                    episode_record(episode, &files, None, &joined.known),
                );
            }
        }
        let mut records: Vec<_> = files
            .into_iter()
            .map(|((share_id, link_id), file)| OfflineRecord {
                episode: episodes.remove(&(share_id.clone(), link_id.clone())),
                share_id,
                link_id,
                revision_id: file.revision_id,
                size: file.block_sizes.iter().sum(),
            })
            .collect();
        records.sort_by(|left, right| {
            (&left.share_id, &left.link_id).cmp(&(&right.share_id, &right.link_id))
        });
        Ok(records)
    }

    /// What the app is holding on disk, counted from the files themselves
    /// rather than from the catalog: a `.part` left by a paused download has no
    /// catalog row, and it is exactly the space a viewer cannot account for.
    pub fn storage_usage(&self) -> Result<StorageUsageRecord, BridgeError> {
        let offline = self
            .catalog
            .lock()
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let mut offline_bytes = 0;
        let mut offline_count = 0;
        for ((share_id, link_id), file) in &offline {
            let path = self.dirs.offline_file(share_id, link_id, &file.revision_id);
            if let Ok(metadata) = std::fs::metadata(path) {
                offline_bytes += metadata.len();
                offline_count += 1;
            }
        }
        Ok(StorageUsageRecord {
            offline_bytes,
            offline_count,
            partial_bytes: directory_bytes(&self.dirs.offline_content(), Some("part")),
            cache_bytes: directory_bytes(&self.dirs.block_cache(), None),
        })
    }

    /// Forget every offline episode. The block cache is untouched — it is a
    /// cache — and so is anything a running download owns, which the caller
    /// cancels first.
    pub async fn remove_all_offline(self: Arc<Self>) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let offline = self
                .catalog
                .lock()
                .all_offline_files()
                .map_err(BridgeError::from_display)?;
            for (share_id, link_id) in offline.keys() {
                self.remove_offline_episode_inner(share_id, link_id).await?;
            }
            // Then sweep the directory, because the catalog is not a complete
            // account of what is on disk: a `.part` from an interrupted download
            // has no catalog row at all, and it is exactly the file this button
            // exists to reclaim. Callers cancel outstanding work first, so
            // nothing here is being written to.
            sweep_directory(&self.dirs.offline_content());
            Ok(())
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Set how much the streaming cache may hold. An open connection's cache
    /// evicts down to it at once; a lower budget is a request for the space
    /// back, not only a limit on what comes next.
    pub fn set_stream_cache_budget(&self, bytes: u64) {
        self.cache_budget.store(bytes, Ordering::Release);
        let source = self
            .connection
            .lock()
            .as_ref()
            .map(|open| open.source.clone());
        if let Some(source) = source {
            self.runtime
                .spawn(async move { source.set_disk_budget(bytes).await });
        }
    }

    /// Drop the cached blocks. Rebuildable by definition: this is the one thing
    /// here that can be reclaimed without losing something the viewer chose.
    pub fn clear_block_cache(&self) -> Result<u64, BridgeError> {
        let cache = self.dirs.block_cache();
        let reclaimed = directory_bytes(&cache, None);
        match std::fs::remove_dir_all(&cache) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(BridgeError::from_display(error)),
        }
        std::fs::create_dir_all(&cache).map_err(BridgeError::from_display)?;
        Ok(reclaimed)
    }

    pub async fn open_stream(
        self: Arc<Self>,
        share_id: String,
        volume_id: String,
        link_id: String,
    ) -> Result<Arc<AndroidStream>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let stream = self
                .open_stream_inner(&share_id, &volume_id, &link_id)
                .await?;
            Ok(Arc::new(AndroidStream::new(
                Arc::clone(&self.runtime),
                stream,
            )))
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Open the subtitle files paired with an episode, for the native player
    /// to add once it has the episode loaded. `language` is the subtitle
    /// language in effect for it, which picks [`SubtitleFilesRecord::preferred`].
    ///
    /// Through the session already open: a downloaded episode played without
    /// one goes without its subtitles rather than waiting on a handshake. One
    /// that fails to open is left out; the episode plays either way.
    pub async fn open_subtitles(
        self: Arc<Self>,
        share_id: String,
        link_id: String,
        language: Option<String>,
    ) -> SubtitleFilesRecord {
        let runtime = Arc::clone(&self.runtime);
        let opened = spawned(&runtime, async move {
            let sidecars = self
                .catalog
                .lock()
                .sidecars(&share_id, &link_id)
                .unwrap_or_default();
            if sidecars.is_empty() {
                return SubtitleFilesRecord::default();
            }
            let Some(connection) = self.cached_connection() else {
                return SubtitleFilesRecord::default();
            };
            let (engine, connection) = (&self, &connection);
            let opening = sidecars.into_iter().map(|sidecar| async move {
                let uid = node_uid(&sidecar.volume_id, &sidecar.link_id);
                match engine
                    .open_from_source(connection, &sidecar.share_id, &uid)
                    .await
                {
                    Ok(stream) => {
                        stream.warm_edges();
                        Some((sidecar, stream))
                    }
                    Err(error) => {
                        log::debug!("opening subtitle {} failed: {error}", sidecar.name);
                        None
                    }
                }
            });
            let opened: Vec<_> = futures::future::join_all(opening)
                .await
                .into_iter()
                .flatten()
                .collect();
            let sidecars: Vec<_> = opened.iter().map(|(sidecar, _)| sidecar.clone()).collect();
            let preferred = pstr_core::catalog::preferred_sidecar(&sidecars, language.as_deref())
                .and_then(|index| u32::try_from(index).ok());
            let files = opened
                .into_iter()
                .map(|(sidecar, stream)| {
                    let handle = Arc::new(AndroidStream::new(Arc::clone(&self.runtime), stream))
                        .native_handle();
                    SubtitleFileRecord {
                        handle,
                        title: sidecar.title.unwrap_or_else(|| "External".to_owned()),
                        language: sidecar.language,
                    }
                })
                .collect();
            SubtitleFilesRecord { files, preferred }
        })
        .await;
        opened.unwrap_or_else(|error| {
            log::debug!("opening subtitles stopped: {error}");
            SubtitleFilesRecord::default()
        })
    }

    /// The files an ordered-chapters episode takes its opening and ending
    /// from, opened and published for the native player, which hands them to
    /// mpv as `ordered-chapters-files` before it loads `episode`. Empty for the
    /// usual file. See `pstr_stream::ordered`.
    ///
    /// The player releases a handle when mpv closes it; one mpv never opened
    /// goes back through `pstr_android_stream_release_unopened`.
    pub async fn open_ordered_parts(
        self: Arc<Self>,
        share_id: String,
        link_id: String,
        episode: Arc<AndroidStream>,
    ) -> Vec<u64> {
        let runtime = Arc::clone(&self.runtime);
        let opened = spawned(&runtime, async move {
            let candidates = self
                .catalog
                .lock()
                .ordered_part_candidates(&share_id, &link_id)
                .unwrap_or_default();
            if candidates.is_empty() {
                return Vec::new();
            }
            let Some(connection) = self.cached_connection() else {
                return Vec::new();
            };
            let (engine, connection) = (&self, &connection);
            let parts = pstr_stream::ordered::find_parts(
                &episode.stream,
                candidates,
                |node| node.active_revision_id.clone(),
                |node| async move {
                    let uid = node_uid(&node.volume_id, &node.link_id);
                    engine
                        .open_from_source(connection, &node.share_id, &uid)
                        .await
                },
            )
            .await;
            parts
                .into_iter()
                .map(|stream| {
                    Arc::new(AndroidStream::new(Arc::clone(&self.runtime), stream)).native_handle()
                })
                .collect()
        })
        .await;
        opened.unwrap_or_else(|error| {
            log::debug!("opening ordered-chapters parts stopped: {error}");
            Vec::new()
        })
    }

    /// Fetch the blocks an episode opens with into the cache, without playing
    /// it: the next episode, near the end of this one, so that autoplay or
    /// "Play now" starts from the cache rather than from two round trips.
    ///
    /// Quietly nothing for a downloaded episode, and on any failure: all a
    /// failure costs is the head start.
    pub async fn warm_episode(
        self: Arc<Self>,
        share_id: String,
        volume_id: String,
        link_id: String,
    ) {
        let runtime = Arc::clone(&self.runtime);
        let warmed = spawned(&runtime, async move {
            let offline = self
                .catalog
                .lock()
                .offline_file(&share_id, &link_id)
                .ok()
                .flatten()
                .is_some();
            if offline {
                return;
            }
            let Ok(connection) = self.connection().await else {
                return;
            };
            match self
                .open_from_source(&connection, &share_id, &node_uid(&volume_id, &link_id))
                .await
            {
                Ok(stream) => stream.warm_edges(),
                Err(error) => log::debug!("warming the next episode failed: {error}"),
            }
        })
        .await;
        if let Err(error) = warmed {
            log::debug!("warming the next episode stopped: {error}");
        }
    }

    pub async fn download_episode(
        self: Arc<Self>,
        share_id: String,
        volume_id: String,
        link_id: String,
        observer: Box<dyn DownloadObserver>,
    ) -> Result<OfflineRecord, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            self.download_episode_inner(&share_id, &volume_id, &link_id, observer)
                .await
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub async fn remove_offline_episode(
        self: Arc<Self>,
        share_id: String,
        link_id: String,
    ) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            self.remove_offline_episode_inner(&share_id, &link_id).await
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    pub async fn release_stream(
        self: Arc<Self>,
        share_id: String,
        volume_id: String,
        link_id: String,
    ) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            // Unconditional: a share mutated while the player was open does not
            // make this stream any less open, and skipping the close leaks the
            // reader and its read-ahead for the life of the source.
            let source = self
                .connection
                .lock()
                .as_ref()
                .map(|connection| connection.source.clone());
            if let Some(source) = source {
                source.close(&share_id, &node_uid(&volume_id, &link_id));
            }
        })
        .await
        .map_err(BridgeError::from_display)
    }

    pub async fn crawl(self: Arc<Self>, share_id: Option<String>) -> Result<(), BridgeError> {
        let runtime = Arc::clone(&self.crawl_runtime);
        spawned(&runtime, async move { self.crawl_inner(share_id).await })
            .await
            .map_err(BridgeError::from_display)?
    }

    /// Stop every crawl running now. Shares already listed stay stored; the
    /// one being listed keeps what it had. The stopped `crawl` returns
    /// without an error, since whoever stopped it knows why.
    pub fn stop_crawl(&self) {
        self.crawl_stop.send_modify(|generation| *generation += 1);
    }
}

impl AndroidEngine {
    /// Delete a removed share's offline and partial files, then its catalog
    /// rows. Watch state stays; see `Catalog::remove_share`.
    fn forget_share_files(
        &self,
        share_id: &str,
        offline: HashMap<(String, String), OfflineFile>,
        links: Vec<String>,
    ) -> Result<(), BridgeError> {
        for ((stored_share_id, link_id), file) in offline {
            if stored_share_id == share_id {
                let path = self
                    .dirs
                    .offline_file(share_id, &link_id, &file.revision_id);
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(BridgeError::from_display(error)),
                }
            }
        }
        for link_id in links {
            let (partial, marker) = self.partial_paths(share_id, &link_id);
            let _ = std::fs::remove_file(partial);
            let _ = std::fs::remove_file(marker);
        }
        self.catalog
            .lock()
            .remove_share(share_id)
            .map_err(BridgeError::from_display)
    }

    /// [`Self::forget_share_files`] for a share another device removed, which
    /// sync has already taken out of the configuration.
    fn forget_synced_share(&self, share_id: &str) -> Result<(), BridgeError> {
        let _publication = self.share_publication.lock();
        let catalog = self.catalog.lock();
        let offline = catalog
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let links: Vec<String> = catalog
            .files(share_id)
            .map_err(BridgeError::from_display)?
            .into_iter()
            .map(|node| node.link_id)
            .collect();
        drop(catalog);
        self.invalidate_connection(share_id);
        self.forget_share_files(share_id, offline, links)
    }

    /// One enrichment pass over the whole library.
    ///
    /// What to do per title is decided by `pstr_meta::service::plan`, the same
    /// as on the desktop. The work runs fanned out under a semaphore, and a
    /// provider error counts against the run rather than ending it — one
    /// rate-limited title must not leave the other thirty unenriched. This
    /// mirrors the desktop engine's `run_match`, which is the reference for the
    /// behaviour.
    async fn match_titles_inner(&self, force: bool) -> Result<MatchSummary, BridgeError> {
        let service = Arc::new(self.metadata_service()?);
        let (titles, stored) = self.titles_and_metadata()?;
        let enriched = self
            .catalog
            .lock()
            .enrichment_ages()
            .map_err(BridgeError::from_display)?;
        let pending = pstr_meta::service::plan(titles, &stored, &enriched, &service.chain(), force);

        // Every match first, every episode guide after, as on the desktop: a
        // poster waits for one search, not for the guides queued before it.
        let permits = Arc::new(tokio::sync::Semaphore::new(LOOKUP_CONCURRENCY));
        let total = u32::try_from(pending.len()).unwrap_or(u32::MAX);
        self.progress.lock().matching = Some((0, total));
        let _counted = MatchingEntry(Arc::clone(&self.progress));
        let mut summary = MatchSummary::default();
        let mut phase = pending;
        let mut first = true;
        while !phase.is_empty() {
            let mut lookups = tokio::task::JoinSet::new();
            for work in phase {
                let service = Arc::clone(&service);
                let permits = Arc::clone(&permits);
                lookups.spawn(async move {
                    let _permit = permits.acquire().await.ok()?;
                    let done = if first {
                        service.work_match_first(&work).await
                    } else {
                        service.work(&work).await.map(|outcome| (outcome, None))
                    };
                    Some(done.map_err(|error| error.to_string()))
                });
            }
            let mut later = Vec::new();
            while let Some(joined) = lookups.join_next().await {
                let joined = joined.map_err(BridgeError::from_display)?;
                // A title counts once, when nothing is left to do for it.
                if !matches!(joined, Some(Ok((_, Some(_)))))
                    && let Some((done, _)) = &mut self.progress.lock().matching
                {
                    *done += 1;
                }
                match joined {
                    Some(Ok((outcome, follow_up))) => {
                        later.extend(follow_up);
                        if let Some(record) = &outcome.record {
                            if record.metadata.is_some() {
                                summary.matched += 1;
                            } else {
                                summary.unmatched += 1;
                            }
                            // Misses are stored on purpose; failures are not.
                            if let Err(error) = self.catalog.lock().set_metadata(record) {
                                log::warn!("store metadata for {}: {error}", record.title_key);
                            }
                        }
                        if let Some(enrichment) = &outcome.enrichment {
                            summary.episodes += enrichment.episodes.len() as u32;
                            let stored = self.catalog.lock().set_enrichment(
                                &outcome.title_key,
                                outcome.provider,
                                now(),
                                enrichment,
                            );
                            if let Err(error) = stored {
                                log::warn!("store enrichment for {}: {error}", outcome.title_key);
                            }
                        }
                    }
                    Some(Err(error)) => {
                        // A guide that failed after its match keeps the match.
                        if first {
                            summary.failed += 1;
                        }
                        log::warn!("metadata lookup: {error}");
                    }
                    // The semaphore is never closed; this is unreachable in
                    // practice and is not a failure of the title if it happens.
                    None => {}
                }
            }
            phase = later;
            first = false;
        }
        Ok(summary)
    }

    fn metadata_service(&self) -> Result<pstr_meta::MetadataService, BridgeError> {
        let config = pstr_meta::settings::load(&self.dirs).map_err(BridgeError::from_display)?;
        if !config.enabled {
            return Err(BridgeError::Failure {
                reason: "turn on metadata enrichment first".to_owned(),
            });
        }
        let key = pstr_meta::settings::api_key_in(self.secrets.as_ref(), ProviderId::Tmdb);
        pstr_meta::MetadataService::new(&config, key).map_err(BridgeError::from_display)
    }

    /// Every title as a bridge record, rebuilt only when the catalog moved.
    /// Run `read` over the library, its metadata and its records, rebuilt
    /// only when the catalog or the name setting has changed since.
    fn with_library<T>(&self, read: impl FnOnce(&CachedLibrary) -> T) -> Result<T, BridgeError> {
        let names = pstr_core::appearance::load(&self.dirs)
            .unwrap_or_default()
            .names;
        // Read each time like the appearance: it is one small file, and the
        // phone's list changes without the catalog being written.
        let list = pstr_core::mylist::load(&self.dirs).unwrap_or_default();
        let catalog = self.catalog.lock();
        let writes = catalog.writes();
        let hit = self
            .library_cache
            .lock()
            .as_ref()
            .filter(|cached| {
                cached.writes == writes && cached.names == names && cached.list == list
            })
            .cloned();
        if let Some(cached) = hit {
            // The snapshot is immutable: a search over it need not keep a
            // write, or another reader, waiting on the catalog.
            drop(catalog);
            return Ok(read(&cached));
        }

        let files = catalog.all_files().map_err(BridgeError::from_display)?;
        let watch = catalog
            .all_watch_states()
            .map_err(BridgeError::from_display)?;
        let metadata = catalog.all_metadata().map_err(BridgeError::from_display)?;
        let guides = catalog
            .all_episode_metadata()
            .map_err(BridgeError::from_display)?;
        let offline = catalog
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        let first_seen = catalog.first_seen().map_err(BridgeError::from_display)?;
        let known = catalog.known_details().map_err(BridgeError::from_display)?;
        drop(catalog);

        let pstr_core::seasons::Joined {
            library,
            metadata,
            guides,
            known,
        } = pstr_core::seasons::join(Library::build(files, &watch), metadata, guides)
            .described_by(known);
        let listed = list.over(&library);
        let all: Vec<&Title> = library.titles.iter().collect();
        let mut franchises: HashMap<String, Vec<FranchisePartRecord>> =
            pstr_core::franchise::all_parts(&all, &metadata, &guides, names)
                .into_iter()
                .map(|(key, parts)| {
                    let parts = parts
                        .into_iter()
                        .map(|part| franchise_part_record(part, &library))
                        .collect();
                    (key, parts)
                })
                .collect();
        let now = now();
        let badges = pstr_core::news::badges(&library.titles, &first_seen, now);
        let titles: Vec<TitleRecord> = library
            .titles
            .iter()
            .map(|title| {
                let mut record = title_record(
                    title,
                    &offline,
                    metadata.get(&title.key),
                    guides.get(&title.key),
                    &known,
                );
                record.display_name =
                    pstr_core::browse::display_name(title, &metadata, names).to_owned();
                record.franchise = franchises.remove(&title.key).unwrap_or_default();
                record.on_list = listed.contains(&title.key);
                record.badge = badges.get(&title.key).map(|badge| badge.label());
                if let Some(details) = metadata
                    .get(&title.key)
                    .and_then(|record| record.metadata.as_ref())
                    .and_then(|found| found.details.as_ref())
                    && let Some((episode, at)) = details.next_airing(now)
                {
                    record.next_episode = Some(episode);
                    record.next_airing_at = Some(at);
                }
                record
            })
            .collect();
        let added = library.added_at(&first_seen);
        let cached = Arc::new(CachedLibrary {
            revision: self.library_revisions.fetch_add(1, Ordering::Relaxed) + 1,
            writes,
            names,
            list,
            listed,
            library,
            metadata,
            added,
            titles,
            offline: offline.into_keys().collect(),
            first_seen,
            guides,
        });
        let answer = read(&cached);
        *self.library_cache.lock() = Some(cached);
        Ok(answer)
    }

    fn titles_and_metadata(
        &self,
    ) -> Result<(Vec<Title>, HashMap<String, MetadataRecord>), BridgeError> {
        let catalog = self.catalog.lock();
        let files = catalog.all_files().map_err(BridgeError::from_display)?;
        let watch = catalog
            .all_watch_states()
            .map_err(BridgeError::from_display)?;
        let metadata = catalog.all_metadata().map_err(BridgeError::from_display)?;
        Ok((Library::build(files, &watch).titles, metadata))
    }

    fn title(&self, key: &str) -> Result<Title, BridgeError> {
        self.titles_and_metadata()?
            .0
            .into_iter()
            .find(|title| title.key == key)
            .ok_or_else(|| BridgeError::Failure {
                reason: format!("title {key:?} is no longer in the library"),
            })
    }

    /// The cached connection, if it still describes the current store.
    fn cached_connection(&self) -> Option<Connection> {
        let generation = self.share_generation.load(Ordering::Acquire);
        self.connection
            .lock()
            .as_ref()
            .filter(|opened| opened.generation == generation)
            .map(|opened| Connection {
                generation,
                library: Arc::clone(&opened.library),
                open_failures: opened.open_failures.clone(),
                source: opened.source.clone(),
            })
    }

    fn sign_in_step(&self, step: SignIn) -> SignInOutcome {
        match step {
            SignIn::Done(account) => {
                let username = account.username().to_owned();
                *self.account.lock() = Some(account);
                if let Some(sync) = &self.watch_sync {
                    sync.reset();
                }
                // Folders of the account that failed to open are openable now.
                self.invalidate_connection("");
                SignInOutcome::Done { username }
            }
            SignIn::SecondFactor(pending) => {
                *self.pending_sign_in.lock() = Some(pending);
                SignInOutcome::SecondFactor
            }
            SignIn::MailboxPassword(pending) => {
                *self.pending_sign_in.lock() = Some(pending);
                SignInOutcome::MailboxPassword
            }
        }
    }

    fn signed_out(&self) {
        self.account.lock().take();
        if let Some(sync) = &self.watch_sync {
            sync.reset();
        }
        self.invalidate_connection("");
    }

    fn signed_in_account(&self) -> Result<Account, BridgeError> {
        self.account
            .lock()
            .clone()
            .ok_or_else(|| BridgeError::Failure {
                reason: "not signed in to Proton".to_owned(),
            })
    }

    /// Retire the cached connection after a mutation of `share_id`.
    ///
    /// The cached `Connection` is dropped here rather than left to be noticed
    /// later, so a removed share's authenticated client stops being reachable
    /// at the moment the share stops existing. Every *other* share's client is
    /// kept for the next build: adding one link is not a reason to re-handshake
    /// the links that did not change.
    fn invalidate_connection(&self, share_id: &str) {
        let retired = self.connection.lock().take();
        let mut reusable = self.reusable_clients.lock();
        match retired {
            Some(retired) => *reusable = Some(retired.library.reusable_clients(share_id)),
            // Two mutations in a row: the first parked the set, and this one
            // still has to evict its own share from it.
            None => {
                if let Some(parked) = reusable.as_mut() {
                    parked.remove(share_id);
                }
            }
        }
        drop(reusable);
        self.share_generation.fetch_add(1, Ordering::AcqRel);
    }

    fn partial_paths(
        &self,
        share_id: &str,
        link_id: &str,
    ) -> (std::path::PathBuf, std::path::PathBuf) {
        let partial = self
            .dirs
            .offline_file(share_id, link_id, "partial")
            .with_extension("part");
        let marker = partial.with_extension("revision");
        (partial, marker)
    }

    async fn connection(&self) -> Result<Connection, BridgeError> {
        if let Some(opened) = self.cached_connection() {
            return Ok(opened);
        }
        let _building = self.connecting.lock().await;
        loop {
            // A concurrent builder may have finished while this one waited.
            if let Some(opened) = self.cached_connection() {
                return Ok(opened);
            }
            let generation = self.share_generation.load(Ordering::Acquire);
            let reusable = self.reusable_clients.lock().take().unwrap_or_default();

            #[allow(unused_mut)]
            let mut accounts = pstr_core::Accounts::proton(self.account.lock().clone());
            #[cfg(feature = "axion")]
            accounts.set(pstr_core::AccountKind::Axion, self.axion.account());
            let (library, failures) =
                SharedLibrary::open_all_reusing(&self.store, reusable, &accounts)
                    .await
                    .map_err(BridgeError::from_display)?;
            let open_failures: Vec<String> = failures
                .into_iter()
                .map(|(share, error)| format!("{}: {error}", share.name))
                .collect();
            let library = Arc::new(library);
            let opener = Arc::new(LibraryOpener::new(Arc::clone(&library)));
            let source = StreamSource::new(
                opener,
                // mpv reads ahead itself; a block read-ahead under it only
                // slows the first frame and seeks (docs/BUGS.md B8).
                StreamConfig::default()
                    .with_readahead(pstr_stream::MPV_READAHEAD_BLOCKS)
                    .with_disk_cache(
                        DiskCacheConfig::new(self.dirs.block_cache())
                            .with_budget(self.cache_budget.load(Ordering::Acquire)),
                    ),
            )
            .await
            .map_err(BridgeError::from_display)?;

            // A concurrent add/remove while public links were opening makes
            // this result stale before it is even cached. Reopen from the new
            // store generation while retaining the single-flight lock.
            if self.share_generation.load(Ordering::Acquire) != generation {
                continue;
            }
            *self.connection.lock() = Some(Connection {
                generation,
                library: Arc::clone(&library),
                open_failures: open_failures.clone(),
                source: source.clone(),
            });
            return Ok(Connection {
                generation,
                library,
                open_failures,
                source,
            });
        }
    }

    /// Open a revision from the network, reauthenticating around it.
    ///
    /// Two guards, because there are two ways to lose a visitor session. Age is
    /// the common one — the app sits in the background for hours and the next
    /// episode opens against a session Proton has already retired — and a
    /// timestamp catches it before the request. Everything else (a session
    /// dropped early, a device that slept through a clock change) only shows up
    /// as a failure, so one retry behind a refresh covers it. Before this,
    /// either meant an authentication error the viewer could clear only by
    /// pulling to refresh the library.
    async fn open_from_source(
        &self,
        connection: &Connection,
        share_id: &str,
        uid: &NodeUid,
    ) -> Result<VideoStream, BridgeError> {
        self.open_reauthenticating(connection, share_id, uid, false)
            .await
    }

    /// [`Self::open_from_source`], or with `copy` the stream an offline
    /// download reads: no read-ahead, nothing added to the memory ring or the
    /// disk cache. See [`StreamSource::open_for_copy`].
    async fn open_reauthenticating(
        &self,
        connection: &Connection,
        share_id: &str,
        uid: &NodeUid,
        copy: bool,
    ) -> Result<VideoStream, BridgeError> {
        connection
            .library
            .reauthenticating(share_id, || async {
                if copy {
                    connection.source.open_for_copy(share_id, uid).await
                } else {
                    connection.source.open(share_id, uid).await
                }
            })
            .await
            .map_err(BridgeError::from_display)
    }

    async fn crawl_inner(&self, share_id: Option<String>) -> Result<(), BridgeError> {
        let mut stop = self.crawl_stop.subscribe();
        stop.borrow_and_update();
        let connection = self.connection().await?;
        let targets: Vec<String> = match share_id {
            Some(id) => vec![id],
            None => connection.library.share_ids().map(str::to_owned).collect(),
        };
        // Read once for the whole crawl: each share only looks at its own
        // entries, and a share's crawl never touches another's.
        let before = self
            .catalog
            .lock()
            .all_offline_files()
            .map_err(BridgeError::from_display)?;
        // A few shares at a time, as the desktop crawls them all at once: each
        // is its own session against its own tree, and one large share no
        // longer holds the rest back behind it. Three, not all, because a
        // phone's radio and CPU are the bottleneck well before Proton is.
        use futures::StreamExt as _;
        let failures: Vec<BridgeError> = futures::stream::iter(targets)
            .map(|id| self.crawl_one(&connection, id, &before, stop.clone()))
            .buffer_unordered(CRAWL_CONCURRENCY)
            .filter_map(|result| async move { result.err() })
            .collect()
            .await;
        if stop.has_changed().unwrap_or(false) {
            return Ok(());
        }
        if let Some(first) = failures.into_iter().next() {
            return Err(first);
        }
        if !connection.open_failures.is_empty() {
            return Err(BridgeError::Failure {
                reason: format!(
                    "could not open configured share(s): {}",
                    connection.open_failures.join("; ")
                ),
            });
        }
        Ok(())
    }

    /// Crawl one share and store what it holds. `Ok` when stopped.
    async fn crawl_one(
        &self,
        connection: &Connection,
        id: String,
        before: &HashMap<(String, String), pstr_core::catalog::OfflineFile>,
        mut stop: tokio::sync::watch::Receiver<u64>,
    ) -> Result<(), BridgeError> {
        if stop.has_changed().unwrap_or(false) {
            return Ok(());
        }
        // Refreshed only when old, and once more if the listing is refused —
        // not a handshake per share per crawl.
        let library = &connection.library;
        // Only new and changed files are opened in full; see
        // `SharedLibrary::crawl_known`.
        let known = self.catalog.lock().known_files(&id).unwrap_or_default();
        // Counted for the banner while it runs, and gone when it ends however
        // it ends.
        self.progress.lock().crawls.insert(id.clone(), 0);
        let _counted = ProgressEntry {
            progress: Arc::clone(&self.progress),
            share_id: id.clone(),
        };
        let progress = Arc::clone(&self.progress);
        let report = |found: usize| {
            if let Some(count) = progress.lock().crawls.get_mut(&id) {
                *count = found as u64;
            }
        };
        let crawled = tokio::select! {
            crawled = library.reauthenticating(&id, || library.crawl_known(&id, &known, &report)) => crawled,
            _ = stop.changed() => return Ok(()),
        };
        let nodes = match crawled {
            Ok(nodes) => nodes,
            Err(error) => {
                // On the share's row until a crawl succeeds: a link revoked
                // upstream otherwise just stops growing.
                if let Err(error) = self
                    .catalog
                    .lock()
                    .record_crawl_failure(&id, &error.describe())
                {
                    log::warn!("record a failed crawl: {error}");
                }
                return Err(BridgeError::from_display(error.describe()));
            }
        };
        // Parsing and SQLite off the async workers, where the other shares'
        // listings run.
        // `block_in_place`, not `spawn_blocking`: the catalog is borrowed
        // from the engine, and the runtime is multi-threaded.
        let after = tokio::task::block_in_place(|| {
            let rows = build_rows(&id, &nodes);
            let sidecars = build_sidecars(&id, &nodes);
            let companions = pstr_core::details::beside::build(&id, &nodes);
            let mut catalog = self.catalog.lock();
            catalog
                .replace_share(&id, &rows)
                .and_then(|()| catalog.replace_sidecars(&id, &sidecars))
                .and_then(|()| catalog.replace_companions(&id, &companions))?;
            catalog.offline_files_for_share(&id)
        })
        .map_err(BridgeError::from_display)?;
        for ((stored_share_id, link_id), file) in before {
            if *stored_share_id != id || after.get(link_id) == Some(file) {
                continue;
            }
            remove_file_if_present(self.dirs.offline_file(
                stored_share_id,
                link_id,
                &file.revision_id,
            ))
            .await?;
            let (partial, marker) = self.partial_paths(stored_share_id, link_id);
            remove_file_if_present(partial).await?;
            remove_file_if_present(marker).await?;
        }
        Ok(())
    }

    async fn open_stream_inner(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> Result<VideoStream, BridgeError> {
        let offline = self
            .catalog
            .lock()
            .offline_file(share_id, link_id)
            .map_err(BridgeError::from_display)?;
        if let Some(file) = offline {
            let path = self.dirs.offline_file(share_id, link_id, &file.revision_id);
            let expected: u64 = file.block_sizes.iter().sum();
            if tokio::fs::metadata(&path)
                .await
                .is_ok_and(|metadata| metadata.len() == expected)
            {
                let blocks: Arc<dyn BlockSource> =
                    Arc::new(FileBlocks::new(file.revision_id, path, file.block_sizes));
                return Ok(VideoStream::offline(
                    node_uid(volume_id, link_id),
                    blocks,
                    pstr_stream::DEFAULT_RING_BYTES,
                ));
            }
        }

        let connection = self.connection().await?;
        let stream = self
            .open_from_source(&connection, share_id, &node_uid(volume_id, link_id))
            .await?;
        // Before mpv has the handle: building its core and surface takes a
        // moment, and the network can spend that moment on the two reads
        // every file opens with — and, resuming, on the one it seeks to.
        match self.resume_fraction(share_id, link_id) {
            Some(fraction) => stream.warm_resume(fraction),
            None => stream.warm_edges(),
        }
        Ok(stream)
    }

    /// How far into the file an episode resumes, as a fraction of its
    /// running time, from what was saved the last time it played. `None` for
    /// one that starts from the beginning, as the clients do for a finished
    /// episode or one barely begun.
    fn resume_fraction(&self, share_id: &str, link_id: &str) -> Option<f64> {
        let state = self
            .catalog
            .lock()
            .watch_state(share_id, link_id)
            .ok()
            .flatten()?;
        if state.watched || state.position_secs < pstr_core::library::RESUME_FLOOR_SECS {
            return None;
        }
        let duration = state.duration_secs.filter(|duration| *duration > 0.0)?;
        Some(state.position_secs / duration)
    }

    async fn download_episode_inner(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
        observer: Box<dyn DownloadObserver>,
    ) -> Result<OfflineRecord, BridgeError> {
        // A download that is already complete must not need the network to say
        // so. Opening a stream first would make re-running a finished worker —
        // WorkManager does, after a reboot or a constraint flap — fail on a
        // plane with an episode sitting whole on disk.
        if let Some(record) = self
            .completed_offline_download(share_id, link_id, observer.as_ref())
            .await?
        {
            return Ok(record);
        }

        // Nothing is reported until a slot is held, so the worker's record
        // stays queued while it waits rather than claiming to be running.
        let _permit = loop {
            if cancelled(observer.as_ref()) {
                return Err(BridgeError::Failure {
                    reason: "offline download cancelled".to_owned(),
                });
            }
            let permits = Arc::clone(&self.download_permits);
            tokio::select! {
                permit = permits.acquire_owned() => {
                    break permit.map_err(BridgeError::from_display)?;
                }
                () = tokio::time::sleep(DOWNLOAD_WAIT_POLL) => {}
            }
        };

        let connection = self.connection().await?;
        let stream = self
            .open_reauthenticating(&connection, share_id, &node_uid(volume_id, link_id), true)
            .await?;
        let revision_id = stream.revision_id().to_owned();
        let block_sizes = stream.block_sizes().to_vec();
        let total = stream.size();
        let path = self.dirs.offline_file(share_id, link_id, &revision_id);
        let parent = path.parent().ok_or_else(|| BridgeError::Failure {
            reason: "offline file has no parent directory".to_owned(),
        })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(BridgeError::from_display)?;

        if tokio::fs::metadata(&path)
            .await
            .is_ok_and(|metadata| metadata.len() == total)
        {
            let (partial, marker) = self.partial_paths(share_id, link_id);
            self.record_offline(share_id, link_id, &revision_id, &block_sizes)?;
            remove_file_if_present(partial).await?;
            remove_file_if_present(marker).await?;
            sync_parent(&path)?;
            report(observer.as_ref(), total, total);
            return Ok(OfflineRecord {
                share_id: share_id.to_owned(),
                link_id: link_id.to_owned(),
                revision_id,
                size: total,
                episode: None,
            });
        }

        let (temporary, marker) = self.partial_paths(share_id, link_id);
        let expected_marker = PartialMarker {
            revision_id: revision_id.clone(),
            block_sizes: block_sizes.clone(),
        };
        let marker_matches = read_partial_marker(&marker)
            .await
            .is_some_and(|stored| stored == expected_marker);
        if !marker_matches {
            remove_file_if_present(temporary.clone()).await?;
            write_partial_marker(&marker, &expected_marker).await?;
        }
        let existing = tokio::fs::metadata(&temporary)
            .await
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let (mut block_index, mut offset) = resume_position(existing, &block_sizes);
        let mut output = prepare_partial_file(&temporary, offset).await?;
        report(observer.as_ref(), offset, total);

        use futures::TryStreamExt as _;
        use tokio::io::AsyncWriteExt;
        // A few blocks in flight, written in order. One at a time the copy ran
        // at one round trip per 4 MiB; through the playback stream it carried
        // twelve blocks of read-ahead, so the first block — and with it the
        // first progress report — waited on all twelve sharing the link.
        let mut fetches = stream.blocks_in_order(block_index, COPY_BLOCKS_IN_FLIGHT);
        while block_index < block_sizes.len() {
            if cancelled(observer.as_ref()) {
                output.sync_all().await.map_err(BridgeError::from_display)?;
                return Err(BridgeError::Failure {
                    reason: "offline download cancelled".to_owned(),
                });
            }
            let size = block_sizes[block_index];
            let bytes = fetches
                .try_next()
                .await
                .map_err(BridgeError::from_display)?
                .ok_or_else(|| BridgeError::Failure {
                    reason: format!("offline block {block_index} never arrived"),
                })?;
            if bytes.len() as u64 != size {
                return Err(BridgeError::Failure {
                    reason: format!(
                        "short offline block {block_index}: received {}, expected {size}",
                        bytes.len()
                    ),
                });
            }
            output
                .write_all(&bytes)
                .await
                .map_err(BridgeError::from_display)?;
            // A marker promises that all preceding blocks are durable. Sync
            // each completed block before reporting progress or cancellation.
            output
                .sync_data()
                .await
                .map_err(BridgeError::from_display)?;
            offset += size;
            block_index += 1;
            report(observer.as_ref(), offset, total);
        }
        output.sync_all().await.map_err(BridgeError::from_display)?;
        drop(output);
        // Windows does not replace an existing destination with rename. A
        // stale/incomplete destination is never authoritative without its
        // catalog record, so remove it first on every platform.
        remove_file_if_present(path.clone()).await?;
        tokio::fs::rename(&temporary, &path)
            .await
            .map_err(BridgeError::from_display)?;
        sync_parent(&path)?;
        // Recovery ordering: retain the marker until both the final file and
        // SQLite offline record are durable.
        self.record_offline(share_id, link_id, &revision_id, &block_sizes)?;
        remove_file_if_present(marker).await?;
        sync_parent(&path)?;
        Ok(OfflineRecord {
            share_id: share_id.to_owned(),
            link_id: link_id.to_owned(),
            revision_id,
            size: total,
            episode: None,
        })
    }

    /// The record for a download whose bytes are already whole on disk, or
    /// `None` when there is real work to do. Republishes the catalog row and
    /// clears any stale partial, so a retried worker converges without a fetch.
    async fn completed_offline_download(
        &self,
        share_id: &str,
        link_id: &str,
        observer: &dyn DownloadObserver,
    ) -> Result<Option<OfflineRecord>, BridgeError> {
        let Some(file) = self
            .catalog
            .lock()
            .offline_file(share_id, link_id)
            .map_err(BridgeError::from_display)?
        else {
            return Ok(None);
        };
        let path = self.dirs.offline_file(share_id, link_id, &file.revision_id);
        let total: u64 = file.block_sizes.iter().sum();
        if !tokio::fs::metadata(&path)
            .await
            .is_ok_and(|metadata| metadata.len() == total)
        {
            return Ok(None);
        }
        let (partial, marker) = self.partial_paths(share_id, link_id);
        remove_file_if_present(partial).await?;
        remove_file_if_present(marker).await?;
        report(observer, total, total);
        Ok(Some(OfflineRecord {
            share_id: share_id.to_owned(),
            link_id: link_id.to_owned(),
            revision_id: file.revision_id,
            size: total,
            episode: None,
        }))
    }

    fn record_offline(
        &self,
        share_id: &str,
        link_id: &str,
        revision_id: &str,
        block_sizes: &[u64],
    ) -> Result<(), BridgeError> {
        let _publication = self.share_publication.lock();
        // Share removal deletes the store row before catalog/file cleanup. A
        // cancelled worker that unwinds late must therefore refuse to publish
        // after removal, even if it already downloaded its final block.
        let share_present = self
            .store
            .list()
            .map_err(BridgeError::from_display)?
            .iter()
            .any(|share| share.id == share_id);
        if !share_present {
            return Err(BridgeError::Failure {
                reason: "share was removed while the offline download was running".to_owned(),
            });
        }
        self.catalog
            .lock()
            .set_offline_file(
                share_id,
                link_id,
                &OfflineFile {
                    revision_id: revision_id.to_owned(),
                    block_sizes: block_sizes.to_vec(),
                },
            )
            .map_err(BridgeError::from_display)
    }

    async fn remove_offline_episode_inner(
        &self,
        share_id: &str,
        link_id: &str,
    ) -> Result<(), BridgeError> {
        let file = self
            .catalog
            .lock()
            .offline_file(share_id, link_id)
            .map_err(BridgeError::from_display)?;
        if let Some(file) = file {
            let path = self.dirs.offline_file(share_id, link_id, &file.revision_id);
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(BridgeError::from_display(error)),
            }
        }
        let (partial, marker) = self.partial_paths(share_id, link_id);
        let _ = tokio::fs::remove_file(partial).await;
        let _ = tokio::fs::remove_file(marker).await;
        self.catalog
            .lock()
            .remove_offline_file(share_id, link_id)
            .map_err(BridgeError::from_display)
    }
}

/// Bytes held below a directory, optionally counting one extension only.
///
/// Unreadable entries are skipped rather than failing the walk: this answers a
/// line in a settings screen, and a number that is short by one file is worth
/// more than an error where a number should be.
/// Delete every file under `root`, keeping the directory itself.
///
/// Best-effort per entry: a file that cannot be removed is not a reason to leave
/// the rest of the gigabytes in place.
fn sweep_directory(root: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

/// How deep [`directory_bytes`] will walk.
///
/// A bound rather than a policy: the cache is two levels deep, and a symlink
/// cycle under it would otherwise be an uncatchable stack overflow reached from
/// the settings screen.
const MAX_WALK_DEPTH: u32 = 16;

fn directory_bytes(root: &std::path::Path, extension: Option<&str>) -> u64 {
    directory_bytes_within(root, extension, MAX_WALK_DEPTH)
}

fn directory_bytes_within(root: &std::path::Path, extension: Option<&str>, depth: u32) -> u64 {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return match depth.checked_sub(1) {
                    Some(remaining) => directory_bytes_within(&path, extension, remaining),
                    None => 0,
                };
            }
            let wanted = extension.is_none_or(|wanted| {
                path.extension()
                    .is_some_and(|found| found.eq_ignore_ascii_case(wanted))
            });
            match wanted {
                true => std::fs::metadata(&path).map(|file| file.len()).unwrap_or(0),
                false => 0,
            }
        })
        .sum()
}

async fn remove_file_if_present(path: std::path::PathBuf) -> Result<(), BridgeError> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(BridgeError::from_display(error)),
    }
}

async fn read_partial_marker(path: &std::path::Path) -> Option<PartialMarker> {
    let bytes = tokio::fs::read(path).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn prepare_partial_file(
    path: &std::path::Path,
    resume_offset: u64,
) -> Result<tokio::fs::File, BridgeError> {
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .await
        .map_err(BridgeError::from_display)?;
    // Drop an incomplete trailing block before positioning the writer. Merely
    // seeking would leave stale bytes after a shorter replacement write.
    file.set_len(resume_offset)
        .await
        .map_err(BridgeError::from_display)?;
    use tokio::io::AsyncSeekExt;
    file.seek(std::io::SeekFrom::Start(resume_offset))
        .await
        .map_err(BridgeError::from_display)?;
    Ok(file)
}

async fn write_partial_marker(
    path: &std::path::Path,
    marker: &PartialMarker,
) -> Result<(), BridgeError> {
    let temporary = path.with_extension("revision.tmp");
    let bytes = serde_json::to_vec(marker).map_err(BridgeError::from_display)?;
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporary)
        .await
        .map_err(BridgeError::from_display)?;
    use tokio::io::AsyncWriteExt;
    file.write_all(&bytes)
        .await
        .map_err(BridgeError::from_display)?;
    file.sync_all().await.map_err(BridgeError::from_display)?;
    drop(file);
    replace_marker(&temporary, path).await?;
    sync_parent(path)
}

#[cfg(unix)]
async fn replace_marker(from: &std::path::Path, to: &std::path::Path) -> Result<(), BridgeError> {
    // POSIX rename replaces the old directory entry atomically, so readers
    // observe either the old complete marker or the new complete marker.
    tokio::fs::rename(from, to)
        .await
        .map_err(BridgeError::from_display)
}

#[cfg(not(unix))]
async fn replace_marker(from: &std::path::Path, to: &std::path::Path) -> Result<(), BridgeError> {
    // pstr-android executes on Unix, but keep host tooling portable where
    // rename cannot replace a destination.
    remove_file_if_present(to.to_path_buf()).await?;
    tokio::fs::rename(from, to)
        .await
        .map_err(BridgeError::from_display)
}

#[cfg(unix)]
fn sync_parent(path: &std::path::Path) -> Result<(), BridgeError> {
    let parent = path.parent().ok_or_else(|| BridgeError::Failure {
        reason: "offline path has no parent directory".to_owned(),
    })?;
    std::fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(BridgeError::from_display)
}

#[cfg(not(unix))]
fn sync_parent(_path: &std::path::Path) -> Result<(), BridgeError> {
    // Windows does not expose directory fsync through std. The file itself is
    // synced before rename and its replace semantics are handled explicitly.
    Ok(())
}

fn node_uid(volume_id: &str, link_id: &str) -> NodeUid {
    NodeUid::new(
        VolumeId::new(volume_id.to_owned()),
        LinkId::new(link_id.to_owned()),
    )
}

fn resume_position(existing: u64, block_sizes: &[u64]) -> (usize, u64) {
    let mut offset = 0_u64;
    for (index, size) in block_sizes.iter().copied().enumerate() {
        if existing < offset.saturating_add(size) {
            return (index, offset);
        }
        offset = offset.saturating_add(size);
    }
    if existing == offset {
        (block_sizes.len(), offset)
    } else {
        // A file longer than the declared revision cannot be trusted.
        (0, 0)
    }
}

fn normalized_language(language: Option<String>) -> Option<String> {
    language.and_then(|language| {
        let language = language.trim();
        (!language.is_empty()).then(|| language.to_ascii_lowercase())
    })
}

/// The library conversion, valid while the catalog has not been written to.
struct CachedLibrary {
    /// Which build of the library this is, counting up from 1 for the
    /// engine's life: what a client compares to tell whether the titles it
    /// holds are still these.
    revision: u64,
    writes: u64,
    names: TitleNames,
    /// My List as it is stored, and by the titles the library shows.
    list: pstr_core::mylist::MyList,
    listed: pstr_core::mylist::MyList,
    library: Library,
    metadata: HashMap<String, MetadataRecord>,
    /// When each title last gained a file.
    added: HashMap<String, i64>,
    titles: Vec<TitleRecord>,
    /// The files kept on this device, by share and link id.
    offline: HashSet<(String, String)>,
    /// When each file first appeared in a crawl; see [`Catalog::first_seen`].
    first_seen: HashMap<(String, String), i64>,
    /// What the providers said about each title's episodes, for searching
    /// them by name.
    guides: HashMap<String, EpisodeGuide>,
}

/// The titles whose files first appeared at or after `since`, with how many
/// and the first of them, most new episodes first.
fn news_since(
    library: &Library,
    first_seen: &HashMap<(String, String), i64>,
    since: i64,
) -> Vec<NewEpisodesRecord> {
    let mut news: Vec<NewEpisodesRecord> = library
        .titles
        .iter()
        .filter_map(|title| {
            let fresh: Vec<&pstr_core::library::Episode> = title
                .episodes()
                .filter(|episode| {
                    first_seen
                        .get(&(episode.node.share_id.clone(), episode.node.link_id.clone()))
                        .is_some_and(|seen| *seen >= since)
                })
                .collect();
            let first = fresh.first()?;
            Some(NewEpisodesRecord {
                title_key: title.key.clone(),
                title: title.name.clone(),
                count: u32::try_from(fresh.len()).unwrap_or(u32::MAX),
                first: Some(first.label()),
            })
        })
        .collect();
    news.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.title.cmp(&b.title)));
    news
}

/// How many provider lookups may be in flight at once.
///
/// Deliberately small. Both providers rate-limit by client, and a phone
/// enriching a library it just crawled is competing with its own playback for
/// the same connection — the desktop engine uses the same number.
const LOOKUP_CONCURRENCY: usize = 2;

/// How many Proton thumbnails may be fetched at once.
///
/// Same number as the desktop engine. They are small and wanted on every
/// render, but they are still competing with playback for one connection.
const THUMBNAIL_CONCURRENCY: usize = 6;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn watch_state_record(state: WatchState) -> WatchStateRecord {
    WatchStateRecord {
        position_secs: state.position_secs,
        duration_secs: state.duration_secs,
        watched: state.watched,
        updated_at: state.updated_at,
    }
}

fn appearance_record(appearance: Appearance) -> AppearanceRecord {
    AppearanceRecord {
        flavor: match appearance.flavor {
            Flavor::Proton => FlavorChoice::Proton,
            Flavor::ProtonLight => FlavorChoice::ProtonLight,
            #[cfg(feature = "axion")]
            Flavor::Axion => FlavorChoice::Axion,
            #[cfg(feature = "axion")]
            Flavor::AxionLight => FlavorChoice::AxionLight,
            Flavor::Latte => FlavorChoice::Latte,
            Flavor::Frappe => FlavorChoice::Frappe,
            Flavor::Macchiato => FlavorChoice::Macchiato,
            Flavor::Mocha => FlavorChoice::Mocha,
        },
        accent: match appearance.accent {
            Accent::Mauve => AccentChoice::Mauve,
            Accent::Pink => AccentChoice::Pink,
            Accent::Sky => AccentChoice::Sky,
            Accent::PinkSky => AccentChoice::PinkSky,
            Accent::Lavender => AccentChoice::Lavender,
            Accent::Blue => AccentChoice::Blue,
            Accent::Teal => AccentChoice::Teal,
            Accent::Peach => AccentChoice::Peach,
            Accent::Copper => AccentChoice::Copper,
            Accent::Red => AccentChoice::Red,
        },
        gradients: appearance.gradients,
        names: match appearance.names {
            TitleNames::Library => TitleNamesChoice::Library,
            TitleNames::English => TitleNamesChoice::English,
            TitleNames::Romaji => TitleNamesChoice::Romaji,
        },
    }
}

fn filter_choice(filter: LibraryFilter) -> Filter {
    match filter {
        LibraryFilter::All => Filter::All,
        LibraryFilter::Series => Filter::Series,
        LibraryFilter::Films => Filter::Films,
        LibraryFilter::Watching => Filter::Watching,
        LibraryFilter::Unwatched => Filter::Unwatched,
        LibraryFilter::Downloaded => Filter::Downloaded,
        LibraryFilter::MyList => Filter::MyList,
    }
}

fn sort_choice(sort: LibrarySort) -> Sort {
    match sort {
        LibrarySort::Name => Sort::Name,
        LibrarySort::Recent => Sort::Recent,
        LibrarySort::Added => Sort::Added,
        LibrarySort::Release => Sort::Release,
        LibrarySort::Rating => Sort::Rating,
        LibrarySort::Popularity => Sort::Popularity,
    }
}

/// How many shelves the library shows above the grid — fewer than the
/// desktop's four, because on a phone each is a screen's height.
const SHELVES: usize = 3;

/// How many titles a title page's "More like this" row offers.
const SIMILAR: usize = 12;

fn appearance_choice(record: AppearanceRecord) -> Appearance {
    Appearance {
        flavor: match record.flavor {
            FlavorChoice::Proton => Flavor::Proton,
            FlavorChoice::ProtonLight => Flavor::ProtonLight,
            #[cfg(feature = "axion")]
            FlavorChoice::Axion => Flavor::Axion,
            #[cfg(feature = "axion")]
            FlavorChoice::AxionLight => Flavor::AxionLight,
            FlavorChoice::Latte => Flavor::Latte,
            FlavorChoice::Frappe => Flavor::Frappe,
            FlavorChoice::Macchiato => Flavor::Macchiato,
            FlavorChoice::Mocha => Flavor::Mocha,
        },
        accent: match record.accent {
            AccentChoice::Mauve => Accent::Mauve,
            AccentChoice::Pink => Accent::Pink,
            AccentChoice::Sky => Accent::Sky,
            AccentChoice::PinkSky => Accent::PinkSky,
            AccentChoice::Lavender => Accent::Lavender,
            AccentChoice::Blue => Accent::Blue,
            AccentChoice::Teal => Accent::Teal,
            AccentChoice::Peach => Accent::Peach,
            AccentChoice::Copper => Accent::Copper,
            AccentChoice::Red => Accent::Red,
        },
        gradients: record.gradients,
        names: match record.names {
            TitleNamesChoice::Library => TitleNames::Library,
            TitleNamesChoice::English => TitleNames::English,
            TitleNamesChoice::Romaji => TitleNames::Romaji,
        },
        ..Appearance::default()
    }
}

fn palette_record(record: &AppearanceRecord) -> PaletteRecord {
    let palette = Palette::resolve(appearance_choice(record.clone()));
    // The flavour's own step, taken once more: `card` to `card_hover` is the
    // size of one rung as the flavour drew it, so extrapolating past the end of
    // that pair gives a rung the same size and — unlike a fixed blend towards
    // the ink — one that works in both polarities. A light flavour's ladder
    // descends, and this descends with it.
    let elevated = pstr_core::appearance::mix(palette.card, palette.card_hover, 2.0);
    let danger_dim = pstr_core::appearance::mix(palette.danger, palette.background, 0.72);
    PaletteRecord {
        background: palette.background.argb(),
        surface: palette.surface.argb(),
        sunken: palette.sunken.argb(),
        card: palette.card.argb(),
        card_hover: palette.card_hover.argb(),
        border: palette.border.argb(),
        text: palette.text.argb(),
        muted: palette.muted.argb(),
        accent: palette.accent.argb(),
        accent_alt: palette.accent_alt.argb(),
        accent_dim: palette.accent_dim.argb(),
        accent_ink: palette.accent_ink.argb(),
        on_accent: palette.on_accent.argb(),
        danger: palette.danger.argb(),
        elevated: elevated.argb(),
        danger_dim: danger_dim.argb(),
        highlight: palette.highlight.argb(),
        light: palette.light,
    }
}

fn playback_prefs_record(prefs: PlaybackPrefs) -> PlaybackPrefsRecord {
    PlaybackPrefsRecord {
        volume: prefs.volume,
        muted: prefs.muted,
        audio_language: prefs.audio_language,
        subtitle_language: prefs.subtitle_language,
        subtitles: prefs.subtitles,
        autoplay_next: prefs.autoplay_next,
        auto_skip: prefs.auto_skip,
        speed: prefs.speed,
    }
}

fn colour_bits(colour: pstr_core::prefs::Colour) -> u32 {
    u32::from_be_bytes(colour.to_array())
}

fn subtitle_style_record(style: &pstr_core::prefs::SubtitleStyle) -> SubtitleStyleRecord {
    SubtitleStyleRecord {
        scale: style.scale,
        bold: style.bold,
        italic: style.italic,
        colour: colour_bits(style.colour),
        boxed: style.backdrop == pstr_core::prefs::SubtitleBackdrop::Box,
        box_colour: colour_bits(style.box_colour),
        position: style.position,
        restyle_styled: style.restyle_styled,
    }
}

fn subtitle_style(
    record: SubtitleStyleRecord,
    stored: pstr_core::prefs::SubtitleStyle,
) -> pstr_core::prefs::SubtitleStyle {
    use pstr_core::prefs::{Colour, SubtitleBackdrop};
    pstr_core::prefs::SubtitleStyle {
        scale: record.scale,
        bold: record.bold,
        italic: record.italic,
        colour: Colour::from(record.colour.to_be_bytes()),
        backdrop: if record.boxed {
            SubtitleBackdrop::Box
        } else {
            SubtitleBackdrop::Outline
        },
        box_colour: Colour::from(record.box_colour.to_be_bytes()),
        position: record.position,
        restyle_styled: record.restyle_styled,
        ..stored
    }
}

fn playback_prefs(record: PlaybackPrefsRecord, stored: PlaybackPrefs) -> PlaybackPrefs {
    PlaybackPrefs {
        volume: record.volume,
        muted: record.muted,
        audio_language: normalized_language(record.audio_language),
        subtitle_language: normalized_language(record.subtitle_language),
        subtitles: record.subtitles,
        autoplay_next: record.autoplay_next,
        auto_skip: record.auto_skip,
        speed: record.speed,
        ..stored
    }
}

fn track_preferences_record(preferences: TitleTrackPrefs) -> TrackPreferencesRecord {
    TrackPreferencesRecord {
        audio_language: preferences.audio_language,
        subtitle_language: preferences.subtitle_language,
        subtitles: preferences.subtitles,
    }
}

fn title_record(
    title: &Title,
    offline: &std::collections::HashMap<(String, String), pstr_core::catalog::OfflineFile>,
    record: Option<&MetadataRecord>,
    guide: Option<&EpisodeGuide>,
    known: &Known,
) -> TitleRecord {
    let metadata = record.and_then(|record| record.metadata.as_ref());
    // What the files say is shown like a match and is none: there is no entry
    // to open or to change.
    let matched = metadata.filter(|metadata| metadata.is_match());
    let details = metadata.and_then(|found| found.details.as_ref());
    TitleRecord {
        key: title.key.clone(),
        name: title.name.clone(),
        year: title.year,
        kind: match title.kind {
            TitleKind::Series => TitleType::Series,
            TitleKind::Film => TitleType::Film,
        },
        watched_count: title.watched_count() as u64,
        episode_count: title.episode_count() as u64,
        canonical_name: metadata.map(|metadata| metadata.name.clone()),
        original_name: metadata.and_then(|metadata| metadata.original_name.clone()),
        overview: metadata.and_then(|metadata| metadata.overview.clone()),
        metadata_provider: matched.and_then(|found| metadata_provider(found.provider)),
        metadata_id: matched.map(|found| found.remote_id.clone()),
        metadata_year: metadata.and_then(|metadata| metadata.year),
        metadata_kind: metadata.map(|metadata| title_type(metadata.kind)),
        poster_url: metadata.and_then(|metadata| metadata.poster_url.clone()),
        backdrop_url: metadata.and_then(|metadata| metadata.backdrop_url.clone()),
        rating: metadata.and_then(|metadata| metadata.rating.map(f64::from)),
        genres: metadata.map_or_else(Vec::new, |metadata| metadata.genres.clone()),
        provider_episode_count: metadata.and_then(|metadata| metadata.episodes),
        external_url: metadata.and_then(|metadata| metadata.url.clone()),
        manual_match: record.is_some_and(|record| record.manual),
        display_name: metadata.map_or_else(|| title.name.clone(), |found| found.name.clone()),
        wide_url: metadata.and_then(|found| found.wide_art().map(str::to_owned)),
        format_label: details.and_then(|details| details.format_label().map(str::to_owned)),
        season_label: details.and_then(|details| details.season_label()),
        studios: details.map_or_else(Vec::new, |details| details.studios.clone()),
        directors: details.map_or_else(Vec::new, |details| details.directors.clone()),
        tags: details.map_or_else(Vec::new, |details| details.tags.clone()),
        airing: details.is_some_and(|details| details.is_airing()),
        status: details
            .and_then(|details| details.status_label())
            .map(str::to_owned),
        next_episode: None,
        next_airing_at: None,
        on_list: false,
        badge: None,
        cast: details.map_or_else(Vec::new, |details| {
            details
                .cast
                .iter()
                .map(|member| CastRecord {
                    character: member.character.clone(),
                    character_image: member.character_image.clone(),
                    actor: member.actor.clone(),
                    actor_image: member.actor_image.clone(),
                })
                .collect()
        }),
        trailer_url: details
            .and_then(|details| details.trailer.as_ref())
            .and_then(|trailer| trailer.url()),
        franchise: Vec::new(),
        parts: title
            .parts
            .iter()
            .map(|part| TitlePartRecord {
                key: part.key.clone(),
                name: part.name.clone(),
            })
            .collect(),
        logo_url: metadata.and_then(|found| found.logo_url.clone()),
        runtime: details.and_then(|details| details.runtime),
        languages: known.languages_line(title),
        quality: known
            .quality(title)
            .badges()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        continue_index: title.continue_with().and_then(|episode| {
            let at = title.position_of(&episode.node.share_id, &episode.node.link_id)?;
            u32::try_from(at).ok()
        }),
        seasons: title
            .seasons
            .iter()
            .map(|season| {
                let art = details.and_then(|details| details.season(season.number));
                SeasonRecord {
                    number: season.number,
                    label: season.label(),
                    episodes: season
                        .episodes
                        .iter()
                        .map(|episode| episode_record(episode, offline, guide, known))
                        .collect(),
                    entry_name: art.and_then(|art| art.name.clone()),
                    poster_url: art.and_then(|art| art.poster_url.clone()),
                    overview: art.and_then(|art| art.overview.clone()),
                    year: art.and_then(|art| art.year),
                }
            })
            .collect(),
    }
}

fn franchise_part_record(
    part: pstr_core::franchise::Part,
    library: &Library,
) -> FranchisePartRecord {
    let progress = library
        .get(&part.key)
        .and_then(|title| title.seasons.get(part.season))
        .and_then(|season| season.progress());
    let index = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    FranchisePartRecord {
        season: index(part.season),
        next: part.next.map(index),
        progress,
        key: part.key,
        name: part.name,
        facts: part.facts,
        poster_url: part.poster_url,
    }
}

/// `None` for what the files say, which no provider did.
fn metadata_provider(provider: ProviderId) -> Option<MetadataProvider> {
    match provider {
        ProviderId::AniList => Some(MetadataProvider::AniList),
        ProviderId::Tmdb => Some(MetadataProvider::Tmdb),
        ProviderId::TvMaze => Some(MetadataProvider::TvMaze),
        ProviderId::Files => None,
    }
}

fn provider_id(provider: MetadataProvider) -> ProviderId {
    match provider {
        MetadataProvider::AniList => ProviderId::AniList,
        MetadataProvider::Tmdb => ProviderId::Tmdb,
        MetadataProvider::TvMaze => ProviderId::TvMaze,
    }
}

fn title_type(kind: TitleKind) -> TitleType {
    match kind {
        TitleKind::Series => TitleType::Series,
        TitleKind::Film => TitleType::Film,
    }
}

fn title_kind(kind: TitleType) -> TitleKind {
    match kind {
        TitleType::Series => TitleKind::Series,
        TitleType::Film => TitleKind::Film,
    }
}

fn match_record(metadata: TitleMetadata) -> MatchRecord {
    MatchRecord {
        // Always a provider's: only a search's answers are matches to pick.
        provider: metadata_provider(metadata.provider).unwrap_or(MetadataProvider::AniList),
        remote_id: metadata.remote_id,
        name: metadata.name,
        original_name: metadata.original_name,
        overview: metadata.overview,
        year: metadata.year,
        kind: title_type(metadata.kind),
        poster_url: metadata.poster_url,
        backdrop_url: metadata.backdrop_url,
        rating: metadata.rating.map(f64::from),
        genres: metadata.genres,
        episode_count: metadata.episodes,
        external_url: metadata.url,
        details: metadata
            .details
            .as_ref()
            .and_then(|details| serde_json::to_string(details).ok()),
    }
}

fn title_metadata(record: MatchRecord) -> TitleMetadata {
    TitleMetadata {
        provider: provider_id(record.provider),
        remote_id: record.remote_id,
        name: record.name,
        original_name: record.original_name,
        overview: record.overview,
        year: record.year,
        kind: title_kind(record.kind),
        poster_url: record.poster_url,
        backdrop_url: record.backdrop_url,
        // A search answer carries none; enriching the choice finds it.
        logo_url: None,
        rating: record.rating.map(|rating| rating as f32),
        genres: record.genres,
        episodes: record.episode_count,
        url: record.external_url,
        details: record
            .details
            .as_deref()
            .and_then(|details| serde_json::from_str(details).ok()),
    }
}

fn episode_record(
    episode: &Episode,
    offline: &std::collections::HashMap<(String, String), pstr_core::catalog::OfflineFile>,
    guide: Option<&EpisodeGuide>,
    known: &Known,
) -> EpisodeRecord {
    let node = &episode.node;
    // Matched on the numbering the *filename* states, which is what
    // `EpisodeGuide::get` is careful about — see its documentation for why the
    // absolute-numbering fallback stops at season one. What it leaves blank
    // comes from the file.
    let named = known.episode(guide, node);
    let named = named.as_ref();
    EpisodeRecord {
        share_id: node.share_id.clone(),
        volume_id: node.volume_id.clone(),
        link_id: node.link_id.clone(),
        name: node.name.clone(),
        label: episode.label(),
        detail: episode.detail().to_owned(),
        season: node.parsed.season,
        number: node.parsed.episode,
        size: node.size.and_then(|size| u64::try_from(size).ok()),
        progress: episode.progress(),
        resume_at: episode.resume_at(),
        watched: episode.is_watched(),
        offline: offline.contains_key(&(node.share_id.clone(), node.link_id.clone())),
        provider_name: named.and_then(|found| found.name.clone()),
        provider_overview: named.and_then(|found| found.overview.clone()),
        still_url: named.and_then(|found| found.still_url.clone()),
        air_date: named.and_then(|found| found.air_date.clone()),
        last_played: episode.last_played(),
        runtime: named.and_then(|found| found.runtime),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ffi::{c_char, c_void};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use parking_lot::Mutex;
    use pstr_core::library::TitleKind;
    use pstr_core::metadata::{ProviderId, TitleMetadata};
    use pstr_stream::{MemoryBlocks, VideoStream};

    #[test]
    fn a_verification_answer_signs_in_again_with_the_method_the_viewer_used() {
        let message =
            r#"{"type":"HUMAN_VERIFICATION_SUCCESS","payload":{"token":"tok","type":"email"}}"#;
        let answer = super::verification_token(message.to_owned()).expect("a completion");
        let credential = super::verification_credential(answer);
        assert_eq!(
            (credential.token.as_str(), credential.method.as_str()),
            ("tok", "email")
        );
        assert!(super::verification_token(r#"{"type":"RESIZE"}"#.to_owned()).is_none());
    }

    #[test]
    fn a_bare_token_signs_in_again_as_a_captcha() {
        let credential = super::verification_credential("tok".to_owned());
        assert_eq!(
            (credential.token.as_str(), credential.method.as_str()),
            ("tok", "captcha")
        );
    }

    use super::{
        AccentChoice, AndroidEngine, AndroidPaths, AndroidSecretStore, AndroidStream,
        AppearanceRecord, BridgeError, ChapterKind, ChapterRecord, FlavorChoice, PartialMarker,
        READ_AGAIN, chapter_plan, match_record, news_since, node_uid, normalized_language,
        palette_record, prepare_partial_file, pstr_android_stream_failed,
        pstr_android_stream_fonts, pstr_android_stream_fonts_cancel, pstr_android_stream_open,
        pstr_android_stream_read, pstr_android_stream_release,
        pstr_android_stream_release_unopened, pstr_android_stream_size,
        pstr_android_stream_waiting, read_partial_marker, resume_position, skip_offer,
        title_metadata, write_partial_marker,
    };

    fn appearance_of(flavor: FlavorChoice) -> AppearanceRecord {
        AppearanceRecord {
            flavor,
            accent: AccentChoice::Mauve,
            gradients: true,
            names: super::TitleNamesChoice::English,
        }
    }

    /// Every flavour, so that a rung that only behaves on the dark ones is
    /// caught: Latte's ladder descends, and a derived colour written as "a bit
    /// brighter" would climb out of it.
    const FLAVORS: [FlavorChoice; 5] = [
        FlavorChoice::Proton,
        FlavorChoice::Latte,
        FlavorChoice::Frappe,
        FlavorChoice::Macchiato,
        FlavorChoice::Mocha,
    ];

    fn luminance(argb: u32) -> f32 {
        pstr_core::appearance::luminance(pstr_core::appearance::Rgb::new(
            ((argb >> 16) & 0xff) as u8,
            ((argb >> 8) & 0xff) as u8,
            (argb & 0xff) as u8,
        ))
    }

    /// Material's containment ladder has five rungs where the palette names
    /// three, and Kotlin lays them out in this order. A rung that is not past
    /// the one below it is a rung that reads as the same surface.
    #[test]
    fn a_picture_handed_over_as_argb_pixels_keeps_its_colour_and_skips_the_clear_ones() {
        let teal = 0xff14_8c96;
        assert_eq!(super::picture_mood(vec![teal; 9]), Some(teal));
        assert_eq!(super::picture_mood(vec![teal, 0x00ff_ffff]), Some(teal));
        assert_eq!(super::picture_mood(vec![0x00ff_ffff]), None);
    }

    #[test]
    fn a_subtitle_style_from_android_keeps_what_it_cannot_set() {
        use pstr_core::prefs::{Colour, SubtitleBackdrop, SubtitleStyle};
        let stored = SubtitleStyle {
            font: Some("Noto Sans".into()),
            outline_size: 3.0,
            ..SubtitleStyle::default()
        };
        let record = super::SubtitleStyleRecord {
            scale: 1.5,
            colour: 0xFFFF_00FF,
            boxed: true,
            position: 90.0,
            ..super::subtitle_style_record(&stored)
        };
        let style = super::subtitle_style(record.clone(), stored);
        assert_eq!(style.colour, Colour::rgba(0xFF, 0xFF, 0x00, 0xFF));
        assert_eq!(style.backdrop, SubtitleBackdrop::Box);
        assert_eq!(style.font.as_deref(), Some("Noto Sans"));
        assert_eq!(style.outline_size, 3.0);
        assert_eq!(super::subtitle_style_record(&style), record);
    }

    #[test]
    fn the_veil_over_a_picture_is_the_shared_one_packed_as_argb() {
        let background = 0xff0b_0b0f;
        let veil = super::mood_veil(background, 0xffdc_1e1e, false);
        assert_eq!(veil >> 24, 0xff);
        assert!((veil >> 16) & 0xff > 0x0b, "{veil:08x}");
    }

    /// Every flavour this build has crosses the bridge and comes back as
    /// itself, Axion's included in the Axion build.
    #[test]
    fn every_flavour_survives_the_bridge() {
        for flavor in pstr_core::appearance::Flavor::ALL {
            let appearance = pstr_core::appearance::Appearance {
                flavor,
                ..pstr_core::appearance::Appearance::default()
            };
            let back = super::appearance_choice(super::appearance_record(appearance));
            assert_eq!(back.flavor, flavor);
        }
    }

    #[test]
    fn the_derived_rung_continues_the_ladder_in_both_polarities() {
        for flavor in FLAVORS {
            let palette = palette_record(&appearance_of(flavor));
            let (card, hover, elevated) = (
                luminance(palette.card),
                luminance(palette.card_hover),
                luminance(palette.elevated),
            );
            if palette.light {
                assert!(
                    elevated < hover && hover < card,
                    "{flavor:?}: a light flavour's ladder descends, got {card} → {hover} → {elevated}"
                );
            } else {
                assert!(
                    elevated > hover && hover > card,
                    "{flavor:?}: a dark flavour's ladder climbs, got {card} → {hover} → {elevated}"
                );
            }
        }
    }

    /// An error *container* is a surface, not ink: it has to sit near the page
    /// so that `text` reads on it, which is what Kotlin pairs it with.
    #[test]
    fn the_dim_danger_sits_between_the_danger_and_the_page() {
        for flavor in FLAVORS {
            let palette = palette_record(&appearance_of(flavor));
            let (danger, dim, page) = (
                luminance(palette.danger),
                luminance(palette.danger_dim),
                luminance(palette.background),
            );
            let between = (dim - danger).abs() > f32::EPSILON && (dim - page).abs() > f32::EPSILON;
            assert!(between, "{flavor:?}: the dim danger is one of its own ends");
            assert!(
                dim > danger.min(page) && dim < danger.max(page),
                "{flavor:?}: {dim} is outside {danger}..{page}"
            );
        }
    }

    /// The read that runs before the first frame. A directory with no theme
    /// file in it is a first launch, and it has to answer with the defaults
    /// rather than fail — the whole point of it is that it cannot be a reason
    /// the window does not open.
    #[test]
    fn the_stored_palette_falls_back_to_the_shipped_default() {
        let root = std::env::temp_dir().join(format!("pstr-palette-{}", std::process::id()));
        let paths = AndroidPaths {
            config: root.join("config").to_string_lossy().into_owned(),
            data: root.join("data").to_string_lossy().into_owned(),
            cache: root.join("cache").to_string_lossy().into_owned(),
        };
        let palette = super::stored_palette(paths);
        // The build's own brand: Axion's palette in the Axion build.
        #[cfg(not(feature = "axion"))]
        let shipped = FlavorChoice::Proton;
        #[cfg(feature = "axion")]
        let shipped = FlavorChoice::Axion;
        let default = palette_record(&appearance_of(shipped));
        assert_eq!(palette.background, default.background);
        assert_eq!(palette.accent, default.accent);
        assert_eq!(palette.elevated, default.elevated);
        let _ = std::fs::remove_dir_all(root);
    }

    #[derive(Default)]
    struct MemorySecrets(Mutex<HashMap<String, String>>);

    impl AndroidSecretStore for MemorySecrets {
        fn set(&self, key: String, value: String) -> Result<(), BridgeError> {
            self.0.lock().insert(key, value);
            Ok(())
        }

        fn get(&self, key: String) -> Result<Option<String>, BridgeError> {
            Ok(self.0.lock().get(&key).cloned())
        }

        fn delete(&self, key: String) -> Result<(), BridgeError> {
            self.0.lock().remove(&key);
            Err(BridgeError::Failure {
                reason: "simulated secret deletion failure".to_owned(),
            })
        }
    }

    #[test]
    fn a_partial_download_resumes_only_at_a_complete_block() {
        let sizes = [4, 7, 3];

        assert_eq!(resume_position(0, &sizes), (0, 0));
        assert_eq!(resume_position(4, &sizes), (1, 4));
        assert_eq!(resume_position(11, &sizes), (2, 11));
        assert_eq!(resume_position(14, &sizes), (3, 14));
    }

    #[test]
    fn a_partial_block_is_restarted_instead_of_shifting_later_content() {
        assert_eq!(resume_position(6, &[4, 7, 3]), (1, 4));
        assert_eq!(resume_position(99, &[4, 7, 3]), (0, 0));
    }

    #[test]
    fn a_trailing_partial_block_is_physically_truncated_before_resume() {
        let root = std::env::temp_dir().join(format!(
            "pstr-android-partial-{}-{}",
            std::process::id(),
            super::now()
        ));
        std::fs::create_dir_all(&root).expect("partial directory");
        let path = root.join("episode.part");
        std::fs::write(&path, b"abcdef").expect("partial bytes");
        let (_, offset) = resume_position(6, &[4, 7, 3]);
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let file = runtime
            .block_on(prepare_partial_file(&path, offset))
            .expect("prepare partial");
        drop(file);
        assert_eq!(std::fs::read(&path).expect("read partial"), b"abcd");
        std::fs::remove_dir_all(root).expect("remove partial directory");
    }

    #[test]
    fn partial_markers_reject_revision_or_block_layout_mismatches() {
        let expected = PartialMarker {
            revision_id: "revision-two".to_owned(),
            block_sizes: vec![4, 7, 3],
        };
        assert_ne!(
            expected,
            PartialMarker {
                revision_id: "revision-one".to_owned(),
                block_sizes: vec![4, 7, 3],
            }
        );
        assert_ne!(
            expected,
            PartialMarker {
                revision_id: "revision-two".to_owned(),
                block_sizes: vec![4, 8, 2],
            }
        );
    }

    #[test]
    fn partial_markers_are_atomically_readable_with_exact_block_sizes() {
        let root = std::env::temp_dir().join(format!(
            "pstr-android-marker-{}-{}",
            std::process::id(),
            super::now()
        ));
        std::fs::create_dir_all(&root).expect("marker directory");
        let path = root.join("episode.revision");
        let expected = PartialMarker {
            revision_id: "revision".to_owned(),
            block_sizes: vec![4, 7, 3],
        };
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime
            .block_on(write_partial_marker(&path, &expected))
            .expect("write marker");
        assert_eq!(runtime.block_on(read_partial_marker(&path)), Some(expected));
        assert!(!path.with_extension("revision.tmp").exists());
        std::fs::remove_dir_all(root).expect("remove marker directory");
    }

    fn chapter(index: i64, title: &str, start: f64) -> ChapterRecord {
        ChapterRecord {
            index,
            title: Some(title.to_owned()),
            start,
        }
    }

    /// The bridge must reach the desktop's verdict, not a looser one: the whole
    /// point of routing this through `pstr_core::chapters` is that an opening
    /// called `Intro` is an opening on both clients or on neither.
    #[test]
    fn a_chapter_plan_resolves_openings_the_way_the_desktop_player_does() {
        let plan = chapter_plan(
            vec![
                chapter(0, "Intro", 0.0),
                chapter(1, "Part A", 700.0),
                chapter(2, "Part B", 2400.0),
                chapter(3, "Cast", 4680.0),
            ],
            Some(4800.0),
            Vec::new(),
        );

        // Eleven minutes called `Intro` is the story, not a theme song.
        assert_eq!(plan.entries[0].kind, ChapterKind::Content);
        assert_eq!(plan.entries[3].kind, ChapterKind::Ending);
        assert_eq!(plan.entries[0].end, Some(700.0));
        assert_eq!(plan.credits_start, Some(4680.0));
    }

    #[test]
    fn an_unnamed_chapter_is_still_labelled_and_a_missing_duration_ends_nowhere() {
        let plan = chapter_plan(
            vec![
                ChapterRecord {
                    index: 0,
                    title: Some("   ".to_owned()),
                    start: 0.0,
                },
                chapter(1, "OP", 24.0),
            ],
            None,
            Vec::new(),
        );

        assert_eq!(plan.entries[0].label, "Chapter 1");
        assert_eq!(plan.entries[0].end, Some(24.0));
        // Nowhere to skip to: the file's length is not known yet.
        assert_eq!(plan.entries[1].end, None);
        assert_eq!(skip_offer(&plan, 30.0), None);
    }

    /// A file with no chapters of its own offers AniSkip's opening, through
    /// the same skip as one that came with chapters.
    #[test]
    fn aniskips_opening_is_offered_in_a_file_without_chapters() {
        let plan = chapter_plan(
            Vec::new(),
            Some(1440.0),
            vec![super::SkipRangeRecord {
                kind: ChapterKind::Opening,
                start: 60.0,
                end: 150.0,
            }],
        );
        let offer = skip_offer(&plan, 70.0).expect("inside the opening");
        assert_eq!(offer.label, "Skip opening");
        assert_eq!(offer.target, 150.0);
        assert_eq!(skip_offer(&plan, 10.0), None);
    }

    /// A skip is offered inside the opening and nowhere else — including at its
    /// very last second, where seeking would land the viewer where they already
    /// are, and after it, where the button would never go away.
    #[test]
    fn a_skip_is_offered_only_while_the_thing_to_skip_is_still_ahead() {
        let plan = chapter_plan(
            vec![
                chapter(0, "Part A", 0.0),
                chapter(1, "OP", 90.0),
                chapter(2, "Part B", 180.0),
                chapter(3, "ED", 1320.0),
            ],
            Some(1440.0),
            Vec::new(),
        );

        assert_eq!(skip_offer(&plan, 10.0), None, "content is not skippable");
        let offer = skip_offer(&plan, 100.0).expect("inside the opening");
        assert_eq!(offer.label, "Skip opening");
        assert_eq!(offer.target, 180.0);
        assert_eq!(skip_offer(&plan, 180.0).map(|offer| offer.label), None);
        assert_eq!(
            skip_offer(&plan, 1400.0).map(|offer| offer.label),
            Some("Skip ending".to_owned()),
        );
        // The last chapter ends at the duration, and nothing is offered there.
        assert_eq!(skip_offer(&plan, 1440.0), None);
    }

    #[test]
    fn storage_counts_partial_downloads_separately_from_finished_ones() {
        let root = std::env::temp_dir().join(format!(
            "pstr-android-storage-{}-{}",
            std::process::id(),
            super::now()
        ));
        let nested = root.join("share");
        std::fs::create_dir_all(&nested).expect("storage directory");
        std::fs::write(nested.join("episode.part"), b"partial").expect("partial");
        std::fs::write(nested.join("episode"), b"whole file").expect("whole");

        assert_eq!(super::directory_bytes(&root, Some("part")), 7);
        assert_eq!(super::directory_bytes(&root, None), 17);
        assert_eq!(super::directory_bytes(&root.join("missing"), None), 0);
        std::fs::remove_dir_all(root).expect("remove storage directory");
    }

    #[test]
    fn language_preferences_are_trimmed_and_normalized() {
        assert_eq!(
            normalized_language(Some(" JPN ".to_owned())),
            Some("jpn".to_owned())
        );
        assert_eq!(normalized_language(Some("  ".to_owned())), None);
        assert_eq!(normalized_language(None), None);
    }

    #[test]
    fn metadata_match_records_preserve_every_provider_field() {
        let metadata = TitleMetadata {
            provider: ProviderId::AniList,
            remote_id: "1".to_owned(),
            name: "Cowboy Bebop".to_owned(),
            original_name: Some("カウボーイビバップ".to_owned()),
            overview: Some("Bounty hunters in space.".to_owned()),
            year: Some(1998),
            kind: TitleKind::Series,
            poster_url: Some("https://example.test/poster.jpg".to_owned()),
            backdrop_url: Some("https://example.test/backdrop.jpg".to_owned()),
            logo_url: None,
            rating: Some(8.7),
            genres: vec!["Action".to_owned(), "Sci-Fi".to_owned()],
            episodes: Some(26),
            url: Some("https://anilist.co/anime/1".to_owned()),
            details: Some(pstr_core::metadata::TitleDetails {
                studios: vec!["Sunrise".to_owned()],
                related: vec!["5".to_owned()],
                ..Default::default()
            }),
        };

        assert_eq!(title_metadata(match_record(metadata.clone())), metadata);
    }

    #[test]
    fn native_stream_handles_read_size_and_release_without_uniffi_bytes() {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("runtime"),
        );
        let blocks = Arc::new(MemoryBlocks::new(
            "revision",
            vec![b"first".to_vec(), b"second".to_vec()],
        ));
        let stream = Arc::new(AndroidStream::new(
            runtime,
            VideoStream::offline(node_uid("volume", "link"), blocks, 1024),
        ));
        let handle = stream.native_handle();

        assert_eq!(pstr_android_stream_size(handle), 11);
        let mut bytes = [0_u8; 6];
        // SAFETY: `bytes` is writable for the requested six bytes.
        let read =
            unsafe { pstr_android_stream_read(handle, 5, bytes.as_mut_ptr().cast(), bytes.len()) };
        assert_eq!(read, 6);
        assert_eq!(&bytes, b"second");

        pstr_android_stream_release(handle);
        assert_eq!(pstr_android_stream_size(handle), -1);
    }

    fn memory_stream(content: &[u8]) -> u64 {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("runtime"),
        );
        let blocks = Arc::new(MemoryBlocks::new("revision", vec![content.to_vec()]));
        Arc::new(AndroidStream::new(
            runtime,
            VideoStream::offline(node_uid("volume", "link"), blocks, 1024),
        ))
        .native_handle()
    }

    /// Blocks over a connection that fails once, or for good.
    struct Broken {
        gone: bool,
        asked: std::sync::atomic::AtomicBool,
        blocks: MemoryBlocks,
    }

    #[async_trait::async_trait]
    impl pstr_stream::BlockSource for Broken {
        fn revision_id(&self) -> &str {
            self.blocks.revision_id()
        }

        fn block_sizes(&self) -> &[u64] {
            self.blocks.block_sizes()
        }

        async fn read_block(&self, index: usize) -> pstr_stream::Result<Vec<u8>> {
            if self.gone {
                return Err(pstr_stream::Error::NotFound("the revision".into()));
            }
            if !self.asked.swap(true, Ordering::AcqRel) {
                return Err(pstr_stream::Error::Shared("connection reset".into()));
            }
            self.blocks.read_block(index).await
        }
    }

    fn broken_stream(gone: bool) -> u64 {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("runtime"),
        );
        let blocks = Arc::new(Broken {
            gone,
            asked: false.into(),
            blocks: MemoryBlocks::new("revision", vec![b"episode".to_vec()]),
        });
        Arc::new(AndroidStream::new(
            runtime,
            VideoStream::offline(node_uid("volume", "link"), blocks, 1024),
        ))
        .native_handle()
    }

    fn read_all(handle: u64) -> i64 {
        let mut bytes = [0_u8; 7];
        // SAFETY: `bytes` is writable for the requested seven bytes.
        unsafe { pstr_android_stream_read(handle, 0, bytes.as_mut_ptr().cast(), bytes.len()) }
    }

    #[test]
    fn a_lost_connection_asks_for_another_read() {
        let handle = broken_stream(false);
        assert_eq!(read_all(handle), READ_AGAIN);
        assert!(!pstr_android_stream_failed(handle));
        assert_eq!(read_all(handle), 7);
        assert!(!pstr_android_stream_waiting(handle));
        pstr_android_stream_release(handle);
    }

    /// libmpv closes the file before it says how it ended, so the failure has
    /// to outlast the stream.
    #[test]
    fn a_read_that_fails_for_good_is_known_after_the_stream_is_closed() {
        let handle = broken_stream(true);
        assert_eq!(read_all(handle), -1);
        pstr_android_stream_release(handle);
        assert!(pstr_android_stream_failed(handle));
    }

    /// mpv opens an ordered-chapters episode a second time to look for a
    /// second segment, and closes that one at once. Its close used to
    /// unpublish the stream the episode was still playing from.
    #[test]
    fn a_second_open_closing_leaves_the_first_one_reading() {
        let handle = memory_stream(b"episode");
        assert_eq!(pstr_android_stream_open(handle), 7);
        assert_eq!(pstr_android_stream_open(handle), 7);
        pstr_android_stream_release(handle);
        assert_eq!(pstr_android_stream_size(handle), 7);
        pstr_android_stream_release(handle);
        assert_eq!(pstr_android_stream_size(handle), -1);
    }

    #[test]
    fn only_a_part_mpv_never_opened_is_handed_back_unopened() {
        let opened = memory_stream(b"opening");
        let unopened = memory_stream(b"ending");
        assert_eq!(pstr_android_stream_open(opened), 7);
        pstr_android_stream_release_unopened(opened);
        pstr_android_stream_release_unopened(unopened);
        assert_eq!(pstr_android_stream_size(opened), 7);
        assert_eq!(pstr_android_stream_size(unopened), -1);
        pstr_android_stream_release(opened);
        assert_eq!(pstr_android_stream_size(opened), -1);
    }

    #[test]
    fn a_videos_fonts_are_handed_over_until_it_is_closed() {
        /// One Matroska element with an 8-byte size.
        fn el(id: &[u8], data: &[u8]) -> Vec<u8> {
            let size = (data.len() as u64 | 1 << 56).to_be_bytes();
            [id, &size, data].concat()
        }
        unsafe extern "C" fn take(
            context: *mut c_void,
            name: *const c_char,
            bytes: *const u8,
            size: usize,
        ) {
            // SAFETY: the test passes its own vector, and the name and bytes
            // are valid for the call.
            unsafe {
                let name = std::ffi::CStr::from_ptr(name).to_str().unwrap().to_owned();
                let bytes = std::slice::from_raw_parts(bytes, size).to_vec();
                (*context.cast::<Vec<(String, Vec<u8>)>>()).push((name, bytes));
            }
        }

        let font = [
            el(&[0x46, 0x6E], b"Hand.otf"),
            el(&[0x46, 0x60], b"font/otf"),
            el(&[0x46, 0x5C], &[7; 40]),
        ]
        .concat();
        let attachments = el(&[0x19, 0x41, 0xA4, 0x69], &el(&[0x61, 0xA7], &font));
        let video = [
            el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
            el(&[0x18, 0x53, 0x80, 0x67], &attachments),
        ]
        .concat();
        let handle = memory_stream(&video);
        let mut fonts: Vec<(String, Vec<u8>)> = Vec::new();
        let context = std::ptr::from_mut(&mut fonts).cast();

        // SAFETY: `take` gets the vector it expects, which outlives the calls.
        assert!(unsafe { pstr_android_stream_fonts(handle, take, context) });
        assert_eq!(fonts, [("hand.otf".to_owned(), vec![7; 40])]);

        pstr_android_stream_fonts_cancel(handle);
        assert!(!unsafe { pstr_android_stream_fonts(handle, take, context) });
        pstr_android_stream_release(handle);
        assert!(!unsafe { pstr_android_stream_fonts(handle, take, context) });
        assert_eq!(fonts.len(), 1);
    }

    /// The arrangement folds a franchise into its series, and the name
    /// setting — stored in the file the desktop reads — renames the tile
    /// without anything in the catalog changing.
    #[test]
    fn the_library_folds_a_franchise_and_follows_the_name_setting() {
        use pstr_core::catalog::CatalogNode;
        use pstr_core::metadata::{MetadataRecord, TitleDetails};

        let root = std::env::temp_dir().join(format!(
            "pstr-android-arrangement-{}-{}",
            std::process::id(),
            super::now()
        ));
        let engine = AndroidEngine::new(
            AndroidPaths {
                config: root.join("config").to_string_lossy().into_owned(),
                data: root.join("data").to_string_lossy().into_owned(),
                cache: root.join("cache").to_string_lossy().into_owned(),
            },
            Box::<MemorySecrets>::default(),
        )
        .expect("engine");

        let file = |link: &str, name: &str| CatalogNode {
            share_id: "s".into(),
            link_id: link.into(),
            volume_id: "v".into(),
            parent_link_id: None,
            name: name.into(),
            is_folder: false,
            media_type: None,
            size: None,
            active_revision_id: None,
            parsed: pstr_core::naming::parse(name),
        };
        let matched = |key: &str, id: &str, name: &str, kind, related: &str| MetadataRecord {
            title_key: key.into(),
            provider: ProviderId::AniList,
            metadata: Some(TitleMetadata {
                provider: ProviderId::AniList,
                remote_id: id.into(),
                name: name.into(),
                original_name: None,
                overview: None,
                year: None,
                kind,
                poster_url: None,
                backdrop_url: None,
                logo_url: None,
                rating: None,
                genres: Vec::new(),
                episodes: None,
                url: None,
                details: Some(TitleDetails {
                    related: vec![related.into()],
                    ..TitleDetails::default()
                }),
            }),
            fetched_at: 0,
            manual: false,
        };
        {
            let mut catalog = engine.catalog.lock();
            catalog
                .replace_share(
                    "s",
                    &[
                        file("a", "Sousou no Frieren S01E01.mkv"),
                        file("b", "Made in Abyss Dawn of the Deep Soul.mkv"),
                    ],
                )
                .expect("crawl");
            catalog
                .set_metadata(&matched(
                    "sousou no frieren",
                    "1",
                    "Frieren",
                    TitleKind::Series,
                    "2",
                ))
                .expect("match");
            catalog
                .set_metadata(&matched(
                    "made in abyss dawn of the deep soul",
                    "2",
                    "Dawn of the Deep Soul",
                    TitleKind::Film,
                    "1",
                ))
                .expect("match");
        }

        let arranged = engine
            .arrangement(
                None,
                super::LibraryFilter::All,
                super::LibrarySort::Name,
                true,
            )
            .expect("arrange");
        assert_eq!(arranged.tiles.len(), 1);
        assert_eq!(arranged.tiles[0].key, "sousou no frieren");
        assert_eq!(arranged.tiles[0].folded, 1);
        let titles = engine.library(Some("frieren".into())).expect("library");
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].display_name, "Frieren");
        // One list for the page: the series, here, and its film after it.
        let parts = &titles[0].franchise;
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (parts[0].name.as_str(), parts[0].next),
            ("Frieren", Some(1))
        );
        assert_eq!(parts[1].key, "made in abyss dawn of the deep soul");
        assert_eq!(parts[1].facts, "Film");
        assert_eq!(parts[1].progress, None);

        let mut appearance = engine.appearance().expect("appearance");
        appearance.names = super::TitleNamesChoice::Library;
        engine.set_appearance(appearance).expect("store");
        let titles = engine.library(Some("frieren".into())).expect("library");
        assert_eq!(titles[0].display_name, "Sousou no Frieren");

        // My List: the record says so straight away, the filter narrows to
        // it, and it is a row above the grid.
        engine
            .set_on_list("sousou no frieren".into(), true)
            .expect("list");
        let titles = engine.library(Some("frieren".into())).expect("library");
        assert!(titles[0].on_list);
        let listed = engine
            .arrangement(
                None,
                super::LibraryFilter::MyList,
                super::LibrarySort::Name,
                false,
            )
            .expect("arrange");
        assert_eq!(listed.tiles.len(), 1);
        let whole = engine
            .arrangement(
                None,
                super::LibraryFilter::All,
                super::LibrarySort::Name,
                true,
            )
            .expect("arrange");
        assert_eq!(whole.shelves[0].label, "My List");
        engine
            .set_on_list("sousou no frieren".into(), false)
            .expect("list");
        assert!(!engine.library(None).expect("library")[0].on_list);

        // The film is Frieren's own franchise, so nothing else is like it.
        assert!(
            engine
                .more_like("sousou no frieren".into())
                .expect("similar")
                .is_empty()
        );
        let genre = super::BrowseFacet::Genre {
            name: "Drama".into(),
        };
        assert!(engine.browse(genre.clone()).expect("browse").is_empty());
        assert_eq!(super::facet_kind(genre), "Genre");

        // Recent searches: newest first, and forgotten on asking.
        engine.remember_search("frieren".into()).expect("remember");
        engine.remember_search("abyss".into()).expect("remember");
        assert_eq!(
            engine.recent_searches().expect("recent"),
            ["abyss", "frieren"]
        );
        engine.forget_searches().expect("forget");
        assert!(engine.recent_searches().expect("recent").is_empty());
        assert!(
            engine
                .search_extras("frieren".into())
                .expect("extras")
                .episodes
                .is_empty()
        );

        let _ = std::fs::remove_dir_all(root);
    }

    /// What a file says is shown like a provider's answer and is not one: there
    /// is no entry to open, and the library held from before it was read is not
    /// served again.
    #[test]
    fn what_a_file_says_is_shown_without_being_a_match() {
        use pstr_core::catalog::CatalogNode;
        use pstr_core::details::{Described, FileDetails};

        let root = std::env::temp_dir().join(format!(
            "pstr-android-files-{}-{}",
            std::process::id(),
            super::now()
        ));
        let engine = AndroidEngine::new(
            AndroidPaths {
                config: root.join("config").to_string_lossy().into_owned(),
                data: root.join("data").to_string_lossy().into_owned(),
                cache: root.join("cache").to_string_lossy().into_owned(),
            },
            Box::<MemorySecrets>::default(),
        )
        .expect("engine");
        engine
            .catalog
            .lock()
            .replace_share(
                "s",
                &[CatalogNode {
                    share_id: "s".into(),
                    link_id: "a".into(),
                    volume_id: "v".into(),
                    parent_link_id: None,
                    name: "Harvest.mkv".into(),
                    is_folder: false,
                    media_type: None,
                    size: None,
                    active_revision_id: Some("r1".into()),
                    parsed: pstr_core::naming::parse("Harvest.mkv"),
                }],
            )
            .expect("crawl");
        let before = engine.library(None).expect("library");
        assert_eq!(before[0].overview, None);

        engine
            .catalog
            .lock()
            .set_file_details(
                "s",
                "a",
                Some("r1"),
                &FileDetails {
                    described: Described {
                        overview: Some("Bringing the hay in.".into()),
                        ..Described::default()
                    },
                    width: Some(1920),
                    height: Some(1080),
                    audio: vec!["eng".into()],
                    ..FileDetails::default()
                },
            )
            .expect("read");
        let after = engine.library(None).expect("library");
        assert_eq!(after[0].overview.as_deref(), Some("Bringing the hay in."));
        assert_eq!(after[0].quality, ["1080p"]);
        assert!(
            after[0]
                .languages
                .as_deref()
                .is_some_and(|line| line.contains("English"))
        );
        assert!(after[0].metadata_provider.is_none());
        assert!(after[0].metadata_id.is_none());
        assert!(!after[0].manual_match);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_plain_frame_is_blank_and_a_picture_is_not() {
        let plain = vec![7_u8; 64 * 64 * 4];
        let drawn: Vec<u8> = (0..64 * 64_u32)
            .flat_map(|pixel| [(pixel % 64 * 4) as u8, (pixel / 64 * 4) as u8, 90, 0])
            .collect();
        // SAFETY: both hold the 64 × 64 pixels stated.
        unsafe {
            assert_eq!(
                super::files::pstr_android_frame_is_blank(plain.as_ptr(), 64 * 64),
                1
            );
            assert_eq!(
                super::files::pstr_android_frame_is_blank(drawn.as_ptr(), 64 * 64),
                0
            );
            assert_eq!(
                super::files::pstr_android_frame_is_blank(std::ptr::null(), 4),
                1
            );
        }
    }

    #[test]
    fn share_mutations_cleanup_even_when_secret_deletion_fails() {
        let unique = format!(
            "pstr-android-generation-{}-{}",
            std::process::id(),
            super::now()
        );
        let root = std::env::temp_dir().join(unique);
        let engine = AndroidEngine::new(
            AndroidPaths {
                config: root.join("config").to_string_lossy().into_owned(),
                data: root.join("data").to_string_lossy().into_owned(),
                cache: root.join("cache").to_string_lossy().into_owned(),
            },
            Box::<MemorySecrets>::default(),
        )
        .expect("engine");

        // Stored directly: `add_share` opens the link first, and a test has
        // no network to open it over.
        let share = engine
            .store
            .add("test", "https://drive.proton.me/urls/ABC123#s3cr3t", None)
            .expect("add share");
        engine.invalidate_connection(&share.id);
        assert_eq!(engine.share_generation.load(Ordering::Acquire), 1);
        assert!(
            engine
                .save_watch_state(
                    share.id.clone(),
                    "episode".to_owned(),
                    11.0,
                    Some(10.0),
                    false
                )
                .is_err()
        );
        engine
            .save_watch_state(
                share.id.clone(),
                "episode".to_owned(),
                5.0,
                Some(10.0),
                false,
            )
            .expect("valid watch state");

        let (partial, marker) = engine.partial_paths(&share.id, "unfinished");
        std::fs::create_dir_all(partial.parent().expect("offline directory"))
            .expect("create offline directory");
        std::fs::write(&partial, b"partial block").expect("partial");
        std::fs::write(&marker, b"revision").expect("marker");
        engine
            .runtime
            .block_on(engine.remove_offline_episode_inner(&share.id, "unfinished"))
            .expect("remove partial");
        assert!(!partial.exists());
        assert!(!marker.exists());

        assert!(engine.remove_share(share.id.clone()).is_err());
        assert_eq!(engine.share_generation.load(Ordering::Acquire), 2);
        assert!(engine.shares().expect("shares").is_empty());
        // Kept, as through a recrawl: sync would bring it back regardless.
        assert!(
            engine
                .watch_state(share.id, "episode".to_owned())
                .expect("watch state")
                .is_some()
        );

        drop(engine);
        std::fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn news_is_the_titles_that_gained_files_since_the_crawl_began_most_first() {
        let file = |link: &str, name: &str| pstr_core::catalog::CatalogNode {
            share_id: "s".into(),
            link_id: link.into(),
            volume_id: "v".into(),
            parent_link_id: None,
            name: name.into(),
            is_folder: false,
            media_type: None,
            size: None,
            active_revision_id: None,
            parsed: pstr_core::naming::parse(name),
        };
        let library = pstr_core::library::Library::build(
            vec![
                file("f1", "Frieren S01E01.mkv"),
                file("f2", "Frieren S01E02.mkv"),
                file("f3", "Frieren S01E03.mkv"),
                file("m1", "Mushishi S01E01.mkv"),
                file("m2", "Mushishi S01E02.mkv"),
                file("o1", "Monster S01E01.mkv"),
            ],
            &HashMap::new(),
        );
        let seen = |link: &str, at: i64| (("s".to_string(), link.to_string()), at);
        let first_seen: HashMap<_, _> = [
            seen("f1", 10),
            seen("f2", 100),
            seen("f3", 100),
            seen("m1", 10),
            seen("m2", 100),
            seen("o1", 10),
        ]
        .into();
        let news: Vec<(String, u32, Option<String>)> = news_since(&library, &first_seen, 100)
            .into_iter()
            .map(|news| (news.title, news.count, news.first))
            .collect();
        assert_eq!(
            news,
            vec![
                ("Frieren".to_string(), 2, Some("S01E02".to_string())),
                ("Mushishi".to_string(), 1, Some("S01E02".to_string())),
            ]
        );
    }

    #[test]
    fn the_library_revision_moves_with_what_a_title_shows_and_only_then() {
        use pstr_core::catalog::CatalogNode;

        let root = std::env::temp_dir().join(format!(
            "pstr-android-revision-{}-{}",
            std::process::id(),
            super::now()
        ));
        let engine = AndroidEngine::new(
            AndroidPaths {
                config: root.join("config").to_string_lossy().into_owned(),
                data: root.join("data").to_string_lossy().into_owned(),
                cache: root.join("cache").to_string_lossy().into_owned(),
            },
            Box::<MemorySecrets>::default(),
        )
        .expect("engine");
        let file = |link: &str, name: &str| CatalogNode {
            share_id: "s".into(),
            link_id: link.into(),
            volume_id: "v".into(),
            parent_link_id: None,
            name: name.into(),
            is_folder: false,
            media_type: None,
            size: None,
            active_revision_id: None,
            parsed: pstr_core::naming::parse(name),
        };
        engine
            .catalog
            .lock()
            .replace_share(
                "s",
                &[file("a", "Show S01E01.mkv"), file("b", "Show S01E03.mkv")],
            )
            .expect("crawl");
        let arrange = |search: Option<&str>| {
            engine
                .arrangement(
                    search.map(str::to_owned),
                    super::LibraryFilter::All,
                    super::LibrarySort::Name,
                    false,
                )
                .expect("arrange")
        };

        let first = engine.library_revision().expect("revision");
        let snapshot = engine.library_cache.lock().clone().expect("cached");
        // Searching, sorting and filtering read the same library.
        assert_eq!(arrange(Some("show")).revision, first);
        assert_eq!(arrange(Some("show")).query, "show");
        assert_eq!(arrange(None).revision, first);
        assert_eq!(
            engine
                .search_extras("show".into())
                .expect("extras")
                .revision,
            first
        );
        let reused = engine.library_cache.lock().clone().expect("cached");
        assert!(Arc::ptr_eq(&snapshot, &reused));

        // Progress is on the record, so it is a new library.
        engine
            .save_watch_state("s".into(), "a".into(), 30.0, Some(1_400.0), false)
            .expect("progress");
        let watched = engine.library_revision().expect("revision");
        assert!(watched > first);

        // So is My List.
        engine.set_on_list("show".into(), true).expect("list");
        let listed = arrange(None).revision;
        assert!(listed > watched);

        // And a crawl that brings in an episode.
        engine
            .catalog
            .lock()
            .replace_share(
                "s",
                &[
                    file("a", "Show S01E01.mkv"),
                    file("c", "Show S01E02.mkv"),
                    file("b", "Show S01E03.mkv"),
                ],
            )
            .expect("crawl");
        let crawled = engine.library_revision().expect("revision");
        assert!(crawled > listed);
        assert_eq!(engine.library_revision().expect("revision"), crawled);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pruning_a_vanished_offline_file_keeps_where_the_viewer_was_in_it() {
        let root = std::env::temp_dir().join(format!(
            "pstr-android-prune-{}-{}",
            std::process::id(),
            super::now()
        ));
        let engine = AndroidEngine::new(
            AndroidPaths {
                config: root.join("config").to_string_lossy().into_owned(),
                data: root.join("data").to_string_lossy().into_owned(),
                cache: root.join("cache").to_string_lossy().into_owned(),
            },
            Box::<MemorySecrets>::default(),
        )
        .expect("engine");
        engine
            .catalog
            .lock()
            .set_offline_file(
                "s",
                "a",
                &pstr_core::catalog::OfflineFile {
                    revision_id: "r".into(),
                    block_sizes: vec![4],
                },
            )
            .expect("offline");
        engine
            .save_watch_state("s".into(), "a".into(), 30.0, Some(1_400.0), false)
            .expect("progress");

        // No bytes were ever written, as if the file was deleted under the app.
        assert_eq!(engine.prune_offline_files().expect("prune"), 1);
        let catalog = engine.catalog.lock();
        assert!(catalog.offline_file("s", "a").expect("read").is_none());
        let kept = catalog.watch_state("s", "a").expect("read").expect("kept");
        assert_eq!(kept.position_secs, 30.0);
        drop(catalog);

        let _ = std::fs::remove_dir_all(root);
    }
}

uniffi::setup_scaffolding!();
