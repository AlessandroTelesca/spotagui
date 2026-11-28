//! Smart DJ, the pure half: what the button shows ([`DjView`]) and the rules the engine-side
//! driver (`runtime/smart_dj.rs`) plays by. No `App`, no I/O: chunk planning, when the next chunk
//! is due, when a session ends, the re-plan of the remainder, and the way back to the original
//! playlist.
//!
//! How it takes over without restarting the track: the playlist plays on as it is while the
//! features are read and the order is built. At the end of a track (or on Next) the driver
//! sends a `PlayUris` list of at most [`CHUNK`] uris that *starts with the next track*, so the
//! current track is never restarted. Spotify plays that list through; near its last track the
//! next chunk follows the same way.

use crate::core::smart_order::{smart_order, TrackFeatures};
use std::ops::Range;

/// The most uris one `PlayUris` call carries.
pub const CHUNK: usize = 100;
/// How close to the end of a track (milliseconds left) the next chunk is sent.
pub const LEAD_MS: u64 = 1500;

/// Where a session is. Per session; nothing about it is saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Stage {
  #[default]
  Off,
  /// The playlist's track list is being read.
  Reading,
  /// The tracks' tempo, key and loudness are being fetched.
  Analysing,
  /// The order is being built (off the UI thread).
  Ordering,
  /// The order is playing (or about to take over at the next track boundary).
  On,
}

/// What the window shows of the session: the button, its tooltip, the Queue tab's label.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DjView {
  pub stage: Stage,
  /// The playlist's name.
  pub name: String,
  /// Tracks analysed so far, of `total`.
  pub done: usize,
  pub total: usize,
}

impl DjView {
  pub fn is_on(&self) -> bool {
    self.stage != Stage::Off
  }

  /// The part of the work done while analysing, 0 to 1.
  pub fn fraction(&self) -> f32 {
    if self.total == 0 {
      0.0
    } else {
      (self.done as f32 / self.total as f32).min(1.0)
    }
  }

  /// The button's tooltip.
  pub fn tip(&self) -> String {
    match self.stage {
      Stage::Off => "Smart DJ: play this playlist in a smooth order".to_owned(),
      Stage::Reading => "Smart DJ: reading the playlist".to_owned(),
      Stage::Analysing => format!(
        "Smart DJ: analysing {} of {} tracks (click to stop)",
        self.done, self.total
      ),
      Stage::Ordering => "Smart DJ: finding an order".to_owned(),
      Stage::On => format!("Smart DJ: {} (click to stop)", self.name),
    }
  }

  /// The Queue tab's line while the DJ plays.
  pub fn queue_label(&self) -> Option<String> {
    (self.stage == Stage::On).then(|| format!("Smart DJ: {}", self.name))
  }
}

/// How long the first hand-over is given to show up as playing before it counts as failed.
pub const VERIFY_MS: u64 = 8000;

/// How the first hand-over of a session went, for an engine whose acceptance of a uri list is
/// not known to work (Soloist).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
  /// Nothing to say yet.
  Waiting,
  /// One of the sent tracks plays: it works.
  Playing,
  /// The engine reported an error, or nothing of the list played in time: the session ends.
  Failed,
}

/// Judges the first hand-over: `playing` is the track on now, `sent` the uris handed over,
/// `elapsed_ms` the time since, `engine_error` whether the engine reported a new error since.
pub fn start_outcome(
  playing: Option<&str>,
  sent: &[String],
  elapsed_ms: u64,
  engine_error: bool,
) -> Start {
  if playing.is_some_and(|uri| sent.iter().any(|sent| sent == uri)) {
    Start::Playing
  } else if engine_error || elapsed_ms > VERIFY_MS {
    Start::Failed
  } else {
    Start::Waiting
  }
}

/// The slice of `order` one `PlayUris` call carries when it starts at `from`.
pub fn chunk(order: &[String], from: usize) -> &[String] {
  let from = from.min(order.len());
  &order[from..(from + CHUNK).min(order.len())]
}

/// What a tick does while the order plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
  Wait,
  /// Send the chunk that starts at `order[from]`.
  Issue {
    from: usize,
  },
}

