//! The Smart DJ button, left of the device selector (the big bar and the small layout's volume
//! row). Off: a plain icon; reading and analysing: lit, with a thin progress line under it; on:
//! lit. A click turns the DJ on for the playing playlist or off. The glyph is a stand-in (the
//! visualizer's bars): the icon set has no wand or sparkle and icons are never drawn here.

use crate::egui_ui::link::{Call, Command};
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::smartdj::Stage;
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{vec2, CornerRadius, Id, Rect, Ui};

pub fn button(
  ui: &mut Ui,
  view: &Snapshot,
  palette: &Palette,
  size: f32,
  commands: &mut Vec<Command>,
) {
  let dj = &view.smart_dj;
  let tone = if dj.is_on() { Tone::On } else { Tone::Plain };
  let response = IconButton::new(Icon::Visualizer, size, 20.0, tone)
    .show(ui, palette, Id::unique("bar-smart-dj"))
    .on_hover_text(dj.tip());
  if matches!(
    dj.stage,
    Stage::Reading | Stage::Analysing | Stage::Ordering
  ) {
    let r = response.rect;
    let track = Rect::from_min_size(
      r.left_bottom() + vec2(6.0, -4.0),
      vec2((r.width() - 12.0).max(0.0), 2.0),
    );
    let fill = Rect::from_min_size(track.min, vec2(track.width() * dj.fraction(), 2.0));
    ui.painter()
      .rect_filled(track, CornerRadius::same(1), palette.hairline);
    ui.painter()
      .rect_filled(fill, CornerRadius::same(1), palette.accent);
    ui.ctx().request_repaint();
  }
  if response.clicked() {
    commands.push(Command::Call(Call::SmartDj(!dj.is_on())));
  }
}
