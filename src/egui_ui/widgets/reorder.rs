//! Dragging rows to a new place in their own list: where the dragged rows end up, and the
//! single-item moves that get the engine's list there. Pure functions, tested without a window.
//!
//! The engine moves one item at a time (`Action::MoveQueueItem`: take the item out of `from`,
//! put it back so it sits at index `to`). A drop of several rows, which need not touch each
//! other, is therefore a short sequence of such moves, each one valid on the list the moves
//! before it left behind.

/// One single-item move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
  /// The item, by its index in the list before the drop (its address for the caller's URI).
  pub item: usize,
  pub from: usize,
  pub to: usize,
}

/// The list after the drop: the indices of the items in their new order. `selected` is ascending
/// and without repeats; `gap` is the insertion line, `0..=len`, counted in the list as it is
/// now (the gap above row 0 is 0, below the last row `len`).
pub fn target_order(len: usize, selected: &[usize], gap: usize) -> Vec<usize> {
  let before = selected.iter().filter(|&&row| row < gap).count();
  let rest: Vec<usize> = (0..len).filter(|row| !selected.contains(row)).collect();
  let at = (gap.min(len) - before.min(gap.min(len))).min(rest.len());
  let mut order = rest[..at].to_vec();
  order.extend_from_slice(selected);
  order.extend_from_slice(&rest[at..]);
  order
}

/// Dropping at `gap` leaves everything where it is (the line is inside the selected block or
/// right against it): no insertion line is shown and nothing is sent.
pub fn is_noop(len: usize, selected: &[usize], gap: usize) -> bool {
  target_order(len, selected, gap)
    .iter()
    .enumerate()
    .all(|(at, &row)| at == row)
}

/// The moves that bring the list into [`target_order`]. The rows that go down move first, the
/// last of them first, then the rows that go up, the first of them first: each lands on its
/// final index and the rows already placed keep theirs.
pub fn plan(len: usize, selected: &[usize], gap: usize) -> Vec<Step> {
  let order = target_order(len, selected, gap);
  let first = order
    .iter()
    .position(|row| selected.contains(row))
    .unwrap_or(0);
  let mut working: Vec<usize> = (0..len).collect();
  let mut steps = Vec::new();
  let mut go = |item: usize, to: usize, working: &mut Vec<usize>| {
    let from = working.iter().position(|&row| row == item).unwrap_or(0);
    if from != to {
      steps.push(Step { item, from, to });
      let moved = working.remove(from);
      working.insert(to, moved);
    }
  };
  let down: Vec<(usize, usize)> = selected
    .iter()
    .enumerate()
    .filter(|&(n, &row)| row < first + n)
    .map(|(n, &row)| (row, first + n))
    .collect();
  let up: Vec<(usize, usize)> = selected
    .iter()
    .enumerate()
    .filter(|&(n, &row)| row >= first + n)
    .map(|(n, &row)| (row, first + n))
    .collect();
  for &(item, to) in down.iter().rev() {
    go(item, to, &mut working);
  }
  for &(item, to) in &up {
    go(item, to, &mut working);
  }
  steps
}

/// The insertion gap of a pointer over row `row`: above its middle the line is over the row,
/// below it under the row.
pub fn gap_over(row: usize, below_middle: bool) -> usize {
  row + usize::from(below_middle)
}

