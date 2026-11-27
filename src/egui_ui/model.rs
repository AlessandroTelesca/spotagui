//! The plain view structs the window draws from. The engine builds them from `App`
//! (see `publish.rs`); the UI only ever holds cheap `Arc` clones of them, never `App`.
//!
//! A new screen adds its view struct here, an `Arc` field on [`Snapshot`], and a
//! builder in `publish.rs`. All of them derive serde so a later step can cache them on disk.

use crate::core::plugin_api::{DeviceInfo, QueueSnapshot, TrackInfo};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How far the engine has got. The window paints in every phase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
  /// Boot has not finished (it may be waiting for the first-run login).
  #[default]
  Connecting,
  /// The engine ticks and publishes.
  Running,
  /// Another instance holds the lock; the text says which.
  Refused(String),
  /// Boot or the engine failed; the text says why.
  Failed(String),
}

/// The item that is playing (or paused), flattened to strings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NowPlaying {
  pub title: String,
  pub artists: Vec<String>,
  pub album: String,
  pub image_url: Option<String>,
  pub duration_ms: u32,
  pub uri: Option<String>,
  pub is_playing: bool,
  pub is_live: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaybackView {
  pub item: Option<NowPlaying>,
  pub volume_percent: u8,
  pub device: Option<String>,
  pub liked: bool,
}

/// What is saved for the playback page: the view and where the playhead was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPlayback<V> {
  pub view: V,
  pub position_ms: u64,
}

/// The queue: what the Spotify queue holds, and what the native cross-source queue holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueueView {
  pub spotify: QueueSnapshot,
  pub native: Vec<TrackInfo>,
}

impl QueueView {
  /// The titles to show under "Up next", the native queue first.
  pub fn titles(&self) -> Vec<String> {
    let spotify = self.spotify.items.iter().filter_map(|item| {
      item
        .track
        .as_ref()
        .map(|track| track.name.clone())
        .or_else(|| item.episode.as_ref().map(|episode| episode.name.clone()))
    });
    self
      .native
      .iter()
      .map(|track| track.name.clone())
      .chain(spotify)
      .collect()
  }
}

/// The engine's quiet status line and the live API error.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StatusView {
  pub message: Option<String>,
  pub is_error: bool,
  pub api_error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectionView {
  pub spotify_connected: bool,
  pub user: Option<String>,
}

/// What boot says while it waits for the user: its transcript and an open yes/no question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OnboardingView {
  pub transcript: String,
  pub pending: Option<Question>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
  /// Pairs the answer with this question.
  pub seq: u64,
  pub title: String,
  pub body: String,
  pub question: String,
}

/// The playback position at the moment the engine read it. It is not part of the
/// display revisions, so the engine sends it on every tick and the UI interpolates.
#[derive(Debug, Clone, Copy)]
pub struct Position {
  pub ms: u64,
  pub read_at: Instant,
}

impl Position {
  pub fn new(ms: u64, read_at: Instant) -> Self {
    Position { ms, read_at }
  }

  /// Where the playhead is at `now`: it advances while playing and never passes the end.
  pub fn at(&self, now: Instant, playing: bool, duration_ms: u32) -> u64 {
    let advanced = if playing {
      now.saturating_duration_since(self.read_at).as_millis() as u64
    } else {
      0
    };
    let end = u64::from(duration_ms);
    let ms = self.ms.saturating_add(advanced);
    if end > 0 {
      ms.min(end)
    } else {
      ms
    }
  }

  /// Whether `next` is not where this one was heading: a seek or a track change,
  /// which no revision announces and the UI must repaint for even when paused.
  pub fn jumped_to(&self, next: &Position, playing: bool) -> bool {
    let expected = self.at(next.read_at, playing, 0);
    next.ms.abs_diff(expected) > JUMP_MS
  }
}

/// A position further than this from the extrapolated one counts as a jump.
const JUMP_MS: u64 = 1500;

/// Which views still show what the last session saved, because the engine has not published a
/// fresh one yet. A page's flag clears when its view is replaced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stale {
  pub playback: bool,
  pub queue: bool,
}

