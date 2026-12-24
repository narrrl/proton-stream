//! Pictures and details out of a library's own files, fetched when asked for.
//!
//! What a title shows when no provider described it: see
//! [`pstr_core::details`] for what is read and how it is laid over the library.
//! This module is the fetching, and its one concern is to download as little as
//! will do. In order, cheapest first:
//!
//! 1. the pictures already kept on this device;
//! 2. a picture beside the video — `poster.jpg` — which is one small file;
//! 3. Proton's own thumbnail, which is smaller still but which most shares do
//!    not have, and which is passed over when it is blank;
//! 4. the cover inside the video, for a block or two of it;
//! 5. a frame of the video, for two or three blocks more.
//!
//! The last two read the video itself, and a block is 4 MiB. They run two at a
//! time at most, only for what somebody is looking at, once per file, and not
//! at all where [`Reading`] says otherwise.
//!
//! Nothing here goes anywhere but to the share the video is in.

use std::collections::HashSet;
use std::future::Future;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use futures::StreamExt;
use parking_lot::Mutex;
use pstr_core::catalog::{Catalog, CatalogNode};
use pstr_core::details::{self, Companion, Embedded, FileDetails, Role, mkv, mp4, nfo};
use pstr_core::pictures::PictureStore;
use tokio::sync::Semaphore;

use crate::{Error, Result, VideoStream};

/// The variant pictures are kept under: sized for a card.
pub const VARIANT: &str = "card";

/// How many videos are read at once for their details or a frame.
const READING_AT_ONCE: usize = 2;

/// How many videos' `.nfo` files are looked at together.
const NFOS_AT_ONCE: usize = 4;

/// How much of a video's start is read for its details. Always inside the
/// first block, so asking for more would cost nothing — but be copied.
const HEAD_BYTES: u64 = 256 * 1024;

/// How far into a file's attachments to look for the cover. They are mostly
/// fonts, tens of megabytes of them, and a cover past the first few is not
/// worth downloading them for.
const ATTACHMENTS_REACH: u64 = 8 * 1024 * 1024;
const MAX_ATTACHMENTS: usize = 64;

/// The most a file's fonts may take together. They are held in memory, and a
/// TV has little of it. A font that would go past this is left out.
const MAX_FONTS_BYTES: u64 = 96 * 1024 * 1024;
const MAX_FONTS: usize = 512;

/// How the shares are reached. Each front end has its own connection, its own
/// way of renewing a session and its own offline files.
///
/// A trait over "a share and a file" rather than the Drive client, so that a
/// library whose videos come from somewhere else can answer it too.
#[async_trait]
pub trait FileAccess: Send + Sync {
    /// A file, readable at any offset.
    async fn open(&self, share_id: &str, volume_id: &str, link_id: &str) -> Result<VideoStream>;

    /// The thumbnail the share keeps for a file, encoded.
    async fn thumbnail(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> Result<Option<Vec<u8>>>;
}

/// Takes a frame out of a video.
#[async_trait]
pub trait FrameGrabber: Send + Sync {
    /// An encoded picture of a frame at one of [`details::FRAME_AT`], the first
    /// that is not blank. `None` when the video decodes to no picture at all,
    /// which is remembered; an error is not, and the video is tried again.
    async fn grab(&self, video: VideoStream) -> Result<Option<Vec<u8>>>;
}

/// Whether videos may be read for pictures and details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Reading {
    #[default]
    On = 0,
    /// Not on this connection. What was not found is asked for again later.
    Paused = 1,
    /// The viewer turned it off.
    Off = 2,
}

/// Which picture of a video is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picture {
    /// The cover of the title the video stands for.
    Poster,
    /// The wide picture of that title.
    Backdrop,
    /// What this one video looks like.
    Still,
}

impl Picture {
    /// The key it is kept under. A still keeps the key Proton's thumbnails have
    /// always had, so the ones already on the device are found.
    pub fn key(self, share_id: &str, link_id: &str) -> String {
        match self {
            Self::Still => format!("{share_id}-{link_id}"),
            Self::Poster => format!("{share_id}-{link_id}#poster"),
            Self::Backdrop => format!("{share_id}-{link_id}#backdrop"),
        }
    }
}

