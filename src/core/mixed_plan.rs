//! The pure decisions of a Spotify playlist that mixes Spotify songs with local files (the
//! `spotify:local:` entries): which entry follows or precedes another, when a boundary asks for a
//! local song, which local song a shuffle inserts, and where a track change landed.
//!
//! No `App`, no clock, no audio: everything takes plain values, so every mix is testable. The
//! `App` side is `core/app/mixed_playlist.rs`.
//!
//! Why this shape ("watch and insert"): the Spotify player keeps playing the real playlist
//! context, which skips the local entries by itself; spotagui only knows the playlist's order
//! (every entry, in order) and inserts the local files where they belong. An own list of songs
//! would replace Spotify's queue view, its shuffle, its repeat and other devices' view of the
//! context.

use std::collections::HashSet;

/// What an entry of the playlist is for playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
  /// A Spotify track or episode: Spotify's player plays it.
  Spotify,
  /// A local entry that matched a file: spotagui plays the file.
  Local,
  /// A local entry with no file (or an ambiguous one): Spotify skips it and so do we.
  Skip,
}

/// One entry of the playlist, in playlist order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
  /// The entry as the playlist holds it: a Spotify uri, or `spotify:local:...`.
  pub uri: String,
  pub kind: Kind,
  /// The `file://` uri of the matched file (kind `Local` only).
  pub file: Option<String>,
}

// The constructors are the runtime's (the window's frontend); the engine reads the fields.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
impl Entry {
  pub fn spotify(uri: impl Into<String>) -> Self {
    Self {
      uri: uri.into(),
      kind: Kind::Spotify,
      file: None,
    }
  }

  pub fn local(entry: impl Into<String>, file: impl Into<String>) -> Self {
    Self {
      uri: entry.into(),
      kind: Kind::Local,
      file: Some(file.into()),
    }
  }

  pub fn skipped(entry: impl Into<String>) -> Self {
    Self {
      uri: entry.into(),
      kind: Kind::Skip,
      file: None,
    }
  }

  pub fn is_local(&self) -> bool {
    self.kind == Kind::Local
  }

  pub fn is_playable(&self) -> bool {
    self.kind != Kind::Skip
  }

  /// Whether the item the player reports (a Spotify uri, or a `file://` uri) is this entry.
  pub fn is_playing(&self, playing: &str) -> bool {
    match self.kind {
      Kind::Spotify => self.uri == playing,
      Kind::Local => self.file.as_deref() == Some(playing),
      Kind::Skip => false,
    }
  }
}

/// How the playing item repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
  #[default]
  Off,
  /// The whole playlist, wrapping at its ends.
  All,
  /// The current song, again and again.
  One,
}

/// Whether the playlist holds a local song that can play: only then is anything inserted.
pub fn has_local(order: &[Entry]) -> bool {
  order.iter().any(Entry::is_local)
}

/// The index of the entry `playing` names, looking forward from `start` and then wrapping to the
/// front. Why forward: a playlist may hold a song twice, and the search starts where the last
/// known position was, so the next copy is found, not the first.
pub fn find_from(order: &[Entry], playing: &str, start: usize) -> Option<usize> {
  let start = start.min(order.len());
  order[start..]
    .iter()
    .position(|entry| entry.is_playing(playing))
    .map(|at| start + at)
    .or_else(|| {
      order[..start]
        .iter()
        .position(|entry| entry.is_playing(playing))
    })
}

/// The next playable entry after `from`; with `wrap` the search continues at the front and may
/// come back to `from` itself (a playlist of one song).
pub fn next_after(order: &[Entry], from: usize, wrap: bool) -> Option<usize> {
  let after = order
    .iter()
    .enumerate()
    .skip(from + 1)
    .find(|(_, entry)| entry.is_playable())
    .map(|(at, _)| at);
  if after.is_some() || !wrap {
    return after;
  }
  order
    .iter()
    .enumerate()
    .take(from + 1)
    .find(|(_, entry)| entry.is_playable())
    .map(|(at, _)| at)
}

/// The previous playable entry before `from`; with `wrap` the search continues at the back.
pub fn prev_before(order: &[Entry], from: usize, wrap: bool) -> Option<usize> {
  let before = order[..from.min(order.len())]
    .iter()
    .rposition(Entry::is_playable);
  if before.is_some() || !wrap {
    return before;
  }
  order
    .iter()
    .enumerate()
    .skip(from)
    .rev()
    .find(|(_, entry)| entry.is_playable())
    .map(|(at, _)| at)
}

