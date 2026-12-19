//! A synthetic library, for measuring and testing the clients without a share.
//!
//! Everything here is made up: names from two word lists, identifiers that
//! say they are synthetic, no Proton share behind any of it. The library holds
//! the shapes the clients struggle with — a title list in the thousands, a
//! five-season series of 500 episodes, a film, a name long enough to wrap
//! three times, four titles whose names differ by a word, and watch progress
//! — so a screen can be checked against them on any machine. A file in it
//! cannot be played: there is nothing to stream.
//!
//! `pstr fixture --titles 1000 --into <dir>` writes one as a catalog; see
//! `docs/TESTING.md`.

use crate::catalog::{Catalog, CatalogNode, WatchState};
use crate::error::Result;
use crate::naming;

/// The share every synthetic file belongs to.
pub const SHARE_ID: &str = "synthetic-share";

/// The titles every fixture holds, whatever its size; the rest are filler.
pub const LONG_SERIES: &str = "Starfall Drift";
pub const FILM: &str = "The Quiet Harbour";
pub const LONG_NAME: &str = "The Extraordinarily Long and Winding Chronicle of the Lighthouse Keeper Who Counted Every Wave";
/// Names a viewer could confuse with [`LONG_SERIES`].
pub const NEAR_DUPLICATES: [&str; 3] = [
    "Starfall Drift Origins",
    "Starfall Drift Zero",
    "Starfall Drifters",
];

/// Seasons and episodes per season of [`LONG_SERIES`].
const LONG_SEASONS: u32 = 5;
const LONG_EPISODES: u32 = 100;
/// Episodes of a filler series.
const SHORT_EPISODES: u32 = 12;

const FIRST: [&str; 16] = [
    "Amber",
    "Silent",
    "Copper",
    "Hollow",
    "Crimson",
    "Velvet",
    "Northern",
    "Paper",
    "Iron",
    "Glass",
    "Wandering",
    "Lunar",
    "Sable",
    "Distant",
    "Golden",
    "Winter",
];
const SECOND: [&str; 16] = [
    "Orchard", "Signal", "Lantern", "Tide", "Meridian", "Garden", "Engine", "Atlas", "Canopy",
    "Frontier", "Echo", "Harbor", "Circuit", "Parade", "Summit", "Archive",
];

/// The files of a synthetic library of `titles` titles, and the watch state
/// of the ones partly or wholly watched.
///
/// `titles` counts every title, the fixed ones included; fewer than the
/// fixed ones gives the fixed ones alone. Deterministic: the same count
/// gives the same library.
pub fn library(titles: usize) -> (Vec<CatalogNode>, Vec<(String, String, WatchState)>) {
    let mut files = Files::default();

    for season in 1..=LONG_SEASONS {
        for episode in 1..=LONG_EPISODES {
            files.add(
                LONG_SERIES,
                &format!("{LONG_SERIES} - S{season:02}E{episode:02}.mkv"),
            );
        }
    }
    files.add(FILM, &format!("{FILM} (2016).mkv"));
    for episode in 1..=3 {
        files.add(LONG_NAME, &format!("{LONG_NAME} - {episode:02}.mkv"));
    }
    for name in NEAR_DUPLICATES {
        for episode in 1..=SHORT_EPISODES {
            files.add(name, &format!("{name} - {episode:02}.mkv"));
        }
    }

    let fixed = 3 + NEAR_DUPLICATES.len();
    for number in 0..titles.saturating_sub(fixed) {
        let name = filler_name(number);
        if number % 10 == 3 {
            files.add(&name, &format!("{name} ({}).mkv", 1990 + number % 30));
        } else {
            for episode in 1..=SHORT_EPISODES {
                files.add(&name, &format!("{name} - {episode:02}.mkv"));
            }
        }
    }

    // Progress to resume and a run of finished episodes: the long series
    // half way through its second season, and every tenth filler started.
    let mut watch = Vec::new();
    let watched = |at: i64| WatchState {
        position_secs: 1_440.0,
        duration_secs: Some(1_440.0),
        watched: true,
        updated_at: at,
    };
    let started = |at: i64| WatchState {
        position_secs: 600.0,
        duration_secs: Some(1_440.0),
        watched: false,
        updated_at: at,
    };
    for (at, node) in files.nodes.iter().enumerate() {
        let at = 1_700_000_000 + at as i64;
        let numbered = (node.parsed.season, node.parsed.episode);
        let state = if node.parsed.title == LONG_SERIES {
            match numbered {
                (Some(1), _) => Some(watched(at)),
                (Some(2), Some(episode)) if episode < 50 => Some(watched(at)),
                (Some(2), Some(50)) => Some(started(at)),
                _ => None,
            }
        } else if node
            .parent_link_id
            .as_deref()
            .is_some_and(|folder| folder.ends_with('0'))
            && numbered.1 == Some(1)
        {
            Some(started(at))
        } else {
            None
        };
        if let Some(state) = state {
            watch.push((SHARE_ID.to_owned(), node.link_id.clone(), state));
        }
    }
    (files.nodes, watch)
}

