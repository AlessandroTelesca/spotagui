//! Which tracks the user's playlists hold, for the marks in "Add to playlist". Spotify has no
//! call that answers "is this track in that playlist", so the window keeps its own record: the
//! track URIs of each playlist as hashes (FNV-1a, 64 bit: a collision only shows a wrong mark),
//! saved as the `membership` page next to the mosaics map, at most [`MAX_PLAYLISTS`] playlists.
//!
//! It is filled from the playlists the user opens, from the window's own adds and removals (at
//! once), and by a paced background read ([`Backfill`]'s pacing: one a second, a budget a session)
//! that asks for the playlists the open picker lists first and the rest of the user's own
//! playlists when idle. Shared between the window (reads the marks) and the engine thread (fills
//! it), behind one lock.

use super::backfill::{Backfill, Outcome};
use super::pages::{PageKey, Pages};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// At most this many playlists are remembered (the one touched longest ago goes first).
pub const MAX_PLAYLISTS: usize = 2000;

/// How much of the playlist the tracks asked about are in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
  /// Nothing is known of the playlist yet.
  Unknown,
  None,
  Some,
  All,
}

/// The hash a track URI is remembered by.
pub fn key(uri: &str) -> u64 {
  super::fnv1a(uri.as_bytes())
}

#[derive(Default)]
struct Inner {
  /// Each playlist's tracks, and the order of use for the bound.
  sets: HashMap<String, HashSet<u64>>,
  used: VecDeque<String>,
  /// Playlists the picker lists now, read first.
  priority: Vec<String>,
  backfill: Backfill,
  /// Playlists whose set came from a read or an open page this session.
  fresh: HashSet<String>,
  dirty: bool,
  pages: Option<Arc<Pages>>,
}

impl Inner {
  fn touch(&mut self, playlist: &str) {
    self.used.retain(|held| held != playlist);
    self.used.push_back(playlist.to_owned());
    while self.used.len() > MAX_PLAYLISTS {
      if let Some(old) = self.used.pop_front() {
        self.sets.remove(&old);
      }
    }
  }
}

#[derive(Default)]
pub struct Membership(Mutex<Inner>);

/// Makes the record reachable from anywhere that draws (the menus have no other way in).
pub fn share_membership(ctx: &eframe::egui::Context, record: &Arc<Membership>) {
  ctx.data_mut(|data| {
    data.insert_temp(
      eframe::egui::Id::NULL.with("membership"),
      Arc::clone(record),
    )
  });
}

/// The record the window shares, when there is one.
pub fn of(ctx: &eframe::egui::Context) -> Option<Arc<Membership>> {
  ctx.data(|data| data.get_temp(eframe::egui::Id::NULL.with("membership")))
}

impl Membership {
  fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Loads what the last session saved and keeps `pages` for saving.
  pub fn load(&self, pages: &Arc<Pages>) {
    let saved: Vec<(String, Vec<u64>)> = pages.load(&PageKey::Membership).unwrap_or_default();
    let mut inner = self.lock();
    inner.pages = Some(Arc::clone(pages));
    for (playlist, tracks) in saved.into_iter().take(MAX_PLAYLISTS) {
      inner
        .sets
        .insert(playlist.clone(), tracks.into_iter().collect());
      inner.used.push_back(playlist);
    }
  }

  /// Writes the record when it changed (the page writer debounces the disk).
  pub fn save_if_dirty(&self) {
    let mut inner = self.lock();
    if !inner.dirty {
      return;
    }
    inner.dirty = false;
    let Some(pages) = inner.pages.clone() else {
      return;
    };
    let saved: Vec<(&String, Vec<u64>)> = inner
      .used
      .iter()
      .filter_map(|playlist| {
        inner
          .sets
          .get(playlist)
          .map(|set| (playlist, set.iter().copied().collect()))
      })
      .collect();
    pages.store(&PageKey::Membership, &saved);
  }

  /// Whether `playlist` holds the track, when the record knows the playlist.
  pub fn contains(&self, playlist: &str, track: &str) -> Option<bool> {
    let inner = self.lock();
    inner
      .sets
      .get(playlist)
      .map(|set| set.contains(&key(track)))
  }

  /// The mark of `playlist` for `tracks`: all of them in it, some, none, or unknown.
  pub fn mark(&self, playlist: &str, tracks: &[String]) -> Mark {
    let inner = self.lock();
    let Some(set) = inner.sets.get(playlist) else {
      return Mark::Unknown;
    };
    let held = tracks.iter().filter(|uri| set.contains(&key(uri))).count();
    match (held, tracks.len()) {
      (0, _) => Mark::None,
      (n, total) if n == total => Mark::All,
      _ => Mark::Some,
    }
  }

