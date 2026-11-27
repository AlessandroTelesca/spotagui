//! The small "MP3 player" layout (the mock's `.app.small`, player screen): one column with the
//! cover, the title and artists with the like button, the progress bar, the transport, the volume
//! row and, when the window is tall enough, the Queue | History list under it. It is built from
//! the bottom bar's own parts (transport, scrubber, volume, device popup, like button) and the
//! left column's cover and list, so the controls cannot differ from the normal layout's.
//! A short window shrinks the cover first, then drops the list, then hides the cover, so the
//! controls always stay reachable.

use super::centre::{scrubber, spread_gap, transport_row, PLAY_SIZE};
use super::left::{heart, text, HEART_WIDTH, TEXT_BLOCK};
use super::{cell, devices, right, volume_slider, State};
use crate::egui_ui::cache::Covers;
use crate::egui_ui::keys::Cmd;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::now;
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{vec2, Align, Id, Layout, Sense, Ui, UiBuilder, Vec2};
use std::time::Instant;

/// A window wider than this keeps a column of this width in the middle.
const MAX_WIDTH: f32 = 480.0;
const GAP: f32 = 12.0;
/// The gap between the progress bar and the transport, and the transport and the volume row.
const TIGHT: f32 = 8.0;
const SCRUB_ROW: f32 = 16.0;
const VOLUME_ROW: f32 = 34.0;
const ICON_BUTTON: f32 = 34.0;
const MUTE_WIDTH: f32 = 28.0;
const ROW_GAP: f32 = 4.0;
/// The mock's `min(100%, 200px)`: the cover's edge when the list is shown under it.
const COVER_WITH_LIST: f32 = 200.0;
/// The cover shrinks to this before the list is dropped for it, and is hidden below `COVER_MIN`.
const COVER_BEFORE_LIST: f32 = 120.0;
const COVER_MIN: f32 = 56.0;
const LIST_MIN: f32 = 110.0;
/// A restored (stale) playback dims the controls until the engine answers.
const STALE_OPACITY: f32 = 0.7;

/// Everything of the column but the cover and the list.
const CONTROLS: f32 = TEXT_BLOCK + GAP + SCRUB_ROW + TIGHT + PLAY_SIZE + TIGHT + VOLUME_ROW;

/// How the column's height is shared; `0.0` means not shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
  pub cover: f32,
  pub list: f32,
}

/// The cover's edge and the list's height for a column `width` wide and `height` high.
pub fn plan(width: f32, height: f32) -> Plan {
  let room = (height - CONTROLS - GAP).max(0.0);
  let with_list = (room - LIST_MIN - GAP).min(width).min(COVER_WITH_LIST);
  let (cover, list) = if with_list >= COVER_BEFORE_LIST {
    (with_list, room - with_list - GAP)
  } else {
    (room.min(width), 0.0)
  };
  Plan {
    cover: if cover < COVER_MIN {
      0.0
    } else {
      cover.floor()
    },
    list: list.max(0.0),
  }
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  bar: &mut State,
  column: &mut now::State,
  covers: &Covers,
  palette: &Palette,
  at: Instant,
) -> Vec<Command> {
  let mut commands = Vec::new();
  let size = ui.available_size();
  let width = size.x.min(MAX_WIDTH);
  let plan = plan(width, size.y);
  ui.spacing_mut().item_spacing = Vec2::ZERO;
  ui.vertical_centered(|ui| {
    ui.allocate_ui_with_layout(vec2(width, size.y), Layout::top_down(Align::Min), |ui| {
      ui.spacing_mut().item_spacing = Vec2::ZERO;
      ui.scope(|ui| {
        if view.stale.playback {
          ui.multiply_opacity(STALE_OPACITY);
        }
        player(
          ui,
          view,
          bar,
          covers,
          palette,
          width,
          plan,
          at,
          &mut commands,
        );
      });
      if plan.list > 0.0 {
        ui.add_space(GAP);
        ui.allocate_ui_with_layout(vec2(width, plan.list), Layout::top_down(Align::Min), |ui| {
          now::queue_and_history(ui, view, column, covers, palette, &mut commands)
        });
      }
    });
  });
  commands
}

