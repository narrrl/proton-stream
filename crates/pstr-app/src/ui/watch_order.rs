//! The franchise on a title's page: every season, film and special of it in
//! one row, in the order they came out.
//!
//! The only place the page offers them. What is in the row, in which order and
//! under which names is `pstr_core::franchise::parts`; the phone, the
//! television and iOS draw the same list.

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, Vec2};
use pstr_core::franchise::Part;
use pstr_core::library::{Library, Title};

use super::title::{picked_season, season_id};
use super::{Art, cover_uv, muted, shelf, turn_shelf};
use crate::app::{Action, Page};
use crate::theme;

/// A part's card: its cover to the left of what it is.
const CARD: Vec2 = Vec2::new(248.0, 88.0);
/// The cover's width on it, at a poster's shape.
const COVER: f32 = CARD.y / theme::POSTER_ASPECT;

/// Draw the parts, the one on screen marked, and go to the one clicked.
/// Nothing for a title that is all there is.
pub fn show(
    ui: &mut egui::Ui,
    art: &mut Art<'_>,
    library: &Library,
    title: &Title,
    parts: &[Part],
    actions: &mut Vec<Action>,
) {
    if parts.is_empty() {
        return;
    }
    let picked = picked_season(ui, title);
    let here = parts
        .iter()
        .position(|part| part.key == title.key && part.season == picked);
    let next = here.and_then(|at| parts[at].next);

    ui.add_space(theme::space::S);
    ui.horizontal(|ui| {
        ui.label(
            theme::Role::Section
                .rich("Watch order")
                .strong()
                .color(theme::text()),
        );
        if let Some(at) = here {
            ui.label(muted(format!("{} of {}", at + 1, parts.len())));
        }
    });
    ui.add_space(theme::space::S);
    let id = ("watch order", &title.key);
    // A long franchise opens on the part shown, not on its first.
    let shown = egui::Id::new(("watch order shown", &title.key));
    if let Some(at) = here
        && ui.data(|data| data.get_temp::<bool>(shown)).is_none()
    {
        ui.data_mut(|data| data.insert_temp(shown, true));
        let left = at as f32 * (CARD.x + theme::CARD_GAP);
        let before = (ui.available_width() - CARD.x) / 2.0;
        turn_shelf(ui, id, (left - before).max(0.0));
    }
    shelf(ui, id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::CARD_GAP;
            for (at, part) in parts.iter().enumerate() {
                let Some(of) = library.get(&part.key) else {
                    continue;
                };
                let stands = if here == Some(at) {
                    Stands::Here
                } else if next == Some(at) {
                    Stands::Next
                } else {
                    Stands::Elsewhere
                };
                let progress = of
                    .seasons
                    .get(part.season)
                    .and_then(|season| season.progress());
                let cover = art.part_cover(of, part);
                let response = card(ui, cover, at + 1, part, stands, progress);
                if response.clicked() && stands != Stands::Here {
                    ui.data_mut(|data| data.insert_temp(season_id(of), part.season));
                    if of.key != title.key {
                        actions.push(Action::Goto(Page::Title(of.key.clone())));
                    }
                }
            }
        });
    });
    ui.add_space(theme::space::L);
}

/// Where a part is from the one on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    Here,
    Next,
    Elsewhere,
}

fn card(
    ui: &mut egui::Ui,
    cover: Option<egui::TextureHandle>,
    place: usize,
    part: &Part,
    stands: Stands,
    progress: Option<f64>,
) -> egui::Response {
    let watched = progress.is_some_and(|seen| seen >= 1.0);
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    let said = match stands {
        Stands::Here => ", shown",
        Stands::Next => ", next",
        Stands::Elsewhere => "",
    };
    let label = format!(
        "{place}. {}, {}{said}{}",
        part.name,
        part.facts,
        if watched { ", watched" } else { "" }
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            stands == Stands::Here,
            &label,
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let radius = CornerRadius::same(theme::radius::MD);
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let lit = response.hovered() || response.has_focus();
    let fill = if stands == Stands::Here {
        theme::accent_dim()
    } else if lit {
        theme::card_hover()
    } else {
        theme::card()
    };
    painter.rect_filled(rect, radius, fill);

    let frame = Rect::from_min_size(rect.min, Vec2::new(COVER, CARD.y));
    let left = CornerRadius {
        ne: 0,
        se: 0,
        ..radius
    };
    match cover {
        Some(texture) => {
            painter.add(
                egui::epaint::RectShape::filled(frame, left, egui::Color32::WHITE)
                    .with_texture(texture.id(), cover_uv(texture.size_vec2(), frame.size())),
            );
        }
        // The name is beside it, so there is none on the empty cover.
        None => {
            painter.rect_filled(frame, left, theme::card_hover());
            painter.text(
                frame.center(),
                Align2::CENTER_CENTER,
                egui_phosphor::regular::FILM_STRIP,
                theme::Role::Title.font(),
                theme::muted(),
            );
        }
    }

    // Its place, what that is from here, and whether it is done.
    let text = Rect::from_min_max(
        egui::pos2(frame.right() + 10.0, rect.top() + 7.0),
        rect.max - Vec2::new(10.0, 8.0),
    );
    let (word, ink) = match stands {
        Stands::Here => ("  ·  Here", theme::accent_ink()),
        Stands::Next => ("  ·  Next", theme::accent_ink()),
        Stands::Elsewhere => ("", theme::muted()),
    };
    painter.text(
        text.min,
        Align2::LEFT_TOP,
        format!("{place}{word}"),
        theme::Role::Caption.font(),
        ink,
    );
    if watched {
        painter.text(
            text.right_top(),
            Align2::RIGHT_TOP,
            egui_phosphor::regular::CHECK_CIRCLE,
            theme::Role::Body.font(),
            theme::muted(),
        );
    }
    let mut job = egui::text::LayoutJob::simple(
        part.name.clone(),
        theme::Role::Body.font(),
        theme::text(),
        text.width(),
    );
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let name = painter.layout_job(job);
    let clipped = name.elided;
    painter.galley(text.min + Vec2::new(0.0, 17.0), name, theme::text());
    painter.with_clip_rect(text).text(
        text.left_bottom(),
        Align2::LEFT_BOTTOM,
        &part.facts,
        theme::Role::Caption.font(),
        theme::muted(),
    );

    if let Some(seen) = progress.filter(|_| !watched) {
        // On the cover, as on the phone: along the card's foot its empty part
        // read as a piece missing from the card.
        let bar = Rect::from_min_max(
            egui::pos2(frame.left() + 6.0, frame.bottom() - 10.0),
            frame.max - Vec2::splat(6.0),
        );
        let round = CornerRadius::same(theme::radius::BAR);
        painter.rect_filled(bar, round, egui::Color32::from_black_alpha(160));
        let mut played = bar;
        played.set_width(bar.width() * seen.clamp(0.0, 1.0) as f32);
        theme::accent_fill(&painter, played, round, 0.0);
    }
    if stands == Stands::Here {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.5, theme::accent_ink()),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        theme::focus_ring(&painter, rect, radius);
    }

    let response = if clipped {
        response.on_hover_text(&part.name)
    } else {
        response
    };
    if stands == Stands::Here {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}
