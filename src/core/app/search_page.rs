//! The deep search a window's results page asks for: one list per kind (songs, artists, albums,
//! playlists, shows) that grows page by page. Additive state beside `SearchResult` (the short
//! lists the omnibox and the other frontends read): neither touches the other. A new query starts
//! every list over and counts a new generation, so an answer for an older query is dropped.

use super::*;
use crate::core::plugin_api::{AlbumInfo, ArtistInfo, PlaylistInfo, ShowInfo, TrackInfo};

/// How many hits one page of the deep search asks for. Why: the internal search answers up to 50
/// (`infra/spotify/search.rs` `MAX_LIMIT`); 30 fills a tall window and keeps one answer quick.
pub const SEARCH_PAGE: usize = 30;

/// A kind of hit the deep search lists.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchKind {
  Track,
  Artist,
  Album,
  Playlist,
  Show,
}

impl SearchKind {
  /// The Web API `type` value.
  pub fn wire(self) -> &'static str {
    match self {
      SearchKind::Track => "track",
      SearchKind::Artist => "artist",
      SearchKind::Album => "album",
      SearchKind::Playlist => "playlist",
      SearchKind::Show => "show",
    }
  }
}

/// One kind's hits so far.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchList<T> {
  pub items: Vec<T>,
  /// How many hits Spotify says there are in all.
  pub total: u32,
  /// A page is on its way.
  pub loading: bool,
  /// The last page failed to arrive (asking again retries).
  pub failed: bool,
  /// A page came back empty: nothing follows.
  pub exhausted: bool,
}

impl<T> Default for SearchList<T> {
  fn default() -> Self {
    SearchList {
      items: Vec::new(),
      total: 0,
      loading: false,
      failed: false,
      exhausted: false,
    }
  }
}

impl<T> SearchList<T> {
  /// More hits than the list holds may be asked for.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn has_more(&self) -> bool {
    !self.exhausted && (self.items.len() as u32) < self.total
  }
}

/// A page of hits of one kind.
#[derive(Debug, Clone)]
pub enum SearchBatch {
  Tracks(Vec<TrackInfo>),
  Artists(Vec<ArtistInfo>),
  Albums(Vec<AlbumInfo>),
  Playlists(Vec<PlaylistInfo>),
  Shows(Vec<ShowInfo>),
}

/// All of this module's state, one field on `App`.
#[derive(Debug, Default)]
pub struct SearchPageState {
  query: Option<String>,
  generation: u64,
  revision: u64,
  tracks: SearchList<TrackInfo>,
  artists: SearchList<ArtistInfo>,
  albums: SearchList<AlbumInfo>,
  playlists: SearchList<PlaylistInfo>,
  shows: SearchList<ShowInfo>,
}

impl SearchPageState {
  /// The query the lists answer.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn query(&self) -> Option<&str> {
    self.query.as_deref()
  }
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn tracks(&self) -> &SearchList<TrackInfo> {
    &self.tracks
  }
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn artists(&self) -> &SearchList<ArtistInfo> {
    &self.artists
  }
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn albums(&self) -> &SearchList<AlbumInfo> {
    &self.albums
  }
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn playlists(&self) -> &SearchList<PlaylistInfo> {
    &self.playlists
  }
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn shows(&self) -> &SearchList<ShowInfo> {
    &self.shows
  }

  /// The kind's `loading`, `failed` and `exhausted` flags and its length.
  fn flags(&mut self, kind: SearchKind) -> (&mut bool, &mut bool, &mut bool, usize) {
    macro_rules! flags {
      ($list:expr) => {
        (
          &mut $list.loading,
          &mut $list.failed,
          &mut $list.exhausted,
          $list.items.len(),
        )
      };
    }
    match kind {
      SearchKind::Track => flags!(self.tracks),
      SearchKind::Artist => flags!(self.artists),
      SearchKind::Album => flags!(self.albums),
      SearchKind::Playlist => flags!(self.playlists),
      SearchKind::Show => flags!(self.shows),
    }
  }

  fn start_over(&mut self, query: &str) {
    *self = SearchPageState {
      query: Some(query.to_owned()),
      generation: self.generation + 1,
      revision: self.revision + 1,
      ..SearchPageState::default()
    };
  }
}

