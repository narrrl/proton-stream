//! What a video says about itself, for a library no provider described.
//!
//! Metadata lookups are off by default, and with them on a provider still has
//! nothing for a lecture, a concert, a holiday film or most of what people keep
//! that is not a series. Such a title was a pair of initials and a filename.
//! Its own files usually know more, and reading them tells nobody anything:
//!
//! - **the video**: its tags, its running time, its picture and its tracks, from
//!   the first bytes of a Matroska or MP4 file ([`mkv`], [`mp4`]);
//! - **what lies beside it**: `poster.jpg`, `fanart.jpg`, `Film-thumb.jpg`, and
//!   the `.nfo` Kodi and Jellyfin keep ([`beside`], [`nfo`]).
//!
//! Everything in this module is a pure function of bytes and names. Fetching
//! them is `pstr_stream::files`; storing them is [`crate::catalog::Catalog`].
//!
//! [`Known::describe`] lays the answers over the library after every read. It
//! only ever fills what is blank: a provider's answer, and a name stated by a
//! filename, both outrank a tag. Nothing it adds is stored as metadata, synced
//! or sent anywhere, and a match run does not see it.

pub mod beside;
pub mod mkv;
pub mod mp4;
pub mod nfo;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::catalog::CatalogNode;
use crate::language::{language_name, same_language};
use crate::library::{Title, TitleKind};
use crate::metadata::{
    CastMember, EpisodeGuide, EpisodeMetadata, MetadataRecord, ProviderId, TitleDetails,
    TitleMetadata,
};
use crate::naming::{self, Quality};

pub use beside::{Companion, Role};

/// The words a file, or the `.nfo` beside it, has about what it holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Described {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    /// `YYYY-MM-DD`, or as much of it as was stated. See [`date`].
    pub date: Option<String>,
    pub genres: Vec<String>,
    pub directors: Vec<String>,
    pub studios: Vec<String>,
    pub cast: Vec<CastMember>,
    /// Out of 10.
    pub rating: Option<f32>,
    pub minutes: Option<u32>,
}

/// Where a picture sits inside the file it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embedded {
    pub offset: u64,
    pub length: u64,
}

/// The largest picture read, from inside a file or from beside one.
pub const MAX_PICTURE_BYTES: u64 = 12 * 1024 * 1024;

/// The most text kept from any one tag. A synopsis is a paragraph; anything
/// near this is not one.
const MAX_TEXT: usize = 8 * 1024;

/// What was read from one file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileDetails {
    pub described: Described,
    pub seconds: Option<f64>,
    /// The picture's size as stored, of the first video track.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub hdr: bool,
    pub ten_bit: bool,
    /// Every audio track's language, in track order, as the file tags it.
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    /// The cover attached to the file.
    pub cover: Option<Embedded>,
    /// The file was decoded in search of a frame and had none to give, so it is
    /// not decoded again.
    pub no_frame: bool,
}

impl FileDetails {
    /// Its [`Quality`], as the tracks have it.
    pub fn quality(&self) -> Quality {
        // By the width as well: a 1920×800 film is 1080p with the bars cut off.
        let lines = match (self.width, self.height) {
            (Some(width), Some(height)) if width >= height => {
                Some(height.max(width.saturating_mul(9) / 16))
            }
            // Filmed upright: the short side is what names it.
            (Some(width), Some(_)) => Some(width),
            _ => None,
        };
        Quality {
            height: lines.filter(|lines| *lines > 0).map(|lines| match lines {
                // Just under a step still names it: 1916×1076 is 1080p.
                2000.. => 2160,
                1400.. => 1440,
                1000.. => 1080,
                700.. => 720,
                _ => lines,
            }),
            hdr: self.hdr,
            ten_bit: self.ten_bit,
            dual_audio: distinct(&self.audio).len() > 1,
        }
    }

    /// The running time in whole minutes, at least one for anything that plays.
    pub fn minutes(&self) -> Option<u32> {
        let seconds = self.seconds.filter(|s| s.is_finite() && *s >= 1.0)?;
        Some(((seconds / 60.0).round() as u32).max(1))
    }