/// How far to scroll a frame (in points, positive = towards the top) while a drag is `inside`
/// points from the top edge of a list `height` high, or the mirrored amount at the bottom
/// (negative). The edge zone is `zone` points; beyond it nothing scrolls.
pub fn edge_scroll(inside_top: f32, height: f32, zone: f32, per_frame: f32) -> f32 {
  let inside_bottom = height - inside_top;
  if inside_top < zone {
    per_frame * ((zone - inside_top) / zone).clamp(0.0, 1.0)
  } else if inside_bottom < zone {
    -per_frame * ((zone - inside_bottom) / zone).clamp(0.0, 1.0)
  } else {
    0.0
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn apply(len: usize, steps: &[Step]) -> Vec<usize> {
    let mut list: Vec<usize> = (0..len).collect();
    for step in steps {
      assert_eq!(
        list[step.from], step.item,
        "each step names the item it moves"
      );
      let moved = list.remove(step.from);
      list.insert(step.to, moved);
    }
    list
  }

  #[test]
  fn one_row_moves_down_to_the_line_between_two_rows() {
    // Row 1 to the gap above row 4: it ends up at index 3.
    assert_eq!(target_order(6, &[1], 4), [0, 2, 3, 1, 4, 5]);
    assert_eq!(
      plan(6, &[1], 4),
      [Step {
        item: 1,
        from: 1,
        to: 3
      }]
    );
  }

  #[test]
  fn one_row_moves_up_to_the_very_top_and_down_to_the_very_bottom() {
    assert_eq!(target_order(5, &[3], 0), [3, 0, 1, 2, 4]);
    assert_eq!(plan(5, &[3], 0).len(), 1);
    assert_eq!(target_order(5, &[1], 5), [0, 2, 3, 4, 1]);
    assert_eq!(plan(5, &[1], 5).len(), 1);
  }

  #[test]
  fn a_block_moves_with_its_rows_in_their_relative_order() {
    assert_eq!(target_order(7, &[1, 2], 6), [0, 3, 4, 5, 1, 2, 6]);
    assert_eq!(target_order(7, &[4, 5], 1), [0, 4, 5, 1, 2, 3, 6]);
    assert_eq!(apply(7, &plan(7, &[1, 2], 6)), [0, 3, 4, 5, 1, 2, 6]);
  }

  #[test]
  fn scattered_rows_gather_at_the_line_in_list_order() {
    // Rows 0, 3 and 6 dropped between rows 4 and 5.
    assert_eq!(target_order(8, &[0, 3, 6], 5), [1, 2, 4, 0, 3, 6, 5, 7]);
    assert_eq!(apply(8, &plan(8, &[0, 3, 6], 5)), [1, 2, 4, 0, 3, 6, 5, 7]);
  }

  #[test]
  fn a_drop_inside_or_against_the_selection_changes_nothing() {
    // Rows 2..=3 selected: the lines at 2, 3 and 4 are above, between and below them.
    for gap in [2, 3, 4] {
      assert!(is_noop(6, &[2, 3], gap), "gap {gap}");
      assert!(plan(6, &[2, 3], gap).is_empty(), "gap {gap}");
    }
    assert!(!is_noop(6, &[2, 3], 1));
    assert!(!is_noop(6, &[2, 3], 5));
    // Scattered rows 1 and 3: the line between them (2) does gather them.
    assert!(!is_noop(5, &[1, 3], 2));
    assert!(is_noop(5, &[1], 1) && is_noop(5, &[1], 2));
    assert!(is_noop(3, &[0, 1, 2], 1));
  }

  #[test]
  fn adjacent_blocks_swap_places() {
    // Rows 0..=1 below row 2, then row 2 above them again.
    assert_eq!(target_order(4, &[0, 1], 3), [2, 0, 1, 3]);
    assert_eq!(target_order(4, &[2], 0), [2, 0, 1, 3]);
  }

  #[test]
  fn the_moves_bring_every_list_into_the_target_order_for_every_selection_and_line() {
    for len in 1..=7usize {
      for mask in 1u32..(1 << len) {
        let selected: Vec<usize> = (0..len).filter(|row| mask >> row & 1 == 1).collect();
        for gap in 0..=len {
          let want = target_order(len, &selected, gap);
          let steps = plan(len, &selected, gap);
          assert_eq!(
            apply(len, &steps),
            want,
            "len {len} selected {selected:?} gap {gap}"
          );
          assert!(
            steps.len() <= selected.len(),
            "no more moves than moved rows: {selected:?} gap {gap}"
          );
          assert_eq!(steps.is_empty(), is_noop(len, &selected, gap));
        }
      }
    }
  }

  #[test]
  fn the_line_is_over_a_row_above_its_middle_and_under_it_below() {
    assert_eq!(gap_over(3, false), 3);
    assert_eq!(gap_over(3, true), 4);
  }

  #[test]
  fn a_drag_near_an_edge_scrolls_faster_the_closer_it_is_and_in_the_middle_not_at_all() {
    // A list 300 high with a 40 point zone.
    assert_eq!(edge_scroll(150.0, 300.0, 40.0, 10.0), 0.0);
    assert_eq!(edge_scroll(40.0, 300.0, 40.0, 10.0), 0.0);
    assert_eq!(edge_scroll(20.0, 300.0, 40.0, 10.0), 5.0);
    assert_eq!(edge_scroll(0.0, 300.0, 40.0, 10.0), 10.0);
    assert_eq!(edge_scroll(280.0, 300.0, 40.0, 10.0), -5.0);
    assert_eq!(
      edge_scroll(-30.0, 300.0, 40.0, 10.0),
      10.0,
      "above the list: full speed"
    );
  }
}
