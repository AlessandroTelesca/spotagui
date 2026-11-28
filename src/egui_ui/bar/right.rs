//! The bar's right column (the mock's `.zr`), added right to left: the fullscreen button
//! and the lyrics button, a gap, the volume slider, the speaker
//! (mute) button and the device button.

use super::{devices, State};
use crate::core::action::Action;
use crate::egui_ui::keys::Cmd;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{Id, Response, Ui};
use std::time::Instant;

const PAD_RIGHT: f32 = 14.0;
const GAP: f32 = 12.0;
const GAP_NARROW: f32 = 4.0;
const INNER_GAP: f32 = 4.0;
const VOLUME_WIDTH: f32 = 96.0;

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  palette: &Palette,
  fit: super::Fit,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  ui.add_space(PAD_RIGHT);
  let fullscreen = IconButton::new(Icon::Expand, 34.0, 20.0, Tone::Plain)
    .show(ui, palette, Id::unique("bar-fullscreen"))
    .on_hover_text("Fullscreen view (A)");
  if fullscreen.clicked() {
    state.asked.push(Cmd::Fullscreen);
  }
  let lyrics = IconButton::new(Icon::Lyrics, 34.0, 20.0, Tone::Plain)
    .show(ui, palette, Id::unique("bar-lyrics"))
    .on_hover_text("Lyrics (B)");
  if lyrics.clicked() {
    state.asked.push(Cmd::Lyrics);
  }
  ui.add_space(if fit.narrow { GAP_NARROW } else { GAP });
  let actual = view.playback.volume_percent;
  let level = state.volume.shown(actual, now);
  if fit.volume_slider {
    super::volume_slider(
      ui,
      &mut state.volume,
      level,
      VOLUME_WIDTH,
      palette,
      Id::unique("bar-volume"),
      now,
      commands,
    );
    ui.add_space(INNER_GAP);
  }
  let speaker = mute(ui, state, level, palette, now, commands);
  if !fit.volume_slider {
    // No room for the slider: hovering the speaker opens a vertical one above it.
    super::vpop::show(
      ui,
      &mut state.vpop,
      &speaker,
      &mut state.volume,
      level,
      palette,
      now,
      commands,
    );
  }
  ui.add_space(INNER_GAP);
  devices::button(
    ui,
    view,
    &mut state.devices,
    &mut state.volume,
    palette,
    now,
    34.0,
    commands,
  );
  // Left of the device selector (this row runs right to left).
  ui.add_space(INNER_GAP);
  super::dj::button(ui, view, palette, 34.0, commands);
}

/// The speaker button: mutes, or brings the volume back.
pub(super) fn mute(
  ui: &mut Ui,
  state: &mut State,
  level: u8,
  palette: &Palette,
  now: Instant,
  commands: &mut Vec<Command>,
) -> Response {
  let icon = if level == 0 {
    Icon::Mute
  } else {
    Icon::Speaker
  };
  let button =
    IconButton::new(icon, 28.0, 17.0, Tone::Plain).show(ui, palette, Id::unique("bar-mute"));
  // Its tooltip would sit on the volume card that opens above it.
  let mute = if state.vpop.is_open() {
    button
  } else {
    button.on_hover_text(if level == 0 { "Unmute" } else { "Mute" })
  };
  if mute.clicked() {
    if let Some(level) = state.volume.toggle_mute(level, now) {
      commands.push(Command::act(Action::SetVolume(level)));
    }
  }
  mute
}
