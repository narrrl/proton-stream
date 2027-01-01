//! Catalog rows, grouped into what a poster wall shows.
//!
//! The catalog is flat — one row per file, with whatever [`crate::naming`] made
//! of its path. A UI wants the other shape: titles, each with seasons, each with
//! episodes, and the one episode the viewer should land on when they click. That
//! transform is here rather than in the app because it is pure, table-testable,
//! and the CLI wants the same view of the same data.
//!
//! Two decisions worth stating:
//!
//! * **Titles merge across shares.** Two shares holding the same series are one
//!   poster, not two. The grouping key is the normalised title, so a share added
//!   later slots into the title that is already there.
//! * **Watch state is joined in, not looked up per draw.** A grid render must
//!   not become one SQLite round-trip per tile — see the negative-caching trap
//!   in `docs/DEVELOPMENT.md`, which is the same lesson one layer up.

use std::collections::HashMap;

use crate::catalog::{CatalogNode, WatchState};
use crate::naming;

/// A file has been watched once playback passed this fraction of it. Short of
/// 1.0 because nobody sits through the credits, and a title that never reaches
/// "finished" keeps offering an episode the viewer is done with.
pub const WATCHED_FRACTION: f64 = 0.9;

/// Playback below this many seconds is not a resume point — it is a file the
/// viewer opened and immediately left.
pub const RESUME_FLOOR_SECS: f64 = 30.0;

/// Whether a title is a series or a one-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleKind {
    Series,
    Film,
}

/// One playable file, with where the viewer left off in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub node: CatalogNode,
    pub watch: Option<WatchState>,
}

impl Episode {
    /// `S01E02`, `#014`, or nothing when the name numbers nothing.
    pub fn numbering(&self) -> Option<String> {
        match (self.node.parsed.season, self.node.parsed.episode) {
            (Some(season), Some(episode)) => Some(format!("S{season:02}E{episode:02}")),
            (None, Some(episode)) => Some(format!("#{episode:03}")),
            _ => None,
        }
    }

    /// What to put on the row: the episode's own name when the filename stated
    /// one, else the numbering, else the filename.
    pub fn label(&self) -> String {
        if let Some(title) = &self.node.parsed.episode_title {
            return title.clone();
        }
        self.numbering().unwrap_or_else(|| self.node.name.clone())
    }

    /// What to put on a row that already shows the numbering beside it: the
    /// episode's own name when the filename stated one, else the filename.
    ///
    /// Deliberately not [`Self::label`] — that falls back to the numbering,
    /// which on an episode row prints it twice.
    pub fn detail(&self) -> &str {
        self.node
            .parsed
            .episode_title
            .as_deref()
            .unwrap_or(&self.node.name)
    }

    /// Fraction of the file played, when both a position and a duration are
    /// known. `None` for a file that was never opened.
    pub fn progress(&self) -> Option<f64> {
        let watch = self.watch?;
        let duration = watch.duration_secs?;
        if duration <= 0.0 {
            return None;
        }
        Some((watch.position_secs / duration).clamp(0.0, 1.0))
    }

    /// Whether this counts as seen. Either the flag was set explicitly, or
    /// playback got far enough that setting it is what the viewer meant.
    pub fn is_watched(&self) -> bool {
        self.watch.is_some_and(|watch| watch.watched)
            || self.progress().is_some_and(|p| p >= WATCHED_FRACTION)
    }

    /// Where to resume, or `None` to start from the beginning. A file barely
    /// started, or effectively finished, starts over.
    pub fn resume_at(&self) -> Option<f64> {
        let watch = self.watch?;
        if self.is_watched() || watch.position_secs < RESUME_FLOOR_SECS {
            return None;
        }
        Some(watch.position_secs)
    }

    /// When playback last touched this file. `0` for one never opened, so it
    /// sorts below everything that was.
    pub fn last_played(&self) -> i64 {
        self.watch.map_or(0, |watch| watch.updated_at)
    }
}

/// The episodes of one season, or the unnumbered pile when a library uses
/// absolute numbering.
#[derive(Debug, Clone, PartialEq)]
pub struct Season {
    /// `None` when the names state no season. That is not season 1: an
    /// absolute-numbered anime and a film both land here.
    pub number: Option<u32>,
    /// What to call it instead of its number: an arc of a joined show that
    /// its provider counts as no season — see [`crate::seasons`].
    pub name: Option<String>,
    pub episodes: Vec<Episode>,
}

impl Season {
    /// Season 0, where specials and a show's extras are filed.
    pub fn is_specials(&self) -> bool {
        self.number == Some(0)
    }

    pub fn label(&self) -> String {
        match (&self.name, self.number) {
            (Some(name), _) => name.clone(),
            (None, Some(0)) => "Specials".to_string(),
            (None, Some(number)) => format!("Season {number}"),
            (None, None) => "Episodes".to_string(),
        }
    }

    /// How much of it is seen, a part-watched episode counting for its part:
    /// `None` when nothing is, `1.0` when all of it is.
    pub fn progress(&self) -> Option<f64> {
        let seen: f64 = self
            .episodes
            .iter()
            .map(|episode| match episode.is_watched() {
                true => 1.0,
                false => episode.resume_at().and(episode.progress()).unwrap_or(0.0),
            })
            .sum();
        (seen > 0.0).then(|| seen / self.episodes.len() as f64)
    }
}

/// A series or a film: everything under one title, across every share.
#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    /// Stable identity for the UI to route on and for caches to key on.
    pub key: String,
    /// What to print.
    pub name: String,
    pub year: Option<u32>,
    pub kind: TitleKind,
    pub seasons: Vec<Season>,
    /// Every share contributing files, in first-seen order.
    pub share_ids: Vec<String>,
    /// The folders joined into this title, first season first; empty for a
    /// title that is one folder. See [`crate::seasons`].
    pub parts: Vec<TitlePart>,
}

/// One of the folders a joined title was put together from. What is stored
/// about it — its match, its place on My List — is still under its own key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitlePart {
    pub key: String,
    pub name: String,
}

