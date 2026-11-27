//! The collection pages' views, built from the engine's `App` for `publish`: a playlist, an album,
//! an artist, a podcast and the liked songs. The engine holds one track table, one album, one
//! artist and one show at a time, so each builder says which page it holds: the view carries its
//! page's key, and a builder that finds nothing it can vouch for returns `None` and the caller
//! keeps the view it published before. A page's header and its rows always come from the same
//! build, so they cannot belong to different pages.

use super::cache::PageKey;
use super::catalogue::{album_card, artist_card};
use super::model::{CollectionView, Kind};
use crate::core::app::{AlbumTableContext, App, EpisodeTableContext};
use crate::core::plugin_api::{AlbumInfo, TrackInfo};
use std::collections::HashSet;

/// The playlist the engine's track table holds, once its rows landed (`playlist_track_table_id`
/// is the table's identity; the table view names it only after the first page arrived). Albums,
/// radio and the other sources' lists also use the table and have no playlist URI, so they give `None`.
pub fn playlist_view(app: &App) -> Option<CollectionView> {
  let table = app.track_table_view();
  let uri = table
    .uri
    .as_deref()
    .filter(|uri| uri.starts_with("spotify:playlist:"))?;
  let info = app
    .all_playlists()
    .iter()
    .find(|playlist| playlist.uri == uri);
  let me = app.user().as_ref().map(|user| user.id.as_str());
  let owner = info.map_or_else(String::new, |playlist| {
    if me.is_some() && playlist.owner_id.as_deref() == me {
      "you".to_owned()
    } else {
      playlist.owner.clone()
    }
  });
  let rows = table.tracks.len() as u32;
  Some(CollectionView {
    kind: Kind::Playlist,
    key: uri.to_owned(),
    title: info
      .map(|playlist| playlist.name.clone())
      .unwrap_or_default(),
    image_url: info.and_then(|playlist| playlist.image_url.clone()),
    owner,
    tracks: table.tracks.clone(),
    positions: table.positions.clone(),
    total: if table.has_more {
      info.map_or(0, |playlist| playlist.track_count).max(rows)
    } else {
      rows
    },
    has_more: table.has_more,
    editable: info.is_some_and(|playlist| app.playlist_is_editable(playlist)),
    liked: liked_among(app, &table.tracks),
    ..CollectionView::default()
  })
}

/// The album page the engine holds (its tracks come with the album).
pub fn album_view(app: &App) -> Option<CollectionView> {
  let album: AlbumInfo = match app.album_table_context {
    AlbumTableContext::Full => app.selected_album_full.as_ref()?.album.clone(),
    AlbumTableContext::Simplified => {
      let selected = app.selected_album_simplified.as_ref()?;
      AlbumInfo {
        tracks: selected.tracks.items.clone(),
        total_tracks: Some(selected.tracks.total),
        ..selected.album.clone()
      }
    }
  };
  let id = album.id.clone()?;
  let year = album
    .release_date
    .as_deref()
    .and_then(|date| date.get(..4))
    .filter(|year| year.chars().all(|c| c.is_ascii_digit()))
    .unwrap_or_default()
    .to_owned();
  Some(CollectionView {
    kind: Kind::Album,
    saved: app.saved_album_ids_set().contains(&id),
    key: id,
    title: album.name.clone(),
    image_url: album.image_url.clone(),
    owner: album
      .artists
      .iter()
      .map(|artist| artist.name.as_str())
      .collect::<Vec<_>>()
      .join(", "),
    year,
    total: album.total_tracks.unwrap_or(album.tracks.len() as u32),
    liked: liked_among(app, &album.tracks),
    tracks: album.tracks,
    ..CollectionView::default()
  })
}

