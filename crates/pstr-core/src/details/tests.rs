use proton_drive_rs::{Node, NodeKind};
use proton_sdk::ids::{LinkId, NodeUid, VolumeId};

use super::*;
use crate::catalog::{Catalog, build_rows};
use crate::matroska::tests::el;
use crate::seasons;

// Matroska.

fn track(kind: u8, rest: &[Vec<u8>]) -> Vec<u8> {
    let mut data = el(0x83, &[kind]);
    data.extend(rest.concat());
    el(0xAE, &data)
}

fn tag(level: u8, name: &str, value: &str) -> Vec<u8> {
    let simple = [el(0x45A3, name.as_bytes()), el(0x4487, value.as_bytes())].concat();
    el(
        0x7373,
        &[el(0x63C0, &el(0x68CA, &[level])), el(0x67C8, &simple)].concat(),
    )
}

#[test]
fn a_matroska_header_names_where_its_parts_are() {
    let info = el(0x1549_A966, &el(0x7BA9, b"Harvest Day"));
    let tracks = el(0x1654_AE6B, &track(2, &[]));
    // `Tags` is past the cluster, and only the seek head says so.
    let entry = [
        el(0x53AB, &0x1254_C367u32.to_be_bytes()),
        el(0x53AC, &5000u32.to_be_bytes()),
    ]
    .concat();
    let seek = el(0x114D_9B74, &el(0x4DBB, &entry));
    let bytes = crate::matroska::tests::file(&[seek.clone(), info.clone(), tracks]);
    let index = mkv::index(&bytes).expect("a Matroska file");

    let info_at = index.info.expect("info") as usize;
    assert_eq!(&bytes[info_at..info_at + info.len()], &info);
    assert!(index.tracks.is_some());
    let segment_data = info_at - seek.len();
    assert_eq!(index.tags, Some(segment_data as u64 + 5000));
    assert_eq!(index.attachments, None);
    assert_eq!(mkv::index(b"not a video at all"), None);
}

#[test]
fn a_matroska_file_says_how_long_and_how_large_it_is() {
    let mut found = FileDetails::default();
    let info = [
        el(0x2A_D7B1, &1_000_000u32.to_be_bytes()),
        el(0x4489, &5_400_000f64.to_be_bytes()),
        el(0x7BA9, "Harvest Day".as_bytes()),
    ]
    .concat();
    mkv::read_info(&el(0x1549_A966, &info), &mut found);
    assert_eq!(found.minutes(), Some(90));
    assert_eq!(found.described.title.as_deref(), Some("Harvest Day"));

    let video = [
        el(0xB0, &1920u16.to_be_bytes()),
        el(0xBA, &800u16.to_be_bytes()),
        el(0x55B0, &el(0x55BA, &[16])),
    ]
    .concat();
    let tracks = [
        track(
            1,
            &[
                el(0x86, b"V_MPEGH/ISO/HEVC"),
                el(0x63A2, &[1, 2, 0]),
                el(0xE0, &video),
            ],
        ),
        track(2, &[el(0x22_B59C, b"jpn")]),
        track(2, &[el(0x22_B59C, b"eng"), el(0x22_B59D, b"en-GB")]),
        track(2, &[]),
        track(17, &[el(0x22_B59C, b"eng")]),
    ]
    .concat();
    mkv::read_tracks(&el(0x1654_AE6B, &tracks), &mut found);
    assert_eq!(
        found.quality(),
        Quality {
            height: Some(1080),
            hdr: true,
            ten_bit: true,
            dual_audio: true,
        }
    );
    assert_eq!(found.audio, ["jpn", "en-GB", "und"]);
    let line = found.languages_line().expect("languages");
    assert!(line.starts_with("Audio Japanese, English"), "{line}");
    assert!(line.ends_with("Subtitles English"), "{line}");
}