impl Title {
    /// Whether the folder of this key is one of [`Title::parts`].
    pub fn has_part(&self, key: &str) -> bool {
        self.parts.iter().any(|part| part.key == key)
    }

    /// Every key this title is stored under: its own, and its folders'.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.key.as_str()).chain(
            self.parts
                .iter()
                .map(|part| part.key.as_str())
                .filter(|key| *key != self.key),
        )
    }

    /// Every episode, in display order.
    pub fn episodes(&self) -> impl Iterator<Item = &Episode> {
        self.seasons
            .iter()
            .flat_map(|season| season.episodes.iter())
    }

    pub fn episode_count(&self) -> usize {
        self.seasons
            .iter()
            .map(|season| season.episodes.len())
            .sum()
    }

    /// What most of its files' names say about their quality — see
    /// [`naming::quality`]. A fact holds when more than half the files state
    /// it, so one 720p special does not mark a 1080p show down.
    pub fn quality(&self) -> naming::Quality {
        self.quality_by(|node| naming::quality(&node.name))
    }

    /// [`Title::quality`], with each file's own worked out by `of`.
    pub fn quality_by(&self, of: impl Fn(&CatalogNode) -> naming::Quality) -> naming::Quality {
        let stated: Vec<naming::Quality> =
            self.episodes().map(|episode| of(&episode.node)).collect();
        let most = |holds: &dyn Fn(&naming::Quality) -> bool| {
            stated.iter().filter(|quality| holds(quality)).count() * 2 > stated.len()
        };
        // The height most files have, if most have the same one.
        let mut heights: HashMap<u32, usize> = HashMap::new();
        for height in stated.iter().filter_map(|quality| quality.height) {
            *heights.entry(height).or_default() += 1;
        }
        let height = heights
            .into_iter()
            .find(|(_, files)| files * 2 > stated.len())
            .map(|(height, _)| height);
        naming::Quality {
            height,
            hdr: most(&|quality| quality.hdr),
            ten_bit: most(&|quality| quality.ten_bit),
            dual_audio: most(&|quality| quality.dual_audio),
        }
    }

    pub fn watched_count(&self) -> usize {
        self.episodes().filter(|e| e.is_watched()).count()
    }

    /// Whether the files themselves say this is episodic, rather than
    /// [`Title::kind`] having been inferred from how many of them there are.
    ///
    /// The difference matters to whoever is matching this against a provider: a
    /// folder of three unnumbered films is a `Series` here purely because it
    /// holds three files, and it must not be scored down against the film
    /// entries it is actually made of. Numbering is a statement; a file count
    /// is a guess.
    pub fn states_its_numbering(&self) -> bool {
        // Specials kept beside a film do not make it a series.
        let only_specials = self.seasons.iter().all(Season::is_specials);
        self.seasons
            .iter()
            .filter(|season| only_specials || !season.is_specials())
            .flat_map(|season| &season.episodes)
            .any(|episode| episode.node.parsed.is_episode() || episode.node.parsed.season.is_some())
    }

    /// The file to pull a poster thumbnail from: the first episode there is.
    /// Proton renders a thumbnail per file, so any of them is a frame of the
    /// right show; the first is the one most likely already cached.
    pub fn poster_node(&self) -> Option<&CatalogNode> {
        self.episodes().next().map(|episode| &episode.node)
    }

    /// The episode that is part-watched, most recently played first.
    pub fn resume(&self) -> Option<&Episode> {
        self.episodes()
            .filter(|episode| episode.resume_at().is_some())
            .max_by_key(|episode| episode.last_played())
    }

    /// What Continue watching offers for this title: the part-watched episode,
    /// or the one after the episode finished last.
    ///
    /// Read off whichever episode was touched last. Finishing an episode is
    /// the most ordinary moment to want the next, and a shelf that dropped the
    /// show right then was missing its point. An episode reset to the start —
    /// which is what leaving Continue watching does — says the viewer is done
    /// with it, so the title is left out. One opened for a few seconds says
    /// nothing either way and is passed over.
    pub fn continue_with(&self) -> Option<&Episode> {
        let latest = self
            .episodes()
            .filter(|episode| {
                episode.watch.is_some_and(|watch| {
                    watch.position_secs == 0.0
                        || watch.position_secs >= RESUME_FLOOR_SECS
                        || episode.is_watched()
                })
            })
            .max_by_key(|episode| episode.last_played())?;
        if latest.resume_at().is_some() {
            return Some(latest);
        }
        if !latest.is_watched() {
            return None;
        }
        let at = self.position_of(&latest.node.share_id, &latest.node.link_id)?;
        self.episodes()
            .skip(at + 1)
            .find(|episode| !episode.is_watched())
    }

    /// What a click on the poster should play: what Continue watching offers,
    /// else whatever is part-watched, else the first unwatched episode, else
    /// the first episode.
    pub fn next_up(&self) -> Option<&Episode> {
        self.continue_with()
            .or_else(|| self.resume())
            .or_else(|| self.episodes().find(|episode| !episode.is_watched()))
            .or_else(|| self.episodes().next())
    }

    /// Where a file sits in display order, if it is under this title at all.
    ///
    /// Identity is `(share_id, link_id)`, not the name: a title merged across
    /// two shares can hold two files called `E01.mkv`, and "play the next one"
    /// must not be able to jump between shares by accident.
    pub fn position_of(&self, share_id: &str, link_id: &str) -> Option<usize> {
        self.episodes().position(|episode| {
            episode.node.share_id == share_id && episode.node.link_id == link_id
        })
    }

    /// What comes after a file, in display order. `None` at the end of the
    /// title, and for a file that is not part of it.
    pub fn following(&self, share_id: &str, link_id: &str) -> Option<&Episode> {
        let position = self.position_of(share_id, link_id)?;
        self.episodes().nth(position + 1)
    }

    /// What comes before it.
    pub fn preceding(&self, share_id: &str, link_id: &str) -> Option<&Episode> {
        let position = self.position_of(share_id, link_id)?;
        self.episodes().nth(position.checked_sub(1)?)
    }

    /// When this title was last played at all.
    pub fn last_played(&self) -> i64 {
        self.episodes().map(Episode::last_played).max().unwrap_or(0)
    }
}

