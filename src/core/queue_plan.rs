//! The pure decisions of the app-owned Spotify queue (`App::native_queue` is the master copy,
//! Spotify's Connect queue is only the transport): which items are handed over, how a push is
//! spliced into the cluster's upcoming list, what to do when the cluster disagrees, and whether
//! the track that just started is the one the own queue expects.
//!
//! Why: Soloist's queue is unreliable ("Soloist sometimes has a lot of issues with the queue", user,
//! 2026-12-05), so nothing here trusts the engine's queue as truth. The App wires these in
//! `core/app/queue_own.rs`.

// Slim builds have no Spotify session, so the push helpers have no caller there.
#![cfg_attr(
  not(any(feature = "spotagui", feature = "spotify-session")),
  allow(dead_code)
)]

use crate::core::plugin_api::TrackInfo;

/// How many upcoming entries the window shows and compares: the engine's `QUEUE_LENGTH`.
pub const QUEUE_WINDOW: usize = 20;
/// The most upcoming entries Spotify's player state keeps (`SPOTIFY_MAX_NEXT_TRACKS_SIZE`).
pub const NEXT_TRACKS_MAX: usize = 80;
/// A changed track is looked for among this many of the first queued entries.
const POP_AHEAD: usize = 5;
/// The corrective start carries this many tracks in all.
pub const CORRECTION_MAX: usize = 50;

/// How many of the leading entries of `queue` are handed to Spotify's queue: the leading run of
/// Spotify tracks. A local, Subsonic, YouTube or Qobuz item ends the run: it keeps the old
/// boundary interception, and the items behind it wait.
pub fn delegable_prefix(queue: &[TrackInfo]) -> usize {
  queue
    .iter()
    .take_while(|track| {
      track
        .uri
        .as_deref()
        .is_some_and(|uri| uri.starts_with("spotify:track:"))
    })
    .count()
}

/// Which entry of `queued` just started playing: the first match among the first few. Only that
/// entry leaves the queue; the ones before it stay (the engine played out of order, and they are
/// still owed).
pub fn pop_played(queued: &[String], playing: &str) -> Option<usize> {
  queued.iter().take(POP_AHEAD).position(|uri| uri == playing)
}

/// The cluster's upcoming list after a push: `ours` first, then every entry of `existing` that is
/// not a queue entry (the context's continuation), at most [`NEXT_TRACKS_MAX`].
pub fn splice_queue<T>(existing: Vec<T>, is_queued: impl Fn(&T) -> bool, ours: Vec<T>) -> Vec<T> {
  let mut next = ours;
  next.extend(existing.into_iter().filter(|track| !is_queued(track)));
  next.truncate(NEXT_TRACKS_MAX);
  next
}

/// How many leading entries of `queue` are handed to Spotify: the head when it is a Spotify
/// track, else nothing. One entry only: Spotify's queue is a transport for the boundary, never
/// asked to order or hold the rest (every reorder of a longer group failed live).
pub fn handed_count(queue: &[TrackInfo]) -> usize {
  delegable_prefix(queue).min(1)
}

/// What to do with the cluster's queue group, given what spotagui handed over (`handed`, zero or
/// one uri), what the cluster reports (`cluster`) and the own queue (`own`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
  /// The group is exactly what was handed.
  Nothing,
  /// The handed head is missing, or a leftover of an older hand-over (an own entry) shows: hand
  /// the group again, which replaces whatever the group holds.
  Push,
  /// These cluster indices are entries someone else (a phone) put into the group: the own queue
  /// appends them, and the push that follows takes them out of Spotify's queue.
  Import(Vec<usize>),
}

/// Compares the cluster's queue group with the handed head. The first cluster entry that is the
/// handed head is ours (once); every other entry is foreign unless the own queue holds that uri
/// (the engine still echoing an older hand-over: pushed again, never imported twice).
///
/// Why: "...still watch for the queue ... if a phone, for example, adds a song, we can still pick
/// that up, remove it from the Spotify queue, and add it to the queue in Spota GUI. But that
/// means that queue edits aren't possible" (user, 2026-12-06). A phone's reorder or removal of
/// our entry is ignored: the head is handed again.
pub fn reconcile(handed: &[String], cluster: &[String], own: &[String]) -> Fix {
  if handed == cluster {
    return Fix::Nothing;
  }
  let mut head_free = handed.first();
  let mut foreign = Vec::new();
  for (at, uri) in cluster.iter().enumerate() {
    if head_free == Some(uri) {
      head_free = None;
    } else if own.contains(uri) {
      // A leftover of an older hand-over: pushed again below.
    } else {
      foreign.push(at);
    }
  }
  if !foreign.is_empty() {
    return Fix::Import(foreign);
  }
  Fix::Push
}