/// Where the entry that sat at `at` in `old` sits in `new` (a playlist was edited), found by its
/// uri; a song that appears twice is the copy nearest to the old place. `None` when it is gone.
pub fn relocate(old: &[Entry], new: &[Entry], at: usize) -> Option<usize> {
  let uri = &old.get(at)?.uri;
  new
    .iter()
    .enumerate()
    .filter(|(_, entry)| &entry.uri == uri)
    .min_by_key(|(place, _)| place.abs_diff(at))
    .map(|(place, _)| place)
}

/// Where the first playable entry after `at` of `old` that is still in `new` sits there: what
/// follows an entry that was removed.
pub fn relocate_after(old: &[Entry], new: &[Entry], at: usize) -> Option<usize> {
  (at + 1..old.len())
    .filter(|&place| old[place].is_playable())
    .find_map(|place| relocate(old, new, place))
    .filter(|&place| new[place].is_playable())
}

/// The first playable entry.
pub fn first_playable(order: &[Entry]) -> Option<usize> {
  order.iter().position(Entry::is_playable)
}

/// What comes after the current song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
  /// This entry plays next.
  To(usize),
  /// The same song again (repeat one, at a natural end).
  Same,
  /// Nothing: the playlist is over.
  End,
}

/// The step at a natural end of the song at `cur`. Repeat one repeats it; repeat all wraps.
pub fn step_forward(order: &[Entry], cur: usize, repeat: Repeat) -> Step {
  match repeat {
    Repeat::One => Step::Same,
    Repeat::All => next_after(order, cur, true).map_or(Step::End, Step::To),
    Repeat::Off => next_after(order, cur, false).map_or(Step::End, Step::To),
  }
}

/// The step of a Next press: repeat one is only for the natural end, a press moves on.
pub fn step_next_pressed(order: &[Entry], cur: usize, repeat: Repeat) -> Step {
  step_forward(
    order,
    cur,
    if repeat == Repeat::One {
      Repeat::Off
    } else {
      repeat
    },
  )
}

/// The entry a Previous press goes back to (past the restart window of a song): the previous
/// entry, wrapping with repeat all. `None` at the front with no wrap.
pub fn step_back_pressed(order: &[Entry], cur: usize, repeat: Repeat) -> Option<usize> {
  prev_before(order, cur, repeat == Repeat::All)
}

/// Whether the song with `remaining_ms` left asks for its boundary action now: it plays, and the
/// end is closer than `threshold_ms`. An unknown remaining time never fires.
pub fn boundary_due(remaining_ms: Option<u64>, threshold_ms: u64, playing: bool) -> bool {
  playing && remaining_ms.is_some_and(|remaining| remaining <= threshold_ms)
}

/// The first local entry the player stepped over between a song at `was` and one at `now` (in the
/// playlist's order, wrapping at the end): what a track change that skipped a due local song left
/// out. `None` when nothing local lies between them.
pub fn skipped_local(order: &[Entry], was: usize, now: usize) -> Option<usize> {
  let len = order.len();
  if len == 0 || was >= len || now >= len {
    return None;
  }
  let mut at = (was + 1) % len;
  while at != now && at != was {
    if order[at].is_local() {
      return Some(at);
    }
    at = (at + 1) % len;
  }
  None
}

/// How many playable entries and how many local songs have not been played in this round.
pub fn unplayed(order: &[Entry], played: &HashSet<usize>) -> (usize, usize) {
  let mut all = 0;
  let mut local = 0;
  for (at, entry) in order.iter().enumerate() {
    if entry.is_playable() && !played.contains(&at) {
      all += 1;
      if entry.is_local() {
        local += 1;
      }
    }
  }
  (all, local)
}

/// The local song a shuffle inserts at a boundary, or `None` to let the player go on.
///
/// Spotify's shuffled order is not ours to know, and it holds no local song. At each boundary a
/// local song is inserted with the probability (local songs not played yet) / (all songs not
/// played yet): a fair shuffle that never replaces Spotify's order, and over a round every local
/// song plays exactly once. `roll` and `pick` are uniform in `[0, 1)`: the first decides whether
/// to insert, the second which of the unplayed local songs.
pub fn shuffle_pick(
  order: &[Entry],
  played: &HashSet<usize>,
  roll: f64,
  pick: f64,
) -> Option<usize> {
  let (all, local) = unplayed(order, played);
  if local == 0 || all == 0 {
    return None;
  }
  if roll >= local as f64 / all as f64 {
    return None;
  }
  let nth = ((pick.clamp(0.0, 0.999_999) * local as f64) as usize).min(local - 1);
  order
    .iter()
    .enumerate()
    .filter(|(at, entry)| entry.is_local() && !played.contains(at))
    .nth(nth)
    .map(|(at, _)| at)
}

