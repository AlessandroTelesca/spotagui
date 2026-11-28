//! The Home and Library views, built from the engine's `App` for `publish`. A section the engine
//! has not loaded yet keeps what the previous view (often last session's file) held, so a
//! restart's library is never replaced by an empty one while the engine is still fetching.

use super::cache::Mosaics;
use super::model::{Card, CardKind, HomeView, LibraryView, Node, Shelf};
use crate::core::app::{App, DiscoverShelf, PlaylistFolderNode, PlaylistFolderNodeType};
use crate::core::plugin_api::{AlbumInfo, ArtistInfo, PlaylistInfo, ShowInfo, TrackInfo};
use crate::core::sort::{pinned_first, present_pins};
use std::collections::{BTreeMap, HashSet};

/// How many cards the Home shelves hold.
const JUMP_BACK: usize = 10;
const JUMP_BACK_ALBUMS: usize = 4;
const RECENT: usize = 12;
const MADE_PER_SHELF: usize = 6;

/// "12 tracks" / "1 track".
pub fn count_label(count: u32, one: &str, many: &str) -> String {
  if count == 1 {
    format!("1 {one}")
  } else {
    format!("{count} {many}")
  }
}

/// The liked songs' line: their count once the engine has loaded them, else a plain description.
pub fn liked_line(total: u32) -> String {
  if total == 0 {
    "Your saved tracks".to_owned()
  } else {
    count_label(total, "song", "songs")
  }
}

fn playlist_card(playlist: &PlaylistInfo, pinned: bool) -> Card {
  Card {
    kind: CardKind::Playlist,
    uri: playlist.uri.clone(),
    name: playlist.name.clone(),
    sub: if playlist.track_count > 0 {
      count_label(playlist.track_count, "track", "tracks")
    } else {
      playlist.owner.clone()
    },
    image_url: playlist.image_url.clone(),
    pinned,
  }
}

pub(super) fn album_card(album: &AlbumInfo) -> Option<Card> {
  let uri = album
    .uri
    .clone()
    .or_else(|| album.id.as_ref().map(|id| format!("spotify:album:{id}")))?;
  let artists = album
    .artists
    .iter()
    .map(|artist| artist.name.as_str())
    .collect::<Vec<_>>()
    .join(", ");
  let year = album
    .release_date
    .as_deref()
    .and_then(|date| date.get(..4))
    .filter(|year| year.chars().all(|c| c.is_ascii_digit()));
  let sub = match year {
    Some(year) if !artists.is_empty() => format!("{artists} · {year}"),
    Some(year) => year.to_owned(),
    None => artists,
  };
  Some(Card {
    kind: CardKind::Album,
    uri,
    name: album.name.clone(),
    sub,
    image_url: album.image_url.clone(),
    pinned: false,
  })
}

pub(super) fn artist_card(artist: &ArtistInfo) -> Option<Card> {
  let uri = artist
    .uri
    .clone()
    .or_else(|| artist.id.as_ref().map(|id| format!("spotify:artist:{id}")))?;
  Some(Card {
    kind: CardKind::Artist,
    uri,
    name: artist.name.clone(),
    sub: "Artist".into(),
    image_url: artist.image_url.clone(),
    pinned: false,
  })
}

fn show_card(show: &ShowInfo) -> Option<Card> {
  let uri = show
    .uri
    .clone()
    .or_else(|| show.id.as_ref().map(|id| format!("spotify:show:{id}")))?;
  Some(Card {
    kind: CardKind::Podcast,
    uri,
    name: show.name.clone(),
    sub: if show.publisher.is_empty() {
      "Podcast".into()
    } else {
      show.publisher.clone()
    },
    image_url: show.image_url.clone(),
    pinned: false,
  })
}

/// How many playlists a folder holds, subfolders included.
fn playlists_in(nodes: &[Node]) -> u32 {
  nodes
    .iter()
    .map(|node| {
      if node.card.kind == CardKind::Folder {
        playlists_in(&node.children)
      } else {
        1
      }
    })
    .sum()
}

