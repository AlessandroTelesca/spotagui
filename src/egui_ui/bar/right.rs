//! The bar's right column (the mock's `.zr`), added right to left: the fullscreen and lyrics
//! buttons (their pages come later, so they are dimmed), a gap, the volume slider, the speaker
//! (mute) button and the device button.

use super::{devices, State};
use crate::core::action::Action;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::{Icon, IconButton, Slide, Slider, Tone};
use eframe::egui::{Id, Ui};
use std::time::Instant;

const PAD_RIGHT: f32 = 14.0;
const GAP: f32 = 12.0;
const INNER_GAP: f32 = 4.0;
const VOLUME_WIDTH: f32 = 96.0;
const LATER: &str = "Coming in a later build";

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
  IconButton::new(Icon::Expand, 34.0, 20.0, Tone::Disabled)
    .show(ui, palette, Id::unique("bar-fullscreen"))
    .on_hover_text(LATER);
  IconButton::new(Icon::Lyrics, 34.0, 20.0, Tone::Disabled)
    .show(ui, palette, Id::unique("bar-lyrics"))
    .on_hover_text(LATER);
  ui.add_space(GAP);
  let actual = view.playback.volume_percent;
  let level = state.volume.shown(actual, now);
  if fit.volume_slider {
    let out = Slider {
      width: VOLUME_WIDTH,
      fraction: f32::from(level) / 100.0,
      enabled: true,
      knob_always: true,
    }
    .show(ui, palette, Id::unique("bar-volume"));
    let (target, released) = match out.slide {
      Slide::Idle => (None, false),
      Slide::Dragging(value) => (Some((value * 100.0).round() as u8), false),
      Slide::Released(value) => (Some((value * 100.0).round() as u8), true),
    };
    let mut send = target.and_then(|target| state.volume.choose(target, now, released));
    if out.response.hovered() {
      let delta = ui.input(|input| input.smooth_scroll_delta.y);
      send = send.or_else(|| state.volume.scrolled(level, delta, now));
    }
    if let Some(level) = send {
      commands.push(Command::act(Action::SetVolume(level)));
    }
    ui.add_space(INNER_GAP);
  }
  let icon = if level == 0 {
    Icon::Mute
  } else {
    Icon::Speaker
  };
  let mute = IconButton::new(icon, 28.0, 17.0, Tone::Plain)
    .show(ui, palette, Id::unique("bar-mute"))
    .on_hover_text(if level == 0 { "Unmute" } else { "Mute" });
  if mute.clicked() {
    if let Some(level) = state.volume.toggle_mute(level, now) {
      commands.push(Command::act(Action::SetVolume(level)));
    }
  }
  ui.add_space(INNER_GAP);
  devices::button(ui, view, &mut state.devices, palette, commands);
}
