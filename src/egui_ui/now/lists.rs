//! The Queue and History lists: rows of the shared track row, virtualised, so a list of 500
//! costs what the visible rows cost.

use crate::core::action::Action;
use crate::egui_ui::cache::Covers;
use crate::egui_ui::link::Command;
use crate::egui_ui::menu::{self, Member, Place, Subject};
use crate::egui_ui::model::{Card, Snapshot, TrackRow};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::select::{self, Mode};
use crate::egui_ui::widgets::{dnd, middle_click_command, track_row, RowOut, Trailing, ROW_HEIGHT};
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

/// A row's menu: its choices go into `out` and `opens` (the pages it asked for). `build` says
/// what the menu is for when it opens.
fn row_menu(
  response: &egui::Response,
  view: &Snapshot,
  palette: &Palette,
  build: impl FnOnce() -> (Subject, Place),
  out: &mut Vec<Command>,
  opens: &mut Vec<Card>,
) {
  let env = menu::Env {
    palette,
    library: &view.library,
  };
  if let Some(chosen) = menu::show(response, false, &env, build) {
    out.extend(chosen.commands);
    opens.extend(chosen.open);
  }
}

fn is_liked(view: &Snapshot, row: &TrackRow) -> bool {
  row
    .track
    .as_ref()
    .and_then(|track| track.id.as_deref())
    .is_some_and(|id| view.liked.contains(id))
}

/// The selection of one list (the queue, the history): rows are keyed by index and URI.
struct Rows<'a> {
  owner: Id,
  len: usize,
  /// Clicks select (and a double click plays); off, a click plays at once (the small layout).
  multi: bool,
  row: &'a dyn Fn(usize) -> Option<TrackRow>,
}

impl Rows<'_> {
  fn key(&self, index: usize) -> String {
    (self.row)(index)
      .and_then(|row| row.uri)
      .unwrap_or_default()
  }

  fn order(&self) -> Vec<usize> {
    (0..self.len).collect()
  }

  fn contains(&self, ctx: &egui::Context, index: usize, row: &TrackRow) -> bool {
    self.multi
      && select::with(ctx, |selection| {
        selection.contains(self.owner, index, row.uri.as_deref().unwrap_or(""))
      })
  }

  fn click(&self, ctx: &egui::Context, mode: Mode, index: usize) {
    let order = self.order();
    select::with(ctx, |selection| {
      selection.apply(self.owner, mode, &order, index, |at| self.key(at));
    });
  }

  /// The selected rows, top to bottom.
  fn selected(&self, ctx: &egui::Context) -> Vec<usize> {
    select::with(ctx, |selection| {
      selection.ordered(self.owner, &self.order())
    })
  }

  /// Once a frame: the selection forgets rows that changed, Ctrl+A takes the whole list, and a
  /// click on the list's empty space clears it.
  fn frame(&self, ui: &Ui, area: egui::Rect, over_row: bool) {
    if !self.multi {
      return;
    }
    let ctx = ui.ctx();
    if select::select_all_pressed(ctx, ui.rect_contains_pointer(area)) {
      let order = self.order();
      select::with(ctx, |selection| {
        selection.select_all(self.owner, &order, |at| self.key(at));
      });
    }
    let empty = !over_row
      && ui.rect_contains_pointer(area)
      && ui.input(|input| input.pointer.primary_clicked());
    if empty {
      select::with(ctx, |selection| {
        if selection.count(self.owner) > 0 {
          selection.clear();
        }
      });
    }
  }

  /// What a row does with the pointer before it is drawn as selected: a right click or a drag
  /// that starts on a row outside the selection makes it the selection; a drag then carries
  /// the selected rows.
  fn pointer(&self, ui: &Ui, index: usize, row: &TrackRow, result: &RowOut) {
    if !self.multi {
      dnd::drag_source(&result.response, || {
        dnd::Tracks::of_rows([(
          row.uri.as_deref()?,
          row.title.as_str(),
          row.image_url.as_deref(),
        )])
      });
      return;
    }
    let ctx = ui.ctx();
    let secondary = result.response.contains_pointer()
      && ui.input(|input| input.pointer.button_clicked(egui::PointerButton::Secondary));
    let inside = self.contains(ctx, index, row);
    if (secondary || result.response.drag_started()) && !inside {
      self.click(ctx, Mode::Replace, index);
    }
    dnd::drag_source(&result.response, || {
      let rows: Vec<TrackRow> = self
        .selected(ctx)
        .into_iter()
        .filter_map(|at| (self.row)(at))
        .collect();
      dnd::Tracks::of_rows(rows.iter().filter_map(|row| {
        Some((
          row.uri.as_deref()?,
          row.title.as_str(),
          row.image_url.as_deref(),
        ))
      }))
    });
  }

  /// The click of a row: plays it, or selects it (a double click plays).
  fn clicked(&self, ui: &Ui, index: usize, result: &RowOut) -> Click {
    if !self.multi {
      return if result.clicked {
        Click::Play
      } else {
        Click::None
      };
    }
    if result.double_clicked {
      Click::Play
    } else if result.clicked {
      self.click(ui.ctx(), Mode::of(ui.input(|input| input.modifiers)), index);
      Click::None
    } else {
      Click::None
    }
  }

  /// The menu's subject for a row: the selected rows when this one is among several.
  fn subject(
    &self,
    ctx: &egui::Context,
    view: &Snapshot,
    index: usize,
    row: &TrackRow,
    member: impl Fn(usize, Subject) -> Member,
  ) -> Option<Subject> {
    let rows = self.selected(ctx);
    if !self.multi || rows.len() < 2 || !rows.contains(&index) {
      return None;
    }
    let members = rows
      .into_iter()
      .filter_map(|at| {
        let row = if at == index {
          row.clone()
        } else {
          (self.row)(at)?
        };
        let liked = is_liked(view, &row);
        Some(member(at, Subject::of_row(&row, liked)))
      })
      .collect();
    Some(Subject::of_group(members))
  }
}