    /// `Audio Japanese, English  ·  Subtitles English`, when the tracks say.
    pub fn languages_line(&self) -> Option<String> {
        let part = |label: &str, tags: &[String]| {
            let names = distinct(tags);
            (!names.is_empty()).then(|| {
                let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
                match names.len() {
                    0..=4 => format!("{label} {shown}"),
                    more => format!("{label} {shown} +{}", more - 4),
                }
            })
        };
        let parts: Vec<String> = [
            part("Audio", &self.audio),
            part("Subtitles", &self.subtitles),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join("  ·  "))
    }
}

/// The languages in `tags` by name, each once, untagged tracks left out.
fn distinct(tags: &[String]) -> Vec<String> {
    let mut found: Vec<&str> = Vec::new();
    for tag in tags {
        let untagged = ["und", "mis", "mul", "zxx", ""].contains(&tag.as_str());
        if !untagged && !found.iter().any(|have| same_language(have, tag)) {
            found.push(tag);
        }
    }
    found.into_iter().map(language_name).collect()
}

/// `text` as shown: trimmed, bounded, and `None` when nothing is left.
pub(crate) fn text(text: &str) -> Option<String> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    let mut clean = clean.trim().to_owned();
    if clean.len() > MAX_TEXT {
        let end = (0..=MAX_TEXT)
            .rev()
            .find(|at| clean.is_char_boundary(*at))
            .unwrap_or_default();
        clean.truncate(end);
    }
    (!clean.is_empty()).then_some(clean)
}

/// A date tag as `YYYY-MM-DD`, or the part of it stated: tags hold `2020`,
/// `20200131`, `2020-01-31T00:00:00Z` and everything between.
pub(crate) fn date(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = |range: std::ops::Range<usize>| {
        text.get(range)
            .filter(|part| part.bytes().all(|b| b.is_ascii_digit()))
    };
    let year = digits(0..4).filter(|year| ("1870".."2200").contains(year))?;
    let (month, day) = if text.as_bytes().get(4) == Some(&b'-') {
        (digits(5..7), digits(8..10))
    } else {
        (digits(4..6), digits(6..8))
    };
    let month = month.filter(|month| ("01"..="12").contains(month));
    let day = day.filter(|day| ("01"..="31").contains(day));
    Some(match (month, day) {
        (Some(month), Some(day)) => format!("{year}-{month}-{day}"),
        (Some(month), None) => format!("{year}-{month}"),
        _ => year.to_owned(),
    })
}

/// Genres out of one tag, which may list several.
pub(crate) fn genres(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split([',', ';', '/', '|'])
        .filter_map(self::text)
        .filter(|genre| genre.chars().count() <= 40)
}

/// Whether a title tag is something a person named the video, rather than what
/// a tool left there: the filename again, a release name, an address, an
/// encoder's advertisement.
fn is_a_name(title: &str, file_name: &str) -> bool {
    let lower = title.to_lowercase();
    let plain = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    const MARKS: [&str; 14] = [
        "http", "www.", ".com", ".net", ".org", "x264", "x265", "h.264", "h.265", "hevc", "bluray",
        "web-dl", "webrip", "encoded",
    ];
    plain(title) != plain(stem)
        && !title.contains(['[', ']', '{', '}'])
        && !naming::is_video_file(title)
        && naming::quality(title) == Quality::default()
        && !MARKS.iter().any(|mark| lower.contains(mark))
}

/// Everything read from files and from beside them, as the catalog holds it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    /// By share and link: a video's own details, or an `.nfo`'s.
    pub files: HashMap<(String, String), FileDetails>,
    /// By share and the link of the video they are for.
    pub companions: HashMap<(String, String), Vec<Companion>>,
}

impl Known {
    /// What was read from this video.
    pub fn file(&self, node: &CatalogNode) -> Option<&FileDetails> {
        self.files
            .get(&(node.share_id.clone(), node.link_id.clone()))
    }

    /// What the `.nfo` in `role` beside this video says.
    fn nfo(&self, node: &CatalogNode, role: Role) -> Option<&Described> {
        let beside = self
            .companions
            .get(&(node.share_id.clone(), node.link_id.clone()))?;
        let found = beside.iter().find(|companion| companion.role == role)?;
        self.files
            .get(&(found.share_id.clone(), found.link_id.clone()))
            .map(|read| &read.described)
    }

