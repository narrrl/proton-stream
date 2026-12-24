//! What a Matroska or WebM file's header says about it.
//!
//! [`index`] reads the start of a file and says where the four elements that
//! describe it are; the caller fetches the ones that were not in those bytes
//! and hands each, whole, to its reader here.

use super::{Embedded, FileDetails, MAX_PICTURE_BYTES, date, genres, text};
use crate::matroska::{
    CLUSTER, EBML, INFO, SEEK_HEAD, SEGMENT, be_uint, children, element, seek_entries,
};

const TRACKS: u32 = 0x1654_AE6B;
const TAGS: u32 = 0x1254_C367;
const ATTACHMENTS: u32 = 0x1941_A469;

const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const DURATION: u32 = 0x4489;
const TITLE: u32 = 0x7BA9;

const TRACK_ENTRY: u32 = 0xAE;
const TRACK_TYPE: u32 = 0x83;
const LANGUAGE: u32 = 0x22_B59C;
const LANGUAGE_BCP47: u32 = 0x22_B59D;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const VIDEO: u32 = 0xE0;
const PIXEL_WIDTH: u32 = 0xB0;
const PIXEL_HEIGHT: u32 = 0xBA;
const COLOUR: u32 = 0x55B0;
const TRANSFER: u32 = 0x55BA;

const TAG: u32 = 0x7373;
const TARGETS: u32 = 0x63C0;
const TARGET_LEVEL: u32 = 0x68CA;
const TAG_TRACK_UID: u32 = 0x63C5;
const SIMPLE_TAG: u32 = 0x67C8;
const TAG_NAME: u32 = 0x45A3;
const TAG_STRING: u32 = 0x4487;

const ATTACHED_FILE: u32 = 0x61A7;
const FILE_NAME: u32 = 0x466E;
const FILE_MIME: u32 = 0x4660;
const FILE_DATA: u32 = 0x465C;

/// The largest `Info`, `Tracks` or `Tags` worth reading.
pub const MAX_ELEMENT_BYTES: u64 = 2 * 1024 * 1024;

/// Where the elements that describe the file start, from the start of the
/// file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Index {
    pub info: Option<u64>,
    pub tracks: Option<u64>,
    pub tags: Option<u64>,
    pub attachments: Option<u64>,
}

/// Read the start of a file. `None` when it is not Matroska.
pub fn index(bytes: &[u8]) -> Option<Index> {
    let (id, header, size) = element(bytes)?;
    if id != EBML {
        return None;
    }
    let mut at = header.checked_add(usize::try_from(size?).ok()?)?;
    let (id, header, _) = element(bytes.get(at..)?)?;
    if id != SEGMENT {
        return None;
    }
    at += header;
    let start = at as u64;
    let mut index = Index::default();
    while let Some((id, header, size)) = bytes.get(at..).and_then(element) {
        if id == CLUSTER {
            break;
        }
        index.note(id, at as u64);
        let Some(end) = size
            .and_then(|size| usize::try_from(size).ok())
            .and_then(|size| (at + header).checked_add(size))
        else {
            break;
        };
        if id == SEEK_HEAD
            && let Some(data) = bytes.get(at + header..end)
        {
            for (target, position) in seek_entries(data) {
                if let Some(position) = start.checked_add(position) {
                    index.note(target, position);
                }
            }
        }
        at = end;
    }
    Some(index)
}

impl Index {
    fn note(&mut self, id: u32, at: u64) {
        let slot = match id {
            INFO => &mut self.info,
            TRACKS => &mut self.tracks,
            TAGS => &mut self.tags,
            ATTACHMENTS => &mut self.attachments,
            _ => return,
        };
        slot.get_or_insert(at);
    }
}

/// The data of one whole element read on its own, when it is the one wanted.
fn body(bytes: &[u8], wanted: u32) -> Option<&[u8]> {
    let (id, header, size) = element(bytes)?;
    let end = header.checked_add(usize::try_from(size?).ok()?)?;
    (id == wanted).then(|| bytes.get(header..end))?
}

/// The running time and the title, from `Info`.
pub fn read_info(bytes: &[u8], details: &mut FileDetails) {
    let Some(info) = body(bytes, INFO) else {
        return;
    };
    let mut scale = 1_000_000;
    let mut duration = None;
    for (id, value) in children(info) {
        match id {
            TIMESTAMP_SCALE => scale = be_uint(value).unwrap_or(scale),
            DURATION => duration = float(value),
            TITLE => {
                details.described.title = std::str::from_utf8(value).ok().and_then(text);
            }
            _ => {}
        }
    }
    details.seconds = duration
        .map(|ticks| ticks * scale as f64 / 1e9)
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
}