/// One level of the rootlist as nodes, ordered the way the engine's sidebar orders it.
fn rootlist_nodes(
  app: &App,
  nodes: &[PlaylistFolderNode],
  by_uri: &BTreeMap<&str, &PlaylistInfo>,
  pins: &[&str],
) -> Vec<Node> {
  let mut level: Vec<Node> = nodes
    .iter()
    .filter_map(|node| match node.node_type {
      PlaylistFolderNodeType::Folder => {
        let children = rootlist_nodes(app, &node.children, by_uri, pins);
        let name = node
          .name
          .clone()
          .filter(|name| !name.is_empty())
          .unwrap_or_else(|| app.strings().status.infra.unnamed_folder.to_string());
        Some(Node {
          card: Card {
            kind: CardKind::Folder,
            uri: node.uri.clone(),
            name,
            sub: count_label(playlists_in(&children), "playlist", "playlists"),
            image_url: None,
            pinned: false,
          },
          children,
        })
      }
      PlaylistFolderNodeType::Playlist => by_uri.get(node.uri.as_str()).map(|playlist| Node {
        card: playlist_card(playlist, pins.contains(&node.uri.as_str())),
        children: Vec::new(),
      }),
    })
    .collect();
  app.sort_sidebar_playlist_slots(&mut level, |node| match node.card.kind {
    CardKind::Folder => None,
    _ => by_uri.get(node.card.uri.as_str()).copied(),
  });
  level
}

/// The playlists as the Library shows them: the rootlist's folders when the engine has them,
/// else a flat list in the sidebar's order; pinned playlists first either way.
fn playlist_tree(app: &App) -> Vec<Node> {
  let all = app.all_playlists();
  let by_uri: BTreeMap<&str, &PlaylistInfo> = all.iter().map(|p| (p.uri.as_str(), p)).collect();
  let pins = present_pins(app.pinned_playlist_uris(), |uri| by_uri.contains_key(uri));
  let pinned: Vec<Node> = pins
    .iter()
    .filter_map(|uri| by_uri.get(uri))
    .map(|playlist| Node {
      card: playlist_card(playlist, true),
      children: Vec::new(),
    })
    .collect();
  let rest = match app.playlist_folder_nodes() {
    Some(rootlist) => {
      // Playlists the rootlist does not list sit at the end of the root.
      let mut placed = HashSet::new();
      fn collect<'a>(nodes: &'a [PlaylistFolderNode], placed: &mut HashSet<&'a str>) {
        for node in nodes {
          placed.insert(node.uri.as_str());
          collect(&node.children, placed);
        }
      }
      collect(rootlist, &mut placed);
      let mut complete = rootlist.clone();
      complete.extend(
        all
          .iter()
          .filter(|playlist| !placed.contains(playlist.uri.as_str()))
          .map(|playlist| PlaylistFolderNode {
            name: Some(playlist.name.clone()),
            node_type: PlaylistFolderNodeType::Playlist,
            uri: playlist.uri.clone(),
            children: Vec::new(),
          }),
      );
      rootlist_nodes(app, &complete, &by_uri, &pins)
    }
    None => {
      let mut flat: Vec<&PlaylistInfo> = all.iter().collect();
      app.sort_sidebar_playlist_slots(&mut flat, |playlist| Some(*playlist));
      flat
        .into_iter()
        .map(|playlist| Node {
          card: playlist_card(playlist, false),
          children: Vec::new(),
        })
        .collect()
    }
  };
  pinned_first(pinned, rest, |node| {
    node.card.kind != CardKind::Folder && pins.contains(&node.card.uri.as_str())
  })
}

/// Gives every playlist card without a picture of its own its mosaic, when it has one.
pub fn dress(view: &mut LibraryView, mosaics: &Mosaics) {
  fn walk(nodes: &mut [Node], mosaics: &Mosaics) {
    for node in nodes {
      if node.card.kind == CardKind::Folder {
        walk(&mut node.children, mosaics);
      } else if node.card.kind == CardKind::Playlist {
        node.card.image_url = mosaics.dress(&node.card.uri, node.card.image_url.as_deref());
      }
    }
  }
  walk(&mut view.playlists, mosaics);
}