/// A picture that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What it is: a poster that was asked for may be a still standing in.
    pub picture: Picture,
    /// Encoded.
    pub bytes: Vec<u8>,
}

fn found_as(picture: Picture) -> impl Fn(Option<Vec<u8>>) -> Option<Found> {
    move |bytes| bytes.map(|bytes| Found { picture, bytes })
}

/// Whether an encoded picture is too plain to stand for a video. One that does
/// not decode is not: that is for whoever draws it to find out.
async fn is_blank(bytes: &[u8]) -> bool {
    let bytes = bytes.to_vec();
    tokio::task::spawn_blocking(move || {
        image::load_from_memory(&bytes)
            .is_ok_and(|picture| details::is_blank_rgbx(&picture.to_rgba8()))
    })
    .await
    .unwrap_or(false)
}

/// Reads pictures and details, and remembers what it read.
pub struct Files {
    catalog: Arc<Mutex<Catalog>>,
    store: Arc<PictureStore>,
    /// Unset where nothing can decode a video.
    frames: OnceLock<Arc<dyn FrameGrabber>>,
    reading: AtomicU8,
    /// Small downloads in flight: thumbnails, posters, `.nfo` files.
    small: Semaphore,
    videos: Semaphore,
    /// Files whose share has no thumbnail worth showing, so it is not asked
    /// again while reading is paused. For the session only: an upload can add one.
    no_thumbnail: Mutex<HashSet<String>>,
    /// Something was read that the library on screen does not show yet, and
    /// whether anybody has said they will show it.
    news: AtomicBool,
    settling: AtomicBool,
}

impl Files {
    /// `small` is how many small downloads may run at once.
    pub fn new(catalog: Arc<Mutex<Catalog>>, store: Arc<PictureStore>, small: usize) -> Self {
        Self {
            catalog,
            store,
            frames: OnceLock::new(),
            reading: AtomicU8::new(Reading::On as u8),
            small: Semaphore::new(small),
            videos: Semaphore::new(READING_AT_ONCE),
            no_thumbnail: Mutex::default(),
            news: AtomicBool::new(false),
            settling: AtomicBool::new(false),
        }
    }

    /// Take frames with `frames` from here on. The first one set stays.
    pub fn set_frames(&self, frames: Arc<dyn FrameGrabber>) {
        let _ = self.frames.set(frames);
    }

    pub fn set_reading(&self, reading: Reading) {
        self.reading.store(reading as u8, Ordering::Relaxed);
    }

    pub fn reading(&self) -> Reading {
        match self.reading.load(Ordering::Relaxed) {
            0 => Reading::On,
            1 => Reading::Paused,
            _ => Reading::Off,
        }
    }

    /// Whether something was read since the last call that the library should be
    /// read again for. The first to be told is to call [`Self::take_settled`]
    /// after a pause; until then nobody else is told, so a burst of files ends
    /// in one reload.
    pub fn take_news(&self) -> bool {
        self.news.load(Ordering::Acquire) && !self.settling.swap(true, Ordering::AcqRel)
    }

    /// End the pause [`Self::take_news`] began. Returns whether to reload.
    pub fn take_settled(&self) -> bool {
        self.settling.store(false, Ordering::Release);
        self.news.swap(false, Ordering::AcqRel)
    }

