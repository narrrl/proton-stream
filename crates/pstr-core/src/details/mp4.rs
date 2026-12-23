//! What an MP4 or QuickTime file's `moov` box says about it.
//!
//! `moov` is at the front of a file written for streaming and at the end of one
//! that was not, so the caller walks the top-level boxes by their headers —
//! [`top_box`] — and hands the whole `moov` to [`read_moov`].

use super::mkv::{is_hdr_transfer, ten_bit};
use super::{Embedded, FileDetails, MAX_PICTURE_BYTES, date, genres, text};

/// The largest `moov` worth reading. It holds an index of every sample, so a
/// long film's runs to several megabytes.
pub const MAX_MOOV_BYTES: u64 = 24 * 1024 * 1024;

/// How much of a box to fetch to read its header.
pub const BOX_HEAD_BYTES: u64 = 16;

/// How many top-level boxes to walk before giving up on finding `moov`.
pub const MAX_TOP_BOXES: usize = 24;

/// A top-level box: its type, and its whole length. `None` for bytes that are
/// not a box. A box that runs to the end of the file has `u64::MAX`.
pub fn top_box(bytes: &[u8]) -> Option<([u8; 4], u64)> {
    let (kind, header, length) = head(bytes)?;
    match length {
        Some(length) => (length >= header as u64).then_some((kind, length)),
        None => Some((kind, u64::MAX)),
    }
}

/// Whether a file that starts with these bytes is one of the family.
pub fn is_mp4(bytes: &[u8]) -> bool {
    top_box(bytes)
        .is_some_and(|(kind, _)| matches!(&kind, b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"))
}

/// Type, header length and whole length — `None` for "to the end".
fn head(bytes: &[u8]) -> Option<([u8; 4], usize, Option<u64>)> {
    let short = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    let kind: [u8; 4] = bytes.get(4..8)?.try_into().ok()?;
    match short {
        0 => Some((kind, 8, None)),
        1 => {
            let long = u64::from_be_bytes(bytes.get(8..16)?.try_into().ok()?);
            Some((kind, 16, Some(long)))
        }
        short => Some((kind, 8, Some(u64::from(short)))),
    }
}

/// The boxes in `data`: type, where the body starts in `data`, and the body.
/// Stops at the first that is not whole.
fn boxes(data: &[u8]) -> impl Iterator<Item = ([u8; 4], usize, &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let (kind, header, length) = head(data.get(at..)?)?;
        let end = match length {
            Some(length) => at.checked_add(usize::try_from(length).ok()?)?,
            None => data.len(),
        };
        let start = at.checked_add(header)?;
        let body = data.get(start..end)?;
        at = end;
        Some((kind, start, body))
    })
}