enum Click {
  None,
  Play,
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
  let rows = Rows {
    owner: Id::unique("select-queue"),
    len: queue.len(),
    multi: !always_remove,
    row: &|at| queue.row(at),
  };
  select::sync(ui.ctx(), rows.owner, |at, uri| rows.key(at) == uri);
  let area = ui.available_rect_before_wrap();
  let mut over_row = false;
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
      let selected = rows.contains(ui.ctx(), i, &row);
      let result = track_row(
        ui,
        palette,
        covers,
        id,
        &row,
        queue_trailing(removable, always_remove),
        selected,
        &tip,
      );
      over_row |= result.response.contains_pointer();
      rows.pointer(ui, i, &row, &result);
      if matches!(rows.clicked(ui, i, &result), Click::Play) {
        out.extend(play_queue_item(&row, i));
      }
      if result.trailing_clicked {
        out.extend(remove_queue_item(&row, i));
      }
      let ctx = ui.ctx().clone();
      row_menu(
        &result.response,
        view,
        palette,
        || {
          let member = |at: usize, subject: Subject| Member {
            subject,
            position: Some(at),
            removable: at < queue.native.len(),
          };
          let place = Place::Queue {
            position: i,
            removable,
          };
          match rows.subject(&ctx, view, i, &row, member) {
            Some(group) => (group, place),
            None => (Subject::of_row(&row, is_liked(view, &row)), place),
          }
        },
        out,
        opens,
      );
    },
  );
  rows.frame(ui, area, over_row);
}

pub fn history(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  multi: bool,
  out: &mut Vec<Command>,
  opens: &mut Vec<Card>,
) {
  let history = &view.history;
  let rows = Rows {
    owner: Id::unique("select-history"),
    len: history.len(),
    multi,
    row: &|at| history.row(at),
  };
  select::sync(ui.ctx(), rows.owner, |at, uri| rows.key(at) == uri);
  let area = ui.available_rect_before_wrap();
  let mut over_row = false;
  list(
    ui,
    "now-history",
    history.len(),
    "Nothing played yet.",
    palette,
    |ui, i| {
      let Some(row) = history.row(i) else { return };
      let id = Id::unique(("now-history-row", i));
      let selected = rows.contains(ui.ctx(), i, &row);
      let result = track_row(
        ui,
        palette,
        covers,
        id,
        &row,
        Trailing::AddToQueue,
        selected,
        HISTORY_TIP,
      );
      over_row |= result.response.contains_pointer();
      rows.pointer(ui, i, &row, &result);
      if matches!(rows.clicked(ui, i, &result), Click::Play) {
        out.extend(play_history_item(&row));
      }
      if result.middle_clicked || result.trailing_clicked {
        out.extend(middle_click_command(&row));
      }
      let ctx = ui.ctx().clone();
      row_menu(
        &result.response,
        view,
        palette,
        || {
          let member = |at: usize, subject: Subject| Member {
            subject,
            position: Some(at),
            removable: false,
          };
          match rows.subject(&ctx, view, i, &row, member) {
            Some(group) => (group, Place::History),
            None => (Subject::of_row(&row, is_liked(view, &row)), Place::History),
          }
        },
        out,
        opens,
      );
    },
  );
  rows.frame(ui, area, over_row);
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
