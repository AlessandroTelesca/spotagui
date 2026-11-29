//! Who a wheel scroll belongs to. egui smooths a wheel notch over several frames: the notch goes
//! into a pool that drains into `InputState::smooth_scroll_delta`, and whichever scroll area the
//! pointer is over at that moment takes what is released. So a notch given in one list and
//! followed by a move of the pointer to another list kept scrolling the *other* one with the
//! leftover (owner report, round 4).
//!
//! The window now remembers where a wheel event arrived: its *region* (the left column, the
//! content area, a popup layer). The pool belongs to that region; while the pointer is over
//! another one the released delta is dropped, never handed on. A new wheel event starts a new
//! scroll with the region it arrives in. The pool is egui's private state, so it cannot be
//! emptied: it just drains into nothing.
//!
//! Why drop and not follow the original area: the area is not under the pointer, and a scroll
//! that moves something the user is not looking at is worse than a scroll that stops early.

use eframe::egui::{Context, Event, Vec2};

/// Where a scroll started or where the pointer is now.
pub type Region = u8;

/// The left column (the Playlists / Queue / History lists).
const COLUMN: Region = 0;
/// The content area (the pages).
const CONTENT: Region = 1;
/// Any layer above the panels (a menu, the Preferences modal).
const OVER: Region = 2;

/// The region of a point `x` points from the window's left edge when the left column is
/// `left_edge` wide (0 in the small layout, whose screens never show both at once), and whether
/// the point is over a layer above the panels.
pub fn region_of(x: f32, left_edge: f32, over_panels: bool) -> Region {
  if over_panels {
    OVER
  } else if x < left_edge {
    COLUMN
  } else {
    CONTENT
  }
}

/// Remembers the region the running scroll belongs to, and whether it has been refused once
/// (then it stays refused until a new wheel event or the end of the scroll).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
  owner: Option<Region>,
  dead: bool,
}

impl Gate {
  /// Decides one frame. `fresh` is a wheel event arriving this frame, `scrolling` that egui is
  /// still releasing a scroll, `region` where the pointer is (None: outside the window). Returns
  /// whether the released delta may reach the scroll areas this frame.
  pub fn allow(&mut self, fresh: bool, scrolling: bool, region: Option<Region>) -> bool {
    if !scrolling && !fresh {
      *self = Self::default();
      return true;
    }
    if fresh {
      *self = Self {
        owner: region,
        dead: false,
      };
      return true;
    }
    if self.owner.is_none() {
      self.owner = region;
      return true;
    }
    if self.dead {
      return false;
    }
    if self.owner == region {
      return true;
    }
    self.dead = true;
    false
  }
}

/// Once per frame, before anything draws: drops the delta egui released when it belongs to
/// another region than the pointer is in. `left_edge` is the left column's width (0 when the
/// layout has none).
pub fn gate(ctx: &Context, state: &mut Gate, left_edge: f32) {
  let (fresh, scrolling, pointer) = ctx.input(|input| {
    let fresh = input
      .raw
      .events
      .iter()
      .any(|event| matches!(event, Event::MouseWheel { .. }));
    (fresh, input.is_scrolling(), input.pointer.hover_pos())
  });
  let region = pointer.map(|at| {
    let over_panels = ctx
      .layer_id_at(at)
      .is_some_and(|layer| layer.order != eframe::egui::Order::Background);
    region_of(at.x, left_edge, over_panels)
  });
  if !state.allow(fresh, scrolling, region) {
    ctx.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_scroll_belongs_to_the_region_it_started_in() {
    let mut gate = Gate::default();
    // A notch arrives over the column.
    assert!(gate.allow(true, true, Some(COLUMN)));
    // The leftover keeps going while the pointer stays.
    assert!(gate.allow(false, true, Some(COLUMN)));
    // The pointer moves to the content area: the leftover is dropped, not applied there.
    assert!(!gate.allow(false, true, Some(CONTENT)));
    assert!(!gate.allow(false, true, Some(CONTENT)));
    // Back in the original region it stays dead.
    assert!(!gate.allow(false, true, Some(COLUMN)));
  }

  #[test]
  fn a_refused_scroll_stays_refused_until_a_fresh_notch() {
    let mut gate = Gate::default();
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(!gate.allow(false, true, Some(CONTENT)));
    assert!(!gate.allow(false, true, Some(COLUMN)));
    assert!(!gate.allow(false, true, Some(COLUMN)));
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(gate.allow(false, true, Some(COLUMN)));
  }

  #[test]
  fn the_next_scroll_starts_clean_after_the_old_one_ended() {
    let mut gate = Gate::default();
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(!gate.allow(false, true, Some(CONTENT)));
    assert!(gate.allow(false, false, Some(COLUMN)));
    assert_eq!(gate, Gate::default());
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(gate.allow(false, true, Some(COLUMN)));
  }

  #[test]
  fn leaving_the_window_and_coming_back_does_not_resume_the_scroll() {
    let mut gate = Gate::default();
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(!gate.allow(false, true, None));
    assert!(!gate.allow(false, true, Some(COLUMN)));
  }

  #[test]
  fn a_new_notch_starts_a_new_scroll_in_the_region_it_arrives_in() {
    let mut gate = Gate::default();
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(!gate.allow(false, true, Some(CONTENT)));
    assert!(gate.allow(true, true, Some(CONTENT)));
    assert!(gate.allow(false, true, Some(CONTENT)));
    assert!(!gate.allow(false, true, Some(COLUMN)));
  }

  #[test]
  fn an_idle_frame_forgets_the_owner() {
    let mut gate = Gate::default();
    assert!(gate.allow(true, true, Some(COLUMN)));
    assert!(gate.allow(false, false, Some(CONTENT)));
    assert_eq!(gate, Gate::default());
    // The next leftover (no event seen) adopts whatever the pointer is over.
    assert!(gate.allow(false, true, Some(CONTENT)));
  }

  #[test]
  fn regions_split_at_the_columns_edge_and_a_layer_above_is_its_own() {
    assert_eq!(region_of(100.0, 280.0, false), COLUMN);
    assert_eq!(region_of(300.0, 280.0, false), CONTENT);
    assert_eq!(
      region_of(10.0, 0.0, false),
      CONTENT,
      "no column in the small layout"
    );
    assert_eq!(region_of(100.0, 280.0, true), OVER);
  }
}
