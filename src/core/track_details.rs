//! Everything known about one track, as plain data for a window's "Info" section. Built by
//! `infra/network/track_info.rs` from Spotify's track and album metadata (one extended-metadata
//! read each) plus the per-track audio analysis; every field is `None`/empty when Spotify gave
//! nothing, never a guess.

use serde::{Deserialize, Serialize};

pub use crate::core::smart_order::TrackFeatures;

/// One credited artist of a track.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistCredit {
  pub name: String,
  pub uri: Option<String>,
  /// `main`, `featured`, `remixer`, `actor`, `composer`, `conductor`, `orchestra`, `author`
  /// (writer), `producer`, `arranger`, `performer`, `engineer`, `mixer`, `unknown`; `None` for the
  /// plain artist list (which does not name roles).
  pub role: Option<String>,
}

/// The album a track sits on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumDetails {
  pub name: String,
  pub uri: Option<String>,
  /// `album`, `single`, `ep`, `compilation`, `audiobook`, `podcast` (Spotify's `type`).
  pub album_type: Option<String>,
  pub total_tracks: Option<u32>,
  pub label: Option<String>,
  pub popularity: Option<u32>,
}

/// One copyright line, `kind` is `C` (copyright) or `P` (phonogram).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyrightLine {
  pub kind: String,
  pub text: String,
}

/// One audio file Spotify holds for the track, e.g. `OGG_VORBIS_320` at 320 kbit/s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFormat {
  /// Spotify's name of the format (`OGG_VORBIS_160`, `MP3_256`, `AAC_24`, `FLAC_FLAC` ...).
  pub format: String,
  /// Nominal bitrate in kbit/s where the name carries one (FLAC has none).
  pub bitrate_kbps: Option<u32>,
}

/// The sound summary from the audio analysis' `track` block (and an audio-features answer when one
/// was reachable, which adds the three 0..1 values).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSummary {
  pub features: TrackFeatures,
  /// Where the numbers came from: `audio-analysis` or `audio-features`.
  pub source: String,
}

/// How the audio summary stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioStatus {
  /// Not asked yet, or the request is under way.
  #[default]
  Loading,
  Ready,
  /// Spotify has no analysis for this track.
  Missing,
  /// The request failed (rate limit, network): asking again may work.
  Failed,
}

/// Everything known about a track; see the module doc.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackDetails {
  pub uri: String,
  pub title: Option<String>,
  pub version_title: Option<String>,
  /// The title before Spotify appended the version, when it differs.
  pub original_title: Option<String>,
  /// The credited artists with roles (main, featured, writer, producer ...); the plain artist
  /// list when the role list is empty.
  pub artists: Vec<ArtistCredit>,
  pub album: Option<AlbumDetails>,
  pub disc_number: Option<u32>,
  pub track_number: Option<u32>,
  pub duration_ms: Option<u64>,
  pub explicit: Option<bool>,
  /// Content-rating tags per market, as `COUNTRY: tag, tag` (e.g. `DE: explicit`).
  pub content_ratings: Vec<String>,
  /// 0..100.
  pub popularity: Option<u32>,
  pub isrc: Option<String>,
  /// The record label (from the album).
  pub label: Option<String>,
  pub copyrights: Vec<CopyrightLine>,
  /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, as precise as Spotify says.
  pub release_date: Option<String>,
  /// `year`, `month` or `day`.
  pub release_date_precision: Option<String>,
  /// Language codes of the performance (`en`, `de`, ...).
  pub languages: Vec<String>,
  pub has_lyrics: Option<bool>,
  pub audio_formats: Vec<AudioFormat>,
  /// 30-second preview files exist for the track.
  pub has_preview: Option<bool>,
  /// Tags Spotify attaches to the track (rarely any).
  pub tags: Vec<String>,
  pub audio: Option<AudioSummary>,
  /// How the audio part stands (not part of the wire shape).
  #[serde(skip)]
  pub audio_status: AudioStatus,
  /// How the metadata part stands: `Loading` until the details answer landed, `Ready` after,
  /// `Missing` (unknown track) or `Failed` (asking again may work).
  #[serde(skip)]
  pub metadata_status: AudioStatus,
}

/// Nominal kbit/s of a Spotify audio format name, `None` for lossless or unknown ones.
pub fn format_bitrate_kbps(format: &str) -> Option<u32> {
  let digits: String = format
    .rsplit('_')
    .next()?
    .chars()
    .take_while(char::is_ascii_digit)
    .collect();
  if format.starts_with("FLAC") {
    return None;
  }
  let kbps: u32 = digits.parse().ok()?;
  // Names with an `_ENC` suffix put the number before it.
  Some(kbps)
}

