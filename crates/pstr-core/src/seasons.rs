//! One show, however many folders its seasons are in.
//!
//! A share files a show by what its folders are called: `Mushishi` holds the
//! first season, `Mushishi Zoku Shou` the first half of the second, and
//! `Mushishi Zoku Shou 2` the rest. [`Library::build`] can only go by those
//! names, so each is a title of its own, and a viewer who opens the first one
//! finds most of the show missing. The provider knows better: AniList keeps
//! every season as an entry and says which entry continues which.
//!
//! [`join`] puts the folders of one show together as the seasons of one title.
//! It runs over what the catalog stored, after every read, and stores nothing:
//! matching still goes folder by folder, which is what lets a wrong match be
//! corrected and the show come out right again.
//!
//! Folders belong together when their entries are in one line of prequels and
//! sequels, all of them are series, and their names go on from one another.
//! The last is what keeps a sequel about somebody else — *Yashahime* after
//! *InuYasha* — a show of its own; it stays in the franchise. A folder whose
//! episodes would land on numbers that are taken is left alone.

use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::details::Known;
use crate::error::Result;
use crate::franchise::{DisjointSets, release_key};
use crate::library::{Library, Season, Title, TitleKind, TitlePart, sort_episodes, title_key};
use crate::metadata::{
    EpisodeGuide, EpisodeMetadata, MetadataRecord, ProviderId, SeasonArt, TitleMetadata,
};

/// The library as it is shown, with what is stored about it filed the same
/// way.
#[derive(Debug, Clone, Default)]
pub struct Joined {
    pub library: Library,
    /// A joined title's record is its first season's, speaking for all of
    /// them. The records of the other folders stay in here under their own
    /// keys, for the dialog that changes a folder's match.
    pub metadata: HashMap<String, MetadataRecord>,
    pub guides: HashMap<String, EpisodeGuide>,
    /// What the files say about themselves, already laid over `metadata`. A
    /// page asks it about single files.
    pub known: Known,
}

impl Joined {
    /// Fill what the providers left blank from what the files say. After the
    /// folders are joined: a file's word is no reason to join two.
    pub fn described_by(mut self, known: Known) -> Self {
        known.describe(&self.library.titles, &mut self.metadata);
        self.known = known;
        self
    }
}

/// [`join`] over what the catalog holds.
pub fn read(catalog: &Catalog) -> Result<Joined> {
    let library = Library::build(catalog.all_files()?, &catalog.all_watch_states()?);
    Ok(join(
        library,
        catalog.all_metadata()?,
        catalog.all_episode_metadata()?,
    )
    .described_by(catalog.known_details()?))
}

/// Put the folders of each show together.
pub fn join(
    library: Library,
    mut metadata: HashMap<String, MetadataRecord>,
    mut guides: HashMap<String, EpisodeGuide>,
) -> Joined {
    let mut titles: Vec<Option<Title>> = library.titles.into_iter().map(Some).collect();
    let shows = {
        let all: Vec<&Title> = titles.iter().flatten().collect();
        shows(&all, &metadata)
    };
    for show in shows {
        let folders: Vec<&Title> = show
            .iter()
            .filter_map(|&index| titles[index].as_ref())
            .collect();
        let Some(plan) = Plan::of(&folders, &metadata) else {
            continue;
        };
        let taken: Vec<Title> = plan
            .members
            .iter()
            .filter_map(|&member| titles[show[member]].take())
            .collect();
        let (title, guide) = plan.carry_out(&taken, &guides);
        if let Some(record) = plan.record(&taken, &metadata) {
            metadata.insert(title.key.clone(), record);
        }
        if !guide.is_empty() {
            guides.insert(title.key.clone(), guide);
        }
        // The first folder's place: the list is sorted by name, and the name
        // is that folder's.
        titles[show[plan.members[0]]] = Some(title);
    }
    Joined {
        library: Library {
            titles: titles.into_iter().flatten().collect(),
        },
        metadata,
        guides,
        known: Known::default(),
    }
}

fn entry<'a>(
    title: &Title,
    metadata: &'a HashMap<String, MetadataRecord>,
) -> Option<&'a TitleMetadata> {
    metadata.get(&title.key)?.metadata.as_ref()
}