#[allow(clippy::too_many_arguments)]
fn player(
  ui: &mut Ui,
  view: &Snapshot,
  bar: &mut State,
  covers: &Covers,
  palette: &Palette,
  width: f32,
  plan: Plan,
  at: Instant,
  commands: &mut Vec<Command>,
) {
  if plan.cover > 0.0 {
    ui.vertical_centered(|ui| {
      now::cover(ui, view, covers, palette, plan.cover);
    });
    ui.add_space(GAP);
  }
  // The title block with the like button at its right end.
  cell(
    ui,
    vec2(width, TEXT_BLOCK),
    Layout::left_to_right(Align::Center),
    true,
    |ui| {
      text(ui, view, palette, (width - HEART_WIDTH).max(0.0));
      heart(ui, view, bar, palette, at, commands);
    },
  );
  ui.add_space(GAP);
  cell(
    ui,
    vec2(width, SCRUB_ROW),
    Layout::left_to_right(Align::Center),
    false,
    |ui| scrubber(ui, view, bar, palette, at, commands),
  );
  ui.add_space(TIGHT);
  let (row, _) = ui.allocate_exact_size(vec2(width, PLAY_SIZE), Sense::hover());
  let mut transport = ui.new_child(
    UiBuilder::new()
      .max_rect(row)
      .layout(Layout::left_to_right(Align::Center)),
  );
  transport.spacing_mut().item_spacing.x = spread_gap(width);
  transport_row(&mut transport, view, palette, commands);
  ui.add_space(TIGHT);
  cell(
    ui,
    vec2(width, VOLUME_ROW),
    Layout::left_to_right(Align::Center),
    true,
    |ui| volume_row(ui, view, bar, palette, width, at, commands),
  );
}

/// The speaker, the volume slider filling the row, the device button and the fullscreen button.
fn volume_row(
  ui: &mut Ui,
  view: &Snapshot,
  bar: &mut State,
  palette: &Palette,
  width: f32,
  at: Instant,
  commands: &mut Vec<Command>,
) {
  let level = bar.volume.shown(view.playback.volume_percent, at);
  right::mute(ui, bar, level, palette, at, commands);
  ui.add_space(ROW_GAP);
  let slider = width - MUTE_WIDTH - 2.0 * ICON_BUTTON - 3.0 * ROW_GAP;
  volume_slider(
    ui,
    &mut bar.volume,
    level,
    slider.max(0.0),
    palette,
    Id::unique("bar-volume"),
    at,
    commands,
  );
  ui.add_space(ROW_GAP);
  devices::button(
    ui,
    view,
    &mut bar.devices,
    &mut bar.volume,
    palette,
    at,
    commands,
  );
  let fullscreen = IconButton::new(Icon::Expand, ICON_BUTTON, 20.0, Tone::Plain)
    .show(ui, palette, Id::unique("bar-fullscreen"))
    .on_hover_text("Fullscreen view (A)");
  if fullscreen.clicked() {
    bar.asked.push(Cmd::Fullscreen);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_tall_window_shows_the_mocks_200_cover_and_gives_the_rest_to_the_list() {
    let tall = plan(328.0, 536.0);
    assert_eq!(tall.cover, 200.0);
    assert!(tall.list >= LIST_MIN, "{tall:?}");
    let taller = plan(328.0, 900.0);
    assert_eq!(taller.cover, 200.0);
    assert!(taller.list > tall.list);
  }

  #[test]
  fn a_shorter_window_shrinks_the_cover_before_the_list_goes() {
    let a = plan(328.0, 480.0);
    assert!(a.cover < 200.0 && a.cover >= COVER_BEFORE_LIST, "{a:?}");
    assert!(a.list >= LIST_MIN, "{a:?}");
  }

  #[test]
  fn a_short_window_drops_the_list_and_the_cover_takes_the_room_up_to_the_width() {
    let a = plan(328.0, 400.0);
    assert_eq!(a.list, 0.0);
    assert!(a.cover > 0.0 && a.cover <= 328.0, "{a:?}");
    let wide = plan(480.0, 410.0);
    assert_eq!(wide.list, 0.0);
    assert_eq!(wide.cover, 410.0 - CONTROLS - GAP);
  }

  #[test]
  fn a_very_short_window_hides_the_cover_and_keeps_the_controls() {
    let a = plan(328.0, CONTROLS + 40.0);
    assert_eq!(
      a,
      Plan {
        cover: 0.0,
        list: 0.0
      }
    );
    assert_eq!(
      plan(328.0, 10.0),
      Plan {
        cover: 0.0,
        list: 0.0
      }
    );
  }

  #[test]
  fn the_cover_never_exceeds_the_column_or_the_room() {
    for height in (300..1200).step_by(7) {
      for width in [288.0, 328.0, 480.0] {
        let p = plan(width, height as f32);
        assert!(p.cover <= width, "{width}x{height}: {p:?}");
        assert!(
          p.cover + p.list + CONTROLS <= height as f32 + 0.01 || p.cover == 0.0,
          "{width}x{height}: {p:?}"
        );
      }
    }
  }

  #[test]
  fn the_smallest_window_still_has_room_for_every_control() {
    // 320x400 minus the frame's 12 + 12 and 16 + 16.
    let p = plan(288.0, 376.0);
    assert!(p.cover + GAP + CONTROLS <= 376.0 + 0.01);
  }
}
