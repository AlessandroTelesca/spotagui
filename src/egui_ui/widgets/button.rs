//! The round icon button of the mock's `.ib`: a circle that fades its fill in under the pointer
//! (120 ms) and a glyph painted from the mock's own paths.

use super::icons::Icon;
use crate::egui_ui::style::{mix, Palette};
use eframe::egui::{vec2, Color32, Id, Rect, Response, Sense, Ui};

/// The fade of hover feedback, in seconds.
pub const FADE: f32 = 0.12;

/// How a button looks, apart from its glyph and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
  /// Quiet glyph, lit under the pointer.
  Plain,
  /// Switched on (shuffle, repeat): the highlight text colour.
  On,
  /// The liked heart: the highlight colour.
  Liked,
  /// The play button: a filled accent circle.
  Primary,
  /// Not available yet: dimmed, no hover, no click.
  Disabled,
}

pub struct IconButton {
  pub icon: Icon,
  /// The circle's diameter (the mock's 34, 36, 42, `sm` 28).
  pub diameter: f32,
  /// The glyph's edge (the mock's 20, 22, `sm` 17).
  pub glyph: f32,
  pub tone: Tone,
}

impl IconButton {
  pub fn new(icon: Icon, diameter: f32, glyph: f32, tone: Tone) -> Self {
    IconButton {
      icon,
      diameter,
      glyph,
      tone,
    }
  }

  /// Lays the button out as a `diameter` square in the parent and paints it. `id` is global, so
  /// a test can read the placed rectangle back with `Context::read_response`.
  pub fn show(self, ui: &mut Ui, palette: &Palette, id: Id) -> Response {
    let disabled = self.tone == Tone::Disabled;
    let (rect, _) = ui.allocate_exact_size(vec2(self.diameter, self.diameter), Sense::hover());
    let sense = if disabled {
      Sense::hover()
    } else {
      Sense::click()
    };
    let response = ui.interact(rect, id, sense);
    let hover = response.hovered() && !disabled;
    let t = ui
      .ctx()
      .animate_bool_with_time(id.with("hover"), hover, FADE);
    if ui.is_rect_visible(rect) {
      self.paint(ui, palette, rect, t);
    }
    response
  }

  fn paint(&self, ui: &Ui, palette: &Palette, rect: Rect, t: f32) {
    let painter = ui.painter();
    let (fill, glyph) = match self.tone {
      Tone::Primary => (
        mix(palette.accent, Color32::WHITE, 0.1 * t),
        palette.on_accent,
      ),
      Tone::On => (
        mix(Color32::TRANSPARENT, palette.raised_hover, t),
        palette.highlight_text,
      ),
      Tone::Liked => (
        mix(Color32::TRANSPARENT, palette.raised_hover, t),
        palette.highlight,
      ),
      Tone::Plain => (
        mix(Color32::TRANSPARENT, palette.raised_hover, t),
        mix(palette.text_2, palette.text, t),
      ),
      Tone::Disabled => (Color32::TRANSPARENT, palette.text_2.gamma_multiply(0.4)),
    };
    if fill != Color32::TRANSPARENT {
      painter.circle_filled(rect.center(), self.diameter / 2.0, fill);
    }
    let glyph_rect = Rect::from_center_size(rect.center(), vec2(self.glyph, self.glyph));
    self.icon.paint(painter, glyph_rect, glyph);
  }
}
