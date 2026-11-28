//! What the window shows of a playlist edit before the engine's answer: the moved or inserted
//! rows already in place and the new name already on its title, so nothing flickers while the
//! request is on its way. The engine's own reload replaces them. The same edits are the offline
//! echo. Pure functions on the model, tested without a window.

use super::link::Call;
use super::model::{CollectionView, Kind, Node, Snapshot};
use crate::core::plugin_api::TrackInfo;
use std::sync::Arc;

/// `count` items from `from` go to the gap `insert_before` (an index into the list as it is
/// now). Out-of-range or no-op moves change nothing.
pub fn move_block<T>(items: &mut Vec<T>, from: usize, count: usize, insert_before: usize) {
  if count == 0 || from + count > items.len() || insert_before > items.len() {
    return;
  }
  if insert_before >= from && insert_before <= from + count {
    return;
  }
  let block: Vec<T> = items.drain(from..from + count).collect();
  let at = if insert_before > from {
    insert_before - count
  } else {
    insert_before
  };
  for (n, item) in block.into_iter().enumerate() {
    items.insert(at + n, item);
  }
}

/// The rows of an open playlist after a move; the positions stay 0..n as the list is whole.
pub fn apply_move(view: &mut CollectionView, from: usize, count: usize, insert_before: usize) {
  move_block(&mut view.tracks, from, count, insert_before);
}

/// The rows of an open playlist after an insert at `at`.
pub fn apply_insert(view: &mut CollectionView, at: usize, tracks: &[TrackInfo]) {
  let at = at.min(view.tracks.len());
  for (n, track) in tracks.iter().enumerate() {
    view.tracks.insert(at + n, track.clone());
  }
  if let Some(positions) = view.positions.as_mut() {
    let len = view.tracks.len();
    *positions = (0..len).collect();
  }
  view.total = view
    .total
    .saturating_add(u32::try_from(tracks.len()).unwrap_or(u32::MAX));
}

fn rename_node(nodes: &mut [Node], uri: &str, name: &str) {
  for node in nodes {
    if node.card.uri == uri {
      node.card.name = name.to_owned();
    }
    rename_node(&mut node.children, uri, name);
  }
}

/// Applies the visible part of `call` to the snapshot. `lookup` finds a track by uri for an
/// insert (the dragged rows came from somewhere the window knows).
pub fn optimistic(
  snapshot: &mut Snapshot,
  call: &Call,
  lookup: impl Fn(&Snapshot, &str) -> Option<TrackInfo>,
) {
  match call {
    Call::MovePlaylistItems {
      playlist,
      from,
      count,
      insert_before,
      ..
    } => on_playlist(snapshot, playlist, |view| {
      apply_move(view, *from, *count, *insert_before)
    }),
    Call::AddTracksAt {
      playlist,
      uris,
      position,
    } => {
      let tracks: Vec<TrackInfo> = uris
        .iter()
        .filter_map(|uri| lookup(snapshot, uri))
        .collect();
      if tracks.len() == uris.len() {
        on_playlist(snapshot, playlist, |view| {
          apply_insert(view, *position, &tracks)
        });
      }
    }
    Call::RenamePlaylist { playlist, name } => {
      let library = Arc::make_mut(&mut snapshot.library);
      rename_node(&mut library.playlists, playlist, name);
      on_playlist(snapshot, playlist, |view| view.title = name.clone());
    }
    Call::RemoveFromPlaylist { playlist, uris, .. } => on_playlist(snapshot, playlist, |view| {
      let gone: Vec<usize> = view
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track.uri.as_ref().is_some_and(|uri| uris.contains(uri)))
        .map(|(at, _)| at)
        .collect();
      for at in gone.into_iter().rev() {
        view.tracks.remove(at);
        view.total = view.total.saturating_sub(1);
      }
      if let Some(positions) = view.positions.as_mut() {
        *positions = (0..view.tracks.len()).collect();
      }
    }),
    Call::QueueNext(tracks) => {
      let queue = Arc::make_mut(&mut snapshot.queue);
      for track in tracks.iter().rev() {
        queue.native.insert(0, track.clone());
      }
    }
  }
}

/// Runs `edit` on the open playlist (the engine's slot and the page snapshots from disk) that is
/// `playlist`.
fn on_playlist(snapshot: &mut Snapshot, playlist: &str, mut edit: impl FnMut(&mut CollectionView)) {
  let is = |view: &CollectionView| view.kind == Kind::Playlist && view.key == playlist;
  let collections = Arc::make_mut(&mut snapshot.collections);
  if let Some(held) = collections.playlist.as_mut().filter(|view| is(view)) {
    edit(Arc::make_mut(held));
  }
  let cached = Arc::make_mut(&mut snapshot.cached);
  for held in cached.iter_mut().filter(|held| is(&held.view)) {
    edit(Arc::make_mut(&mut held.view));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
  }

  #[test]
  fn a_block_moves_down_to_the_gap_after_it_and_up_to_the_gap_before_it() {
    let mut list = names(&["a", "b", "c", "d", "e"]);
    move_block(&mut list, 0, 2, 4);
    assert_eq!(list, names(&["c", "d", "a", "b", "e"]));
    move_block(&mut list, 3, 2, 0);
    assert_eq!(list, names(&["b", "e", "c", "d", "a"]));
  }

  #[test]
  fn a_move_into_its_own_block_or_out_of_range_changes_nothing() {
    let mut list = names(&["a", "b", "c"]);
    move_block(&mut list, 1, 1, 1);
    move_block(&mut list, 1, 1, 2);
    move_block(&mut list, 2, 2, 0);
    move_block(&mut list, 0, 1, 9);
    move_block(&mut list, 0, 0, 2);
    assert_eq!(list, names(&["a", "b", "c"]));
  }

  #[test]
  fn an_insert_puts_the_tracks_at_the_gap_and_counts_them() {
    let mut view = CollectionView {
      kind: Kind::Playlist,
      key: "p".into(),
      tracks: vec![
        crate::egui_ui::demo::track("a", "x", 1),
        crate::egui_ui::demo::track("b", "x", 2),
      ],
      positions: Some(vec![0, 1]),
      total: 2,
      ..CollectionView::default()
    };
    apply_insert(&mut view, 1, &[crate::egui_ui::demo::track("n", "x", 3)]);
    let titles: Vec<&str> = view.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(titles, ["a", "n", "b"]);
    assert_eq!(view.positions, Some(vec![0, 1, 2]));
    assert_eq!(view.total, 3);
  }
}
