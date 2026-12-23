//! The `proton-stream` desktop application, as a library.
//!
//! A window over one or more Proton Drive public links: crawl them once, and
//! what is behind them becomes a library that plays without downloading first.
//!
//! Three threads' worth of work, kept apart on purpose:
//!
//! * **The UI thread** draws. It never opens a share, reads the catalog or
//!   decodes an image — see [`engine`]. It is also the only thread that may
//!   touch OpenGL, which is why [`video`] and the construction of a
//!   [`playback::Playback`] both live on it.
//! * **The tokio runtime** does everything with a network or a disk in it. It is
//!   built by the binary rather than with `#[tokio::main]`, because
//!   [`pstr_player`] needs an `Arc<Runtime>` it can block on from mpv's demuxer
//!   thread, which is outside tokio entirely.
//! * **A player thread** drives mpv for the length of a file — see [`playback`].
//!
//! This is a library as well as a binary so the parts that can only be checked
//! against a real GPU are reachable from `examples/` — see
//! `examples/embedded_video.rs`, which is the smoke test for [`video`].

pub mod app;
#[cfg(feature = "axion")]
pub mod axion;
pub mod desktop_prefs;
pub mod engine;
pub mod files;
pub mod inhibit;
pub mod instance;
pub mod media;
pub mod notify;
pub mod pacing;
pub mod playback;
pub mod theme;
pub mod ui;
pub mod verify;
pub mod video;
pub mod window;

/// What the app calls itself, where the desktop knows it from, and its icon.
#[cfg(not(feature = "axion"))]
mod identity {
    pub const APP_NAME: &str = "Proton Stream";
    /// The binary, window title and MPRIS name.
    pub const BIN: &str = "proton-stream";
    /// The desktop entry and Wayland app id.
    pub const APP_ID: &str = "io.narl.proton-stream";
    pub const ICON: &[u8] = include_bytes!("../assets/icon-256.png");
}
#[cfg(feature = "axion")]
mod identity {
    pub use crate::axion::{APP_ID, APP_NAME, BIN, ICON};
}
pub use identity::{APP_ID, APP_NAME, BIN, ICON};
