//! Drawing. Every function here takes what it needs explicitly rather than an
//! `&mut App`, because the borrow checker is what keeps a click handler from
//! mutating the library it is iterating: pages collect [`Action`]s and the app
//! applies them after the frame is drawn.

pub mod account;
pub mod downloads;
pub mod history;
pub mod library;
pub mod matcher;
pub mod player;
pub mod settings;
pub mod shares;
pub mod shortcuts;
pub mod title;
pub mod toast;
pub mod transport;
pub mod watch_order;
pub mod widgets;

use std::collections::HashMap;

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, Vec2};
use pstr_core::catalog::CatalogNode;
use pstr_core::details::Known;
use pstr_core::library::{Episode, Title};
use pstr_core::metadata::{ArtShape, EpisodeGuide, EpisodeMetadata, MetadataRecord, TitleNames};

use crate::app::Action;
use crate::engine::{Engine, ImageCache, WIDE_MAX_EDGE};
use crate::files::picture_key;
use crate::theme;
use pstr_stream::files::Picture;
use widgets::Named;

/// Everything the pages need to draw one title's picture.
///
/// Bundled because there are now three places a tile's art can come from and
/// four call sites that need all three; passing them separately made every
/// signature in this module four arguments longer.
pub struct Art<'a> {
    pub engine: &'a Engine,
    /// Pictures of the files themselves: beside them, inside them, or a frame.
    pub thumbs: &'a mut ImageCache,
    /// Artwork from a metadata provider, keyed by title key.
    pub posters: &'a mut ImageCache,
    /// What the providers have said, keyed by title key.
    pub metadata: &'a HashMap<String, MetadataRecord>,
    /// What they said about the episodes under those titles.
    pub episodes: &'a HashMap<String, EpisodeGuide>,
    /// What the files say about themselves.
    pub known: &'a Known,
    /// Which name a title goes by.
    pub names: TitleNames,
}

pub use pstr_core::browse::display_name as title_name;

impl Art<'_> {
    /// What is known about one file of a title: the provider's entry, matched
    /// on the numbering its name states, then what the file itself says.
    pub fn episode(&self, title_key: &str, episode: &Episode) -> Option<EpisodeMetadata> {
        self.known
            .episode(self.episodes.get(title_key), &episode.node)
    }

    /// A picture of one file, however it can be had.
    fn of_file(&mut self, picture: Picture, node: &CatalogNode) -> Option<egui::TextureHandle> {
        let engine = self.engine;
        self.thumbs.texture(&picture_key(picture, node), || {
            engine.request_picture(picture, node)
        })
    }

    /// A still for one episode: the provider's, else one of the file itself.
    /// Only asked for by rows that are on screen.
    pub fn still(&mut self, title_key: &str, episode: &Episode) -> Option<egui::TextureHandle> {
        let url = self
            .episode(title_key, episode)
            .and_then(|found| found.still_url.clone());
        if let Some(url) = url {
            let key = format!("still:{}", url);
            let engine = self.engine;
            if let Some(texture) = self
                .posters
                .texture(&key, || engine.request_poster(key.clone(), url))
            {
                return Some(texture);
            }
        }
        self.of_file(Picture::Still, &episode.node)
    }

    /// A provider's picture that belongs to no one title's tile — a cast
    /// member's portrait — fetched like a poster the first time it is asked
    /// for.
    pub fn picture(&mut self, url: &str) -> Option<egui::TextureHandle> {
        let key = format!("picture:{url}");
        let engine = self.engine;
        let url = url.to_owned();
        self.posters
            .texture(&key, || engine.request_poster(key.clone(), url))
    }

    /// The name to show for `title`. See [`title_name`].
    pub fn name<'t>(&'t self, title: &'t Title) -> &'t str {
        title_name(title, self.metadata, self.names)
    }

    /// A 2:3 cover for `title`, for the poster grid; whatever [`Art::of`]
    /// has when there is none.
    pub fn poster(&mut self, title: &Title) -> Option<(egui::TextureHandle, ArtShape)> {
        let url = self
            .metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .and_then(|metadata| metadata.poster_url.clone());
        if let Some(url) = url {
            let key = poster_key(&title.key);
            let engine = self.engine;
            if let Some(texture) = self
                .posters
                .texture(&key, || engine.request_poster(key.clone(), url))
            {
                return Some((texture, ArtShape::Portrait));
            }
        }
        self.of(title)
    }

    /// The cover of one season that is a provider entry of its own; the
    /// title's [`Art::poster`] until it has loaded, or when it has none.
    pub fn season_poster(
        &mut self,
        title: &Title,
        season: &pstr_core::metadata::SeasonArt,
    ) -> Option<(egui::TextureHandle, ArtShape)> {
        if let Some(url) = season.poster_url.clone() {
            // By its entry: a season's number can change when folders are joined.
            let key = format!("{}#{}", poster_key(&title.key), season.remote_id);
            let engine = self.engine;
            if let Some(texture) = self
                .posters
                .texture(&key, || engine.request_poster(key.clone(), url))
            {
                return Some((texture, ArtShape::Portrait));
            }
        }
        self.poster(title)
    }

    /// The cover of one part of a franchise: its own, or `title`'s.
    pub fn part_cover(
        &mut self,
        title: &Title,
        part: &pstr_core::franchise::Part,
    ) -> Option<egui::TextureHandle> {
        let own = part
            .poster_url
            .as_deref()
            .filter(|url| self.poster_url(title).as_deref() != Some(url))
            .and_then(|url| self.picture(url));
        own.or_else(|| self.poster(title).map(|(texture, _)| texture))
    }

    /// Art for a strip across the whole window, at full size: fanart, else
    /// AniList's banner, else the poster blurred into a wash of its colours —
    /// see [`crate::engine::Engine::request_ambient`] — else the wide picture
    /// kept beside the files, else whatever [`Art::of`] has.
    ///
    /// Its own texture rather than the tile's: a 640 px tile picture
    /// stretched to a 1600 px hero is soft, and a 1920 px one in every tile
    /// would be most of the texture budget.
    pub fn wide(&mut self, title: &Title) -> Option<(egui::TextureHandle, ArtShape)> {
        let url = self
            .metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .and_then(|metadata| metadata.wide_art())
            .map(str::to_owned);
        if let Some(url) = url {
            let key = wide_key(&title.key);
            let engine = self.engine;
            if let Some(texture) = self
                .posters
                .texture(&key, || engine.request_art(key.clone(), url, WIDE_MAX_EDGE))
            {
                return Some((texture, ArtShape::Landscape));
            }
        } else if let Some(url) = self.poster_url(title) {
            let key = ambient_key(&title.key);
            let engine = self.engine;
            if let Some(texture) = self
                .posters
                .texture(&key, || engine.request_ambient(key.clone(), url))
            {
                return Some((texture, ArtShape::Landscape));
            }
        } else if let Some(texture) = title
            .poster_node()
            .and_then(|node| self.of_file(Picture::Backdrop, node))
        {
            return Some((texture, ArtShape::Landscape));
        }
        self.of(title)
    }

    /// The colour of whatever [`Art::wide`] is drawing for `title`, once it
    /// has arrived — what that title's veils are tinted with. See
    /// [`theme::mood_veil`].
    pub fn mood(&self, title: &Title) -> Option<egui::Color32> {
        [wide_key, ambient_key, poster_key]
            .into_iter()
            .map(|key| key(&title.key))
            // The tile's own picture last: what `wide` falls back on.
            .chain(std::iter::once(title.key.clone()))
            .find_map(|key| self.posters.mood(&key))
            .or_else(|| {
                let node = title.poster_node()?;
                [Picture::Backdrop, Picture::Poster]
                    .into_iter()
                    .find_map(|picture| self.thumbs.mood(&picture_key(picture, node)))
            })
    }

    /// Whether `title` has a picture made for a strip across the window, rather
    /// than [`Art::wide`] standing one in.
    pub fn has_wide_art(&self, title: &Title) -> bool {
        self.metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .is_some_and(|metadata| metadata.wide_art().is_some())
    }

    fn poster_url(&self, title: &Title) -> Option<String> {
        self.metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .and_then(|metadata| metadata.poster_url.clone())
    }

    /// The title's name as lettering, trimmed to it, when the provider has
    /// one and it has arrived. Drawn over wide art in place of the name.
    pub fn logo(&mut self, title: &Title) -> Option<egui::TextureHandle> {
        let url = self
            .metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .and_then(|metadata| metadata.logo_url.clone())?;
        let key = logo_key(&title.key);
        let engine = self.engine;
        self.posters
            .texture(&key, || engine.request_logo(key.clone(), url))
    }

    /// The picture for a title, and how to fit it.
    ///
    /// Provider artwork first, then what the files have, then nothing. That
    /// order is deliberate: a provider's poster is *of the title*, where the
    /// files may have no more than a frame of the first episode. Both beat
    /// initials.
    pub fn of(&mut self, title: &Title) -> Option<(egui::TextureHandle, ArtShape)> {
        if let Some((url, shape)) = self
            .metadata
            .get(&title.key)
            .and_then(|record| record.metadata.as_ref())
            .and_then(|metadata| metadata.tile_art())
        {
            let engine = self.engine;
            if let Some(texture) = self.posters.texture(&title.key, || {
                engine.request_poster(title.key.clone(), url.to_string())
            }) {
                return Some((texture, shape));
            }
        }

        let texture = self.of_file(Picture::Poster, title.poster_node()?)?;
        // A cover kept with the files is upright; a frame is not. The picture
        // says which it turned out to be.
        let size = texture.size_vec2();
        let shape = if size.y > size.x {
            ArtShape::Portrait
        } else {
            ArtShape::Landscape
        };
        Some((texture, shape))
    }
}

