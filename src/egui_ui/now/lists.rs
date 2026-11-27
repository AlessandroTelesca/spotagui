//! The Queue and History lists: rows of the shared track row, virtualised, so a list of 500
//! costs what the visible rows cost.

use crate::core::action::Action;
use crate::egui_ui::cache::Covers;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::{Snapshot, TrackRow};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{middle_click_command, track_row, Trailing, ROW_HEIGHT};
use eframe::egui::style::ScrollStyle;
use eframe::egui::{self, vec2, Id, Margin, RichText, ScrollArea, Sense, Ui, UiBuilder};

/// The mock's `.qlist{margin:0 -8px;padding:0 8px 10px}`: the list's box is 8 wider than the rows
/// on each side, the scrollbar lives in that gutter, and 10 points of padding end the list.
const GUTTER: f32 = 8.0;
const END_PADDING: i8 = 10;
/// The thumb's width and its distance from the column's edge.
const THUMB: f32 = 6.0;
const THUMB_EDGE: f32 = 1.0;

const HISTORY_TIP: &str = "Play it · middle click adds it to the queue";

/// A queue row's click: jump to it.
pub fn play_queue_item(row: &TrackRow, position: usize) -> Option<Command> {
  row.uri.as_ref().map(|uri| {
    Command::act(Action::PlayQueueItem {
      uri: uri.clone(),
      position,
    })
  })
}

/// A queue row's "remove": by URI, with the position as the tie-breaker for duplicates.
pub fn remove_queue_item(row: &TrackRow, position: usize) -> Option<Command> {
  row.uri.as_ref().map(|uri| {
    Command::act(Action::RemoveFromQueue {
      uri: uri.clone(),
      position,
    })
  })
}

/// A history row's click: play that one track.
pub fn play_history_item(row: &TrackRow) -> Option<Command> {
  row.uri.as_ref().map(|uri| {
    Command::act(Action::PlayUris {
      uris: vec![uri.clone()],
      offset: None,
    })
  })
}

pub fn queue(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  always_remove: bool,
  out: &mut Vec<Command>,
) {
  let queue = &view.queue;
  let remove = if always_remove {
    Trailing::RemoveShown
  } else {
    Trailing::Remove
  };
  list(
    ui,
    "now-queue",
    queue.len(),
    "Queue is empty.",
    palette,
    |ui, i| {
      let Some(row) = queue.row(i) else { return };
      let id = Id::unique(("now-queue-row", i));
      let tip = format!("{}\n{}", row.title, row.artists);
      let result = track_row(ui, palette, covers, id, &row, remove, &tip);
      if result.clicked {
        out.extend(play_queue_item(&row, i));
      }
      if result.trailing_clicked {
        out.extend(remove_queue_item(&row, i));
      }
      result.response.context_menu(|ui| {
        if ui.button("Remove from queue").clicked() {
          out.extend(remove_queue_item(&row, i));
          ui.close();
        }
      });
    },
  );
}

pub fn history(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  out: &mut Vec<Command>,
) {
  let history = &view.history;
  list(
    ui,
    "now-history",
    history.len(),
    "Nothing played yet.",
    palette,
    |ui, i| {
      let Some(row) = history.row(i) else { return };
      let id = Id::unique(("now-history-row", i));
      let result = track_row(
        ui,
        palette,
        covers,
        id,
        &row,
        Trailing::AddToQueue,
        HISTORY_TIP,
      );
      if result.clicked {
        out.extend(play_history_item(&row));
      }
      if result.middle_clicked || result.trailing_clicked {
        out.extend(middle_click_command(&row));
      }
      result.response.context_menu(|ui| {
        if ui.button("Play").clicked() {
          out.extend(play_history_item(&row));
          ui.close();
        }
        if ui.button("Add to queue").clicked() {
          out.extend(middle_click_command(&row));
          ui.close();
        }
      });
    },
  );
}

fn list(
  ui: &mut Ui,
  salt: &str,
  len: usize,
  empty: &str,
  palette: &Palette,
  mut row: impl FnMut(&mut Ui, usize),
) {
  if len == 0 {
    ui.add_space(6.0);
    ui.label(
      RichText::new(empty)
        .font(style::regular(12.6))
        .color(palette.text_2),
    );
    return;
  }
  // The list's box reaches the gutter on each side of the column's content, but the parent is
  // told it used only the content's width: its own size (and the panel's) stays what it was.
  let own = ui.available_rect_before_wrap();
  let mut list = ui.new_child(UiBuilder::new().max_rect(own.expand2(vec2(GUTTER, 0.0))));
  thumb_style(&mut list);
  ScrollArea::vertical()
    .id_salt(salt)
    .auto_shrink([false, false])
    .content_margin(Margin {
      left: GUTTER as i8,
      right: GUTTER as i8,
      top: 0,
      bottom: END_PADDING,
    })
    .show_rows(&mut list, ROW_HEIGHT, len, |ui, range| {
      ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
      for i in range {
        row(ui, i);
      }
    });
  ui.allocate_rect(own, Sense::hover());
}

/// The mock's `scrollbar-color:#ffffff33 transparent`, for this list only: a floating bar in the
/// gutter right of the rows, no track, a white thumb at 20% that brightens a little under the
/// pointer.
fn thumb_style(ui: &mut Ui) {
  ui.spacing_mut().scroll = ScrollStyle {
    floating: true,
    bar_width: THUMB,
    floating_width: THUMB,
    bar_outer_margin: THUMB_EDGE,
    dormant_background_opacity: 0.0,
    active_background_opacity: 0.0,
    interact_background_opacity: 0.0,
    dormant_handle_opacity: 0.2,
    active_handle_opacity: 0.2,
    interact_handle_opacity: 0.35,
    foreground_color: false,
    ..ScrollStyle::floating()
  };
  let widgets = &mut ui.visuals_mut().widgets;
  for state in [
    &mut widgets.inactive,
    &mut widgets.hovered,
    &mut widgets.active,
  ] {
    state.bg_fill = egui::Color32::WHITE;
    state.corner_radius = egui::CornerRadius::same((THUMB / 2.0) as u8);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::demo;

  #[test]
  fn clicking_a_queue_row_plays_it_and_removing_names_its_position() {
    let row = TrackRow::of_track(&demo::track("Song", "Artist", 7));
    let uri = row.uri.clone().unwrap();
    assert_eq!(
      play_queue_item(&row, 3),
      Some(Command::act(Action::PlayQueueItem {
        uri: uri.clone(),
        position: 3
      }))
    );
    assert_eq!(
      remove_queue_item(&row, 3),
      Some(Command::act(Action::RemoveFromQueue { uri, position: 3 }))
    );
  }

  #[test]
  fn clicking_a_history_row_plays_that_single_track() {
    let row = TrackRow::of_track(&demo::track("Song", "Artist", 7));
    let uri = row.uri.clone().unwrap();
    assert_eq!(
      play_history_item(&row),
      Some(Command::act(Action::PlayUris {
        uris: vec![uri],
        offset: None
      }))
    );
  }
}
