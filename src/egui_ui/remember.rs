//! What the window remembers between launches: its size and its page. The rules are plain data
//! here (when a value is worth writing, which size counts, what the first window is), so they are
//! tested without a window; `mod.rs` feeds them each frame and writes through the settings handle.

use super::layout::MIN_WINDOW;
use std::time::{Duration, Instant};

/// Today's default window.
pub const DEFAULT_SIZE: [f32; 2] = [1200.0, 750.0];
/// A stored size above this is a damaged value, not a window.
const MAX_SIZE: f32 = 7680.0;

/// A value is written when it has stopped changing for [`Debounce::quiet`] and the last write is
/// at least [`Debounce::gap`] old, so dragging an edge writes nothing until it stops, and nothing
/// is ever written more than once a second.
#[derive(Debug, Clone)]
pub struct Debounce<T> {
  quiet: Duration,
  gap: Duration,
  /// The value as the last frame saw it, and since when.
  seen: Option<(T, Instant)>,
  /// What the file holds (or will, once the write in flight lands).
  written: Option<T>,
  last_write: Option<Instant>,
}

impl<T: PartialEq + Clone> Debounce<T> {
  /// `stored` is what the settings file holds already: it is not written again.
  pub fn new(stored: Option<T>, quiet: Duration, gap: Duration) -> Self {
    Debounce {
      quiet,
      gap,
      seen: None,
      written: stored,
      last_write: None,
    }
  }

  /// One frame saw `value` at `now`; returns it when it is time to write it.
  pub fn feed(&mut self, value: T, now: Instant) -> Option<T> {
    if self.seen.as_ref().is_none_or(|(seen, _)| *seen != value) {
      self.seen = Some((value.clone(), now));
    }
    if self.written.as_ref() == Some(&value) {
      return None;
    }
    let since = self.seen.as_ref().map(|(_, since)| *since)?;
    let settled = now.duration_since(since) >= self.quiet;
    let spaced = self
      .last_write
      .is_none_or(|last| now.duration_since(last) >= self.gap);
    if settled && spaced {
      self.written = Some(value.clone());
      self.last_write = Some(now);
      return Some(value);
    }
    None
  }

  /// How long until `feed` could write what it saw last, `None` when nothing is waiting. The
  /// window asks for a repaint then, so an idle window still writes.
  pub fn wait(&self, now: Instant) -> Option<Duration> {
    let (value, since) = self.seen.as_ref()?;
    if self.written.as_ref() == Some(value) {
      return None;
    }
    let settle = (*since + self.quiet).saturating_duration_since(now);
    let space = self.last_write.map_or(Duration::ZERO, |last| {
      (last + self.gap).saturating_duration_since(now)
    });
    Some(settle.max(space))
  }
}

/// The size to remember for this frame: the window's inner size, but only while it is a normal
/// window. A maximised or fullscreen one keeps `previous`, so the next launch does not open
/// maximised-sized.
pub fn normal_size(
  inner: Option<[f32; 2]>,
  maximized: Option<bool>,
  fullscreen: Option<bool>,
  previous: Option<[u32; 2]>,
) -> Option<[u32; 2]> {
  if maximized == Some(true) || fullscreen == Some(true) {
    return previous;
  }
  match inner {
    Some([w, h]) if w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0 => {
      Some(clamp_size([w, h]).map(|side| side.round() as u32))
    }
    _ => previous,
  }
}

/// A size no smaller than the small layout's floor and no larger than a sane screen.
pub fn clamp_size(size: [f32; 2]) -> [f32; 2] {
  [
    size[0].clamp(MIN_WINDOW[0], MAX_SIZE),
    size[1].clamp(MIN_WINDOW[1], MAX_SIZE),
  ]
}

/// The first window's inner size: the stored one, clamped, or today's default.
pub fn initial_size(stored: Option<[u32; 2]>) -> [f32; 2] {
  stored.map_or(DEFAULT_SIZE, |[w, h]| clamp_size([w as f32, h as f32]))
}

#[cfg(test)]
mod tests {
  use super::*;

  const QUIET: Duration = Duration::from_millis(400);
  const GAP: Duration = Duration::from_secs(1);

  fn ms(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
  }

