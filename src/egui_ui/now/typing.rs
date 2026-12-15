//! The text of the playing track changes by typing: on a track change the old title and artists
//! lose one character per 10 ms from the end, then the new ones are typed one character per
//! 10 ms. Both lines delete at the same time and each starts typing only once both old texts are
//! gone, so the line with the shorter old text waits empty. A change in the middle continues from
//! the text that is shown. Characters are counted as clusters (a base with its combining marks,
//! a joined emoji sequence stays whole). The layout never depends on the shown text: lines keep
//! their height and the callers size by the final text.

use eframe::egui::{Context, Id};
use std::time::Duration;

/// How long one character takes, deleting or typing.
pub const STEP: f64 = 0.010;

/// The clusters of `text`: a character with the marks, joiners and modifiers that belong to it.
fn clusters(text: &str) -> Vec<&str> {
  let mut out = Vec::new();
  let mut start = 0;
  let mut after_joiner = false;
  for (at, ch) in text.char_indices() {
    let joins = matches!(
      ch,
      '\u{200d}' | '\u{fe0e}' | '\u{fe0f}' | '\u{0300}'..='\u{036f}' | '\u{1f3fb}'..='\u{1f3ff}'
    ) || after_joiner;
    if at > start && !joins {
      out.push(&text[start..at]);
      start = at;
    }
    after_joiner = ch == '\u{200d}';
  }
  if start < text.len() {
    out.push(&text[start..]);
  }
  out
}

/// How many characters a text counts.
pub fn len(text: &str) -> usize {
  clusters(text).len()
}

/// The first `count` characters of `text`.
fn prefix(text: &str, count: usize) -> String {
  clusters(text).into_iter().take(count).collect()
}

/// What a line shows `elapsed` seconds after its change began. `gate` is how many characters
/// the deleting phase lasts (the longest old text of any line): this line's old text is gone by
/// then or earlier, and typing starts only after it. A line whose text did not change just shows it.
pub fn frame(old: &str, new: &str, gate: usize, elapsed: f64) -> String {
  if old == new {
    return new.to_owned();
  }
  let steps = (elapsed.max(0.0) / STEP + 1e-9).floor() as usize;
  if steps < gate {
    return prefix(old, len(old).saturating_sub(steps));
  }
  prefix(new, steps - gate)
}

/// The two lines' state across frames.
#[derive(Debug, Clone, Default, PartialEq)]
struct Typing {
  /// The texts the change started from (what was shown at that moment).
  from: (String, String),
  /// The texts to arrive at.
  to: (String, String),
  began: f64,
  seen: bool,
}

impl Typing {
  /// The deleting phase's length in characters: the longest text that has to go.
  fn gate(&self) -> usize {
    let title = if self.from.0 == self.to.0 {
      0
    } else {
      len(&self.from.0)
    };
    let artists = if self.from.1 == self.to.1 {
      0
    } else {
      len(&self.from.1)
    };
    title.max(artists)
  }

  /// How many seconds the whole change takes.
  fn total(&self) -> f64 {
    let typed = |from: &str, to: &str| if from == to { 0 } else { len(to) };
    let steps = self.gate() + typed(&self.from.0, &self.to.0).max(typed(&self.from.1, &self.to.1));
    steps as f64 * STEP
  }

  fn shown(&self, now: f64) -> (String, String) {
    let elapsed = now - self.began;
    let gate = self.gate();
    (
      frame(&self.from.0, &self.to.0, gate, elapsed),
      frame(&self.from.1, &self.to.1, gate, elapsed),
    )
  }

