//! Which titles in a library are one story.
//!
//! A share files a franchise however its uploader did: Made in Abyss as a
//! series folder and three film folders, Evangelion as a series, two films and
//! a folder of four more. The provider knows they belong together — AniList
//! records prequels, sequels, side stories, recaps and retellings as relations
//! — so the library can show one tile for the lot and the parts on its page.
//!
//! Grouping is by shared provider id, not by name. Two titles are one
//! franchise when one names the other as related, or when both name the same
//! entry: Mushishi's *Suzu no Shizuku* film relates to *Zoku Shou 2*, which the
//! library does not hold as a title of its own but which the series' episode
//! walk passed through (see [`crate::metadata::TitleDetails::chain`]).
//!
//! What a title's page shows of all this is [`parts`]: one list of every
//! season, film and special of the story, in the order they came out. A season
//! is a part like a film is, whether the library holds it as a season of a
//! title or as a title of its own, because that is how its folders happen to
//! be arranged and says nothing about what to watch next.

use std::collections::{HashMap, HashSet};

use crate::browse::display_name;
use crate::library::{Season, Title, TitleKind};
use crate::metadata::{EpisodeGuide, MetadataRecord, ProviderId, SeasonArt, TitleNames};
use crate::seasons::{number, ordinal, read_name, show_name};

/// One franchise: indices into the titles it was built from, in release order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Franchise {
    pub members: Vec<usize>,
}

impl Franchise {
    /// The member that stands for the rest: the first series to air, or the
    /// first film when there is no series. What a viewer means by "Made in
    /// Abyss" is the show, not the recap film that came out after it.
    pub fn lead(&self, titles: &[&Title]) -> usize {
        self.members
            .iter()
            .copied()
            .find(|&index| titles[index].kind == TitleKind::Series)
            .unwrap_or(self.members[0])
    }
}

/// Group `titles` into franchises, every title in exactly one.
///
/// Titles with no match are franchises of one. The groups come back in the
/// order of their first member in `titles`, so a sorted list stays sorted.
pub fn group(titles: &[&Title], metadata: &HashMap<String, MetadataRecord>) -> Vec<Franchise> {
    let mut sets = DisjointSets::new(titles.len());
    // The first title to name each provider id, for later titles naming it too.
    let mut named: HashMap<(crate::metadata::ProviderId, &str), usize> = HashMap::new();
    for (index, title) in titles.iter().enumerate() {
        let Some(found) = metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
        else {
            continue;
        };
        let details = found.details.as_ref();
        let ids = std::iter::once(found.remote_id.as_str())
            .chain(details.into_iter().flat_map(|details| {
                details
                    .related
                    .iter()
                    .chain(&details.chain)
                    .map(String::as_str)
            }))
            .filter(|id| !id.is_empty());
        for id in ids {
            match named.get(&(found.provider, id)) {
                Some(&other) => sets.union(index, other),
                None => {
                    named.insert((found.provider, id), index);
                }
            }
        }
    }

    let mut groups: Vec<Franchise> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for index in 0..titles.len() {
        let root = sets.find(index);
        match slot.get(&root) {
            Some(&at) => groups[at].members.push(index),
            None => {
                slot.insert(root, groups.len());
                groups.push(Franchise {
                    members: vec![index],
                });
            }
        }
    }
    for franchise in &mut groups {
        franchise
            .members
            .sort_by_cached_key(|&index| release_key(titles[index], metadata));
    }
    groups
}

/// One entry of a franchise's list: a season, a film or a special.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The title it is on the page of, and which of that title's
    /// [`Title::seasons`] it is.
    pub key: String,
    pub season: usize,
    /// What to call it among the others: `Season 2`, `Dawn of the Deep Soul`.
    pub name: String,
    /// What it is and when it came out: `Film · Recap · 2019`.
    pub facts: String,
    /// Its own cover, or its title's.
    pub poster_url: Option<String>,
    /// The part to go on to after this one, as an index into the list. A
    /// recap or a side story is passed over on the way through the story.
    pub next: Option<usize>,
}

/// How a part stands beside the story rather than in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aside {
    SideStory,
    SpinOff,
    Recap,
    Retelling,
}

impl Aside {
    fn label(self) -> &'static str {
        match self {
            Self::SideStory => "Side story",
            Self::SpinOff => "Spin-off",
            Self::Recap => "Recap",
            Self::Retelling => "Retelling",
        }
    }

    /// What an entry is that another names as `kind`, and what the one that
    /// names it is in turn. `None` for a part of the story itself.
    fn of(kind: &str) -> (Option<Self>, Option<Self>) {
        match kind {
            "SIDE_STORY" => (Some(Self::SideStory), None),
            "SPIN_OFF" => (Some(Self::SpinOff), None),
            "SUMMARY" | "COMPILATION" => (Some(Self::Recap), None),
            "ALTERNATIVE" => (Some(Self::Retelling), Some(Self::Retelling)),
            "PARENT" => (None, Some(Self::SideStory)),
            "CONTAINS" => (None, Some(Self::Recap)),
            _ => (None, None),
        }
    }
}