/// What played, newest last, for Previous in a shuffle (where the playlist's order says nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Played {
  Spotify(String),
  Local(usize),
}

/// How many songs the shuffle's history keeps.
pub const HISTORY_MAX: usize = 64;

/// Adds `item` to the history unless it is already the newest, keeping the last [`HISTORY_MAX`].
pub fn remember(history: &mut Vec<Played>, item: Played) {
  if history.last() == Some(&item) {
    return;
  }
  history.push(item);
  if history.len() > HISTORY_MAX {
    history.remove(0);
  }
}

/// The song before the newest one, and the history with the newest dropped. `None` with fewer
/// than two entries.
pub fn step_back_in_history(history: &mut Vec<Played>) -> Option<Played> {
  if history.len() < 2 {
    return None;
  }
  history.pop();
  history.last().cloned()
}

#[cfg(test)]
mod tests {
  use super::*;

  fn sp(name: &str) -> Entry {
    Entry::spotify(format!("spotify:track:{name}"))
  }

  fn lo(name: &str) -> Entry {
    Entry::local(
      format!("spotify:local:{name}"),
      format!("file:///music/{name}.mp3"),
    )
  }

  fn missing(name: &str) -> Entry {
    Entry::skipped(format!("spotify:local:{name}"))
  }

  /// Two Spotify songs, two local ones in a row, then Spotify songs.
  fn two_in_a_row() -> Vec<Entry> {
    vec![sp("a"), sp("b"), lo("c"), lo("d"), sp("e"), sp("f")]
  }

  #[test]
  fn the_next_entry_follows_the_playlist_across_both_kinds() {
    let order = two_in_a_row();
    assert_eq!(next_after(&order, 1, false), Some(2));
    assert_eq!(next_after(&order, 2, false), Some(3));
    assert_eq!(next_after(&order, 3, false), Some(4));
    assert_eq!(next_after(&order, 5, false), None);
  }

  #[test]
  fn a_local_song_first_or_last_is_found_like_any_other() {
    let order = vec![lo("a"), sp("b"), lo("c")];
    assert_eq!(first_playable(&order), Some(0));
    assert_eq!(next_after(&order, 1, false), Some(2));
    assert_eq!(next_after(&order, 2, false), None);
    assert_eq!(next_after(&order, 2, true), Some(0));
  }

  #[test]
  fn a_playlist_of_only_local_songs_walks_and_wraps() {
    let order = vec![lo("a"), lo("b")];
    assert_eq!(next_after(&order, 0, false), Some(1));
    assert_eq!(prev_before(&order, 1, false), Some(0));
    assert_eq!(prev_before(&order, 0, true), Some(1));
    assert_eq!(step_forward(&order, 1, Repeat::All), Step::To(0));
  }

  #[test]
  fn a_local_entry_without_a_file_is_stepped_over_both_ways() {
    let order = vec![sp("a"), missing("x"), sp("b")];
    assert_eq!(next_after(&order, 0, false), Some(2));
    assert_eq!(prev_before(&order, 2, false), Some(0));
    let all_missing = vec![missing("x"), missing("y")];
    assert_eq!(first_playable(&all_missing), None);
    assert_eq!(next_after(&all_missing, 0, true), None);
  }

  #[test]
  fn a_playlist_of_one_song_wraps_to_itself() {
    let order = vec![lo("a")];
    assert_eq!(next_after(&order, 0, true), Some(0));
    assert_eq!(next_after(&order, 0, false), None);
  }

  #[test]
  fn repeat_all_wraps_and_off_ends() {
    let order = two_in_a_row();
    assert_eq!(step_forward(&order, 5, Repeat::Off), Step::End);
    assert_eq!(step_forward(&order, 5, Repeat::All), Step::To(0));
    let ends_local = vec![sp("a"), lo("b")];
    assert_eq!(step_forward(&ends_local, 1, Repeat::All), Step::To(0));
    assert_eq!(step_forward(&ends_local, 1, Repeat::Off), Step::End);
  }

