//! The Smart DJ button, left of the device selector (the big bar and the small layout's volume
//! row). Five looks that cannot be mistaken for each other:
//! - off: a plain icon;
//! - generating (reading, analysing, ordering): the icon pulses and a progress line runs under
//!   it (a travelling piece while there is no count yet); not lit, because nothing plays yet;
//! - ready (the order waits for the next track boundary): plain icon with an accent dot under it;
//! - active: the lit icon, nothing else;
//! - stopping (the playlist resumes after this track): the plain icon with a dim dot.
//!
//! A click starts (a new random order) or stops; a right click offers "New order" and, when one is
//! stored for the playing playlist or album, "Continue last order". The glyph is a stand-in (the
//! visualizer's bars): the icon set has no wand or sparkle and icons are never drawn here.
//! Repainting is requested only while generating.

use crate::egui_ui::link::{Call, Command};
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::smartdj::{DjCmd, DjView, Stage};
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{pos2, vec2, CornerRadius, Id, Rect, Stroke, Ui};
use std::time::Duration;

/// The pulse's period, seconds.
const PULSE_S: f64 = 1.2;

/// The icon's opacity at `time` while generating: 0.45 to 1.0, a slow breath.
pub fn pulse(time: f64) -> f32 {
  0.725 + 0.275 * (time / PULSE_S * std::f64::consts::TAU).sin() as f32
}

/// Whether the context menu offers "Continue last order" for what plays.
pub fn can_continue(dj: &DjView, context_uri: Option<&str>) -> bool {
  context_uri.is_some_and(|uri| dj.stored.iter().any(|s| s == uri))
}

pub fn button(
  ui: &mut Ui,
  view: &Snapshot,
  palette: &Palette,
  size: f32,
  commands: &mut Vec<Command>,
) {
  let dj = &view.smart_dj;
  let time = ui.input(|i| i.time);
  let tone = if dj.stage == Stage::Active {
    Tone::On
  } else {
    Tone::Plain
  };
  let response = ui
    .scope(|ui| {
      if dj.is_generating() {
        ui.set_opacity(pulse(time));
      }
      IconButton::new(Icon::Visualizer, size, 20.0, tone).show(
        ui,
        palette,
        Id::unique("bar-smart-dj"),
      )
    })
    .inner
    .on_hover_text(dj.tip());
  let r = response.rect;
  if dj.is_generating() {
    let track = Rect::from_min_size(
      r.left_bottom() + vec2(6.0, -4.0),
      vec2((r.width() - 12.0).max(0.0), 2.0),
    );
    ui.painter()
      .rect_filled(track, CornerRadius::same(1), palette.hairline);
    // A count to show once analysing; before that (and while ordering) a piece sweeps along.
    let fill = if dj.stage == Stage::Analysing && dj.total > 0 {
      Rect::from_min_size(track.min, vec2(track.width() * dj.fraction(), 2.0))
    } else {
      let width = track.width() * 0.35;
      let phase = (time / 1.1).fract() as f32;
      let left =
        track.min.x + (track.width() - width) * (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos());
      Rect::from_min_size(pos2(left, track.min.y), vec2(width, 2.0))
    };
    ui.painter()
      .rect_filled(fill, CornerRadius::same(1), palette.accent);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
  } else if matches!(dj.stage, Stage::Ready | Stage::Stopping) {
    let centre = pos2(r.center().x, r.bottom() - 3.0);
    if dj.stage == Stage::Ready {
      ui.painter().circle_filled(centre, 2.0, palette.accent);
    } else {
      ui.painter()
        .circle_stroke(centre, 2.0, Stroke::new(1.0, palette.text_2));
    }
  }
  if response.clicked() {
    commands.push(Command::Call(Call::SmartDj(DjCmd::Toggle)));
  }
  let context = view.playback.context_uri.as_deref();
  response.context_menu(|ui| {
    let label = if dj.stage == Stage::Active || dj.stage == Stage::Ready {
      "New order"
    } else {
      "New random order"
    };
    if !dj.is_generating() && ui.button(label).clicked() {
      commands.push(Command::Call(Call::SmartDj(DjCmd::New)));
      ui.close();
    }
    if !dj.is_generating()
      && can_continue(dj, context)
      && ui.button("Continue last order").clicked()
    {
      commands.push(Command::Call(Call::SmartDj(DjCmd::Continue)));
      ui.close();
    }
    if dj.is_generating() {
      ui.label("Smart DJ is working");
    }
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_pulse_stays_between_a_dim_and_a_full_icon() {
    for step in 0..200 {
      let value = pulse(f64::from(step) * 0.037);
      assert!((0.44..=1.01).contains(&value), "{value}");
    }
  }

  #[test]
  fn continue_is_offered_only_for_a_context_with_a_stored_order() {
    let dj = DjView {
      stored: vec!["spotify:playlist:a".into()],
      ..DjView::default()
    };
    assert!(can_continue(&dj, Some("spotify:playlist:a")));
    assert!(!can_continue(&dj, Some("spotify:playlist:b")));
    assert!(!can_continue(&dj, None));
  }
}
