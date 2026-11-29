//! The bar's decisions, as plain functions and small state machines over scalars: what time to
//! show, when a seek or a volume change is sent, what a mute does. No `egui` in here.

use crate::egui_ui::volume::{self, user_volume};
use crate::egui_ui::widgets::Slide;
use std::time::{Duration, Instant};

/// How long a value the user just set is shown before the engine's value takes over again.
pub const HOLD: Duration = Duration::from_millis(1500);
/// Volume changes go out at most this often while the knob is dragged.
pub const VOLUME_EVERY: Duration = Duration::from_millis(80);
/// A scroll step over the volume slider.
pub const VOLUME_STEP: i32 = 5;
/// The engine's position counts as having reached a seek target within this many milliseconds.
const SEEK_NEAR_MS: u64 = 800;
/// Points of pixel-precise wheel movement (a touchpad) that make one step. A mouse wheel's
/// notch is reported in lines and is one step by itself.
const SCROLL_NOTCH: f32 = 50.0;
/// The volume restored by un-muting when nothing was remembered.
const DEFAULT_VOLUME: u8 = 50;

/// A value the user just set, kept on screen until the engine confirms it or the hold ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Held<T> {
  pub value: T,
  pub until: Instant,
}

impl<T: Copy> Held<T> {
  pub fn new(value: T, now: Instant) -> Self {
    Held {
      value,
      until: now + HOLD,
    }
  }

  /// The value to draw: the held one while it is fresh and `confirmed` says the engine has not
  /// caught up with it, else the engine's.
  pub fn shown(
    held: Option<Held<T>>,
    actual: T,
    now: Instant,
    confirmed: impl Fn(T, T) -> bool,
  ) -> T {
    match held {
      Some(held) if now < held.until && !confirmed(held.value, actual) => held.value,
      _ => actual,
    }
  }

  /// When the window must look again to let go of this value, if it is still held.
  pub fn expires_in(held: Option<Held<T>>, now: Instant) -> Option<Duration> {
    held
      .filter(|held| now < held.until)
      .map(|held| held.until - now)
  }
}

/// `m:ss`, or `h:mm:ss` from an hour on.
pub fn clock(ms: u64) -> String {
  let seconds = ms / 1000;
  let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
  if hours > 0 {
    format!("{hours}:{minutes:02}:{seconds:02}")
  } else {
    format!("{minutes}:{seconds:02}")
  }
}

/// The time left, the way the mock's `#tRem` shows it: a leading `-`, the seconds rounded to the
/// nearest one, then the same shape as [`clock`] (`-1:21`, `-1:00:05` from an hour on).
pub fn remaining_clock(duration_ms: u64, position_ms: u64) -> String {
  let left = duration_ms.saturating_sub(position_ms);
  format!("-{}", clock((left + 500) / 1000 * 1000))
}

/// The position a click at `fraction` of the scrubber seeks to; none while the length is unknown.
pub fn seek_target(fraction: f32, duration_ms: u64) -> Option<u32> {
  (duration_ms > 0).then(|| {
    let ms = f64::from(fraction.clamp(0.0, 1.0)) * duration_ms as f64;
    ms.min(f64::from(u32::MAX)) as u32
  })
}

/// The scrubber's memory between frames.
#[derive(Debug, Default)]
pub struct Seek {
  held: Option<Held<u64>>,
}

impl Seek {
  /// The playhead to draw before the slider has been asked: the target of a seek that has not
  /// been confirmed yet, else the engine's position.
  pub fn shown(&self, actual_ms: u64, now: Instant) -> u64 {
    Held::shown(self.held, actual_ms, now, |target, actual| {
      target.abs_diff(actual) <= SEEK_NEAR_MS
    })
  }

