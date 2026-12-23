//! The pictures and `.nfo` files a library keeps beside its videos.
//!
//! By the names Kodi, Jellyfin and Plex agree on, so a folder arranged for any
//! of them shows here as it does there:
//!
//! ```text
//! Film (2020)/Film (2020).mkv + poster.jpg, fanart.jpg, Film (2020).nfo
//! Films/Film (2020).mkv + Film (2020)-poster.jpg, Film (2020).nfo
//! Show/poster.jpg, fanart.jpg, tvshow.nfo
//! Show/Season 01/S01E01.mkv + S01E01-thumb.jpg, S01E01.nfo
//! ```

use std::collections::HashMap;

use proton_drive_rs::{Node, NodeKind};
use serde::{Deserialize, Serialize};

use crate::catalog::stem;
use crate::naming::{self, FolderRole};

/// What a file beside a video is to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// The upright cover of the film or the show.
    Poster,
    /// The wide picture of the film or the show.
    Backdrop,
    /// A frame of this one video.
    Still,
    /// The `.nfo` about this one video.
    Nfo,
    /// The `.nfo` about the show it is an episode of.
    ShowNfo,
}

impl Role {
    pub const ALL: [Self; 5] = [
        Self::Poster,
        Self::Backdrop,
        Self::Still,
        Self::Nfo,
        Self::ShowNfo,
    ];

    /// As the catalog stores it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::Backdrop => "backdrop",
            Self::Still => "still",
            Self::Nfo => "nfo",
            Self::ShowNfo => "show-nfo",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == text)
    }
}

/// One such file, paired with one video. A show's poster is paired with every
/// episode, so whichever file stands for the show finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Companion {
    pub share_id: String,
    pub video_link_id: String,
    pub role: Role,
    pub link_id: String,
    pub volume_id: String,
    /// `None` when the share did not say. Such a file is read once.
    pub revision_id: Option<String>,
}

fn is_picture_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        ["jpg", "jpeg", "png", "webp"]
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// The roles of a picture named for its folder, best name first.
const FOLDER_POSTERS: [&str; 4] = ["poster", "cover", "folder", "movie"];
const FOLDER_BACKDROPS: [&str; 3] = ["fanart", "backdrop", "background"];

/// One folder's pictures and `.nfo` files, by lowercase name without the
/// extension.
#[derive(Default)]
struct Folder<'a> {
    pictures: HashMap<String, &'a Node>,
    nfos: HashMap<String, &'a Node>,
    videos: usize,
}

impl<'a> Folder<'a> {
    fn picture(&self, names: impl IntoIterator<Item = String>) -> Option<&'a Node> {
        names
            .into_iter()
            .find_map(|name| self.pictures.get(&name).copied())
    }

    fn named(&self, names: &[&str]) -> Option<&'a Node> {
        self.picture(names.iter().map(|name| (*name).to_owned()))
    }
}

/// Pair the files of a crawl with the videos they are about.
///
/// A picture named for its folder belongs to every video under that folder, up
/// to the one that names the title: `Show/poster.jpg` is the show's, and one in
/// the share's root is nobody's. The nearest wins, except that a title's own
/// folder is asked before its season's, so the show does not wear the cover of
/// its first season.
pub fn build(share_id: &str, nodes: &[Node]) -> Vec<Companion> {
    let by_link: HashMap<&str, &Node> = nodes
        .iter()
        .map(|node| (node.uid.link_id.as_str(), node))
        .collect();
    let mut folders: HashMap<&str, Folder<'_>> = HashMap::new();
    for node in nodes.iter().filter(|node| !node.is_folder()) {
        let Some(parent) = &node.parent_uid else {
            continue;
        };
        let folder = folders.entry(parent.link_id.as_str()).or_default();
        let name = stem(&node.name).to_lowercase();
        if is_picture_name(&node.name) {
            folder.pictures.entry(name).or_insert(node);
        } else if node.name.to_ascii_lowercase().ends_with(".nfo") {
            folder.nfos.entry(name).or_insert(node);
        } else if naming::is_video_file(&node.name) {
            folder.videos += 1;
        }
    }

    let mut found = Vec::new();
    for video in nodes
        .iter()
        .filter(|node| !node.is_folder() && naming::is_video_file(&node.name))
    {
        let Some(parent) = &video.parent_uid else {
            continue;
        };
        let own = stem(&video.name).to_lowercase();
        let beside = folders.get(parent.link_id.as_str());
        let path = title_path(parent.link_id.as_str(), &by_link);
        // A folder that is only this video is about it, even when it is the
        // share's root: a link to one film's folder.
        let alone = beside.is_some_and(|folder| folder.videos == 1);
        let around: Vec<&Folder<'_>> = match path.as_slice() {
            [] if alone => beside.into_iter().collect(),
            path => path
                .iter()
                .rev()
                .filter_map(|link| folders.get(link))
                .collect(),
        };

        let suffixed = |suffixes: &[&str]| -> Vec<String> {
            suffixes
                .iter()
                .map(|suffix| format!("{own}{suffix}"))
                .collect()
        };
        let poster = beside
            .and_then(|folder| folder.picture(suffixed(&["-poster", ".poster", "-cover"])))
            .or_else(|| around.iter().find_map(|f| f.named(&FOLDER_POSTERS)));
        let backdrop = beside
            .and_then(|folder| folder.picture(suffixed(&["-fanart", "-backdrop", ".fanart"])))
            .or_else(|| around.iter().find_map(|f| f.named(&FOLDER_BACKDROPS)));
        let still = beside
            .and_then(|folder| folder.picture(suffixed(&["-thumb", ".thumb", "", "-landscape"])));
        let nfo = beside.and_then(|folder| {
            folder
                .nfos
                .get(&own)
                .or_else(|| alone.then(|| folder.nfos.get("movie")).flatten())
                .copied()
        });
        let show = around
            .iter()
            .find_map(|folder| folder.nfos.get("tvshow").copied());

        for (role, node) in [
            (Role::Poster, poster),
            (Role::Backdrop, backdrop),
            (Role::Still, still),
            (Role::Nfo, nfo),
            (Role::ShowNfo, show),
        ] {
            let Some(node) = node else { continue };
            found.push(Companion {
                share_id: share_id.to_owned(),
                video_link_id: video.uid.link_id.to_string(),
                role,
                link_id: node.uid.link_id.to_string(),
                volume_id: node.uid.volume_id.to_string(),
                revision_id: match &node.kind {
                    NodeKind::File {
                        active_revision_id, ..
                    } => active_revision_id.clone(),
                    NodeKind::Folder => None,
                },
            });
        }
    }
    found
}

/// The folders from `start` up to the one that names the title, which is the
/// last. Empty when there is none below the share's root.
fn title_path<'a>(start: &'a str, by_link: &HashMap<&'a str, &'a Node>) -> Vec<&'a str> {
    let mut path = Vec::new();
    let mut cursor = Some(start);
    while let Some(link) = cursor {
        let Some(folder) = by_link.get(link) else {
            break;
        };
        let parent = folder
            .parent_uid
            .as_ref()
            .map(|uid| uid.link_id.as_str())
            .filter(|parent| by_link.contains_key(parent));
        // The root names the share, not a title.
        if parent.is_none() {
            break;
        }
        path.push(link);
        if let FolderRole::Title(parsed) = naming::classify_folder(&folder.name)
            && !parsed.title.is_empty()
        {
            return path;
        }
        cursor = parent;
    }
    // Season and grouping folders with no title above them: theirs are the
    // nearest pictures there are.
    path
}