/// A tag on the season or the show is not about this file, and one on a track
/// is a muxer's statistics.
#[test]
fn only_tags_about_the_file_itself_are_kept() {
    let of_a_track = el(
        0x7373,
        &[
            el(0x63C0, &el(0x63C5, &[9])),
            el(0x67C8, &[el(0x45A3, b"TITLE"), el(0x4487, b"BPS")].concat()),
        ]
        .concat(),
    );
    let tags = [
        tag(70, "TITLE", "The whole collection"),
        of_a_track,
        tag(50, "DESCRIPTION", "A short note."),
        tag(50, "SYNOPSIS", "Two farmers, one harvest."),
        tag(50, "GENRE", "Drama, Comedy"),
        tag(50, "DATE_RELEASED", "20190504"),
    ]
    .concat();
    let mut found = FileDetails::default();
    mkv::read_tags(&el(0x1254_C367, &tags), &mut found);
    assert_eq!(
        found.described,
        Described {
            overview: Some("Two farmers, one harvest.".into()),
            genres: vec!["Drama".into(), "Comedy".into()],
            date: Some("2019-05-04".into()),
            ..Described::default()
        }
    );
}

#[test]
fn an_attached_cover_is_found_by_its_header_alone() {
    let picture = vec![7u8; 4000];
    let whole = el(
        0x61A7,
        &[
            el(0x466E, b"Cover.jpg"),
            el(0x4660, b"image/jpeg"),
            el(0x465C, &picture),
        ]
        .concat(),
    );
    let read = mkv::attachment(&whole[..200], 1000).expect("an attachment");
    assert_eq!(read.length, whole.len() as u64);
    let (at, cover) = read.picture().expect("a picture");
    assert!(cover);
    let start = (at.offset - 1000) as usize;
    assert_eq!(&whole[start..start + at.length as usize], &picture[..]);

    let font = el(
        0x61A7,
        &[el(0x4660, b"font/ttf"), el(0x465C, &picture)].concat(),
    );
    assert!(mkv::attachment(&font, 0).unwrap().picture().is_none());

    // FFmpeg's checksum in front of the first file is stepped over.
    let checksum = el(0xBF, &[1, 2, 3, 4]);
    let read = mkv::attachment(&checksum, 0).expect("an element");
    assert_eq!(read.length, checksum.len() as u64);
    assert!(read.picture().is_none());
}

// MP4.

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

fn mp4_track(handler: &[u8; 4], language: &str, entry: Option<Vec<u8>>) -> Vec<u8> {
    let packed = language.bytes().fold(0u16, |packed, letter| {
        packed << 5 | u16::from(letter - 0x60)
    });
    let mut mdhd = vec![0u8; 20];
    mdhd.extend(packed.to_be_bytes());
    mdhd.extend([0, 0]);
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler);
    hdlr.extend([0u8; 13]);
    let mut media = [bx(b"mdhd", &mdhd), bx(b"hdlr", &hdlr)].concat();
    if let Some(entry) = entry {
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(entry);
        media.extend(bx(b"minf", &bx(b"stbl", &bx(b"stsd", &stsd))));
    }
    bx(b"trak", &bx(b"mdia", &media))
}

fn ilst_item(name: &[u8; 4], value: &[u8]) -> Vec<u8> {
    let mut data = vec![0u8; 8];
    data.extend_from_slice(value);
    bx(name, &bx(b"data", &data))
}