  /// Advances to `title` and `artists` at `now`: the texts to show, and whether the change is
  /// still running.
  fn step(&mut self, title: &str, artists: &str, now: f64, snap: bool) -> ((String, String), bool) {
    let want = (title.to_owned(), artists.to_owned());
    if !self.seen {
      // The first text of the window is there at once.
      *self = Typing {
        from: want.clone(),
        to: want.clone(),
        began: now,
        seen: true,
      };
    } else if self.to != want {
      let empty = want.0.is_empty() && want.1.is_empty();
      let from = self.shown(now);
      // `snap`: the change happened while the window was hidden (`link::snapping`).
      if empty
        || snap
        || (from.0.is_empty() && from.1.is_empty() && self.to.0.is_empty() && self.to.1.is_empty())
      {
        // Nothing playing, or a first track after nothing: no typing.
        *self = Typing {
          from: want.clone(),
          to: want.clone(),
          began: now,
          seen: true,
        };
      } else {
        *self = Typing {
          from,
          to: want,
          began: now,
          seen: true,
        };
      }
    }
    let elapsed = now - self.began;
    if elapsed + 1e-9 >= self.total() {
      // Over: what is shown is the target, and nothing is asked for any more.
      self.from = self.to.clone();
      return (self.to.clone(), false);
    }
    (self.shown(now), true)
  }
}

/// The title and the artist line as they show right now. Safe to call from every place that
/// shows them in one frame (the left column, the bar): the state is the window's, keyed on the
/// context, and asks for a repaint in 10 ms only while the change runs.
pub fn visible(ctx: &Context, title: &str, artists: &str) -> (String, String) {
  let id = Id::unique("playing-typing");
  let now = ctx.input(|input| input.time);
  let mut state: Typing = ctx.data(|data| data.get_temp(id)).unwrap_or_default();
  let snap = crate::egui_ui::link::snapping(ctx);
  let (shown, running) = state.step(title, artists, now, snap);
  ctx.data_mut(|data| data.insert_temp(id, state));
  if running {
    ctx.request_repaint_after(Duration::from_secs_f64(STEP));
  }
  shown
}

#[cfg(test)]
mod tests {
  use super::*;

  /// The text at the `n`th step (10 ms each).
  fn at(old: &str, new: &str, gate: usize, n: usize) -> String {
    frame(old, new, gate, n as f64 * STEP)
  }

  #[test]
  fn the_old_text_loses_one_character_per_10_ms_from_the_end() {
    assert_eq!(at("Hello", "Hi", 5, 0), "Hello");
    assert_eq!(at("Hello", "Hi", 5, 1), "Hell");
    assert_eq!(at("Hello", "Hi", 5, 4), "H");
    assert_eq!(
      frame("Hello", "Hi", 5, 0.0149),
      "Hell",
      "half a step is not a step"
    );
  }

  #[test]
  fn then_the_new_text_is_typed_one_character_per_10_ms() {
    assert_eq!(at("Hello", "Hi", 5, 5), "");
    assert_eq!(at("Hello", "Hi", 5, 6), "H");
    assert_eq!(at("Hello", "Hi", 5, 7), "Hi");
    assert_eq!(at("Hello", "Hi", 5, 500), "Hi");
  }

  #[test]
  fn the_line_with_the_shorter_old_text_waits_empty_until_the_longer_is_gone() {
    // The artist line "Ab" is gone after 2 steps but the title needs 8: it waits, then types.
    let gate = 8;
    assert_eq!(at("Ab", "Xyz", gate, 1), "A");
    assert_eq!(at("Ab", "Xyz", gate, 2), "");
    assert_eq!(at("Ab", "Xyz", gate, 7), "");
    assert_eq!(at("Ab", "Xyz", gate, 8), "");
    assert_eq!(at("Ab", "Xyz", gate, 9), "X");
  }

  #[test]
  fn equal_texts_are_never_animated() {
    assert_eq!(at("Same", "Same", 9, 0), "Same");
    assert_eq!(at("Same", "Same", 9, 5), "Same");
  }

