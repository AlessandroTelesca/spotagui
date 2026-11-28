//! Rearranging the Library by drag and drop (sort "Custom order", playlists section only).
//!
//! The pure part decides where a dragged card would land from the pointer's place over a tile
//! ([`spot`]) and which engine move that is ([`plan`]); `library.rs` feeds it the visible cards
//! and draws the insertion line. The drag carries a [`Dragged`] payload, a type of its own: the
//! track drag (`widgets::dnd::Tracks`) and this one never answer each other's targets.

use crate::egui_ui::link::{Call, Command};
use eframe::egui::{pos2, Pos2, Rect};

/// What a drag of a Library card carries (egui's drag payload is keyed by type).
#[derive(Debug, Clone, PartialEq)]
pub struct Dragged {
  pub uri: String,
  pub name: String,
}

/// Where the pointer says the card would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
  /// In the gap before visible card `n` (`n == len` is the end of the level).
  Gap(usize),
  /// Into the folder shown as card `n`.
  Into(usize),
}

/// The spot for the pointer over the tile of card `index`: a folder takes the middle half as
/// "into" and its outer quarters as gaps; any other tile splits at its middle.
pub fn spot(tile: Rect, pointer: Pos2, index: usize, folder: bool) -> Option<Spot> {
  if !tile.contains(pointer) {
    return None;
  }
  let at = (pointer.x - tile.left()) / tile.width().max(1.0);
  Some(if folder {
    if at < 0.25 {
      Spot::Gap(index)
    } else if at > 0.75 {
      Spot::Gap(index + 1)
    } else {
      Spot::Into(index)
    }
  } else if at < 0.5 {
    Spot::Gap(index)
  } else {
    Spot::Gap(index + 1)
  })
}

/// [`spot`] for a row of a vertical list (the left column's Playlists tab): the same split, with
/// the row's top half as the gap before it and its bottom half as the gap after it; a folder
/// row's middle half is "into". The axes are swapped and the horizontal rule is reused.
pub fn spot_in_column(row: Rect, pointer: Pos2, index: usize, folder: bool) -> Option<Spot> {
  let flip = |r: Rect| Rect::from_min_max(pos2(r.top(), r.left()), pos2(r.bottom(), r.right()));
  spot(flip(row), pos2(pointer.y, pointer.x), index, folder)
}

/// The move a drop is: `(before, into)` for `Call::MoveLibraryItem`. `uris` are the visible
/// cards' URIs in order, `level` the folder that is open (`None`: the top level). `None` when the
/// drop changes nothing (a gap next to the card itself) or is refused (a folder onto itself).
pub fn plan(
  uris: &[String],
  dragged: &str,
  spot: Spot,
  level: Option<&str>,
) -> Option<(Option<String>, Option<String>)> {
  match spot {
    Spot::Into(n) => {
      let folder = uris.get(n)?;
      (folder != dragged).then(|| (None, Some(folder.clone())))
    }
    Spot::Gap(n) => {
      let next = uris.get(n);
      let previous = n.checked_sub(1).and_then(|p| uris.get(p));
      if next.is_some_and(|uri| uri == dragged) || previous.is_some_and(|uri| uri == dragged) {
        return None;
      }
      Some(match next {
        Some(uri) => (Some(uri.clone()), None),
        None => (None, level.map(str::to_owned)),
      })
    }
  }
}

/// The command a drop sends.
pub fn command(dragged: &str, before: Option<String>, into: Option<String>) -> Command {
  Command::Call(Call::MoveLibraryItem {
    item: dragged.to_owned(),
    before,
    into,
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui::{pos2, vec2};

  fn tile() -> Rect {
    Rect::from_min_size(pos2(100.0, 0.0), vec2(100.0, 140.0))
  }

  fn uris() -> Vec<String> {
    ["a", "f", "b"].map(String::from).to_vec()
  }

  #[test]
  fn a_row_of_a_column_splits_at_its_middle_from_the_top_and_a_folder_row_has_an_into_zone() {
    let row = Rect::from_min_size(pos2(0.0, 100.0), vec2(250.0, 48.0));
    assert_eq!(
      spot_in_column(row, pos2(30.0, 105.0), 4, false),
      Some(Spot::Gap(4))
    );
    assert_eq!(
      spot_in_column(row, pos2(30.0, 140.0), 4, false),
      Some(Spot::Gap(5))
    );
    assert_eq!(
      spot_in_column(row, pos2(30.0, 105.0), 4, true),
      Some(Spot::Gap(4))
    );
    assert_eq!(
      spot_in_column(row, pos2(30.0, 124.0), 4, true),
      Some(Spot::Into(4))
    );
    assert_eq!(
      spot_in_column(row, pos2(30.0, 146.0), 4, true),
      Some(Spot::Gap(5))
    );
    assert_eq!(spot_in_column(row, pos2(30.0, 99.0), 4, true), None);
  }

  #[test]
  fn a_plain_tile_splits_at_its_middle_and_a_folder_has_an_into_zone() {
    assert_eq!(
      spot(tile(), pos2(120.0, 10.0), 2, false),
      Some(Spot::Gap(2))
    );
    assert_eq!(
      spot(tile(), pos2(180.0, 10.0), 2, false),
      Some(Spot::Gap(3))
    );
    assert_eq!(spot(tile(), pos2(110.0, 10.0), 1, true), Some(Spot::Gap(1)));
    assert_eq!(
      spot(tile(), pos2(150.0, 10.0), 1, true),
      Some(Spot::Into(1))
    );
    assert_eq!(spot(tile(), pos2(190.0, 10.0), 1, true), Some(Spot::Gap(2)));
    assert_eq!(
      spot(tile(), pos2(50.0, 10.0), 1, true),
      None,
      "outside the tile"
    );
  }

  #[test]
  fn a_gap_names_the_card_it_lands_before_and_the_end_names_the_open_folder() {
    assert_eq!(
      plan(&uris(), "b", Spot::Gap(0), None),
      Some((Some("a".into()), None))
    );
    assert_eq!(plan(&uris(), "a", Spot::Gap(3), None), Some((None, None)));
    assert_eq!(
      plan(&uris(), "a", Spot::Gap(3), Some("spotify:folder:1")),
      Some((None, Some("spotify:folder:1".into())))
    );
  }

  #[test]
  fn dropping_next_to_itself_or_a_folder_on_itself_does_nothing() {
    assert_eq!(plan(&uris(), "f", Spot::Gap(1), None), None);
    assert_eq!(plan(&uris(), "f", Spot::Gap(2), None), None);
    assert_eq!(plan(&uris(), "b", Spot::Gap(3), None), None);
    assert_eq!(plan(&uris(), "f", Spot::Into(1), None), None);
  }

  #[test]
  fn dropping_on_a_folder_moves_into_it() {
    assert_eq!(
      plan(&uris(), "a", Spot::Into(1), None),
      Some((None, Some("f".into())))
    );
    assert_eq!(plan(&uris(), "a", Spot::Into(9), None), None);
  }

  #[test]
  fn a_move_is_the_engine_call_with_the_item_and_its_target() {
    assert_eq!(
      command("a", Some("b".into()), None),
      Command::Call(Call::MoveLibraryItem {
        item: "a".into(),
        before: Some("b".into()),
        into: None
      })
    );
  }
}