/// The tick's decision: `playing` is the track on, `remaining_ms` what is left of it, `sent` the
/// part of `order` already handed to the player. The next chunk is due when the next track is
/// not inside what was sent and the current one is about to end.
pub fn step(order: &[String], playing: &str, remaining_ms: u64, sent: &Range<usize>) -> Step {
  let Some(at) = order.iter().position(|uri| uri == playing) else {
    return Step::Wait;
  };
  let next = at + 1;
  if next >= order.len() || sent.contains(&next) || remaining_ms > LEAD_MS {
    return Step::Wait;
  }
  Step::Issue { from: next }
}

/// Where Next sends the order: `Some(from)` when the next track is not inside what was sent (the
/// driver then plays the chunk from there at once), `None` when the player's own Next does it.
pub fn next_from(order: &[String], playing: &str, sent: &Range<usize>) -> Option<usize> {
  let next = order.iter().position(|uri| uri == playing)? + 1;
  (next < order.len() && !sent.contains(&next)).then_some(next)
}

/// Whether the session is over because the listener went elsewhere: nothing plays, or (before
/// the order took over) another context plays, or (after) a track outside the order plays.
pub fn session_over(
  playing: Option<&str>,
  context_now: Option<&str>,
  context: &str,
  order: &[String],
  took_over: bool,
) -> bool {
  let Some(playing) = playing else { return true };
  if took_over {
    !order.iter().any(|uri| uri == playing)
  } else {
    context_now != Some(context)
  }
}

/// Before the order took over, the playlist keeps playing on its own: when its track is no longer
/// the one the order starts with, the remainder is planned again from the track that plays.
pub fn needs_replan(order: &[String], playing: &str, took_over: bool, all: &[String]) -> bool {
  !took_over
    && order.first().is_some_and(|first| first != playing)
    && all.iter().any(|uri| uri == playing)
}

/// The order of `all` starting at `start`, from the features `known` has.
pub fn plan(
  all: &[String],
  start: Option<&str>,
  known: impl Fn(&str) -> Option<TrackFeatures>,
) -> Vec<String> {
  let tracks: Vec<(String, Option<TrackFeatures>)> =
    all.iter().map(|uri| (uri.clone(), known(uri))).collect();
  let start = start.map(str::to_owned);
  smart_order(&tracks, start.as_ref())
}

