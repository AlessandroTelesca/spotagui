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

/// What to do with the cluster's queue group, given the group the own queue wants (`desired`), the
/// group last pushed (`pushed`) and what the cluster reports (`cluster`). All three are cut to
/// the same window by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
  /// They agree.
  Nothing,
  /// The cluster lost or never got the group, or the own queue changed since: send it again.
  Push,
  /// Someone else (a phone) put tracks into the group that the own queue never pushed: the own
  /// queue takes the cluster's.
  Adopt,
}

/// Compares the groups. An empty cluster group with something wanted counts as a drop (a new
/// context, a recovery, a restart) and is pushed again; a phone that clears the queue cannot be told
/// apart from that, so spotagui's own Clear button is the way to empty it.
///
/// Only a cluster entry that is in neither `desired` nor `pushed` is a foreign edit (a phone added
/// a track): that is adopted. Any other difference (the old order echoed after a reorder, an
/// appended order, a stale or shortened list) is the engine lagging or mangling our push, and
/// spotagui's order is the master: it is pushed again.
///
/// Why: "'Play next' still adds songs at the end ... it just skipped the song that was queued
/// before it" (user, 2026-12-05): adopting any difference turned [B, A] back into the engine's
/// [A, B].
pub fn reconcile(desired: &[String], pushed: &[String], cluster: &[String]) -> Fix {
  if desired == cluster {
    return Fix::Nothing;
  }
  let foreign = cluster
    .iter()
    .any(|uri| !desired.contains(uri) && !pushed.contains(uri));
  if foreign {
    return Fix::Adopt;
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
  fn agreeing_groups_need_nothing() {
    let g = uris(&["a", "b"]);
    assert_eq!(reconcile(&g, &g, &g), Fix::Nothing);
    assert_eq!(reconcile(&[], &[], &[]), Fix::Nothing);
  }

  #[test]
  fn a_dropped_group_is_pushed_again() {
    assert_eq!(reconcile(&uris(&["a"]), &uris(&["a"]), &[]), Fix::Push);
  }

  #[test]
  fn an_own_edit_not_yet_in_the_cluster_is_pushed() {
    assert_eq!(
      reconcile(&uris(&["b", "a"]), &uris(&["a"]), &uris(&["a"])),
      Fix::Push
    );
  }

  #[test]
  fn a_foreign_track_in_the_group_is_adopted() {
    assert_eq!(
      reconcile(
        &uris(&["a", "b"]),
        &uris(&["a", "b"]),
        &uris(&["b", "a", "x"])
      ),
      Fix::Adopt
    );
  }

  #[test]
  fn a_foreign_track_wins_even_when_the_own_queue_changed_too() {
    assert_eq!(
      reconcile(&uris(&["z", "a"]), &uris(&["a"]), &uris(&["q"])),
      Fix::Adopt
    );
  }

  #[test]
  fn the_old_order_echoed_after_a_play_next_is_pushed_not_adopted() {
    // Queue [a], play next b: desired and pushed [b, a], the cluster still says [a].
    assert_eq!(
      reconcile(&uris(&["b", "a"]), &uris(&["b", "a"]), &uris(&["a"])),
      Fix::Push
    );
  }

  #[test]
  fn an_appended_order_is_pushed_not_adopted() {
    assert_eq!(
      reconcile(&uris(&["b", "a"]), &uris(&["b", "a"]), &uris(&["a", "b"])),
      Fix::Push
    );
  }

  #[test]
  fn a_reorder_of_our_own_tracks_is_pushed_not_adopted() {
    assert_eq!(
      reconcile(&uris(&["a", "b"]), &uris(&["a", "b"]), &uris(&["b", "a"])),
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
