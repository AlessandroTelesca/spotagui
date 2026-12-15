//! Per-track information a window asks for on demand: the full details of one track (an "Info"
//! section), the sound features of many tracks (the Smart DJ), and the added-at / added-by of the
//! open playlist's rows. All of it is additive state beside the existing pages.

use super::*;

/// How many tracks' details are kept (least recently asked for goes first).
pub const TRACK_DETAILS_CAPACITY: usize = 32;

/// Who added a playlist row and when, from the playlist item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaylistItemMeta {
  /// RFC 3339 UTC timestamp.
  pub added_at: Option<String>,
  /// Spotify user id of the person who added it.
  pub added_by: Option<String>,
  /// Display name of that person when Spotify sent one (the internal API sends the id only).
  pub added_by_name: Option<String>,
}

/// The playlist rows' [`PlaylistItemMeta`] by raw playlist position, for one playlist.
#[derive(Debug, Default)]
pub struct PlaylistMetaStore {
  playlist_id: Option<String>,
  by_position: std::collections::HashMap<u32, PlaylistItemMeta>,
}

/// One track's entry in the features cache.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeatureEntry {
  Found(crate::core::smart_order::TrackFeatures),
  /// Spotify has no analysis for the track: never asked again.
  Missing,
}

/// Progress of the running (or last) features run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeaturesProgress {
  /// Tracks of the current run that still needed a request when it started.
  pub requested: usize,
  /// Of those, answered (found or missing).
  pub done: usize,
  /// Of those, answered "no analysis".
  pub missing: usize,
  /// Of those, a request that failed twice (rate limit, network): left out.
  pub failed: usize,
  pub running: bool,
}

/// The features cache and the state of its run.
#[derive(Debug, Default)]
pub struct FeaturesStore {
  entries: std::collections::HashMap<String, FeatureEntry>,
  /// Bumped by every request and cancel: a run whose generation is old stops at its next step.
  generation: u64,
  progress: FeaturesProgress,
}

/// All of this module's state, one field on `App`.
#[derive(Debug, Default)]
pub struct TrackInfoState {
  details: std::collections::VecDeque<(String, crate::core::track_details::TrackDetails)>,
  playlist_meta: PlaylistMetaStore,
  features: FeaturesStore,
  revision: u64,
}

