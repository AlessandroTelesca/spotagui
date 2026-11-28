//! Which lyric line is current and how far along it is, and the curves the page moves with.
//! Plain numbers in and out, no `egui`, so the rules are tested here. They are the mock's
//! `lyState` (the active line and the progress inside it), `animScroll` (the scroll's ease) and
//! its `--ease` (the lines' fades).

use crate::egui_ui::model::{LyricLine, LyricWord, LyricsView};

/// The longest a line's sweep takes: the mock's `Math.min(8, gap)`.
const SWEEP_MAX_MS: u64 = 8_000;
/// How long the sweep of the last line takes at most, and at least (the mock's `min(6, max(1, …))`).
const LAST_SWEEP_MAX_MS: u64 = 6_000;
const LAST_SWEEP_MIN_MS: u64 = 1_000;

/// The time lyrics are matched at: the playhead minus the user's offset, so a positive offset
/// shows each line later (the mock's `st.pos - st.lyOff`). Negative before the track's start.
pub fn lyric_time(position_ms: u64, offset_ms: i64) -> i64 {
  i64::try_from(position_ms)
    .unwrap_or(i64::MAX)
    .saturating_sub(offset_ms)
}

/// The line that has started: the last one whose time is at or before `time_ms`. None before
/// the first line.
pub fn active_line(lines: &[LyricLine], time_ms: i64) -> Option<usize> {
  lines
    .iter()
    .rposition(|line| i64::try_from(line.at_ms).is_ok_and(|at| at <= time_ms))
}

/// How far along line `active` the song is, 0 to 1: from its own time to the next line's (at
/// most eight seconds, so a long pause does not drag the sweep out). The last line sweeps
/// across what is left of the track, between one and six seconds.
pub fn progress(lines: &[LyricLine], active: usize, time_ms: i64, duration_ms: u64) -> f32 {
  let Some(line) = lines.get(active) else {
    return 0.0;
  };
  let span = sweep_span_ms(lines, active, duration_ms);
  let into = time_ms.saturating_sub(i64::try_from(line.at_ms).unwrap_or(i64::MAX));
  (into as f32 / span.max(1) as f32).clamp(0.0, 1.0)
}

/// How long line `active`'s sweep lasts, in milliseconds (see [`progress`]).
pub fn sweep_span_ms(lines: &[LyricLine], active: usize, duration_ms: u64) -> u64 {
  let Some(line) = lines.get(active) else {
    return 0;
  };
  match lines.get(active + 1) {
    Some(next) => next.at_ms.saturating_sub(line.at_ms).min(SWEEP_MAX_MS),
    None => duration_ms
      .saturating_sub(line.at_ms)
      .clamp(LAST_SWEEP_MIN_MS, LAST_SWEEP_MAX_MS),
  }
}

/// How long the last word of a line fills when the source gives it no end.
const LAST_WORD_MS: u64 = 600;

/// How much of a word-timed line is filled: the first `whole` words completely and the word at
/// index `whole` by `part` (0 to 1). `whole == words.len()` is a finished line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordFill {
  pub whole: usize,
  pub part: f32,
}

/// Which words of a line are sung at `time_ms`, and how far the current one is: a word fills
/// from its `start_ms` to its end (its `end_ms`, else the next word's start, else
/// [`LAST_WORD_MS`] later). Between two words (a gap) the earlier one stays full and the next
/// one is empty; after the last word the whole line is full.
pub fn word_fill(words: &[LyricWord], time_ms: i64) -> WordFill {
  for (i, word) in words.iter().enumerate() {
    let start = i64::try_from(word.start_ms).unwrap_or(i64::MAX);
    let end = word
      .end_ms
      .or_else(|| words.get(i + 1).map(|next| next.start_ms))
      .unwrap_or(word.start_ms + LAST_WORD_MS)
      .max(word.start_ms);
    let end = i64::try_from(end).unwrap_or(i64::MAX);
    if time_ms < start {
      return WordFill {
        whole: i,
        part: 0.0,
      };
    }
    if time_ms < end {
      return WordFill {
        whole: i,
        part: ((time_ms - start) as f32 / (end - start).max(1) as f32).clamp(0.0, 1.0),
      };
    }
  }
  WordFill {
    whole: words.len(),
    part: 0.0,
  }
}

