use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;

use proton_drive_rs::{Node, NodeKind};
use proton_sdk::ids::{LinkId, VolumeId};
use pstr_core::catalog::build_rows;
use pstr_core::details::beside;

use super::*;
use crate::{MemoryBlocks, NodeUid, RevisionOpener, SharedBlocks, StreamConfig, StreamSource};

const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xE0];

fn jpeg(tag: u8) -> Vec<u8> {
    [&JPEG[..], &[tag; 20]].concat()
}

fn el(id: u32, data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = id
        .to_be_bytes()
        .into_iter()
        .skip_while(|b| *b == 0)
        .collect();
    out.push(0x01);
    out.extend_from_slice(&(data.len() as u64).to_be_bytes()[1..]);
    out.extend_from_slice(data);
    out
}

/// A Matroska file as muxers write one: the tags at the end, past the cluster,
/// found through the seek head.
fn matroska(cover: Option<&[u8]>) -> Vec<u8> {
    let info = el(
        0x1549_A966,
        &[
            el(0x4489, &120_000f64.to_be_bytes()),
            el(0x7BA9, b"The Seed"),
        ]
        .concat(),
    );
    let attachments = cover
        .map(|cover| {
            let file = |name: &str, mime: &str, data: &[u8]| {
                el(
                    0x61A7,
                    &[
                        el(0x466E, name.as_bytes()),
                        el(0x4660, mime.as_bytes()),
                        el(0x465C, data),
                    ]
                    .concat(),
                )
            };
            el(
                0x1941_A469,
                &[
                    // A checksum, as FFmpeg writes one.
                    el(0xBF, &[1, 2, 3, 4]),
                    file("a.ttf", "font/ttf", &[1; 3000]),
                    file("cover.jpg", "image/jpeg", cover),
                ]
                .concat(),
            )
        })
        .unwrap_or_default();
    let cluster = el(0x1F43_B675, &vec![0; 300 * 1024]);
    let simple = [el(0x45A3, b"SYNOPSIS"), el(0x4487, b"It begins.")].concat();
    let tags = el(0x1254_C367, &el(0x7373, &el(0x67C8, &simple)));
    let seek = |at: u64| {
        let entry = [
            el(0x53AB, &0x1254_C367u32.to_be_bytes()),
            el(0x53AC, &at.to_be_bytes()),
        ]
        .concat();
        el(0x114D_9B74, &el(0x4DBB, &entry))
    };
    let at = seek(0).len() + info.len() + attachments.len() + cluster.len();
    let segment = [seek(at as u64), info, attachments, cluster, tags].concat();
    [
        el(0x1A45_DFA3, &el(0x4282, b"matroska")),
        el(0x1853_8067, &segment),
    ]
    .concat()
}

/// A share in memory that counts what is asked of it.
struct Share {
    files: HashMap<String, Vec<u8>>,
    thumbnails: HashMap<String, Vec<u8>>,
    offline: std::sync::atomic::AtomicBool,
    opened: Mutex<Vec<String>>,
}

struct Fixed(SharedBlocks);

#[async_trait]
impl RevisionOpener<NodeUid> for Fixed {
    async fn open(&self, _share: &str, _uid: &NodeUid) -> Result<SharedBlocks> {
        Ok(Arc::clone(&self.0))
    }
}

#[async_trait]
impl FileAccess for Share {
    async fn open(&self, share_id: &str, volume_id: &str, link_id: &str) -> Result<VideoStream> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(Error::NotFound("offline".into()));
        }
        self.opened.lock().push(link_id.to_owned());
        let blocks = self.files[link_id]
            .chunks(64 * 1024)
            .map(<[u8]>::to_vec)
            .collect();
        let source = StreamSource::new(
            Arc::new(Fixed(Arc::new(MemoryBlocks::new("rev", blocks)))),
            StreamConfig::default(),
        )
        .await?;
        source
            .open(share_id, &NodeUid::new(volume_id.into(), link_id.into()))
            .await
    }

    async fn thumbnail(&self, _: &str, _: &str, link_id: &str) -> Result<Option<Vec<u8>>> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(Error::NotFound("offline".into()));
        }
        Ok(self.thumbnails.get(link_id).cloned())
    }
}

#[derive(Default)]
struct Grabber {
    frame: Option<Vec<u8>>,
    asked: AtomicUsize,
}

#[async_trait]
impl FrameGrabber for Grabber {
    async fn grab(&self, _: VideoStream) -> Result<Option<Vec<u8>>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Ok(self.frame.clone())
    }
}

