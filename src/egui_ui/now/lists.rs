//! The Queue and History lists: rows of the shared track row, virtualised, so a list of 500
//! costs what the visible rows cost.

use crate::core::action::Action;
use crate::egui_ui::cache::Covers;
use crate::egui_ui::link::Command;
use crate::egui_ui::menu::{self, Place, Subject};
use crate::egui_ui::model::{Card, Snapshot, TrackRow};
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

/// A row's menu: its choices go into `out` and `opens` (the pages it asked for).
fn row_menu(
  response: &egui::Response,
  view: &Snapshot,
  palette: &Palette,
  row: &TrackRow,
  place: Place,
  out: &mut Vec<Command>,
  opens: &mut Vec<Card>,
) {
  let env = menu::Env {
    palette,
    library: &view.library,
  };
  let liked = row
    .track
    .as_ref()
    .and_then(|track| track.id.as_deref())
    .is_some_and(|id| view.liked.contains(id));
  if let Some(chosen) = menu::show(response, false, &env, || {
    (Subject::of_row(row, liked), place)
  }) {
    out.extend(chosen.commands);
    opens.extend(chosen.open);
  }
}

/// A queue row's trailing button: the remove ✕ only on a row the app queued itself, an empty
/// slot of the same size on the others (so rows do not shift).
fn queue_trailing(removable: bool, always_shown: bool) -> Trailing {
  match (removable, always_shown) {
    (false, _) => Trailing::Blank,
    (true, true) => Trailing::RemoveShown,
    (true, false) => Trailing::Remove,
  }
}

pub fn queue(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  always_remove: bool,
  out: &mut Vec<Command>,
  opens: &mut Vec<Card>,
) {
  let queue = &view.queue;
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
      // Only what the app queued can be taken out (the engine's own queue is Spotify's).
      let removable = i < queue.native.len();
      let result = track_row(
        ui,
        palette,
        covers,
        id,
        &row,
        queue_trailing(removable, always_remove),
        &tip,
      );
      if result.clicked {
        out.extend(play_queue_item(&row, i));
      }
      if result.trailing_clicked {
        out.extend(remove_queue_item(&row, i));
      }
      let place = Place::Queue {
        position: i,
        removable,
      };
      row_menu(&result.response, view, palette, &row, place, out, opens);
    },
  );
}

pub fn history(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  out: &mut Vec<Command>,
  opens: &mut Vec<Card>,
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
      row_menu(
        &result.response,
        view,
        palette,
        &row,
        Place::History,
        out,
        opens,
      );
    },
  );
}

pub(super) fn list(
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
  fn only_a_row_the_app_queued_offers_the_remove_button_and_the_others_keep_its_slot() {
    assert_eq!(queue_trailing(true, false), Trailing::Remove);
    assert_eq!(queue_trailing(true, true), Trailing::RemoveShown);
    assert_eq!(queue_trailing(false, false), Trailing::Blank);
    assert_eq!(queue_trailing(false, true), Trailing::Blank);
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

  /// Right-clicks the middle of queue row `row` in a headless column and says whether a menu is open.
  fn right_click_opens_a_menu(row: usize) -> bool {
    use eframe::egui::{pos2, Event, Modifiers, PointerButton, RawInput, Rect};
    let ctx = egui::Context::default();
    crate::egui_ui::style::install(&ctx);
    let view = Snapshot {
      queue: std::sync::Arc::new(demo::queue()),
      ..Snapshot::default()
    };
    let at = pos2(
      120.0,
      6.0 + row as f32 * crate::egui_ui::widgets::ROW_HEIGHT + 20.0,
    );
    let button = |pressed| Event::PointerButton {
      pos: at,
      button: PointerButton::Secondary,
      pressed,
      modifiers: Modifiers::NONE,
    };
    let mut time = 1.0;
    let mut last_out = Vec::new();
    for events in [
      vec![],
      vec![Event::PointerMoved(at)],
      vec![button(true)],
      vec![button(false)],
      vec![],
      vec![],
    ] {
      time += 0.1;
      let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(280.0, 600.0))),
        time: Some(time),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        let mut opens = Vec::new();
        let out = &mut last_out;
        queue(
          ui,
          &view,
          &Covers::off(),
          &Palette::NEUTRAL,
          false,
          out,
          &mut opens,
        );
      });
      output.textures_delta.clear();
    }
    egui::Popup::is_any_open(&ctx)
  }

  #[test]
  fn a_secondary_click_opens_the_menu_on_every_queue_row() {
    let opened: Vec<bool> = (0..7).map(right_click_opens_a_menu).collect();
    assert_eq!(opened, [true; 7]);
  }
}
