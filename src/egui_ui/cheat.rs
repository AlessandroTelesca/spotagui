//! The key cheat sheet (the mock's `.ov` and `.cheat`): a dimmed window with a card listing the
//! keys, two to a row. It is generated from the keys table, so it cannot say anything the keys
//! do not do.

use crate::egui_ui::keys::{Entry, ENTRIES};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets;
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, vec2, Align, Align2, Color32, Context, Frame, Id, Layout, Margin, Modal, Rect, RichText,
  ScrollArea, Sense, Stroke, Ui, UiBuilder,
};

/// The card's widest width, its padding and the gap between its two columns.
const WIDTH: f32 = 640.0;
const PAD_X: i8 = 26;
const PAD_Y: i8 = 22;
const COLUMN_GAP: f32 = 36.0;
/// `.kr`: 7 above and below a 19 point line.
const ROW: f32 = 33.0;
/// The room kept round the card (`calc(100% - 28px)`).
const AROUND: f32 = 28.0;

/// Draws the sheet over the window; true when the user closed it (Escape or a click outside).
pub fn show(ctx: &Context, palette: &Palette) -> bool {
  let screen = ctx.content_rect();
  let width = WIDTH.min(screen.width() - AROUND).max(200.0);
  let frame = Frame::new()
    .fill(palette.popup)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(18.0)
    .inner_margin(Margin::symmetric(PAD_X, PAD_Y))
    .shadow(Shadow {
      offset: [0, 40],
      blur: 80,
      spread: 0,
      color: Color32::BLACK,
    });
  let inner = width - 2.0 * f32::from(PAD_X) - 2.0;
  let modal = Modal::new(Id::unique("cheat-sheet"))
    .backdrop_color(Color32::from_black_alpha(0xa6))
    .frame(frame)
    .show(ctx, |ui| {
      ui.set_width(inner);
      ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
      // The sheet is as tall as its rows when the window allows (the card's own area would
      // cut it short), and scrolls, with room kept for its bar, when it does not.
      let room = (screen.height() - AROUND - 2.0 * f32::from(PAD_Y) - 2.0).max(100.0);
      let height = sheet_height(ENTRIES.len()).min(room);
      ui.spacing_mut().scroll.floating = false;
      ScrollArea::vertical()
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| sheet(ui, palette, inner));
    });
  modal.should_close()
}

/// The height of the sheet for `entries` rows: the title, the rows two to a line, the note.
fn sheet_height(entries: usize) -> f32 {
  const TITLE: f32 = 12.0 + 44.0;
  const NOTE: f32 = 14.0 + 22.0;
  TITLE + entries.div_ceil(2) as f32 * ROW + NOTE
}

fn sheet(ui: &mut Ui, palette: &Palette, width: f32) {
  ui.label(
    RichText::new("Keyboard")
      .font(style::serif(30.8))
      .color(palette.text),
  );
  ui.add_space(12.0);
  let column = ((width - COLUMN_GAP) / 2.0).max(60.0);
  for pair in ENTRIES.chunks(2) {
    ui.horizontal(|ui| {
      ui.spacing_mut().item_spacing.x = COLUMN_GAP;
      for entry in pair {
        row(ui, palette, entry, column);
      }
    });
  }
  ui.add_space(14.0);
  ui.label(
    RichText::new("Keys are spotagui defaults and are off while you type in a field.")
      .font(style::regular(14.0))
      .color(palette.text_2),
  );
}

/// `.kr`: what it does at the left, its keys at the right, a hairline under it.
fn row(ui: &mut Ui, palette: &Palette, entry: &Entry, width: f32) {
  let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
  ui.painter().hline(
    rect.x_range(),
    rect.bottom() - 0.5,
    Stroke::new(1.0, palette.hairline),
  );
  ui.painter().text(
    egui::pos2(rect.left(), rect.center().y),
    Align2::LEFT_CENTER,
    entry.what,
    style::regular(13.3),
    palette.text,
  );
  let mut keys = ui.new_child(
    UiBuilder::new()
      .max_rect(Rect::from_min_max(rect.min, rect.max))
      .layout(Layout::right_to_left(Align::Center)),
  );
  keys.spacing_mut().item_spacing.x = 4.0;
  for chip in entry.chips.iter().rev() {
    widgets::kbd(&mut keys, palette, chip);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui::epaint::Shape;
  use eframe::egui::{Pos2, RawInput};

  fn texts(shape: &Shape, out: &mut Vec<String>) {
    match shape {
      Shape::Text(text) => out.push(text.galley.text().to_owned()),
      Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
      _ => {}
    }
  }

  #[test]
  fn the_sheet_lists_every_entry_of_the_keys_table_with_its_chips() {
    let ctx = Context::default();
    style::install(&ctx);
    let mut closed = true;
    let mut shown = Vec::new();
    for _ in 0..2 {
      let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 900.0))),
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        closed = show(ui.ctx(), &Palette::NEUTRAL);
      });
      shown.clear();
      for clipped in &output.shapes {
        texts(&clipped.shape, &mut shown);
      }
      output.textures_delta.clear();
    }
    assert!(!closed);
    for entry in ENTRIES {
      assert!(shown.iter().any(|t| t == entry.what), "{}", entry.what);
      for chip in entry.chips {
        assert!(shown.iter().any(|t| t == chip), "{chip} of {}", entry.what);
      }
    }
    assert!(shown.iter().any(|t| t == "Keyboard"));
  }

  #[test]
  fn escape_and_a_click_outside_close_the_sheet() {
    let ctx = Context::default();
    style::install(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 900.0));
    let frame = |events: Vec<egui::Event>| {
      let mut closed = false;
      let input = RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| closed = show(ui.ctx(), &Palette::NEUTRAL));
      output.textures_delta.clear();
      closed
    };
    frame(vec![]);
    assert!(!frame(vec![]));
    let escape = egui::Event::Key {
      key: egui::Key::Escape,
      physical_key: Some(egui::Key::Escape),
      pressed: true,
      repeat: false,
      modifiers: egui::Modifiers::NONE,
    };
    assert!(frame(vec![escape]));
    // A click on the dimmed backdrop, far from the card (the card is centred).
    let at = Pos2::new(5.0, 5.0);
    let button = |pressed| egui::Event::PointerButton {
      pos: at,
      button: egui::PointerButton::Primary,
      pressed,
      modifiers: egui::Modifiers::NONE,
    };
    frame(vec![egui::Event::PointerMoved(at)]);
    frame(vec![button(true)]);
    assert!(frame(vec![button(false)]));
  }
}