/// The central panel's margin around every page. Anything drawn edge to edge —
/// the library's banner, the title page's band — reaches past it.
pub const PAGE_MARGIN: egui::Vec2 = egui::vec2(24.0, 16.0);

/// The texture key of a title's cover, beside [`Art::of`]'s, which is the
/// title key itself.
pub fn poster_key(title_key: &str) -> String {
    format!("poster:{title_key}")
}

/// The texture key of a title's full-size wide art.
pub fn wide_key(title_key: &str) -> String {
    format!("wide:{title_key}")
}

/// The texture key of a title's poster blurred for a band.
pub fn ambient_key(title_key: &str) -> String {
    format!("ambient:{title_key}")
}

/// A title's logo in place of its name in Display type, when there is one to
/// draw; `None` leaves the caller to set the name as it does.
///
/// At most `max_height` tall and as wide as the space allows, up to 420 px —
/// a logo the width of the column shouts. A light palette keeps the name: a
/// clear logo is lettering made for dark art, white as often as not, and over
/// a near-white veil it is gone.
pub fn logo_heading(
    ui: &mut egui::Ui,
    art: &mut Art<'_>,
    title: &Title,
    max_height: f32,
) -> Option<egui::Response> {
    if theme::palette().light {
        return None;
    }
    let texture = art.logo(title);
    // From nothing rather than from the name it replaces: the name is gone the
    // frame the logo is ready, and a logo easing in reads as it arriving.
    let shown = ui.ctx().animate_bool_with_time(
        ui.id().with(("logo", &title.key)),
        texture.is_some(),
        theme::motion::ARRIVE,
    );
    let texture = texture?;
    let aspect = texture.aspect_ratio().max(0.1);
    let width = ui.available_width().min(420.0).min(max_height * aspect);
    let size = egui::vec2(width, width / aspect);
    Some(
        ui.add(
            egui::Image::new((texture.id(), size)).tint(egui::Color32::WHITE.gamma_multiply(shown)),
        )
        .on_hover_text(art.name(title)),
    )
}

/// The texture key of a title's logo.
pub fn logo_key(title_key: &str) -> String {
    format!("logo:{title_key}")
}

/// `24 min`, `2 h 4 min`, `2 h`: a provider's running time in minutes.
pub fn format_runtime(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// "just now", "5 min ago", "3 h ago", "2 days ago": how long before `now`
/// the Unix time `at` was.
pub fn ago(at: i64, now: i64) -> String {
    let ago = (now - at).max(0);
    match ago {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", ago / 60),
        3600..86_400 => format!("{} h ago", ago / 3600),
        86_400..172_800 => "1 day ago".to_owned(),
        _ => format!("{} days ago", ago / 86_400),
    }
}

/// `1:03:47`, or `4:12` for anything under an hour.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--:--".into();
    }
    let total = seconds.round() as u64;
    let (hours, minutes, secs) = (total / 3600, (total / 60) % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// `1.25×`, or `1×`.
pub fn format_speed(speed: f64) -> String {
    let text = format!("{speed:.2}");
    format!("{}×", text.trim_end_matches('0').trim_end_matches('.'))
}

/// `+0.3 s`, `−1.2 s` or `0 s`: a subtitle delay, signed so the direction
/// reads without knowing which way mpv counts.
pub fn format_delay(seconds: f64) -> String {
    if seconds.abs() < 0.05 {
        "0 s".to_owned()
    } else if seconds > 0.0 {
        format!("+{seconds:.1} s")
    } else {
        format!("−{:.1} s", -seconds)
    }
}

/// `1.4 GiB`, for what a file costs to watch.
pub fn format_size(bytes: i64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes.max(0) as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A section title with a rule under it.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(theme::space::S);
    ui.label(
        theme::Role::Section
            .rich(text)
            .strong()
            .color(theme::text()),
    );
    ui.add_space(theme::space::XXS);
}

/// Small grey text, for everything that is context rather than content.
pub fn muted(text: impl Into<String>) -> egui::RichText {
    theme::Role::Caption.rich(text).color(theme::muted())
}

/// A line of facts — `Series · ★ 8.4 · Drama` — in [`muted`], with the rating
/// star in the warm highlight: the one bit of copper on a title's page.
pub fn facts(text: &str) -> egui::text::LayoutJob {
    let star = egui_phosphor::regular::STAR;
    let font = theme::Role::Caption.font();
    let mut job = egui::text::LayoutJob::default();
    let mut rest = text;
    while let Some(at) = rest.find(star) {
        job.append(
            &rest[..at],
            0.0,
            egui::TextFormat::simple(font.clone(), theme::muted()),
        );
        job.append(
            star,
            0.0,
            egui::TextFormat::simple(font.clone(), theme::highlight()),
        );
        rest = &rest[at + star.len()..];
    }
    job.append(rest, 0.0, egui::TextFormat::simple(font, theme::muted()));
    job
}

/// The one button style that means "this is the action".
pub fn accent_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    filled(ui, text, Fill::Accent, Vec2::new(0.0, 0.0))
}

/// The button beside the accent one: the same shape, in a film of the text
/// colour, so "Start over" next to "Resume" reads as the alternative rather
/// than as a second, unrelated kind of control.
pub fn tonal_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    filled(ui, text, Fill::Tonal, Vec2::new(0.0, 0.0))
}

/// My List's button: `+ My List` to put the title on it, `✓ My List` once it
/// is, which takes it off again.
pub fn list_button(ui: &mut egui::Ui, key: &str, on_list: bool, actions: &mut Vec<Action>) {
    let label = if on_list {
        format!("{}  My List", egui_phosphor::regular::CHECK)
    } else {
        format!("{}  My List", egui_phosphor::regular::PLUS)
    };
    let response = tonal_button(ui, &label).on_hover_text(if on_list {
        "On My List. Click to take it off"
    } else {
        "Put it on My List, to find it again on every device"
    });
    if response.clicked() {
        actions.push(Action::SetOnList {
            key: key.to_owned(),
            on: !on_list,
        });
    }
}