  /// What the slider saw this frame: the playhead to show and the seek to send. Dragging only
  /// shows the position under the pointer; letting go sends exactly one seek and holds it.
  pub fn step(
    &mut self,
    slide: Slide,
    actual_ms: u64,
    duration_ms: u64,
    now: Instant,
  ) -> (u64, Option<u32>) {
    if self.held.is_some_and(|held| now >= held.until) {
      self.held = None;
    }
    match slide {
      Slide::Idle => (self.shown(actual_ms, now), None),
      Slide::Dragging(fraction) => (
        seek_target(fraction, duration_ms).map_or(actual_ms, u64::from),
        None,
      ),
      Slide::Released(fraction) => match seek_target(fraction, duration_ms) {
        Some(ms) => {
          self.held = Some(Held::new(u64::from(ms), now));
          (u64::from(ms), Some(ms))
        }
        None => (actual_ms, None),
      },
    }
  }

  pub fn expires_in(&self, now: Instant) -> Option<Duration> {
    Held::expires_in(self.held, now)
  }
}

/// The volume's memory between frames: what is shown until the engine echoes it, when the last
/// change was sent, and the level a mute will restore.
#[derive(Debug, Default)]
pub struct Volume {
  held: Option<Held<u8>>,
  sent: Option<(u8, Instant)>,
  saved: Option<u8>,
  scroll: f32,
}

impl Volume {
  /// The level to draw before the slider has been asked: what the user chose until the engine
  /// echoes it, else the engine's volume as the user's own scale shows it ([`user_volume`]).
  pub fn shown(&self, actual: u8, now: Instant) -> u8 {
    match (self.held, volume::slider()) {
      // Soloist: the runtime's remembered slider, never one read off a (possibly stale) echo.
      (Some(held), _) if now < held.until => held.value,
      (_, Some(slider)) => slider,
      _ => self.shown_with(actual, volume::cap(), now),
    }
  }

  /// [`Volume::shown`] under the maximum volume `cap`.
  pub fn shown_with(&self, actual: u8, cap: u8, now: Instant) -> u8 {
    match self.held {
      // Held while fresh, echoed or not: reading the echo back through the cap would move the
      // knob by a rounding step (37 sent, 15 echoed, 38 read back).
      Some(held) if now < held.until => held.value,
      _ => user_volume(actual, cap),
    }
  }

  /// A level the user chose (the slider, the wheel, the mute button): the one to send now, if
  /// any. While dragging a change goes out at most every [`VOLUME_EVERY`]; the last one always
  /// goes out on release.
  pub fn choose(&mut self, target: u8, now: Instant, released: bool) -> Option<u8> {
    let target = target.min(100);
    self.held = Some(Held::new(target, now));
    let due = match self.sent {
      None => true,
      Some((sent, _)) if sent == target => false,
      Some((_, at)) => released || now.duration_since(at) >= VOLUME_EVERY,
    };
    due.then(|| {
      self.sent = Some((target, now));
      target
    })
  }

  /// The speaker button: mute (remembering the level) or restore it.
  pub fn toggle_mute(&mut self, current: u8, now: Instant) -> Option<u8> {
    if current > 0 {
      self.saved = Some(current);
      self.choose(0, now, true)
    } else {
      let restore = self
        .saved
        .take()
        .filter(|level| *level > 0)
        .unwrap_or(DEFAULT_VOLUME);
      self.choose(restore, now, true)
    }
  }

  /// A wheel step (positive scrolls up) on the level `current`.
  pub fn wheel(&mut self, current: u8, steps: i32, now: Instant) -> Option<u8> {
    let target = (i32::from(current) + steps * VOLUME_STEP).clamp(0, 100) as u8;
    (target != current)
      .then(|| self.choose(target, now, true))
      .flatten()
  }

  /// One wheel event over the slider (positive is up). A mouse wheel's notch (`line`) is one
  /// step at once, in either direction, from the very first one; pixel movement (a touchpad)
  /// adds up to a step per [`SCROLL_NOTCH`] points and starts over when the direction turns.
  pub fn wheel_event(&mut self, current: u8, line: bool, delta: f32, now: Instant) -> Option<u8> {
    if delta == 0.0 || !delta.is_finite() {
      return None;
    }
    let steps = if line {
      self.scroll = 0.0;
      delta.signum() as i32 * (delta.abs().round().max(1.0) as i32)
    } else {
      if self.scroll != 0.0 && self.scroll.signum() != delta.signum() {
        self.scroll = 0.0;
      }
      self.scroll += delta / SCROLL_NOTCH;
      let steps = self.scroll.trunc();
      self.scroll -= steps;
      steps as i32
    };
    (steps != 0)
      .then(|| self.wheel(current, steps, now))
      .flatten()
  }