/// Which titles are one show, as indices in release order. Only shows of more
/// than one folder.
fn shows(titles: &[&Title], metadata: &HashMap<String, MetadataRecord>) -> Vec<Vec<usize>> {
    // Every title is asked, films included: a season can continue the last one
    // through a film that the share has too.
    let mut lines = DisjointSets::new(titles.len());
    let mut named: HashMap<(ProviderId, &str), usize> = HashMap::new();
    for (index, title) in titles.iter().enumerate() {
        let Some(found) = entry(title, metadata) else {
            continue;
        };
        let details = found.details.as_ref();
        let ids = std::iter::once(&found.remote_id)
            .chain(
                details
                    .into_iter()
                    .flat_map(|details| details.line.iter().chain(&details.chain)),
            )
            .filter(|id| !id.is_empty());
        for id in ids {
            match named.get(&(found.provider, id.as_str())) {
                Some(&other) => lines.union(index, other),
                None => {
                    named.insert((found.provider, id), index);
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..titles.len())
        .filter(|&index| is_season(titles[index], metadata))
        .collect();
    order.sort_by_cached_key(|&index| release_key(titles[index], metadata));

    let mut shows: Vec<(usize, Vec<usize>)> = Vec::new();
    for index in order {
        let line = lines.find(index);
        let show = shows.iter_mut().find(|(of, members)| {
            *of == line
                && members
                    .iter()
                    .any(|&member| goes_on(titles[member], titles[index], metadata))
        });
        match show {
            Some((_, members)) => members.push(index),
            None => shows.push((line, vec![index])),
        }
    }
    shows
        .into_iter()
        .map(|(_, members)| members)
        .filter(|members| members.len() > 1)
        .collect()
}

/// Whether a title is a season, or several, rather than a film or a special.
fn is_season(title: &Title, metadata: &HashMap<String, MetadataRecord>) -> bool {
    let Some(found) = entry(title, metadata) else {
        return false;
    };
    let format = found
        .details
        .as_ref()
        .and_then(|details| details.format.as_deref());
    title.kind == TitleKind::Series
        && found.kind == TitleKind::Series
        && matches!(format, None | Some("TV" | "TV_SHORT" | "ONA"))
        // Season 0 is where specials are filed.
        && title.seasons.iter().any(|season| season.number != Some(0))
}

/// Whether two entries are named as parts of one show: one name, without what
/// it says about the season, begins the other.
fn goes_on(one: &Title, other: &Title, metadata: &HashMap<String, MetadataRecord>) -> bool {
    let (Some(one), Some(other)) = (entry(one, metadata), entry(other, metadata)) else {
        return false;
    };
    if one.remote_id == other.remote_id {
        return true;
    }
    names(one).any(|one| {
        let one = show_name(one);
        names(other).any(|other| {
            let other = show_name(other);
            !one.is_empty()
                && !other.is_empty()
                && one.iter().zip(&other).all(|(left, right)| left == right)
        })
    })
}

/// The English and the romaji name.
fn names(found: &TitleMetadata) -> impl Iterator<Item = &str> {
    let romaji = found
        .details
        .as_ref()
        .and_then(|details| details.romaji.as_deref());
    std::iter::once(found.name.as_str()).chain(romaji)
}

/// A number as an entry's name writes it.
pub(crate) fn number(word: &str) -> Option<u32> {
    Some(match word {
        "one" => 1,
        "two" | "ii" => 2,
        "three" | "iii" => 3,
        "four" | "iv" => 4,
        "five" => 5,
        // Not `v` or `x`, which are words in names.
        "vi" => 6,
        "vii" => 7,
        "viii" => 8,
        "ix" => 9,
        _ => return word.parse().ok().filter(|number| (1..100).contains(number)),
    })
}

pub(crate) fn ordinal(word: &str) -> Option<u32> {
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    matches!(&word[digits.len()..], "st" | "nd" | "rd" | "th")
        .then(|| digits.parse().ok())
        .flatten()
}

/// Take a name apart: the words of the show's own name, and the season the
/// rest states.
pub(crate) fn read_name(name: &str) -> (Vec<String>, Option<u32>) {
    let words: Vec<String> = title_key(name).split(' ').map(str::to_owned).collect();
    let next = |at: usize| words.get(at + 1).map(String::as_str);
    let mut end = words.len();
    let mut season = None;
    for (at, word) in words.iter().enumerate().skip(1) {
        let stated = match word.as_str() {
            "season" => next(at).and_then(number),
            _ if next(at) == Some("season") => ordinal(word),
            _ => None,
        };
        let half = matches!(word.as_str(), "part" | "cour") && next(at).and_then(number).is_some();
        if stated.is_some() || half {
            season = stated;
            end = at;
            break;
        }
    }
    // `Overlord II`, `Shiguang Dailiren III Part One`.
    if season.is_none()
        && end > 1
        && words[end - 1]
            .bytes()
            .all(|byte| matches!(byte, b'i' | b'v' | b'x'))
        && let Some(stated) = number(&words[end - 1])
    {
        season = Some(stated);
        end -= 1;
    }
    (words[..end].to_vec(), season)
}

pub(crate) fn show_name(name: &str) -> Vec<String> {
    read_name(name).0
}

/// The season an entry's name states.
fn stated_season(found: &TitleMetadata) -> Option<u32> {
    names(found).find_map(|name| read_name(name).1)
}

/// What an entry's name adds to the show's: `Bridon Arc` of `Link Click:
/// Bridon Arc`. The whole name when it does not begin with the show's, `None`
/// when it adds nothing.
fn own_name(name: &str, show: &[String]) -> Option<String> {
    let show = show.join(" ");
    let rest = name
        .char_indices()
        .map(|(at, character)| at + character.len_utf8())
        .find(|&end| {
            title_key(&name[..end]) == show
                && !name[end..].starts_with(|c: char| c.is_alphanumeric())
        })
        .map_or(name, |end| &name[end..]);
    let rest = rest.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '(' | ')' | '!'));
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// One season of a joined title: which seasons of which folders are in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Slot {
    number: Option<u32>,
    name: Option<String>,
    /// Folder and season, as indices.
    from: Vec<(usize, usize)>,
}

/// How the folders of a show go together.
struct Plan {
    /// The folders that fit, as indices into the show, first season first.
    members: Vec<usize>,
    /// Slots name their folders by position in `members`.
    slots: Vec<Slot>,
}

impl Plan {
    /// `None` when no two of the folders fit together.
    fn of(folders: &[&Title], metadata: &HashMap<String, MetadataRecord>) -> Option<Self> {
        let stated: Vec<Option<u32>> = folders
            .iter()
            .map(|title| entry(title, metadata).and_then(stated_season))
            .collect();
        let mut slots: Vec<Slot> = Vec::new();
        let mut members: Vec<usize> = Vec::new();
        let mut unnumbered = Vec::new();
        for (index, title) in folders.iter().enumerate() {
            let as_filed: Vec<Option<u32>> =
                title.seasons.iter().map(|season| season.number).collect();
            // A folder of one season goes by the season its entry is, and by
            // the files' own number only where the entry does not say. Its
            // specials stay specials.
            let only = only_season(title);
            let as_listed = only.filter(|_| stated[index].is_some()).map(|only| {
                let mut numbers = as_filed.clone();
                numbers[only] = stated[index];
                numbers
            });
            let fitting = as_listed
                .into_iter()
                .chain([as_filed])
                .filter(|numbers| numbers.iter().any(|number| number.is_some_and(|it| it > 0)))
                .find(|numbers| fits(folders, &slots, index, numbers));
            match fitting {
                Some(numbers) => {
                    members.push(index);
                    for (at, number) in numbers.into_iter().enumerate() {
                        put(&mut slots, number, (index, at));
                    }
                }
                None if only.is_some() => unnumbered.push(index),
                None => {}
            }
        }

        // Neither the entry nor the files say which season these are, or what
        // they say is taken: the season after the ones that aired before, under
        // the entry's own name.
        let show = entry(folders[0], metadata)
            .map(|found| show_name(&found.name))
            .unwrap_or_default();
        for index in unnumbered {
            let before = slots
                .iter()
                .filter(|slot| slot.from.iter().any(|&(folder, _)| folder < index))
                .filter_map(|slot| slot.number)
                .max()
                .unwrap_or(0);
            let free = |number: Option<u32>| slots.iter().all(|slot| slot.number != number);
            let number = if free(Some(before + 1)) {
                Some(before + 1)
            } else if free(None) {
                None
            } else {
                continue;
            };
            let name =
                entry(folders[index], metadata).and_then(|found| own_name(&found.name, &show));
            for (at, season) in folders[index].seasons.iter().enumerate() {
                if season.is_specials() {
                    put(&mut slots, Some(0), (index, at));
                } else {
                    slots.push(Slot {
                        number,
                        name: name.clone(),
                        from: vec![(index, at)],
                    });
                }
            }
            members.push(index);
        }
        if members.len() < 2 {
            return None;
        }

        // In the order of their numbers; one without goes after what aired
        // before it. A pile of loose files that is no season stays last.
        let (mut sorted, loose): (Vec<Slot>, Vec<Slot>) =
            slots.into_iter().partition(|slot| slot.number.is_some());
        sorted.sort_by_key(|slot| slot.number);
        let specials = (sorted.first())
            .is_some_and(|slot| slot.number == Some(0))
            .then(|| sorted.remove(0));
        for slot in loose {
            let folder = slot.from[0].0;
            let at = if slot.name.is_some() {
                sorted
                    .iter()
                    .rposition(|other| other.from.iter().any(|&(earlier, _)| earlier < folder))
                    .map_or(0, |at| at + 1)
            } else {
                sorted.len()
            };
            sorted.insert(at, slot);
        }
        sorted.extend(specials);

        members.sort_unstable();
        for (folder, _) in sorted.iter_mut().flat_map(|slot| &mut slot.from) {
            *folder = members.iter().position(|member| member == folder)?;
        }
        Some(Self {
            members,
            slots: sorted,
        })
    }

    /// The title, and the guide that names its episodes as it numbers them.
    fn carry_out(
        &self,
        folders: &[Title],
        guides: &HashMap<String, EpisodeGuide>,
    ) -> (Title, EpisodeGuide) {
        let mut named: Vec<EpisodeMetadata> = Vec::new();
        let mut seasons = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let mut episodes = Vec::new();
            for &(folder, season) in &slot.from {
                let folder = &folders[folder];
                for mut episode in folder.seasons[season].episodes.iter().cloned() {
                    let parsed = &mut episode.node.parsed;
                    if let Some(number) = parsed.episode
                        && let Some(found) = guides
                            .get(&folder.key)
                            .and_then(|guide| guide.get(parsed.season, number))
                    {
                        named.push(EpisodeMetadata {
                            season: slot.number,
                            number,
                            // Counted from the folder's own first entry.
                            absolute: None,
                            entry_season: None,
                            ..found.clone()
                        });
                    }
                    parsed.season = slot.number;
                    episodes.push(episode);
                }
            }
            sort_episodes(&mut episodes);
            seasons.push(Season {
                number: slot.number,
                name: slot.name.clone(),
                episodes,
            });
        }

        let first = &folders[0];
        let mut share_ids: Vec<String> = Vec::new();
        for id in folders.iter().flat_map(|folder| &folder.share_ids) {
            if !share_ids.contains(id) {
                share_ids.push(id.clone());
            }
        }
        let title = Title {
            key: first.key.clone(),
            name: first.name.clone(),
            year: first.year,
            kind: TitleKind::Series,
            seasons,
            share_ids,
            parts: folders
                .iter()
                .map(|folder| TitlePart {
                    key: folder.key.clone(),
                    name: folder.name.clone(),
                })
                .collect(),
        };
        (title, EpisodeGuide::new(named))
    }

    /// The first season's record, with every season's art and the latest one's
    /// airing.
    fn record(
        &self,
        folders: &[Title],
        metadata: &HashMap<String, MetadataRecord>,
    ) -> Option<MetadataRecord> {
        let mut record = metadata.get(&folders[0].key)?.clone();
        let found = record.metadata.as_mut()?;
        let entries: Vec<&TitleMetadata> = folders
            .iter()
            .filter_map(|folder| entry(folder, metadata))
            .collect();
        // How many the first entry has says nothing about the show.
        found.episodes = None;
        for other in &entries {
            found.backdrop_url = found.backdrop_url.take().or(other.backdrop_url.clone());
            found.logo_url = found.logo_url.take().or(other.logo_url.clone());
        }
        let details = found.details.as_mut()?;
        details.seasons = self
            .slots
            .iter()
            .filter_map(|slot| {
                let &(folder, season) = slot.from.first()?;
                let number = folders[folder].seasons[season].number;
                let own = entry(&folders[folder], metadata)?;
                let art = own
                    .details
                    .as_ref()
                    .and_then(|details| details.season(number))
                    .cloned();
                let art = match art {
                    Some(art) => art,
                    // The first season's art is the title's.
                    None if folder == 0 => return None,
                    None => art_of(own),
                };
                Some(SeasonArt {
                    season: slot.number,
                    ..art
                })
            })
            .collect();
        for other in entries.iter().filter_map(|entry| entry.details.as_ref()) {
            extend(&mut details.related, &other.related);
            extend(&mut details.line, &other.line);
            extend(&mut details.chain, &other.chain);
            for relation in &other.relations {
                if !details.relations.contains(relation) {
                    details.relations.push(relation.clone());
                }
            }
        }
        if let Some(latest) = entries.last().and_then(|entry| entry.details.as_ref()) {
            details.status.clone_from(&latest.status);
            details.next_episode = latest.next_episode;
            details.next_airing_at = latest.next_airing_at;
        }
        Some(record)
    }
}