  #[test]
  fn a_joined_emoji_and_a_combining_mark_stay_whole() {
    let family = "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}e\u{301}";
    assert_eq!(len(family), 3);
    assert_eq!(
      prefix(family, 2),
      "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"
    );
    assert_eq!(
      at(family, "", 3, 1),
      "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"
    );
  }

  fn run(typing: &mut Typing, title: &str, artists: &str, now: f64) -> (String, String) {
    typing.step(title, artists, now, false).0
  }

  #[test]
  fn a_change_runs_both_lines_together_and_ends_exactly_on_the_final_texts() {
    let mut typing = Typing::default();
    assert_eq!(
      run(&mut typing, "Old", "Band", 0.0),
      ("Old".into(), "Band".into())
    );
    // New: title "Newer" (5), artists "Ab" (2); old title 3, old artists 4 → delete 4 steps.
    let first = run(&mut typing, "Newer", "Ab", 1.0);
    assert_eq!(first, ("Old".into(), "Band".into()));
    assert_eq!(
      run(&mut typing, "Newer", "Ab", 1.0 + 0.0301),
      ("".into(), "B".into())
    );
    let (shown, running) = typing.step("Newer", "Ab", 1.0 + 0.05, false);
    assert_eq!(
      shown,
      ("N".into(), "A".into()),
      "both lines type once both old texts are gone"
    );
    assert!(running);
    let (shown, running) = typing.step("Newer", "Ab", 1.0 + 0.09, false);
    assert_eq!(shown, ("Newer".into(), "Ab".into()));
    assert!(!running, "ends exactly on the last character");
    let (_, running) = typing.step("Newer", "Ab", 5.0, false);
    assert!(!running, "nothing runs afterwards");
  }

  #[test]
  fn a_change_in_the_middle_deletes_what_is_shown_then_types_the_newest() {
    let mut typing = Typing::default();
    run(&mut typing, "Alpha", "X", 0.0);
    run(&mut typing, "Beta", "X", 1.0);
    // 30 ms in: three characters of "Alpha" are gone, two shown.
    assert_eq!(run(&mut typing, "Beta", "X", 1.03).0, "Al");
    assert_eq!(run(&mut typing, "Gamma", "X", 1.03).0, "Al");
    assert_eq!(run(&mut typing, "Gamma", "X", 1.05).0, "");
    assert_eq!(run(&mut typing, "Gamma", "X", 1.06).0, "G");
  }

  #[test]
  fn nothing_playing_and_the_first_track_are_not_typed() {
    let mut typing = Typing::default();
    assert_eq!(run(&mut typing, "", "", 0.0), ("".into(), "".into()));
    assert_eq!(
      run(&mut typing, "Song", "Band", 1.0),
      ("Song".into(), "Band".into())
    );
    assert_eq!(run(&mut typing, "", "", 2.0), ("".into(), "".into()));
  }

  #[test]
  fn a_change_the_window_was_hidden_for_shows_the_new_text_whole_at_once() {
    let mut typing = Typing::default();
    run(&mut typing, "Old", "Band", 0.0);
    let (shown, running) = typing.step("Newer", "Ab", 600.0, true);
    assert_eq!(shown, ("Newer".into(), "Ab".into()));
    assert!(!running);
  }

  #[test]
  fn typing_running_when_the_window_was_hidden_is_over_on_return() {
    let mut typing = Typing::default();
    run(&mut typing, "Old", "Band", 0.0);
    run(&mut typing, "Newer", "Ab", 1.0);
    let (shown, running) = typing.step("Newer", "Ab", 500.0, false);
    assert_eq!(shown, ("Newer".into(), "Ab".into()));
    assert!(!running);
  }

  #[test]
  fn a_live_change_after_a_long_idle_still_types() {
    let mut typing = Typing::default();
    run(&mut typing, "Old", "Band", 0.0);
    let (shown, running) = typing.step("Newer", "Ab", 900.0, false);
    assert_eq!(shown, ("Old".into(), "Band".into()));
    assert!(running);
  }
}
