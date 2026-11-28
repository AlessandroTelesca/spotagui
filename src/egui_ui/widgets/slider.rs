//! The flat slider of the mock: a 5 point track with an accent fill and a 12 point knob. The
//! layout box is only as tall as the track; the pointer can grab it 6 points above and below.

use super::button::FADE;
use crate::egui_ui::style::Palette;
use eframe::egui::{pos2, vec2, Id, Rect, Response, Sense, Ui};

/// The track's thickness.
pub const TRACK_HEIGHT: f32 = 5.0;
const KNOB: f32 = 12.0;
/// How far above and below the track the pointer still grabs it.
const GRAB: f32 = 6.0;

/// What a [`slider`] saw this frame, as a fraction of its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slide {
  Idle,
  /// The knob is being dragged; the fraction changes continuously.
  Dragging(f32),
  /// The knob was let go, or the track was clicked: the final value.
  Released(f32),
}

pub struct SliderOut {
  pub slide: Slide,
  pub response: Response,
}

pub struct Slider {
  /// The track's length: its width, or its height when `vertical`.
  pub width: f32,
  /// A vertical track: 0 at the bottom, 1 at the top.
  pub vertical: bool,
  /// 0 to 1, drawn unless the pointer is on the slider.
  pub fraction: f32,
  /// False draws an empty, dead track (nothing to seek in).
  pub enabled: bool,
  /// The volume knob is always there, the seek knob only under the pointer.
  pub knob_always: bool,
}

impl Slider {
  pub fn show(self, ui: &mut Ui, palette: &Palette, id: Id) -> SliderOut {
    let size = if self.vertical {
      vec2(TRACK_HEIGHT, self.width)
    } else {
      vec2(self.width, TRACK_HEIGHT)
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let sense = if self.enabled {
      Sense::click_and_drag()
    } else {
      Sense::hover()
    };
    let grab = if self.vertical {
      vec2(GRAB, 0.0)
    } else {
      vec2(0.0, GRAB)
    };
    let response = ui.interact(rect.expand2(grab), id, sense);
    let vertical = self.vertical;
    let pointed = ui.input(|input| input.pointer.latest_pos()).map(|pos| {
      if vertical {
        fraction_up(rect, pos.y)
      } else {
        fraction_at(rect, pos.x)
      }
    });
    let slide = match pointed {
      Some(value) if response.drag_stopped() || response.clicked() => Slide::Released(value),
      Some(value) if response.dragged() => Slide::Dragging(value),
      _ => Slide::Idle,
    };
    let shown = match slide {
      Slide::Idle => self.fraction,
      Slide::Dragging(value) | Slide::Released(value) => value,
    }
    .clamp(0.0, 1.0);
    let active = self.enabled && (response.hovered() || response.dragged());
    let knob = ui
      .ctx()
      .animate_bool_with_time(id.with("knob"), active, FADE);
    if ui.is_rect_visible(rect) {
      let painter = ui.painter();
      let radius = TRACK_HEIGHT / 2.0;
      let track = if self.enabled {
        palette.track
      } else {
        palette.track.gamma_multiply(0.6)
      };
      painter.rect_filled(rect, radius, track);
      let edge = rect.left() + rect.width() * shown;
      let top = rect.bottom() - rect.height() * shown;
      if self.enabled && shown > 0.0 {
        let filled = if self.vertical {
          Rect::from_min_max(pos2(rect.min.x, top), rect.max)
        } else {
          Rect::from_min_max(rect.min, pos2(edge, rect.max.y))
        };
        painter.rect_filled(filled, radius, palette.accent);
      }
      let visible = if self.knob_always { 1.0 } else { knob };
      if self.enabled && visible > 0.0 {
        let centre = if self.vertical {
          pos2(rect.center().x, top)
        } else {
          pos2(edge, rect.center().y)
        };
        painter.circle_filled(centre, KNOB / 2.0, palette.knob.gamma_multiply(visible));
      }
    }
    SliderOut { slide, response }
  }
}

/// Where `x` falls along `rect`, from 0 at its left edge to 1 at its right.
pub fn fraction_at(rect: Rect, x: f32) -> f32 {
  if rect.width() <= 0.0 {
    return 0.0;
  }
  ((x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

/// Where `y` falls along the vertical `rect`, from 0 at its bottom edge to 1 at its top one.
pub fn fraction_up(rect: Rect, y: f32) -> f32 {
  if rect.height() <= 0.0 {
    return 0.0;
  }
  ((rect.bottom() - y) / rect.height()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_vertical_slider_reads_one_at_its_top_and_zero_at_its_bottom() {
    let rect = Rect::from_min_size(pos2(0.0, 100.0), vec2(5.0, 100.0));
    assert_eq!(fraction_up(rect, 100.0), 1.0);
    assert_eq!(fraction_up(rect, 150.0), 0.5);
    assert_eq!(fraction_up(rect, 200.0), 0.0);
    assert_eq!(fraction_up(rect, 0.0), 1.0);
    assert_eq!(fraction_up(rect, 999.0), 0.0);
  }

  #[test]
  fn a_pointer_position_becomes_a_fraction_of_the_slider_clamped_to_its_ends() {
    let rect = Rect::from_min_size(pos2(100.0, 0.0), vec2(200.0, 5.0));
    assert_eq!(fraction_at(rect, 100.0), 0.0);
    assert_eq!(fraction_at(rect, 200.0), 0.5);
    assert_eq!(fraction_at(rect, 300.0), 1.0);
    assert_eq!(fraction_at(rect, 50.0), 0.0);
    assert_eq!(fraction_at(rect, 999.0), 1.0);
  }

  #[test]
  fn a_zero_width_slider_reads_zero() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 5.0));
    assert_eq!(fraction_at(rect, 10.0), 0.0);
  }
}