/// Every title the catalog holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
    pub titles: Vec<Title>,
}

impl Library {
    /// Group catalog rows into titles, joining in watch state keyed by
    /// `(share_id, link_id)`.
    ///
    /// Folder rows are ignored: a poster wall shows playable files, and the
    /// folder structure has already been consumed by the parser that produced
    /// these titles.
    pub fn build(nodes: Vec<CatalogNode>, watch: &HashMap<(String, String), WatchState>) -> Self {
        // Insertion-ordered grouping: key -> index into `titles`, so the output
        // is deterministic before it is sorted.
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut titles: Vec<Title> = Vec::new();

        for node in nodes {
            if node.is_folder {
                continue;
            }
            let key = title_key(&node.parsed.title);
            let position = match index.get(&key) {
                Some(position) => *position,
                None => {
                    titles.push(Title {
                        key: key.clone(),
                        name: node.parsed.title.clone(),
                        year: node.parsed.year,
                        // Provisional: settled once every file is in.
                        kind: TitleKind::Film,
                        seasons: Vec::new(),
                        share_ids: Vec::new(),
                        parts: Vec::new(),
                    });
                    index.insert(key, titles.len() - 1);
                    titles.len() - 1
                }
            };

            let title = &mut titles[position];
            if title.year.is_none() {
                title.year = node.parsed.year;
            }
            if !title.share_ids.contains(&node.share_id) {
                title.share_ids.push(node.share_id.clone());
            }

            let watch_state = watch
                .get(&(node.share_id.clone(), node.link_id.clone()))
                .copied();
            let season_number = node.parsed.season;
            let episode = Episode {
                node,
                watch: watch_state,
            };

            match title
                .seasons
                .iter_mut()
                .find(|season| season.number == season_number)
            {
                Some(season) => season.episodes.push(episode),
                None => title.seasons.push(Season {
                    number: season_number,
                    name: None,
                    episodes: vec![episode],
                }),
            }
        }

        for title in &mut titles {
            drop_copies(title);
            // A series' openings and endings, kept as files of their own for
            // its episodes to play from, are not episodes: listed, they sort
            // ahead of the first one, and "Play" starts an opening.
            if title.states_its_numbering() {
                for season in &mut title.seasons {
                    season
                        .episodes
                        .retain(|episode| !episode.node.parsed.is_credits());
                }
                title.seasons.retain(|season| !season.episodes.is_empty());
            }
            // A season number, an episode number or more than one file all mean
            // series. A lone unnumbered file is a film.
            let numbered = title.states_its_numbering();
            title.kind = if numbered || title.episode_count() > 1 {
                TitleKind::Series
            } else {
                TitleKind::Film
            };

            number_first_season(title);
            // Files without a season behind the seasons, and the specials last:
            // "Play" on a show nobody began starts with its first episode.
            title.seasons.sort_by_key(|season| {
                (season.is_specials(), season.number.is_none(), season.number)
            });
            for season in &mut title.seasons {
                sort_episodes(&mut season.episodes);
            }
        }

        titles.sort_by_key(|title| sort_name(&title.name));
        Self { titles }
    }

    pub fn is_empty(&self) -> bool {
        self.titles.is_empty()
    }

    /// Record a new watch state for one file in place. Returns whether the
    /// file is in the library.
    ///
    /// What a save during playback or a "mark watched" needs: rebuilding the
    /// whole library from the catalog for one changed row re-reads and re-sorts
    /// every file, and on a large share that is a visible pause.
    pub fn set_watch(&mut self, share_id: &str, link_id: &str, state: WatchState) -> bool {
        let episode = self
            .titles
            .iter_mut()
            .flat_map(|title| title.seasons.iter_mut())
            .flat_map(|season| season.episodes.iter_mut())
            .find(|episode| episode.node.share_id == share_id && episode.node.link_id == link_id);
        match episode {
            Some(episode) => {
                episode.watch = Some(state);
                true
            }
            None => false,
        }
    }

    /// The title under `key`, or the one the folder of that key was joined
    /// into.
    pub fn get(&self, key: &str) -> Option<&Title> {
        self.titles
            .iter()
            .find(|title| title.key == key)
            .or_else(|| self.titles.iter().find(|title| title.has_part(key)))
    }

    /// Titles with something to go on with — see [`Title::continue_with`] —
    /// most recent first. The top row of the library.
    pub fn continue_watching(&self) -> Vec<&Title> {
        let mut titles: Vec<&Title> = self
            .titles
            .iter()
            .filter(|title| title.continue_with().is_some())
            .collect();
        titles.sort_by_key(|title| std::cmp::Reverse(title.last_played()));
        titles
    }

    /// Every episode that has been started or finished, most recently
    /// touched first. The history page.
    ///
    /// An episode marked unwatched keeps a row with position zero, which is
    /// "never played" for every purpose here, so it is left out.
    pub fn history(&self) -> Vec<(&Title, &Episode)> {
        let mut played: Vec<(&Title, &Episode)> = self
            .titles
            .iter()
            .flat_map(|title| title.episodes().map(move |episode| (title, episode)))
            .filter(|(_, episode)| {
                episode
                    .watch
                    .is_some_and(|watch| watch.watched || watch.position_secs > 0.0)
            })
            .collect();
        played.sort_by_key(|(_, episode)| std::cmp::Reverse(episode.last_played()));
        played
    }

    /// When each title last gained a file, Unix seconds — the newest
    /// [`crate::catalog::Catalog::first_seen`] among its episodes. `0` for a
    /// title whose files were all there before that was recorded.
    pub fn added_at(&self, first_seen: &HashMap<(String, String), i64>) -> HashMap<String, i64> {
        self.titles
            .iter()
            .map(|title| {
                let newest = title
                    .episodes()
                    .filter_map(|episode| {
                        first_seen
                            .get(&(episode.node.share_id.clone(), episode.node.link_id.clone()))
                    })
                    .copied()
                    .max()
                    .unwrap_or(0);
                (title.key.clone(), newest)
            })
            .collect()
    }

