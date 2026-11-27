//! The offline echo: a development tool, not a second engine. In `spotagui --offline` there is
//! no engine, so the controls would do nothing; this answers the few that make the surfaces feel
//! alive by changing the snapshot in memory (play and pause, seek, volume, like, shuffle,
//! repeat, device, queue edits, playing a queue or history row). Nothing is saved or sent.

use super::demo;
use super::model::{NowPlaying, Phase, PlaybackEngine, Position, Snapshot, Stale};
use crate::core::action::Action;
use crate::core::plugin_api::TrackInfo;
use std::sync::Arc;
use std::time::Instant;

/// Marks the restored pages as stale (dimmed) when set, to look at that state.
const STALE_ENV: &str = "SPOTAGUI_OFFLINE_STALE";

/// Shows the Soloist engine line and the Soloist offer notice when set.
const SOLOIST_ENV: &str = "SPOTAGUI_OFFLINE_SOLOIST";

/// The state the offline window starts from: the engine looks connected, the restored pages
/// look fresh, and there are demo devices to choose from.
pub fn seed(snapshot: &mut Snapshot) {
  snapshot.phase = Arc::new(Phase::Running);
  if std::env::var_os(STALE_ENV).is_none() {
    snapshot.stale = Stale::default();
  }
  snapshot.devices = Arc::new(demo::devices());
  // To look at the Soloist surfaces: the engine line, and the offer notice.
  if std::env::var_os(SOLOIST_ENV).is_some() {
    Arc::make_mut(&mut snapshot.playback).engine = Some(PlaybackEngine::Soloist);
    Arc::make_mut(&mut snapshot.status).soloist_offer = true;
  }
}

/// Applies what `action` would have done to the snapshot, as far as the echo knows.
pub fn echo(snapshot: &mut Snapshot, action: &Action, now: Instant) {
  match action {
    Action::TogglePlayback => {
      let playing = !snapshot.is_playing();
      set_playing(snapshot, playing, now);
    }
    Action::Play => set_playing(snapshot, true, now),
    Action::Pause => set_playing(snapshot, false, now),
    Action::SeekTo(ms) => snapshot.position = Position::new(u64::from(*ms), now),
    Action::SetVolume(level) => Arc::make_mut(&mut snapshot.playback).volume_percent = *level,
    Action::ToggleSaveCurrentItem => {
      let view = Arc::make_mut(&mut snapshot.playback);
      view.liked = !view.liked;
    }
    Action::ToggleShuffle => {
      let view = Arc::make_mut(&mut snapshot.playback);
      view.shuffle = !view.shuffle;
    }
    Action::CycleRepeat => {
      let view = Arc::make_mut(&mut snapshot.playback);
      view.repeat = view.repeat.next();
    }
    Action::TransferPlayback { device_id, .. } => transfer(snapshot, device_id),
    Action::QueueTrack(track) => Arc::make_mut(&mut snapshot.queue)
      .native
      .push(track.clone()),
    Action::ClearQueue => {
      let queue = Arc::make_mut(&mut snapshot.queue);
      queue.native.clear();
      queue.spotify.items.clear();
    }
    Action::RemoveFromQueue { position, .. } => {
      let queue = Arc::make_mut(&mut snapshot.queue);
      if *position < queue.native.len() {
        queue.native.remove(*position);
      } else if *position - queue.native.len() < queue.spotify.items.len() {
        queue.spotify.items.remove(*position - queue.native.len());
      }
    }
    Action::PlayQueueItem { position, .. } => {
      let row = snapshot.queue.row(*position).and_then(|row| row.track);
      if let Some(track) = row {
        let queue = Arc::make_mut(&mut snapshot.queue);
        let native = queue.native.len();
        let drop_native = (*position + 1).min(native);
        queue.native.drain(..drop_native);
        let drop_spotify = (*position + 1)
          .saturating_sub(native)
          .min(queue.spotify.items.len());
        queue.spotify.items.drain(..drop_spotify);
        start(snapshot, &track, now);
      }
    }
    Action::PlayUris { uris, .. } => {
      let track = uris.first().and_then(|uri| {
        snapshot
          .history
          .tracks
          .iter()
          .find(|track| track.uri.as_ref() == Some(uri))
          .cloned()
      });
      if let Some(track) = track {
        start(snapshot, &track, now);
      }
    }
    Action::AnswerSoloistOffer { .. } => Arc::make_mut(&mut snapshot.status).soloist_offer = false,
    Action::DismissSoloistPairing => Arc::make_mut(&mut snapshot.status).soloist_pairing = None,
    _ => {}
  }
}

fn set_playing(snapshot: &mut Snapshot, playing: bool, now: Instant) {
  // Freeze the playhead where it is, so it neither jumps nor drifts across the change.
  let ms = snapshot.position_now(now);
  snapshot.position = Position::new(ms, now);
  if let Some(item) = Arc::make_mut(&mut snapshot.playback).item.as_mut() {
    item.is_playing = playing;
  }
}