fn child<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Option<(usize, &'a [u8])> {
    boxes(data)
        .find(|(kind, ..)| kind == wanted)
        .map(|(_, at, body)| (at, body))
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        data.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Read a whole `moov` box, header included, that starts at `at` in its file.
pub fn read_moov(bytes: &[u8], at: u64, details: &mut FileDetails) {
    let Some((moov_at, moov)) = child(bytes, b"moov") else {
        return;
    };
    if let Some((_, header)) = child(moov, b"mvhd") {
        details.seconds = running_time(header);
    }
    for (_, _, track) in boxes(moov).filter(|(kind, ..)| kind == b"trak") {
        if let Some((_, media)) = child(track, b"mdia") {
            read_media(media, details);
        }
    }
    let tags = child(moov, b"udta").and_then(|(udta_at, udta)| {
        let (meta_at, meta) = child(udta, b"meta")?;
        // ISO gives `meta` a version before its boxes; QuickTime does not.
        let skip = if meta.get(4..8) == Some(b"hdlr") {
            0
        } else {
            4
        };
        let (list_at, list) = child(meta.get(skip..)?, b"ilst")?;
        let offset = moov_at + udta_at + meta_at + skip + list_at;
        Some((at.checked_add(offset as u64)?, list))
    });
    if let Some((list_at, list)) = tags {
        read_tags(list, list_at, details);
    }
}

fn running_time(header: &[u8]) -> Option<f64> {
    let (scale, ticks) = match header.first()? {
        0 => (u32_at(header, 12)?, u64::from(u32_at(header, 16)?)),
        _ => (u32_at(header, 20)?, u64_at(header, 24)?),
    };
    (scale > 0 && ticks > 0).then(|| ticks as f64 / f64::from(scale))
}

fn read_media(media: &[u8], details: &mut FileDetails) {
    let Some(handler) = child(media, b"hdlr").and_then(|(_, body)| body.get(8..12)) else {
        return;
    };
    match handler {
        b"soun" => details.audio.push(language(media)),
        b"sbtl" | b"subt" | b"clcp" => details.subtitles.push(language(media)),
        b"vide" if details.width.is_none() => {
            let entry = child(media, b"minf")
                .and_then(|(_, minf)| child(minf, b"stbl"))
                .and_then(|(_, stbl)| child(stbl, b"stsd"))
                // A version and a count come before the first entry.
                .and_then(|(_, stsd)| boxes(stsd.get(8..)?).next());
            let Some((codec, _, entry)) = entry else {
                return;
            };
            details.width = u16_at(entry, 24).map(u32::from);
            details.height = u16_at(entry, 26).map(u32::from);
            // The fixed part of a video entry; its own boxes follow.
            let Some(extra) = entry.get(78..) else {
                return;
            };
            let codec = std::str::from_utf8(&codec).unwrap_or_default();
            for (kind, _, body) in boxes(extra) {
                match &kind {
                    b"hvcC" | b"avcC" | b"av1C" => details.ten_bit = ten_bit(codec, body),
                    b"colr" if body.starts_with(b"nclx") => {
                        details.hdr =
                            u16_at(body, 6).is_some_and(|value| is_hdr_transfer(value.into()));
                    }
                    b"dvcC" | b"dvvC" => details.hdr = true,
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// The track's language: three letters packed five bits each.
fn language(media: &[u8]) -> String {
    child(media, b"mdhd")
        .and_then(|(_, header)| u16_at(header, if header.first()? == &0 { 20 } else { 32 }))
        // Below this it is a code of the old Macintosh list.
        .filter(|packed| *packed >= 0x400)
        .map(|packed| {
            [10, 5, 0]
                .into_iter()
                .map(|shift| char::from(((packed >> shift) & 0x1F) as u8 + 0x60))
                .collect::<String>()
        })
        .filter(|tag| tag.bytes().all(|b| b.is_ascii_lowercase()))
        .unwrap_or_else(|| "und".into())
}

/// The iTunes-style tags, from an `ilst` whose body starts at `at` in its file.
fn read_tags(list: &[u8], at: u64, details: &mut FileDetails) {
    let said = &mut details.described;
    for (name, item_at, item) in boxes(list) {
        let Some((data_at, data)) = child(item, b"data") else {
            continue;
        };
        // A type and a locale come before the value.
        let Some(value) = data.get(8..) else { continue };
        if &name == b"covr" {
            let length = value.len() as u64;
            let offset = at.checked_add((item_at + data_at + 8) as u64);
            if super::is_picture(value)
                && length <= MAX_PICTURE_BYTES
                && details.cover.is_none()
                && let Some(offset) = offset
            {
                details.cover = Some(Embedded { offset, length });
            }
            continue;
        }
        let Ok(value) = std::str::from_utf8(value) else {
            continue;
        };
        match &name {
            b"\xa9nam" => said.title = text(value),
            // The long description where there is one.
            b"ldes" => said.overview = text(value).or(said.overview.take()),
            b"desc" => said.overview = said.overview.take().or_else(|| text(value)),
            b"\xa9day" => said.date = date(value),
            b"\xa9gen" => said.genres.extend(genres(value)),
            b"\xa9dir" => said.directors.extend(text(value)),
            _ => {}
        }
    }
}