  #[test]
  fn repeat_one_repeats_the_song_at_a_natural_end_but_a_press_moves_on() {
    let order = two_in_a_row();
    assert_eq!(step_forward(&order, 2, Repeat::One), Step::Same);
    assert_eq!(step_next_pressed(&order, 2, Repeat::One), Step::To(3));
    assert_eq!(step_next_pressed(&order, 5, Repeat::One), Step::End);
  }

  #[test]
  fn previous_goes_back_across_kinds_and_wraps_only_with_repeat_all() {
    let order = two_in_a_row();
    assert_eq!(step_back_pressed(&order, 4, Repeat::Off), Some(3));
    assert_eq!(step_back_pressed(&order, 3, Repeat::Off), Some(2));
    assert_eq!(step_back_pressed(&order, 2, Repeat::Off), Some(1));
    assert_eq!(step_back_pressed(&order, 0, Repeat::Off), None);
    assert_eq!(step_back_pressed(&order, 0, Repeat::All), Some(5));
  }

  #[test]
  fn an_entry_is_found_again_after_an_edit_nearest_to_its_old_place() {
    let old = vec![sp("a"), sp("b"), lo("c"), sp("b"), sp("d")];
    // A row above was removed: everything moves up one.
    let new = vec![sp("b"), lo("c"), sp("b"), sp("d")];
    assert_eq!(relocate(&old, &new, 2), Some(1));
    assert_eq!(relocate(&old, &new, 4), Some(3));
    // A song twice: the copy nearest to where it was.
    assert_eq!(relocate(&old, &new, 3), Some(2));
    assert_eq!(relocate(&old, &new, 0), None);
  }

  #[test]
  fn a_removed_entry_continues_with_what_followed_it() {
    let old = vec![sp("a"), lo("c"), sp("d"), sp("e")];
    let new = vec![sp("a"), sp("d"), sp("e")];
    assert_eq!(relocate(&old, &new, 1), None);
    assert_eq!(relocate_after(&old, &new, 1), Some(1));
    assert_eq!(relocate_after(&old, &new, 3), None);
  }

  #[test]
  fn the_playing_song_is_found_forward_from_the_last_known_index() {
    let order = vec![sp("a"), lo("b"), sp("a"), sp("c")];
    assert_eq!(find_from(&order, "spotify:track:a", 0), Some(0));
    assert_eq!(find_from(&order, "spotify:track:a", 1), Some(2));
    // Past the last copy it wraps to the first.
    assert_eq!(find_from(&order, "spotify:track:a", 3), Some(0));
    assert_eq!(find_from(&order, "file:///music/b.mp3", 0), Some(1));
    assert_eq!(find_from(&order, "spotify:track:zzz", 0), None);
  }

  #[test]
  fn a_file_that_matches_no_entry_is_not_found() {
    let order = vec![sp("a"), missing("x")];
    assert_eq!(find_from(&order, "file:///music/x.mp3", 0), None);
  }

  #[test]
  fn the_boundary_asks_only_near_the_end_while_playing() {
    assert!(boundary_due(Some(250), 400, true));
    assert!(boundary_due(Some(400), 400, true));
    assert!(!boundary_due(Some(401), 400, true));
    assert!(!boundary_due(Some(100), 400, false));
    assert!(!boundary_due(None, 400, true));
  }

  #[test]
  fn a_change_that_stepped_over_local_songs_names_the_first_one() {
    let order = two_in_a_row();
    // Song b ended and Spotify went to e: c and d were skipped.
    assert_eq!(skipped_local(&order, 1, 4), Some(2));
    // A plain step has nothing between.
    assert_eq!(skipped_local(&order, 0, 1), None);
    assert_eq!(skipped_local(&order, 4, 5), None);
  }

  #[test]
  fn a_change_across_the_wrap_finds_a_local_song_at_the_front() {
    let order = vec![lo("a"), sp("b"), sp("c")];
    assert_eq!(skipped_local(&order, 2, 1), Some(0));
    assert_eq!(skipped_local(&order, 2, 0), None);
  }

  #[test]
  fn a_missing_file_is_not_a_skipped_local_song() {
    let order = vec![sp("a"), missing("x"), sp("b")];
    assert_eq!(skipped_local(&order, 0, 2), None);
  }