/// A button laid over the picture: dark glass and white ink, whatever the
/// theme, because what is under it is a video frame and not the page.
pub fn glass_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    filled(ui, text, Fill::Glass, Vec2::new(0.0, 0.0))
}

/// The search box in the top bar: a magnifier, the text, and a way to clear it.
///
/// Escape inside it clears it. `focus` puts the caret in it this frame — which
/// is what `Ctrl+F` and `/` ask for from anywhere in the library.
///
/// Empty and with the caret in it, it offers the `recent` searches under it.
/// Picking one fills the box; the return says the viewer asked to forget them.
pub fn search_field(
    ui: &mut egui::Ui,
    search: &mut String,
    focus: bool,
    recent: &[String],
) -> bool {
    let id = egui::Id::new("library-search");
    let width = ui.max_rect().width().clamp(100.0, 320.0);
    let height = theme::CONTROL;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let has_focus = ui.memory(|memory| memory.has_focus(id));
    let lit = ui
        .ctx()
        .animate_bool_with_time(id.with("lit"), has_focus, theme::motion::HOVER);

    let radius = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(outer, radius, theme::card());
    ui.painter().rect_stroke(
        outer,
        radius,
        Stroke::new(
            1.0,
            theme::card_hover().lerp_to_gamma(theme::accent_ink(), lit),
        ),
        egui::StrokeKind::Inside,
    );

    // A magnifier: a ring and a handle, so no font has to have the glyph.
    let ink = theme::muted().lerp_to_gamma(theme::text(), lit);
    let lens = egui::pos2(outer.left() + 16.0, outer.center().y - 1.0);
    ui.painter().circle_stroke(lens, 5.0, Stroke::new(1.5, ink));
    ui.painter().line_segment(
        [lens + Vec2::new(3.6, 3.6), lens + Vec2::new(7.0, 7.0)],
        Stroke::new(1.5, ink),
    );

    let clear_width = if search.is_empty() { 0.0 } else { 26.0 };
    let field_rect = Rect::from_min_max(
        egui::pos2(outer.left() + 28.0, outer.top()),
        egui::pos2(outer.right() - 8.0 - clear_width, outer.bottom()),
    );
    // In a child of its own and not `ui.put`, which moves the row's cursor to
    // the end of the text: inside the box, so in a row filled from the right
    // whatever came next was drawn over the box's left end.
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(field_rect).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    let response = field.add(
        egui::TextEdit::singleline(search)
            .id(id)
            .frame(egui::Frame::NONE)
            .hint_text(if has_focus {
                "Titles, episodes, people"
            } else {
                "Search   Ctrl+F"
            })
            .vertical_align(egui::Align::Center)
            .desired_width(field_rect.width()),
    );
    if focus {
        response.request_focus();
    }
    if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        search.clear();
        response.surrender_focus();
    }

    if !search.is_empty() {
        let clear = Rect::from_center_size(
            egui::pos2(outer.right() - 18.0, outer.center().y),
            Vec2::splat(18.0),
        );
        let response = ui.interact(clear, id.with("clear"), Sense::click());
        let ink = if response.hovered() {
            theme::text()
        } else {
            theme::muted()
        };
        let c = clear.center();
        let d = 3.5;
        ui.painter().line_segment(
            [c + Vec2::new(-d, -d), c + Vec2::new(d, d)],
            Stroke::new(1.5, ink),
        );
        ui.painter().line_segment(
            [c + Vec2::new(-d, d), c + Vec2::new(d, -d)],
            Stroke::new(1.5, ink),
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .hint("Clear (Esc)")
            .clicked()
        {
            search.clear();
        }
    }

    // Kept up while the pointer is over it as well as while the box has the
    // caret: pressing on it takes the caret away before the click lands.
    let popup = id.with("recent");
    let over = ui
        .data(|data| data.get_temp::<bool>(popup))
        .unwrap_or(false);
    let mut forget = false;
    if search.is_empty() && !recent.is_empty() && (response.has_focus() || over) {
        let mut picked = None;
        let shown = egui::Area::new(popup)
            .order(egui::Order::Foreground)
            .fixed_pos(outer.left_bottom() + Vec2::new(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    ui.label(
                        theme::Role::Caption
                            .rich("Recent searches")
                            .color(theme::muted()),
                    );
                    for query in recent {
                        if ui
                            .add(
                                egui::Button::selectable(false, query.as_str())
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            picked = Some(query.clone());
                        }
                    }
                    ui.separator();
                    forget = ui
                        .add(
                            egui::Button::selectable(false, muted("Clear recent searches"))
                                .frame_when_inactive(false),
                        )
                        .clicked();
                });
            });
        let over = shown.response.contains_pointer();
        ui.data_mut(|data| data.insert_temp(popup, over && !forget && picked.is_none()));
        if let Some(query) = picked {
            *search = query;
        }
    } else {
        ui.data_mut(|data| data.remove::<bool>(popup));
    }
    forget
}

/// A thin bar in the accent, for how far something has got.
///
/// egui's own progress bar is one flat colour with the percentage written over
/// it; this is the same bar the tiles and the seek bar use, so a download reads
/// as part of the same app.
pub fn progress_bar(ui: &mut egui::Ui, fraction: f32, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(theme::radius::BAR);
        ui.painter().rect_filled(rect, radius, theme::card_hover());
        let mut done = rect;
        done.set_width(rect.width() * fraction.clamp(0.0, 1.0));
        if done.width() > 0.5 {
            theme::accent_fill(ui.painter(), done, radius, 0.0);
        }
    }
    response
}

/// A centred message for a page with nothing on it: what is missing, and what
/// to do about it.
pub fn empty_state(ui: &mut egui::Ui, heading: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        // The mark, faint: the page is empty, not broken, and it is still
        // this app's page.
        let mark = theme::brand_mark(ui.ctx());
        ui.add(
            egui::Image::new((mark.id(), Vec2::splat(64.0)))
                .tint(Color32::WHITE.gamma_multiply(0.35)),
        );
        ui.add_space(theme::space::L);
        ui.label(theme::Role::Title.rich(heading).strong());
        ui.add_space(theme::space::S);
        ui.label(muted(body));
    });
}

/// The danger colour as a button: for the one choice in a dialog that cannot be
/// taken back.
pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(theme::background()))
            .fill(theme::danger()),
    )
}

/// What a viewer answered a [`confirm`] dialog with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Still open.
    Pending,
    Confirmed,
    /// Cancelled — by the button, Escape, or a click beside the dialog.
    Declined,
}

/// A question with two answers, over everything else.
///
/// For the actions that destroy something the viewer cannot get back from
/// inside the app — stored secrets, downloaded bytes. Everything else acts on
/// the click.
pub fn confirm(ctx: &egui::Context, id: &str, heading: &str, body: &str, verb: &str) -> Answer {
    confirm_with(ctx, id, heading, body, verb, true)
}

