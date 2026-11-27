//! Which of the window's two layouts is on: the normal one (left column, content area, bottom
//! bar) or the small "MP3 player" one (one column: cover, title, progress, transport, volume).
//! The mock switches on the window's own size with a gap between entering and leaving, so
//! dragging an edge across a threshold does not flicker.

use eframe::egui::Vec2;

/// The small layout starts below this width or below [`SMALL_BELOW_HEIGHT`].
pub const SMALL_BELOW_WIDTH: f32 = 680.0;
pub const SMALL_BELOW_HEIGHT: f32 = 440.0;
/// It ends only at this width and this height (the same 24 points above the entering ones).
pub const NORMAL_FROM_WIDTH: f32 = 704.0;
pub const NORMAL_FROM_HEIGHT: f32 = 464.0;
/// The smallest window the small layout is built for.
pub const MIN_WINDOW: [f32; 2] = [320.0, 400.0];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Form {
  #[default]
  Normal,
  Small,
}

impl Form {
  pub fn is_small(self) -> bool {
    self == Form::Small
  }
}

/// The layout for a window `width` by `height` that shows `current` now. Between the entering
/// and the leaving sizes the layout stays what it is.
pub fn next(current: Form, width: f32, height: f32) -> Form {
  match current {
    Form::Normal if width < SMALL_BELOW_WIDTH || height < SMALL_BELOW_HEIGHT => Form::Small,
    Form::Small if width >= NORMAL_FROM_WIDTH && height >= NORMAL_FROM_HEIGHT => Form::Normal,
    kept => kept,
  }
}

/// [`next`] for a size as egui reports it.
pub fn next_for(current: Form, size: Vec2) -> Form {
  next(current, size.x, size.y)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn below_the_width_threshold_the_normal_layout_becomes_small() {
    assert_eq!(next(Form::Normal, 679.9, 700.0), Form::Small);
    assert_eq!(next(Form::Normal, 360.0, 700.0), Form::Small);
  }

  #[test]
  fn below_the_height_threshold_alone_the_normal_layout_becomes_small() {
    assert_eq!(next(Form::Normal, 1200.0, 439.9), Form::Small);
  }

  #[test]
  fn at_the_entering_sizes_exactly_the_normal_layout_stays() {
    assert_eq!(next(Form::Normal, 680.0, 440.0), Form::Normal);
  }

  #[test]
  fn between_the_thresholds_either_layout_stays_what_it_is() {
    for width in [680.0, 690.0, 703.9] {
      assert_eq!(next(Form::Normal, width, 700.0), Form::Normal);
      assert_eq!(next(Form::Small, width, 700.0), Form::Small);
    }
    for height in [440.0, 450.0, 463.9] {
      assert_eq!(next(Form::Normal, 1200.0, height), Form::Normal);
      assert_eq!(next(Form::Small, 1200.0, height), Form::Small);
    }
  }

  #[test]
  fn the_small_layout_ends_at_704_wide_and_464_high_exactly() {
    assert_eq!(next(Form::Small, 704.0, 464.0), Form::Normal);
    assert_eq!(next(Form::Small, 703.9, 464.0), Form::Small);
    assert_eq!(next(Form::Small, 704.0, 463.9), Form::Small);
    assert_eq!(next(Form::Small, 1600.0, 900.0), Form::Normal);
  }

  #[test]
  fn each_axis_alone_keeps_the_small_layout_until_the_other_is_back_too() {
    assert_eq!(next(Form::Small, 1200.0, 300.0), Form::Small);
    assert_eq!(next(Form::Small, 400.0, 900.0), Form::Small);
  }

  #[test]
  fn the_smallest_window_is_small() {
    assert_eq!(
      next(Form::Normal, MIN_WINDOW[0], MIN_WINDOW[1]),
      Form::Small
    );
  }
}