  #[test]
  fn a_stored_size_opens_the_window_clamped_and_none_gives_the_default() {
    assert_eq!(initial_size(None), [1200.0, 750.0]);
    assert_eq!(initial_size(Some([900, 600])), [900.0, 600.0]);
    assert_eq!(initial_size(Some([10, 10])), [320.0, 400.0]);
    assert_eq!(initial_size(Some([u32::MAX, u32::MAX])), [7680.0, 7680.0]);
  }

  #[test]
  fn a_normal_window_reports_its_inner_size_rounded() {
    assert_eq!(
      normal_size(Some([900.4, 600.6]), None, None, None),
      Some([900, 601])
    );
    assert_eq!(
      normal_size(Some([900.0, 600.0]), Some(false), Some(false), Some([1, 1])),
      Some([900, 600])
    );
  }

  #[test]
  fn a_maximised_or_fullscreen_window_keeps_the_last_normal_size() {
    let previous = Some([900, 600]);
    assert_eq!(
      normal_size(Some([1920.0, 1080.0]), Some(true), None, previous),
      previous
    );
    assert_eq!(
      normal_size(Some([1920.0, 1080.0]), Some(false), Some(true), previous),
      previous
    );
  }

  #[test]
  fn a_missing_or_absurd_size_keeps_the_previous_one() {
    let previous = Some([900, 600]);
    assert_eq!(normal_size(None, None, None, previous), previous);
    assert_eq!(
      normal_size(Some([0.0, 0.0]), None, None, previous),
      previous
    );
    assert_eq!(
      normal_size(Some([f32::NAN, 500.0]), None, None, previous),
      previous
    );
  }

  #[test]
  fn the_stored_value_is_never_written_again() {
    let base = Instant::now();
    let mut debounce = Debounce::new(Some([900, 600]), QUIET, GAP);
    for k in 0..10 {
      assert_eq!(debounce.feed([900, 600], ms(base, k * 500)), None);
    }
    assert_eq!(debounce.wait(ms(base, 5000)), None);
  }

  #[test]
  fn a_change_is_written_once_it_has_held_still_for_the_quiet_time() {
    let base = Instant::now();
    let mut debounce = Debounce::new(Some([900, 600]), QUIET, GAP);
    assert_eq!(debounce.feed([800, 600], base), None);
    assert_eq!(debounce.feed([800, 600], ms(base, 399)), None);
    assert_eq!(debounce.feed([800, 600], ms(base, 400)), Some([800, 600]));
    // And then it is the stored value.
    assert_eq!(debounce.feed([800, 600], ms(base, 900)), None);
  }

  #[test]
  fn nothing_is_written_while_the_value_keeps_moving() {
    let base = Instant::now();
    let mut debounce = Debounce::new(Some([900, 600]), QUIET, GAP);
    // A drag: a new size every 16 ms for ten seconds.
    for k in 0..600u64 {
      let size = [700 + (k % 200) as u32, 600];
      assert_eq!(debounce.feed(size, ms(base, k * 16)), None, "frame {k}");
    }
    // It stops: the last size is written after the quiet time.
    let last = [700 + (599 % 200) as u32, 600];
    assert_eq!(debounce.feed(last, ms(base, 600 * 16 + 400)), Some(last));
  }

  #[test]
  fn two_writes_are_at_least_a_second_apart() {
    let base = Instant::now();
    let mut debounce = Debounce::new(None, QUIET, GAP);
    assert_eq!(debounce.feed(1, base), None);
    assert_eq!(debounce.feed(1, ms(base, 400)), Some(1));
    // The next value settles 400 ms later, but the gap holds the write back to 1.4 s.
    assert_eq!(debounce.feed(2, ms(base, 500)), None);
    assert_eq!(debounce.feed(2, ms(base, 900)), None);
    assert_eq!(debounce.feed(2, ms(base, 1399)), None);
    assert_eq!(debounce.feed(2, ms(base, 1400)), Some(2));
  }

  #[test]
  fn the_wait_says_when_an_idle_window_must_wake_to_write() {
    let base = Instant::now();
    let mut debounce = Debounce::new(None, QUIET, GAP);
    assert_eq!(debounce.wait(base), None);
    debounce.feed(1, base);
    assert_eq!(
      debounce.wait(ms(base, 100)),
      Some(Duration::from_millis(300))
    );
    debounce.feed(1, ms(base, 400));
    debounce.feed(2, ms(base, 500));
    // Quiet is over at 900, the gap at 1400.
    assert_eq!(
      debounce.wait(ms(base, 500)),
      Some(Duration::from_millis(900))
    );
  }
}