    /// Fill what the providers left blank about `titles`.
    pub fn describe(&self, titles: &[Title], metadata: &mut HashMap<String, MetadataRecord>) {
        if self.files.is_empty() {
            return;
        }
        for title in titles {
            let Some(said) = self.title(title) else {
                continue;
            };
            let record = metadata
                .entry(title.key.clone())
                .or_insert_with(|| MetadataRecord {
                    title_key: title.key.clone(),
                    provider: ProviderId::Files,
                    metadata: None,
                    fetched_at: 0,
                    manual: false,
                });
            match &mut record.metadata {
                Some(found) => fill(found, said),
                None => record.metadata = Some(said),
            }
        }
    }

    /// What the files say about a title as a whole, or `None` for nothing.
    ///
    /// A film is its one file. A series is only what an `.nfo` for the show
    /// says: its first episode's synopsis is not the show's, though a genre tag
    /// on an episode does name the show's.
    fn title(&self, title: &Title) -> Option<TitleMetadata> {
        let node = title.poster_node()?;
        let file = self.file(node);
        let tags = file.map(|file| &file.described);
        let (said, genres, minutes) = match title.kind {
            TitleKind::Film => (
                self.nfo(node, Role::Nfo).or(tags),
                tags,
                file.and_then(FileDetails::minutes),
            ),
            TitleKind::Series => (self.nfo(node, Role::ShowNfo), tags, None),
        };
        // An `.nfo`'s title was put there to be shown. A tag's was not: it is
        // a name only while it does not read like a release.
        let from_nfo = said.is_some_and(|said| !tags.is_some_and(|tags| std::ptr::eq(tags, said)));
        let name = said
            .and_then(|said| said.title.clone())
            .filter(|name| from_nfo || is_a_name(name, &node.name));
        let blank = Described::default();
        let said = said.unwrap_or(&blank);
        let details = TitleDetails {
            start_date: said.date.clone(),
            studios: said.studios.clone(),
            directors: said.directors.clone(),
            cast: said.cast.clone(),
            runtime: said.minutes.or(minutes),
            revision: TitleDetails::REVISION,
            ..TitleDetails::default()
        };
        let genres = match said.genres.as_slice() {
            [] => genres.map(|tags| tags.genres.clone()).unwrap_or_default(),
            stated => stated.to_vec(),
        };
        let anything = name.is_some()
            || said.overview.is_some()
            || said.rating.is_some()
            || !genres.is_empty()
            || details
                != TitleDetails {
                    revision: TitleDetails::REVISION,
                    ..TitleDetails::default()
                };
        anything.then(|| TitleMetadata {
            provider: ProviderId::Files,
            remote_id: String::new(),
            name: name.unwrap_or_else(|| title.name.clone()),
            original_name: said.original_title.clone(),
            overview: said.overview.clone(),
            year: said
                .date
                .as_deref()
                .and_then(|date| date.get(..4)?.parse().ok()),
            kind: title.kind,
            poster_url: None,
            backdrop_url: None,
            logo_url: None,
            rating: said.rating,
            genres,
            episodes: None,
            url: None,
            details: Some(details),
        })
    }