/// What the started track means for the own queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
  /// Nothing to do.
  Nothing,
  /// The entry at this index was played: drop just it.
  Pop(usize),
  /// Something else started although an entry was due: start the head ourselves.
  Correct,
}

/// `queued` is the delegated group, `started` the uri that now plays, `muted` that spotagui itself
/// asked for a start (a context, a skip back, a queue row): then a different track is expected
/// and is no divergence.
pub fn check_started(queued: &[String], started: &str, muted: bool) -> Started {
  if queued.is_empty() {
    return Started::Nothing;
  }
  match pop_played(queued, started) {
    None if muted => Started::Nothing,
    None => Started::Correct,
    Some(at) => Started::Pop(at),
  }
}

/// The uris of the corrective start: the queued group, then the context's continuation, at most
/// [`CORRECTION_MAX`].
pub fn correction_uris(queued: &[String], continuation: &[String]) -> Vec<String> {
  let mut uris: Vec<String> = queued.to_vec();
  uris.extend(continuation.iter().cloned());
  uris.truncate(CORRECTION_MAX);
  uris
}

/// Which of the cluster's `manual` entries the own queue mirrors: the window hides those rows
/// (the own queue lists them). Matches in order, each mirrored uri once.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn mirrored_manual(mirrored: &[String], manual: &[String]) -> Vec<bool> {
  let mut left: Vec<&String> = mirrored.iter().collect();
  manual
    .iter()
    .map(|uri| match left.iter().position(|m| *m == uri) {
      Some(at) => {
        left.remove(at);
        true
      }
      None => false,
    })
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  fn track(uri: &str) -> TrackInfo {
    crate::core::test_helpers::queued_track(uri, "t")
  }

  fn uris(list: &[&str]) -> Vec<String> {
    list.iter().map(|u| u.to_string()).collect()
  }

  #[test]
  fn only_the_leading_run_of_spotify_tracks_is_handed_over() {
    let queue = [
      track("spotify:track:a"),
      track("spotify:track:b"),
      track("file:///x.mp3"),
      track("spotify:track:c"),
    ];
    assert_eq!(delegable_prefix(&queue), 2);
  }

  #[test]
  fn a_foreign_head_hands_nothing_over() {
    assert_eq!(
      delegable_prefix(&[track("subsonic:1"), track("spotify:track:a")]),
      0
    );
    assert_eq!(delegable_prefix(&[]), 0);
  }

  #[test]
  fn an_episode_or_a_track_without_a_uri_ends_the_run() {
    assert_eq!(
      delegable_prefix(&[track("spotify:episode:e"), track("spotify:track:a")]),
      0
    );
    let mut bare = track("x");
    bare.uri = None;
    assert_eq!(delegable_prefix(&[bare]), 0);
  }

  #[test]
  fn a_played_item_is_found_at_its_index() {
    assert_eq!(pop_played(&uris(&["a", "b", "c"]), "b"), Some(1));
    assert_eq!(pop_played(&uris(&["a", "b"]), "a"), Some(0));
  }

  #[test]
  fn an_unrelated_track_pops_nothing() {
    assert_eq!(pop_played(&uris(&["a", "b"]), "z"), None);
  }

  #[test]
  fn a_duplicate_pops_only_to_its_first_occurrence() {
    assert_eq!(pop_played(&uris(&["a", "b", "a"]), "a"), Some(0));
  }

  #[test]
  fn a_match_beyond_the_look_ahead_is_not_popped() {
    assert_eq!(
      pop_played(&uris(&["1", "2", "3", "4", "5", "6"]), "6"),
      None
    );
  }

  #[test]
  fn a_push_puts_ours_first_and_drops_the_old_queue_group() {
    // (uri, queued)
    let existing = vec![("old", true), ("c1", false), ("c2", false)];
    let next = splice_queue(existing, |t| t.1, vec![("a", true), ("b", true)]);
    let uris: Vec<_> = next.iter().map(|t| t.0).collect();
    assert_eq!(uris, ["a", "b", "c1", "c2"]);
  }

  #[test]
  fn a_push_with_an_empty_continuation_is_just_ours() {
    let next = splice_queue(Vec::<(&str, bool)>::new(), |t| t.1, vec![("a", true)]);
    assert_eq!(next.len(), 1);
  }

  #[test]
  fn a_push_is_cut_at_the_player_limit() {
    let existing: Vec<(String, bool)> = (0..NEXT_TRACKS_MAX)
      .map(|i| (format!("c{i}"), false))
      .collect();
    let next = splice_queue(existing, |t| t.1, vec![("a".to_string(), true)]);
    assert_eq!(next.len(), NEXT_TRACKS_MAX);
    assert_eq!(next[0].0, "a");
  }

  #[test]
  fn only_the_head_is_handed_over() {
    let queue = [track("spotify:track:a"), track("spotify:track:b")];
    assert_eq!(handed_count(&queue), 1);
    assert_eq!(
      handed_count(&[track("file:///x"), track("spotify:track:b")]),
      0
    );
    assert_eq!(handed_count(&[]), 0);
  }

  #[test]
  fn the_handed_head_alone_needs_nothing() {
    assert_eq!(
      reconcile(&uris(&["a"]), &uris(&["a"]), &uris(&["a", "b"])),
      Fix::Nothing
    );
    assert_eq!(reconcile(&[], &[], &uris(&["b"])), Fix::Nothing);
  }

  #[test]
  fn a_vanished_head_is_handed_again() {
    assert_eq!(reconcile(&uris(&["a"]), &[], &uris(&["a"])), Fix::Push);
  }

  #[test]
  fn a_foreign_entry_is_imported_and_the_head_is_not() {
    assert_eq!(
      reconcile(&uris(&["a"]), &uris(&["a", "x"]), &uris(&["a", "b"])),
      Fix::Import(vec![1])
    );
    assert_eq!(
      reconcile(&uris(&["a"]), &uris(&["x", "a", "y"]), &uris(&["a"])),
      Fix::Import(vec![0, 2])
    );
  }

  #[test]
  fn a_foreign_entry_in_an_empty_hand_over_is_imported() {
    assert_eq!(reconcile(&[], &uris(&["x"]), &[]), Fix::Import(vec![0]));
  }

  #[test]
  fn a_second_copy_of_the_head_is_foreign() {
    assert_eq!(
      reconcile(&uris(&["a"]), &uris(&["a", "a"]), &uris(&["a"])),
      Fix::Push
    );
    assert_eq!(
      reconcile(&uris(&["a"]), &uris(&["a", "a"]), &[]),
      Fix::Import(vec![1])
    );
  }

  #[test]
  fn an_old_head_still_echoed_is_pushed_away_not_imported() {
    // Play next b over a: handed [b], the cluster still says [a], a is in the own queue.
    assert_eq!(
      reconcile(&uris(&["b"]), &uris(&["a"]), &uris(&["b", "a"])),
      Fix::Push
    );
  }

  #[test]
  fn the_expected_track_starting_pops_it() {
    assert_eq!(
      check_started(&uris(&["a", "b"]), "a", false),
      Started::Pop(0)
    );
  }

  #[test]
  fn a_wrong_track_at_a_boundary_is_corrected() {
    assert_eq!(check_started(&uris(&["a"]), "ctx", false), Started::Correct);
  }

  #[test]
  fn a_start_spotagui_asked_for_is_no_divergence() {
    assert_eq!(check_started(&uris(&["a"]), "ctx", true), Started::Nothing);
  }

  #[test]
  fn the_expected_track_after_a_muted_start_still_pops() {
    // Our own corrective start plays the head: it must leave the queue.
    assert_eq!(check_started(&uris(&["a"]), "a", true), Started::Pop(0));
  }

  #[test]
  fn a_later_entry_playing_pops_only_itself() {
    assert_eq!(
      check_started(&uris(&["a", "b", "c"]), "b", false),
      Started::Pop(1)
    );
  }

  #[test]
  fn nothing_queued_nothing_to_check() {
    assert_eq!(check_started(&[], "x", false), Started::Nothing);
  }

  #[test]
  fn the_corrective_start_carries_the_queue_then_the_continuation() {
    let started = correction_uris(&uris(&["a", "b"]), &uris(&["c", "d"]));
    assert_eq!(started, ["a", "b", "c", "d"]);
  }

  #[test]
  fn the_corrective_start_is_cut() {
    let long: Vec<String> = (0..80).map(|i| i.to_string()).collect();
    assert_eq!(correction_uris(&uris(&["a"]), &long).len(), CORRECTION_MAX);
  }

  #[test]
  fn mirrored_manual_entries_are_matched_in_order_once_each() {
    let flags = mirrored_manual(&uris(&["a", "a"]), &uris(&["a", "x", "a", "a"]));
    assert_eq!(flags, [true, false, true, false]);
  }
}