  pub fn expires_in(&self, now: Instant) -> Option<Duration> {
    Held::expires_in(self.held, now)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_clock_shows_minutes_and_seconds_and_hours_when_needed() {
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(61_999), "1:01");
    assert_eq!(clock(599_000), "9:59");
    assert_eq!(clock(3_600_000 + 5_000), "1:00:05");
  }

  #[test]
  fn the_time_left_has_a_leading_minus_rounds_to_a_second_and_never_goes_below_zero() {
    assert_eq!(remaining_clock(200_000, 0), "-3:20");
    assert_eq!(remaining_clock(200_000, 118_600), "-1:21");
    assert_eq!(remaining_clock(200_000, 200_000), "-0:00");
    assert_eq!(remaining_clock(200_000, 250_000), "-0:00");
    assert_eq!(remaining_clock(3_600_000 + 5_000, 0), "-1:00:05");
    assert_eq!(remaining_clock(3_600_000 + 5_000, 5_000), "-1:00:00");
  }

  #[test]
  fn a_click_on_the_scrubber_seeks_to_that_fraction_of_the_track() {
    assert_eq!(seek_target(0.5, 200_000), Some(100_000));
    assert_eq!(seek_target(1.5, 200_000), Some(200_000));
    assert_eq!(seek_target(0.0, 200_000), Some(0));
    assert_eq!(seek_target(0.5, 0), None);
  }

  #[test]
  fn dragging_the_scrubber_sends_nothing_and_letting_go_sends_exactly_one_seek() {
    let now = Instant::now();
    let mut seek = Seek::default();
    let mut sent = Vec::new();
    for fraction in [0.2, 0.4, 0.6] {
      let (shown, command) = seek.step(Slide::Dragging(fraction), 10_000, 200_000, now);
      assert_eq!(shown, (fraction * 200_000.0) as u64);
      sent.extend(command);
    }
    assert!(sent.is_empty());
    let (shown, command) = seek.step(Slide::Released(0.6), 10_000, 200_000, now);
    sent.extend(command);
    assert_eq!((shown, sent.as_slice()), (120_000, &[120_000][..]));
    // The frames after: still the target, no more commands.
    for ms in [0, 100, 1000] {
      let later = now + Duration::from_millis(ms);
      assert_eq!(
        seek.step(Slide::Idle, 10_000, 200_000, later),
        (120_000, None)
      );
    }
  }

  #[test]
  fn the_seek_target_is_held_until_the_engine_reaches_it_or_a_second_and_a_half_pass() {
    let now = Instant::now();
    let mut seek = Seek::default();
    seek.step(Slide::Released(0.5), 10_000, 200_000, now);
    assert_eq!(
      seek.shown(10_000, now + Duration::from_millis(1499)),
      100_000
    );
    assert_eq!(seek.shown(99_500, now + Duration::from_millis(100)), 99_500);
    assert_eq!(seek.shown(10_000, now + HOLD), 10_000);
    assert_eq!(seek.expires_in(now), Some(HOLD));
    assert_eq!(seek.expires_in(now + HOLD), None);
  }

  #[test]
  fn a_release_without_a_known_length_sends_nothing() {
    let mut seek = Seek::default();
    let (shown, command) = seek.step(Slide::Released(0.5), 7_000, 0, Instant::now());
    assert_eq!((shown, command), (7_000, None));
  }

