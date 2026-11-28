//! The track row every list shares (the mock's `.qrow`): a small cover, the title and artists,
//! and one button that appears under the pointer. A middle click queues the track here, once,
//! so every list that uses this row gets it.

use super::button::{IconButton, Tone};
use super::cover::cover;
use super::icons::Icon;
use crate::core::action::Action;
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::link::Command;
use crate::egui_ui::model::TrackRow;
use crate::egui_ui::style::{self, Palette};
use eframe::egui::{self, vec2, Id, Layout, Response, RichText, Sense, Ui, UiBuilder};

/// A row's height.
pub const HEIGHT: f32 = 44.0;
const COVER: f32 = 34.0;
const GAP: f32 = 8.0;
const PAD: f32 = 4.0;
const BUTTON: f32 = 28.0;

/// The button that shows when the pointer is on the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trailing {
  None,
  /// Take the item out of the queue.
  Remove,
  /// The same, shown without the pointer on the row (the small layout's queue, as in the mock).
  RemoveShown,
  /// Add the track to the queue.
  AddToQueue,
  /// No button, but its slot stays reserved so the title does not move.
  Blank,
}

pub struct RowOut {
  pub response: Response,
  pub clicked: bool,
  pub double_clicked: bool,
  pub middle_clicked: bool,
  pub trailing_clicked: bool,
  /// The click landed on the cover of a row that offers play there (`play_on_cover`).
  pub cover_clicked: bool,
}

/// What a middle click on `row` asks the engine for: the native queue takes a whole track, a
/// bare URI goes to the Spotify queue.
pub fn middle_click_command(row: &TrackRow) -> Option<Command> {
  match (&row.track, &row.uri) {
    (Some(track), Some(_)) => Some(Command::act(Action::QueueTrack(track.clone()))),
    (None, Some(uri)) => Some(Command::act(Action::AddToQueue(uri.clone()))),
    _ => None,
  }
}

#[allow(clippy::too_many_arguments)]
pub fn track_row(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  id: Id,
  row: &TrackRow,
  trailing: Trailing,
  selected: bool,
  tip: &str,
) -> RowOut {
  track_row_with(ui, palette, covers, id, row, trailing, selected, tip, false)
}

