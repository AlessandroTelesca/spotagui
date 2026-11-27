//! The bottom bar: the playing item's title and artists, the transport, a scrubber and the
//! volume. Three nested boxes side by side, each sized from the width the bar is given.

use super::cache::{Covers, Size};
use super::link::Command;
use super::model::{PlaybackView, Snapshot};
use super::style;
use super::widgets::{self, glyph_button, slider, Glyph, Slide};
use crate::core::action::Action;
use eframe::egui;
use eframe::egui::{Align, Layout, RichText, Ui};
use std::time::{Duration, Instant};

/// How long a value the user just set is shown before the engine's value takes over again.
const HOLD: Duration = Duration::from_millis(1500);
/// Volume changes go out at most this often while the knob is dragged.
const VOLUME_EVERY: Duration = Duration::from_millis(80);

/// What the bar remembers between frames: values the user set that the engine has not echoed yet.
#[derive(Default)]
pub struct State {
  seek: Option<Held>,
  volume: Option<Held>,
  volume_sent: Option<(u8, Instant)>,
}

#[derive(Clone, Copy)]
struct Held {
  value: u64,
  until: Instant,
}

impl Held {
  fn new(value: u64, now: Instant) -> Self {
    Held {
      value,
      until: now + HOLD,
    }
  }
}

/// The value to draw: the one the user just set while it is fresh and the engine has not caught
/// up with it, else the engine's.
fn shown(held: Option<Held>, actual: u64, now: Instant, near: u64) -> u64 {
  match held {
    Some(held) if now < held.until && held.value.abs_diff(actual) > near => held.value,
    _ => actual,
  }
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  now: Instant,
) -> Vec<Command> {
  let mut commands = Vec::new();
  for held in [&mut state.seek, &mut state.volume] {
    if held.is_some_and(|held| now >= held.until) {
      *held = None;
    }
  }
  let total = ui.available_size();
  let gap = ui.spacing().item_spacing.x;
  let side = (total.x * 0.27).clamp(120.0, 340.0);
  let middle = (total.x - 2.0 * side - 2.0 * gap).max(0.0);
  let height = total.y;
  ui.horizontal(|ui| {
    column(ui, side, height, Layout::top_down(Align::Min), |ui| {
      item_text(ui, &view.playback, covers)
    });
    column(ui, middle, height, Layout::top_down(Align::Center), |ui| {
      transport(ui, view, state, now, &mut commands)
    });
    column(
      ui,
      side,
      height,
      Layout::right_to_left(Align::Center),
      |ui| volume(ui, view, state, now, &mut commands),
    );
  });
  if state.seek.is_some() || state.volume.is_some() {
    ui.ctx().request_repaint_after(Duration::from_millis(100));
  }
  commands
}

/// A box of exactly this width and height (egui only reserves what the content used).
fn column(ui: &mut Ui, width: f32, height: f32, layout: Layout, add: impl FnOnce(&mut Ui)) {
  ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
    ui.set_min_size(egui::vec2(width, height));
    add(ui);
  });
}

fn item_text(ui: &mut Ui, playback: &PlaybackView, covers: &Covers) {
  ui.horizontal(|ui| {
    let url = playback
      .item
      .as_ref()
      .and_then(|item| item.image_url.as_deref());
    ui.vertical(|ui| {
      ui.add_space(14.0);
      widgets::cover(ui, covers, url, Size::Thumb, 56.0, 6.0);
    });
    ui.vertical(|ui| {
      ui.add_space(8.0);
      match &playback.item {
        Some(item) => {
          ui.add(egui::Label::new(RichText::new(&item.title).font(style::medium(14.0))).truncate());
          ui.add(
            egui::Label::new(
              RichText::new(item.artists.join(", "))
                .font(style::regular(12.0))
                .color(style::TEXT_2),
            )
            .truncate(),
          );
        }
        None => {
          ui.label(
            RichText::new("Nothing playing")
              .font(style::regular(13.0))
              .color(style::TEXT_3),
          );
        }
      }
    });
  });
}

fn transport(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let playing = view.is_playing();
  ui.horizontal(|ui| {
    let buttons = 34.0 + 44.0 + 34.0 + 2.0 * 12.0;
    ui.add_space(((ui.available_width() - buttons) / 2.0).max(0.0));
    ui.spacing_mut().item_spacing.x = 12.0;
    if glyph_button(ui, Glyph::Previous, 34.0, false).clicked() {
      commands.push(Command::act(Action::PreviousTrack));
    }
    let main = if playing { Glyph::Pause } else { Glyph::Play };
    if glyph_button(ui, main, 44.0, true).clicked() {
      commands.push(Command::act(Action::TogglePlayback));
    }
    if glyph_button(ui, Glyph::Next, 34.0, false).clicked() {
      commands.push(Command::act(Action::NextTrack));
    }
  });
  scrubber(ui, view, state, now, commands);
}

