//! How the desktop reaches a share's files for their pictures and details.
//! What is read, and when, is [`pstr_stream::files`].

use std::sync::Arc;

use async_trait::async_trait;
use pstr_core::catalog::CatalogNode;
use pstr_core::proton_drive_rs::ThumbnailType;
use pstr_stream::files::{FileAccess, Picture, Reading};
use pstr_stream::{BlockSource, Error, FileBlocks, Result, VideoStream};

use crate::engine::{
    Engine, Event, Fit, THUMBNAIL_MAX_EDGE, WIDE_MAX_EDGE, decode_off_runtime, node_uid,
};

/// How a picture of a file is keyed among the textures.
pub fn picture_key(picture: Picture, node: &CatalogNode) -> String {
    picture.key(&node.share_id, &node.link_id)
}

/// What [`crate::desktop_prefs::DesktopPrefs::read_files`] comes to.
pub fn reading(on: bool) -> Reading {
    if on { Reading::On } else { Reading::Off }
}

#[async_trait]
impl FileAccess for Engine {
    async fn open(&self, share_id: &str, volume_id: &str, link_id: &str) -> Result<VideoStream> {
        let uid = node_uid(volume_id, link_id);
        if let Some(blocks) = self.offline_blocks(share_id, link_id).await {
            return Ok(VideoStream::offline(
                uid,
                blocks,
                pstr_stream::DEFAULT_RING_BYTES,
            ));
        }
        let (library, source) = self.ensure_connected().await.ok_or_else(not_connected)?;
        library
            .reauthenticating(share_id, || source.open(share_id, &uid))
            .await
    }

    async fn thumbnail(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> Result<Option<Vec<u8>>> {
        let (library, _) = self.ensure_connected().await.ok_or_else(not_connected)?;
        let client = library.client(share_id).ok_or_else(not_connected)?;
        let uid = node_uid(volume_id, link_id);
        // Preview first: it is the one sized for a card. Not every file has
        // one, and the small thumbnail is better than a grey rectangle.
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

fn not_connected() -> Error {
    Error::NotFound("the share is not open".into())
}

impl Engine {
    /// The whole offline copy of a file, when there is one.
    pub(crate) async fn offline_blocks(
        &self,
        share_id: &str,
        link_id: &str,
    ) -> Option<Arc<dyn BlockSource>> {
        let file = self
            .catalog
            .lock()
            .offline_file(share_id, link_id)
            .ok()
            .flatten()?;
        let path = self.dirs.offline_file(share_id, link_id, &file.revision_id);
        let whole = tokio::fs::metadata(&path)
            .await
            .is_ok_and(|found| found.len() == file.block_sizes.iter().sum::<u64>());
        whole.then(|| {
            Arc::new(FileBlocks::new(file.revision_id, path, file.block_sizes))
                as Arc<dyn BlockSource>
        })
    }

    /// Find, decode and post a picture of `node`: [`Event::Thumbnail`], or
    /// [`Event::ThumbnailMissing`], which the grid must remember, or every
    /// frame would ask again.
    ///
    /// Something that could not be read now is reported missing too. That lasts
    /// for this session; nothing is written down, so the next one asks again.
    pub fn request_picture(&self, picture: Picture, node: &CatalogNode) {
        let engine = self.clone();
        let node = node.clone();
        self.runtime.spawn(async move {
            let key = picture_key(picture, &node);
            let found = match engine.files.picture(&engine, &node, picture).await {
                Ok(found) => found,
                Err(error) => {
                    tracing::debug!("picture {key}: {error}");
                    None
                }
            };
            // What the video was found to say while it was open for this.
            engine.show_news();
            let Some(found) = found else {
                return engine.emit(Event::ThumbnailMissing { key });
            };
            let max_edge = match picture {
                Picture::Backdrop => WIDE_MAX_EDGE,
                Picture::Poster | Picture::Still => THUMBNAIL_MAX_EDGE,
            };
            let (_, decoded) = decode_off_runtime(found.bytes, Fit::Scaled(max_edge)).await;
            match decoded {
                Ok(decoded) => {
                    if let Some(smaller) = decoded.smaller {
                        engine
                            .files
                            .keep(found.picture, &node.share_id, &node.link_id, &smaller)
                            .await;
                    }
                    engine.emit(Event::Thumbnail {
                        key,
                        image: decoded.image,
                    });
                }
                Err(error) => {
                    tracing::debug!("decode picture {key}: {error}");
                    engine.emit(Event::ThumbnailMissing { key });
                }
            }
        });
    }

    /// Read what a title's files say about it: the video that stands for it,
    /// and the `.nfo` of each of the others.
    pub fn describe_title(&self, title: &pstr_core::library::Title) {
        let Some(lead) = title.poster_node().cloned() else {
            return;
        };
        let rest: Vec<CatalogNode> = title
            .episodes()
            .map(|episode| episode.node.clone())
            .filter(|node| node.link_id != lead.link_id)
            .collect();
        let engine = self.clone();
        self.runtime.spawn(async move {
            match engine.files.describe(&engine, &lead).await {
                // Shown in place of the picture that stood in for it.
                Ok(true) => engine.request_picture(Picture::Poster, &lead),
                Ok(false) => {}
                Err(error) => tracing::debug!("read what {} says: {error}", lead.link_id),
            }
            engine.files.read_nfos(&engine, &rest).await;
            engine.show_news();
        });
    }

    /// Read the library again when files had something new to say. A page of
    /// stills finishing one after another reads it once in a while, not once
    /// each.
    fn show_news(&self) {
        const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);
        if !self.files.take_news() {
            return;
        }
        let engine = self.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(SETTLE).await;
            // Whoever comes first after the pause reads it for all of them.
            if engine.files.take_settled() {
                engine.load_library();
            }
        });
    }
}