    /// Substring match over the display name and every filename under it, so
    /// searching for a release group or an episode name finds its title.
    pub fn search(&self, query: &str) -> Vec<&Title> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return self.titles.iter().collect();
        }
        self.titles
            .iter()
            .filter(|title| {
                title.name.to_lowercase().contains(&needle)
                    || title
                        .episodes()
                        .any(|episode| episode.node.name.to_lowercase().contains(&needle))
            })
            .collect()
    }
}

/// Put the files of a season in the order they are watched in.
pub(crate) fn sort_episodes(episodes: &mut [Episode]) {
    episodes.sort_by(|left, right| {
        place(left)
            .cmp(&place(right))
            .then_with(|| left.node.name.cmp(&right.node.name))
    });
}

/// Where a file goes in its season: by its number, `10.5` after 10, and what
/// has no number after all that do. A film or a special kept in the folder of its
/// show is not what comes before the first episode, and "Play" must not start it.
fn place(episode: &Episode) -> (bool, Option<u32>, bool) {
    let node = &episode.node;
    let half = match node.parsed.episode {
        Some(_) => None,
        None => half_episode(&node.name),
    };
    let number = node.parsed.episode.or(half);
    (number.is_none(), number, half.is_some())
}

/// The 10 of `Show - 10.5 [1080p].mkv`: a recap or an extra, released between
/// two episodes.
fn half_episode(name: &str) -> Option<u32> {
    name.match_indices(".5").find_map(|(at, _)| {
        if name[at + 2..].starts_with(|next: char| next.is_alphanumeric()) {
            return None;
        }
        let before = &name[..at];
        let digits = before.trim_end_matches(|c: char| c.is_ascii_digit());
        // `v1.5` and `2.0.5` are versions.
        if digits.ends_with(['.', 'v']) {
            return None;
        }
        before[digits.len()..].parse().ok()
    })
}

/// Make the episodes that state no season the first one, where the title has
/// later seasons and no first.
///
/// Releases number a second season `S02E01` and the first plain `01`. Left
/// without a number, the first season is listed behind all others like a pile
/// of specials. Files without an episode number stay in that pile.
fn number_first_season(title: &mut Title) {
    let numbers = || title.seasons.iter().filter_map(|season| season.number);
    if numbers().any(|number| number == 1) || !numbers().any(|number| number > 1) {
        return;
    }
    let Some(at) = title.seasons.iter().position(|season| {
        let mut episodes = season.episodes.iter();
        season.number.is_none() && episodes.any(|episode| episode.node.parsed.episode == Some(1))
    }) else {
        return;
    };
    let pile = std::mem::take(&mut title.seasons[at].episodes);
    let (mut first, rest): (Vec<Episode>, Vec<Episode>) = pile
        .into_iter()
        .partition(|episode| episode.node.parsed.is_episode());
    for episode in &mut first {
        episode.node.parsed.season = Some(1);
    }
    title.seasons[at].episodes = rest;
    title.seasons.retain(|season| !season.episodes.is_empty());
    title.seasons.push(Season {
        number: Some(1),
        name: None,
        episodes: first,
    });
}

/// Keep one of each file a title holds more than once.
///
/// A file copied into a second folder (a backup, a "to watch" pick) is one
/// episode, not two: same name, same size. Listed twice, it doubles the
/// season and "Play next" walks through it again. The copy kept is the one
/// played last; failing that, the one whose folder holds more of the title,
/// which is where an ordered-chapters episode finds its opening and ending.
fn drop_copies(title: &mut Title) {
    let mut per_folder: HashMap<(&str, Option<&str>), usize> = HashMap::new();
    for episode in title.episodes() {
        let node = &episode.node;
        *per_folder
            .entry((node.share_id.as_str(), node.parent_link_id.as_deref()))
            .or_default() += 1;
    }
    let rank = |episode: &Episode| {
        let node = &episode.node;
        let folder = per_folder[&(node.share_id.as_str(), node.parent_link_id.as_deref())];
        (episode.last_played(), folder)
    };

    let mut keep: HashMap<(&str, i64), (usize, usize)> = HashMap::new();
    for (season_index, season) in title.seasons.iter().enumerate() {
        for (episode_index, episode) in season.episodes.iter().enumerate() {
            let Some(size) = episode.node.size else {
                continue;
            };
            let slot = keep
                .entry((episode.node.name.as_str(), size))
                .or_insert((season_index, episode_index));
            let held = &title.seasons[slot.0].episodes[slot.1];
            if rank(episode) > rank(held) {
                *slot = (season_index, episode_index);
            }
        }
    }

    let mut dropped: Vec<Vec<bool>> = title
        .seasons
        .iter()
        .map(|season| vec![false; season.episodes.len()])
        .collect();
    for (season_index, season) in title.seasons.iter().enumerate() {
        for (episode_index, episode) in season.episodes.iter().enumerate() {
            let Some(size) = episode.node.size else {
                continue;
            };
            if keep[&(episode.node.name.as_str(), size)] != (season_index, episode_index) {
                dropped[season_index][episode_index] = true;
            }
        }
    }
    for (season, dropped) in title.seasons.iter_mut().zip(dropped) {
        let mut flags = dropped.into_iter();
        season.episodes.retain(|_| !flags.next().unwrap_or(false));
    }
    title.seasons.retain(|season| !season.episodes.is_empty());
}

/// The grouping key: case- and punctuation-insensitive, so `Fullmetal
/// Alchemist: Brotherhood` and `Fullmetal Alchemist Brotherhood` are one title.
///
/// An apostrophe is the one punctuation mark that closes up rather than
/// separating: `Heaven's Feel` keys as `heavens feel`, which is what a folder
/// that had to give its apostrophe up to the filesystem is called. Splitting it
/// into `heaven s feel` instead files the two apart and, worse, costs the
/// matcher a real match on the difference.
pub fn title_key(title: &str) -> String {
    let mut key = String::with_capacity(title.len());
    let mut pending_space = false;
    for character in title.chars() {
        if matches!(character, '\'' | '\u{2019}' | '\u{02bc}') {
            continue;
        }
        if character.is_alphanumeric() {
            if pending_space && !key.is_empty() {
                key.push(' ');
            }
            pending_space = false;
            key.extend(character.to_lowercase());
        } else {
            pending_space = true;
        }
    }
    key
}

