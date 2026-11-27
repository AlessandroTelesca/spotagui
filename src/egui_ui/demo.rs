//! Invented demo data for the offline development window (`spotagui --offline DIR`): a playing
//! track, a 30 item queue, 50 history rows and four devices. `spotagui --write-demo-pages DIR`
//! writes the first three as page files; the devices are not cached, so the offline window
//! seeds them itself. The titles are invented; the one cover is a real album cover that already
//! sits in the app's own cover cache.

use super::cache::{PageKey, Pages};
use super::model::{HistoryView, NowPlaying, PlaybackView, QueueView, Repeat, SavedPlayback};
use crate::core::plugin_api::{DeviceInfo, QueueItemSnapshot, QueueSnapshot, TrackInfo};
use anyhow::{Context, Result};
use std::path::Path;
use std::time::Duration;

/// The cover the app's own cache holds from an earlier session.
pub const COVER: &str = "https://i.scdn.co/image/ab67616d0000b27329011f20153c0346debdf4d0";

const TITLES: [&str; 20] = [
  "Neon Harbor",
  "Paper Moons",
  "Slow Static",
  "Glass Orchard",
  "Midnight Cartography",
  "The Long Way Round",
  "Velvet Signals",
  "Hollow Summer",
  "Salt and Static",
  "Quiet Machines",
  "Lanterns",
  "Afterimage",
  "Wild Geometry",
  "Blue Hour Radio",
  "Small Hours",
  "Paper Planes Over Water",
  "Ferrous",
  "Sundial",
  "Night Shift Choir",
  "A Very Long Title That Will Not Fit The Column At All",
];

const ARTISTS: [&str; 8] = [
  "The Marlowe Set",
  "Ines Calder",
  "Hush Parade",
  "Oku",
  "Daniel Verhoeven",
  "Low Tide Club",
  "Aurelia Voss, Kenji Mori",
  "Static Bloom",
];

/// A track with invented text, the demo cover on every third one.
pub fn track(name: &str, artist: &str, n: u32) -> TrackInfo {
  TrackInfo {
    generated_name: None,
    uri: Some(format!("spotify:track:demo{n:018}")),
    name: name.to_owned(),
    artists: vec![artist.to_owned()],
    album: "Demo".to_owned(),
    duration_ms: 150_000 + u64::from(n % 11) * 9_000,
    id: Some(format!("demo{n:018}")),
    album_id: None,
    artist_refs: Vec::new(),
    is_playable: true,
    is_local: false,
    track_number: 1,
    explicit: false,
    image_url: n.is_multiple_of(3).then(|| COVER.to_owned()),
    release_date: None,
  }
}

fn nth(index: u32) -> TrackInfo {
  let i = index as usize;
  track(
    TITLES[i % TITLES.len()],
    ARTISTS[(i * 3) % ARTISTS.len()],
    index + 1,
  )
}

pub fn devices() -> Vec<DeviceInfo> {
  let device = |id: &str, name: &str, kind: &str, active: bool| DeviceInfo {
    id: Some(id.to_owned()),
    name: name.to_owned(),
    kind: kind.to_owned(),
    is_active: active,
    volume_percent: Some(40),
  };
  vec![
    device("d1", "This computer", "computer", true),
    device("d2", "Living room", "speaker", false),
    device("d3", "Pixel 8", "smartphone", false),
    device("d4", "Kitchen TV", "tv", false),
  ]
}

pub fn playback() -> SavedPlayback<PlaybackView> {
  SavedPlayback {
    view: PlaybackView {
      item: Some(NowPlaying {
        title: "Knife Under My Pillow".into(),
        artists: vec!["Maggie Lindemann".into()],
        album: "PARANOIA".into(),
        image_url: Some(COVER.into()),
        duration_ms: 122_998,
        uri: Some("spotify:track:3sFW3Wru7nPZkhf4BDTXUf".into()),
        is_playing: true,
        is_live: false,
      }),
      volume_percent: 62,
      device: Some("This computer".into()),
      liked: true,
      engine: None,
      quality: None,
      context_image_url: None,
      shuffle: false,
      repeat: Repeat::Off,
    },
    position_ms: 41_000,
  }
}

/// Five items in the native queue and 25 in the Spotify queue.
pub fn queue() -> QueueView {
  let item = |track: TrackInfo| QueueItemSnapshot {
    kind: "track".into(),
    track: Some(track),
    episode: None,
  };
  QueueView {
    native: (0..5).map(nth).collect(),
    spotify: QueueSnapshot {
      currently_playing: None,
      items: (5..30).map(|i| item(nth(i))).collect(),
    },
  }
}

pub fn history() -> HistoryView {
  HistoryView {
    tracks: (30..80).map(nth).collect(),
  }
}

/// Writes the three page files into `dir`.
pub fn write_pages(dir: &Path) -> Result<()> {
  std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
  let pages = Pages::open(dir.to_path_buf(), 64 << 20, Duration::from_millis(1));
  pages.store(&PageKey::Playback, &playback());
  pages.store(&PageKey::Queue, &queue());
  pages.store(&PageKey::History, &history());
  pages.flush();
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_demo_pages_load_back_as_a_playing_track_a_queue_and_a_history() {
    let dir = tempfile::tempdir().unwrap();
    write_pages(dir.path()).unwrap();
    let pages = Pages::open(dir.path().to_path_buf(), 64 << 20, Duration::from_millis(1));
    let playback = pages
      .load::<SavedPlayback<PlaybackView>>(&PageKey::Playback)
      .unwrap();
    assert!(playback.view.liked);
    assert_eq!(pages.load::<QueueView>(&PageKey::Queue).unwrap().len(), 30);
    assert_eq!(
      pages.load::<HistoryView>(&PageKey::History).unwrap().len(),
      50
    );
    assert_eq!(devices().len(), 4);
  }
}
