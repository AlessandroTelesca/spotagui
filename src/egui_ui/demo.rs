//! Invented demo data for the offline development window (`spotagui --offline DIR`): a playing
//! track, a 30 item queue, 50 history rows and four devices. `spotagui --write-demo-pages DIR`
//! writes the first three as page files; the devices are not cached, so the offline window
//! seeds them itself. The titles are invented; the one cover is a real album cover that already
//! sits in the app's own cover cache.

use super::cache::{PageKey, Pages};
use super::model::{
  Card, CardKind, HistoryView, HomeView, LibraryView, Node, NowPlaying, PlaybackView, QueueView,
  Repeat, SavedPlayback, Shelf,
};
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

/// How many differently coloured demo covers there are (`cover_url(0..COVERS)`).
pub const COVERS: usize = 12;

/// The URL of demo cover `n`; the visual check writes a coloured picture under its cache name.
pub fn cover_url(n: usize) -> String {
  format!("https://i.scdn.co/image/demo{:02}", n % COVERS)
}

fn card(kind: CardKind, id: &str, name: &str, sub: &str, cover: usize, pinned: bool) -> Card {
  let noun = match kind {
    CardKind::Playlist => "playlist",
    CardKind::Album => "album",
    CardKind::Artist => "artist",
    CardKind::Podcast => "show",
    CardKind::Folder => "user:demo:folder",
  };
  Card {
    kind,
    uri: format!("spotify:{noun}:{id}"),
    name: name.to_owned(),
    sub: sub.to_owned(),
    image_url: (kind != CardKind::Folder).then(|| cover_url(cover)),
    pinned,
  }
}

fn playlists() -> Vec<Card> {
  [
    ("Late Shift", 10, true),
    ("Morning Gravel", 11, true),
    ("Focus, Quietly", 2, false),
    ("Road Trip Static", 5, false),
    ("Rainy Arcade", 7, false),
    ("Sunday Kitchen", 1, false),
    ("Deep Pines", 8, false),
    ("Mixtape for Marlowe", 0, false),
  ]
  .iter()
  .enumerate()
  .map(|(i, (name, cover, pinned))| {
    card(
      CardKind::Playlist,
      &format!("pl{i}"),
      name,
      &format!("{} tracks", 14 + i * 3),
      *cover,
      *pinned,
    )
  })
  .collect()
}

fn albums() -> Vec<Card> {
  [
    ("Glass Orchard", "The Marlowe Set · 2021", 3),
    ("Paper Moons", "Ines Calder · 2019", 4),
    ("Hollow Summer", "Hush Parade · 2022", 6),
    ("Velvet Signals", "Oku · 2020", 9),
    ("Blue Hour Radio", "Low Tide Club · 2018", 0),
    ("Ferrous", "Static Bloom · 2023", 2),
    ("Sundial", "Daniel Verhoeven · 2017", 7),
    ("Afterimage", "Aurelia Voss · 2021", 11),
    ("Lanterns", "Kenji Mori · 2016", 5),
    ("Small Hours", "Oku · 2024", 1),
  ]
  .iter()
  .enumerate()
  .map(|(i, (name, sub, cover))| card(CardKind::Album, &format!("al{i}"), name, sub, *cover, false))
  .collect()
}

/// Home: pinned and recent playlists with albums, two made-for-you shelves, recent albums.
pub fn home() -> HomeView {
  let made = |i: usize, name: &str, cover: usize, shelf: &str| {
    card(
      CardKind::Playlist,
      &format!("mix{i}"),
      name,
      shelf,
      cover,
      false,
    )
  };
  HomeView {
    jump_back: playlists()
      .into_iter()
      .chain(albums().into_iter().take(4))
      .collect(),
    made_for_you: vec![
      Shelf {
        title: "Your Daily Mixes".into(),
        cards: vec![
          made(1, "Daily Mix 1", 3, "Your Daily Mixes"),
          made(2, "Daily Mix 2", 9, "Your Daily Mixes"),
          made(3, "Discover Weekly", 6, "Your Daily Mixes"),
          made(4, "Release Radar", 4, "Your Daily Mixes"),
        ],
      },
      Shelf {
        title: "Time capsule".into(),
        cards: vec![made(5, "Summer 2016", 8, "Time capsule")],
      },
    ],
    recent: albums().into_iter().skip(2).collect(),
  }
}

/// The Library: playlists with a folder, albums, artists, podcasts and a liked songs count.
pub fn library() -> LibraryView {
  let node = |card: Card| Node {
    card,
    children: Vec::new(),
  };
  let mut playlists: Vec<Node> = playlists().into_iter().map(node).collect();
  let mut folder = card(
    CardKind::Folder,
    "road",
    "Road trips",
    "2 playlists",
    0,
    false,
  );
  folder.uri = "spotify:user:demo:folder:road".into();
  playlists.insert(
    2,
    Node {
      card: folder,
      children: vec![
        node(card(
          CardKind::Playlist,
          "rt1",
          "Highway Static",
          "21 tracks",
          5,
          false,
        )),
        node(card(
          CardKind::Playlist,
          "rt2",
          "Gas Station Gospel",
          "17 tracks",
          10,
          false,
        )),
      ],
    },
  );
  let artists = [
    ("The Marlowe Set", 3),
    ("Ines Calder", 4),
    ("Hush Parade", 6),
    ("Oku", 9),
    ("Daniel Verhoeven", 0),
    ("Low Tide Club", 2),
    ("Static Bloom", 7),
  ];
  let podcasts = [
    ("The Long Fade", 8),
    ("Notes on Static", 3),
    ("Small Hours", 11),
  ];
  LibraryView {
    playlists,
    albums: albums(),
    albums_more: false,
    artists: artists
      .iter()
      .enumerate()
      .map(|(i, (name, cover))| {
        card(
          CardKind::Artist,
          &format!("ar{i}"),
          name,
          "Artist",
          *cover,
          i == 0,
        )
      })
      .collect(),
    artists_more: false,
    podcasts: podcasts
      .iter()
      .enumerate()
      .map(|(i, (name, cover))| {
        card(
          CardKind::Podcast,
          &format!("po{i}"),
          name,
          "Podcast",
          *cover,
          false,
        )
      })
      .collect(),
    podcasts_more: false,
    liked_total: 482,
  }
}

/// Writes the page files into `dir`.
pub fn write_pages(dir: &Path) -> Result<()> {
  std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
  let pages = Pages::open(dir.to_path_buf(), 64 << 20, Duration::from_millis(1));
  pages.store(&PageKey::Playback, &playback());
  pages.store(&PageKey::Queue, &queue());
  pages.store(&PageKey::History, &history());
  pages.store(&PageKey::Home, &home());
  pages.store(&PageKey::Library, &library());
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
    assert_eq!(pages.load::<HomeView>(&PageKey::Home), Some(home()));
    assert_eq!(
      pages.load::<LibraryView>(&PageKey::Library),
      Some(library())
    );
  }

  #[test]
  fn the_demo_home_and_library_have_several_cards_in_every_section() {
    let home = home();
    assert!(home.jump_back.len() >= 8 && home.recent.len() >= 4);
    assert_eq!(home.made_for_you.len(), 2);
    let library = library();
    assert!(library.playlist_cards().len() >= 8);
    assert!(library
      .playlists
      .iter()
      .any(|n| n.card.kind == CardKind::Folder));
    assert!(library.albums.len() >= 8 && library.artists.len() >= 4 && library.podcasts.len() >= 3);
  }
}