#[test]
fn an_mp4_says_what_it_holds_and_where_its_cover_is() {
    let mut mvhd = vec![0u8; 12];
    mvhd.extend(600u32.to_be_bytes());
    mvhd.extend((600u32 * 125).to_be_bytes());
    let mut entry = vec![0u8; 78];
    entry[24..26].copy_from_slice(&3840u16.to_be_bytes());
    entry[26..28].copy_from_slice(&2160u16.to_be_bytes());
    let mut colr = b"nclx".to_vec();
    colr.extend([0, 9, 0, 18, 0, 9, 0]);
    entry.extend(bx(b"hvcC", &[1, 2]));
    entry.extend(bx(b"colr", &colr));
    let cover = [&[0xFF, 0xD8, 0xFF][..], &[5; 50]].concat();
    let ilst = [
        ilst_item(b"\xa9nam", b"Harvest Day"),
        ilst_item(b"desc", b"Short."),
        ilst_item(b"ldes", b"The long one."),
        ilst_item(b"\xa9day", b"2019-05-04T07:00:00Z"),
        ilst_item(b"covr", &cover),
    ]
    .concat();
    let mut meta = vec![0u8; 4];
    meta.extend(bx(b"hdlr", &[0; 25]));
    meta.extend(bx(b"ilst", &ilst));
    let moov = bx(
        b"moov",
        &[
            bx(b"mvhd", &mvhd),
            mp4_track(b"vide", "und", Some(bx(b"hvc1", &entry))),
            mp4_track(b"soun", "deu", None),
            mp4_track(b"sbtl", "eng", None),
            bx(b"udta", &bx(b"meta", &meta)),
        ]
        .concat(),
    );

    let mut found = FileDetails::default();
    mp4::read_moov(&moov, 5000, &mut found);
    assert_eq!(found.minutes(), Some(2));
    assert_eq!((found.width, found.height), (Some(3840), Some(2160)));
    assert!(found.hdr && found.ten_bit);
    assert_eq!(found.audio, ["deu"]);
    assert_eq!(found.subtitles, ["eng"]);
    assert_eq!(found.described.title.as_deref(), Some("Harvest Day"));
    assert_eq!(found.described.overview.as_deref(), Some("The long one."));
    assert_eq!(found.described.date.as_deref(), Some("2019-05-04"));
    let at = found.cover.expect("a cover");
    let start = (at.offset - 5000) as usize;
    assert_eq!(&moov[start..start + at.length as usize], &cover[..]);
}

/// Every cut of a valid file, and garbage: no reader may panic on either.
#[test]
fn damaged_files_are_read_as_far_as_they_go() {
    let mkv_file = crate::matroska::tests::file(&[
        el(0x1549_A966, &el(0x4489, &1f32.to_be_bytes())),
        el(0x1654_AE6B, &track(1, &[el(0xE0, &el(0xB0, &[1]))])),
        el(0x1254_C367, &tag(50, "TITLE", "x")),
    ]);
    let moov = bx(
        b"moov",
        &[
            bx(b"mvhd", &[1; 32]),
            mp4_track(b"vide", "eng", Some(bx(b"avc1", &[9; 90]))),
        ]
        .concat(),
    );
    let mut found = FileDetails::default();
    for bytes in [mkv_file, moov, vec![0xFF; 300], vec![0; 300]] {
        for cut in 0..=bytes.len() {
            let part = &bytes[..cut];
            mkv::index(part);
            mkv::attachment(part, u64::MAX);
            mkv::attachments_span(part, u64::MAX);
            mp4::top_box(part);
            mp4::read_moov(part, u64::MAX, &mut found);
            for read in [mkv::read_info, mkv::read_tracks, mkv::read_tags] {
                read(part, &mut found);
                read(&bytes[cut..], &mut found);
            }
            nfo::read(part);
        }
    }
}

// NFO.

#[test]
fn an_nfo_describes_a_film() {
    let said = nfo::read(
        "\u{feff}<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<movie>
          <title>Harvest &amp; Home</title><originaltitle>Erntetag</originaltitle>
          <ratings>
            <rating name=\"imdb\" max=\"100\" default=\"true\"><value>74</value></rating>
          </ratings>
          <plot><![CDATA[Two farmers <one> harvest.]]></plot><outline>Short.</outline>
          <runtime>93</runtime><year>2019</year><premiered>2019-05-04</premiered>
          <genre>Drama</genre><genre>Comedy / Drama</genre>
          <director>Ada Example</director><studio>Field Films</studio>
          <actor><name>Bo Sample</name><role>Farmer</role><thumb>http://x</thumb></actor>
        </movie>"
            .as_bytes(),
    )
    .expect("an nfo");
    assert_eq!(said.title.as_deref(), Some("Harvest & Home"));
    assert_eq!(said.original_title.as_deref(), Some("Erntetag"));
    assert_eq!(said.overview.as_deref(), Some("Two farmers <one> harvest."));
    assert_eq!(said.date.as_deref(), Some("2019-05-04"));
    assert_eq!(said.minutes, Some(93));
    assert_eq!(said.genres, ["Drama", "Comedy"]);
    assert_eq!(said.directors, ["Ada Example"]);
    assert_eq!(said.studios, ["Field Films"]);
    assert_eq!(said.rating, Some(7.4));
    assert_eq!(said.cast.len(), 1);
    assert_eq!(said.cast[0].actor.as_deref(), Some("Bo Sample"));
    assert_eq!(said.cast[0].character, "Farmer");
}

