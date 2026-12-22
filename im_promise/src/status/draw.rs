//! The squares: one per promise, coloured by its state, alone, in a row or in a grid with words.

use std::time::Duration;

use egui::epaint::Hsva;
use egui::{Color32, Label, Response, Sense, TextStyle, Ui, Visuals, WidgetInfo, WidgetType};

use super::{Path, Phase, Status, Statuses};

/// The part of its box a square fills; the rest is the gap to its neighbours.
const FILL: f32 = 0.75;

/// The corner radius of a square, as a part of its side.
const ROUNDING: f32 = 0.15;

/// The colours of the states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusColors {
    /// No call, or a stream that ended.
    pub idle: Color32,
    /// The call runs.
    pub waiting: Color32,
    /// The call answered with a value, or the stream is open.
    pub done: Color32,
    /// The call or the stream failed.
    pub failed: Color32,
}

impl StatusColors {
    /// The colours of `visuals`: its weak text, link and error colours. egui has no colour for success, so `done` is
    /// the error colour turned to green and darkened.
    pub fn from_visuals(visuals: &Visuals) -> Self {
        let error = Hsva::from(visuals.error_fg_color);
        Self {
            idle: visuals.weak_text_color(),
            waiting: visuals.hyperlink_color,
            done: Hsva {
                h: 1.0 / 3.0,
                v: error.v * 0.35,
                ..error
            }
            .into(),
            failed: visuals.error_fg_color,
        }
    }

    /// The colour of `phase`.
    pub fn of(&self, phase: &Phase<'_>) -> Color32 {
        match phase {
            Phase::Idle | Phase::Ended => self.idle,
            Phase::Waiting(_) => self.waiting,
            Phase::Done(_) | Phase::Open { .. } => self.done,
            Phase::Failed { .. } => self.failed,
        }
    }
}

/// How statuses are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusStyle {
    /// The side of a square's box in points; `None`: the height of body text.
    pub side: Option<f32>,
    /// The colours; `None`: [`StatusColors::from_visuals`] of the `Ui`.
    pub colors: Option<StatusColors>,
    /// How often a time on screen is drawn anew.
    pub refresh: Duration,
    /// Characters of a grid line's text at most; the hover has all of it.
    pub line_max: usize,
}

impl Default for StatusStyle {
    fn default() -> Self {
        Self {
            side: None,
            colors: None,
            refresh: Duration::from_millis(250),
            line_max: 60,
        }
    }
}

/// One square, with the details on hover.
pub(super) fn square(
    ui: &mut Ui,
    path: &Path<'_>,
    status: &Status<'_>,
    style: &StatusStyle,
) -> Response {
    let side = style
        .side
        .unwrap_or_else(|| ui.text_style_height(&TextStyle::Body));
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), Sense::hover());
    if ui.is_rect_visible(rect) {
        let colors = style
            .colors
            .unwrap_or_else(|| StatusColors::from_visuals(ui.visuals()));
        let filled = side * FILL;
        ui.painter().rect_filled(
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(filled)),
            filled * ROUNDING,
            colors.of(&status.phase),
        );
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, status.details(path)));
    with_details(ui, response, path, status, style)
}

fn with_details(
    ui: &Ui,
    response: Response,
    path: &Path<'_>,
    status: &Status<'_>,
    style: &StatusStyle,
) -> Response {
    if response.hovered() {
        keep_time(ui, status, style);
    }
    response.on_hover_ui(|ui| {
        ui.label(status.details(path));
    })
}

/// Asks for the next frame while a time is on screen: it moves without a wake.
fn keep_time(ui: &Ui, status: &Status<'_>, style: &StatusStyle) {
    if matches!(status.phase, Phase::Waiting(_) | Phase::Open { .. }) {
        ui.ctx().request_repaint_after(style.refresh);
    }
}

/// A square each, in a row that wraps.
pub(super) fn row<S: Statuses + ?Sized>(
    ui: &mut Ui,
    statuses: &mut S,
    style: &StatusStyle,
) -> Response {
    ui.horizontal_wrapped(|ui| {
        // a square's box has its own margin
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        statuses.for_each_status(&Path::ROOT, &mut |path, status| {
            square(ui, path, status, style);
        });
    })
    .response
}

/// A line each: the square, the path, the state in words.
pub(super) fn grid<S: Statuses + ?Sized>(
    ui: &mut Ui,
    statuses: &mut S,
    style: &StatusStyle,
) -> Response {
    let id = ui.next_auto_id().with("im_promise_statuses");
    egui::Grid::new(id)
        .num_columns(3)
        .min_col_width(0.0)
        .show(ui, |ui| {
            statuses.for_each_status(&Path::ROOT, &mut |path, status| {
                square(ui, path, status, style);
                let place = if path.is_root() {
                    status.name.to_owned()
                } else {
                    path.to_string()
                };
                ui.label(place);
                let words = line(&status.phase.to_string(), style.line_max);
                let words = ui.add(Label::new(words).selectable(false).extend());
                with_details(ui, words, path, status, style);
                keep_time(ui, status, style);
                ui.end_row();
            });
        })
        .response
}

/// The first line of `text`, cut at `max` characters with an ellipsis.
fn line(text: &str, max: usize) -> String {
    let first = text.lines().next().unwrap_or_default();
    if first.len() == text.len() && first.chars().count() <= max {
        return first.to_owned();
    }
    let mut cut: String = first.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_or_many_lined_text_is_cut_with_an_ellipsis() {
        assert_eq!(line("busy", 4), "busy");
        assert_eq!(line("busy now", 5), "busy…");
        assert_eq!(line("busy\nnow", 10), "busy…");
    }

    #[test]
    fn the_states_differ_in_dark_and_light() {
        for visuals in [Visuals::dark(), Visuals::light()] {
            let colors = StatusColors::from_visuals(&visuals);
            let all = [colors.idle, colors.waiting, colors.done, colors.failed];
            for (index, color) in all.iter().enumerate() {
                assert!(!all[..index].contains(color), "{colors:?}");
            }
            let done = colors.done;
            assert!(done.g() > done.r() && done.g() > done.b(), "{done:?}");
        }
    }
}