/// The share (0 to 1) of a line's text that `fill` covers, by character count: the edge of the
/// sweep sits at that share of the line's width. Zero for a line without text.
pub fn text_fraction(words: &[LyricWord], fill: WordFill) -> f32 {
  let chars = |word: &LyricWord| word.text.chars().count() as f32;
  let total: f32 = words.iter().map(chars).sum();
  if total <= 0.0 {
    return 0.0;
  }
  let done: f32 = words.iter().take(fill.whole).map(chars).sum();
  let current = words.get(fill.whole).map_or(0.0, chars) * fill.part;
  ((done + current) / total).clamp(0.0, 1.0)
}

/// How far along line `line` the sweep is: by its words when the line has word timing, else by
/// time across the line (see [`progress`]). The flag says it came from words.
pub fn line_progress(
  lyrics: &LyricsView,
  line: usize,
  time_ms: i64,
  duration_ms: u64,
) -> (f32, bool) {
  match lyrics.words.get(line).filter(|words| !words.is_empty()) {
    Some(words) => (text_fraction(words, word_fill(words, time_ms)), true),
    None => (progress(&lyrics.lines, line, time_ms, duration_ms), false),
  }
}

/// The position a click on `line` seeks to: where the line becomes the active one under the
/// offset, a hair past its time (the mock's `+ .01` s). Never negative.
pub fn seek_target(line: &LyricLine, offset_ms: i64) -> u32 {
  let at = i64::try_from(line.at_ms)
    .unwrap_or(i64::MAX)
    .saturating_add(offset_ms)
    .saturating_add(10);
  at.clamp(0, i64::from(u32::MAX)) as u32
}

/// The offset after one step of `delta_ms`, kept to tenths of a second as the mock shows it.
pub fn nudged(offset_ms: i64, delta_ms: i64) -> i64 {
  (offset_ms.saturating_add(delta_ms) + 50).div_euclid(100) * 100
}

/// The offset as the menu writes it: `+0.5 s`, `−1.0 s`, `0.0 s`.
pub fn offset_text(offset_ms: i64) -> String {
  let sign = match offset_ms.signum() {
    1 => "+",
    -1 => "\u{2212}",
    _ => "",
  };
  format!("{sign}{:.1} s", offset_ms.unsigned_abs() as f64 / 1000.0)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at time `t` (0 to 1): the mock's `--ease` is
/// `(.4, 0, .2, 1)`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
  let t = t.clamp(0.0, 1.0);
  let at = |a: f32, b: f32, s: f32| {
    3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s.powi(2) * (1.0 - s) + s.powi(3)
  };
  // Find the curve parameter whose x is `t` by bisection: x is monotonic for these controls.
  let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
  for _ in 0..24 {
    let mid = (lo + hi) / 2.0;
    if at(x1, x2, mid) < t {
      lo = mid;
    } else {
      hi = mid;
    }
  }
  at(y1, y2, (lo + hi) / 2.0)
}

/// The mock's `--ease`, used by the lines' scale and opacity transitions.
pub fn ease(t: f32) -> f32 {
  cubic_bezier(0.4, 0.0, 0.2, 1.0, t)
}

