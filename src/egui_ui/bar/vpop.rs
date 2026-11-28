//! The volume popup over the speaker button: where the bar has no room for the horizontal volume
//! slider (the mock's 1000 px breakpoint), hovering the speaker opens a small card straight above
//! it with a vertical slider. It stays while the pointer is over the speaker or the card (and in
//! the gap between them), lingers a moment after the pointer leaves so the way from one to the
//! other does not close it, and closes after that. The wheel over either changes the volume one
//! notch at a time; clicking the speaker still mutes. It is the same [`Volume`] and the same
//! mapped level as the horizontal slider.

use super::logic::Volume;
use super::volume_slider_in;
use crate::egui_ui::link::Command;
use crate::egui_ui::style::Palette;
use eframe::egui::epaint::Shadow;
use eframe::egui::{self, pos2, Align2, Area, Frame, Id, Order, Rect, Response, Stroke, Ui};
use std::time::{Duration, Instant};

/// How long the card stays after the pointer left the speaker and the card.
pub const GRACE: Duration = Duration::from_millis(250);
/// The slider's length.
const LENGTH: f32 = 100.0;
const PAD: f32 = 12.0;
/// The gap between the speaker's top and the card's bottom.
const GAP: f32 = 6.0;

/// What the popup remembers between frames.
#[derive(Debug, Default)]
pub struct VPop {
  open: bool,
  /// When the pointer was last seen outside while open.
  left: Option<Instant>,
  /// Where the card was drawn last frame: the pointer is "over" it by that.
  card: Option<Rect>,
  /// The slider is held, so the pointer may leave without closing.
  dragging: bool,
}

impl VPop {
  pub fn is_open(&self) -> bool {
    self.open
  }
}

/// Whether the popup is open after this frame, and since when the pointer has been outside.
/// `inside`: the pointer is over the speaker, the card or the gap between (or the slider is
/// held). Open while inside; once outside it stays for `grace` and then closes; a closed popup
/// opens only from inside.
pub fn stay_open(
  inside: bool,
  was_open: bool,
  left: Option<Instant>,
  now: Instant,
  grace: Duration,
) -> (bool, Option<Instant>) {
  if inside {
    return (true, None);
  }
  if !was_open {
    return (false, None);
  }
  let left = left.unwrap_or(now);
  (now.saturating_duration_since(left) < grace, Some(left))
}

/// Draws the card for the speaker `icon` when it is open, and decides whether it stays open.
/// The wheel over the speaker or the card changes the volume.
#[allow(clippy::too_many_arguments)]
pub fn show(
  ui: &mut Ui,
  pop: &mut VPop,
  icon: &Response,
  volume: &mut Volume,
  level: u8,
  palette: &Palette,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let pointer = ui.input(|input| input.pointer.latest_pos());
  let reach = pop.card.map_or(icon.rect, |card| card.union(icon.rect));
  let inside = if pop.open {
    pointer.is_some_and(|at| reach.contains(at)) || pop.dragging
  } else {
    icon.hovered()
  };
  let (open, left) = stay_open(inside, pop.open, pop.left, now, GRACE);
  pop.left = left;
  if !open {
    pop.open = false;
    pop.card = None;
    pop.dragging = false;
    return;
  }
  pop.open = true;
  if let Some(left) = left {
    // Idle with the pointer away: one wake-up to close it, no frames in between.
    let end = left + GRACE;
    ui.ctx()
      .request_repaint_after(end.saturating_duration_since(now) + Duration::from_millis(5));
  }
  let frame = Frame::new()
    .fill(palette.popup)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(10.0)
    .inner_margin(PAD)
    .shadow(Shadow {
      offset: [0, 12],
      blur: 30,
      spread: 0,
      color: egui::Color32::from_black_alpha(160),
    });
  let mut dragging = false;
  let mut on_slider = false;
  let area = Area::new(Id::unique("bar-volume-popup"))
    .order(Order::Foreground)
    .pivot(Align2::CENTER_BOTTOM)
    .fixed_pos(pos2(icon.rect.center().x, icon.rect.top() - GAP))
    .show(ui.ctx(), |ui| {
      frame.show(ui, |ui| {
        let slider = volume_slider_in(
          ui,
          volume,
          level,
          (LENGTH, true),
          palette,
          Id::unique("bar-volume-vertical"),
          now,
          commands,
        );
        dragging = slider.dragged();
        on_slider = slider.hovered();
      })
    });
  pop.dragging = dragging;
  pop.card = Some(area.response.rect);
  // The wheel over the speaker or the rest of the card: the slider handles it over itself.
  let over = pointer.is_some_and(|at| icon.rect.contains(at) || area.response.rect.contains(at));
  if over && !on_slider {
    if let Some(next) = super::wheel_volume(ui, volume, level, now) {
      commands.push(Command::act(crate::core::action::Action::SetVolume(next)));
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_card_opens_from_the_speaker_stays_a_moment_after_the_pointer_leaves_and_then_closes() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    // Closed, pointer elsewhere: nothing.
    assert_eq!(stay_open(false, false, None, t0, GRACE), (false, None));
    // Over the speaker: open.
    assert_eq!(stay_open(true, false, None, t0, GRACE), (true, None));
    // Left at 100 ms: still open, remembering when.
    let (open, left) = stay_open(false, true, None, ms(100), GRACE);
    assert!(open);
    assert_eq!(left, Some(ms(100)));
    // 200 ms later (inside the grace): open; at the end of it: closed.
    assert!(stay_open(false, true, left, ms(300), GRACE).0);
    assert!(!stay_open(false, true, left, ms(350), GRACE).0);
    // Back over the card inside the grace: open and the clock is forgotten.
    assert_eq!(stay_open(true, true, left, ms(200), GRACE), (true, None));
  }

  #[test]
  fn a_closed_card_does_not_open_from_a_pointer_that_is_merely_near() {
    let now = Instant::now();
    assert_eq!(
      stay_open(false, false, Some(now), now, GRACE),
      (false, None)
    );
  }
}