    /// Store what was read from one file.
    fn store_details(
        &self,
        share_id: &str,
        link_id: &str,
        revision_id: Option<&str>,
        details: &FileDetails,
    ) -> Result<()> {
        let news = self
            .catalog
            .lock()
            .set_file_details(share_id, link_id, revision_id, details)
            .map_err(source)?;
        if news && *details != FileDetails::default() {
            self.news.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// Keep `bytes` in place of the picture [`Self::picture`] returned: a front
    /// end that scaled it down saves the next launch from decoding the original.
    pub async fn keep(&self, picture: Picture, share_id: &str, link_id: &str, bytes: &[u8]) {
        self.store
            .put(&picture.key(share_id, link_id), VARIANT, bytes)
            .await;
    }

    /// A picture of `node`, encoded. `None` means there is none, and is worth
    /// remembering; an error means it could not be found out now.
    pub async fn picture(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
        picture: Picture,
    ) -> Result<Option<Found>> {
        if picture == Picture::Still {
            return self.still(access, node).await.map(found_as(picture));
        }
        let key = picture.key(&node.share_id, &node.link_id);
        if let Some(kept) = self.kept(&key).await {
            return Ok(Some(Found {
                picture,
                bytes: kept,
            }));
        }
        let found = match picture {
            Picture::Poster => self.poster(access, node).await?,
            _ => self
                .beside(access, node, Role::Backdrop)
                .await
                .map(found_as(picture))?,
        };
        // A still that stands in for a poster is kept as the still it is, so a
        // cover found later is not hidden behind it.
        if let Some(found) = found.as_ref().filter(|found| found.picture == picture) {
            self.store.put(&key, VARIANT, &found.bytes).await;
        }
        Ok(found)
    }

    async fn kept(&self, key: &str) -> Option<Vec<u8>> {
        self.store
            .get(key, VARIANT)
            .await
            .filter(|bytes| !bytes.is_empty())
    }

    async fn poster(&self, access: &dyn FileAccess, node: &CatalogNode) -> Result<Option<Found>> {
        if let Some(found) = self.beside(access, node, Role::Poster).await? {
            return Ok(found_as(Picture::Poster)(Some(found)));
        }
        // Already read, or about to be: the cover inside costs little now.
        // Otherwise a thumbnail comes first — reading a whole library's covers
        // to replace pictures it already has is not worth the download.
        let mut known = self.known(node)?;
        if known.is_none() {
            if let Some(found) = self.small_still(access, node).await? {
                return Ok(found_as(Picture::Still)(Some(found)));
            }
            known = self.details(access, node).await?;
        }
        if let Some(cover) = known.and_then(|known| known.cover)
            && self.reading() == Reading::On
            && let Some(found) = self.embedded(access, node, cover).await?
        {
            return Ok(found_as(Picture::Poster)(Some(found)));
        }
        self.still(access, node).await.map(found_as(Picture::Still))
    }

    /// What this one video looks like, kept once found.
    async fn still(&self, access: &dyn FileAccess, node: &CatalogNode) -> Result<Option<Vec<u8>>> {
        if let Some(found) = self.small_still(access, node).await? {
            return Ok(Some(found));
        }
        let found = self.still_inside(access, node).await?;
        if let Some(bytes) = &found {
            self.keep(Picture::Still, &node.share_id, &node.link_id, bytes)
                .await;
        }
        Ok(found)
    }

    /// A frame of the video, or failing that its cover.
    async fn still_inside(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
    ) -> Result<Option<Vec<u8>>> {
        match self.reading() {
            Reading::On => {}
            Reading::Off => return Ok(None),
            Reading::Paused => return Err(paused()),
        }
        let Some(details) = self.details(access, node).await? else {
            return Ok(None);
        };
        if !details.no_frame
            && let Some(frames) = self.frames.get()
        {
            let grabbed = {
                let _permit = self.videos.acquire().await.map_err(source)?;
                let video = open(access, node).await?;
                frames.grab(video).await?
            };
            if grabbed.is_some() {
                return Ok(grabbed);
            }
            self.store_details(
                &node.share_id,
                &node.link_id,
                node.active_revision_id.as_deref(),
                &FileDetails {
                    no_frame: true,
                    ..details.clone()
                },
            )?;
        }
        match details.cover {
            Some(cover) => self.embedded(access, node, cover).await,
            None => Ok(None),
        }
    }

    /// The stills that cost no reading of the video, kept once found.
    async fn small_still(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
    ) -> Result<Option<Vec<u8>>> {
        let key = Picture::Still.key(&node.share_id, &node.link_id);
        if let Some(kept) = self.kept(&key).await
            // From before blank thumbnails were passed over. Once the video has
            // been read, the picture kept is the best there is.
            && (self.known(node)?.is_some() || !is_blank(&kept).await)
        {
            return Ok(Some(kept));
        }
        let mut found = self.beside(access, node, Role::Still).await?;
        if found.is_none() && !self.no_thumbnail.lock().contains(&key) {
            let _permit = self.small.acquire().await.map_err(source)?;
            found = access
                .thumbnail(&node.share_id, &node.volume_id, &node.link_id)
                .await?
                .filter(|bytes| !bytes.is_empty());
            // Often the first frame, and so often black.
            if let Some(bytes) = &found
                && is_blank(bytes).await
            {
                found = None;
            }
            if found.is_none() {
                self.no_thumbnail.lock().insert(key);
            }
        }
        if let Some(bytes) = &found {
            self.keep(Picture::Still, &node.share_id, &node.link_id, bytes)
                .await;
        }
        Ok(found)
    }

    /// The picture beside `node` in `role`, when there is one and it is one.
    async fn beside(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
        role: Role,
    ) -> Result<Option<Vec<u8>>> {
        let companions = self.companions(node)?;
        let Some(companion) = companions.iter().find(|found| found.role == role) else {
            return Ok(None);
        };
        Ok(self
            .whole(access, companion, details::MAX_PICTURE_BYTES)
            .await?
            .filter(|bytes| details::is_picture(bytes)))
    }

    /// A whole small file, unless it is larger than `cap`.
    async fn whole(
        &self,
        access: &dyn FileAccess,
        file: &Companion,
        cap: u64,
    ) -> Result<Option<Vec<u8>>> {
        let _permit = self.small.acquire().await.map_err(source)?;
        let stream = access
            .open(&file.share_id, &file.volume_id, &file.link_id)
            .await?;
        let size = stream.size();
        if size == 0 || size > cap {
            return Ok(None);
        }
        stream.read_range(0, size).await.map(Some)
    }

    async fn embedded(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
        at: Embedded,
    ) -> Result<Option<Vec<u8>>> {
        let _permit = self.videos.acquire().await.map_err(source)?;
        let video = open(access, node).await?;
        let bytes = video.read_range(at.offset, at.length).await?;
        Ok(details::is_picture(&bytes).then_some(bytes))
    }

    fn companions(&self, node: &CatalogNode) -> Result<Vec<Companion>> {
        self.catalog
            .lock()
            .companions(&node.share_id, &node.link_id)
            .map_err(source)
    }

    fn known(&self, node: &CatalogNode) -> Result<Option<FileDetails>> {
        self.catalog
            .lock()
            .file_details(
                &node.share_id,
                &node.link_id,
                node.active_revision_id.as_deref(),
            )
            .map_err(source)
    }

    /// What `node` says about itself, read once per revision. `None` when it
    /// has not been read and may not be now.
    pub async fn details(
        &self,
        access: &dyn FileAccess,
        node: &CatalogNode,
    ) -> Result<Option<FileDetails>> {
        if let Some(known) = self.known(node)? {
            return Ok(Some(known));
        }
        match self.reading() {
            Reading::On => {}
            Reading::Off => return Ok(None),
            Reading::Paused => return Err(paused()),
        }
        let _permit = self.videos.acquire().await.map_err(source)?;
        // Read by whoever held the permit before this.
        if let Some(known) = self.known(node)? {
            return Ok(Some(known));
        }
        let video = open(access, node).await?;
        let found = read_details(video.size(), |offset, length| {
            video.read_range(offset, length)
        })
        .await?;
        self.store_details(
            &node.share_id,
            &node.link_id,
            node.active_revision_id.as_deref(),
            &found,
        )?;
        Ok(Some(found))
    }

    /// Read everything there is to say about `node`: the `.nfo` files beside
    /// it, and the video. Whether any of it is news is [`Self::take_news`].
    ///
    /// Returns whether a cover turned up in the video just now, which may be a
    /// better poster than the one that was found without it.
    pub async fn describe(&self, access: &dyn FileAccess, node: &CatalogNode) -> Result<bool> {
        self.read_nfo(access, node).await?;
        if self.reading() != Reading::On || self.known(node)?.is_some() {
            return Ok(false);
        }
        let read = self.details(access, node).await?;
        Ok(read.is_some_and(|details| details.cover.is_some()))
    }

    /// The `.nfo` files beside each of `nodes`: small files, a few at a time.
    /// One that fails is left for next time.
    pub async fn read_nfos(&self, access: &dyn FileAccess, nodes: &[CatalogNode]) {
        futures::stream::iter(nodes)
            .for_each_concurrent(NFOS_AT_ONCE, |node| async move {
                if let Err(error) = self.read_nfo(access, node).await {
                    tracing::debug!("read the nfo of {}: {error}", node.link_id);
                }
            })
            .await;
    }

    /// The `.nfo` files beside `node`, each read once per revision.
    async fn read_nfo(&self, access: &dyn FileAccess, node: &CatalogNode) -> Result<()> {
        if self.reading() == Reading::Off {
            return Ok(());
        }
        for companion in self.companions(node)? {
            if !matches!(companion.role, Role::Nfo | Role::ShowNfo) {
                continue;
            }
            let revision = companion.revision_id.as_deref();
            let read = self
                .catalog
                .lock()
                .file_details(&companion.share_id, &companion.link_id, revision)
                .map_err(source)?;
            if read.is_some() {
                continue;
            }
            // Kept even when it says nothing, so it is not fetched again.
            let described = self
                .whole(access, &companion, nfo::MAX_BYTES)
                .await?
                .and_then(|bytes| nfo::read(&bytes))
                .unwrap_or_default();
            self.store_details(
                &companion.share_id,
                &companion.link_id,
                revision,
                &FileDetails {
                    described,
                    ..FileDetails::default()
                },
            )?;
        }
        Ok(())
    }
}

async fn open(access: &dyn FileAccess, node: &CatalogNode) -> Result<VideoStream> {
    access
        .open(&node.share_id, &node.volume_id, &node.link_id)
        .await
}

fn source(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Source(Box::new(error))
}

fn paused() -> Error {
    Error::NotFound("reading videos is paused on this connection".into())
}

/// Read a video's details through `read`, which answers a range of it.
///
/// Whatever is damaged or missing is left blank: a file that says nothing is
/// an ordinary answer. Only a read that fails is an error.
pub async fn read_details<R, Fut>(size: u64, read: R) -> Result<FileDetails>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    let mut found = FileDetails::default();
    let head = read(0, HEAD_BYTES.min(size)).await?;
    if let Some(index) = mkv::index(&head) {
        read_matroska(size, &head, index, &read, &mut found).await?;
    } else if mp4::is_mp4(&head) {
        read_mp4(size, &head, &read, &mut found).await?;
    }
    Ok(found)
}

async fn read_matroska<R, Fut>(
    size: u64,
    head: &[u8],
    index: mkv::Index,
    read: &R,
    found: &mut FileDetails,
) -> Result<()>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    type Reader = fn(&[u8], &mut FileDetails);
    for (at, take) in [
        (index.info, mkv::read_info as Reader),
        (index.tracks, mkv::read_tracks),
        (index.tags, mkv::read_tags),
    ] {
        let Some(at) = at.filter(|at| *at < size) else {
            continue;
        };
        if let Some(bytes) = element_at(size, head, at, read).await? {
            take(&bytes, found);
        }
    }