/// Where the original playlist resumes when the DJ is switched off: the track after the one that
/// plays, in the playlist's own order. `None` when it was the last (or is not in the list).
pub fn exit_offset(all: &[String], playing: &str) -> Option<usize> {
  let at = all.iter().position(|uri| uri == playing)? + 1;
  (at < all.len()).then_some(at)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn uris(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("spotify:track:t{i}")).collect()
  }

  #[test]
  fn a_chunk_is_at_most_one_hundred_uris_and_never_past_the_end() {
    let order = uris(250);
    assert_eq!(chunk(&order, 0).len(), 100);
    assert_eq!(chunk(&order, 200).len(), 50);
    assert_eq!(chunk(&order, 250).len(), 0);
    assert_eq!(chunk(&order, 999).len(), 0);
    assert_eq!(chunk(&order, 5)[0], "spotify:track:t5");
  }

  #[test]
  fn the_next_chunk_is_due_near_the_end_of_a_track_whose_successor_was_not_sent() {
    let order = uris(250);
    // Nothing sent yet: the playlist plays t3; at its end the order's chunk starts at t4.
    assert_eq!(step(&order, "spotify:track:t3", 5000, &(0..0)), Step::Wait);
    assert_eq!(
      step(&order, "spotify:track:t3", LEAD_MS, &(0..0)),
      Step::Issue { from: 4 }
    );
    // Inside a sent chunk the player advances itself.
    assert_eq!(step(&order, "spotify:track:t3", 100, &(0..100)), Step::Wait);
    // At the last track of a sent chunk the next one goes out.
    assert_eq!(
      step(&order, "spotify:track:t99", 100, &(0..100)),
      Step::Issue { from: 100 }
    );
    // The last track of the order has no successor; an unknown track waits.
    assert_eq!(
      step(&order, "spotify:track:t249", 0, &(150..250)),
      Step::Wait
    );
    assert_eq!(step(&order, "spotify:track:zzz", 0, &(0..0)), Step::Wait);
  }

  #[test]
  fn next_plays_the_chunk_at_once_only_when_the_next_track_was_not_sent() {
    let order = uris(250);
    assert_eq!(next_from(&order, "spotify:track:t3", &(0..0)), Some(4));
    assert_eq!(next_from(&order, "spotify:track:t3", &(0..100)), None);
    assert_eq!(next_from(&order, "spotify:track:t99", &(0..100)), Some(100));
    assert_eq!(next_from(&order, "spotify:track:t249", &(150..250)), None);
  }

  #[test]
  fn the_session_ends_when_the_listener_goes_elsewhere() {
    let order = uris(10);
    let ctx = "spotify:playlist:p";
    // Before the take-over only the context matters.
    assert!(!session_over(Some("x"), Some(ctx), ctx, &order, false));
    assert!(session_over(
      Some("x"),
      Some("spotify:album:a"),
      ctx,
      &order,
      false
    ));
    assert!(session_over(Some("x"), None, ctx, &order, false));
    // After it, a track outside the order ends it (the list has no context).
    assert!(!session_over(
      Some("spotify:track:t4"),
      None,
      ctx,
      &order,
      true
    ));
    assert!(session_over(
      Some("spotify:track:other"),
      None,
      ctx,
      &order,
      true
    ));
    // Nothing playing ends it either way.
    assert!(session_over(None, Some(ctx), ctx, &order, false));
  }

  #[test]
  fn the_remainder_is_planned_again_only_before_the_take_over_and_for_a_track_of_the_list() {
    let all = uris(10);
    let order = all.clone();
    assert!(needs_replan(&order, "spotify:track:t4", false, &all));
    assert!(!needs_replan(&order, "spotify:track:t0", false, &all));
    assert!(!needs_replan(&order, "spotify:track:t4", true, &all));
    assert!(!needs_replan(&order, "spotify:track:zzz", false, &all));
  }

  #[test]
  fn a_plan_starts_at_the_given_track_and_holds_every_track_once() {
    let all = uris(6);
    let out = plan(&all, Some("spotify:track:t3"), |_| None);
    assert_eq!(out[0], "spotify:track:t3");
    let mut sorted = out.clone();
    sorted.sort();
    assert_eq!(sorted, all);
  }

  #[test]
  fn a_first_hand_over_that_does_not_play_or_errors_ends_the_session() {
    let sent = uris(3);
    let first = Some("spotify:track:t0");
    assert_eq!(start_outcome(first, &sent, 500, false), Start::Playing);
    // An error from the engine ends it at once, even while the old track still plays.
    assert_eq!(
      start_outcome(Some("spotify:track:old"), &sent, 500, true),
      Start::Failed
    );
    // Nothing of the list plays in time (or nothing plays at all).
    assert_eq!(
      start_outcome(None, &sent, VERIFY_MS + 1, false),
      Start::Failed
    );
    assert_eq!(
      start_outcome(Some("spotify:track:old"), &sent, VERIFY_MS + 1, false),
      Start::Failed
    );
    // Not yet: the engine is still switching.
    assert_eq!(start_outcome(None, &sent, 2000, false), Start::Waiting);
    // A track that did start wins over a late error.
    assert_eq!(start_outcome(first, &sent, 9000, true), Start::Playing);
  }

  #[test]
  fn switching_off_resumes_the_playlist_after_the_track_that_plays() {
    let all = uris(5);
    assert_eq!(exit_offset(&all, "spotify:track:t1"), Some(2));
    assert_eq!(exit_offset(&all, "spotify:track:t4"), None);
    assert_eq!(exit_offset(&all, "spotify:track:zzz"), None);
  }

  #[test]
  fn the_button_text_follows_the_stage() {
    let mut view = DjView {
      stage: Stage::Analysing,
      name: "Mix".into(),
      done: 30,
      total: 120,
    };
    assert!((view.fraction() - 0.25).abs() < 1e-6);
    assert!(view.tip().contains("30 of 120"));
    assert_eq!(view.queue_label(), None);
    view.stage = Stage::On;
    assert_eq!(view.queue_label().as_deref(), Some("Smart DJ: Mix"));
    assert!(DjView::default().tip().contains("smooth order"));
    assert!(!DjView::default().is_on());
  }
}