#[test]
fn a_release_groups_nfo_is_not_an_error_and_says_nothing() {
    assert_eq!(nfo::read(b"\xdb\xdb  GROUP presents  \xdb\xdb"), None);
    assert_eq!(nfo::read(b"<html><title>No</title></html>"), None);
    assert_eq!(nfo::read(b"<movie></movie>"), None);
    let cut = nfo::read(b"<episodedetails><title>One</title><plot>Cut o").expect("the title");
    assert_eq!(cut.title.as_deref(), Some("One"));
}

// Beside.

fn uid(link: &str) -> NodeUid {
    NodeUid::new(VolumeId::new("volume"), LinkId::new(link))
}

fn node(link: &str, parent: Option<&str>, name: &str, kind: NodeKind) -> Node {
    Node {
        uid: uid(link),
        parent_uid: parent.map(uid),
        kind,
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

fn folder(link: &str, parent: Option<&str>, name: &str) -> Node {
    node(link, parent, name, NodeKind::Folder)
}

fn file(link: &str, parent: &str, name: &str) -> Node {
    node(
        link,
        Some(parent),
        name,
        NodeKind::File {
            media_type: "application/octet-stream".into(),
            total_size_on_storage: 0,
            active_revision_state: None,
            active_revision_id: Some(format!("{link}-1")),
            claimed_size: Some(1 << 30),
            claimed_modification_time: None,
            content_sha1: None,
        },
    )
}

fn beside(nodes: &[Node], video: &str) -> Vec<(Role, String)> {
    beside::build("share", nodes)
        .into_iter()
        .filter(|found| found.video_link_id == video)
        .map(|found| (found.role, found.link_id))
        .collect()
}

#[test]
fn a_shows_pictures_reach_its_episodes_and_an_episodes_only_itself() {
    let nodes = [
        folder("root", None, "Share"),
        file("root-poster", "root", "poster.jpg"),
        folder("show", Some("root"), "Harvest"),
        file("poster", "show", "Poster.JPG"),
        file("fanart", "show", "fanart.png"),
        file("shownfo", "show", "tvshow.nfo"),
        folder("season", Some("show"), "Season 01"),
        file("season-poster", "season", "folder.jpg"),
        file("one", "season", "Harvest S01E01.mkv"),
        file("one-thumb", "season", "Harvest S01E01-thumb.jpg"),
        file("one-nfo", "season", "Harvest S01E01.nfo"),
        file("two", "season", "Harvest S01E02.mkv"),
    ];
    let show = |role, link: &str| (role, link.to_owned());
    assert_eq!(
        beside(&nodes, "one"),
        [
            show(Role::Poster, "poster"),
            show(Role::Backdrop, "fanart"),
            show(Role::Still, "one-thumb"),
            show(Role::Nfo, "one-nfo"),
            show(Role::ShowNfo, "shownfo"),
        ]
    );
    assert_eq!(
        beside(&nodes, "two"),
        [
            show(Role::Poster, "poster"),
            show(Role::Backdrop, "fanart"),
            show(Role::ShowNfo, "shownfo"),
        ]
    );
}

#[test]
fn a_picture_in_the_root_is_a_videos_only_when_it_is_the_only_one() {
    let mut nodes = vec![
        folder("root", None, "Share"),
        file("poster", "root", "poster.jpg"),
        file("a", "root", "Harvest (2019).mkv"),
        file("nfo", "root", "movie.nfo"),
    ];
    assert_eq!(
        beside(&nodes, "a"),
        [
            (Role::Poster, "poster".to_owned()),
            (Role::Nfo, "nfo".to_owned())
        ]
    );
    nodes.push(file("b", "root", "Sowing (2021).mkv"));
    nodes.push(file("b-poster", "root", "Sowing (2021)-poster.jpg"));
    assert_eq!(beside(&nodes, "a"), []);
    assert_eq!(beside(&nodes, "b"), [(Role::Poster, "b-poster".to_owned())]);
}

// The library.

fn crawled(nodes: &[Node]) -> Catalog {
    let mut catalog = Catalog::in_memory().expect("open");
    catalog
        .replace_share("share", &build_rows("share", nodes))
        .expect("store the crawl");
    catalog
        .replace_companions("share", &beside::build("share", nodes))
        .expect("store the companions");
    catalog
}

fn film() -> Vec<Node> {
    vec![
        folder("root", None, "Share"),
        folder("film", Some("root"), "Harvest (2019)"),
        file("v", "film", "Harvest (2019).mkv"),
        file("nfo", "film", "Harvest (2019).nfo"),
    ]
}

fn read_from(title: &str, overview: &str) -> FileDetails {
    FileDetails {
        described: Described {
            title: Some(title.into()),
            overview: Some(overview.into()),
            ..Described::default()
        },
        seconds: Some(5400.0),
        width: Some(1280),
        height: Some(720),
        ..FileDetails::default()
    }
}

fn keep(catalog: &Catalog, link: &str, details: &FileDetails) -> bool {
    catalog
        .set_file_details("share", link, Some(&format!("{link}-1")), details)
        .expect("store the details")
}

#[test]
fn a_film_nobody_matched_is_described_by_its_file_and_then_its_nfo() {
    let catalog = crawled(&film());
    assert!(seasons::read(&catalog).unwrap().metadata.is_empty());

    let tags = read_from("Harvest.2019.720p.x264-GRP", "From the tags.");
    assert!(keep(&catalog, "v", &tags));
    assert!(!keep(&catalog, "v", &tags), "the same again is no news");
    let joined = seasons::read(&catalog).unwrap();
    let title = &joined.library.titles[0];
    let found = joined.metadata[&title.key].metadata.as_ref().unwrap();
    assert!(!found.is_match());
    assert_eq!(found.name, title.name, "a release name is no title");
    assert_eq!(found.overview.as_deref(), Some("From the tags."));
    assert_eq!(found.details.as_ref().unwrap().runtime, Some(90));
    assert_eq!(joined.known.quality(title).height, Some(720));

    keep(&catalog, "nfo", &read_from("Harvest Home", "From the nfo."));
    let joined = seasons::read(&catalog).unwrap();
    let found = joined.metadata.values().next().unwrap();
    let found = found.metadata.as_ref().unwrap();
    assert_eq!(found.name, "Harvest Home");
    assert_eq!(found.overview.as_deref(), Some("From the nfo."));

    assert!(
        catalog.all_metadata().unwrap().is_empty(),
        "nothing of it is stored as a match, where sync would send it on"
    );
}

#[test]
fn a_providers_answer_is_only_filled_where_it_is_blank() {
    let catalog = crawled(&film());
    keep(&catalog, "v", &read_from("Harvest Home", "From the tags."));
    let known = catalog.known_details().unwrap();
    let library = seasons::read(&catalog).unwrap().library;
    let title = &library.titles[0];
    let provider = |overview: Option<&str>| {
        let mut said = known.title(title).unwrap();
        said.provider = ProviderId::Tmdb;
        said.name = "Harvest, the film".into();
        said.overview = overview.map(Into::into);
        HashMap::from([(
            title.key.clone(),
            MetadataRecord {
                title_key: title.key.clone(),
                provider: ProviderId::Tmdb,
                metadata: Some(said),
                fetched_at: 5,
                manual: false,
            },
        )])
    };
    for (stated, shown) in [(Some("Theirs."), "Theirs."), (None, "From the tags.")] {
        let mut metadata = provider(stated);
        known.describe(&library.titles, &mut metadata);
        let found = metadata[&title.key].metadata.as_ref().unwrap();
        assert!(found.is_match());
        assert_eq!(found.name, "Harvest, the film");
        assert_eq!(found.overview.as_deref(), Some(shown));
    }
}

#[test]
fn an_episode_is_described_without_a_guide() {
    let nodes = [
        folder("root", None, "Share"),
        folder("show", Some("root"), "Harvest"),
        file("one", "show", "Harvest S01E01.mkv"),
        file("two", "show", "Harvest S01E02.mkv"),
    ];
    let catalog = crawled(&nodes);
    keep(&catalog, "one", &read_from("The Seed", "It begins."));
    let joined = seasons::read(&catalog).unwrap();
    let title = &joined.library.titles[0];
    assert!(
        joined.metadata.is_empty(),
        "an episode's synopsis is not the show's"
    );
    let files: Vec<_> = title.episodes().map(|episode| &episode.node).collect();
    let said = joined.known.episode(None, files[0]).expect("read");
    assert_eq!(said.name.as_deref(), Some("The Seed"));
    assert_eq!(said.overview.as_deref(), Some("It begins."));
    assert_eq!(said.runtime, Some(90));
    assert_eq!(joined.known.episode(None, files[1]), None);
}

#[test]
fn details_last_as_long_as_the_revision_they_were_read_from() {
    let mut nodes = film();
    let mut catalog = crawled(&nodes);
    let read = read_from("Harvest Home", "Read.");
    keep(&catalog, "v", &read);
    keep(&catalog, "nfo", &read);
    let recrawl = |catalog: &mut Catalog, nodes: &[Node]| {
        catalog
            .replace_share("share", &build_rows("share", nodes))
            .unwrap();
        catalog
            .replace_companions("share", &beside::build("share", nodes))
            .unwrap();
        let mut left: Vec<String> = catalog
            .known_details()
            .unwrap()
            .files
            .into_keys()
            .map(|(_, link)| link)
            .collect();
        left.sort();
        left
    };
    assert_eq!(recrawl(&mut catalog, &nodes), ["nfo", "v"]);

    if let NodeKind::File {
        active_revision_id, ..
    } = &mut nodes[2].kind
    {
        *active_revision_id = Some("v-2".into());
    }
    assert_eq!(recrawl(&mut catalog, &nodes), ["nfo"]);
    nodes.pop();
    assert_eq!(recrawl(&mut catalog, &nodes), [""; 0]);

    keep(&catalog, "v", &read);
    catalog.remove_share("share").unwrap();
    assert_eq!(catalog.known_details().unwrap(), Known::default());
}

// Words.

#[test]
fn dates_come_in_every_shape() {
    for (stated, read) in [
        ("2020", Some("2020")),
        ("2020-01", Some("2020-01")),
        ("20200131", Some("2020-01-31")),
        ("2020-01-31T10:00:00Z", Some("2020-01-31")),
        ("2020-99-31", Some("2020")),
        ("31.01.2020", None),
        ("0000", None),
        ("", None),
    ] {
        assert_eq!(date(stated).as_deref(), read, "{stated}");
    }
}

#[test]
fn a_tag_that_reads_like_a_release_is_not_a_name() {
    for (title, named) in [
        ("The Seed", true),
        ("harvest s01e01", false),
        ("[Group] Harvest", false),
        ("Harvest 1080p", false),
        ("www.example.com", false),
        ("Harvest.mkv", false),
    ] {
        assert_eq!(is_a_name(title, "Harvest.S01E01.mkv"), named, "{title}");
    }
}

#[test]
fn a_plain_frame_is_told_from_a_dark_scene() {
    assert!(is_blank([]));
    assert!(is_blank([0; 100]));
    assert!(is_blank([200; 100]));
    assert!(!is_blank((0..100).map(|n| if n % 4 == 0 { 90 } else { 8 })));
    assert!(!is_blank(0..=255));
}