/// The mock's scroll ease (`animScroll`): cubic in and out.
pub fn ease_in_out_cubic(t: f32) -> f32 {
  let k = t.clamp(0.0, 1.0);
  if k < 0.5 {
    4.0 * k * k * k
  } else {
    1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn lines(times: &[u64]) -> Vec<LyricLine> {
    times
      .iter()
      .map(|at_ms| LyricLine {
        at_ms: *at_ms,
        text: format!("line at {at_ms}"),
      })
      .collect()
  }

  #[test]
  fn the_active_line_is_none_before_the_first_one_and_the_last_started_after() {
    let l = lines(&[1000, 5000, 9000]);
    assert_eq!(active_line(&l, -50), None);
    assert_eq!(active_line(&l, 0), None);
    assert_eq!(active_line(&l, 999), None);
    assert_eq!(active_line(&l, 3000), Some(0));
    assert_eq!(active_line(&l, 8999), Some(1));
    assert_eq!(active_line(&l, 99_000), Some(2), "after the last line");
    assert_eq!(active_line(&[], 5), None);
  }

  #[test]
  fn a_line_is_active_exactly_at_its_own_timestamp() {
    let l = lines(&[1000, 5000, 9000]);
    assert_eq!(active_line(&l, 1000), Some(0));
    assert_eq!(active_line(&l, 5000), Some(1));
    assert_eq!(active_line(&l, 4999), Some(0));
  }

  #[test]
  fn progress_runs_from_zero_to_one_between_this_lines_time_and_the_next() {
    let l = lines(&[1000, 5000, 9000]);
    assert_eq!(progress(&l, 0, 1000, 60_000), 0.0);
    assert!((progress(&l, 0, 3000, 60_000) - 0.5).abs() < 1e-6);
    assert!((progress(&l, 0, 4000, 60_000) - 0.75).abs() < 1e-6);
    assert_eq!(progress(&l, 0, 5000, 60_000), 1.0);
    // Clamped on both sides.
    assert_eq!(progress(&l, 0, 100, 60_000), 0.0);
    assert_eq!(progress(&l, 0, 30_000, 60_000), 1.0);
  }

  #[test]
  fn a_long_gap_sweeps_in_eight_seconds_not_across_the_whole_gap() {
    let l = lines(&[0, 40_000]);
    assert!((progress(&l, 0, 4000, 60_000) - 0.5).abs() < 1e-6);
    assert_eq!(progress(&l, 0, 8000, 60_000), 1.0);
  }

  #[test]
  fn the_last_line_sweeps_across_what_is_left_of_the_track_between_one_and_six_seconds() {
    let l = lines(&[1000, 5000, 9000]);
    // 3 s left: the sweep takes 3 s.
    assert!((progress(&l, 2, 10_500, 12_000) - 0.5).abs() < 1e-6);
    // 30 s left: capped at 6 s.
    assert!((progress(&l, 2, 12_000, 39_000) - 0.5).abs() < 1e-6);
    // Nothing left (the length is unknown): one second.
    assert!((progress(&l, 2, 9500, 0) - 0.5).abs() < 1e-6);
  }

  #[test]
  fn the_offset_shifts_both_the_active_line_and_the_progress() {
    let l = lines(&[1000, 5000, 9000]);
    // Position 5500: line 1 has run 500 ms of its 4000.
    let t = lyric_time(5500, 0);
    assert_eq!(active_line(&l, t), Some(1));
    assert!((progress(&l, 1, t, 60_000) - 0.125).abs() < 1e-6);
    // A positive offset shows lyrics later: the same position is still in line 0, nearly done.
    let later = lyric_time(5500, 1000);
    assert_eq!(later, 4500);
    assert_eq!(active_line(&l, later), Some(0));
    assert!((progress(&l, 0, later, 60_000) - 0.875).abs() < 1e-6);
    // A negative one shows them earlier: line 2 is already on.
    let earlier = lyric_time(5500, -4000);
    assert_eq!(earlier, 9500);
    assert_eq!(active_line(&l, earlier), Some(2));
    // Before the start of the track the time is negative, not wrapped.
    assert_eq!(lyric_time(200, 1000), -800);
  }

  #[test]
  fn a_click_seeks_to_where_the_line_becomes_active_under_the_offset() {
    let l = lines(&[1000, 5000]);
    assert_eq!(seek_target(&l[1], 0), 5010);
    // With lyrics shown 0.5 s later the song must be 0.5 s further on for the line to be current.
    assert_eq!(seek_target(&l[1], 500), 5510);
    // The line is then active at that position.
    let t = lyric_time(u64::from(seek_target(&l[1], 500)), 500);
    assert_eq!(active_line(&l, t), Some(1));
    assert_eq!(seek_target(&l[0], -5000), 0, "never before the start");
  }

  #[test]
  fn the_offset_steps_in_tenths_and_prints_with_a_sign() {
    assert_eq!(nudged(0, 500), 500);
    assert_eq!(nudged(500, -1000), -500);
    assert_eq!(nudged(0, 0), 0);
    assert_eq!(offset_text(0), "0.0 s");
    assert_eq!(offset_text(500), "+0.5 s");
    assert_eq!(offset_text(-1500), "\u{2212}1.5 s");
  }

  fn word(start: u64, end: Option<u64>, text: &str) -> LyricWord {
    LyricWord {
      start_ms: start,
      end_ms: end,
      text: text.to_owned(),
    }
  }

  fn three() -> Vec<LyricWord> {
    vec![
      word(1000, Some(1400), "one "),
      word(1500, Some(2000), "two "),
      word(2000, None, "three"),
    ]
  }

  fn fill(whole: usize, part: f32) -> WordFill {
    WordFill { whole, part }
  }

  #[test]
  fn a_word_fills_smoothly_over_its_own_duration() {
    let w = three();
    assert_eq!(word_fill(&w, 500), fill(0, 0.0));
    assert_eq!(word_fill(&w, 1000), fill(0, 0.0));
    assert_eq!(word_fill(&w, 1200), fill(0, 0.5));
    assert_eq!(word_fill(&w, 1750), fill(1, 0.5));
  }

  #[test]
  fn in_a_gap_between_words_the_earlier_is_full_and_the_next_empty() {
    let w = three();
    assert_eq!(word_fill(&w, 1400), fill(1, 0.0));
    assert_eq!(word_fill(&w, 1450), fill(1, 0.0));
  }

  #[test]
  fn the_last_word_without_an_end_fills_in_600_ms_then_the_line_is_full() {
    let w = three();
    assert_eq!(word_fill(&w, 2000), fill(2, 0.0));
    let half = word_fill(&w, 2300);
    assert_eq!(half.whole, 2);
    assert!((half.part - 0.5).abs() < 1e-6);
    assert_eq!(word_fill(&w, 2600), fill(3, 0.0));
    assert_eq!(word_fill(&w, 99_000), fill(3, 0.0));
    assert_eq!(word_fill(&[], 5), fill(0, 0.0));
  }

  #[test]
  fn a_word_without_an_end_ends_where_the_next_word_starts() {
    let w = vec![word(0, None, "a "), word(1000, None, "b")];
    assert_eq!(word_fill(&w, 500), fill(0, 0.5));
  }

  #[test]
  fn the_text_fraction_counts_characters_of_whole_words_and_the_part_of_the_current() {
    let w = three();
    // "one " 4 + "two " 4 + "three" 5 = 13.
    assert_eq!(text_fraction(&w, fill(0, 0.0)), 0.0);
    assert!((text_fraction(&w, fill(1, 0.5)) - 6.0 / 13.0).abs() < 1e-6);
    assert_eq!(text_fraction(&w, fill(3, 0.0)), 1.0);
    assert_eq!(text_fraction(&[], fill(0, 0.0)), 0.0);
  }

  #[test]
  fn a_line_without_words_sweeps_by_time_as_before() {
    let view = LyricsView {
      lines: lines(&[1000, 5000]),
      ..LyricsView::default()
    };
    assert_eq!(line_progress(&view, 0, 3000, 60_000), (0.5, false));
    let timed = LyricsView {
      words: vec![three(), Vec::new()],
      ..view
    };
    let (p, by_words) = line_progress(&timed, 0, 1750, 60_000);
    assert!(by_words && (p - 6.0 / 13.0).abs() < 1e-6);
    assert!(!line_progress(&timed, 1, 5500, 60_000).1);
  }

  #[test]
  fn the_eases_start_at_zero_end_at_one_and_never_go_backwards() {
    for f in [ease, ease_in_out_cubic] {
      assert!(f(0.0).abs() < 1e-3);
      assert!((f(1.0) - 1.0).abs() < 1e-3);
      let mut last = 0.0;
      for step in 0..=100 {
        let v = f(step as f32 / 100.0);
        assert!(v >= last - 1e-4, "{v} after {last}");
        last = v;
      }
    }
    // The mock's `--ease` leaves slowly and arrives slowly.
    assert!(ease(0.1) < 0.1 && ease(0.9) > 0.9);
    assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
  }
}
