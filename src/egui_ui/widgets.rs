//! The few small custom widgets the regions share: a horizontal slider and the transport icons.

use super::cache::{Covers, Size};
use super::style;
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, Rect, Response, Sense, Shape, Stroke, Ui};

/// A square cover of `side` points: the texture once it is ready, a flat placeholder while it
/// loads or when there is no cover.
pub fn cover(
  ui: &mut Ui,
  covers: &Covers,
  url: Option<&str>,
  bucket: Size,
  side: f32,
  radius: f32,
) {
  let side = side.max(0.0);
  match url.and_then(|url| covers.get(url, bucket)) {
    Some(texture) => {
      ui.add(
        egui::Image::from_texture(&texture)
          .fit_to_exact_size(vec2(side, side))
          .corner_radius(radius),
      );
    }
    None => {
      let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
      ui.painter().rect_filled(rect, radius, style::FILL);
    }
  }
}

/// What a [`slider`] saw this frame, as a fraction of its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slide {
  Idle,
  /// The knob is being dragged; the fraction changes continuously.
  Dragging(f32),
  /// The knob was let go, or the track was clicked: the final value.
  Released(f32),
}

/// A flat slider with the track and knob of the mockup. `fraction` (0..=1) is drawn unless the
/// user is on it, in which case the pointer's position is.
pub fn slider(ui: &mut Ui, width: f32, fraction: f32) -> Slide {
  let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
  let pointed = ui
    .input(|input| input.pointer.latest_pos())
    .map(|pos| fraction_at(rect, pos.x));
  let slide = match pointed {
    Some(value) if response.drag_stopped() || response.clicked() => Slide::Released(value),
    Some(value) if response.dragged() => Slide::Dragging(value),
    _ => Slide::Idle,
  };
  let shown = match slide {
    Slide::Idle => fraction,
    Slide::Dragging(value) | Slide::Released(value) => value,
  }
  .clamp(0.0, 1.0);
  paint_slider(ui, rect, &response, shown);
  slide
}

/// Where `x` falls along `rect`, from 0 at its left edge to 1 at its right.
pub fn fraction_at(rect: Rect, x: f32) -> f32 {
  if rect.width() <= 0.0 {
    return 0.0;
  }
  ((x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

fn paint_slider(ui: &Ui, rect: Rect, response: &Response, shown: f32) {
  let painter = ui.painter();
  let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 5.0));
  painter.rect_filled(track, 3.0, style::TRACK);
  let filled = Rect::from_min_max(
    track.min,
    pos2(track.left() + track.width() * shown, track.max.y),
  );
  painter.rect_filled(filled, 3.0, style::ACCENT);
  if response.hovered() || response.dragged() {
    painter.circle_filled(pos2(filled.right(), rect.center().y), 6.0, Color32::WHITE);
  }
}

/// A transport glyph, drawn as shapes so it needs no icon font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
  Previous,
  Play,
  Pause,
  Next,
}

/// A round icon button; `primary` fills it with the accent colour.
pub fn glyph_button(ui: &mut Ui, glyph: Glyph, diameter: f32, primary: bool) -> Response {
  let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
  let painter = ui.painter();
  if primary {
    painter.circle_filled(rect.center(), diameter / 2.0, style::ACCENT);
  } else if response.hovered() {
    painter.circle_filled(rect.center(), diameter / 2.0, style::FILL_2);
  }
  let color = match (primary, response.hovered()) {
    (true, _) => style::ON_ACCENT,
    (false, true) => style::TEXT,
    (false, false) => style::TEXT_2,
  };
  paint_glyph(painter, rect.center(), diameter * 0.17, glyph, color);
  response
}

fn paint_glyph(painter: &egui::Painter, c: egui::Pos2, r: f32, glyph: Glyph, color: Color32) {
  let triangle = |tip_right: bool, shift: f32| {
    let (back, tip) = if tip_right {
      (c.x - r + shift, c.x + r + shift)
    } else {
      (c.x + r + shift, c.x - r + shift)
    };
    Shape::convex_polygon(
      vec![pos2(back, c.y - r), pos2(back, c.y + r), pos2(tip, c.y)],
      color,
      Stroke::NONE,
    )
  };
  let bar = |x: f32| {
    Shape::rect_filled(
      Rect::from_center_size(pos2(x, c.y), vec2(r * 0.5, r * 2.0)),
      1.0,
      color,
    )
  };
  match glyph {
    Glyph::Play => {
      painter.add(triangle(true, r * 0.2));
    }
    Glyph::Pause => {
      painter.add(bar(c.x - r * 0.5));
      painter.add(bar(c.x + r * 0.5));
    }
    Glyph::Next => {
      painter.add(triangle(true, -r * 0.3));
      painter.add(bar(c.x + r * 1.0));
    }
    Glyph::Previous => {
      painter.add(triangle(false, r * 0.3));
      painter.add(bar(c.x - r * 1.0));
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_pointer_position_becomes_a_fraction_of_the_slider_clamped_to_its_ends() {
    let rect = Rect::from_min_size(pos2(100.0, 0.0), vec2(200.0, 18.0));
    assert_eq!(fraction_at(rect, 100.0), 0.0);
    assert_eq!(fraction_at(rect, 200.0), 0.5);
    assert_eq!(fraction_at(rect, 300.0), 1.0);
    assert_eq!(fraction_at(rect, 50.0), 0.0);
    assert_eq!(fraction_at(rect, 999.0), 1.0);
  }

  #[test]
  fn a_zero_width_slider_reads_zero() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 18.0));
    assert_eq!(fraction_at(rect, 10.0), 0.0);
  }
}