/// The artist page the engine holds: top tracks, albums and related artists.
pub fn artist_view(app: &App) -> Option<CollectionView> {
  let artist = app.artist.as_ref()?;
  if artist.artist_id.is_empty() {
    return None;
  }
  Some(CollectionView {
    kind: Kind::Artist,
    key: artist.artist_id.clone(),
    title: artist.artist_name.clone(),
    image_url: artist.image_url.clone(),
    saved: app.followed_artist_ids_set().contains(&artist.artist_id),
    total: artist.top_tracks.len() as u32,
    liked: liked_among(app, &artist.top_tracks),
    tracks: artist.top_tracks.clone(),
    albums: artist.albums.items.iter().filter_map(album_card).collect(),
    related: artist
      .related_artists
      .iter()
      .filter_map(artist_card)
      .collect(),
    ..CollectionView::default()
  })
}

/// The show page the engine holds, once its first episodes landed (the engine clears the
/// episodes of the show before when it opens another, so episodes here are this show's).
pub fn show_view(app: &App) -> Option<CollectionView> {
  let show = match app.episode_table_context {
    EpisodeTableContext::Full => &app.selected_show_full.as_ref()?.show,
    EpisodeTableContext::Simplified => &app.selected_show_simplified.as_ref()?.show,
  };
  let id = show.id.clone()?;
  let mut pages: Vec<_> = app.library().show_episodes.pages.iter().collect();
  if pages.is_empty() {
    return None;
  }
  pages.sort_by_key(|page| page.offset);
  let episodes: Vec<_> = pages
    .iter()
    .flat_map(|page| page.items.iter().cloned())
    .collect();
  Some(CollectionView {
    kind: Kind::Podcast,
    saved: app.saved_show_ids_set().contains(&id),
    key: id,
    title: show.name.clone(),
    image_url: show.image_url.clone(),
    owner: show.publisher.clone(),
    total: pages.last().map_or(0, |page| page.total),
    has_more: pages.last().is_some_and(|page| page.has_next()),
    episodes,
    ..CollectionView::default()
  })
}

/// The liked songs the engine has loaded (from the first page up to the first gap).
pub fn liked_view(app: &App) -> Option<CollectionView> {
  let pages = &app.library().saved_tracks.pages;
  let total = pages.first()?.total;
  let (tracks, _, has_more) = app.saved_tracks_prefix();
  Some(CollectionView {
    kind: Kind::Liked,
    key: "liked".to_owned(),
    total,
    has_more,
    liked: liked_among(app, &tracks),
    tracks,
    ..CollectionView::default()
  })
}

/// The page snapshot a collection is saved under.
pub fn page_key(kind: Kind, key: &str) -> PageKey {
  match kind {
    Kind::Playlist => PageKey::Playlist(key.to_owned()),
    Kind::Album => PageKey::Album(key.to_owned()),
    Kind::Artist => PageKey::Artist(key.to_owned()),
    Kind::Podcast => PageKey::Podcast(key.to_owned()),
    Kind::Liked => PageKey::Liked,
  }
}

/// The ids among `tracks` that the engine counts as liked.
fn liked_among(app: &App, tracks: &[TrackInfo]) -> Vec<String> {
  let marks: HashSet<&str> = app.liked_marks_view().iter().map(String::as_str).collect();
  tracks
    .iter()
    .filter_map(|track| track.id.as_deref())
    .filter(|id| marks.contains(id))
    .map(str::to_owned)
    .collect()
}