    let Some(at) = index.attachments.filter(|at| *at < size) else {
        return Ok(());
    };
    let mut any = None;
    each_attachment(size, at, ATTACHMENTS_REACH, MAX_ATTACHMENTS, read, |file| {
        if let Some((picture, cover)) = file.picture() {
            if cover {
                any = Some(picture);
                return ControlFlow::Break(());
            }
            any = any.or(Some(picture));
        }
        ControlFlow::Continue(())
    })
    .await?;
    found.cover = any;
    Ok(())
}

/// Hand `take` the header of each attached file, from the `Attachments`
/// element at `at`, until it has seen enough: at most `most` files, none
/// starting further than `reach` into them.
async fn each_attachment<R, Fut>(
    size: u64,
    at: u64,
    reach: u64,
    most: usize,
    read: &R,
    mut take: impl FnMut(mkv::Attachment) -> ControlFlow<()>,
) -> Result<()>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    let Some((mut at, end)) = mkv::attachments_span(&read(at, 12).await?, at) else {
        return Ok(());
    };
    let reach = end.min(size).min(at.saturating_add(reach));
    for _ in 0..most {
        if at >= reach {
            break;
        }
        let bytes = read(at, mkv::ATTACHMENT_HEAD_BYTES.min(size - at)).await?;
        let Some(file) = mkv::attachment(&bytes, at) else {
            break;
        };
        at = at.saturating_add(file.length);
        if take(file).is_break() {
            break;
        }
    }
    Ok(())
}

