//! `pstr details`: what a video says about itself.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use async_trait::async_trait;
use proton_drive_rs::ThumbnailType;
use proton_sdk::ids::{LinkId, NodeUid, VolumeId};
use pstr_core::SharedLibrary;
use pstr_core::catalog::Catalog;
use pstr_core::config::AppDirs;
use pstr_core::pictures::PictureStore;
use pstr_stream::files::{FileAccess, Files, Found, Picture};
use pstr_stream::{Error, StreamSource, VideoStream};
use tokio::runtime::Runtime;

use crate::Opened;

struct Access {
    library: Arc<SharedLibrary>,
    source: StreamSource,
}

#[async_trait]
impl FileAccess for Access {
    async fn open(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> pstr_stream::Result<VideoStream> {
        self.source.open(share_id, &uid(volume_id, link_id)).await
    }

    async fn thumbnail(
        &self,
        share_id: &str,
        volume_id: &str,
        link_id: &str,
    ) -> pstr_stream::Result<Option<Vec<u8>>> {
        let client = self
            .library
            .client(share_id)
            .ok_or_else(|| Error::NotFound("the share is not open".into()))?;
        client
            .download_thumbnail(&uid(volume_id, link_id), ThumbnailType::Preview)
            .await
            .map_err(|error| Error::Source(Box::new(error)))
    }
}

fn uid(volume_id: &str, link_id: &str) -> NodeUid {
    NodeUid::new(
        VolumeId::new(volume_id.to_owned()),
        LinkId::new(link_id.to_owned()),
    )
}

pub async fn show(
    dirs: &AppDirs,
    runtime: Arc<Runtime>,
    opened: Opened,
    pictures: Option<&Path>,
) -> Result<()> {
    let catalog = Arc::new(parking_lot::Mutex::new(
        Catalog::open(&dirs.catalog_db()).context("open catalog")?,
    ));
    // Not the app's own store: this command says what there is to find, not
    // what was found before.
    let scratch = std::env::temp_dir().join(format!("pstr-details-{}", std::process::id()));
    let files = Files::new(
        Arc::clone(&catalog),
        Arc::new(PictureStore::new(scratch.clone(), None)),
        4,
    );
    files.set_frames(Arc::new(pstr_player::Frames::new(runtime)));
    let access = Access {
        library: Arc::clone(&opened.library),
        source: opened.source.clone(),
    };
    let node = &opened.node;

    files
        .describe(&access, node)
        .await
        .context("read the video")?;
    let known = catalog.lock().known_details()?;
    if let Some(file) = known.file(node) {
        println!("{file:#?}");
        println!("quality: {:?}", file.quality().badges());
        if let Some(languages) = file.languages_line() {
            println!("tracks:  {languages}");
        }
    }
    for companion in catalog.lock().companions(&node.share_id, &node.link_id)? {
        println!("beside:  {}", companion.role.as_str());
    }
    let library = pstr_core::seasons::read(&catalog.lock())?;
    if let Some(shown) = library.known.episode(None, node) {
        println!("shown as: {shown:#?}");
    }

    if let Some(into) = pictures {
        std::fs::create_dir_all(into).context("make the directory")?;
        for (picture, name) in [
            (Picture::Poster, "poster"),
            (Picture::Backdrop, "backdrop"),
            (Picture::Still, "still"),
        ] {
            let started = std::time::Instant::now();
            let before = opened.stream.stats().bytes_fetched;
            match files.picture(&access, node, picture).await {
                Ok(Some(Found { bytes, .. })) => {
                    let extension = match bytes.first() {
                        Some(0x89) => "png",
                        Some(b'R') => "webp",
                        _ => "jpg",
                    };
                    let path = into.join(format!("{name}.{extension}"));
                    std::fs::write(&path, &bytes).context("write the picture")?;
                    println!(
                        "{name}: {} in {:.1}s, {:.1} MiB read",
                        path.display(),
                        started.elapsed().as_secs_f64(),
                        (opened.stream.stats().bytes_fetched - before) as f64 / 1048576.0
                    );
                }
                Ok(None) => println!("{name}: none"),
                Err(error) => println!("{name}: {error}"),
            }
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(())
}