/// [`confirm`], for a question whose yes loses nothing — a large download —
/// and so is the accent rather than the danger colour.
pub fn confirm_with(
    ctx: &egui::Context,
    id: &str,
    heading: &str,
    body: &str,
    verb: &str,
    destroys: bool,
) -> Answer {
    let mut answer = Answer::Pending;
    let modal = egui::Modal::new(egui::Id::new(("confirm", id)))
        .frame(
            egui::Frame::new()
                .fill(theme::surface())
                .inner_margin(egui::Margin::same(18))
                .corner_radius(CornerRadius::same(theme::radius::LG)),
        )
        .show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(
                theme::Role::Heading
                    .rich(heading)
                    .strong()
                    .color(theme::text()),
            );
            ui.add_space(theme::space::S);
            ui.label(theme::Role::Body.rich(body).color(theme::muted()));
            ui.add_space(theme::space::XL);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let yes = if destroys {
                    danger_button(ui, verb)
                } else {
                    accent_button(ui, verb)
                };
                if yes.clicked() {
                    answer = Answer::Confirmed;
                }
                if ui.button("Cancel").clicked() {
                    answer = Answer::Declined;
                }
            });
        });
    if answer == Answer::Pending && modal.should_close() {
        answer = Answer::Declined;
    }
    answer
}

/// What [`filled`] paints behind its label.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    /// The accent, gradient and all.
    Accent,
    /// Nothing — something else already painted the accent here, and the label
    /// only has to be legible on it.
    Ink,
    /// Nothing at rest, the hover colour under the pointer.
    None,
    /// A film of the text colour over whatever is behind it.
    Tonal,
    /// Dark glass over the picture.
    Glass,
}

/// Keep selection and its contrasting label together, even during a page change.
pub fn tabs(ui: &mut egui::Ui, items: &[(&str, bool)]) -> Option<usize> {
    // Reserved now, filled in below: everything drawn after this lands on top
    // of it whatever it turns out to be.
    let pill = ui.painter().add(egui::Shape::Noop);

    let mut clicked = None;
    let mut selected = None;
    for (index, (text, is_selected)) in items.iter().enumerate() {
        let response = tab(ui, *is_selected, text);
        if *is_selected {
            selected = Some(response.rect);
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }

    if let Some(target) = selected {
        let rect = target;
        ui.painter().set(
            pill,
            theme::accent_shape(ui.ctx(), rect, CornerRadius::same(theme::radius::PILL)),
        );
    }

    clicked
}

/// One tab. The selected one is ink on the pill [`tabs`] draws; the others are
/// text until the pointer is over them.
fn tab(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    filled(
        ui,
        text,
        if selected { Fill::Ink } else { Fill::None },
        Vec2::new(4.0, 0.0),
    )
}

/// A button painted by hand, so that "filled with the accent" can mean a
/// gradient.
///
/// `egui::Button` takes a single `Color32` and there is no way in to give it
/// anything else, so the fill, the label and the hover states are all drawn
/// here. Everything else — sizing, padding, the click — is still egui's.
fn filled(ui: &mut egui::Ui, text: &str, fill: Fill, extra: Vec2) -> egui::Response {
    filled_as(ui, text, text, fill, extra, Vec2::new(0.0, theme::CONTROL))
}

/// One choice of a [`widgets::segmented`] row: the accent when it is the one
/// chosen, text otherwise. `height` is what is left of the row's height
/// inside the segmented frame.
pub(crate) fn segment(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    height: f32,
) -> egui::Response {
    filled_as(
        ui,
        text,
        text,
        if selected { Fill::Accent } else { Fill::None },
        Vec2::ZERO,
        Vec2::new(0.0, height),
    )
}

/// [`filled`], with a name for a screen reader that is not the face — a
/// dropdown's face ends in a caret glyph — and a width it is never narrower
/// than, so a label that changes does not move what follows it.
///
/// `size` is the least it comes to: [`theme::CONTROL`] tall for anything in
/// a row with other controls, see there.
fn filled_as(
    ui: &mut egui::Ui,
    text: &str,
    name: &str,
    fill: Fill,
    extra: Vec2,
    size: Vec2,
) -> egui::Response {
    let least = size;
    let padding = ui.spacing().button_padding + extra;
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        Color32::PLACEHOLDER,
    );
    // The height is the row's, not the text's: padding that would push a
    // large text size past it is given up rather than the row grown.
    let size = Vec2::new(
        (galley.size().x + padding.x * 2.0).max(least.x),
        least.y.max(galley.size().y),
    );

    let (_, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.named(name);
    paint_filled(ui, &response, fill, galley);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A round button [`theme::CONTROL`] across with a glyph in it: Refresh,
/// Group franchises. `selected` fills it with the accent, for one that is a
/// switch.
pub fn icon_button(ui: &mut egui::Ui, glyph: &str, name: &str, selected: bool) -> egui::Response {
    let (_, response) = ui.allocate_exact_size(Vec2::splat(theme::CONTROL), Sense::click());
    let response = response.named(name);
    let galley = ui.painter().layout_no_wrap(
        glyph.to_owned(),
        theme::Role::Body.font(),
        Color32::PLACEHOLDER,
    );
    paint_filled(
        ui,
        &response,
        if selected { Fill::Accent } else { Fill::Tonal },
        galley,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tonal pill that opens a menu under it: the sort order, a filter, a season
/// past the handful that fit as pills, a title's More.
///
/// egui's `ComboBox` and `menu_button` are each their own height and their own
/// corner, which is most of why a row with one of them in it looked unaligned.
/// The menu is egui's.
pub fn dropdown<R>(
    ui: &mut egui::Ui,
    label: &str,
    min_width: f32,
    menu: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let face = format!("{label}  {}", egui_phosphor::regular::CARET_DOWN);
    let response = filled_as(
        ui,
        &face,
        label,
        Fill::Tonal,
        Vec2::ZERO,
        Vec2::new(min_width, theme::CONTROL),
    );
    egui::Popup::menu(&response)
        .gap(theme::space::XS)
        .show(|ui| {
            ui.set_min_width(response.rect.width());
            menu(ui)
        })
        .map(|shown| shown.inner)
}

/// What is running — a crawl, a match, a connection — as a pill with a
/// spinner, and a ✕ that stops it when `stop` names what stopping does.
///
/// Returns whether the ✕ was clicked.
pub fn status_pill(ui: &mut egui::Ui, text: &str, stop: Option<&str>) -> bool {
    const STATUS_TEXT: f32 = 160.0;
    const SPINNER: f32 = 14.0;
    const CLOSE: f32 = 24.0;
    let pad = theme::space::L;
    let gap = theme::space::S;
    // One line, cut short with an ellipsis: a crawl of one share names it,
    // and a long share name pushed the pill over the tabs.
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        theme::Role::Caption.font(),
        Color32::PLACEHOLDER,
        STATUS_TEXT,
    );
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let close_width = if stop.is_some() { gap + CLOSE } else { 0.0 };
    // Short of the right edge by what the ✕ takes, so its circle sits as far
    // in from the pill's end as the spinner does from the start.
    let right_pad = if stop.is_some() { 5.0 } else { pad };
    let size = Vec2::new(
        pad + SPINNER + gap + galley.size().x + close_width + right_pad,
        theme::CONTROL,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let response = response.named(text);
    let radius = CornerRadius::same(theme::radius::PILL);
    ui.painter().rect_filled(rect, radius, tonal_film());

    let spinner = Rect::from_center_size(
        egui::pos2(rect.left() + pad + SPINNER / 2.0, rect.center().y),
        Vec2::splat(SPINNER),
    );
    egui::Spinner::new()
        .size(SPINNER)
        .color(theme::muted())
        .paint_at(ui, spinner);
    let at = egui::pos2(
        spinner.right() + gap,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, theme::muted());

    let Some(stop) = stop else {
        return false;
    };
    let close = Rect::from_center_size(
        egui::pos2(rect.right() - right_pad - CLOSE / 2.0, rect.center().y),
        Vec2::splat(CLOSE),
    );
    let button = ui
        .interact(close, response.id.with("stop"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .hint(stop);
    let hover = ui.ctx().animate_bool_with_time(
        button.id.with("hover"),
        button.hovered(),
        theme::motion::HOVER,
    );
    if hover > 0.0 {
        ui.painter().circle_filled(
            close.center(),
            CLOSE / 2.0,
            theme::card_hover().gamma_multiply(hover),
        );
    }
    let ink = theme::muted().lerp_to_gamma(theme::text(), hover);
    let c = close.center();
    let d = 3.5;
    ui.painter().line_segment(
        [c + Vec2::new(-d, -d), c + Vec2::new(d, d)],
        Stroke::new(1.5, ink),
    );
    ui.painter().line_segment(
        [c + Vec2::new(-d, d), c + Vec2::new(d, -d)],
        Stroke::new(1.5, ink),
    );
    if button.has_focus() {
        theme::focus_ring(ui.painter(), close, radius);
    }
    button.clicked()
}

/// A row of controls [`theme::CONTROL`] tall, all on one centre line.
///
/// A plain `ui.horizontal` starts at the default height and grows to its
/// tallest child, leaving the children placed before that one where they were:
/// high. A row whose height is known before anything is put in it has nothing
/// to grow.
pub fn bar_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), theme::CONTROL),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            // A row nested in this one starts at this height too, rather than
            // at egui's 30 px with a control growing it downwards, off centre.
            ui.spacing_mut().interact_size.y = theme::CONTROL;
            add(ui)
        },
    )
    .inner
}

/// The film a tonal control is drawn in: the text colour, faint.
fn tonal_film() -> Color32 {
    if theme::palette().light {
        Color32::from_black_alpha(16)
    } else {
        Color32::from_white_alpha(22)
    }
}

/// Everything [`filled`] draws, into the rect `response` already holds:
/// the fill, the hover and press veils, the label, the focus ring.
fn paint_filled(
    ui: &egui::Ui,
    response: &egui::Response,
    fill: Fill,
    galley: std::sync::Arc<egui::Galley>,
) {
    let rect = response.rect;
    if !ui.is_rect_visible(rect) {
        return;
    }

    let radius = CornerRadius::same(theme::radius::PILL);
    // Eased rather than switched, so the veil arrives over a few frames instead
    // of appearing whole the moment the pointer crosses the edge. The press is
    // quicker than the hover: a click should feel like it registered, not like
    // it was considered.
    let ctx = ui.ctx().clone();
    let hover = ctx.animate_bool_with_time(
        response.id.with("hover"),
        response.hovered(),
        theme::motion::HOVER,
    );
    let press = ctx.animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        theme::motion::PRESS,
    );
    let lift = 0.10 * hover * (1.0 - press) - 0.14 * press;

    // Keep hover and press overlays away from the contrast threshold.
    let lift = if matches!(fill, Fill::Accent | Fill::Ink) {
        let c = theme::on_accent();
        if c.r() > 128 { -lift.abs() } else { lift.abs() }
    } else {
        lift
    };
    let ink = match fill {
        Fill::Accent => {
            theme::accent_fill(ui.painter(), rect, radius, lift);
            theme::on_accent()
        }
        // The pill is already under this one; only the veil is missing.
        Fill::Ink => {
            theme::veil_over(ui.painter(), rect, radius, lift);
            theme::on_accent()
        }
        Fill::None => {
            if hover > 0.0 {
                ui.painter()
                    .rect_filled(rect, radius, theme::card_hover().gamma_multiply(hover));
            }
            theme::muted().lerp_to_gamma(theme::text(), hover)
        }
        Fill::Tonal => {
            ui.painter().rect_filled(rect, radius, tonal_film());
            theme::veil_over(ui.painter(), rect, radius, lift);
            theme::text()
        }
        Fill::Glass => {
            ui.painter()
                .rect_filled(rect, radius, Color32::from_black_alpha(140));
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, Color32::from_white_alpha(18)),
                egui::StrokeKind::Inside,
            );
            theme::veil_over(ui.painter(), rect, radius, lift);
            Color32::WHITE
        }
    };
    // A disabled control is drawn at part strength: the ink is what says what
    // the button is, so that is what fades.
    let ink = if ui.is_enabled() {
        ink
    } else {
        ink.gamma_multiply(0.4)
    };

    let position = rect.center() - galley.size() / 2.0;
    ui.painter().galley(position, galley, ink);
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect, radius);
    }
}