struct Fixture {
    share: Share,
    files: Files,
    grabber: Arc<Grabber>,
    catalog: Arc<Mutex<Catalog>>,
    video: CatalogNode,
    root: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn node(link: &str, parent: Option<&str>, name: &str) -> Node {
    let uid = |link: &str| NodeUid::new(VolumeId::new("volume"), LinkId::new(link));
    Node {
        uid: uid(link),
        parent_uid: parent.map(uid),
        kind: match name.contains('.') {
            false => NodeKind::Folder,
            true => NodeKind::File {
                media_type: "application/octet-stream".into(),
                total_size_on_storage: 0,
                active_revision_state: None,
                active_revision_id: Some("rev".into()),
                claimed_size: Some(1 << 30),
                claimed_modification_time: None,
                content_sha1: None,
            },
        },
        name: name.into(),
        creation_time: 0,
        modification_time: 0,
        trashed: false,
        is_shared: true,
        is_shared_publicly: true,
        signature_email: None,
        membership: None,
        photo: None,
        album: None,
        verification: Default::default(),
        direct_role: None,
        share_id: None,
    }
}

/// `Harvest.mkv` in a folder of its own, with `beside` next to it.
fn fixture(
    tag: &str,
    video: Vec<u8>,
    beside_it: &[(&str, Vec<u8>)],
    frame: Option<Vec<u8>>,
) -> Fixture {
    let mut nodes = vec![
        node("root", None, "Share"),
        node("film", Some("root"), "Harvest"),
        node("video", Some("film"), "Harvest.mkv"),
    ];
    let mut contents = HashMap::from([("video".to_owned(), video)]);
    for (name, bytes) in beside_it {
        nodes.push(node(name, Some("film"), name));
        contents.insert((*name).to_owned(), bytes.clone());
    }
    let rows = build_rows("share", &nodes);
    let mut catalog = Catalog::in_memory().unwrap();
    catalog.replace_share("share", &rows).unwrap();
    catalog
        .replace_companions("share", &beside::build("share", &nodes))
        .unwrap();
    let catalog = Arc::new(Mutex::new(catalog));
    let root = std::env::temp_dir().join(format!("pstr-files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let grabber = Arc::new(Grabber {
        frame,
        ..Grabber::default()
    });
    let files = Files::new(
        Arc::clone(&catalog),
        Arc::new(PictureStore::new(root.clone(), None)),
        4,
    );
    files.set_frames(Arc::clone(&grabber) as Arc<dyn FrameGrabber>);
    Fixture {
        share: Share {
            files: contents,
            thumbnails: HashMap::new(),
            offline: false.into(),
            opened: Mutex::default(),
        },
        files,
        grabber,
        catalog,
        video: rows
            .into_iter()
            .find(|row| row.link_id == "video")
            .expect("the video"),
        root,
    }
}

impl Fixture {
    async fn picture(&self, picture: Picture) -> Result<Option<Vec<u8>>> {
        let found = self.files.picture(&self.share, &self.video, picture);
        Ok(found.await?.map(|found| found.bytes))
    }

    fn opened(&self) -> Vec<String> {
        std::mem::take(&mut *self.share.opened.lock())
    }
}

#[tokio::test]
async fn a_video_is_described_from_its_head_and_its_tail() {
    let video = matroska(Some(&jpeg(9)));
    let size = video.len() as u64;
    let read = Mutex::new(0u64);
    let found = read_details(size, |offset, length| {
        *read.lock() += length;
        let start = offset as usize;
        std::future::ready(Ok(video[start..start + length as usize].to_vec()))
    })
    .await
    .unwrap();
    assert_eq!(found.minutes(), Some(2));
    assert_eq!(found.described.title.as_deref(), Some("The Seed"));
    assert_eq!(found.described.overview.as_deref(), Some("It begins."));
    let cover = found.cover.expect("a cover past the font");
    let start = cover.offset as usize;
    assert_eq!(video[start..start + cover.length as usize], jpeg(9));
    assert!(*read.lock() < HEAD_BYTES + 8 * 1024, "{}", read.lock());
}

#[tokio::test]
async fn the_fonts_in_a_video_are_read_and_its_cover_is_not() {
    let read = |video: Vec<u8>| {
        move |offset: u64, length: u64| {
            let start = offset as usize;
            std::future::ready(Ok(video[start..start + length as usize].to_vec()))
        }
    };
    let video = matroska(Some(&jpeg(9)));
    let mut fonts = Vec::new();
    read_fonts(video.len() as u64, read(video), |name, bytes| {
        fonts.push((name.to_owned(), bytes));
    })
    .await
    .unwrap();
    assert_eq!(fonts, [("a.ttf".to_owned(), vec![1; 3000])]);

    for without in [matroska(None), jpeg(1)] {
        read_fonts(without.len() as u64, read(without), |name, _| {
            panic!("{name} is not in there");
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_picture_beside_the_video_costs_no_reading_of_the_video() {
    let it = fixture(
        "beside",
        matroska(None),
        &[("poster.jpg", jpeg(1)), ("Harvest-thumb.jpg", jpeg(2))],
        Some(jpeg(3)),
    );
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(1)));
    assert_eq!(it.picture(Picture::Still).await.unwrap(), Some(jpeg(2)));
    assert_eq!(it.opened(), ["poster.jpg", "Harvest-thumb.jpg"]);
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(1)));
    assert!(it.opened().is_empty(), "the second time it is on disk");
    assert_eq!(it.picture(Picture::Backdrop).await.unwrap(), None);
}

#[tokio::test]
async fn protons_thumbnail_comes_before_reading_the_video() {
    let mut it = fixture("thumbnail", matroska(Some(&jpeg(4))), &[], Some(jpeg(3)));
    it.share.thumbnails.insert("video".into(), jpeg(5));
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(5)));
    assert!(it.opened().is_empty());
}