/// Whether a folder's seasons, numbered like this, keep out of the way of the
/// ones already placed: the second half of a season goes in with the first, two
/// first halves do not.
fn fits(folders: &[&Title], slots: &[Slot], folder: usize, numbers: &[Option<u32>]) -> bool {
    let episodes = |(folder, season): (usize, usize)| {
        folders[folder].seasons[season]
            .episodes
            .iter()
            .filter_map(|episode| episode.node.parsed.episode)
    };
    numbers.iter().enumerate().all(|(season, number)| {
        let Some(slot) = slots.iter().find(|slot| slot.number == *number) else {
            return true;
        };
        // Specials of two folders are one pile, whatever their numbers. Files
        // without a season are not a season that could go on.
        *number == Some(0)
            || number.is_some() && {
                let held: HashSet<u32> =
                    slot.from.iter().flat_map(|&from| episodes(from)).collect();
                episodes((folder, season)).all(|episode| !held.contains(&episode))
            }
    })
}

/// The one season of a folder that has nothing else but specials.
fn only_season(title: &Title) -> Option<usize> {
    let mut seasons = (title.seasons.iter().enumerate())
        .filter(|(_, season)| !season.is_specials())
        .map(|(at, _)| at);
    seasons.next().filter(|_| seasons.next().is_none())
}