    /// What is known about one file: the provider's entry for it, with what it
    /// leaves blank filled from the file. `None` when neither says anything.
    pub fn episode(
        &self,
        guide: Option<&EpisodeGuide>,
        node: &CatalogNode,
    ) -> Option<EpisodeMetadata> {
        let found = node
            .parsed
            .episode
            .and_then(|number| guide?.get(node.parsed.season, number))
            .cloned();
        let file = self.file(node);
        let nfo = self.nfo(node, Role::Nfo);
        if file.is_none() && nfo.is_none() {
            return found;
        }
        let tags = file.map(|file| &file.described);
        let either = |pick: fn(&Described) -> Option<String>| {
            nfo.and_then(pick).or_else(|| tags.and_then(pick))
        };
        let mut entry = found.unwrap_or(EpisodeMetadata {
            season: node.parsed.season,
            number: node.parsed.episode.unwrap_or_default(),
            absolute: None,
            entry_season: None,
            entry_number: None,
            name: None,
            overview: None,
            still_url: None,
            air_date: None,
            runtime: None,
            mal_id: None,
        });
        // A name the filename states stays: whoever filed it chose that one.
        if entry.name.is_none() && node.parsed.episode_title.is_none() {
            entry.name = nfo.and_then(|said| said.title.clone()).or_else(|| {
                tags.and_then(|said| said.title.clone())
                    .filter(|title| is_a_name(title, &node.name))
            });
        }
        entry.overview = entry.overview.or_else(|| either(|s| s.overview.clone()));
        entry.air_date = entry.air_date.or_else(|| either(|s| s.date.clone()));
        entry.runtime = entry
            .runtime
            .or_else(|| file.and_then(FileDetails::minutes))
            .or_else(|| nfo.and_then(|said| said.minutes));
        let anything = entry.name.is_some()
            || entry.overview.is_some()
            || entry.air_date.is_some()
            || entry.runtime.is_some()
            || entry.still_url.is_some();
        anything.then_some(entry)
    }

    /// [`Title::quality`], with what the names leave out taken from the files
    /// that have been read.
    pub fn quality(&self, title: &Title) -> Quality {
        title.quality_by(|node| {
            let stated = naming::quality(&node.name);
            let Some(read) = self.file(node).map(FileDetails::quality) else {
                return stated;
            };
            Quality {
                height: stated.height.or(read.height),
                hdr: stated.hdr || read.hdr,
                ten_bit: stated.ten_bit || read.ten_bit,
                dual_audio: stated.dual_audio || read.dual_audio,
            }
        })
    }

    /// [`FileDetails::languages_line`] of the file a title opens on.
    pub fn languages_line(&self, title: &Title) -> Option<String> {
        self.file(title.poster_node()?)?.languages_line()
    }
}

/// Fill the blanks in a provider's answer, and nothing else.
fn fill(found: &mut TitleMetadata, said: TitleMetadata) {
    found.overview = found.overview.take().or(said.overview);
    if found.genres.is_empty() {
        found.genres = said.genres;
    }
    // Not on a record with no details at all: a match run takes those for a
    // match stored before there were any.
    if let (Some(have), Some(said)) = (&mut found.details, said.details) {
        have.runtime = have.runtime.or(said.runtime);
        if have.directors.is_empty() {
            have.directors = said.directors;
        }
    }
}

/// Where in a video to look for a frame, as fractions of its length, in order.
///
/// Never the start: that is a black frame, a studio's logo or an opening's
/// title card. A frame that turns out blank — see [`is_blank`] — sends the
/// search to the next one. Each costs a block or two of download, so there are
/// three.
pub const FRAME_AT: [f64; 3] = [0.12, 0.35, 0.6];

/// Whether a frame is too plain to stand for a video: near black, near white,
/// or one flat colour. `luma` is the brightness of any even sample of it.
pub fn is_blank(luma: impl IntoIterator<Item = u8>) -> bool {
    let (mut count, mut sum, mut squares) = (0u64, 0u64, 0u64);
    for value in luma {
        let value = u64::from(value);
        count += 1;
        sum += value;
        squares += value * value;
    }
    if count == 0 {
        return true;
    }
    let mean = sum as f64 / count as f64;
    let spread = (squares as f64 / count as f64 - mean * mean)
        .max(0.0)
        .sqrt();
    spread < 6.0 || (mean < 14.0 && spread < 14.0)
}

/// [`is_blank`] over a decoded frame, four bytes a pixel, the last unused.
pub fn is_blank_rgbx(pixels: &[u8]) -> bool {
    let (pixels, _) = pixels.as_chunks::<4>();
    is_blank(pixels.iter().step_by(31).map(|&[r, g, b, _]| {
        let [r, g, b] = [r, g, b].map(u32::from);
        ((r * 299 + g * 587 + b * 114) / 1000) as u8
    }))
}

/// Whether `bytes` start like a picture every client can decode. A file named
/// `poster.jpg` is whatever somebody put there.
pub fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

#[cfg(test)]
mod tests;