fn scrubber(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let duration = view
    .playback
    .item
    .as_ref()
    .map_or(0, |item| u64::from(item.duration_ms));
  let actual = view.position_now(now);
  let playhead = shown(state.seek, actual, now, 800).min(duration.max(actual));
  ui.horizontal(|ui| {
    let label_width = 44.0;
    let gap = ui.spacing().item_spacing.x;
    let width = (ui.available_width() - 2.0 * (label_width + gap)).max(40.0);
    time_label(ui, playhead, egui::Align::RIGHT, label_width);
    let fraction = if duration > 0 {
      playhead as f32 / duration as f32
    } else {
      0.0
    };
    let slide = slider(ui, width, fraction);
    time_label(ui, duration, egui::Align::LEFT, label_width);
    if let Slide::Released(value) = slide {
      if let Some(ms) = seek_target(value, duration) {
        state.seek = Some(Held::new(u64::from(ms), now));
        commands.push(Command::act(Action::SeekTo(ms)));
      }
    }
  });
}

/// The position a click at `fraction` of the scrubber seeks to; none while the length is unknown.
fn seek_target(fraction: f32, duration_ms: u64) -> Option<u32> {
  (duration_ms > 0).then(|| {
    let ms = f64::from(fraction.clamp(0.0, 1.0)) * duration_ms as f64;
    ms.min(f64::from(u32::MAX)) as u32
  })
}

fn time_label(ui: &mut Ui, ms: u64, align: Align, width: f32) {
  let text = RichText::new(clock(ms))
    .font(style::regular(12.0))
    .color(style::TEXT_2);
  ui.allocate_ui_with_layout(
    egui::vec2(width, 18.0),
    Layout::left_to_right(Align::Center).with_main_align(align),
    |ui| ui.label(text),
  );
}

/// `m:ss`, or `h:mm:ss` from an hour on.
pub fn clock(ms: u64) -> String {
  let seconds = ms / 1000;
  let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
  if hours > 0 {
    format!("{hours}:{minutes:02}:{seconds:02}")
  } else {
    format!("{minutes}:{seconds:02}")
  }
}

fn volume(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let actual = u64::from(view.playback.volume_percent);
  let percent = shown(state.volume, actual, now, 0).min(100) as u8;
  let width = (ui.available_width() - 90.0).clamp(40.0, 140.0);
  let slide = slider(ui, width, f32::from(percent) / 100.0);
  ui.label(
    RichText::new(format!("{percent}%"))
      .font(style::regular(12.0))
      .color(style::TEXT_2),
  );
  let target = match slide {
    Slide::Idle => None,
    Slide::Dragging(value) | Slide::Released(value) => Some((value * 100.0).round() as u8),
  };
  if let Some(target) = target {
    state.volume = Some(Held::new(u64::from(target), now));
    let due = state
      .volume_sent
      .is_none_or(|(sent, at)| sent != target && now.duration_since(at) >= VOLUME_EVERY)
      || matches!(slide, Slide::Released(_));
    if due {
      state.volume_sent = Some((target, now));
      commands.push(Command::act(Action::SetVolume(target)));
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_clock_shows_minutes_and_seconds_and_hours_when_needed() {
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(61_999), "1:01");
    assert_eq!(clock(3_600_000 + 5_000), "1:00:05");
  }

  #[test]
  fn a_click_on_the_scrubber_seeks_to_that_fraction_of_the_track() {
    assert_eq!(seek_target(0.5, 200_000), Some(100_000));
    assert_eq!(seek_target(1.5, 200_000), Some(200_000));
    assert_eq!(seek_target(0.0, 200_000), Some(0));
    assert_eq!(seek_target(0.5, 0), None);
  }

  #[test]
  fn a_value_just_set_is_shown_until_the_engine_catches_up_or_the_hold_ends() {
    let now = Instant::now();
    let held = Some(Held::new(90_000, now));
    assert_eq!(shown(held, 10_000, now, 800), 90_000);
    assert_eq!(shown(held, 89_900, now, 800), 89_900);
    assert_eq!(shown(held, 10_000, now + HOLD, 800), 10_000);
    assert_eq!(shown(None, 10_000, now, 800), 10_000);
  }
}