/// The mark and the name, as the top bar and the About page show them.
/// `size` is the mark's height; the name is set to sit beside it.
pub fn brand(ui: &mut egui::Ui, size: f32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::M;
        let mark = theme::brand_mark(ui.ctx());
        ui.add(egui::Image::new((mark.id(), Vec2::splat(size))));
        let role = if size >= 48.0 {
            theme::Role::Display
        } else {
            theme::Role::Heading
        };
        ui.label(role.rich(crate::APP_NAME).strong().color(theme::text()));
    })
    .response
}

/// What a tile shows.
pub struct Card<'a> {
    /// The picture and how to fit it. `None` draws the placeholder.
    pub art: Option<(egui::TextureHandle, ArtShape)>,
    pub name: &'a str,
    pub subtitle: String,
    /// Fraction watched, drawn as a bar across the bottom of the still.
    pub progress: Option<f32>,
    /// A short label in the corner — `S01E04`.
    pub badge: Option<String>,
    /// Whether the badge is news — `3 new` — and wears the warm highlight
    /// rather than dark glass.
    pub badge_warm: bool,
    /// How wide to draw it.
    ///
    /// A grid flexes this so its rows reach the right edge of the window; a
    /// sideways-scrolling shelf has no edge to reach and passes
    /// [`theme::CARD_WIDTH`].
    pub width: f32,
    /// The picture's height over its width: [`theme::CARD_ASPECT`] for a
    /// still, [`theme::POSTER_ASPECT`] for a cover.
    pub aspect: f32,
}

/// Two lines of name plus one of subtitle. Fixed, because the tile is allocated
/// before the name is laid out — and because a grid whose rows are each a
/// different height by title length reads as broken.
///
/// The 6 px gap above the name, two 17 px rows of Body, the 2 px between name
/// and subtitle and a 15 px row of Caption come to 57; at 54 the subtitle under
/// a two-line name was cut through its middle.
const CARD_TEXT_HEIGHT: f32 = 60.0;

/// How tall [`card`] draws a tile of this width and shape, so a grid can step
/// over rows it does not draw.
pub fn card_height(width: f32, aspect: f32) -> f32 {
    (width * aspect).round() + CARD_TEXT_HEIGHT
}