/// [`track_row`], and with `play_on_cover` the cover shows a play glyph under the pointer and a
/// click on it is `cover_clicked` instead of a click on the row.
#[allow(clippy::too_many_arguments)]
pub fn track_row_with(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  id: Id,
  row: &TrackRow,
  trailing: Trailing,
  selected: bool,
  tip: &str,
  play_on_cover: bool,
) -> RowOut {
  let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
  let response = ui.interact(rect, id, Sense::click_and_drag());
  // A row stays marked while its menu is open.
  let hovered = ui.rect_contains_pointer(rect) || crate::egui_ui::menu::is_open(&response);
  let t = ui
    .ctx()
    .animate_bool_with_time(id.with("hover"), hovered, 0.12);
  if selected {
    ui.painter().rect_filled(rect, 10.0, palette.raised_hover);
  } else if t > 0.0 {
    let fill = style::mix(egui::Color32::TRANSPARENT, palette.raised, t);
    ui.painter().rect_filled(rect, 10.0, fill);
  }
  let mut trailing_clicked = false;
  let mut inner = ui.new_child(
    UiBuilder::new()
      .max_rect(rect.shrink2(vec2(PAD, 0.0)))
      .layout(Layout::left_to_right(egui::Align::Center)),
  );
  inner.spacing_mut().item_spacing = vec2(GAP, 0.0);
  let cover_rect = cover(
    &mut inner,
    palette,
    covers,
    row.image_url.as_deref(),
    Size::Thumb,
    COVER,
    7.0,
    false,
  );
  let on_cover = play_on_cover && ui.rect_contains_pointer(cover_rect);
  if play_on_cover && t > 0.0 {
    // The scrim darkens the picture so the white glyph reads on any cover.
    let scrim = ui
      .ctx()
      .animate_bool_with_time(id.with("cover"), on_cover, 0.12);
    ui.painter().rect_filled(
      cover_rect,
      7.0,
      egui::Color32::from_black_alpha((150.0 * scrim.max(0.35 * t)) as u8),
    );
    let side = 16.0;
    Icon::Play.paint(
      ui.painter(),
      egui::Rect::from_center_size(cover_rect.center(), vec2(side, side)),
      egui::Color32::WHITE.gamma_multiply(scrim.max(0.5 * t)),
    );
  }
  if on_cover {
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
  }
  let reserved = if trailing == Trailing::None {
    0.0
  } else {
    BUTTON + GAP
  };
  let text_width = (inner.available_width() - reserved).max(0.0);
  inner.allocate_ui_with_layout(
    vec2(text_width, HEIGHT),
    Layout::top_down(egui::Align::Min),
    |ui| {
      ui.spacing_mut().item_spacing.y = 1.0;
      ui.set_width(text_width);
      ui.add_space(6.0);
      ui.add(
        egui::Label::new(
          RichText::new(crate::egui_ui::glyphs::readable(&row.title))
            .font(style::medium(13.3))
            .color(palette.text),
        )
        // A label that can be selected takes the click and the drag from the row.
        .selectable(false)
        .truncate(),
      );
      ui.add(
        egui::Label::new(
          RichText::new(&row.artists)
            .font(style::regular(11.9))
            .color(palette.text_2),
        )
        .selectable(false)
        .truncate(),
      );
    },
  );
  if trailing == Trailing::Blank {
    inner.allocate_space(vec2(BUTTON, BUTTON));
  } else if trailing != Trailing::None {
    let (icon, label) = match trailing {
      Trailing::Remove | Trailing::RemoveShown => (Icon::Close, "Remove from queue"),
      _ => (Icon::AddToQueue, "Add to queue · middle click"),
    };
    let t = if trailing == Trailing::RemoveShown {
      1.0
    } else {
      t
    };
    if t > 0.0 {
      inner.scope(|ui| {
        ui.set_opacity(t);
        let button =
          IconButton::new(icon, BUTTON, 17.0, Tone::Plain).show(ui, palette, id.with("trailing"));
        trailing_clicked = button.on_hover_text(label).clicked();
      });
    } else {
      inner.allocate_space(vec2(BUTTON, BUTTON));
    }
  }
  let response = response.on_hover_text(tip);
  // A click on the cover only plays; the second click of a double click is dropped, because the
  // list has moved on under the pointer after the first.
  let on_cover_click = play_on_cover
    && !trailing_clicked
    && response.clicked()
    && response
      .interact_pointer_pos()
      .is_some_and(|at| cover_rect.contains(at));
  RowOut {
    cover_clicked: on_cover_click && !response.double_clicked(),
    clicked: response.clicked() && !trailing_clicked && !on_cover_click,
    double_clicked: response.double_clicked() && !trailing_clicked && !on_cover_click,
    middle_clicked: response.middle_clicked(),
    trailing_clicked,
    response,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::demo;

  #[test]
  fn a_middle_click_on_a_track_row_queues_the_track() {
    let track = demo::track("Song", "Artist", 1);
    let row = TrackRow::of_track(&track);
    assert_eq!(
      middle_click_command(&row),
      Some(Command::act(Action::QueueTrack(track)))
    );
  }

  #[test]
  fn a_middle_click_on_a_row_with_only_a_uri_adds_that_uri_to_the_queue() {
    let row = TrackRow {
      uri: Some("spotify:episode:1".into()),
      ..TrackRow::default()
    };
    assert_eq!(
      middle_click_command(&row),
      Some(Command::act(Action::AddToQueue("spotify:episode:1".into())))
    );
  }

  #[test]
  fn a_row_without_a_uri_cannot_be_queued() {
    assert_eq!(middle_click_command(&TrackRow::default()), None);
  }
}
