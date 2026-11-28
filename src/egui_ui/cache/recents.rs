//! When each playlist was last played from this app: the source of the Library's "Recently
//! played" sort. The engine keeps no play time per playlist (its listen log holds tracks, not
//! contexts), so spotagui records its own: the playing context when it changes. Opening a
//! playlist page records nothing (round 4: a playlist that was only viewed was not listened to);
//! stamps older versions saved for opened pages stay. Saved as the `recents` page next to the mosaics map, at most
//! [`KEEP`] playlists (the one touched longest ago goes first).

use super::pages::{PageKey, Pages};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// At most this many playlists are remembered.
pub const KEEP: usize = 400;

#[derive(Serialize, Deserialize)]
struct Touched {
  uri: String,
  at: u64,
}

/// Playlist URI to the second it was last played or opened, oldest first.
#[derive(Default)]
pub struct Recents {
  entries: Vec<Touched>,
}

impl Recents {
  /// What the last session saved; a missing or damaged file gives an empty record.
  pub fn load(pages: &Pages) -> Recents {
    let mut saved: Vec<Touched> = pages.load(&PageKey::Recents).unwrap_or_default();
    saved.sort_by_key(|touched| touched.at);
    let skip = saved.len().saturating_sub(KEEP);
    saved.drain(..skip);
    Recents { entries: saved }
  }

  pub fn save(&self, pages: &Pages) {
    pages.store(&PageKey::Recents, &self.entries);
  }

  /// The playlist was played at `at` (seconds); a time at or before the newest one is
  /// moved just after it, so the order of touches is the order of the times.
  pub fn touch(&mut self, uri: &str, at: u64) {
    let newest = self.entries.last().map_or(0, |touched| touched.at);
    let at = at.max(newest + 1);
    self.entries.retain(|touched| touched.uri != uri);
    self.entries.push(Touched {
      uri: uri.to_owned(),
      at,
    });
    if self.entries.len() > KEEP {
      self.entries.remove(0);
    }
  }

  /// The playlist is gone: its time goes. Returns whether it had one.
  pub fn forget(&mut self, uri: &str) -> bool {
    let before = self.entries.len();
    self.entries.retain(|touched| touched.uri != uri);
    self.entries.len() != before
  }

  /// [`touch`](Self::touch) at the wall clock's time.
  pub fn touch_now(&mut self, uri: &str) {
    let secs = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map_or(0, |since| since.as_secs());
    self.touch(uri, secs);
  }

  /// Whether `uri` is the most recently touched one already.
  pub fn is_newest(&self, uri: &str) -> bool {
    self
      .entries
      .last()
      .is_some_and(|touched| touched.uri == uri)
  }

  /// The record as the Library view carries it.
  pub fn times(&self) -> HashMap<String, u64> {
    self
      .entries
      .iter()
      .map(|touched| (touched.uri.clone(), touched.at))
      .collect()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_forgotten_playlist_has_no_time_any_more() {
    let mut recents = Recents::default();
    recents.touch("a", 100);
    recents.touch("b", 200);
    assert!(recents.forget("a"));
    assert!(!recents.forget("a"));
    assert!(!recents.times().contains_key("a"));
    assert!(recents.times().contains_key("b"));
  }

  #[test]
  fn a_touch_moves_the_playlist_to_the_newest_place_with_strictly_rising_times() {
    let mut recents = Recents::default();
    recents.touch("a", 100);
    recents.touch("b", 100);
    recents.touch("a", 50);
    let times = recents.times();
    assert!(times["a"] > times["b"] && times["b"] > 100);
    assert!(recents.is_newest("a") && !recents.is_newest("b"));
    assert_eq!(times.len(), 2);
  }

  #[test]
  fn the_record_is_bounded_and_forgets_the_oldest_first() {
    let mut recents = Recents::default();
    for n in 0..KEEP + 10 {
      recents.touch(&format!("p{n}"), n as u64);
    }
    let times = recents.times();
    assert_eq!(times.len(), KEEP);
    assert!(!times.contains_key("p0") && times.contains_key(&format!("p{}", KEEP + 9)));
  }

  #[test]
  fn the_record_survives_a_restart_and_a_missing_file_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let pages = Pages::open(dir.path().to_path_buf(), 1 << 20, std::time::Duration::ZERO);
    assert!(Recents::load(&pages).times().is_empty());
    let mut recents = Recents::default();
    recents.touch("spotify:playlist:x", 7);
    recents.save(&pages);
    pages.flush();
    let again = Recents::load(&pages);
    assert!(again.times().contains_key("spotify:playlist:x"));
  }
}
