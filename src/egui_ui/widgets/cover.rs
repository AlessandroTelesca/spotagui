//! A square cover: the texture once it is ready, a flat placeholder while it loads.

use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::style::Palette;
use eframe::egui::epaint::Shadow;
use eframe::egui::{self, vec2, Color32, Rect, Sense, Ui};

/// A cover of `side` points with rounded corners; `lifted` adds the big cover's drop shadow.
/// Call it every frame the cover is visible: `Covers::get` repaints when the picture arrives.
#[allow(clippy::too_many_arguments)]
pub fn cover(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  url: Option<&str>,
  bucket: Size,
  side: f32,
  radius: f32,
  lifted: bool,
) -> Rect {
  let side = side.max(0.0);
  let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
  if !ui.is_rect_visible(rect) {
    return rect;
  }
  if lifted {
    let shadow = Shadow {
      offset: [0, 14],
      blur: 40,
      spread: 0,
      color: Color32::from_black_alpha(150),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
  }
  paint(ui, palette, covers, url, bucket, rect, radius);
  rect
}

/// The cover (or the flat placeholder) painted into `rect`, which the caller has placed.
pub fn paint(
  ui: &Ui,
  palette: &Palette,
  covers: &Covers,
  url: Option<&str>,
  bucket: Size,
  rect: Rect,
  radius: f32,
) {
  match url.and_then(|url| covers.get(url, bucket)) {
    Some(texture) => {
      egui::Image::from_texture(&texture)
        .fit_to_exact_size(rect.size())
        .corner_radius(radius)
        .paint_at(ui, rect);
    }
    None => {
      ui.painter().rect_filled(rect, radius, palette.raised);
    }
  }
}
