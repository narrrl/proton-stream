//! The Axion build: an account on a self-hosted Axion server next to the
//! Proton one, and the Axion name and icon. Only with the `axion` feature.
//!
//! Axion is not Proton. Everything about it is kept apart from the Proton
//! account: its own stored session, its own watch history and synced profile
//! (each in its own Drive), its own folders. See `pstr_core::axion`.

mod engine;
mod ui;

pub use engine::{Action, Event, Slot};
pub use ui::{Panel, describe, section};

/// What the Axion build calls itself. A build of its own, so it never
/// shares a window, a socket or a media-key name with the Proton one.
pub const APP_NAME: &str = "Axion Stream";
pub const BIN: &str = "axion-stream";
pub const APP_ID: &str = "io.narl.axion-stream";

/// The Axion build's icon, for the window, the top bar and notifications.
pub const ICON: &[u8] = include_bytes!("../../assets/axion-icon-256.png");