/// Sort key for the shelf: case-insensitive, and a leading article ignored, so
/// `The Expanse` files under E where a viewer looks for it.
pub fn sort_name(name: &str) -> String {
    let lower = name.to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article) {
            return rest.to_string();
        }
    }
    lower
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::naming::ParsedName;

    fn node(
        share: &str,
        link: &str,
        name: &str,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> CatalogNode {
        CatalogNode {
            share_id: share.into(),
            link_id: link.into(),
            volume_id: "vol".into(),
            parent_link_id: None,
            name: name.into(),
            is_folder: false,
            media_type: Some("video/x-matroska".into()),
            size: Some(1024),
            active_revision_id: Some("rev".into()),
            parsed: ParsedName {
                title: name.split(" - ").next().unwrap_or(name).to_string(),
                season,
                episode,
                year: None,
                episode_title: None,
            },
        }
    }

    /// An unnumbered file in the series' folder, as the catalog leaves it:
    /// the folder's title, and the rest of the name as the file's own.
    fn extra(share: &str, link: &str, title: &str, rest: &str) -> CatalogNode {
        let mut node = node(share, link, &format!("{title} - {rest}.mkv"), None, None);
        node.parsed.episode_title = Some(rest.into());
        node
    }

    /// An ordered-chapters release keeps its openings and endings beside the
    /// episodes. Listed, they sorted ahead of episode one, and "Play" started
    /// an opening.
    #[test]
    fn a_series_openings_and_endings_are_not_listed_as_episodes() {
        let library = Library::build(
            vec![
                extra("s", "op", "InuYasha", "OP"),
                extra("s", "ed2", "InuYasha", "ED2"),
                node("s", "e1", "InuYasha - 001.mkv", None, Some(1)),
                node("s", "e2", "InuYasha - 002.mkv", None, Some(2)),
                extra("s", "movie", "InuYasha", "Special"),
            ],
            &HashMap::new(),
        );
        let title = &library.titles[0];
        let links: Vec<_> = title.episodes().map(|e| e.node.link_id.as_str()).collect();
        assert_eq!(links, ["e1", "e2", "movie"]);
    }

    #[test]
    fn a_season_says_how_much_of_it_is_seen() {
        let state = |position_secs, watched| WatchState {
            position_secs,
            duration_secs: Some(1_000.0),
            watched,
            updated_at: 1,
        };
        let progress = |states: &[(&str, WatchState)]| {
            let nodes = ["a", "b"].iter().zip(1..).map(|(link, episode)| {
                let name = format!("Show - {episode}.mkv");
                node("s", link, &name, Some(1), Some(episode))
            });
            let watch = states
                .iter()
                .map(|(link, state)| (("s".to_owned(), (*link).to_owned()), *state))
                .collect();
            Library::build(nodes.collect(), &watch).titles[0].seasons[0].progress()
        };
        assert_eq!(progress(&[]), None);
        assert_eq!(progress(&[("a", state(1_000.0, true))]), Some(0.5));
        assert_eq!(
            progress(&[("a", state(1_000.0, true)), ("b", state(500.0, false))]),
            Some(0.75)
        );
        assert_eq!(
            progress(&[("a", state(1_000.0, true)), ("b", state(1_000.0, true))]),
            Some(1.0)
        );
    }

    fn in_folder(mut node: CatalogNode, folder: &str) -> CatalogNode {
        node.parent_link_id = Some(folder.into());
        node
    }

    #[test]
    fn a_file_copied_into_a_second_folder_is_listed_once() {
        let library = Library::build(
            vec![
                in_folder(
                    node("s", "copy1", "InuYasha - 001.mkv", None, Some(1)),
                    "picks",
                ),
                in_folder(
                    node("s", "e1", "InuYasha - 001.mkv", None, Some(1)),
                    "series",
                ),
                in_folder(
                    node("s", "e2", "InuYasha - 002.mkv", None, Some(2)),
                    "series",
                ),
                in_folder(
                    node("s", "e3", "InuYasha - 003.mkv", None, Some(3)),
                    "series",
                ),
            ],
            &HashMap::new(),
        );
        let links: Vec<_> = library.titles[0]
            .episodes()
            .map(|e| e.node.link_id.as_str())
            .collect();
        assert_eq!(links, ["e1", "e2", "e3"]);
    }

    #[test]
    fn of_two_copies_the_one_played_is_kept() {
        let watch = HashMap::from([(
            ("s".to_string(), "copy1".to_string()),
            WatchState {
                position_secs: 300.0,
                duration_secs: Some(1400.0),
                watched: false,
                updated_at: 5,
            },
        )]);
        let library = Library::build(
            vec![
                in_folder(node("s", "e1", "Show - 01.mkv", None, Some(1)), "series"),
                in_folder(node("s", "e2", "Show - 02.mkv", None, Some(2)), "series"),
                in_folder(node("s", "copy1", "Show - 01.mkv", None, Some(1)), "picks"),
            ],
            &watch,
        );
        let links: Vec<_> = library.titles[0]
            .episodes()
            .map(|e| e.node.link_id.as_str())
            .collect();
        assert_eq!(links, ["copy1", "e2"]);
    }

    #[test]
    fn files_of_one_name_but_different_sizes_are_both_kept() {
        let mut other = node("s", "b", "Show - 01.mkv", None, Some(1));
        other.size = Some(2048);
        let library = Library::build(
            vec![node("s", "a", "Show - 01.mkv", None, Some(1)), other],
            &HashMap::new(),
        );
        assert_eq!(library.titles[0].episode_count(), 2);
    }

    #[test]
    fn a_folder_of_nothing_but_openings_still_shows_them() {
        let library = Library::build(
            vec![
                extra("s", "op", "Show", "NCOP1"),
                extra("s", "ed", "Show", "NCED1"),
            ],
            &HashMap::new(),
        );
        assert_eq!(library.titles[0].episode_count(), 2);
    }

    #[test]
    fn the_next_episode_is_the_next_one_in_display_order_across_seasons() {
        let library = Library::build(
            vec![
                node("s1", "a", "Show - S01E01.mkv", Some(1), Some(1)),
                node("s1", "b", "Show - S01E02.mkv", Some(1), Some(2)),
                node("s1", "c", "Show - S02E01.mkv", Some(2), Some(1)),
            ],
            &HashMap::new(),
        );
        let title = &library.titles[0];

        assert_eq!(
            title.following("s1", "a").map(|e| e.node.link_id.clone()),
            Some("b".to_string())
        );
        // Autoplay has to walk off the end of a season into the next one, or it
        // stops two thirds of the way through a series for no reason a viewer
        // can see.
        assert_eq!(
            title.following("s1", "b").map(|e| e.node.link_id.clone()),
            Some("c".to_string())
        );
        assert_eq!(title.following("s1", "c"), None);

        assert_eq!(
            title.preceding("s1", "c").map(|e| e.node.link_id.clone()),
            Some("b".to_string())
        );
        assert_eq!(title.preceding("s1", "a"), None);
    }

    /// One odd file out — a 720p special, a release with no dub — does not
    /// change what the title as a whole is said to be.
    #[test]
    fn a_title_states_the_quality_most_of_its_files_have() {
        let library = Library::build(
            vec![
                node(
                    "s1",
                    "a",
                    "Show - S01E01 [1080p][Dual-Audio].mkv",
                    Some(1),
                    Some(1),
                ),
                node(
                    "s1",
                    "b",
                    "Show - S01E02 [1080p][Dual-Audio].mkv",
                    Some(1),
                    Some(2),
                ),
                node("s1", "c", "Show - S01E03 [720p].mkv", Some(1), Some(3)),
            ],
            &HashMap::new(),
        );
        assert_eq!(
            library.titles[0].quality().badges(),
            ["1080p", "Dual audio"]
        );
    }

    #[test]
    fn a_file_from_another_share_is_not_this_titles_neighbour() {
        let library = Library::build(
            vec![
                node("s1", "a", "Show - S01E01.mkv", Some(1), Some(1)),
                node("s1", "b", "Show - S01E02.mkv", Some(1), Some(2)),
            ],
            &HashMap::new(),
        );
        let title = &library.titles[0];
        // Same link id, different share: two shares of the same series really
        // do collide on names, and "next" must not cross over on a false match.
        assert_eq!(title.position_of("other", "a"), None);
        assert_eq!(title.following("other", "a"), None);
    }

    fn watch(position: f64, duration: f64, watched: bool, at: i64) -> WatchState {
        WatchState {
            position_secs: position,
            duration_secs: Some(duration),
            watched,
            updated_at: at,
        }
    }

    #[test]
    fn history_is_every_played_episode_newest_first_across_titles() {
        let watch_state = HashMap::from([
            (
                ("s".to_string(), "a".to_string()),
                watch(600.0, 1400.0, false, 10),
            ),
            (
                ("s".to_string(), "c".to_string()),
                watch(1400.0, 1400.0, true, 30),
            ),
            // Marked unwatched again: a row at zero, which is not a play.
            (
                ("s".to_string(), "b".to_string()),
                watch(0.0, 1400.0, false, 40),
            ),
        ]);
        let library = Library::build(
            vec![
                node("s", "a", "Show - S01E01", Some(1), Some(1)),
                node("s", "b", "Show - S01E02", Some(1), Some(2)),
                node("s", "c", "Film", None, None),
                node("s", "d", "Other - S01E01", Some(1), Some(1)),
            ],
            &watch_state,
        );

        let order: Vec<&str> = library
            .history()
            .iter()
            .map(|(_, episode)| episode.node.link_id.as_str())
            .collect();
        assert_eq!(order, ["c", "a"]);
    }

    /// A film or a special in the folder of its show came before the first
    /// episode, and "Play" started it.
    #[test]
    fn files_without_a_number_come_after_the_episodes() {
        let library = Library::build(
            vec![
                node("s", "film", "Harbor - Movie 01 - High Tide.mkv", None, None),
                node("s", "recap", "Harbor - 1.5 [1080p].mkv", None, None),
                node("s", "two", "Harbor - 02.mkv", None, Some(2)),
                node("s", "one", "Harbor - 01.mkv", None, Some(1)),
                node("s", "zero", "Harbor - 00.mkv", None, Some(0)),
            ],
            &HashMap::new(),
        );
        let title = &library.titles[0];
        let order: Vec<&str> = title
            .episodes()
            .map(|episode| episode.node.link_id.as_str())
            .collect();
        assert_eq!(order, ["zero", "one", "recap", "two", "film"]);
    }

    #[test]
    fn only_a_half_number_is_a_half_episode() {
        assert_eq!(half_episode("Show - 10.5 [BD 1080p].mkv"), Some(10));
        assert_eq!(half_episode("Show_-_ONA6.5_(10bit).mkv"), Some(6));
        for name in [
            "Show v1.5.mkv",
            "Show.5.1.mkv",
            "Show 2.50.mkv",
            "Show 2.0.5.mkv",
            "a.5",
        ] {
            assert_eq!(half_episode(name), None, "{name}");
        }
    }

    #[test]
    fn groups_episodes_into_seasons() {
        let nodes = vec![
            node("s", "1", "Frieren - S01E02", Some(1), Some(2)),
            node("s", "2", "Frieren - S01E01", Some(1), Some(1)),
            node("s", "3", "Frieren - S02E01", Some(2), Some(1)),
        ];
        let library = Library::build(nodes, &HashMap::new());

        assert_eq!(library.titles.len(), 1);
        let title = &library.titles[0];
        assert_eq!(title.kind, TitleKind::Series);
        assert_eq!(title.seasons.len(), 2);
        assert_eq!(title.seasons[0].number, Some(1));
        // Sorted by episode number, not by insertion order.
        assert_eq!(title.seasons[0].episodes[0].node.link_id, "2");
        assert_eq!(title.episode_count(), 3);
    }

    #[test]
    fn a_row_detail_never_repeats_the_numbering() {
        let mut file = node("s", "1", "Show - S01E01", Some(1), Some(1));
        file.name = "[Group] Show - 01 (1080p).mkv".into();
        let library = Library::build(vec![file], &HashMap::new());
        let episode = &library.titles[0].seasons[0].episodes[0];

        // No episode name in the filename: the row shows the filename, while
        // the card — which has no numbering column — shows the numbering.
        assert_eq!(episode.detail(), "[Group] Show - 01 (1080p).mkv");
        assert_eq!(episode.label(), "S01E01");
    }

    #[test]
    fn a_stated_episode_name_wins_on_both() {
        let mut file = node("s", "1", "Show - S01E01", Some(1), Some(1));
        file.parsed.episode_title = Some("Mother and Children".into());
        let library = Library::build(vec![file], &HashMap::new());
        let episode = &library.titles[0].seasons[0].episodes[0];

        assert_eq!(episode.detail(), "Mother and Children");
        assert_eq!(episode.label(), "Mother and Children");
    }

    #[test]
    fn unnumbered_seasons_sort_last() {
        let nodes = vec![
            node("s", "1", "Show - OVA", None, None),
            node("s", "2", "Show - S01E01", Some(1), Some(1)),
        ];
        let library = Library::build(nodes, &HashMap::new());
        let seasons = &library.titles[0].seasons;
        assert_eq!(seasons[0].number, Some(1));
        assert_eq!(seasons[1].number, None);
        assert_eq!(seasons[1].label(), "Episodes");
    }

    #[test]
    fn a_first_season_without_a_number_comes_before_the_second() {
        let nodes = vec![
            node("s", "1", "Show - S02E01", Some(2), Some(1)),
            node("s", "2", "Show - S03E01", Some(3), Some(1)),
            node("s", "3", "Show - 01", None, Some(1)),
            node("s", "4", "Show - 02", None, Some(2)),
            node("s", "5", "Show - OVA", None, None),
        ];
        let library = Library::build(nodes, &HashMap::new());
        let seasons = &library.titles[0].seasons;
        let numbers: Vec<_> = seasons.iter().map(|season| season.number).collect();
        assert_eq!(numbers, [Some(1), Some(2), Some(3), None]);
        assert_eq!(seasons[0].episodes.len(), 2);
        assert_eq!(
            seasons[0].episodes[0].numbering().as_deref(),
            Some("S01E01")
        );
        assert_eq!(seasons[3].episodes[0].node.link_id, "5");
    }

    #[test]
    fn episodes_without_a_season_stay_apart_from_a_first_season() {
        let nodes = vec![
            node("s", "1", "Show - S01E01", Some(1), Some(1)),
            node("s", "2", "Show - S02E01", Some(2), Some(1)),
            node("s", "3", "Show - 01", None, Some(1)),
        ];
        let library = Library::build(nodes, &HashMap::new());
        let seasons = &library.titles[0].seasons;
        let numbers: Vec<_> = seasons.iter().map(|season| season.number).collect();
        assert_eq!(numbers, [Some(1), Some(2), None]);
    }

    #[test]
    fn specials_are_listed_last_and_make_no_series_of_a_film() {
        let nodes = vec![
            node("s", "1", "Show - 01", None, Some(1)),
            node("s", "2", "Show - Special", Some(0), None),
        ];
        let library = Library::build(nodes, &HashMap::new());
        let seasons = &library.titles[0].seasons;
        let labels: Vec<_> = seasons.iter().map(Season::label).collect();
        assert_eq!(labels, ["Episodes", "Specials"]);

        let nodes = vec![
            node("s", "1", "Film", None, None),
            node("s", "2", "Film - Menu", Some(0), None),
        ];
        let library = Library::build(nodes, &HashMap::new());
        assert!(!library.titles[0].states_its_numbering());
    }

    #[test]
    fn a_lone_unnumbered_file_is_a_film() {
        let nodes = vec![node("s", "1", "Spirited Away", None, None)];
        let library = Library::build(nodes, &HashMap::new());
        assert_eq!(library.titles[0].kind, TitleKind::Film);
    }

    #[test]
    fn titles_merge_across_shares() {
        let nodes = vec![
            node("a", "1", "Frieren - S01E01", Some(1), Some(1)),
            node("b", "2", "frieren! - S01E02", Some(1), Some(2)),
        ];
        let library = Library::build(nodes, &HashMap::new());
        assert_eq!(library.titles.len(), 1);
        assert_eq!(library.titles[0].share_ids, vec!["a", "b"]);
    }

    #[test]
    fn next_up_prefers_a_resume_over_an_unwatched_episode() {
        let nodes = vec![
            node("s", "1", "Show - S01E01", Some(1), Some(1)),
            node("s", "2", "Show - S01E02", Some(1), Some(2)),
            node("s", "3", "Show - S01E03", Some(1), Some(3)),
        ];
        let mut states = HashMap::new();
        // Episode 1 finished, episode 2 half-watched.
        states.insert(("s".into(), "1".into()), watch(1400.0, 1440.0, false, 10));
        states.insert(("s".into(), "2".into()), watch(700.0, 1440.0, false, 20));

        let library = Library::build(nodes, &states);
        let title = &library.titles[0];

        assert_eq!(title.watched_count(), 1);
        assert_eq!(title.next_up().unwrap().node.link_id, "2");
        assert_eq!(title.resume().unwrap().resume_at(), Some(700.0));
        assert_eq!(library.continue_watching().len(), 1);
    }

    fn three_episodes() -> Vec<CatalogNode> {
        vec![
            node("s", "1", "Show - S01E01", Some(1), Some(1)),
            node("s", "2", "Show - S01E02", Some(1), Some(2)),
            node("s", "3", "Show - S01E03", Some(1), Some(3)),
        ]
    }

    #[test]
    fn a_finished_episode_puts_the_next_one_in_continue_watching() {
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(1440.0, 1440.0, true, 10));
        let library = Library::build(three_episodes(), &states);
        let next = library.titles[0].continue_with().unwrap();
        assert_eq!(next.node.link_id, "2");
        assert_eq!(next.resume_at(), None);
        assert_eq!(library.continue_watching().len(), 1);
    }

    #[test]
    fn a_finished_last_episode_leaves_continue_watching() {
        let mut states = HashMap::new();
        for link in ["1", "2", "3"] {
            states.insert(("s".into(), link.into()), watch(1440.0, 1440.0, true, 10));
        }
        let library = Library::build(three_episodes(), &states);
        assert!(library.continue_watching().is_empty());
    }

    /// Leaving Continue watching resets the episode to the start. Offering the
    /// one after the last finished episode instead would bring the title
    /// straight back.
    #[test]
    fn an_episode_reset_to_the_start_keeps_its_title_out_of_continue_watching() {
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(1440.0, 1440.0, true, 10));
        states.insert(("s".into(), "2".into()), watch(0.0, 1440.0, false, 20));
        let library = Library::build(three_episodes(), &states);
        assert!(library.continue_watching().is_empty());
    }

    #[test]
    fn a_few_seconds_of_the_next_episode_do_not_hide_the_one_part_watched() {
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(700.0, 1440.0, false, 10));
        states.insert(("s".into(), "2".into()), watch(4.0, 1440.0, false, 20));
        let library = Library::build(three_episodes(), &states);
        assert_eq!(library.titles[0].continue_with().unwrap().node.link_id, "1");
    }

    #[test]
    fn the_episode_after_the_finished_one_is_offered_past_an_older_unwatched_one() {
        let mut states = HashMap::new();
        states.insert(("s".into(), "2".into()), watch(1440.0, 1440.0, true, 10));
        let library = Library::build(three_episodes(), &states);
        assert_eq!(library.titles[0].continue_with().unwrap().node.link_id, "3");
    }

    #[test]
    fn a_watch_state_set_in_place_matches_a_rebuild() {
        let nodes = vec![
            node("s", "1", "Show - S01E01", Some(1), Some(1)),
            node("s", "2", "Show - S01E02", Some(1), Some(2)),
        ];
        let mut states = HashMap::new();
        let mut library = Library::build(nodes.clone(), &states);
        let state = watch(700.0, 1440.0, false, 20);
        assert!(library.set_watch("s", "2", state));
        states.insert(("s".into(), "2".into()), state);
        assert_eq!(library, Library::build(nodes, &states));
        assert!(!library.set_watch("s", "9", state));
    }

    #[test]
    fn next_up_falls_through_to_the_first_unwatched() {
        let nodes = vec![
            node("s", "1", "Show - S01E01", Some(1), Some(1)),
            node("s", "2", "Show - S01E02", Some(1), Some(2)),
        ];
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(1440.0, 1440.0, true, 10));
        let library = Library::build(nodes, &states);
        assert_eq!(library.titles[0].next_up().unwrap().node.link_id, "2");
    }

    #[test]
    fn a_barely_started_file_starts_over() {
        let nodes = vec![node("s", "1", "Show - S01E01", Some(1), Some(1))];
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(4.0, 1440.0, false, 10));
        let library = Library::build(nodes, &states);
        let episode = &library.titles[0].seasons[0].episodes[0];
        assert_eq!(episode.resume_at(), None);
        assert!(library.continue_watching().is_empty());
    }

    #[test]
    fn a_nearly_finished_file_counts_as_watched() {
        let nodes = vec![node("s", "1", "Show - S01E01", Some(1), Some(1))];
        let mut states = HashMap::new();
        states.insert(("s".into(), "1".into()), watch(1400.0, 1440.0, false, 10));
        let library = Library::build(nodes, &states);
        assert!(library.titles[0].seasons[0].episodes[0].is_watched());
    }

    #[test]
    fn search_matches_filenames_as_well_as_titles() {
        let mut first = node("s", "1", "Frieren - S01E01", Some(1), Some(1));
        first.name = "[SubsPlease] Frieren - 01 (1080p).mkv".into();
        let library = Library::build(vec![first], &HashMap::new());

        assert_eq!(library.search("subsplease").len(), 1);
        assert_eq!(library.search("frieren").len(), 1);
        assert_eq!(library.search("bebop").len(), 0);
        assert_eq!(library.search("  ").len(), 1);
    }

    #[test]
    fn sorting_ignores_a_leading_article() {
        let nodes = vec![
            node("s", "1", "Zoo", None, Some(1)),
            node("s", "2", "The Expanse", None, Some(1)),
            node("s", "3", "Akira", None, Some(1)),
        ];
        let library = Library::build(nodes, &HashMap::new());
        let names: Vec<&str> = library.titles.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["Akira", "The Expanse", "Zoo"]);
    }

    #[test]
    fn title_key_ignores_punctuation_and_case() {
        assert_eq!(
            title_key("Fullmetal Alchemist: Brotherhood"),
            title_key("fullmetal alchemist brotherhood")
        );
        assert_eq!(title_key("K-On!!"), "k on");
    }

    /// An apostrophe closes up rather than separating, and a name written to
    /// disk has usually lost it — the two have to key alike, or a folder called
    /// `Heavens Feel` is a different title to the one the provider has.
    #[test]
    fn an_apostrophe_keys_the_same_as_its_absence() {
        assert_eq!(title_key("Heaven's Feel"), "heavens feel");
        assert_eq!(title_key("Heaven\u{2019}s Feel"), title_key("Heavens Feel"));
        assert_eq!(title_key("Devils' Line"), title_key("Devils Line"));
    }

    #[test]
    fn folders_are_not_episodes() {
        let mut folder = node("s", "1", "Show", None, None);
        folder.is_folder = true;
        let library = Library::build(vec![folder], &HashMap::new());
        assert!(library.is_empty());
    }
}