fn put(slots: &mut Vec<Slot>, number: Option<u32>, from: (usize, usize)) {
    match slots.iter_mut().find(|slot| slot.number == number) {
        Some(slot) => slot.from.push(from),
        None => slots.push(Slot {
            number,
            name: None,
            from: vec![from],
        }),
    }
}

/// How a whole entry looks as a season.
fn art_of(found: &TitleMetadata) -> SeasonArt {
    SeasonArt {
        season: None,
        remote_id: found.remote_id.clone(),
        name: Some(found.name.clone()),
        poster_url: found.poster_url.clone(),
        banner_url: found
            .details
            .as_ref()
            .and_then(|details| details.banner_url.clone()),
        overview: found.overview.clone(),
        year: found.year,
    }
}

fn extend(ids: &mut Vec<String>, more: &[String]) {
    for id in more {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CatalogNode, WatchState};
    use crate::metadata::TitleDetails;
    use crate::naming::ParsedName;

    /// A folder: its name, its AniList entry, and the files in it.
    struct Folder {
        name: &'static str,
        id: &'static str,
        entry: &'static str,
        format: &'static str,
        aired: &'static str,
        line: &'static [&'static str],
        files: Vec<(Option<u32>, u32)>,
    }

    fn season(number: u32, episodes: std::ops::RangeInclusive<u32>) -> Vec<(Option<u32>, u32)> {
        episodes.map(|episode| (Some(number), episode)).collect()
    }

    fn loose(episodes: std::ops::RangeInclusive<u32>) -> Vec<(Option<u32>, u32)> {
        episodes.map(|episode| (None, episode)).collect()
    }

    fn joined(folders: &[Folder]) -> Joined {
        let mut nodes = Vec::new();
        let mut metadata = HashMap::new();
        let mut guides = HashMap::new();
        for folder in folders {
            let key = title_key(folder.name);
            for &(season, episode) in &folder.files {
                nodes.push(CatalogNode {
                    share_id: "share".into(),
                    link_id: format!("{key} {season:?} {episode}"),
                    volume_id: "volume".into(),
                    parent_link_id: None,
                    name: format!("{} {season:?} {episode}.mkv", folder.name),
                    is_folder: false,
                    media_type: Some("video/x-matroska".into()),
                    size: Some(i64::from(episode)),
                    active_revision_id: Some("revision".into()),
                    parsed: ParsedName {
                        title: folder.name.into(),
                        season,
                        episode: Some(episode),
                        year: None,
                        episode_title: None,
                    },
                });
            }
            guides.insert(
                key.clone(),
                EpisodeGuide::new(
                    folder
                        .files
                        .iter()
                        .map(|&(season, number)| EpisodeMetadata {
                            season,
                            number,
                            absolute: Some(number),
                            entry_season: None,
                            entry_number: Some(number),
                            name: Some(format!("{} {number}", folder.entry)),
                            overview: None,
                            still_url: None,
                            air_date: None,
                            runtime: None,
                            mal_id: folder.id.parse().ok(),
                        })
                        .collect(),
                ),
            );
            metadata.insert(
                key.clone(),
                MetadataRecord {
                    title_key: key,
                    provider: ProviderId::AniList,
                    metadata: Some(TitleMetadata {
                        provider: ProviderId::AniList,
                        remote_id: folder.id.into(),
                        name: folder.entry.into(),
                        original_name: None,
                        overview: None,
                        year: folder.aired[..4].parse().ok(),
                        kind: if folder.format == "MOVIE" {
                            TitleKind::Film
                        } else {
                            TitleKind::Series
                        },
                        poster_url: Some(format!("poster {}", folder.id)),
                        backdrop_url: None,
                        logo_url: None,
                        rating: None,
                        genres: Vec::new(),
                        episodes: Some(12),
                        url: None,
                        details: Some(TitleDetails {
                            format: Some(folder.format.into()),
                            start_date: Some(folder.aired.into()),
                            status: Some(format!("status {}", folder.id)),
                            line: folder.line.iter().map(|id| (*id).to_owned()).collect(),
                            ..TitleDetails::default()
                        }),
                    }),
                    fetched_at: 0,
                    manual: false,
                },
            );
        }
        join(Library::build(nodes, &HashMap::new()), metadata, guides)
    }

    fn tv(
        name: &'static str,
        id: &'static str,
        entry: &'static str,
        aired: &'static str,
        line: &'static [&'static str],
        files: Vec<(Option<u32>, u32)>,
    ) -> Folder {
        Folder {
            name,
            id,
            entry,
            format: "TV",
            aired,
            line,
            files,
        }
    }

    /// Every title as its name and what its seasons are called and hold.
    fn shape(joined: &Joined) -> Vec<(String, Vec<(String, usize)>)> {
        joined
            .library
            .titles
            .iter()
            .map(|title| {
                let seasons = title
                    .seasons
                    .iter()
                    .map(|season| (season.label(), season.episodes.len()))
                    .collect();
                (title.name.clone(), seasons)
            })
            .collect()
    }

    fn one(name: &str, seasons: &[(&str, usize)]) -> (String, Vec<(String, usize)>) {
        (
            name.to_owned(),
            seasons
                .iter()
                .map(|(label, count)| ((*label).to_owned(), *count))
                .collect(),
        )
    }

    /// Every folder brought extras of its own. They are one pile behind the
    /// seasons, and no reason to leave a folder out.
    #[test]
    fn folders_with_specials_are_joined_and_the_specials_come_last() {
        let with_specials = |mut files: Vec<(Option<u32>, u32)>| {
            files.push((Some(0), 1));
            files
        };
        let joined = joined(&[
            tv(
                "Harbor",
                "1",
                "Harbor",
                "2001-01-01",
                &["2"],
                with_specials(loose(1..=3)),
            ),
            tv(
                "Harbor 2nd Season",
                "2",
                "Harbor 2nd Season",
                "2002-01-01",
                &["1"],
                with_specials(loose(1..=2)),
            ),
        ]);
        assert_eq!(
            shape(&joined),
            [one(
                "Harbor",
                &[("Season 1", 3), ("Season 2", 2), ("Specials", 2)]
            )]
        );
    }

    /// Mushoku Tensei's first season is two entries, and so were its folders:
    /// the second half was a title of its own, and the first season ended at
    /// episode eleven.
    #[test]
    fn the_second_half_of_a_season_goes_in_with_the_first() {
        let mut files = season(1, 1..=11);
        files.extend(season(2, 0..=24));
        let joined = joined(&[
            tv(
                "Lanterns",
                "1",
                "Lanterns: The Long Road",
                "2021-01",
                &["2"],
                files,
            ),
            tv(
                "Lanterns The Long Road Cour 2",
                "2",
                "Lanterns: The Long Road Cour 2",
                "2021-10",
                &["1", "3"],
                season(1, 12..=23),
            ),
        ]);
        assert_eq!(
            shape(&joined),
            [one("Lanterns", &[("Season 1", 23), ("Season 2", 25)])]
        );
        let title = &joined.library.titles[0];
        let numbers: Vec<Option<u32>> = title.seasons[0]
            .episodes
            .iter()
            .map(|episode| episode.node.parsed.episode)
            .collect();
        assert_eq!(numbers, (1..=23).map(Some).collect::<Vec<_>>());
        // An episode keeps the name its own folder's match gave it.
        assert_eq!(
            joined.guides["lanterns"]
                .get(Some(1), 12)
                .and_then(|episode| episode.name.as_deref()),
            Some("Lanterns: The Long Road Cour 2 12")
        );
    }

    /// Link Click: the files of the third season say the fourth, because they
    /// count the arc between. The entry says the third.
    #[test]
    fn seasons_are_the_ones_the_entries_are_and_an_arc_keeps_its_name() {
        let joined = joined(&[
            tv("Daili", "1", "Harbor", "2021", &["2"], season(1, 1..=11)),
            tv(
                "Daili II",
                "2",
                "Harbor Season 2",
                "2023",
                &["1", "3"],
                season(2, 1..=12),
            ),
            tv(
                "Harbor Oak Arc",
                "3",
                "Harbor: Oak Arc",
                "2024",
                &["2", "4"],
                loose(1..=6),
            ),
            tv(
                "Daili III Part One",
                "4",
                "Harbor Season 3",
                "2026",
                &["3"],
                season(4, 1..=12),
            ),
        ]);
        assert_eq!(
            shape(&joined),
            [one(
                "Daili",
                &[
                    ("Season 1", 11),
                    ("Season 2", 12),
                    ("Oak Arc", 6),
                    ("Season 3", 12)
                ]
            )]
        );
        let title = &joined.library.titles[0];
        let last = &title.seasons[3].episodes[0];
        assert_eq!(last.numbering().as_deref(), Some("S03E01"));
        // The arc's episode one and the first season's are told apart.
        let guide = &joined.guides["daili"];
        let name = |season| {
            guide
                .get(season, 1)
                .and_then(|episode| episode.name.as_deref())
        };
        assert_eq!(name(Some(1)), Some("Harbor 1"));
        assert_eq!(name(None), Some("Harbor: Oak Arc 1"));
        assert_eq!(name(Some(3)), Some("Harbor Season 3 1"));
        // What is told apart by link stays so.
        assert_eq!(
            title
                .following("share", "harbor oak arc None 6")
                .map(|episode| episode.node.link_id.as_str()),
            Some("daili iii part one Some(4) 1")
        );
    }

    #[test]
    fn a_joined_title_shows_each_season_as_its_entry_and_airs_as_the_latest_does() {
        let joined = joined(&[
            tv("Harbor", "1", "Harbor", "2021", &["2"], season(1, 1..=2)),
            tv(
                "Harbor 2nd",
                "2",
                "Harbor 2nd Season",
                "2023",
                &["1"],
                season(1, 1..=2),
            ),
        ]);
        assert_eq!(
            shape(&joined),
            [one("Harbor", &[("Season 1", 2), ("Season 2", 2)])]
        );
        let found = joined.metadata["harbor"].metadata.as_ref().unwrap();
        let details = found.details.as_ref().unwrap();
        assert_eq!(found.remote_id, "1");
        assert_eq!(found.episodes, None);
        assert_eq!(details.status.as_deref(), Some("status 2"));
        assert_eq!(details.season(Some(1)), None, "the title's own art");
        let second = details.season(Some(2)).unwrap();
        assert_eq!(second.poster_url.as_deref(), Some("poster 2"));
        assert_eq!(second.name.as_deref(), Some("Harbor 2nd Season"));
        // The folder's own match is still there to be changed, and its key
        // still finds the title.
        assert_eq!(
            joined.metadata["harbor 2nd"]
                .metadata
                .as_ref()
                .unwrap()
                .remote_id,
            "2"
        );
        assert_eq!(joined.library.get("harbor 2nd").unwrap().key, "harbor");
        let parts = &joined.library.titles[0].parts;
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].name, "Harbor 2nd");
    }

    #[test]
    fn a_season_that_goes_on_through_a_film_is_still_the_same_show() {
        let film = Folder {
            format: "MOVIE",
            files: vec![(None, 1)],
            ..tv(
                "Glass Dawn",
                "2",
                "Glass: Dawn",
                "2020",
                &["1", "3"],
                Vec::new(),
            )
        };
        let joined = joined(&[
            tv("Glass", "1", "Glass", "2017", &["2"], season(1, 1..=13)),
            film,
            tv(
                "Glass The City",
                "3",
                "Glass: The City",
                "2022",
                &["2"],
                season(2, 1..=12),
            ),
        ]);
        // The film is not a season.
        let titles = shape(&joined);
        assert_eq!(titles.len(), 2);
        assert_eq!(
            titles[0],
            one("Glass", &[("Season 1", 13), ("Season 2", 12)])
        );
    }

    #[test]
    fn files_without_a_season_count_on_from_the_ones_before() {
        let joined = joined(&[
            tv("Harbor", "1", "Harbor", "2000", &["2"], loose(1..=20)),
            tv(
                "Harbor Kan",
                "2",
                "Harbor: The Final Act",
                "2009",
                &["1", "3"],
                loose(1..=5),
            ),
            tv(
                "Lantern Girl",
                "3",
                "Lantern Girl",
                "2020",
                &["2"],
                season(1, 1..=4),
            ),
        ]);
        // A sequel under another name is another show.
        assert_eq!(
            shape(&joined),
            [
                one("Harbor", &[("Season 1", 20), ("The Final Act", 5)]),
                one("Lantern Girl", &[("Season 1", 4)]),
            ]
        );
    }

    #[test]
    fn two_halves_that_both_count_from_one_stay_apart_as_seasons() {
        let joined = joined(&[
            tv("Harbor", "1", "Harbor", "2020", &["2"], season(1, 1..=12)),
            tv(
                "Harbor S2",
                "2",
                "Harbor Season 2",
                "2021",
                &["1", "3"],
                season(2, 1..=12),
            ),
            tv(
                "Harbor S2b",
                "3",
                "Harbor Season 2 Part 2",
                "2022",
                &["2"],
                season(2, 1..=12),
            ),
        ]);
        assert_eq!(
            shape(&joined),
            [one(
                "Harbor",
                &[("Season 1", 12), ("Season 2", 12), ("Season 2 Part 2", 12)]
            )]
        );
    }

    #[test]
    fn two_copies_of_a_season_and_entries_that_only_relate_are_left_alone() {
        let mut both = season(1, 1..=3);
        both.extend(season(2, 1..=3));
        let copies = joined(&[
            tv("Harbor", "1", "Harbor", "2020", &[], both.clone()),
            tv("Minato", "1", "Harbor", "2020", &[], both),
        ]);
        assert_eq!(copies.library.titles.len(), 2);
        assert!(
            copies
                .library
                .titles
                .iter()
                .all(|title| title.parts.is_empty())
        );

        let retold = joined(&[
            tv("Harbor", "1", "Harbor", "2003", &[], season(1, 1..=3)),
            tv(
                "Harbor Brotherhood",
                "2",
                "Harbor: Brotherhood",
                "2009",
                &[],
                season(1, 4..=6),
            ),
        ]);
        assert_eq!(retold.library.titles.len(), 2);
    }

    #[test]
    fn joining_changes_nothing_that_is_watched() {
        let mut shown = joined(&[
            tv("Harbor", "1", "Harbor", "2021", &["2"], season(1, 1..=2)),
            tv("Harbor II", "2", "Harbor II", "2023", &["1"], loose(1..=2)),
        ])
        .library;
        assert!(shown.set_watch(
            "share",
            "harbor Some(1) 2",
            WatchState {
                position_secs: 0.0,
                duration_secs: Some(1400.0),
                watched: true,
                updated_at: 5,
            }
        ));
        // The next episode is the next season's first.
        assert_eq!(
            shown.titles[0]
                .continue_with()
                .map(|episode| episode.node.link_id.as_str()),
            Some("harbor ii None 1")
        );
    }

    #[test]
    fn a_name_is_taken_apart_into_the_show_and_its_season() {
        let read = |name: &str| {
            let (show, season) = read_name(name);
            (show.join(" "), season)
        };
        assert_eq!(read("Harbor"), ("harbor".into(), None));
        assert_eq!(
            read("Harbor Season 3: The Game"),
            ("harbor".into(), Some(3))
        );
        assert_eq!(read("Harbor 2nd Season Part 2"), ("harbor".into(), Some(2)));
        assert_eq!(read("Harbor II"), ("harbor".into(), Some(2)));
        assert_eq!(read("Harbor III Part One"), ("harbor".into(), Some(3)));
        assert_eq!(read("Harbor Cour 2"), ("harbor".into(), None));
        assert_eq!(read("Harbor Final Season Part 2").1, None);
        assert_eq!(read("Harbor x"), ("harbor x".into(), None));
        assert_eq!(read("86"), ("86".into(), None));
    }
}
