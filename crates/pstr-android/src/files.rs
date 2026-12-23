//! Pictures and details out of the videos themselves, for what no provider
//! described. What is read, and when, is [`pstr_stream::files`]; this is how
//! the phone reaches a share, decodes a frame and says when reading is allowed.

use std::sync::Arc;

use async_trait::async_trait;
use pstr_core::proton_drive_rs::ThumbnailType;
use pstr_stream::files::{FileAccess, FrameGrabber, Picture, Reading};
use pstr_stream::{Error, Result, VideoStream};

use crate::{
    AndroidEngine, AndroidStream, BridgeError, node_uid, pstr_android_stream_release_unopened,
    spawned,
};

/// Whether videos may be read for pictures and details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FileReading {
    On,
    /// Not on this connection: a video is megabytes, and this one is metered.
    /// What is missing is asked for again on another.
    Paused,
    Off,
}

/// Decodes a frame with the platform's libmpv: `pstr_frame_grab`, in
/// `native/pstr_frame.h`.
#[uniffi::export(callback_interface)]
pub trait AndroidFrameGrabber: Send + Sync {
    /// An encoded picture from the stream published as `handle`, looked for at
    /// each fraction of its length in `at`. `None` when the video has none.
    ///
    /// Called on a thread that may block. The handle is released by the caller.
    fn grab(&self, handle: u64, at: Vec<f64>) -> std::result::Result<Option<Vec<u8>>, BridgeError>;
}

struct Grabber {
    runtime: Arc<tokio::runtime::Runtime>,
    platform: Arc<dyn AndroidFrameGrabber>,
}

#[async_trait]
impl FrameGrabber for Grabber {
    async fn grab(&self, video: VideoStream) -> Result<Option<Vec<u8>>> {
        let stream = Arc::new(AndroidStream::new(Arc::clone(&self.runtime), video));
        let platform = Arc::clone(&self.platform);
        self.runtime
            .spawn_blocking(move || {
                let handle = stream.native_handle();
                let found = platform.grab(handle, pstr_core::details::FRAME_AT.to_vec());
                // Nothing to do when libmpv opened it: closing it released it.
                pstr_android_stream_release_unopened(handle);
                found
            })
            .await
            .map_err(|error| Error::Source(Box::new(error)))?
            .map_err(|error| Error::Source(Box::new(error)))
    }
}

/// Whether `count` pixels, four bytes each, are too plain to stand for a video.
///
/// # Safety
///
/// `pixels` must point to `count * 4` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pstr_android_frame_is_blank(pixels: *const u8, count: usize) -> i32 {
    let Some(length) = count.checked_mul(4).filter(|_| !pixels.is_null()) else {
        return 1;
    };
    // SAFETY: the caller's contract, above.
    let pixels = unsafe { std::slice::from_raw_parts(pixels, length) };
    i32::from(pstr_core::details::is_blank_rgbx(pixels))
}

#[async_trait]
impl FileAccess for AndroidEngine {
    async fn open(&self, share_id: &str, volume_id: &str, link_id: &str) -> Result<VideoStream> {
        self.open_stream_inner(share_id, volume_id, link_id)
            .await
            .map_err(|error| Error::Source(Box::new(error)))
    }

    async fn thumbnail(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> Result<Option<Vec<u8>>> {
        let connection = self
            .connection()
            .await
            .map_err(|error| Error::Source(Box::new(error)))?;
        let client = connection
            .library
            .client(share_id)
            .ok_or_else(|| Error::NotFound("the share is not open".into()))?;
        let uid = node_uid(volume_id, link_id);
        // Preview first: it is the one sized for a card. Not every file has
        // one, and the smaller thumbnail still beats a placeholder.
        let mut failed = None;
        for kind in [ThumbnailType::Preview, ThumbnailType::Thumbnail] {
            match client.download_thumbnail(&uid, kind).await {
                Ok(Some(found)) => return Ok(Some(found)),
                Ok(None) => {}
                Err(error) => failed = Some(error),
            }
        }
        failed.map_or(Ok(None), |error| Err(Error::Source(Box::new(error))))
    }
}

#[uniffi::export]
impl AndroidEngine {
    /// How a frame is taken out of a video. Until this is called there are no
    /// frames, only the pictures files come with.
    pub fn set_frame_grabber(&self, grabber: Box<dyn AndroidFrameGrabber>) {
        self.files.set_frames(Arc::new(Grabber {
            runtime: Arc::clone(&self.runtime),
            platform: Arc::from(grabber),
        }));
    }

    /// Whether videos may be read for pictures and details now. The app says
    /// so again whenever its setting or the connection changes.
    pub fn set_file_reading(&self, reading: FileReading) {
        self.files.set_reading(match reading {
            FileReading::On => Reading::On,
            FileReading::Paused => Reading::Paused,
            FileReading::Off => Reading::Off,
        });
    }

    /// A picture of one file, as encoded image bytes: the cover of the title it
    /// stands for when `poster` is set, and otherwise what the video itself
    /// looks like.
    ///
    /// It may be a picture kept beside the file, Proton's own thumbnail, a
    /// cover inside the file or a frame of it. `None` means there is none, and
    /// the caller has to remember that answer. An error means it could not be
    /// found out now, and is not to be remembered.
    pub async fn thumbnail(
        self: Arc<Self>,
        share_id: String,
        link_id: String,
        poster: bool,
    ) -> std::result::Result<Option<Vec<u8>>, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let node = self
                .catalog
                .lock()
                .file(&share_id, &link_id)
                .map_err(BridgeError::from_display)?;
            let Some(node) = node else { return Ok(None) };
            let picture = if poster {
                Picture::Poster
            } else {
                Picture::Still
            };
            self.files
                .picture(&*self, &node, picture)
                .await
                .map(|found| found.map(|found| found.bytes))
                .map_err(BridgeError::from_display)
        })
        .await
        .map_err(BridgeError::from_display)?
    }

    /// Read what a title's files say about it, for its page: the video that
    /// stands for it, and the `.nfo` of each of the others. Returns whether the
    /// library has something new to show.
    pub async fn describe_title(
        self: Arc<Self>,
        title_key: String,
    ) -> std::result::Result<bool, BridgeError> {
        let runtime = Arc::clone(&self.runtime);
        spawned(&runtime, async move {
            let nodes = self.with_library(|cached| {
                let title = cached.library.get(&title_key)?;
                let lead = title.poster_node()?.clone();
                let rest: Vec<_> = title
                    .episodes()
                    .map(|episode| episode.node.clone())
                    .filter(|node| node.link_id != lead.link_id)
                    .collect();
                Some((lead, rest))
            })?;
            let Some((lead, rest)) = nodes else {
                return Ok(false);
            };
            if let Err(error) = self.files.describe(&*self, &lead).await {
                log::debug!("read what {title_key} says: {error}");
            }
            self.files.read_nfos(&*self, &rest).await;
            Ok(self.files.take_news() && self.files.take_settled())
        })
        .await
        .map_err(BridgeError::from_display)?
    }
}
