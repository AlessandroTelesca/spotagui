//! Track lyrics from Spotify's color-lyrics endpoint.

use super::router::{api_error, retry_read, upstream_error};
use super::session::SpotifySession;
use librespot_core::error::ErrorKind;
use librespot_core::SpotifyId;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;

use crate::core::app::{LyricWord, LyricsColors};

/// Lyrics lines as `(start ms, text)`; the start is `0` on every line when not synced.
#[derive(Debug, PartialEq)]
pub struct SpotifyLyrics {
  pub lines: Vec<(u128, String)>,
  /// True for `LINE_SYNCED` and `SYLLABLE_SYNCED` (every line has a real start).
  pub synced: bool,
  /// The answer's `syncType` verbatim (`UNSYNCED`, `LINE_SYNCED`, ...).
  pub sync_type: String,
  /// One entry per `lines` entry: the line's words with timing, empty when the
  /// answer carries only line timing for it.
  pub words: Vec<Vec<LyricWord>>,
  /// The cover colours Spotify sends with the answer.
  pub colors: Option<LyricsColors>,
}

#[derive(Deserialize)]
struct Response {
  lyrics: Body,
  #[serde(default)]
  colors: Option<Colors>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Colors {
  background: Option<i64>,
  text: Option<i64>,
  highlight_text: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
  sync_type: String,
  #[serde(default)]
  lines: Vec<Line>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
  start_time_ms: String,
  words: String,
  /// `0` or absent when Spotify does not know the end of the line.
  #[serde(default)]
  end_time_ms: Value,
  /// UNVERIFIED shape: `[{"startTimeMs": "1000", "numChars": 3}, ...]` (each
  /// entry covers the next `numChars` characters of `words`). The sample
  /// answers seen so far carry `[]`.
  #[serde(default)]
  syllables: Vec<Value>,
}

/// A number that Spotify may send as a JSON string or a JSON number.
fn number(value: &Value) -> Option<u64> {
  match value {
    Value::String(text) => text.trim().parse().ok(),
    Value::Number(number) => number.as_u64(),
    _ => None,
  }
}

/// The timed words of one line from its `syllables`, cut out of `words` by
/// `numChars` (or taken from a `text`/`words` field when an entry has one).
/// An entry's end is the next entry's start, the last one's the line's
/// `endTimeMs` when it is later than its start. A malformed entry drops all
/// words of the line (the line itself stays).
fn line_words(line: &Line) -> Vec<LyricWord> {
  let chars: Vec<char> = line.words.chars().collect();
  let mut at = 0usize;
  let mut out: Vec<LyricWord> = Vec::new();
  for entry in &line.syllables {
    let Some(start_ms) = entry.get("startTimeMs").and_then(number) else {
      return Vec::new();
    };
    let text = match entry
      .get("text")
      .or_else(|| entry.get("words"))
      .and_then(Value::as_str)
    {
      Some(text) => text.to_string(),
      None => {
        let count = entry.get("numChars").and_then(number).unwrap_or(0) as usize;
        let end = (at + count).min(chars.len());
        let text: String = chars[at..end].iter().collect();
        at = end;
        text
      }
    };
    out.push(LyricWord {
      start_ms,
      end_ms: None,
      text,
    });
  }
  for i in 0..out.len() {
    out[i].end_ms = out.get(i + 1).map(|next| next.start_ms);
  }
  let line_end = number(&line.end_time_ms).filter(|end| *end > 0);
  if let Some(last) = out.last_mut() {
    last.end_ms = line_end.filter(|end| *end > last.start_ms);
  }
  out
}

/// The color-lyrics JSON of one track, or `null` when Spotify has none for it.
pub async fn track_lyrics(session: &SpotifySession, id: &str) -> anyhow::Result<Value> {
  let track = SpotifyId::from_base62(id)
    .map_err(|_| api_error(StatusCode::BAD_REQUEST, "Invalid track id"))?;
  let spclient = session.session().spclient();
  match retry_read(|| spclient.get_lyrics(&track)).await {
    Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
    Err(error) if error.kind == ErrorKind::NotFound => Ok(Value::Null),
    Err(error) => Err(upstream_error(error)),
  }
}

pub fn parse_lyrics(value: Value) -> Option<SpotifyLyrics> {
  let response = serde_json::from_value::<Response>(value).ok()?;
  let colors = response_colors(response.colors);
  let body = response.lyrics;
  let synced = matches!(
    body.sync_type.as_str(),
    "LINE_SYNCED" | "SYLLABLE_SYNCED"
  );
  let mut lines: Vec<(u128, String)> = Vec::new();
  let mut words: Vec<Vec<LyricWord>> = Vec::new();
  for line in body.lines {
    let start = if synced {
      match line.start_time_ms.parse() {
        Ok(start) => start,
        Err(_) => continue,
      }
    } else {
      0
    };
    words.push(if synced {
      line_words(&line)
    } else {
      Vec::new()
    });
    lines.push((start, line.words));
  }
  let has_text = lines.iter().any(|(_, words)| !words.trim().is_empty());
  has_text.then_some(SpotifyLyrics {
    lines,
    synced,
    sync_type: body.sync_type,
    words,
    colors,
  })
}

/// Spotify sends the colours as signed 32-bit ARGB integers; all three or none.
fn response_colors(colors: Option<Colors>) -> Option<LyricsColors> {
  let colors = colors?;
  let argb = |value: i64| value as i32 as u32;
  Some(LyricsColors {
    background: argb(colors.background?),
    text: argb(colors.text?),
    highlight_text: argb(colors.highlight_text?),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn body(sync_type: &str, lines: &str) -> Value {
    format!(r#"{{"lyrics":{{"syncType":"{sync_type}","lines":[{lines}],"provider":"MusixMatch"}},"colors":{{}}}}"#)
      .parse()
      .unwrap()
  }

  #[test]
  fn line_synced_lyrics_keep_their_start_times() {
    let json = body(
      "LINE_SYNCED",
      r#"{"startTimeMs":"960","words":"One more time","syllables":[],"endTimeMs":"0"},
         {"startTimeMs":"4210","words":"♪","syllables":[],"endTimeMs":"0"}"#,
    );
    assert_eq!(
      parse_lyrics(json),
      Some(SpotifyLyrics {
        lines: vec![(960, "One more time".into()), (4210, "♪".into())],
        synced: true,
        sync_type: "LINE_SYNCED".into(),
        words: vec![Vec::new(), Vec::new()],
        colors: None,
      })
    );
  }

  #[test]
  fn syllable_timing_becomes_words_and_the_colours_are_kept() {
    let json: Value = r#"{"lyrics":{"syncType":"SYLLABLE_SYNCED","lines":[
        {"startTimeMs":"1000","endTimeMs":"2500","words":"One more",
         "syllables":[{"startTimeMs":"1000","numChars":4},{"startTimeMs":"1600","numChars":4}]}]},
        "colors":{"background":-16711936,"text":-1,"highlightText":-16777216}}"#
      .parse()
      .unwrap();
    let lyrics = parse_lyrics(json).unwrap();
    assert!(lyrics.synced);
    assert_eq!(lyrics.sync_type, "SYLLABLE_SYNCED");
    let word = |start_ms, end_ms, text: &str| LyricWord {
      start_ms,
      end_ms,
      text: text.into(),
    };
    assert_eq!(
      lyrics.words,
      vec![vec![
        word(1000, Some(1600), "One "),
        word(1600, Some(2500), "more")
      ]]
    );
    assert_eq!(
      lyrics.colors,
      Some(LyricsColors {
        background: 0xFF00FF00,
        text: 0xFFFFFFFF,
        highlight_text: 0xFF000000,
      })
    );
  }

  #[test]
  fn a_broken_syllable_entry_drops_the_words_but_keeps_the_line() {
    let json = body(
      "LINE_SYNCED",
      r#"{"startTimeMs":"1000","words":"hi","syllables":[{"numChars":2}]}"#,
    );
    let lyrics = parse_lyrics(json).unwrap();
    assert_eq!(lyrics.lines, vec![(1000, "hi".into())]);
    assert!(lyrics.words[0].is_empty());
    assert_eq!(lyrics.colors, None);
  }

  #[test]
  fn unsynced_lyrics_are_marked_unsynced() {
    let json = body(
      "UNSYNCED",
      r#"{"startTimeMs":"0","words":"first"},{"startTimeMs":"0","words":"second"}"#,
    );
    let lyrics = parse_lyrics(json).unwrap();
    assert!(!lyrics.synced);
    assert_eq!(
      lyrics.lines,
      vec![(0, "first".into()), (0, "second".into())]
    );
  }

  #[test]
  fn empty_lines_or_a_missing_track_mean_no_lyrics() {
    assert_eq!(parse_lyrics(body("LINE_SYNCED", "")), None);
    assert_eq!(parse_lyrics(Value::Null), None);
  }

  #[test]
  fn only_blank_lines_mean_no_lyrics_but_a_blank_gap_stays() {
    let blank = body("UNSYNCED", r#"{"startTimeMs":"0","words":" "}"#);
    assert_eq!(parse_lyrics(blank), None);

    let with_gap = body(
      "LINE_SYNCED",
      r#"{"startTimeMs":"1000","words":"one"},{"startTimeMs":"2000","words":""}"#,
    );
    assert_eq!(parse_lyrics(with_gap).unwrap().lines.len(), 2);
  }

  #[test]
  fn a_malformed_start_time_drops_only_that_line() {
    let json = body(
      "LINE_SYNCED",
      r#"{"startTimeMs":"x","words":"bad"},{"startTimeMs":"1500","words":"good"}"#,
    );
    assert_eq!(
      parse_lyrics(json).unwrap().lines,
      vec![(1500, "good".into())]
    );
  }
}
