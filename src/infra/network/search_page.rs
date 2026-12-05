//! `IoEvent::GetSearchPage`: one page of one kind of search hit for a window's results page.
//! Additive beside `search.rs` (the short omnibox search): it asks the same `GET search` route
//! for a single `type` with a page-sized `limit` and an `offset`, and writes only through
//! `App`'s generation-checked setters (`set_search_page`, `fail_search_page`).
//!
//! UNVERIFIED against the live service (no login in development): the route accepts `limit` up
//! to 50 and `offset` (`infra/spotify/search.rs` `MAX_LIMIT`, `Paging`), but the Pathfinder
//! persisted queries have only been seen answering the omnibox's limit of 10.

use crate::core::app::{App, SearchBatch, SearchKind, SEARCH_PAGE};
use crate::core::plugin_api::{AlbumInfo, ArtistInfo, PlaylistInfo, ShowInfo, TrackInfo};
use crate::infra::network::mapping::map_page;
use crate::infra::network::requests::spotify_api_request_json_for;
use crate::infra::network::IoEvent;
use reqwest::Method;
use rspotify::model::{
  artist::FullArtist, page::Page, playlist::SimplifiedPlaylist, show::SimplifiedShow,
  track::FullTrack, SimplifiedAlbum,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;

/// The answer's section for `kind`, as a page of `T`.
fn section<T: DeserializeOwned>(answer: &Value, key: &str) -> anyhow::Result<Page<T>> {
  let section = answer
    .get(key)
    .ok_or_else(|| anyhow::anyhow!("the search answer has no `{key}` section"))?;
  Ok(serde_json::from_value(section.clone())?)
}

/// The request's query string for one page.
pub(crate) fn page_query(
  query: &str,
  kind: SearchKind,
  offset: usize,
) -> Vec<(&'static str, String)> {
  vec![
    ("q", query.to_owned()),
    ("type", kind.wire().to_owned()),
    ("limit", SEARCH_PAGE.to_string()),
    ("offset", offset.to_string()),
  ]
}

/// Reads the page of `kind` out of a `GET search` answer: the batch and Spotify's total.
fn read_page(kind: SearchKind, answer: &Value) -> anyhow::Result<(SearchBatch, u32)> {
  Ok(match kind {
    SearchKind::Track => {
      let page = section::<FullTrack>(answer, "tracks")?;
      let items = map_page(&page, |t| TrackInfo::from(t)).items;
      (SearchBatch::Tracks(items), page.total)
    }
    SearchKind::Artist => {
      let page = section::<FullArtist>(answer, "artists")?;
      let items = map_page(&page, |a| ArtistInfo::from(a)).items;
      (SearchBatch::Artists(items), page.total)
    }
    SearchKind::Album => {
      let page = section::<SimplifiedAlbum>(answer, "albums")?;
      let items = map_page(&page, |a| AlbumInfo::from(a)).items;
      (SearchBatch::Albums(items), page.total)
    }
    SearchKind::Playlist => {
      let page = section::<SimplifiedPlaylist>(answer, "playlists")?;
      let items = map_page(&page, PlaylistInfo::from_simplified).items;
      (SearchBatch::Playlists(items), page.total)
    }
    SearchKind::Show => {
      let page = section::<SimplifiedShow>(answer, "shows")?;
      let items = map_page(&page, |s| ShowInfo::from(s)).items;
      (SearchBatch::Shows(items), page.total)
    }
  })
}

pub(super) async fn fetch_search_page(
  app: Arc<Mutex<App>>,
  query: String,
  kind: SearchKind,
  offset: usize,
  generation: u64,
) {
  let result = spotify_api_request_json_for(
    Method::GET,
    "search",
    &page_query(&query, kind, offset),
    None,
  )
  .await
  .and_then(|answer| read_page(kind, &answer));
  match result {
    Ok((batch, total)) => {
      // The hearts of the songs the page lists, as the omnibox's search asks for its own.
      let liked_check = match &batch {
        SearchBatch::Tracks(tracks) => Some(
          tracks
            .iter()
            .filter_map(|track| track.id.clone())
            .collect::<Vec<_>>(),
        ),
        _ => None,
      };
      let mut app = app.lock().await;
      app.set_search_page(generation, offset, total, batch);
      if let Some(ids) = liked_check.filter(|ids| !ids.is_empty()) {
        app.dispatch_without_spinner(IoEvent::CurrentUserSavedTracksContains(ids));
      }
    }
    Err(e) => {
      log::warn!(
        "search page ({}, offset {offset}) failed: {e:#}",
        kind.wire()
      );
      app.lock().await.fail_search_page(generation, kind);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn a_page_asks_the_search_route_for_one_type_with_the_page_limit_and_offset() {
    let query = page_query("daft punk", SearchKind::Album, 60);
    assert_eq!(
      query,
      vec![
        ("q", "daft punk".to_owned()),
        ("type", "album".to_owned()),
        ("limit", SEARCH_PAGE.to_string()),
        ("offset", "60".to_owned()),
      ]
    );
  }

  #[test]
  fn a_show_section_reads_into_shows_and_the_total() {
    let answer = json!({"shows": {
      "href": "", "limit": 30, "offset": 0, "total": 41, "next": null, "previous": null,
      "items": [],
    }});
    let (batch, total) = read_page(SearchKind::Show, &answer).unwrap();
    assert_eq!(total, 41);
    assert!(matches!(batch, SearchBatch::Shows(items) if items.is_empty()));
  }

  #[test]
  fn an_answer_without_the_asked_section_is_an_error() {
    let answer = json!({"albums": {}});
    assert!(read_page(SearchKind::Artist, &answer).is_err());
  }
}