/// The Library view, and whether the playlists (its main section) came fresh from the engine.
pub fn library_view(app: &App, before: &LibraryView) -> (LibraryView, bool) {
  let library = app.library();
  let playlists_loaded = app.playlists().is_some();
  let mut view = before.clone();
  if playlists_loaded {
    view.playlists = playlist_tree(app);
    view.editable = app
      .editable_playlists()
      .iter()
      .map(|playlist| playlist.uri.clone())
      .collect();
    let me = app.user().as_ref().map(|user| user.id.as_str());
    view.owned = app
      .all_playlists()
      .iter()
      .filter(|playlist| me.is_some() && playlist.owner_id.as_deref() == me)
      .map(|playlist| playlist.uri.clone())
      .collect();
  }
  if !library.saved_albums.pages.is_empty() {
    let mut pages: Vec<_> = library.saved_albums.pages.iter().collect();
    pages.sort_by_key(|page| page.offset);
    view.albums = pages
      .iter()
      .flat_map(|page| page.items.iter())
      .filter_map(|saved| album_card(&saved.album))
      .collect();
    view.albums_more = pages.last().is_some_and(|page| page.has_next());
  }
  if !library.saved_artists.pages.is_empty() {
    view.artists = library
      .saved_artists
      .pages
      .iter()
      .flat_map(|page| page.items.iter())
      .filter_map(artist_card)
      .collect();
    view.artists_more = app.current_saved_artists_has_more();
  }
  if !library.saved_shows.pages.is_empty() {
    let mut pages: Vec<_> = library.saved_shows.pages.iter().collect();
    pages.sort_by_key(|page| page.offset);
    let saved = app.saved_show_ids_set();
    view.podcasts = pages
      .iter()
      .flat_map(|page| page.items.iter())
      .filter(|show| show.id.as_ref().is_some_and(|id| saved.contains(id)))
      .filter_map(show_card)
      .collect();
    view.podcasts_more = pages.last().is_some_and(|page| page.has_next());
  }
  if let Some(page) = library.saved_tracks.pages.first() {
    view.liked_total = page.total;
  }
  (view, playlists_loaded)
}

/// The albums of the recently played tracks, newest first, each once.
fn recent_albums(tracks: &[TrackInfo]) -> Vec<Card> {
  let mut seen = HashSet::new();
  tracks
    .iter()
    .filter_map(|track| {
      let id = track.album_id.as_deref()?;
      seen.insert(id).then(|| Card {
        kind: CardKind::Album,
        uri: format!("spotify:album:{id}"),
        name: track.album.clone(),
        sub: track.artists.first().cloned().unwrap_or_default(),
        image_url: track.image_url.clone(),
        pinned: false,
      })
    })
    .take(RECENT)
    .collect()
}

/// Gives the Made For You cards without a picture their mosaic too: they are not in the library,
/// so `dress` never reaches them.
pub fn dress_home(view: &mut HomeView, mosaics: &Mosaics) {
  for card in view
    .made_for_you
    .iter_mut()
    .flat_map(|shelf| shelf.cards.iter_mut())
    .filter(|card| card.kind == CardKind::Playlist)
  {
    card.image_url = mosaics.dress(&card.uri, card.image_url.as_deref());
  }
}

fn made_for_you(shelves: &[DiscoverShelf]) -> Vec<Shelf> {
  shelves
    .iter()
    .filter(|shelf| !shelf.playlists.is_empty())
    .map(|shelf| Shelf {
      title: shelf.title.clone(),
      cards: shelf
        .playlists
        .iter()
        .take(MADE_PER_SHELF)
        .map(|playlist| Card {
          kind: CardKind::Playlist,
          uri: playlist.uri.clone(),
          name: playlist.name.clone(),
          sub: shelf.title.clone(),
          image_url: playlist.image_url.clone(),
          pinned: false,
        })
        .collect(),
    })
    .collect()
}

