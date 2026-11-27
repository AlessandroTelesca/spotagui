//! The mock's `kbd` chip: semibold 11 px, padding 3/6, radius 5, `raised_hover` fill and a
//! `hairline` border. The filter field's shortcut hint, the omnibox's `/` and the cheat sheet use it.

use crate::egui_ui::style::{self, Palette};
use eframe::egui::{self, vec2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};

/// The chip's size for `text` (the glyphs plus padding and border).
pub fn size(ui: &Ui, palette: &Palette, text: &str) -> egui::Vec2 {
  let galley = ui
    .painter()
    .layout_no_wrap(text.to_owned(), style::semibold(11.0), palette.text_2);
  galley.size() + vec2(12.0 + 2.0, 6.0 + 2.0)
}

/// Places and paints a chip; returns its rectangle.
pub fn kbd(ui: &mut Ui, palette: &Palette, text: &str) -> Rect {
  let galley = ui
    .painter()
    .layout_no_wrap(text.to_owned(), style::semibold(11.0), palette.text_2);
  let (chip, _) = ui.allocate_exact_size(galley.size() + vec2(14.0, 8.0), Sense::hover());
  ui.painter().rect(
    chip,
    CornerRadius::same(5),
    palette.raised_hover,
    Stroke::new(1.0, palette.hairline),
    StrokeKind::Inside,
  );
  ui.painter()
    .galley(chip.center() - galley.size() / 2.0, galley, palette.text_2);
  chip
}
