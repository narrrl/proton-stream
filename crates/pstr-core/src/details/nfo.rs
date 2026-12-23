//! The `.nfo` Kodi, Jellyfin and the tools around them keep beside a video.
//!
//! XML with one element per fact. A scene release's `.nfo` is a page of ASCII
//! art under the same name, and is no error: [`read`] answers `None`.

use quick_xml::Reader;
use quick_xml::events::Event;

use super::{Described, date, genres, text};
use crate::metadata::CastMember;

/// The largest `.nfo` worth reading.
pub const MAX_BYTES: u64 = 512 * 1024;

/// How many people of a cast are kept, as many as a provider's.
const MAX_CAST: usize = 10;

/// What an `.nfo` says, or `None` when it is not one of these or says nothing.
pub fn read(bytes: &[u8]) -> Option<Described> {
    let source = String::from_utf8_lossy(bytes);
    let source = source.trim_start_matches('\u{feff}').trim_start();
    if !source.starts_with('<') {
        return None;
    }
    let mut reader = Reader::from_str(source);
    // Files written by hand forget a closing tag; what was read before it
    // still counts.
    reader.config_mut().check_end_names = false;

    let mut said = Described::default();
    let mut path: Vec<String> = Vec::new();
    let mut value = String::new();
    let mut actor = CastMember::default();
    // Kodi keeps every site's score, the default one marked; the old form was
    // a bare number.
    let mut scale = 10.0f32;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).to_lowercase();
                if path.is_empty()
                    && !matches!(
                        name.as_str(),
                        "movie" | "tvshow" | "episodedetails" | "musicvideo" | "video"
                    )
                {
                    return None;
                }
                if name == "rating" {
                    scale = start
                        .try_get_attribute("max")
                        .ok()
                        .flatten()
                        .and_then(|max| String::from_utf8_lossy(&max.value).parse().ok())
                        .filter(|max: &f32| *max > 0.0)
                        .unwrap_or(10.0);
                }
                if name == "actor" {
                    actor = CastMember::default();
                }
                path.push(name);
                value.clear();
            }
            Event::Text(part) => value.push_str(&part.decode().unwrap_or_default()),
            Event::CData(part) => value.push_str(&part.decode().unwrap_or_default()),
            Event::GeneralRef(reference) => match reference.resolve_char_ref() {
                Ok(Some(character)) => value.push(character),
                _ => value.push_str(match reference.as_ref() {
                    b"amp" => "&",
                    b"lt" => "<",
                    b"gt" => ">",
                    b"quot" => "\"",
                    b"apos" => "'",
                    _ => "",
                }),
            },
            Event::End(_) => {
                let stated = text(&value);
                value.clear();
                let Some(name) = path.pop() else { break };
                if name == "actor" {
                    if said.cast.len() < MAX_CAST
                        && (actor.actor.is_some() || !actor.character.is_empty())
                    {
                        said.cast.push(std::mem::take(&mut actor));
                    }
                    if path.is_empty() {
                        break;
                    }
                    continue;
                }
                if let Some(stated) = stated {
                    let within: Vec<&str> = path.iter().skip(1).map(String::as_str).collect();
                    match within.as_slice() {
                        [] => said.keep(&name, stated),
                        ["actor"] => match name.as_str() {
                            "name" => actor.actor = Some(stated),
                            "role" => actor.character = stated,
                            _ => {}
                        },
                        ["ratings", "rating"] if name == "value" && said.rating.is_none() => {
                            said.rating = score(&stated, scale);
                        }
                        _ => {}
                    }
                }
                if path.is_empty() {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    (said != Described::default()).then_some(said)
}

fn score(stated: &str, scale: f32) -> Option<f32> {
    let value: f32 = stated.replace(',', ".").parse().ok()?;
    let value = value / scale * 10.0;
    (value > 0.0 && value <= 10.0).then_some(value)
}

impl Described {
    /// Keep one element of the root.
    fn keep(&mut self, name: &str, stated: String) {
        match name {
            "title" => self.title = Some(stated),
            "originaltitle" => self.original_title = Some(stated),
            "plot" => self.overview = Some(stated),
            "outline" => self.overview = self.overview.take().or(Some(stated)),
            "premiered" | "aired" | "releasedate" => self.date = date(&stated).or(self.date.take()),
            "year" => self.date = self.date.take().or_else(|| date(&stated)),
            "runtime" => {
                self.minutes = stated
                    .split_whitespace()
                    .next()
                    .and_then(|minutes| minutes.parse().ok())
                    .filter(|minutes| *minutes > 0);
            }
            "genre" => {
                for genre in genres(&stated) {
                    if !self.genres.contains(&genre) {
                        self.genres.push(genre);
                    }
                }
            }
            "director" => self.directors.push(stated),
            "studio" => self.studios.push(stated),
            "rating" => self.rating = self.rating.or_else(|| score(&stated, 10.0)),
            _ => {}
        }
    }
}