/// The room a [`card`] takes, for one off screen: allocated, named and
/// focusable like the card, so the keyboard still reaches it and brings it
/// into view, but with no picture asked for and no text laid out.
///
/// Allocated the same way as [`card`], so a tile keeps its id, and its focus,
/// as it scrolls in and out of view.
pub fn card_slot(ui: &mut egui::Ui, name: &str, width: f32, aspect: f32) -> egui::Response {
    let (_, response) =
        ui.allocate_exact_size(Vec2::new(width, card_height(width, aspect)), Sense::click());
    let response = response.named(name);
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

/// Draw one tile and report whether it was clicked.
///
/// A landscape picture is cropped to fill: a grid of differently-shaped black
/// bars reads as broken, and a video still is not a composition anyone framed,
/// so nothing is lost by trimming it. A *poster* is fitted instead, because
/// cropping a 2:3 poster to 16:9 removes most of what makes it recognisable —
/// the title, usually. The gap it leaves is filled with the card colour, which
/// reads as deliberate in a way a stretched poster does not.
pub fn card(ui: &mut egui::Ui, card: Card<'_>) -> egui::Response {
    let width = card.width;
    let image_height = (width * card.aspect).round();
    // A cover fitted into a still-shaped tile is drawn whole; into a tile its
    // own shape, it fills it like anything else.
    let fit = card.aspect < 1.0;
    let text_height = CARD_TEXT_HEIGHT;
    let radius = CornerRadius::same(theme::radius::MD);

    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, image_height + text_height), Sense::click());
    let response = if card.subtitle.is_empty() {
        response.named(card.name)
    } else {
        response.named(format!("{}, {}", card.name, card.subtitle))
    };
    // Reached with the arrow keys or Tab: bring it into view, before the
    // early return below would skip a tile that is just off screen.
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let resting = Rect::from_min_size(rect.min, Vec2::new(width, image_height));
    // Hover is a value, not a flag: the border, the lift and the shadow all
    // ride it, so they arrive together rather than each snapping on its own.
    // egui drives this from wall-clock time, so it is the same speed whatever
    // the frame rate — and it needs no state kept here.
    // Focus lifts a tile the way the pointer does, and adds a ring of its own,
    // so the keyboard can be followed across the grid.
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        theme::motion::HOVER,
    );
    let focus = ui.ctx().animate_bool_with_time(
        response.id.with("focus"),
        response.has_focus(),
        theme::motion::HOVER,
    );
    // The picture grows towards the viewer into the gap around it, which is
    // what says "this one" across a shelf of near-identical rectangles. The
    // name under it stays put, so the row's text never wobbles.
    let image_rect = resting.expand2(resting.size() * lift_per_side(width) * hover);
    // The picture arrives whenever its download finishes, several frames after
    // the tile first drew. Fading it in over the placeholder turns a wall of
    // letters popping into stills into one settle.
    let art_in = ui.ctx().animate_bool_with_time(
        response.id.with("art"),
        card.art.is_some(),
        theme::motion::ARRIVE,
    );
    let painter = ui.painter();

    if hover > 0.0 {
        painter.add(theme::tile_shadow(hover).as_shape(image_rect, radius));
    }
    painter.rect_filled(image_rect, radius, theme::card());

    // Under the picture, not instead of it: it is what shows through while the
    // art fades in, and it is the whole tile when there is no art to come.
    if art_in < 1.0 {
        placeholder(painter, image_rect, card.name, 1.0 - art_in);
    }

    // White because a textured rect *multiplies* its fill by the texture; the
    // alpha on it is what fades the picture in.
    let ink = Color32::WHITE.gamma_multiply(art_in);
    match &card.art {
        Some((texture, ArtShape::Landscape)) => {
            let size = texture.size_vec2();
            painter.add(
                egui::epaint::RectShape::filled(image_rect, radius, ink)
                    .with_texture(texture.id(), cover_uv(size, image_rect.size())),
            );
        }
        Some((texture, ArtShape::Portrait)) if fit => {
            // The cover, cropped to fill the frame and dimmed, behind the cover
            // whole: a poster on a bare card in a 16:9 frame looked like a
            // picture that had failed to fill its slot.
            painter.add(
                egui::epaint::RectShape::filled(
                    image_rect,
                    radius,
                    Color32::from_gray(70).gamma_multiply(art_in),
                )
                .with_texture(
                    texture.id(),
                    cover_uv(texture.size_vec2(), image_rect.size()),
                ),
            );
            painter.add(
                egui::epaint::RectShape::filled(
                    contain_rect(texture.size_vec2(), image_rect),
                    radius,
                    ink,
                )
                .with_texture(
                    texture.id(),
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                ),
            );
        }
        Some((texture, ArtShape::Portrait)) => {
            painter.add(
                egui::epaint::RectShape::filled(image_rect, radius, ink).with_texture(
                    texture.id(),
                    cover_uv(texture.size_vec2(), image_rect.size()),
                ),
            );
        }
        None => {}
    }

    if let Some(badge) = &card.badge {
        let anchor = image_rect.right_top() + Vec2::new(-8.0, 8.0);
        let (fill, ink) = if card.badge_warm {
            let palette = theme::palette();
            let ink = if palette.light {
                Color32::WHITE
            } else {
                palette.background
            };
            (palette.highlight, ink)
        } else {
            (Color32::from_black_alpha(180), Color32::WHITE)
        };
        let galley = painter.layout_no_wrap(badge.clone(), theme::Role::Micro.font(), ink);
        let background = Rect::from_min_size(
            anchor - Vec2::new(galley.size().x + 12.0, 0.0),
            galley.size() + Vec2::new(12.0, 4.0),
        );
        painter.rect_filled(background, CornerRadius::same(theme::radius::BADGE), fill);
        painter.galley(background.min + Vec2::new(6.0, 2.0), galley, ink);
    }

    if let Some(progress) = card.progress {
        let clip_rect = Rect::from_min_size(
            image_rect.left_bottom() - Vec2::new(0.0, 4.0),
            Vec2::new(width, 4.0),
        );
        let clipped_painter = painter.with_clip_rect(clip_rect);

        let track = Rect::from_min_size(
            image_rect.left_bottom() - Vec2::new(0.0, 16.0),
            Vec2::new(width, 16.0),
        );
        let track_radius = CornerRadius {
            nw: 0,
            ne: 0,
            sw: 8,
            se: 8,
        };
        clipped_painter.rect_filled(track, track_radius, Color32::from_black_alpha(150));

        let mut played = track;
        played.set_width(track.width() * progress.clamp(0.0, 1.0));

        let played_radius = CornerRadius {
            nw: 0,
            ne: 0,
            sw: 8,
            se: if played.max.x >= track.max.x - 0.1 {
                8
            } else {
                0
            },
        };
        theme::accent_fill(&clipped_painter, played, played_radius, 0.0);
    }

    if hover > 0.0 {
        painter.rect_stroke(
            image_rect,
            radius,
            Stroke::new(2.0, theme::accent_ink().gamma_multiply(hover)),
            egui::StrokeKind::Inside,
        );
    }
    if focus > 0.0 {
        let mut faded = painter.clone();
        faded.multiply_opacity(focus);
        theme::focus_ring(&faded, image_rect.expand(2.0), radius);
    }

    let text_rect = Rect::from_min_size(
        resting.left_bottom() + Vec2::new(0.0, 6.0),
        Vec2::new(width, text_height - 6.0),
    );
    let painter = painter.with_clip_rect(text_rect);
    // Long titles are the normal case in a release-named library, so the name
    // is capped at two lines with an ellipsis rather than allowed to grow into
    // the line below it.
    let mut job = egui::text::LayoutJob::simple(
        card.name.to_string(),
        theme::Role::Body.font(),
        theme::text(),
        width,
    );
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let name = painter.layout_job(job);
    let clipped = name.elided;
    let name_height = name.size().y;
    painter.galley(text_rect.min, name, theme::text());
    painter.text(
        text_rect.min + Vec2::new(0.0, name_height + 2.0),
        Align2::LEFT_TOP,
        card.subtitle,
        theme::Role::Caption.font(),
        theme::muted(),
    );

    let response = if clipped {
        response.on_hover_text(card.name)
    } else {
        response
    };
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Scroll the [`shelf`] of this id, drawn next into the same `ui`, by `delta`.
pub fn turn_shelf(ui: &egui::Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, delta: f32) {
    let page = shelf_page(ui, &id_salt);
    ui.ctx().data_mut(|data| data.insert_temp(page, -delta));
}

/// Where a shelf looks for how far to turn.
fn shelf_page(ui: &egui::Ui, id_salt: &(impl std::hash::Hash + std::fmt::Debug)) -> egui::Id {
    ui.id().with(("shelf", id_salt)).with("page")
}