impl Stale {
  pub fn any(&self) -> bool {
    self.playback || self.queue
  }
}

/// Everything the window draws, cloned cheaply at the start of a frame.
#[derive(Clone)]
pub struct Snapshot {
  pub phase: Arc<Phase>,
  pub playback: Arc<PlaybackView>,
  pub queue: Arc<QueueView>,
  pub devices: Arc<Vec<DeviceInfo>>,
  pub status: Arc<StatusView>,
  pub connection: Arc<ConnectionView>,
  pub onboarding: Arc<OnboardingView>,
  pub position: Position,
  pub stale: Stale,
}

impl Default for Snapshot {
  fn default() -> Self {
    Snapshot {
      phase: Arc::default(),
      playback: Arc::default(),
      queue: Arc::default(),
      devices: Arc::default(),
      status: Arc::default(),
      connection: Arc::default(),
      onboarding: Arc::default(),
      position: Position::new(0, Instant::now()),
      stale: Stale::default(),
    }
  }
}

impl Snapshot {
  /// Whether the window must keep repainting on its own (the playhead moves).
  pub fn is_playing(&self) -> bool {
    self
      .playback
      .item
      .as_ref()
      .is_some_and(|item| item.is_playing)
  }

  /// The playhead now.
  pub fn position_now(&self, now: Instant) -> u64 {
    match &self.playback.item {
      Some(item) => self.position.at(now, item.is_playing, item.duration_ms),
      None => 0,
    }
  }
}

/// How often a playing window repaints to move the playhead.
pub const PLAYHEAD_REPAINT: Duration = Duration::from_millis(500);

#[cfg(test)]
mod tests {
  use super::*;

  fn at(ms: u64, base: Instant) -> Position {
    Position::new(ms, base)
  }

  #[test]
  fn a_playing_position_advances_with_the_clock_and_stops_at_the_end() {
    let base = Instant::now();
    let position = at(10_000, base);
    let later = base + Duration::from_secs(5);
    assert_eq!(position.at(later, true, 200_000), 15_000);
    assert_eq!(position.at(later, true, 12_000), 12_000);
  }

  #[test]
  fn a_paused_position_stays_where_it_was_read() {
    let base = Instant::now();
    let position = at(10_000, base);
    assert_eq!(
      position.at(base + Duration::from_secs(30), false, 200_000),
      10_000
    );
  }

  #[test]
  fn a_position_without_a_known_duration_is_not_clamped() {
    let base = Instant::now();
    assert_eq!(
      at(1_000, base).at(base + Duration::from_secs(1), true, 0),
      2_000
    );
  }

  #[test]
  fn a_seek_is_a_jump_and_ordinary_progress_is_not() {
    let base = Instant::now();
    let before = at(10_000, base);
    let next_tick = at(10_250, base + Duration::from_millis(250));
    assert!(!before.jumped_to(&next_tick, true));
    let seeked = at(90_000, base + Duration::from_millis(250));
    assert!(before.jumped_to(&seeked, true));
    // Paused, the playhead should not have moved at all.
    let paused_move = at(13_000, base + Duration::from_millis(250));
    assert!(before.jumped_to(&paused_move, false));
  }

  #[test]
  fn the_queue_lists_native_titles_before_spotify_ones() {
    use crate::core::plugin_api::QueueItemSnapshot;
    let track = |name: &str| TrackInfo {
      generated_name: None,
      uri: None,
      name: name.into(),
      artists: Vec::new(),
      album: String::new(),
      duration_ms: 0,
      id: None,
      album_id: None,
      artist_refs: Vec::new(),
      is_playable: true,
      is_local: false,
      track_number: 0,
      explicit: false,
      image_url: None,
      release_date: None,
    };
    let view = QueueView {
      spotify: QueueSnapshot {
        currently_playing: None,
        items: vec![QueueItemSnapshot {
          kind: "track".into(),
          track: Some(track("from spotify")),
          episode: None,
        }],
      },
      native: vec![track("native")],
    };
    assert_eq!(view.titles(), vec!["native", "from spotify"]);
  }
}