/// The ids of the tracks the engine shows that are liked.
pub fn liked_ids(app: &App) -> HashSet<String> {
  app.liked_marks_view().iter().cloned().collect()
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::app::TrackTableContext;
  use crate::core::test_helpers::{playlist_info, user_info};
  use crate::egui_ui::demo;
  use rspotify::model::PlaylistId;

  fn app_holding_playlist(id: &'static str, tracks: usize) -> App {
    let mut app = App::default();
    *app.user_mut() = Some(user_info("me"));
    *app.all_playlists_mut() = vec![
      playlist_info("a", "Mine", "me", false),
      playlist_info("b", "Theirs", "someone", false),
    ];
    let rows = (0..tracks)
      .map(|n| demo::track(&format!("Song {n}"), "Artist", n as u32))
      .collect();
    app.set_track_table(rows, TrackTableContext::MyPlaylists);
    app.playlist_track_table_id = Some(PlaylistId::from_id(id).unwrap());
    app.note_display_changes();
    app
  }

  #[test]
  fn the_view_of_the_playlist_in_the_table_carries_its_header_rows_and_may_edit_flag() {
    let app = app_holding_playlist("a", 3);
    let view = playlist_view(&app).unwrap();
    assert_eq!(view.key, "spotify:playlist:a");
    assert_eq!(view.title, "Mine");
    assert_eq!(view.owner, "you");
    assert_eq!(view.tracks.len(), 3);
    assert!(view.editable);
    let theirs = playlist_view(&app_holding_playlist("b", 2)).unwrap();
    assert_eq!(theirs.owner, "someone");
    assert!(!theirs.editable);
  }

  #[test]
  fn a_table_that_is_not_a_playlist_gives_no_playlist_view_so_the_published_one_stays() {
    // Rows from an album search or a radio sit in the same table but name no playlist.
    let mut app = App::default();
    app.set_track_table(
      vec![demo::track("From an album", "Artist", 1)],
      TrackTableContext::AlbumSearch,
    );
    app.note_display_changes();
    assert_eq!(playlist_view(&app), None);
  }

  #[test]
  fn the_window_shows_a_view_only_on_the_page_it_belongs_to() {
    use crate::egui_ui::model::{Collections, Snapshot};
    use crate::egui_ui::nav::{Page, Target};
    use crate::egui_ui::pages::content_of;
    use std::sync::Arc;
    let page = |id: &str| {
      Page::Playlist(Target {
        id: id.into(),
        ..Target::default()
      })
    };
    // The engine's table moved on to playlist b; page a keeps its own cached snapshot (stale).
    let mut view = Snapshot::default();
    let live_b = playlist_view(&app_holding_playlist("b", 2)).unwrap();
    let cached_a = playlist_view(&app_holding_playlist("a", 4)).unwrap();
    view.collections = Arc::new(Collections {
      playlist: Some(Arc::new(live_b)),
      ..Collections::default()
    });
    view.cached = Arc::new(crate::egui_ui::model::Cached::push(&[], cached_a, true));
    let shown_a = content_of(&page("spotify:playlist:a"), &view);
    assert!(
      matches!(&shown_a, crate::egui_ui::pages::Content::Cached(v) if v.tracks.len() == 4),
      "page a must not show playlist b's rows"
    );
    let shown_b = content_of(&page("spotify:playlist:b"), &view);
    assert!(matches!(&shown_b, crate::egui_ui::pages::Content::Live(v) if v.tracks.len() == 2));
    // A page nobody has content for waits.
    let nothing = content_of(&page("spotify:playlist:c"), &view);
    assert!(matches!(nothing, crate::egui_ui::pages::Content::Empty));
  }

  #[test]
  fn an_album_the_engine_holds_becomes_a_view_keyed_by_its_id_with_artists_and_year() {
    let mut app = App::default();
    app.selected_album_full = Some(crate::core::app::SelectedFullAlbum {
      album: AlbumInfo {
        id: Some("alb".into()),
        name: "Night Drive".into(),
        artists: vec![crate::core::plugin_api::ArtistRef {
          id: None,
          name: "Oku".into(),
        }],
        release_date: Some("2021-05-03".into()),
        tracks: vec![demo::track("One", "Oku", 1)],
        ..AlbumInfo::default()
      },
      selected_index: 0,
    });
    app.album_table_context = AlbumTableContext::Full;
    let view = album_view(&app).unwrap();
    assert_eq!((view.key.as_str(), view.owner.as_str()), ("alb", "Oku"));
    assert_eq!(view.year, "2021");
    assert_eq!(view.tracks.len(), 1);
    assert_eq!(view.context_uri().as_deref(), Some("spotify:album:alb"));
  }

  #[test]
  fn nothing_loaded_gives_no_view_for_any_kind() {
    let app = App::default();
    assert!(album_view(&app).is_none() && artist_view(&app).is_none());
    assert!(show_view(&app).is_none() && liked_view(&app).is_none());
  }
}