  #[test]
  fn volume_changes_while_dragging_go_out_at_most_every_eighty_milliseconds() {
    let start = Instant::now();
    let mut volume = Volume::default();
    let mut sent = Vec::new();
    // A drag over one second at 200 Hz, one percent per frame.
    for frame in 0..200u64 {
      let now = start + Duration::from_millis(frame * 5);
      sent.extend(volume.choose(10 + frame as u8 / 4, now, false));
    }
    assert!(sent.len() >= 12 && sent.len() <= 14, "sent {}", sent.len());
    // Letting go sends the final value at once, even inside the window.
    let now = start + Duration::from_millis(1001);
    let last = volume.choose(77, now, true);
    assert_eq!(last, Some(77));
    // The same value again is not sent twice.
    assert_eq!(
      volume.choose(77, now + Duration::from_millis(500), true),
      None
    );
  }

  #[test]
  fn mute_remembers_the_level_and_the_next_press_restores_it() {
    let now = Instant::now();
    let mut volume = Volume::default();
    assert_eq!(volume.toggle_mute(64, now), Some(0));
    assert_eq!(
      volume.toggle_mute(0, now + Duration::from_secs(1)),
      Some(64)
    );
    // Nothing remembered (muted at start): a default level.
    let mut fresh = Volume::default();
    assert_eq!(fresh.toggle_mute(0, now), Some(DEFAULT_VOLUME));
  }

  #[test]
  fn the_wheel_moves_the_volume_by_five_and_stops_at_the_ends() {
    let now = Instant::now();
    let mut volume = Volume::default();
    assert_eq!(volume.wheel(50, 1, now), Some(55));
    assert_eq!(volume.wheel(98, 1, now), Some(100));
    assert_eq!(volume.wheel(100, 1, now), None);
    assert_eq!(volume.wheel(3, -1, now), Some(0));
    assert_eq!(volume.wheel(0, -1, now), None);
  }

  #[test]
  fn small_pixel_wheel_movements_add_up_to_a_step_and_start_over_when_the_direction_turns() {
    let now = Instant::now();
    let mut volume = Volume::default();
    assert_eq!(volume.wheel_event(50, false, 20.0, now), None);
    assert_eq!(volume.wheel_event(50, false, 20.0, now), None);
    assert_eq!(volume.wheel_event(50, false, 20.0, now), Some(55));
    assert_eq!(volume.wheel_event(55, false, -60.0, now), Some(50));
    // 40 up then 40 down: the turn drops what was gathered, so neither side makes a step.
    assert_eq!(volume.wheel_event(50, false, 40.0, now), None);
    assert_eq!(volume.wheel_event(50, false, -40.0, now), None);
  }

  #[test]
  fn every_line_notch_is_one_step_at_once_in_either_direction() {
    let now = Instant::now();
    let mut volume = Volume::default();
    let mut level = 50;
    let mut seen = Vec::new();
    for notch in [1.0, 1.0, -1.0, -1.0] {
      if let Some(next) = volume.wheel_event(level, true, notch, now) {
        level = next;
        seen.push(next);
      }
    }
    assert_eq!(seen, vec![55, 60, 55, 50]);
  }

  #[test]
  fn the_slider_shows_the_users_scale_and_holds_a_chosen_value_until_the_engine_agrees() {
    let now = Instant::now();
    let mut volume = Volume::default();
    assert_eq!(volume.shown_with(20, 40, now), 50);
    volume.choose(37, now, true);
    // The engine got 15 (37 % of 40): that is the echo, so no flicker to 38.
    assert_eq!(volume.shown_with(15, 40, now), 37);
    assert_eq!(volume.shown_with(30, 40, now), 37);
    assert_eq!(volume.shown_with(30, 40, now + HOLD), 75);
  }

  #[test]
  fn a_chosen_volume_is_shown_until_the_engine_echoes_it() {
    let now = Instant::now();
    let mut volume = Volume::default();
    volume.choose(30, now, true);
    assert_eq!(volume.shown(80, now), 30);
    assert_eq!(volume.shown(30, now), 30);
    assert_eq!(volume.shown(80, now + HOLD), 80);
  }
}