fn transfer(snapshot: &mut Snapshot, device_id: &str) {
  let devices = Arc::make_mut(&mut snapshot.devices);
  for device in devices.iter_mut() {
    device.is_active = device.id.as_deref() == Some(device_id);
  }
  let name = devices
    .iter()
    .find(|device| device.is_active)
    .map(|device| device.name.clone());
  if name.is_some() {
    Arc::make_mut(&mut snapshot.playback).device = name;
  }
}

fn start(snapshot: &mut Snapshot, track: &TrackInfo, now: Instant) {
  let view = Arc::make_mut(&mut snapshot.playback);
  view.item = Some(NowPlaying {
    title: track.name.clone(),
    artists: track.artists.clone(),
    album: track.album.clone(),
    image_url: track.image_url.clone(),
    duration_ms: track.duration_ms.min(u64::from(u32::MAX)) as u32,
    uri: track.uri.clone(),
    is_playing: true,
    is_live: false,
  });
  view.liked = false;
  snapshot.position = Position::new(0, now);
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::Duration;

  fn demo_snapshot() -> Snapshot {
    let mut snapshot = Snapshot::default();
    let saved = demo::playback();
    snapshot.playback = Arc::new(saved.view);
    snapshot.queue = Arc::new(demo::queue());
    snapshot.history = Arc::new(demo::history());
    snapshot.position = Position::new(saved.position_ms, Instant::now());
    seed(&mut snapshot);
    snapshot
  }

  #[test]
  fn the_echo_plays_and_pauses_and_the_playhead_runs_only_while_playing() {
    let mut snapshot = demo_snapshot();
    let base = Instant::now();
    echo(&mut snapshot, &Action::TogglePlayback, base);
    assert!(!snapshot.is_playing());
    let paused_at = snapshot.position_now(base);
    assert_eq!(
      snapshot.position_now(base + Duration::from_secs(10)),
      paused_at
    );
    echo(&mut snapshot, &Action::TogglePlayback, base);
    assert!(snapshot.is_playing());
    assert_eq!(
      snapshot.position_now(base + Duration::from_secs(10)),
      paused_at + 10_000
    );
  }

  #[test]
  fn the_echo_moves_the_playhead_the_volume_and_the_heart() {
    let mut snapshot = demo_snapshot();
    let now = Instant::now();
    echo(&mut snapshot, &Action::SeekTo(90_000), now);
    assert_eq!(snapshot.position_now(now), 90_000);
    echo(&mut snapshot, &Action::SetVolume(7), now);
    assert_eq!(snapshot.playback.volume_percent, 7);
    assert!(snapshot.playback.liked);
    echo(&mut snapshot, &Action::ToggleSaveCurrentItem, now);
    assert!(!snapshot.playback.liked);
  }

  #[test]
  fn choosing_a_device_marks_only_that_device_active() {
    let mut snapshot = demo_snapshot();
    let action = Action::TransferPlayback {
      device_id: "d3".into(),
      persist: false,
    };
    echo(&mut snapshot, &action, Instant::now());
    let active: Vec<_> = snapshot
      .devices
      .iter()
      .filter(|device| device.is_active)
      .map(|device| device.name.as_str())
      .collect();
    assert_eq!(active, vec!["Pixel 8"]);
    assert_eq!(snapshot.playback.device.as_deref(), Some("Pixel 8"));
  }

  #[test]
  fn the_echo_queues_removes_and_plays_queue_items() {
    let mut snapshot = demo_snapshot();
    let now = Instant::now();
    let before = snapshot.queue.len();
    echo(
      &mut snapshot,
      &Action::QueueTrack(demo::track("New", "Someone", 999)),
      now,
    );
    assert_eq!(snapshot.queue.len(), before + 1);
    echo(
      &mut snapshot,
      &Action::RemoveFromQueue {
        uri: String::new(),
        position: 0,
      },
      now,
    );
    assert_eq!(snapshot.queue.len(), before);
    let second = snapshot.queue.row(1).unwrap();
    echo(
      &mut snapshot,
      &Action::PlayQueueItem {
        uri: second.uri.unwrap(),
        position: 1,
      },
      now,
    );
    assert_eq!(snapshot.playback.item.as_ref().unwrap().title, second.title);
    assert_eq!(snapshot.queue.len(), before - 2);
  }

  #[test]
  fn seeding_makes_the_window_look_connected_and_fresh() {
    let mut snapshot = Snapshot::default();
    snapshot.stale.queue = true;
    seed(&mut snapshot);
    assert_eq!(*snapshot.phase, Phase::Running);
    assert!(!snapshot.stale.any());
    assert_eq!(snapshot.devices.len(), 4);
  }
}