/// The parts of every franchise in `titles`, by the key of each of its titles.
/// A title that is one part has nothing to list and is left out.
pub fn all_parts(
    titles: &[&Title],
    metadata: &HashMap<String, MetadataRecord>,
    guides: &HashMap<String, EpisodeGuide>,
    names: TitleNames,
) -> HashMap<String, Vec<Part>> {
    group(titles, metadata)
        .into_iter()
        .flat_map(|franchise| {
            let members: Vec<&Title> = franchise.members.iter().map(|&at| titles[at]).collect();
            let parts = parts(&members, metadata, guides, names);
            members
                .into_iter()
                .filter(|_| !parts.is_empty())
                .map(|title| (title.key.clone(), parts.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Every part of the franchise that `members` make up, in the order they came
/// out. Empty when there is only one.
///
/// Release order, because it is the one order that is known for every show and
/// never spoils one: a prequel made later expects its viewer to have seen what
/// came before it.
pub fn parts(
    members: &[&Title],
    metadata: &HashMap<String, MetadataRecord>,
    guides: &HashMap<String, EpisodeGuide>,
    names: TitleNames,
) -> Vec<Part> {
    if members
        .iter()
        .map(|title| title.seasons.len())
        .sum::<usize>()
        < 2
    {
        return Vec::new();
    }
    let lead = members
        .iter()
        .position(|title| !is_film(title, metadata))
        .unwrap_or(0);
    let show = show_name(display_name(members[lead], metadata, names));
    let asides = asides(members, lead, metadata);

    // When it came out, whether it is in the story, and the part.
    let mut dated: Vec<(String, bool, Part)> = Vec::new();
    for (at, title) in members.iter().enumerate() {
        let found = metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref());
        let details = found.and_then(|found| found.details.as_ref());
        let format = details
            .and_then(|details| details.format_label())
            .unwrap_or(match title.kind {
                TitleKind::Series => "Series",
                TitleKind::Film => "Film",
            });
        let full = display_name(title, metadata, names);
        let short = if at == lead {
            full.to_owned()
        } else {
            short_name(full, &show, is_film(title, metadata))
        };
        let several = title.seasons.len() > 1;
        let own_show = show_name(full);

        let mut date = release_key(title, metadata);
        let mut in_order: Vec<(usize, &Season)> = title.seasons.iter().enumerate().collect();
        // The specials, and files that state no season, after the seasons.
        in_order.sort_by_key(|(_, season)| several && is_extras(season));
        for (place, (index, season)) in in_order.into_iter().enumerate() {
            let extras = several && is_extras(season);
            let art = details.and_then(|details| details.season(season.number));
            let aired = (!extras && (place > 0 || art.is_some()))
                .then(|| season_date(title, season, art, metadata, guides))
                .flatten();
            // Nothing says when: it goes behind the one before it, and that
            // one's year is not its own.
            let own_date = aired.is_some() || (place == 0 && date != UNDATED);
            if let Some(aired) = aired
                && (date == UNDATED || aired > date)
            {
                // Never before the season it follows, whatever its files or
                // its entry say.
                date = aired;
            }
            let name = match several {
                false => short.clone(),
                true => {
                    let own = season.name.clone().or_else(|| {
                        let entry = entry_name(title, art?, metadata, names)?;
                        season_name(&entry, &own_show)
                    });
                    let own = match (own, season.number) {
                        _ if extras && season.number.is_some() => "Specials".to_owned(),
                        _ if extras => "Other episodes".to_owned(),
                        (Some(own), _) => own,
                        // Under the title's own name: which season it is comes
                        // with the facts.
                        (None, _) if place == 0 && at != lead => String::new(),
                        (None, _) => season.label(),
                    };
                    match (at == lead, own.is_empty()) {
                        (true, _) => own,
                        (false, true) => short.clone(),
                        (false, false) => format!("{short}: {own}"),
                    }
                }
            };
            let numbered = several
                .then(|| season.number.map(|_| season_label(season)))
                .flatten()
                .filter(|label| !extras && !name.ends_with(label.as_str()));
            let year = art
                .and_then(|art| art.year)
                .map(|year| year.to_string())
                .or_else(|| own_date.then(|| date.chars().take(4).collect()))
                .filter(|_| !extras);
            let facts: Vec<String> = [
                Some(match numbered {
                    _ if extras => "Extras".to_owned(),
                    Some(label) => label,
                    None => format.to_owned(),
                }),
                asides[at].map(|aside| aside.label().to_owned()),
                year,
            ]
            .into_iter()
            .flatten()
            .collect();
            dated.push((
                date.clone(),
                asides[at].is_none() && !extras,
                Part {
                    key: title.key.clone(),
                    season: index,
                    name,
                    facts: facts.join(" · "),
                    poster_url: art
                        .and_then(|art| art.poster_url.clone())
                        .or_else(|| found.and_then(|found| found.poster_url.clone())),
                    next: None,
                },
            ));
        }
    }
    // Stable, so what came out in one year stays in the order of its titles.
    // Where nothing says which came first, that is the show.
    let show_key = &members[lead].key;
    dated.sort_by(|left, right| {
        let order = |entry: &(String, bool, Part)| (entry.0.clone(), entry.2.key != *show_key);
        order(left).cmp(&order(right))
    });

    let in_story: Vec<bool> = dated.iter().map(|(_, in_story, _)| *in_story).collect();
    dated
        .into_iter()
        .enumerate()
        .map(|(at, (_, main, part))| {
            let after = (at + 1..in_story.len()).find(|&later| in_story[later]);
            let beside = (at + 1 < in_story.len()).then_some(at + 1);
            Part {
                next: if main { after.or(beside) } else { beside },
                ..part
            }
        })
        .collect()
}

/// Whether a title is a film, by its entry before its files: a film alone in
/// its folder can look like a show of one episode.
fn is_film(title: &Title, metadata: &HashMap<String, MetadataRecord>) -> bool {
    let format = metadata.get(&title.key).and_then(|record| {
        record
            .metadata
            .as_ref()?
            .details
            .as_ref()?
            .format
            .as_deref()
    });
    match format {
        Some(format) => format == "MOVIE",
        None => title.kind == TitleKind::Film,
    }
}

/// Files that are no season: season 0, where specials are filed, and the ones
/// whose names state none.
fn is_extras(season: &Season) -> bool {
    season.number == Some(0) || (season.number.is_none() && season.name.is_none())
}

fn season_label(season: &Season) -> String {
    season
        .number
        .map(|number| format!("Season {number}"))
        .unwrap_or_else(|| season.label())
}

/// When a season after the first came out: its folder's entry, else its first
/// episode, else the year of the entry that names it.
fn season_date(
    title: &Title,
    season: &Season,
    art: Option<&SeasonArt>,
    metadata: &HashMap<String, MetadataRecord>,
    guides: &HashMap<String, EpisodeGuide>,
) -> Option<String> {
    let folder = art
        .and_then(|art| folder_of(title, art, metadata))
        .and_then(|(_, record)| {
            let details = record.metadata.as_ref()?.details.as_ref()?;
            details.start_date.clone()
        });
    let first_aired = || {
        let guide = guides.get(&title.key)?;
        season
            .episodes
            .iter()
            .filter_map(|episode| {
                let parsed = &episode.node.parsed;
                guide.get(parsed.season, parsed.episode?)?.air_date.clone()
            })
            .filter(|date| {
                date.len() >= 4 && date.bytes().take(4).all(|byte| byte.is_ascii_digit())
            })
            .min()
    };
    folder
        .or_else(first_aired)
        .or_else(|| art?.year.map(|year| year.to_string()))
}

/// The folder of a joined title that `art` is the entry of.
fn folder_of<'a>(
    title: &'a Title,
    art: &SeasonArt,
    metadata: &'a HashMap<String, MetadataRecord>,
) -> Option<(&'a str, &'a MetadataRecord)> {
    title.parts.iter().find_map(|part| {
        let record = metadata.get(&part.key)?;
        (record.metadata.as_ref()?.remote_id == art.remote_id)
            .then_some((part.name.as_str(), record))
    })
}

/// What a season's own entry is called, in the names the viewer picked. `None`
/// where only another one is known.
fn entry_name(
    title: &Title,
    art: &SeasonArt,
    metadata: &HashMap<String, MetadataRecord>,
    names: TitleNames,
) -> Option<String> {
    if let Some((folder, record)) = folder_of(title, art, metadata) {
        let found = record.metadata.as_ref()?;
        return Some(found.display_name(names).unwrap_or(folder).to_owned());
    }
    art.name.clone().filter(|_| names == TitleNames::English)
}

/// How each of `members` stands beside the story `lead` tells.
///
/// Walked outwards from the lead, so what the lead itself says of a part is
/// what counts: the films that retell Madoka Magica are each other's sequels,
/// and lead on to the one that continues the show. An entry stored before
/// [`crate::metadata::TitleDetails::relations`] was asks for no label.
fn asides(
    members: &[&Title],
    lead: usize,
    metadata: &HashMap<String, MetadataRecord>,
) -> Vec<Option<Aside>> {
    let mut owner: HashMap<(ProviderId, &str), usize> = HashMap::new();
    for (at, title) in members.iter().enumerate() {
        for found in title
            .keys()
            .filter_map(|key| metadata.get(key)?.metadata.as_ref())
        {
            let details = found.details.iter();
            let ids = std::iter::once(&found.remote_id)
                .chain(details.clone().flat_map(|details| &details.chain))
                .chain(
                    details.flat_map(|details| details.seasons.iter().map(|art| &art.remote_id)),
                );
            for id in ids {
                owner.entry((found.provider, id)).or_insert(at);
            }
        }
    }
    // From one title to another: what the first says of the second, and then
    // what that makes of the first.
    let mut said: Vec<(usize, usize, Option<Aside>)> = Vec::new();
    let mut implied = Vec::new();
    for (at, title) in members.iter().enumerate() {
        let Some(found) = metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
        else {
            continue;
        };
        for relation in found.details.iter().flat_map(|details| &details.relations) {
            if let Some(&other) = owner.get(&(found.provider, relation.id.as_str()))
                && other != at
            {
                let (it_is, this_is) = Aside::of(&relation.kind);
                said.push((at, other, it_is));
                implied.push((other, at, this_is));
            }
        }
    }
    // In the story before beside it, where a joined title says both.
    said.sort_by_key(|(_, _, aside)| aside.is_some());
    implied.sort_by_key(|(_, _, aside)| aside.is_some());

    let mut stands: Vec<Option<Aside>> = vec![None; members.len()];
    let mut reached = HashSet::from([lead]);
    let mut from = vec![lead];
    while !from.is_empty() {
        let mut found = Vec::new();
        for &(at, other, aside) in said.iter().chain(&implied) {
            if from.contains(&at) && reached.insert(other) {
                // What follows a side story is part of the side story.
                stands[other] = stands[at].or(aside);
                found.push(other);
            }
        }
        from = found;
    }
    stands
}

/// The words of a name with where each is written, split as
/// [`crate::library::title_key`] splits them.
fn words(name: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut words: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut open = false;
    for (at, character) in name.char_indices() {
        if matches!(character, '\'' | '\u{2019}' | '\u{02bc}') {
            continue;
        }
        if !character.is_alphanumeric() {
            open = false;
            continue;
        }
        if !open {
            words.push((at..at, String::new()));
            open = true;
        }
        if let Some((range, word)) = words.last_mut() {
            range.end = at + character.len_utf8();
            word.extend(character.to_lowercase());
        }
    }
    words
}

/// What `name` says after the show's name. `None` when it does not begin with
/// that.
fn after_show<'a>(name: &'a str, show: &[String]) -> Option<&'a str> {
    let words = words(name);
    let begins = !show.is_empty()
        && words.len() >= show.len()
        && words.iter().zip(show).all(|((_, word), of)| word == of);
    begins.then(|| &name[words[show.len() - 1].0.end..])
}

/// Without the punctuation that joined it to what was cut off.
fn tidy(rest: &str) -> String {
    let mut text = rest.trim_matches(|c: char| {
        !c.is_alphanumeric() && !matches!(c, '(' | ')' | '[' | ']' | '!' | '?')
    });
    if let Some(inner) = text.strip_prefix('[').or_else(|| text.strip_prefix('('))
        && let Some(inner) = inner.strip_suffix([']', ')'])
        && !inner.contains(['[', '(', ']', ')'])
    {
        text = inner;
    }
    let text = text.trim();
    // `Final Season -Dawn of a Shallow Dream-`, of which one dash is left.
    let dashed = rest.trim_end().ends_with('-');
    match text.rsplit_once(" -") {
        Some((name, own)) if dashed => format!("{name}: {own}"),
        _ => text.to_owned(),
    }
}

/// Whether what is left of a name still says something: not `2`, `II` or `!!`,
/// and not `the Movie`, which any of them could be.
fn says_something(name: &str) -> bool {
    const ANY: [&str; 7] = ["the", "movie", "film", "special", "ova", "ona", "oad"];
    let words = words(name);
    words.iter().any(|(_, word)| {
        word.chars().any(char::is_alphabetic)
            && number(word).is_none()
            && ordinal(word).is_none()
            && !ANY.contains(&word.as_str())
    }) && words
        .iter()
        .map(|(_, word)| word.chars().count())
        .sum::<usize>()
        > 1
}

/// A title's name without the show's, where that leaves a name: `Dawn of the
/// Deep Soul` of `Made in Abyss: Dawn of the Deep Soul`, `Magia Record` of
/// `Magia Record: Puella Magi Madoka Magica Side Story`.
fn short_name(name: &str, show: &[String], film: bool) -> String {
    if let Some(rest) = after_show(name, show) {
        let rest_said = tidy(rest);
        if !film {
            return season_name(name, show)
                .or_else(|| says_something(&rest_said).then_some(rest_said))
                .or_else(|| read_name(name).1.map(|number| format!("Season {number}")))
                .unwrap_or_else(|| name.to_owned());
        }
        // That it is a film is said beside the name, and which one by its
        // place: `The Castle Beyond the Looking Glass` of `the Movie 2: …`.
        let mut after = words(rest).into_iter().peekable();
        after.next_if(|(_, word)| word == "the");
        let movie = after.next_if(|(_, word)| word == "movie");
        let numbered = movie
            .as_ref()
            .and_then(|_| after.next_if(|(_, word)| number(word).is_some()));
        return [numbered, movie]
            .into_iter()
            .flatten()
            .map(|(range, _)| tidy(&rest[range.end..]))
            .chain([rest_said])
            .find(|short| says_something(short))
            .unwrap_or_else(|| name.to_owned());
    }
    name.split_once(": ")
        .filter(|(own, rest)| after_show(rest, show).is_some() && says_something(own))
        .map_or(name, |(own, _)| own)
        .to_owned()
}

/// What the name of a season's entry says beside the show and which season it
/// is: `Eve of Awakening` of `… 2nd Season -Eve of Awakening-`. `None` when
/// that is all it says, for the library's own number to say.
fn season_name(name: &str, show: &[String]) -> Option<String> {
    let rest = after_show(name, show)?;
    let words = words(rest);
    let word = |at: usize| words.get(at).map(|(_, word)| word.as_str());
    let is_half = |at: usize| {
        matches!(word(at), Some("part" | "cour")) && word(at + 1).and_then(number).is_some()
    };
    let mut said = match (word(0), word(1)) {
        (Some("season"), Some(next)) if number(next).is_some() => 2,
        (Some(first), Some("season")) if ordinal(first).is_some() => 2,
        (Some(first), _) if number(first).is_some() && (words.len() == 1 || is_half(1)) => 1,
        _ => 0,
    };
    while said > 0 && is_half(said) {
        said += 2;
    }
    let rest = match said {
        0 => rest,
        said => &rest[words[said - 1].0.end..],
    };
    let rest = tidy(rest);
    says_something(&rest).then_some(rest)
}

/// What [`release_key`] answers for a title nobody dates. It sorts after every
/// digit.
const UNDATED: &str = "~";

/// What release order sorts on: the provider's start date, else the year the
/// files state, else last.
pub fn release_key(title: &Title, metadata: &HashMap<String, MetadataRecord>) -> String {
    let found = metadata
        .get(&title.key)
        .and_then(|record| record.metadata.as_ref());
    found
        .and_then(|found| found.details.as_ref())
        .and_then(|details| details.start_date.clone())
        .or_else(|| {
            found
                .and_then(|found| found.year)
                .map(|year| year.to_string())
        })
        .or_else(|| title.year.map(|year| year.to_string()))
        .unwrap_or_else(|| UNDATED.to_string())
}

pub(crate) struct DisjointSets {
    parent: Vec<usize>,
}

impl DisjointSets {
    pub(crate) fn new(size: usize) -> Self {
        Self {
            parent: (0..size).collect(),
        }
    }

    pub(crate) fn find(&mut self, mut index: usize) -> usize {
        while self.parent[index] != index {
            self.parent[index] = self.parent[self.parent[index]];
            index = self.parent[index];
        }
        index
    }

    pub(crate) fn union(&mut self, left: usize, right: usize) {
        let (left, right) = (self.find(left), self.find(right));
        if left != right {
            // The earlier title stays the root, which keeps `group` stable.
            let (root, child) = (left.min(right), left.max(right));
            self.parent[child] = root;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{ProviderId, Relation, TitleDetails, TitleMetadata};

    fn title(key: &str, kind: TitleKind) -> Title {
        Title {
            key: key.into(),
            name: key.into(),
            year: None,
            kind,
            seasons: Vec::new(),
            share_ids: Vec::new(),
            parts: Vec::new(),
        }
    }

    fn matched(
        key: &str,
        id: &str,
        start: &str,
        related: &[&str],
        chain: &[&str],
    ) -> MetadataRecord {
        MetadataRecord {
            title_key: key.into(),
            provider: ProviderId::AniList,
            metadata: Some(TitleMetadata {
                provider: ProviderId::AniList,
                remote_id: id.into(),
                name: key.into(),
                original_name: None,
                overview: None,
                year: None,
                kind: TitleKind::Series,
                poster_url: None,
                backdrop_url: None,
                logo_url: None,
                rating: None,
                genres: Vec::new(),
                episodes: None,
                url: None,
                details: Some(TitleDetails {
                    start_date: Some(start.into()),
                    related: related.iter().map(|id| id.to_string()).collect(),
                    chain: chain.iter().map(|id| id.to_string()).collect(),
                    ..TitleDetails::default()
                }),
            }),
            fetched_at: 0,
            manual: false,
        }
    }

    fn keys(groups: &[Franchise], titles: &[&Title]) -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|group| {
                group
                    .members
                    .iter()
                    .map(|&index| titles[index].key.clone())
                    .collect()
            })
            .collect()
    }

    /// Made in Abyss: the films name the series, the series names the films.
    /// Paprika names nothing in the library and stays alone.
    #[test]
    fn titles_that_name_each_other_are_one_franchise_in_release_order() {
        let owned = [
            title("dawn of the deep soul", TitleKind::Film),
            title("made in abyss", TitleKind::Series),
            title("paprika", TitleKind::Film),
        ];
        let titles: Vec<&Title> = owned.iter().collect();
        let metadata = HashMap::from([
            (
                "dawn of the deep soul".to_string(),
                matched(
                    "dawn of the deep soul",
                    "100643",
                    "2020-01-17",
                    &["97986"],
                    &[],
                ),
            ),
            (
                "made in abyss".to_string(),
                matched("made in abyss", "97986", "2017-07-07", &["100643"], &[]),
            ),
            (
                "paprika".to_string(),
                matched("paprika", "1943", "2006-11-25", &[], &[]),
            ),
        ]);

        let groups = group(&titles, &metadata);
        assert_eq!(
            keys(&groups, &titles),
            vec![
                vec!["made in abyss", "dawn of the deep soul"],
                vec!["paprika"]
            ]
        );
        assert_eq!(titles[groups[0].lead(&titles)].key, "made in abyss");
    }

    /// Mushishi: the special names an entry the series only reached by
    /// walking its sequels for episodes. That is still the same story.
    #[test]
    fn an_entry_the_series_walked_through_joins_what_names_it() {
        let owned = [
            title("mushishi", TitleKind::Series),
            title("suzu no shizuku", TitleKind::Film),
        ];
        let titles: Vec<&Title> = owned.iter().collect();
        let metadata = HashMap::from([
            (
                "mushishi".to_string(),
                matched(
                    "mushishi",
                    "457",
                    "2005-10-23",
                    &["20526"],
                    &["457", "20595", "20751"],
                ),
            ),
            (
                "suzu no shizuku".to_string(),
                matched("suzu no shizuku", "21008", "2015-05-16", &["20751"], &[]),
            ),
        ]);
        assert_eq!(group(&titles, &metadata).len(), 1);
    }

    /// Nothing matched, nothing to group by — and two unmatched titles are
    /// not one franchise because they share an empty id.
    #[test]
    fn unmatched_titles_stand_alone() {
        let owned = [
            title("game of thrones", TitleKind::Series),
            title("something else", TitleKind::Series),
        ];
        let titles: Vec<&Title> = owned.iter().collect();
        assert_eq!(group(&titles, &HashMap::new()).len(), 2);
    }

    /// One title of a franchise, as a list of what a test says about it.
    struct Entry {
        key: &'static str,
        id: &'static str,
        name: &'static str,
        format: &'static str,
        start: &'static str,
        relations: &'static [(&'static str, &'static str)],
        seasons: Vec<Season>,
        art: Vec<SeasonArt>,
    }

    fn entry(
        key: &'static str,
        id: &'static str,
        name: &'static str,
        format: &'static str,
        start: &'static str,
        relations: &'static [(&'static str, &'static str)],
    ) -> Entry {
        Entry {
            key,
            id,
            name,
            format,
            start,
            relations,
            seasons: vec![season(None)],
            art: Vec::new(),
        }
    }

    fn season(number: Option<u32>) -> Season {
        Season {
            number,
            name: None,
            episodes: Vec::new(),
        }
    }

    fn art(season: u32, name: &str, year: u32) -> SeasonArt {
        SeasonArt {
            season: Some(season),
            remote_id: format!("{name} {year}"),
            name: Some(name.into()),
            poster_url: Some(format!("{name}.jpg")),
            year: Some(year),
            ..SeasonArt::default()
        }
    }

    fn listed(entries: Vec<Entry>) -> Vec<Part> {
        listed_as(entries, TitleNames::English)
    }

    fn listed_as(entries: Vec<Entry>, names: TitleNames) -> Vec<Part> {
        let mut titles = Vec::new();
        let mut metadata = HashMap::new();
        for entry in entries {
            let kind = match entry.format {
                "MOVIE" => TitleKind::Film,
                _ => TitleKind::Series,
            };
            let related: Vec<&str> = entry.relations.iter().map(|(_, id)| *id).collect();
            let mut record = matched(entry.key, entry.id, entry.start, &related, &[]);
            if let Some(found) = record.metadata.as_mut() {
                found.name = entry.name.into();
                found.kind = kind;
                found.poster_url = Some(format!("{}.jpg", entry.id));
                if let Some(details) = found.details.as_mut() {
                    details.format = Some(entry.format.into());
                    details.seasons = entry.art;
                    details.relations = entry
                        .relations
                        .iter()
                        .map(|(kind, id)| Relation {
                            id: (*id).into(),
                            kind: (*kind).into(),
                        })
                        .collect();
                }
            }
            metadata.insert(entry.key.to_owned(), record);
            titles.push(Title {
                seasons: entry.seasons,
                ..title(entry.key, kind)
            });
        }
        let titles: Vec<&Title> = titles.iter().collect();
        let mut listed = all_parts(&titles, &metadata, &HashMap::new(), names);
        let parts = listed.remove(&titles[0].key).unwrap_or_default();
        for other in &titles[1..] {
            assert_eq!(listed.remove(&other.key).as_ref(), Some(&parts), "one list");
        }
        parts
    }

    /// `1 Name | facts > next`, a line each.
    fn lines(parts: &[Part]) -> Vec<String> {
        parts
            .iter()
            .enumerate()
            .map(|(at, part)| {
                let next = part.next.map(|next| format!(" > {}", next + 1));
                format!(
                    "{} {} | {}{}",
                    at + 1,
                    part.name,
                    part.facts,
                    next.unwrap_or_default()
                )
            })
            .collect()
    }

    /// Everything that made this page confusing at once: a series, two films
    /// that retell it, one that goes on from it, and a spin-off with seasons of
    /// its own — as AniList relates them.
    fn madoka() -> Vec<Entry> {
        let show = "Puella Magi Madoka Magica";
        assert_eq!(show_name(show).len(), 4);
        vec![
            entry(
                "rebellion",
                "11981",
                "Puella Magi Madoka Magica the Movie -Rebellion-",
                "MOVIE",
                "2013-10-26",
                &[("PREQUEL", "9756"), ("PREQUEL", "11979")],
            ),
            Entry {
                seasons: vec![season(Some(1)), season(Some(2)), season(Some(3))],
                art: vec![
                    art(
                        2,
                        "Magia Record: Puella Magi Madoka Magica Side Story Season 2 -The Eve of Awakening-",
                        2021,
                    ),
                    art(
                        3,
                        "Magia Record: Puella Magi Madoka Magica Side Story Season 3",
                        2022,
                    ),
                ],
                ..entry(
                    "magia record",
                    "104051",
                    "Magia Record: Puella Magi Madoka Magica Side Story",
                    "TV",
                    "2020-01-05",
                    &[("PARENT", "9756")],
                )
            },
            entry(
                "beginnings",
                "11977",
                "Puella Magi Madoka Magica the Movie Part 1: Beginnings",
                "MOVIE",
                "2012-10-06",
                &[("SEQUEL", "11979"), ("ALTERNATIVE", "9756")],
            ),
            entry(
                "madoka",
                "9756",
                show,
                "TV",
                "2011-01-07",
                &[
                    ("SEQUEL", "11981"),
                    ("ALTERNATIVE", "11977"),
                    ("ALTERNATIVE", "11979"),
                    ("SPIN_OFF", "104051"),
                ],
            ),
            entry(
                "eternal",
                "11979",
                "Puella Magi Madoka Magica the Movie Part 2: Eternal",
                "MOVIE",
                "2012-10-13",
                &[
                    ("PREQUEL", "11977"),
                    ("SEQUEL", "11981"),
                    ("ALTERNATIVE", "9756"),
                ],
            ),
        ]
    }

    #[test]
    fn seasons_films_and_spin_offs_are_one_list_in_the_order_they_came_out() {
        let parts = listed(madoka());
        assert_eq!(
            lines(&parts),
            [
                "1 Puella Magi Madoka Magica | TV · 2011 > 4",
                "2 Part 1: Beginnings | Film · Retelling · 2012 > 3",
                "3 Part 2: Eternal | Film · Retelling · 2012 > 4",
                "4 Rebellion | Film · 2013 > 5",
                "5 Magia Record | Season 1 · Spin-off · 2020 > 6",
                "6 Magia Record: The Eve of Awakening | Season 2 · Spin-off · 2021 > 7",
                "7 Magia Record: Season 3 | TV · Spin-off · 2022",
            ]
        );
        // Each opens its own page and season, and wears its own cover.
        assert_eq!(
            (parts[5].key.as_str(), parts[5].season),
            ("magia record", 1)
        );
        assert_eq!(parts[4].poster_url.as_deref(), Some("104051.jpg"));
        assert!(
            parts[5]
                .poster_url
                .as_deref()
                .unwrap()
                .contains("Awakening")
        );
    }

    /// A match stored by an older version says that two entries belong
    /// together and not how. The list is the same without the words for it.
    #[test]
    fn a_match_from_before_relations_had_kinds_only_lacks_the_words() {
        let mut entries = madoka();
        for entry in &mut entries {
            entry.relations = match entry.key {
                "madoka" => &[("", "11977"), ("", "11979"), ("", "11981")],
                _ => &[("", "9756")],
            };
        }
        let parts = listed(entries);
        assert_eq!(parts.len(), 7);
        assert_eq!(parts[1].facts, "Film · 2012");
        assert_eq!(parts[0].next, Some(1));
    }

    /// A film between two seasons goes between them, and a season nobody dates
    /// stays behind the one before it.
    #[test]
    fn a_film_goes_between_the_seasons_it_came_out_between() {
        let parts = listed(vec![
            Entry {
                seasons: vec![
                    season(Some(1)),
                    season(Some(2)),
                    season(Some(3)),
                    season(None),
                ],
                art: vec![art(
                    2,
                    "Made in Abyss: The Golden City of the Scorching Sun",
                    2022,
                )],
                ..entry(
                    "made in abyss",
                    "97986",
                    "Made in Abyss",
                    "TV",
                    "2017-07-07",
                    &[("SUMMARY", "101343"), ("SEQUEL", "100643")],
                )
            },
            entry(
                "journeys dawn",
                "101343",
                "Made in Abyss: Journey's Dawn",
                "MOVIE",
                "2019-01-04",
                &[("PARENT", "97986")],
            ),
            entry(
                "dawn of the deep soul",
                "100643",
                "Made in Abyss: Dawn of the Deep Soul",
                "MOVIE",
                "2020-01-17",
                &[("PREQUEL", "97986")],
            ),
        ]);
        assert_eq!(
            lines(&parts),
            [
                "1 Season 1 | TV · 2017 > 3",
                "2 Journey's Dawn | Film · Recap · 2019 > 3",
                "3 Dawn of the Deep Soul | Film · 2020 > 4",
                "4 The Golden City of the Scorching Sun | Season 2 · 2022 > 5",
                "5 Season 3 | TV > 6",
                "6 Other episodes | Extras",
            ]
        );
    }

    #[test]
    fn a_title_that_is_all_there_is_lists_nothing() {
        let alone = entry("paprika", "1943", "Paprika", "MOVIE", "2006-11-25", &[]);
        assert!(listed(vec![alone]).is_empty());
    }

    /// Nothing but the files: the seasons are still a list, and the specials
    /// are not in the way of the first.
    #[test]
    fn a_show_nobody_matched_lists_its_seasons() {
        let show = Title {
            seasons: vec![season(Some(0)), season(Some(1)), season(Some(2))],
            ..title("starfall drift", TitleKind::Series)
        };
        let parts = parts(
            &[&show],
            &HashMap::new(),
            &HashMap::new(),
            TitleNames::English,
        );
        assert_eq!(
            lines(&parts),
            [
                "1 Season 1 | Series > 2",
                "2 Season 2 | Series > 3",
                "3 Specials | Extras",
            ]
        );
        assert_eq!(parts[2].season, 0);
    }

    /// A provider that dates neither the show nor its film: the show first.
    #[test]
    fn a_film_nobody_dates_goes_after_the_show() {
        let film = title("a film", TitleKind::Film);
        let show = title("show", TitleKind::Series);
        let show = Title {
            seasons: vec![season(Some(1))],
            ..show
        };
        let film = Title {
            seasons: vec![season(None)],
            ..film
        };
        let parts = parts(
            &[&film, &show],
            &HashMap::new(),
            &HashMap::new(),
            TitleNames::English,
        );
        assert_eq!(lines(&parts), ["1 show | Series > 2", "2 a film | Film"]);
    }

    /// Names in the form the viewer picked: a season whose entry is only known
    /// in English goes by its number in the others.
    #[test]
    fn the_names_follow_the_viewers_setting() {
        let parts = listed_as(madoka(), TitleNames::Library);
        assert_eq!(parts[0].name, "madoka");
        assert_eq!(parts[5].name, "magia record: Season 2");
    }

    #[test]
    fn a_name_loses_the_shows_only_where_something_is_left_to_read() {
        let film = |name, show| short_name(name, &show_name(show), true);
        let series = |name, show| short_name(name, &show_name(show), false);
        assert_eq!(
            film(
                "InuYasha the Movie 2: The Castle Beyond the Looking Glass",
                "InuYasha"
            ),
            "The Castle Beyond the Looking Glass"
        );
        assert_eq!(
            film("Evangelion: 3.0+1.0 Thrice Upon a Time", "Evangelion"),
            "3.0+1.0 Thrice Upon a Time"
        );
        assert_eq!(
            film("BLEACH the Movie: Fade to Black", "Bleach"),
            "Fade to Black"
        );
        assert_eq!(film("Bleach Movie 2", "Bleach"), "Bleach Movie 2");
        assert_eq!(film("K-ON! The Movie", "K-ON!"), "K-ON! The Movie");
        assert_eq!(film("Bleach II", "Bleach"), "Bleach II");
        assert_eq!(
            film("The End of Evangelion", "Neon Genesis Evangelion"),
            "The End of Evangelion"
        );
        assert_eq!(
            film(
                "Fate/stay night [Heaven's Feel] I. presage flower",
                "Fate/stay night"
            ),
            "[Heaven's Feel] I. presage flower"
        );
        assert_eq!(
            series("Fate/stay night [Unlimited Blade Works]", "Fate/stay night"),
            "Unlimited Blade Works"
        );
        assert_eq!(series("Overlord II", "Overlord"), "Season 2");
        assert_eq!(series("K-ON!!", "K-ON!"), "K-ON!!");
        assert_eq!(series("Naruto: Shippuden", "Naruto"), "Shippuden");
        assert_eq!(
            series("Attack on Titan Final Season Part 2", "Attack on Titan"),
            "Final Season Part 2"
        );
        assert_eq!(
            series("Attack on Titan Season 3 Part 2", "Attack on Titan"),
            "Season 3 Part 2"
        );
        assert_eq!(
            series("Violet Evergarden: Special", "Violet Evergarden"),
            "Violet Evergarden: Special"
        );
        assert_eq!(
            season_name(
                "Magia Record Final Season -Dawn of a Shallow Dream-",
                &show_name("Magia Record")
            )
            .as_deref(),
            Some("Final Season: Dawn of a Shallow Dream")
        );
        // Another word that only begins like the show's.
        assert_eq!(series("Bleached", "Bleach"), "Bleached");
    }
}
