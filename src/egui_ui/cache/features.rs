//! The sound features Smart DJ fetched (tempo, key, loudness ...), kept between sessions so a
//! playlist is not analysed twice. One JSON page (`features.json`) next to the others, at most
//! [`CAP`] tracks; the engine's cache is seeded from it at start (`App::seed_track_features`).
//! Why a cap by count: an entry is a few dozen bytes, so 20 000 tracks stay well under a megabyte.

use super::pages::{PageKey, Pages};
use crate::core::smart_order::TrackFeatures;
use std::collections::HashSet;

/// The most tracks kept; the oldest go first.
pub const CAP: usize = 20_000;

pub type Entries = Vec<(String, TrackFeatures)>;

/// What was saved before.
pub fn load(pages: &Pages) -> Entries {
  pages.load(&PageKey::Features).unwrap_or_default()
}

/// Saves `entries`, the old ones first, capped.
pub fn store(pages: &Pages, entries: &Entries) {
  pages.store(&PageKey::Features, entries);
}

/// The tracks Spotify has no analysis for, saved so they are not asked again every start.
pub fn load_missing(pages: &Pages) -> Vec<String> {
  pages.load(&PageKey::FeaturesMissing).unwrap_or_default()
}

/// Saves the "no analysis" tracks, the newest [`CAP`].
pub fn store_missing(pages: &Pages, uris: &[String]) {
  let from = uris.len().saturating_sub(CAP);
  pages.store(&PageKey::FeaturesMissing, &uris[from..].to_vec());
}

/// `old` with `uris` added once each, only the newest `cap` kept.
pub fn merge_missing(old: Vec<String>, uris: Vec<String>, cap: usize) -> Vec<String> {
  let fresh: HashSet<&str> = uris.iter().map(String::as_str).collect();
  let mut out: Vec<String> = old
    .into_iter()
    .filter(|u| !fresh.contains(u.as_str()))
    .collect();
  out.extend(uris);
  let extra = out.len().saturating_sub(cap);
  out.drain(..extra);
  out
}

/// `old` with `new` added: a track in both takes the new answer and moves to the newest end; only
/// the newest `cap` stay.
pub fn merge(old: Entries, new: Entries, cap: usize) -> Entries {
  let fresh: HashSet<&str> = new.iter().map(|(uri, _)| uri.as_str()).collect();
  let mut out: Entries = old
    .into_iter()
    .filter(|(uri, _)| !fresh.contains(uri.as_str()))
    .collect();
  out.extend(new);
  let extra = out.len().saturating_sub(cap);
  out.drain(..extra);
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  fn entry(uri: &str, tempo: f32) -> (String, TrackFeatures) {
    (
      uri.to_owned(),
      TrackFeatures {
        tempo: Some(tempo),
        ..TrackFeatures::default()
      },
    )
  }

  #[test]
  fn entries_survive_a_json_round_trip() {
    let entries = vec![entry("a", 120.0), entry("b", 90.5)];
    let text = serde_json::to_string(&entries).unwrap();
    let back: Entries = serde_json::from_str(&text).unwrap();
    assert_eq!(back, entries);
  }

  #[test]
  fn a_new_answer_replaces_the_old_and_goes_last() {
    let merged = merge(
      vec![entry("a", 100.0), entry("b", 110.0)],
      vec![entry("a", 128.0), entry("c", 90.0)],
      10,
    );
    let uris: Vec<&str> = merged.iter().map(|(uri, _)| uri.as_str()).collect();
    assert_eq!(uris, ["b", "a", "c"]);
    assert_eq!(merged[1].1.tempo, Some(128.0));
  }

  #[test]
  fn the_cap_drops_the_oldest_entries() {
    let old: Entries = (0..5).map(|i| entry(&format!("o{i}"), 100.0)).collect();
    let new: Entries = (0..3).map(|i| entry(&format!("n{i}"), 100.0)).collect();
    let merged = merge(old, new, 6);
    let uris: Vec<&str> = merged.iter().map(|(uri, _)| uri.as_str()).collect();
    assert_eq!(uris, ["o2", "o3", "o4", "n0", "n1", "n2"]);
    assert_eq!(CAP, 20_000);
  }

  #[test]
  fn missing_tracks_merge_once_and_keep_the_newest() {
    let merged = merge_missing(
      vec!["a".into(), "b".into()],
      vec!["b".into(), "c".into()],
      3,
    );
    assert_eq!(merged, ["a", "b", "c"]);
    assert_eq!(merge_missing(merged, vec!["d".into()], 3), ["b", "c", "d"]);
    assert!(load_missing(&Pages::disabled()).is_empty());
  }

  #[test]
  fn an_old_features_file_without_missing_entries_still_loads() {
    // The format of `features.json` is unchanged: a list of (uri, features) pairs.
    let old = r#"[["spotify:track:a",{"tempo":120.0,"key":null,"mode":null,"loudness":null,"energy":null,"valence":null,"danceability":null,"time_signature":null}]]"#;
    let back: Entries = serde_json::from_str(old).unwrap();
    assert_eq!(back[0].1.tempo, Some(120.0));
  }

  #[test]
  fn nothing_saved_loads_as_empty() {
    assert!(load(&Pages::disabled()).is_empty());
  }
}