/// Write a synthetic library of `titles` titles into `catalog`, replacing
/// whatever it held for [`SHARE_ID`].
pub fn seed(catalog: &mut Catalog, titles: usize) -> Result<()> {
    let (nodes, watch) = library(titles);
    catalog.replace_share(SHARE_ID, &nodes)?;
    for (share, link, state) in &watch {
        catalog.set_watch_state(share, link, state)?;
    }
    Ok(())
}

/// The `number`th filler title's name: two words, and a numeral once the
/// word lists run out.
fn filler_name(number: usize) -> String {
    let words = FIRST.len() * SECOND.len();
    let first = FIRST[number % FIRST.len()];
    let second = SECOND[(number / FIRST.len()) % SECOND.len()];
    match number / words {
        0 => format!("{first} {second}"),
        round => format!("{first} {second} {}", round + 1),
    }
}

#[derive(Default)]
struct Files {
    nodes: Vec<CatalogNode>,
    folders: Vec<String>,
}

impl Files {
    /// One video file, in the folder of the title it belongs to.
    fn add(&mut self, title: &str, file_name: &str) {
        let folder = match self.folders.iter().position(|known| known == title) {
            Some(at) => at,
            None => {
                self.folders.push(title.to_owned());
                self.folders.len() - 1
            }
        };
        let link = self.nodes.len();
        self.nodes.push(CatalogNode {
            share_id: SHARE_ID.into(),
            link_id: format!("synthetic-file-{link}"),
            volume_id: "synthetic-volume".into(),
            parent_link_id: Some(format!("synthetic-folder-{folder}")),
            name: file_name.into(),
            is_folder: false,
            media_type: Some("video/x-matroska".into()),
            size: Some(700 * 1024 * 1024),
            active_revision_id: Some(format!("synthetic-revision-{link}")),
            parsed: naming::parse(file_name),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use std::collections::HashMap;

    fn built(titles: usize) -> Library {
        let (nodes, watch) = library(titles);
        let watch: HashMap<_, _> = watch
            .into_iter()
            .map(|(share, link, state)| ((share, link), state))
            .collect();
        Library::build(nodes, &watch)
    }

    #[test]
    fn a_fixture_of_a_thousand_titles_builds_a_library_of_a_thousand_titles() {
        assert_eq!(built(1_000).titles.len(), 1_000);
        assert_eq!(built(50).titles.len(), 50);
    }

    #[test]
    fn the_long_series_has_five_seasons_of_a_hundred_episodes_and_resumes_in_its_second() {
        let library = built(50);
        let title = library
            .titles
            .iter()
            .find(|title| title.name == LONG_SERIES)
            .expect("the long series is in the library");
        assert_eq!(title.seasons.len(), 5);
        assert_eq!(title.episodes().count(), 500);
        let resume = title
            .resume()
            .expect("the long series has an episode to resume");
        assert_eq!(
            (resume.node.parsed.season, resume.node.parsed.episode),
            (Some(2), Some(50))
        );
    }

    #[test]
    fn the_names_that_differ_by_a_word_stay_separate_titles() {
        let library = built(50);
        for name in NEAR_DUPLICATES
            .iter()
            .chain([&LONG_SERIES, &FILM, &LONG_NAME])
        {
            assert_eq!(
                library
                    .titles
                    .iter()
                    .filter(|title| title.name == *name)
                    .count(),
                1,
                "{name}"
            );
        }
    }

    #[test]
    fn the_same_count_gives_the_same_library() {
        let (first, _) = library(300);
        let (second, _) = library(300);
        let names = |nodes: &[CatalogNode]| {
            nodes
                .iter()
                .map(|node| node.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&first), names(&second));
    }

    #[test]
    fn seeding_a_catalog_stores_the_files_and_the_watch_state() {
        let mut catalog = Catalog::in_memory().unwrap();
        seed(&mut catalog, 50).unwrap();
        let (nodes, watch) = library(50);
        assert_eq!(catalog.files(SHARE_ID).unwrap().len(), nodes.len());
        assert_eq!(catalog.all_watch_states().unwrap().len(), watch.len());
    }
}