/// Every sideways row in the app: the shelves on the home page and the
/// franchise on a title's page.
///
/// What runs past either edge fades into the page rather than being cut off
/// by it, so a row says there is more without a scroll bar saying it. Under
/// the pointer, a round button at each edge with more beyond it pages the row
/// by most of its width: a mouse has no sideways wheel, and the bar was the
/// only other way across.
///
/// The row is padded by half a gap all round inside its scroll area, and the
/// area reaches the same half gap past the column on either side, so a lifted
/// tile is not clipped by the area and the tiles still line up with the
/// headings above them.
pub fn shelf<R>(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let half = (theme::CARD_GAP / 2.0) as i8;
    let id = ui.id().with(("shelf", &id_salt));
    let page = shelf_page(ui, &id_salt);
    let pending: Option<f32> = ui.ctx().data_mut(|data| data.remove_temp(page));
    let output = egui::Frame::new()
        .outer_margin(egui::Margin {
            left: -half,
            right: -half,
            top: -half,
            bottom: -half,
        })
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(id)
                .auto_shrink([false, true])
                // The fades and the edge buttons say there is more; a bar
                // under the row only drew over the captions of its last line.
                // A trackpad's sideways swipe still scrolls it.
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    if let Some(delta) = pending {
                        ui.scroll_with_delta_animation(
                            Vec2::new(delta, 0.0),
                            egui::style::ScrollAnimation::duration(SHELF_PAGE_SECONDS),
                        );
                    }
                    let row = egui::Frame::new()
                        .inner_margin(egui::Margin::same(half))
                        .show(ui, add);
                    (row.inner, row.response.rect)
                })
        })
        .inner;

    // As tall as the row that was drawn, not as the area: last on a page that
    // scrolls, the area could reach down to the bottom of the window, and the
    // paging buttons, centred in it, sat under the row rather than beside its
    // pictures.
    let (inner, row) = output.inner;
    let mut rect = output.inner_rect;
    rect.set_top(row.top());
    rect.set_bottom(row.bottom());
    let offset = output.state.offset.x;
    let overflow = (output.content_size.x - rect.width()).max(0.0);
    let ends = [
        (offset > 1.0, false, egui_phosphor::regular::CARET_LEFT, 1.0),
        (
            offset < overflow - 1.0,
            true,
            egui_phosphor::regular::CARET_RIGHT,
            -1.0,
        ),
    ];
    let pointer_in = ui.rect_contains_pointer(rect);
    let painter = ui.painter_at(rect);
    for (more, right, icon, direction) in ends {
        if !more {
            continue;
        }
        let strip = if right {
            Rect::from_min_max(egui::pos2(rect.right() - SHELF_FADE, rect.top()), rect.max)
        } else {
            Rect::from_min_max(
                rect.min,
                egui::pos2(rect.left() + SHELF_FADE, rect.bottom()),
            )
        };
        painter.add(theme::fade_shape(
            ui.ctx(),
            strip,
            theme::background(),
            theme::Direction::Horizontal,
            right,
        ));

        let button_id = id.with(right);
        let shown = ui
            .ctx()
            .animate_bool_with_time(button_id, pointer_in, theme::motion::HOVER);
        if shown == 0.0 {
            continue;
        }
        let centre = egui::pos2(
            if right {
                rect.right() - SHELF_BUTTON / 2.0 - theme::space::M
            } else {
                rect.left() + SHELF_BUTTON / 2.0 + theme::space::M
            },
            rect.center().y,
        );
        let button = Rect::from_center_size(centre, Vec2::splat(SHELF_BUTTON));
        let response = ui
            .interact(button, button_id.with("button"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let response = response.named(if right { "Scroll right" } else { "Scroll left" });
        let lit = if response.hovered() { 1.0 } else { 0.0 };
        painter.circle_filled(
            centre,
            SHELF_BUTTON / 2.0,
            Color32::from_black_alpha((150.0 + 60.0 * lit) as u8).gamma_multiply(shown),
        );
        painter.text(
            centre,
            Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(18.0),
            Color32::WHITE.gamma_multiply(shown),
        );
        if response.clicked() {
            let delta = direction * rect.width() * SHELF_PAGE;
            ui.ctx().data_mut(|data| data.insert_temp(page, delta));
            ui.ctx().request_repaint();
        }
    }
    inner
}

/// How wide the fade at a shelf's edge is.
const SHELF_FADE: f32 = 56.0;
/// The diameter of a shelf's paging buttons.
const SHELF_BUTTON: f32 = 40.0;
/// How much of a shelf's width one page moves: most of it, so the tile that
/// was cut by the edge is whole on the next page.
const SHELF_PAGE: f32 = 0.85;
const SHELF_PAGE_SECONDS: f32 = 0.35;

/// How far a lifted tile grows past each edge, as a fraction of its size:
/// [`theme::TILE_LIFT`], but never so far that it reaches into the gap's other
/// half, which belongs to the neighbour. A wide window makes wide tiles.
fn lift_per_side(width: f32) -> f32 {
    (theme::TILE_LIFT / 2.0).min((theme::CARD_GAP / 2.0 - 1.0) / width.max(1.0))
}

/// The largest centred rectangle inside `target` with `image`'s aspect ratio.
///
/// The other half of [`cover_uv`]: where that one keeps the whole rectangle and
/// trims the picture, this keeps the whole picture and gives back part of the
/// rectangle.
fn contain_rect(image: Vec2, target: Rect) -> Rect {
    if image.x <= 0.0 || image.y <= 0.0 {
        return target;
    }
    let scale = (target.width() / image.x).min(target.height() / image.y);
    Rect::from_center_size(target.center(), image * scale)
}

/// UV rectangle that crops `image` to fill `target` without distorting it.
pub fn cover_uv(image: Vec2, target: Vec2) -> Rect {
    if image.x <= 0.0 || image.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
        return Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    let image_aspect = image.x / image.y;
    let target_aspect = target.x / target.y;
    let (width, height) = if image_aspect > target_aspect {
        // Too wide: keep the full height, trim the sides.
        (target_aspect / image_aspect, 1.0)
    } else {
        (1.0, image_aspect / target_aspect)
    };
    Rect::from_center_size(egui::pos2(0.5, 0.5), Vec2::new(width, height))
}

/// What a tile with no picture shows: a quiet card with the title's name set
/// on it, as a book with no jacket shows its spine.
///
/// It used to be a ramp in a colour hashed from the name. A wall of those read
/// as confetti, and as the one part of the page nobody had designed. A flat
/// card in the surface tone with a hairline keeps the grid's rhythm, and the
/// name, in the display face, is what tells two of them apart.
pub(crate) fn placeholder(painter: &egui::Painter, rect: Rect, name: &str, opacity: f32) {
    let palette = theme::palette();
    let light = palette.light;
    let corner = CornerRadius::same(theme::radius::MD);
    painter.rect_filled(rect, corner, palette.card.gamma_multiply(opacity));
    painter.rect_stroke(
        rect,
        corner,
        egui::Stroke::new(1.0, palette.border.gamma_multiply(opacity)),
        egui::StrokeKind::Inside,
    );

    let ink = if light {
        Color32::from_black_alpha(150)
    } else {
        Color32::from_white_alpha(170)
    }
    .gamma_multiply(opacity);
    let mut job = egui::text::LayoutJob::simple(
        name.to_owned(),
        theme::Role::Heading.font(),
        ink,
        rect.width() - 28.0,
    );
    job.wrap.max_rows = 3;
    job.wrap.overflow_character = Some('…');
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    painter.galley(
        egui::pos2(rect.center().x, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
}

/// How a grid divides the width it was given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub columns: usize,
    /// What each card should be drawn at, so the row reaches both edges.
    pub width: f32,
}

/// Fit as many cards as will go, then widen them to use the rest.
///
/// [`theme::CARD_WIDTH`] is a *minimum*, not the width. Dividing by it and
/// flooring — which is what this used to do — leaves up to one whole card of
/// dead space at the right of every row, and on a wide window that reads as a
/// layout that failed to line up rather than as a margin.
pub fn columns(available: f32) -> Grid {
    columns_of(available, theme::CARD_WIDTH)
}

/// [`columns`], for cards at least `minimum` wide.
pub fn columns_of(available: f32, minimum: f32) -> Grid {
    let columns =
        (((available + theme::CARD_GAP) / (minimum + theme::CARD_GAP)).floor() as usize).max(1);
    // The gaps come out of the width before it is split. Floored, because a
    // fraction of a point times four columns is enough to push the last card
    // onto a row of its own. A window too narrow for even one full card gets a
    // card narrower than the minimum, which is better than one clipped by the
    // edge.
    let width = ((available - theme::CARD_GAP * (columns - 1) as f32) / columns as f32)
        .floor()
        .max(1.0);
    Grid { columns, width }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_control_in_a_row_is_one_control_tall_and_on_one_centre_line() {
        use super::*;
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, Default::default());
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut search = String::new();
            let rects = bar_row(ui, |ui| {
                let mut rects = Vec::new();
                let row = ui.horizontal(|ui| tabs(ui, &[("Library", true), ("History", false)]));
                rects.push(("tabs", row.response.rect));
                let row = ui.scope(|ui| {
                    widgets::segmented(ui, 0, &[(0, "Home"), (1, "All titles")]);
                });
                rects.push(("segmented", row.response.rect));
                rects.push(("accent", accent_button(ui, "Play").rect));
                rects.push(("tonal", tonal_button(ui, "My List").rect));
                rects.push(("icon", icon_button(ui, "x", "Refresh", false).rect));
                let row = ui.scope(|ui| {
                    dropdown(ui, "A – Z", 150.0, |_| ());
                });
                rects.push(("dropdown", row.response.rect));
                let row = ui.scope(|ui| {
                    status_pill(ui, "Crawling", Some("Stop"));
                });
                rects.push(("status", row.response.rect));
                let row = ui.horizontal(|ui| search_field(ui, &mut search, false, &[]));
                rects.push(("search", row.response.rect));
                rects
            });
            let centre = rects[0].1.center().y;
            for (name, rect) in rects {
                assert!(
                    (rect.height() - theme::CONTROL).abs() < 0.5,
                    "{name} is {} tall",
                    rect.height()
                );
                assert!(
                    (rect.center().y - centre).abs() < 0.5,
                    "{name} is off the row's centre line by {}",
                    rect.center().y - centre
                );
            }
        });
    }

    #[test]
    fn what_follows_the_search_box_from_the_right_stays_clear_of_it() {
        use super::*;
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, Default::default());
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            for text in ["", "a search"] {
                let mut search = text.to_owned();
                let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 40.0));
                let mut row = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(area)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                search_field(&mut row, &mut search, false, &[]);
                let search_left = row.min_rect().left();
                let pill = row.scope(|ui| status_pill(ui, "Matching", None));
                assert!(
                    pill.response.rect.right() <= search_left,
                    "the pill ends at {}, inside the search box that starts at {search_left}",
                    pill.response.rect.right()
                );
            }
        });
    }

    #[test]
    fn chips_that_do_not_fit_a_line_move_to_the_next_whole_and_stay_inside_it() {
        use super::*;
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, Default::default());
        let width = 300.0;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0));
            let mut column = ui.new_child(egui::UiBuilder::new().max_rect(area));
            let rects = column
                .horizontal_wrapped(|ui| {
                    let mut rects = Vec::new();
                    for genre in ["Action", "Drama", "Ecchi", "Horror", "Psychological"] {
                        rects.push(widgets::link_chip(ui, genre).rect);
                    }
                    for tag in ["Gore", "Monster Girl", "Super Power", "Fugitive"] {
                        rects.push(widgets::tag_chip(ui, tag).rect);
                    }
                    rects.push(widgets::chip(ui, &"A very long name ".repeat(8)).rect);
                    rects
                })
                .inner;
            let line = rects[0].height();
            for rect in &rects {
                assert!(
                    (rect.height() - line).abs() < 0.5,
                    "a chip is {} tall, not one line ({line})",
                    rect.height()
                );
                assert!(
                    rect.right() <= width + 0.5,
                    "a chip ends at {}, past the {width} column",
                    rect.right()
                );
            }
            assert!(
                rects.iter().any(|rect| rect.top() > rects[0].bottom()),
                "the chips never wrapped to a second line"
            );
            assert!(
                column.min_rect().width() <= width + 0.5,
                "the chips widened their column to {}",
                column.min_rect().width()
            );
        });
    }

    #[test]
    fn a_subtitle_delay_reads_with_its_direction() {
        assert_eq!(super::format_delay(0.3), "+0.3 s");
        assert_eq!(super::format_delay(-1.2), "−1.2 s");
        assert_eq!(super::format_delay(0.0000001), "0 s");
    }

    use super::*;

    #[test]
    fn a_lifted_tile_never_reaches_its_neighbour_however_wide_the_window() {
        for available in [400.0, 1280.0, 1919.0, 2560.0, 3840.0] {
            for minimum in [theme::CARD_WIDTH, theme::POSTER_WIDTH] {
                let width = columns_of(available, minimum).width;
                assert!(width * lift_per_side(width) < theme::CARD_GAP / 2.0);
            }
        }
    }

    #[test]
    fn a_running_time_reads_in_hours_and_minutes() {
        assert_eq!(format_runtime(24), "24 min");
        assert_eq!(format_runtime(120), "2 h");
        assert_eq!(format_runtime(124), "2 h 4 min");
    }

    #[test]
    fn times_are_formatted_by_length() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(72.4), "1:12");
        assert_eq!(format_time(3805.0), "1:03:25");
        assert_eq!(format_time(f64::NAN), "--:--");
    }

    #[test]
    fn sizes_use_binary_units() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1024 * 1024), "1.0 MiB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024 / 2), "1.5 GiB");
    }

    #[test]
    fn a_wide_image_is_cropped_at_the_sides() {
        let uv = cover_uv(Vec2::new(200.0, 50.0), Vec2::new(100.0, 50.0));
        assert!(uv.width() < 1.0);
        assert!((uv.height() - 1.0).abs() < f32::EPSILON);
        assert!((uv.center().x - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn a_tall_image_is_cropped_top_and_bottom() {
        let uv = cover_uv(Vec2::new(50.0, 200.0), Vec2::new(100.0, 50.0));
        assert!((uv.width() - 1.0).abs() < f32::EPSILON);
        assert!(uv.height() < 1.0);
    }

    #[test]
    fn a_degenerate_image_falls_back_to_the_whole_texture() {
        let uv = cover_uv(Vec2::ZERO, Vec2::new(100.0, 50.0));
        assert_eq!(
            uv,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
        );
    }

    #[test]
    fn column_count_never_reaches_zero() {
        assert_eq!(columns(0.0).columns, 1);
        assert!(columns(2000.0).columns > 1);
    }

    #[test]
    fn a_row_of_cards_fills_the_width_it_was_given() {
        // The defect this replaced: floor(available / CARD_WIDTH) cards at a
        // fixed width leave up to one card's worth of the window empty.
        for available in [400.0, 813.0, 1280.0, 1920.5, 3440.0] {
            let grid = columns(available);
            let used =
                grid.width * grid.columns as f32 + theme::CARD_GAP * (grid.columns - 1) as f32;
            assert!(used <= available, "{available}: {used} overflows the row");
            assert!(
                available - used < grid.columns as f32 + 1.0,
                "{available}: {} left over",
                available - used,
            );
        }
    }

    #[test]
    fn cards_never_go_below_the_minimum_while_they_still_fit() {
        for available in [500.0, 900.0, 2400.0] {
            assert!(columns(available).width >= theme::CARD_WIDTH);
        }
    }
}