impl App {
  /// Ask for the page of `kind` hits that follows what the list for `query` holds (`offset` is the
  /// list's length: a gap or a repeat is ignored). A new `query` starts every list over. Does
  /// nothing while a page of this kind is on its way or when the list is complete.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn request_search_page(&mut self, query: &str, kind: SearchKind, offset: usize) {
    let query = query.trim();
    if query.is_empty() {
      return;
    }
    let state = &mut self.search_page;
    if state.query.as_deref() != Some(query) {
      state.start_over(query);
    }
    let generation = state.generation;
    let (loading, failed, exhausted, len) = state.flags(kind);
    if *loading || *exhausted || len != offset {
      return;
    }
    *loading = true;
    *failed = false;
    state.revision += 1;
    self.dispatch_without_spinner(IoEvent::GetSearchPage {
      query: query.to_owned(),
      kind,
      offset,
      generation,
    });
  }

  /// The deep search's lists.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn search_page(&self) -> &SearchPageState {
    &self.search_page
  }

  /// Bumped whenever a list changes: a window rebuilds its view when it moves.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn search_page_revision(&self) -> u64 {
    self.search_page.revision
  }

  /// Appends a page that answers the request of `generation` (dropped when a newer query began or
  /// the list is not at `offset`). `total` is Spotify's count of all hits.
  pub(crate) fn set_search_page(
    &mut self,
    generation: u64,
    offset: usize,
    total: u32,
    batch: SearchBatch,
  ) {
    let state = &mut self.search_page;
    if state.generation != generation {
      return;
    }
    macro_rules! append {
      ($list:expr, $items:expr) => {{
        let list = &mut $list;
        if list.items.len() != offset {
          return;
        }
        list.exhausted = $items.is_empty();
        list.items.extend($items);
        list.total = total.max(list.items.len() as u32);
        list.loading = false;
        list.failed = false;
      }};
    }
    match batch {
      SearchBatch::Tracks(items) => append!(state.tracks, items),
      SearchBatch::Artists(items) => append!(state.artists, items),
      SearchBatch::Albums(items) => append!(state.albums, items),
      SearchBatch::Playlists(items) => append!(state.playlists, items),
      SearchBatch::Shows(items) => append!(state.shows, items),
    }
    state.revision += 1;
  }

  /// The request of `generation` for `kind` failed: the list stops loading and may be asked again.
  pub(crate) fn fail_search_page(&mut self, generation: u64, kind: SearchKind) {
    let state = &mut self.search_page;
    if state.generation != generation {
      return;
    }
    let (loading, failed, _, _) = state.flags(kind);
    *loading = false;
    *failed = true;
    state.revision += 1;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::mpsc::Receiver;

  fn app() -> (App, Receiver<IoEvent>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let app = App::new(
      tx,
      crate::core::user_config::UserConfig::new(),
      Some(std::time::SystemTime::now()),
    );
    (app, rx)
  }

  fn artists(names: &[&str]) -> SearchBatch {
    SearchBatch::Artists(
      names
        .iter()
        .map(|name| ArtistInfo {
          name: (*name).into(),
          ..ArtistInfo::default()
        })
        .collect(),
    )
  }

  fn asked(rx: &Receiver<IoEvent>) -> Option<(String, SearchKind, usize, u64)> {
    match rx.try_recv() {
      Ok(IoEvent::GetSearchPage {
        query,
        kind,
        offset,
        generation,
      }) => Some((query, kind, offset, generation)),
      _ => None,
    }
  }

  #[test]
  fn asking_for_a_kind_sends_one_request_until_its_answer_lands() {
    let (mut app, rx) = app();
    app.request_search_page(" daft ", SearchKind::Artist, 0);
    app.request_search_page("daft", SearchKind::Artist, 0);
    let (query, kind, offset, generation) = asked(&rx).expect("one request");
    assert_eq!(
      (query.as_str(), kind, offset),
      ("daft", SearchKind::Artist, 0)
    );
    assert!(asked(&rx).is_none(), "the second ask is a repeat");
    assert!(app.search_page().artists().loading);
    app.set_search_page(generation, 0, 55, artists(&["A", "B"]));
    let list = app.search_page().artists();
    assert_eq!((list.items.len(), list.total, list.loading), (2, 55, false));
    assert!(list.has_more());
  }

  #[test]
  fn the_next_page_is_asked_at_the_length_held_and_a_gap_is_ignored() {
    let (mut app, rx) = app();
    app.request_search_page("daft", SearchKind::Artist, 0);
    let (.., generation) = asked(&rx).unwrap();
    app.set_search_page(generation, 0, 5, artists(&["A", "B"]));
    app.request_search_page("daft", SearchKind::Artist, 7);
    assert!(asked(&rx).is_none());
    app.request_search_page("daft", SearchKind::Artist, 2);
    assert_eq!(asked(&rx).map(|(_, _, offset, _)| offset), Some(2));
    // A page that arrives twice is added once.
    app.set_search_page(generation, 2, 5, artists(&["C"]));
    app.set_search_page(generation, 2, 5, artists(&["C"]));
    assert_eq!(app.search_page().artists().items.len(), 3);
  }

  #[test]
  fn an_answer_for_an_older_query_is_dropped() {
    let (mut app, rx) = app();
    app.request_search_page("daft", SearchKind::Artist, 0);
    let (.., old) = asked(&rx).unwrap();
    app.request_search_page("punk", SearchKind::Artist, 0);
    let (query, .., new) = asked(&rx).unwrap();
    assert_eq!(query, "punk");
    assert_ne!(old, new);
    app.set_search_page(old, 0, 1, artists(&["Stale"]));
    assert!(app.search_page().artists().items.is_empty());
    assert_eq!(app.search_page().query(), Some("punk"));
    app.set_search_page(new, 0, 1, artists(&["Fresh"]));
    assert_eq!(app.search_page().artists().items[0].name, "Fresh");
  }

  #[test]
  fn a_failed_page_may_be_asked_again_and_an_empty_page_ends_the_list() {
    let (mut app, rx) = app();
    app.request_search_page("daft", SearchKind::Show, 0);
    let (.., generation) = asked(&rx).unwrap();
    app.fail_search_page(generation, SearchKind::Show);
    assert!(app.search_page().shows().failed);
    app.request_search_page("daft", SearchKind::Show, 0);
    assert!(asked(&rx).is_some(), "a failure is retried");
    app.set_search_page(generation, 0, 0, SearchBatch::Shows(Vec::new()));
    assert!(app.search_page().shows().exhausted);
    app.request_search_page("daft", SearchKind::Show, 0);
    assert!(asked(&rx).is_none(), "nothing follows an empty page");
  }

  #[test]
  fn a_blank_query_asks_nothing() {
    let (mut app, rx) = app();
    app.request_search_page("   ", SearchKind::Track, 0);
    assert!(asked(&rx).is_none());
    assert_eq!(app.search_page().query(), None);
  }
}