#[tokio::test]
async fn a_poster_is_the_cover_inside_and_a_still_is_a_frame() {
    let it = fixture("inside", matroska(Some(&jpeg(4))), &[], Some(jpeg(3)));
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(4)));
    assert_eq!(it.grabber.asked.load(Ordering::Relaxed), 0);
    assert_eq!(it.picture(Picture::Still).await.unwrap(), Some(jpeg(3)));

    let it = fixture("frame", matroska(None), &[], Some(jpeg(3)));
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(3)));
}

/// Most thumbnails are of the first frame, and most first frames are black.
#[tokio::test]
async fn a_black_thumbnail_is_passed_over_for_a_frame() {
    let mut black = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(64, 36)
        .write_to(&mut black, image::ImageFormat::Jpeg)
        .unwrap();
    let black = black.into_inner();
    let mut it = fixture("black", matroska(None), &[], Some(jpeg(3)));
    it.share.thumbnails.insert("video".into(), black.clone());
    // One kept by a version that did not look.
    it.files
        .keep(Picture::Still, "share", "video", &black)
        .await;
    assert_eq!(it.picture(Picture::Still).await.unwrap(), Some(jpeg(3)));
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(3)));
    assert_eq!(it.grabber.asked.load(Ordering::Relaxed), 1);
}

/// The thumbnail did for the grid; the cover is known once the title's page has
/// read the video.
#[tokio::test]
async fn a_cover_found_later_replaces_the_still_that_stood_in_for_it() {
    let mut it = fixture("later", matroska(Some(&jpeg(4))), &[], Some(jpeg(3)));
    it.share.thumbnails.insert("video".into(), jpeg(5));
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(5)));
    assert!(it.files.describe(&it.share, &it.video).await.unwrap());
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(4)));
    assert_eq!(it.picture(Picture::Still).await.unwrap(), Some(jpeg(5)));
    assert!(!it.files.describe(&it.share, &it.video).await.unwrap());
}

/// A file called `poster.jpg` that is a web page is not shown, nor does it
/// stop the search.
#[tokio::test]
async fn something_that_is_no_picture_is_passed_over() {
    let it = fixture(
        "bogus",
        matroska(None),
        &[("poster.jpg", b"<html>".to_vec())],
        Some(jpeg(3)),
    );
    assert_eq!(it.picture(Picture::Poster).await.unwrap(), Some(jpeg(3)));
}

#[tokio::test]
async fn a_video_with_no_frame_is_decoded_once() {
    let it = fixture("none", b"not a video".to_vec(), &[], None);
    assert_eq!(it.picture(Picture::Still).await.unwrap(), None);
    assert_eq!(it.picture(Picture::Still).await.unwrap(), None);
    assert_eq!(it.grabber.asked.load(Ordering::Relaxed), 1);
}

/// Being offline, or on a connection where videos are not read, says nothing
/// about the video: it is an error, so nobody remembers it as "no picture".
#[tokio::test]
async fn what_could_not_be_read_now_is_not_remembered_as_missing() {
    let it = fixture("later", matroska(None), &[], Some(jpeg(3)));
    it.share.offline.store(true, Ordering::Relaxed);
    assert!(it.picture(Picture::Still).await.is_err());
    it.share.offline.store(false, Ordering::Relaxed);

    it.files.set_reading(Reading::Paused);
    assert!(it.picture(Picture::Still).await.is_err());
    it.files.describe(&it.share, &it.video).await.unwrap();
    assert!(!it.files.take_news());

    it.files.set_reading(Reading::Off);
    assert_eq!(it.picture(Picture::Still).await.unwrap(), None);
    assert!(it.opened().is_empty(), "off reads no video");

    it.files.set_reading(Reading::On);
    assert_eq!(it.picture(Picture::Still).await.unwrap(), Some(jpeg(3)));
}

#[tokio::test]
async fn a_title_is_described_once() {
    let nfo = b"<movie><title>Harvest Home</title></movie>".to_vec();
    let it = fixture("once", matroska(None), &[("Harvest.nfo", nfo)], None);
    it.files.describe(&it.share, &it.video).await.unwrap();
    assert_eq!(it.opened(), ["Harvest.nfo", "video"]);
    assert!(it.files.take_news());
    assert!(!it.files.take_news(), "one reload is on its way");
    assert!(it.files.take_settled());

    it.files.describe(&it.share, &it.video).await.unwrap();
    assert!(it.opened().is_empty());
    assert!(!it.files.take_news());

    let joined = pstr_core::seasons::read(&it.catalog.lock()).unwrap();
    let found = joined.metadata.values().next().unwrap();
    let found = found.metadata.as_ref().unwrap();
    assert_eq!(found.name, "Harvest Home");
    assert_eq!(found.overview, None, "the nfo speaks for the whole film");
}