impl App {
  /// Ask for everything known about a track (`spotify:track:...`). The answer lands in
  /// [`App::track_details`]; asking again for a track already held is free, a failed audio part is
  /// retried. Local files, episodes and other sources are ignored.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn request_track_details(&mut self, uri: &str) {
    if !uri.starts_with("spotify:track:") {
      return;
    }
    let state = &mut self.track_info;
    if let Some(at) = state.details.iter().position(|(held, _)| held == uri) {
      let held = &state.details[at].1;
      let retry = matches!(
        held.audio_status,
        crate::core::track_details::AudioStatus::Failed
      ) || matches!(
        held.metadata_status,
        crate::core::track_details::AudioStatus::Failed
      );
      // Most recently asked for goes last.
      if let Some(entry) = state.details.remove(at) {
        state.details.push_back(entry);
      }
      if !retry {
        return;
      }
    } else {
      state.details.push_back((
        uri.to_string(),
        crate::core::track_details::TrackDetails {
          uri: uri.to_string(),
          ..crate::core::track_details::TrackDetails::default()
        },
      ));
      while state.details.len() > TRACK_DETAILS_CAPACITY {
        state.details.pop_front();
      }
    }
    if let Some((_, details)) = state.details.back_mut() {
      details.audio_status = crate::core::track_details::AudioStatus::Loading;
      details.metadata_status = crate::core::track_details::AudioStatus::Loading;
    }
    state.revision += 1;
    self.dispatch_without_spinner(IoEvent::GetTrackDetails(uri.to_string()));
  }

  /// The details of `uri`, when requested; its fields fill in as the answers land (a fresh entry
  /// has only `uri` set). `None` for a track never requested or pushed out of the 32-entry cache.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_details(&self, uri: &str) -> Option<&crate::core::track_details::TrackDetails> {
    self
      .track_info
      .details
      .iter()
      .find(|(held, _)| held == uri)
      .map(|(_, details)| details)
  }

  /// Bumped whenever details, features or playlist-row metadata change: a window repaints when it
  /// moves. (No `DisplayDomain`: that enum is part of the browser frontend's protocol.)
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_info_revision(&self) -> u64 {
    self.track_info.revision
  }

  /// Stores the metadata part of a details answer (keeps the audio part already there).
  pub(crate) fn set_track_details(
    &mut self,
    mut details: crate::core::track_details::TrackDetails,
  ) {
    let state = &mut self.track_info;
    if let Some((_, held)) = state
      .details
      .iter_mut()
      .find(|(uri, _)| *uri == details.uri)
    {
      details.audio = held.audio.take();
      details.audio_status = held.audio_status;
      details.metadata_status = crate::core::track_details::AudioStatus::Ready;
      *held = details;
      state.revision += 1;
    }
  }

  /// Marks the metadata part as unknown or failed (the entry keeps only its uri).
  pub(crate) fn set_track_metadata_status(
    &mut self,
    uri: &str,
    status: crate::core::track_details::AudioStatus,
  ) {
    let state = &mut self.track_info;
    if let Some((_, held)) = state.details.iter_mut().find(|(held, _)| held == uri) {
      held.metadata_status = status;
      state.revision += 1;
    }
  }

  /// Stores the audio part of a details answer.
  pub(crate) fn set_track_audio(
    &mut self,
    uri: &str,
    status: crate::core::track_details::AudioStatus,
    audio: Option<crate::core::track_details::AudioSummary>,
  ) {
    let state = &mut self.track_info;
    if let Some((_, held)) = state.details.iter_mut().find(|(held, _)| held == uri) {
      held.audio = audio;
      held.audio_status = status;
      state.revision += 1;
    }
  }

  /// Fetch the sound features of `uris` (Spotify track uris; duplicates, local files and tracks
  /// already known are skipped). One request in flight, paced; asking again replaces the run in
  /// progress (the cache is kept). Read the results with [`App::track_features`] and the progress
  /// with [`App::track_features_progress`].
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn request_track_features(&mut self, uris: Vec<String>) {
    let features = &mut self.track_info.features;
    let mut seen = std::collections::HashSet::new();
    let wanted: Vec<String> = uris
      .into_iter()
      .filter(|uri| uri.starts_with("spotify:track:") && seen.insert(uri.clone()))
      .filter(|uri| !features.entries.contains_key(uri))
      .collect();
    features.generation += 1;
    features.progress = FeaturesProgress {
      requested: wanted.len(),
      running: !wanted.is_empty(),
      ..FeaturesProgress::default()
    };
    self.track_info.revision += 1;
    if wanted.is_empty() {
      return;
    }
    let generation = self.track_info.features.generation;
    self.dispatch_without_spinner(IoEvent::GetTrackFeatures(wanted, generation));
  }

  /// Stops the running features run at its next step (what is cached stays).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn cancel_track_features(&mut self) {
    let features = &mut self.track_info.features;
    features.generation += 1;
    features.progress.running = false;
    self.track_info.revision += 1;
  }

  /// The features of a track, `None` when unknown or without an analysis.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_features(&self, uri: &str) -> Option<&crate::core::smart_order::TrackFeatures> {
    match self.track_info.features.entries.get(uri)? {
      FeatureEntry::Found(features) => Some(features),
      FeatureEntry::Missing => None,
    }
  }

  /// True when Spotify answered for `uri` (features or "has none"): nothing more to wait for.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_features_known(&self, uri: &str) -> bool {
    self.track_info.features.entries.contains_key(uri)
  }

  /// Progress of the current features run.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_features_progress(&self) -> FeaturesProgress {
    self.track_info.features.progress
  }

  /// Everything cached, for a window that persists it (`uri`, features), found entries only.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_features_cached(&self) -> Vec<(String, crate::core::smart_order::TrackFeatures)> {
    self
      .track_info
      .features
      .entries
      .iter()
      .filter_map(|(uri, entry)| match entry {
        FeatureEntry::Found(features) => Some((uri.clone(), *features)),
        FeatureEntry::Missing => None,
      })
      .collect()
  }

  /// Seeds the cache from what a window persisted; never overwrites a fresher entry.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn seed_track_features(
    &mut self,
    entries: Vec<(String, crate::core::smart_order::TrackFeatures)>,
  ) {
    let cache = &mut self.track_info.features.entries;
    for (uri, features) in entries {
      cache.entry(uri).or_insert(FeatureEntry::Found(features));
    }
    self.track_info.revision += 1;
  }

  /// The tracks Spotify answered "no analysis" for, for a window that persists them so they are
  /// not asked again at the next start.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn track_features_missing(&self) -> Vec<String> {
    self
      .track_info
      .features
      .entries
      .iter()
      .filter(|(_, entry)| matches!(entry, FeatureEntry::Missing))
      .map(|(uri, _)| uri.clone())
      .collect()
  }

  /// Seeds "Spotify has no analysis" answers a window persisted; never overwrites an entry.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn seed_track_features_missing(&mut self, uris: Vec<String>) {
    let cache = &mut self.track_info.features.entries;
    for uri in uris {
      cache.entry(uri).or_insert(FeatureEntry::Missing);
    }
    self.track_info.revision += 1;
  }

  /// Whether a features run of this generation should go on.
  pub(crate) fn track_features_run_is_current(&self, generation: u64) -> bool {
    self.track_info.features.generation == generation
  }

  /// Whether `uri` still needs a request (not cached).
  pub(crate) fn track_features_needed(&self, uri: &str) -> bool {
    !self.track_info.features.entries.contains_key(uri)
  }

  /// Stores one answer of a run; ignored when the run was replaced meanwhile.
  pub(crate) fn set_track_feature(
    &mut self,
    generation: u64,
    uri: &str,
    entry: Option<FeatureEntry>,
  ) {
    let features = &mut self.track_info.features;
    if features.generation != generation {
      return;
    }
    match entry {
      Some(entry) => {
        if matches!(entry, FeatureEntry::Missing) {
          features.progress.missing += 1;
        }
        features.entries.insert(uri.to_string(), entry);
      }
      None => features.progress.failed += 1,
    }
    features.progress.done += 1;
    self.track_info.revision += 1;
  }

  /// Marks the run finished (only when it is still the current one).
  pub(crate) fn finish_track_features_run(&mut self, generation: u64) {
    if self.track_info.features.generation == generation {
      self.track_info.features.progress.running = false;
      self.track_info.revision += 1;
    }
  }

  /// Records the added-at / added-by of one page of a playlist's raw items (offset = raw position
  /// of the first one). A different playlist than the held one replaces the store.
  pub(crate) fn record_playlist_item_meta(
    &mut self,
    playlist_id: &str,
    entries: Vec<(u32, PlaylistItemMeta)>,
  ) {
    let store = &mut self.track_info.playlist_meta;
    if store.playlist_id.as_deref() != Some(playlist_id) {
      store.playlist_id = Some(playlist_id.to_string());
      store.by_position.clear();
    }
    store.by_position.extend(entries);
    self.track_info.revision += 1;
  }

  /// Who added the playlist row at raw position `position` of `playlist_id`, and when. `None`
  /// when that playlist is not the last one read, the row is not loaded, or Spotify sent nothing
  /// (Spotify-made playlists carry no adder; very old items no date).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn playlist_item_meta(
    &self,
    playlist_id: &str,
    position: usize,
  ) -> Option<&PlaylistItemMeta> {
    let store = &self.track_info.playlist_meta;
    if store.playlist_id.as_deref() != Some(playlist_id) {
      return None;
    }
    store.by_position.get(&u32::try_from(position).ok()?)
  }

  /// [`App::playlist_item_meta`] for a row of the open playlist's track table: the row index maps
  /// to the raw position through `playlist_track_positions`.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn playlist_item_meta_for_row(&self, row: usize) -> Option<&PlaylistItemMeta> {
    let playlist = self.current_playlist_track_table_id()?;
    let position = self.playlist_track_positions.as_ref()?.get(row).copied()?;
    self.playlist_item_meta(playlist.id(), position)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::smart_order::TrackFeatures;
  use crate::core::track_details::AudioStatus;
  use crate::core::user_config::UserConfig;
  use std::sync::mpsc::{channel, Receiver};

  fn app_with_events() -> (App, Receiver<IoEvent>) {
    let (tx, rx) = channel();
    (App::new(tx, UserConfig::new(), None), rx)
  }

  const URI: &str = "spotify:track:4uLU6hMCjMI75M1A2tKUQC";

  #[test]
  fn asking_for_details_dispatches_once_and_keeps_the_entry() {
    let (mut app, rx) = app_with_events();
    app.request_track_details(URI);
    assert!(matches!(rx.try_recv(), Ok(IoEvent::GetTrackDetails(uri)) if uri == URI));
    assert_eq!(app.track_details(URI).map(|d| d.uri.as_str()), Some(URI));
    app.request_track_details(URI);
    assert!(rx.try_recv().is_err(), "a held track is not fetched again");
  }

  #[test]
  fn a_failed_audio_part_is_asked_again() {
    let (mut app, rx) = app_with_events();
    app.request_track_details(URI);
    let _ = rx.try_recv();
    app.set_track_audio(URI, AudioStatus::Failed, None);
    app.request_track_details(URI);
    assert!(matches!(rx.try_recv(), Ok(IoEvent::GetTrackDetails(_))));
  }

  #[test]
  fn only_spotify_tracks_are_requested() {
    let (mut app, rx) = app_with_events();
    app.request_track_details("spotify:episode:abc");
    app.request_track_details("file:///a.flac");
    assert!(rx.try_recv().is_err());
  }

  #[test]
  fn the_details_cache_keeps_the_newest_thirty_two() {
    let (mut app, _rx) = app_with_events();
    for i in 0..40 {
      app.request_track_details(&format!("spotify:track:{i:022}"));
    }
    assert!(app
      .track_details(&format!("spotify:track:{:022}", 0))
      .is_none());
    assert!(app
      .track_details(&format!("spotify:track:{:022}", 39))
      .is_some());
    assert_eq!(app.track_info.details.len(), TRACK_DETAILS_CAPACITY);
  }

  #[test]
  fn missing_answers_can_be_saved_and_seeded_without_replacing_found_ones() {
    let (mut app, _rx) = app_with_events();
    let found = "spotify:track:found".to_string();
    app.seed_track_features(vec![(found.clone(), TrackFeatures::default())]);
    app.seed_track_features_missing(vec![found.clone(), "spotify:track:none".into()]);
    assert_eq!(app.track_features_missing(), vec!["spotify:track:none"]);
    assert!(app.track_features(&found).is_some(), "found stays found");
    assert!(app.track_features_known("spotify:track:none"));
  }

  #[test]
  fn a_features_request_skips_duplicates_and_known_tracks_and_a_new_run_replaces_the_old() {
    let (mut app, rx) = app_with_events();
    let a = "spotify:track:a".to_string();
    let b = "spotify:track:b".to_string();
    app.seed_track_features(vec![(a.clone(), TrackFeatures::default())]);
    app.request_track_features(vec![a, b.clone(), b.clone(), "file:///x".into()]);
    let Ok(IoEvent::GetTrackFeatures(uris, generation)) = rx.try_recv() else {
      panic!("no features event");
    };
    assert_eq!(uris, vec![b.clone()]);
    assert_eq!(app.track_features_progress().requested, 1);
    assert!(app.track_features_run_is_current(generation));
    app.cancel_track_features();
    assert!(!app.track_features_run_is_current(generation));
    app.set_track_feature(generation, &b, Some(FeatureEntry::Missing));
    assert!(!app.track_features_known(&b), "a stale run writes nothing");
  }

  #[test]
  fn answers_count_toward_progress() {
    let (mut app, rx) = app_with_events();
    app.request_track_features(vec!["spotify:track:a".into(), "spotify:track:b".into()]);
    let Ok(IoEvent::GetTrackFeatures(_, generation)) = rx.try_recv() else {
      panic!();
    };
    let found = FeatureEntry::Found(TrackFeatures {
      tempo: Some(120.0),
      ..Default::default()
    });
    app.set_track_feature(generation, "spotify:track:a", Some(found));
    app.set_track_feature(generation, "spotify:track:b", None);
    let progress = app.track_features_progress();
    assert_eq!(
      (progress.requested, progress.done, progress.failed),
      (2, 2, 1)
    );
    assert_eq!(
      app.track_features("spotify:track:a").and_then(|f| f.tempo),
      Some(120.0)
    );
    assert!(
      !app.track_features_known("spotify:track:b"),
      "a failure is retried by a later run"
    );
    app.finish_track_features_run(generation);
    assert!(!app.track_features_progress().running);
  }

  #[test]
  fn playlist_meta_is_kept_per_playlist_by_position() {
    let (mut app, _rx) = app_with_events();
    let meta = PlaylistItemMeta {
      added_at: Some("2024-01-02T03:04:05+00:00".into()),
      added_by: Some("u1".into()),
      ..Default::default()
    };
    app.record_playlist_item_meta("pl1", vec![(3, meta.clone())]);
    assert_eq!(app.playlist_item_meta("pl1", 3), Some(&meta));
    assert_eq!(app.playlist_item_meta("pl1", 4), None);
    assert_eq!(app.playlist_item_meta("pl2", 3), None);
    app.record_playlist_item_meta("pl2", vec![(0, meta.clone())]);
    assert_eq!(
      app.playlist_item_meta("pl1", 3),
      None,
      "another playlist replaces the store"
    );
  }
}