/// Home from the (already merged) library, the Made For You shelves and the recently played
/// tracks; `None` for a source the engine has not loaded keeps the previous section.
pub fn home_view(
  library: &LibraryView,
  shelves: Option<&[DiscoverShelf]>,
  recent: Option<&[TrackInfo]>,
  before: &HomeView,
) -> HomeView {
  let mut jump_back: Vec<Card> = library
    .playlist_cards()
    .into_iter()
    .take(JUMP_BACK - JUMP_BACK_ALBUMS)
    .cloned()
    .collect();
  jump_back.extend(library.albums.iter().take(JUMP_BACK_ALBUMS).cloned());
  HomeView {
    jump_back: if jump_back.is_empty() {
      before.jump_back.clone()
    } else {
      jump_back
    },
    made_for_you: shelves.map_or_else(|| before.made_for_you.clone(), made_for_you),
    recent: recent.map_or_else(|| before.recent.clone(), recent_albums),
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::plugin_api::ArtistRef;
  use crate::core::test_helpers::playlist_info;

  fn playlist(id: &str, name: &str, count: u32) -> PlaylistInfo {
    PlaylistInfo {
      track_count: count,
      ..playlist_info(id, name, "me", false)
    }
  }

  fn track_of_album(album_id: &str, album: &str) -> TrackInfo {
    TrackInfo {
      album: album.into(),
      album_id: Some(album_id.into()),
      artists: vec!["Someone".into()],
      ..crate::egui_ui::demo::track("t", "Someone", 1)
    }
  }

  #[test]
  fn a_playlist_card_counts_its_tracks_and_a_folder_its_playlists() {
    assert_eq!(playlist_card(&playlist("a", "A", 1), false).sub, "1 track");
    assert_eq!(
      playlist_card(&playlist("a", "A", 12), true).sub,
      "12 tracks"
    );
    assert!(playlist_card(&playlist("a", "A", 12), true).pinned);
    assert_eq!(count_label(3, "playlist", "playlists"), "3 playlists");
  }

  #[test]
  fn an_album_card_names_the_artists_and_the_year() {
    let album = AlbumInfo {
      id: Some("x1".into()),
      name: "Night".into(),
      artists: vec![
        ArtistRef {
          id: None,
          name: "A".into(),
        },
        ArtistRef {
          id: None,
          name: "B".into(),
        },
      ],
      release_date: Some("2021-03-04".into()),
      ..AlbumInfo::default()
    };
    let card = album_card(&album).unwrap();
    assert_eq!(card.sub, "A, B · 2021");
    assert_eq!(card.uri, "spotify:album:x1");
    assert_eq!(card.id(), "x1");
    assert!(
      album_card(&AlbumInfo::default()).is_none(),
      "no id, no card"
    );
  }

  #[test]
  fn the_recently_played_albums_are_each_listed_once_in_play_order() {
    let tracks = [
      track_of_album("a", "First"),
      track_of_album("b", "Second"),
      track_of_album("a", "First"),
    ];
    let cards = recent_albums(&tracks);
    assert_eq!(
      cards.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
      ["First", "Second"]
    );
  }

  #[test]
  fn pinned_playlists_come_first_and_leave_their_old_place() {
    let mut app = App::default();
    *app.all_playlists_mut() = vec![
      playlist("a", "A", 1),
      playlist("b", "B", 2),
      playlist("c", "C", 3),
    ];
    app.runtime_state.pinned_playlists = vec!["spotify:playlist:c".into()];
    let tree = playlist_tree(&app);
    let names: Vec<_> = tree.iter().map(|n| n.card.name.as_str()).collect();
    assert_eq!(names, ["C", "A", "B"]);
    assert!(tree[0].card.pinned && !tree[1].card.pinned);
  }

  #[test]
  fn a_section_the_engine_has_not_loaded_keeps_the_previous_one() {
    let before = LibraryView {
      playlists: vec![Node {
        card: playlist_card(&playlist("a", "Cached", 3), false),
        children: Vec::new(),
      }],
      albums: vec![album_card(&AlbumInfo {
        id: Some("z".into()),
        name: "Cached album".into(),
        ..AlbumInfo::default()
      })
      .unwrap()],
      liked_total: 99,
      ..LibraryView::default()
    };
    let (view, fresh) = library_view(&App::default(), &before);
    assert!(!fresh, "nothing was fetched yet");
    assert_eq!(view, before);
  }

  #[test]
  fn home_keeps_a_section_when_its_source_is_not_loaded_and_replaces_it_when_it_is() {
    let before = HomeView {
      jump_back: vec![playlist_card(&playlist("old", "Old", 1), false)],
      made_for_you: vec![Shelf {
        title: "Old shelf".into(),
        cards: Vec::new(),
      }],
      recent: recent_albums(&[track_of_album("o", "Old album")]),
    };
    let none = home_view(&LibraryView::default(), None, None, &before);
    assert_eq!(none, before);
    let fresh_recent = [track_of_album("n", "New album")];
    let library = LibraryView {
      playlists: vec![Node {
        card: playlist_card(&playlist("new", "New", 2), false),
        children: Vec::new(),
      }],
      ..LibraryView::default()
    };
    let home = home_view(&library, Some(&[]), Some(&fresh_recent), &before);
    assert_eq!(home.jump_back[0].name, "New");
    assert!(
      home.made_for_you.is_empty(),
      "an empty fresh answer replaces"
    );
    assert_eq!(home.recent[0].name, "New album");
  }

  #[test]
  fn made_for_you_shelves_are_capped_and_empty_ones_dropped() {
    let shelf = |title: &str, n: usize| DiscoverShelf {
      title: title.into(),
      playlists: (0..n)
        .map(|i| crate::core::app::DiscoverPlaylist {
          uri: format!("spotify:playlist:{i}"),
          name: format!("Mix {i}"),
          description: None,
          image_url: None,
        })
        .collect(),
    };
    let shelves = made_for_you(&[shelf("Daily", 9), shelf("Empty", 0)]);
    assert_eq!(shelves.len(), 1);
    assert_eq!(shelves[0].cards.len(), MADE_PER_SHELF);
  }

  #[test]
  fn library_cards_without_a_picture_get_their_mosaic_and_the_others_keep_theirs() {
    let mut mosaics = Mosaics::default();
    let covers = ["a", "b", "c", "d"].map(str::to_owned);
    mosaics.set("spotify:playlist:a".into(), covers.clone());
    mosaics.set("spotify:playlist:b".into(), covers.clone());
    let card = |id: &str, image: Option<&str>| Node {
      card: Card {
        kind: CardKind::Playlist,
        uri: format!("spotify:playlist:{id}"),
        name: id.into(),
        sub: String::new(),
        image_url: image.map(str::to_owned),
        pinned: false,
      },
      children: Vec::new(),
    };
    let mut view = LibraryView {
      playlists: vec![
        card("a", None),
        card("b", Some("https://i.scdn.co/image/own")),
        card("c", None),
      ],
      ..LibraryView::default()
    };
    dress(&mut view, &mosaics);
    let shown: Vec<_> = view
      .playlists
      .iter()
      .map(|n| n.card.image_url.clone())
      .collect();
    assert_eq!(
      shown,
      vec![
        Some(crate::egui_ui::cache::mosaic_key(&covers)),
        Some("https://i.scdn.co/image/own".into()),
        None
      ]
    );
  }

  #[test]
  fn made_for_you_cards_without_a_picture_get_their_mosaic_too() {
    let mut mosaics = Mosaics::default();
    let covers = ["a", "b", "c", "d"].map(str::to_owned);
    mosaics.set("spotify:playlist:0".into(), covers.clone());
    let card = |id: u32, image: Option<&str>| Card {
      kind: CardKind::Playlist,
      uri: format!("spotify:playlist:{id}"),
      name: format!("Mix {id}"),
      sub: String::new(),
      image_url: image.map(str::to_owned),
      pinned: false,
    };
    let mut home = HomeView {
      made_for_you: vec![Shelf {
        title: "Daily".into(),
        cards: vec![
          card(0, None),
          card(1, Some("https://i.scdn.co/image/own")),
          card(2, None),
        ],
      }],
      ..HomeView::default()
    };
    dress_home(&mut home, &mosaics);
    let shown: Vec<_> = home.made_for_you[0]
      .cards
      .iter()
      .map(|c| c.image_url.clone())
      .collect();
    assert_eq!(
      shown,
      vec![
        Some(crate::egui_ui::cache::mosaic_key(&covers)),
        Some("https://i.scdn.co/image/own".into()),
        None
      ]
    );
  }
}