/// Read the fonts attached to a video through `read`, which answers a range of
/// it, and hand each to `take` with its file name. A file without any, or one
/// that is not Matroska, is an ordinary answer.
///
/// For the one player that draws styled subtitles without mpv: Android's
/// direct output (`ass_overlay.cpp`). mpv does not say what is attached. It
/// has read the same bytes itself by then, so most come out of the cache.
pub async fn read_fonts<R, Fut>(
    size: u64,
    read: R,
    mut take: impl FnMut(&str, Vec<u8>),
) -> Result<()>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    let head = read(0, HEAD_BYTES.min(size)).await?;
    let Some(at) = mkv::index(&head)
        .and_then(|index| index.attachments)
        .filter(|at| *at < size)
    else {
        return Ok(());
    };
    let mut fonts = Vec::new();
    let mut total = 0u64;
    each_attachment(size, at, u64::MAX, MAX_FONTS, &read, |file| {
        if let Some(font) = file.font() {
            let end = font.offset.checked_add(font.length);
            let with = total.saturating_add(font.length);
            if end.is_none_or(|end| end > size) {
                return ControlFlow::Break(());
            }
            if with <= MAX_FONTS_BYTES {
                total = with;
                fonts.push((file.name, font));
            } else {
                tracing::warn!(
                    bytes = font.length,
                    "a font was left out, there are too many"
                );
            }
        }
        ControlFlow::Continue(())
    })
    .await?;
    for (name, font) in fonts {
        take(&name, read(font.offset, font.length).await?);
    }
    Ok(())
}