  #[test]
  fn shuffle_inserts_with_the_share_of_local_songs_left() {
    let order = vec![sp("a"), sp("b"), sp("c"), lo("d")];
    let played = HashSet::new();
    // 1 local of 4 unplayed: a roll under a quarter inserts, above does not.
    assert_eq!(shuffle_pick(&order, &played, 0.24, 0.0), Some(3));
    assert_eq!(shuffle_pick(&order, &played, 0.26, 0.0), None);
  }

  #[test]
  fn shuffle_picks_among_the_unplayed_local_songs_only() {
    let order = vec![lo("a"), lo("b"), lo("c"), sp("d")];
    let mut played = HashSet::new();
    played.insert(1);
    // Unplayed local: 0 and 2.
    assert_eq!(shuffle_pick(&order, &played, 0.0, 0.0), Some(0));
    assert_eq!(shuffle_pick(&order, &played, 0.0, 0.99), Some(2));
  }

  #[test]
  fn shuffle_plays_each_local_song_exactly_once_per_round() {
    let order = vec![
      sp("a"),
      lo("b"),
      sp("c"),
      lo("d"),
      sp("e"),
      sp("f"),
      lo("g"),
    ];
    // A scripted source that always says "insert" and walks the picks.
    let mut played = HashSet::new();
    let mut inserted = Vec::new();
    for step in 0..3 {
      let pick = shuffle_pick(&order, &played, 0.0, step as f64 * 0.4).expect("one is left");
      assert!(!inserted.contains(&pick));
      inserted.push(pick);
      played.insert(pick);
    }
    inserted.sort_unstable();
    assert_eq!(inserted, [1, 3, 6]);
    // All local songs played: nothing is inserted until the round restarts.
    assert_eq!(shuffle_pick(&order, &played, 0.0, 0.0), None);
  }

  #[test]
  fn a_round_over_a_whole_playlist_inserts_every_local_song_once() {
    // Walk a round the way the app does: Spotify songs play in some order, a boundary comes
    // after each, and the dice come up with every value over many seeds.
    let order = vec![sp("a"), sp("b"), lo("c"), sp("d"), lo("e"), sp("f")];
    for seed in 0..50u32 {
      let mut dice = (seed as f64 * 0.137 + 0.01) % 1.0;
      let mut roll = || {
        dice = (dice * 7.31 + 0.211) % 1.0;
        dice
      };
      let mut played = HashSet::new();
      let mut inserted = Vec::new();
      let mut spotify_left: Vec<usize> = vec![0, 1, 3, 5];
      while let Some(next) = spotify_left.pop() {
        played.insert(next);
        if let Some(local) = shuffle_pick(&order, &played, roll(), roll()) {
          played.insert(local);
          inserted.push(local);
        }
      }
      // By the end of the round, the unplayed local songs are exactly those never inserted, so
      // no song was inserted twice and none was lost to the count.
      let mut unique = inserted.clone();
      unique.sort_unstable();
      unique.dedup();
      assert_eq!(unique.len(), inserted.len());
      let (all, local) = unplayed(&order, &played);
      assert_eq!(local, 2 - inserted.len());
      assert_eq!(all, local);
    }
  }

  #[test]
  fn shuffle_with_no_local_song_left_inserts_nothing() {
    let order = vec![sp("a"), sp("b")];
    assert_eq!(shuffle_pick(&order, &HashSet::new(), 0.0, 0.0), None);
    let all_played: HashSet<usize> = [0, 1].into();
    assert_eq!(shuffle_pick(&order, &all_played, 0.0, 0.0), None);
  }

  #[test]
  fn the_history_steps_back_to_the_song_before() {
    let mut history = Vec::new();
    remember(&mut history, Played::Spotify("a".into()));
    remember(&mut history, Played::Local(3));
    remember(&mut history, Played::Local(3));
    remember(&mut history, Played::Spotify("b".into()));
    assert_eq!(history.len(), 3);
    assert_eq!(step_back_in_history(&mut history), Some(Played::Local(3)));
    assert_eq!(
      step_back_in_history(&mut history),
      Some(Played::Spotify("a".into()))
    );
    assert_eq!(step_back_in_history(&mut history), None);
  }

  #[test]
  fn the_history_stays_bounded() {
    let mut history = Vec::new();
    for at in 0..(HISTORY_MAX + 10) {
      remember(&mut history, Played::Local(at));
    }
    assert_eq!(history.len(), HISTORY_MAX);
    assert_eq!(history.last(), Some(&Played::Local(HISTORY_MAX + 9)));
  }
}
