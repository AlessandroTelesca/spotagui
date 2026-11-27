//! The bottom bar (the mock's `.ctrlbar`): three columns side by side, the way its grid
//! `minmax(0,1fr) minmax(240px, min(620px,52%)) minmax(0,1fr)` sizes them. The side columns are
//! equal, so the centre column, and the play button in it, sits on the middle of the window.
//! Each column is a box of exactly the size computed here; what is inside lays itself out.

mod centre;
mod devices;
mod left;
pub mod logic;
mod right;

use super::cache::Covers;
use super::link::Command;
use super::model::Snapshot;
use super::style::Palette;
use crate::core::action::Action;
use eframe::egui::{self, vec2, Key, Layout, Modifiers, Sense, Ui, UiBuilder, Vec2};
use logic::{Held, Seek, Volume};
use std::time::{Duration, Instant};

/// The bar's height; the scrubber's track ends this far above the bottom.
pub const SCRUB_INSET: f32 = 14.0;
/// The window width up to which the volume slider is hidden, and the heart.
const NO_VOLUME_SLIDER_UP_TO: f32 = 1000.0;
const NO_HEART_UP_TO: f32 = 860.0;

/// What the bar remembers between frames: values the user set that the engine has not echoed.
#[derive(Default)]
pub struct State {
  seek: Seek,
  volume: Volume,
  liked: Option<Held<bool>>,
  devices: devices::State,
}

/// The widths of the three columns for a bar `width` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
  pub side: f32,
  pub middle: f32,
}

pub fn columns(width: f32) -> Columns {
  let middle = (width * 0.52).min(620.0).max(240.0).min(width.max(0.0));
  Columns {
    side: ((width - middle) / 2.0).max(0.0),
    middle,
  }
}

/// What the narrow-window rules of the mock leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
  pub heart: bool,
  pub volume_slider: bool,
}

impl Fit {
  fn of(width: f32) -> Fit {
    Fit {
      heart: width > NO_HEART_UP_TO,
      volume_slider: width > NO_VOLUME_SLIDER_UP_TO,
    }
  }
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  palette: &Palette,
  now: Instant,
) -> Vec<Command> {
  let mut commands = Vec::new();
  let ctx = ui.ctx().clone();
  // Space plays and pauses unless a text field has the keyboard. Taking the key first keeps a
  // button that still holds focus from also firing on it.
  if !ctx.egui_wants_keyboard_input()
    && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space))
  {
    commands.push(Command::act(Action::TogglePlayback));
  }
  let size = ui.available_size();
  let cols = columns(size.x);
  let fit = Fit::of(size.x);
  ui.spacing_mut().item_spacing = Vec2::ZERO;
  ui.horizontal(|ui| {
    cell(
      ui,
      vec2(cols.side, size.y),
      Layout::left_to_right(egui::Align::Center),
      true,
      |ui| {
        left::show(ui, view, state, covers, palette, fit, now, &mut commands);
      },
    );
    cell(
      ui,
      vec2(cols.middle, size.y),
      Layout::top_down(egui::Align::Center),
      false,
      |ui| {
        centre::show(ui, view, state, palette, now, &mut commands);
      },
    );
    cell(
      ui,
      vec2(cols.side, size.y),
      Layout::right_to_left(egui::Align::Center),
      true,
      |ui| {
        right::show(ui, view, state, palette, fit, now, &mut commands);
      },
    );
  });
  let wake = [
    state.seek.expires_in(now),
    state.volume.expires_in(now),
    Held::expires_in(state.liked, now),
  ]
  .into_iter()
  .flatten()
  .min();
  if let Some(wake) = wake {
    ctx.request_repaint_after(wake + Duration::from_millis(5));
  }
  commands
}

/// A box of exactly `size` in the parent, with its own layout; the parent moves on by `size`
/// whatever the contents need. `clip` cuts off what does not fit (the mock's `min-width: 0`).
pub(super) fn cell(ui: &mut Ui, size: Vec2, layout: Layout, clip: bool, add: impl FnOnce(&mut Ui)) {
  let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
  let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
  if clip {
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
  }
  add(&mut child);
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::model::{NowPlaying, PlaybackView};
  use crate::egui_ui::shell::BAR_HEIGHT;
  use crate::egui_ui::style;
  use eframe::egui::{Context, Id, Pos2, Rect};
  use std::sync::Arc;

  #[test]
  fn the_grid_gives_the_middle_a_half_of_the_window_up_to_620_and_never_under_240() {
    assert_eq!(
      columns(1200.0),
      Columns {
        side: 288.0,
        middle: 624.0f32.min(620.0)
      }
    );
    assert_eq!(columns(1900.0).middle, 620.0);
    assert_eq!(columns(1900.0).side, 640.0);
    assert_eq!(columns(300.0).middle, 240.0);
    assert_eq!(columns(300.0).side, 30.0);
    assert_eq!(columns(200.0).middle, 200.0);
    assert_eq!(columns(200.0).side, 0.0);
  }

  /// Runs the bar for one frame in a window of `width` by `height`, with the bar at the bottom,
  /// and returns the placed rectangles of the play button and the scrubber's slider.
  fn place(width: f32, height: f32) -> (Rect, Rect, Rect) {
    let ctx = Context::default();
    style::install(&ctx);
    let view = Snapshot {
      playback: Arc::new(PlaybackView {
        item: Some(NowPlaying {
          title: "A song".into(),
          artists: vec!["An artist".into()],
          duration_ms: 200_000,
          ..NowPlaying::default()
        }),
        ..PlaybackView::default()
      }),
      ..Snapshot::default()
    };
    let covers = Covers::off();
    let mut state = State::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
    let bar = Rect::from_min_max(Pos2::new(0.0, height - BAR_HEIGHT), screen.max);
    // Two frames: the second sees the first one's layout.
    for _ in 0..2 {
      let input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        let mut child = ui.new_child(UiBuilder::new().max_rect(bar));
        show(
          &mut child,
          &view,
          &mut state,
          &covers,
          &Palette::NEUTRAL,
          Instant::now(),
        );
      });
      output.textures_delta.clear();
    }
    let rect = |name: &str| ctx.read_response(Id::unique(name)).expect(name).rect;
    (rect("bar-play"), rect("bar-seek"), bar)
  }

  #[test]
  fn the_play_button_is_centred_on_the_window_and_between_the_bar_top_and_the_scrubber() {
    for width in [700.0, 1200.0, 1900.0] {
      let (play, seek, bar) = place(width, 750.0);
      assert!(
        (play.center().x - width / 2.0).abs() < 0.01,
        "{width}: x {}",
        play.center().x
      );
      assert_eq!(play.size(), vec2(42.0, 42.0));
      // The scrubber's track is 5 high with 14 below it; the button is centred above it.
      let track_top = bar.bottom() - SCRUB_INSET - 5.0;
      let between = (bar.top() + track_top) / 2.0;
      assert!(
        (play.center().y - between).abs() < 0.01,
        "{width}: y {}",
        play.center().y
      );
      assert!((seek.center().y - (bar.bottom() - SCRUB_INSET - 2.5)).abs() < 0.01);
    }
  }

  #[test]
  fn the_play_button_stays_on_the_window_centre_when_the_middle_is_too_narrow_for_the_transport() {
    // 360 wide: the middle column is 240, the five buttons need 242.
    let (play, _, _) = place(360.0, 750.0);
    assert!((play.center().x - 180.0).abs() < 0.01);
  }
}