/// A whole element: out of the bytes already read when it is in them.
async fn element_at<R, Fut>(size: u64, head: &[u8], at: u64, read: &R) -> Result<Option<Vec<u8>>>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    let have = usize::try_from(at).ok().and_then(|at| head.get(at..));
    let length = match have.and_then(pstr_core::matroska::element_len) {
        Some(length) => Some(length),
        None => pstr_core::matroska::element_len(&read(at, 12.min(size - at)).await?),
    };
    let Some(length) = length.filter(|length| {
        *length <= mkv::MAX_ELEMENT_BYTES && at.checked_add(*length).is_some_and(|end| end <= size)
    }) else {
        return Ok(None);
    };
    if let Some(whole) = have.and_then(|have| have.get(..usize::try_from(length).ok()?)) {
        return Ok(Some(whole.to_vec()));
    }
    read(at, length).await.map(Some)
}

async fn read_mp4<R, Fut>(size: u64, head: &[u8], read: &R, found: &mut FileDetails) -> Result<()>
where
    R: Fn(u64, u64) -> Fut,
    Fut: Future<Output = Result<Vec<u8>>>,
{
    let mut at = 0u64;
    for _ in 0..mp4::MAX_TOP_BOXES {
        if at >= size {
            break;
        }
        let have = usize::try_from(at)
            .ok()
            .and_then(|at| head.get(at..at.checked_add(mp4::BOX_HEAD_BYTES as usize)?));
        let top = match have {
            Some(have) => mp4::top_box(have),
            None => mp4::top_box(&read(at, mp4::BOX_HEAD_BYTES.min(size - at)).await?),
        };
        let Some((kind, length)) = top else { break };
        let length = length.min(size - at);
        if &kind == b"moov" {
            if length <= mp4::MAX_MOOV_BYTES {
                mp4::read_moov(&read(at, length).await?, at, found);
            }
            break;
        }
        at += length;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