/// The audio-analysis answer's `track` block as features (`mode` 1 major, 0 minor); `None` when the
/// block is missing. Spotify codes an undetected key as -1 and an unknown mode as -1/absent.
pub fn features_from_analysis(analysis: &serde_json::Value) -> Option<TrackFeatures> {
  let track = analysis.get("track")?.as_object()?;
  let float = |name: &str| {
    track
      .get(name)
      .and_then(serde_json::Value::as_f64)
      .map(|v| v as f32)
  };
  let small = |name: &str, max: i64| {
    track
      .get(name)
      .and_then(serde_json::Value::as_i64)
      .filter(|v| (0..max).contains(v))
      .map(|v| v as u8)
  };
  let tempo = float("tempo").filter(|t| *t > 0.0);
  let features = TrackFeatures {
    tempo,
    key: small("key", 12),
    mode: small("mode", 2),
    loudness: float("loudness"),
    time_signature: small("time_signature", 13).filter(|v| *v > 0),
    ..TrackFeatures::default()
  };
  features.is_usable().then_some(features)
}

/// Merges an audio-features answer (`energy`, `valence`, `danceability`, and the shared numbers)
/// over `base`; fields the answer lacks stay as they were.
pub fn merge_audio_features(base: &mut TrackFeatures, answer: &serde_json::Value) {
  let float = |name: &str| {
    answer
      .get(name)
      .and_then(serde_json::Value::as_f64)
      .map(|v| v as f32)
  };
  base.energy = float("energy").or(base.energy);
  base.valence = float("valence").or(base.valence);
  base.danceability = float("danceability").or(base.danceability);
  base.tempo = float("tempo").filter(|t| *t > 0.0).or(base.tempo);
  base.loudness = float("loudness").or(base.loudness);
  let small = |name: &str, max: i64| {
    answer
      .get(name)
      .and_then(serde_json::Value::as_i64)
      .filter(|v| (0..max).contains(v))
      .map(|v| v as u8)
  };
  base.key = small("key", 12).or(base.key);
  base.mode = small("mode", 2).or(base.mode);
  base.time_signature = small("time_signature", 13)
    .filter(|v| *v > 0)
    .or(base.time_signature);
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn bitrates_come_from_the_format_name() {
    assert_eq!(format_bitrate_kbps("OGG_VORBIS_320"), Some(320));
    assert_eq!(format_bitrate_kbps("MP3_256"), Some(256));
    assert_eq!(format_bitrate_kbps("AAC_24"), Some(24));
    assert_eq!(format_bitrate_kbps("MP3_160_ENC"), None);
    assert_eq!(format_bitrate_kbps("FLAC_FLAC"), None);
    assert_eq!(format_bitrate_kbps("FLAC_FLAC_24BIT"), None);
  }

  #[test]
  fn the_analysis_track_block_becomes_features() {
    let answer = json!({"track": {"tempo": 123.4, "key": 7, "mode": 0, "loudness": -8.5, "time_signature": 4}});
    let f = features_from_analysis(&answer).unwrap();
    assert_eq!(f.tempo, Some(123.4));
    assert_eq!(
      (f.key, f.mode, f.time_signature),
      (Some(7), Some(0), Some(4))
    );
    assert_eq!(f.loudness, Some(-8.5));
    assert_eq!(f.energy, None);
  }

  #[test]
  fn an_undetected_key_or_missing_block_stays_empty() {
    let f = features_from_analysis(
      &json!({"track": {"tempo": 90.0, "key": -1, "mode": -1, "time_signature": 0}}),
    )
    .unwrap();
    assert_eq!((f.key, f.mode, f.time_signature), (None, None, None));
    assert!(features_from_analysis(&json!({"sections": []})).is_none());
    assert!(features_from_analysis(&json!({"track": {"tempo": 0.0}})).is_none());
  }

  #[test]
  fn an_audio_features_answer_adds_energy_and_mood() {
    let mut f = TrackFeatures {
      tempo: Some(100.0),
      ..TrackFeatures::default()
    };
    merge_audio_features(
      &mut f,
      &json!({"energy": 0.8, "valence": 0.3, "danceability": 0.6, "key": 2}),
    );
    assert_eq!(
      (f.energy, f.valence, f.danceability),
      (Some(0.8), Some(0.3), Some(0.6))
    );
    assert_eq!((f.tempo, f.key), (Some(100.0), Some(2)));
  }
}