fn float(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        4 => Some(f64::from(f32::from_be_bytes(bytes.try_into().ok()?))),
        8 => Some(f64::from_be_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

/// The picture and every track's language, from `Tracks`.
pub fn read_tracks(bytes: &[u8], details: &mut FileDetails) {
    let Some(tracks) = body(bytes, TRACKS) else {
        return;
    };
    for (_, track) in children(tracks).filter(|(id, _)| *id == TRACK_ENTRY) {
        let field = |wanted| {
            children(track)
                .find(|(id, _)| *id == wanted)
                .map(|(_, v)| v)
        };
        let words = |wanted| field(wanted).and_then(|value| std::str::from_utf8(value).ok());
        // A track with no language element is English by the specification, and
        // by every muxer's habit is one nobody tagged. Left out as unknown.
        let language = words(LANGUAGE_BCP47)
            .or_else(|| words(LANGUAGE))
            .unwrap_or("und")
            .trim_end_matches('\0')
            .to_owned();
        match field(TRACK_TYPE).and_then(be_uint) {
            Some(1) if details.width.is_none() => {
                let Some(video) = field(VIDEO) else { continue };
                let number = |wanted| {
                    children(video)
                        .find(|(id, _)| *id == wanted)
                        .and_then(|(_, value)| be_uint(value))
                        .and_then(|value| u32::try_from(value).ok())
                };
                details.width = number(PIXEL_WIDTH);
                details.height = number(PIXEL_HEIGHT);
                let transfer =
                    children(video)
                        .find(|(id, _)| *id == COLOUR)
                        .and_then(|(_, colour)| {
                            children(colour)
                                .find(|(id, _)| *id == TRANSFER)
                                .and_then(|(_, value)| be_uint(value))
                        });
                details.hdr = transfer.is_some_and(is_hdr_transfer);
                details.ten_bit = words(CODEC_ID)
                    .zip(field(CODEC_PRIVATE))
                    .is_some_and(|(codec, setup)| ten_bit(codec, setup));
            }
            Some(2) => details.audio.push(language),
            Some(17) => details.subtitles.push(language),
            _ => {}
        }
    }
}

/// PQ and HLG, by their numbers in ITU-T H.273.
pub(super) fn is_hdr_transfer(transfer: u64) -> bool {
    matches!(transfer, 16 | 18)
}

/// Whether a codec's setup data says ten bits a sample: HEVC's Main 10, AVC's
/// High 10, AV1's high bit depth flag.
pub(super) fn ten_bit(codec: &str, setup: &[u8]) -> bool {
    let byte = |at: usize| setup.get(at).copied().unwrap_or_default();
    match codec {
        "V_MPEGH/ISO/HEVC" | "hvc1" | "hev1" => byte(1) & 0x1F == 2,
        "V_MPEG4/ISO/AVC" | "avc1" | "avc3" => byte(1) == 110,
        "V_AV1" | "av01" => byte(2) & 0x40 != 0,
        _ => false,
    }
}

/// The words in `Tags`. Only tags about the whole file: one that names a track
/// is a muxer's statistics.
pub fn read_tags(bytes: &[u8], details: &mut FileDetails) {
    let Some(tags) = body(bytes, TAGS) else {
        return;
    };
    let said = &mut details.described;
    for (_, tag) in children(tags).filter(|(id, _)| *id == TAG) {
        let mut level = 50;
        let mut of_a_track = false;
        for (_, targets) in children(tag).filter(|(id, _)| *id == TARGETS) {
            for (id, value) in children(targets) {
                match id {
                    TARGET_LEVEL => level = be_uint(value).unwrap_or(level),
                    TAG_TRACK_UID => of_a_track |= be_uint(value).unwrap_or_default() != 0,
                    _ => {}
                }
            }
        }
        // 50 is the episode or the film. Above it is the season and the show,
        // which hold a title that is not this file's.
        if of_a_track || level > 50 {
            continue;
        }
        for (_, simple) in children(tag).filter(|(id, _)| *id == SIMPLE_TAG) {
            let field = |wanted| {
                children(simple)
                    .find(|(id, _)| *id == wanted)
                    .and_then(|(_, value)| std::str::from_utf8(value).ok())
                    .map(|value| value.trim_end_matches('\0'))
            };
            let (Some(name), Some(value)) = (field(TAG_NAME), field(TAG_STRING)) else {
                continue;
            };
            said.take(&name.to_ascii_uppercase(), value);
        }
    }
}

impl super::Described {
    /// Keep one named tag. The first to say something wins, except that a real
    /// synopsis beats a comment.
    fn take(&mut self, name: &str, value: &str) {
        match name {
            "TITLE" => self.title = self.title.take().or_else(|| text(value)),
            "SYNOPSIS" => self.overview = text(value).or(self.overview.take()),
            "DESCRIPTION" | "SUMMARY" => {
                self.overview = self.overview.take().or_else(|| text(value));
            }
            "DATE_RELEASED" | "DATE" | "DATE_RECORDED" => {
                self.date = self.date.take().or_else(|| date(value));
            }
            "GENRE" => self.genres.extend(genres(value)),
            "DIRECTOR" => self.directors.extend(text(value)),
            "PRODUCTION_STUDIO" => self.studios.extend(text(value)),
            _ => {}
        }
    }
}

/// One attached file's header, and where the next one starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub data: Option<Embedded>,
    /// Bytes from this element's start to the next one's.
    pub length: u64,
}

/// How much of an attached file to fetch to read its header.
pub const ATTACHMENT_HEAD_BYTES: u64 = 1024;

/// Where the first attached file starts, and where the last one ends, from the
/// header of an `Attachments` element at `at`.
pub fn attachments_span(bytes: &[u8], at: u64) -> Option<(u64, u64)> {
    let (id, header, size) = element(bytes)?;
    if id != ATTACHMENTS {
        return None;
    }
    let first = at.checked_add(header as u64)?;
    Some((first, first.checked_add(size?)?))
}

/// The attached file whose element starts at `at`, from its first bytes. Its
/// data is not needed: that is the font or the picture itself.
///
/// Anything else there comes back with nothing but its length, to be stepped
/// over: FFmpeg writes a checksum in front of the first file.
pub fn attachment(bytes: &[u8], at: u64) -> Option<Attachment> {
    let (id, header, size) = element(bytes)?;
    let mut found = Attachment {
        name: String::new(),
        mime: String::new(),
        data: None,
        length: size?.checked_add(header as u64)?,
    };
    if id != ATTACHED_FILE {
        return Some(found);
    }
    let mut cursor = header;
    while let Some((id, header, size)) = bytes.get(cursor..).and_then(element) {
        let length = size?;
        let body = cursor + header;
        if id == FILE_DATA {
            found.data = Some(Embedded {
                offset: at.checked_add(body as u64)?,
                length,
            });
        }
        let Some(end) = usize::try_from(length)
            .ok()
            .and_then(|length| body.checked_add(length))
        else {
            break;
        };
        let words = || {
            bytes
                .get(body..end)
                .and_then(|value| std::str::from_utf8(value).ok())
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        match id {
            FILE_NAME => found.name = words(),
            FILE_MIME => found.mime = words(),
            _ => {}
        }
        cursor = end;
    }
    Some(found)
}

impl Attachment {
    /// The picture, when it is one, and whether it is the upright cover rather
    /// than one of the others the Matroska guidelines name (`small_cover`,
    /// `cover_land`).
    pub fn picture(&self) -> Option<(Embedded, bool)> {
        let data = self
            .data
            .filter(|data| (1..=MAX_PICTURE_BYTES).contains(&data.length))?;
        self.mime
            .starts_with("image/")
            .then(|| (data, self.name.starts_with("cover.")))
    }

    /// The font, when it is one: by its type, or by its name for a file muxed
    /// without the right one. The same rule as mpv's.
    pub fn font(&self) -> Option<Embedded> {
        const TYPES: [&str; 10] = [
            "application/x-truetype-font",
            "application/vnd.ms-opentype",
            "application/x-font-otf",
            "application/x-font-ttf",
            "application/x-font",
            "application/font-sfnt",
            "font/collection",
            "font/otf",
            "font/sfnt",
            "font/ttf",
        ];
        const ENDINGS: [&str; 4] = [".ttf", ".ttc", ".otf", ".otc"];
        let is_font = TYPES.contains(&self.mime.as_str())
            || ENDINGS.iter().any(|ending| self.name.ends_with(ending));
        self.data.filter(|data| is_font && data.length > 0)
    }
}