  /// The whole content of `playlist` as just read (or as an open page shows it).
  pub fn set<'a>(&self, playlist: &str, tracks: impl IntoIterator<Item = &'a str>) {
    let mut inner = self.lock();
    inner
      .sets
      .insert(playlist.to_owned(), tracks.into_iter().map(key).collect());
    inner.fresh.insert(playlist.to_owned());
    inner.touch(playlist);
    inner.dirty = true;
  }

  /// The window added `tracks` to a playlist it knows.
  pub fn added<'a>(&self, playlist: &str, tracks: impl IntoIterator<Item = &'a str>) {
    let mut inner = self.lock();
    if let Some(set) = inner.sets.get_mut(playlist) {
      set.extend(tracks.into_iter().map(key));
      inner.dirty = true;
      inner.touch(playlist);
    }
  }

  /// A removal took `tracks` out of a playlist it knows (every occurrence).
  pub fn removed<'a>(&self, playlist: &str, tracks: impl IntoIterator<Item = &'a str>) {
    let mut inner = self.lock();
    if let Some(set) = inner.sets.get_mut(playlist) {
      for track in tracks {
        set.remove(&key(track));
      }
      inner.dirty = true;
      inner.touch(playlist);
    }
  }

  /// The playlist is gone (deleted): the record forgets what it held.
  pub fn forget(&self, playlist: &str) {
    let mut inner = self.lock();
    inner.sets.remove(playlist);
    inner.used.retain(|held| held != playlist);
    inner.priority.retain(|held| held != playlist);
    inner.fresh.remove(playlist);
    inner.dirty = true;
  }

  /// The playlists the picker lists now: they are read before the others.
  pub fn want(&self, playlists: impl IntoIterator<Item = String>) {
    let mut inner = self.lock();
    inner.priority = playlists.into_iter().collect();
  }

  /// The playlist to read now, if one is due: a wanted one first, else one of the user's own
  /// (`editable`) the record does not hold yet; none that was read this session already.
  pub fn next(&self, now: Instant, busy: bool, editable: &[String]) -> Option<String> {
    let mut inner = self.lock();
    let Inner {
      sets,
      priority,
      backfill,
      fresh,
      ..
    } = &mut *inner;
    let wanted = priority
      .iter()
      .filter(|uri| !fresh.contains(*uri))
      .chain(editable.iter().filter(|uri| !sets.contains_key(*uri)))
      .map(String::as_str);
    backfill.next(now, busy, wanted, |uri| fresh.contains(uri))
  }

  /// The read of `playlist` ended.
  pub fn done(&self, playlist: &str, outcome: &Outcome, now: Instant) {
    self.lock().backfill.done(playlist, outcome, now);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn uris(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
  }

  #[test]
  fn a_playlist_is_unknown_until_read_then_marks_all_some_or_none() {
    let record = Membership::default();
    let tracks = uris(&["t:a", "t:b"]);
    assert_eq!(record.mark("p", &tracks), Mark::Unknown);
    record.set("p", ["t:a", "t:b", "t:c"]);
    assert_eq!(record.mark("p", &tracks), Mark::All);
    assert_eq!(record.mark("p", &uris(&["t:a", "t:z"])), Mark::Some);
    assert_eq!(record.mark("p", &uris(&["t:z"])), Mark::None);
    assert_eq!(record.contains("p", "t:c"), Some(true));
    assert_eq!(record.contains("other", "t:c"), None);
  }

  #[test]
  fn own_adds_and_removals_update_a_known_playlist_at_once_and_skip_an_unknown_one() {
    let record = Membership::default();
    record.set("p", ["t:a"]);
    record.added("p", ["t:b"]);
    assert_eq!(record.contains("p", "t:b"), Some(true));
    record.removed("p", ["t:a"]);
    assert_eq!(record.contains("p", "t:a"), Some(false));
    record.added("never read", ["t:x"]);
    assert_eq!(record.contains("never read", "t:x"), None);
  }

  #[test]
  fn the_record_is_bounded_and_forgets_the_playlist_used_longest_ago() {
    let record = Membership::default();
    for n in 0..MAX_PLAYLISTS + 5 {
      record.set(&format!("p{n}"), ["t:a"]);
    }
    assert_eq!(record.contains("p0", "t:a"), None);
    assert_eq!(
      record.contains(&format!("p{}", MAX_PLAYLISTS + 4), "t:a"),
      Some(true)
    );
  }

  #[test]
  fn the_picker_playlists_are_read_first_then_the_unknown_own_ones_once_each() {
    let record = Membership::default();
    let own = uris(&["p:1", "p:2", "p:3"]);
    record.set("p:1", ["t:a"]);
    record.want(uris(&["p:3"]));
    let mut now = Instant::now();
    let first = record.next(now, false, &own).expect("one is due");
    assert_eq!(first, "p:3");
    record.done(&first, &Outcome::Read, now);
    record.set(&first, ["t:a"]);
    assert_eq!(
      record.next(now, false, &own),
      None,
      "paced: not within a second"
    );
    now += super::super::backfill::EVERY;
    assert_eq!(record.next(now, false, &own).as_deref(), Some("p:2"));
  }

  #[test]
  fn the_record_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let pages = Arc::new(Pages::open(
      dir.path().to_path_buf(),
      1 << 20,
      std::time::Duration::ZERO,
    ));
    let record = Membership::default();
    record.load(&pages);
    record.set("p", ["t:a"]);
    record.save_if_dirty();
    pages.flush();
    let again = Membership::default();
    again.load(&pages);
    assert_eq!(again.contains("p", "t:a"), Some(true));
  }
}
