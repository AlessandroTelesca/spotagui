//! The engine's half of the one-way state flow. After each tick and each handled event the
//! loop calls [`Publisher::publish`]: it compares the display revisions with the last ones
//! it published, rebuilds only the views whose domain moved, and wakes the window. When
//! nothing moved it does no snapshot work at all. The window never locks `App`.

use super::cache::{PageKey, Pages};
use super::catalogue;
use super::link::Shared;
use super::model::{
  quality_label, ChoiceOption, ConnectionView, HistoryView, HomeView, LibraryView, NowPlaying,
  Pairing, PlaybackEngine, PlaybackView, Position, QueueView, Repeat, RowButton, RowValue,
  SavedPlayback, SettingRow, SettingsView, Snapshot, SoloistTexts, StatusView,
};
use crate::core::app::{App, DisplayDomain, DisplayRevisions, SettingItem, SettingValue};
use crate::core::plugin_api::{
  device_list, queue_snapshot, recently_played_snapshot, PlaylistInfo,
};
use rspotify::model::RepeatState;
use std::sync::Arc;
use std::time::Instant;

/// The revisions that matter to the views, one counter per view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
  playback: u64,
  queue: u64,
  history: u64,
  devices: u64,
  status: u64,
  settings: u64,
  connection: u64,
  /// The library lists and the liked songs' count.
  library: u64,
  discover: u64,
}

impl Seen {
  pub fn of(revisions: &DisplayRevisions) -> Seen {
    let get = |domain| revisions.get(domain);
    Seen {
      playback: get(DisplayDomain::Playback),
      queue: get(DisplayDomain::Queue),
      history: get(DisplayDomain::RecentlyPlayed),
      devices: get(DisplayDomain::Devices),
      status: get(DisplayDomain::Status),
      settings: get(DisplayDomain::Settings),
      // The user loads with the library, and a login finishing bumps the settings.
      connection: get(DisplayDomain::Library)
        .wrapping_add(get(DisplayDomain::Settings))
        .wrapping_add(get(DisplayDomain::Source)),
      library: get(DisplayDomain::Library).wrapping_add(get(DisplayDomain::LikedSongs)),
      discover: get(DisplayDomain::Discover),
    }
  }
}

/// Which views must be rebuilt.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
  pub playback: bool,
  pub queue: bool,
  pub history: bool,
  pub devices: bool,
  pub status: bool,
  pub settings: bool,
  pub connection: bool,
  pub library: bool,
  pub discover: bool,
}

impl Changes {
  /// Everything counts as changed before the first publish.
  pub fn between(before: Option<&Seen>, after: &Seen) -> Changes {
    let Some(before) = before else {
      return Changes {
        playback: true,
        queue: true,
        history: true,
        devices: true,
        status: true,
        settings: true,
        connection: true,
        library: true,
        discover: true,
      };
    };
    Changes {
      playback: before.playback != after.playback,
      queue: before.queue != after.queue,
      history: before.history != after.history,
      devices: before.devices != after.devices,
      status: before.status != after.status,
      settings: before.settings != after.settings,
      connection: before.connection != after.connection,
      library: before.library != after.library,
      discover: before.discover != after.discover,
    }
  }

  pub fn any(&self) -> bool {
    *self != Changes::default()
  }
}

/// Fills the snapshot from the last session's page files, marking those views stale. Playback
/// is shown paused with the saved playhead, whatever it was doing when it was saved.
pub fn restore(snapshot: &mut Snapshot, pages: &Pages, now: Instant) {
  if let Some(saved) = pages.load::<SavedPlayback<PlaybackView>>(&PageKey::Playback) {
    let mut view = saved.view;
    if let Some(item) = view.item.as_mut() {
      item.is_playing = false;
    }
    snapshot.playback = Arc::new(view);
    snapshot.position = Position::new(saved.position_ms, now);
    snapshot.stale.playback = true;
  }
  if let Some(view) = pages.load::<QueueView>(&PageKey::Queue) {
    snapshot.queue = Arc::new(view);
    snapshot.stale.queue = true;
  }
  if let Some(view) = pages.load::<HistoryView>(&PageKey::History) {
    snapshot.history = Arc::new(view);
    snapshot.stale.history = true;
  }
  if let Some(view) = pages.load::<HomeView>(&PageKey::Home) {
    snapshot.home = Arc::new(view);
    snapshot.stale.home = true;
  }
  if let Some(view) = pages.load::<LibraryView>(&PageKey::Library) {
    snapshot.library = Arc::new(view);
    snapshot.stale.library = true;
  }
}

pub struct Publisher {
  shared: Arc<Shared>,
  pages: Arc<Pages>,
  seen: Option<Seen>,
  position: Option<Position>,
  playback: Option<Arc<PlaybackView>>,
  settings: Option<Arc<SettingsView>>,
}

impl Publisher {
  pub fn new(shared: Arc<Shared>, pages: Arc<Pages>) -> Self {
    Publisher {
      shared,
      pages,
      seen: None,
      position: None,
      playback: None,
      settings: None,
    }
  }

  /// The engine is stopping: save the playhead where it ended.
  pub fn finish(&self, app: &App) {
    if let Some(view) = &self.playback {
      self.store_playback(view, app);
    }
    self.pages.flush();
  }

  fn store_playback(&self, view: &PlaybackView, app: &App) {
    let position_ms = app.playback_position_ms().map_or(0, |ms| ms as u64);
    self
      .pages
      .store(&PageKey::Playback, &SavedPlayback { view, position_ms });
  }

  /// Publishes what changed since the last call, and the playhead.
  pub fn publish(&mut self, app: &App, now: Instant) {
    self.publish_views(app);
    self.publish_position(app, now);
  }

  fn publish_views(&mut self, app: &App) {
    let seen = Seen::of(&app.display_revisions());
    let changes = Changes::between(self.seen.as_ref(), &seen);
    self.seen = Some(seen);
    if !changes.any() {
      return;
    }
    // The library moves the playing playlist's cover in, so it rebuilds this view too; one that
    // came out the same publishes nothing.
    let playback = (changes.playback || changes.connection)
      .then(|| playback_view(app))
      .filter(|view| self.playback.as_deref() != Some(view))
      .map(Arc::new);
    let queue = changes.queue.then(|| Arc::new(queue_view(app)));
    // Off the shared lock: the writer thread does the disk work.
    if let Some(view) = &playback {
      self.store_playback(view, app);
      self.playback = Some(Arc::clone(view));
    }
    if let Some(view) = &queue {
      self.pages.store(&PageKey::Queue, &**view);
    }
    let history = changes.history.then(|| Arc::new(history_view(app)));
    if let Some(view) = &history {
      self.pages.store(&PageKey::History, &**view);
    }
    let (library, home, fresh) = self.catalogue(app, &changes);
    let devices = changes.devices.then(|| Arc::new(device_list(app)));
    let status = changes.status.then(|| Arc::new(status_view(app)));
    // The Soloist state moves with the settings, the status line (pairing, a finished download)
    // and the playback (the stream measured); a rebuilt view that came out the same publishes nothing.
    let settings = (changes.settings || changes.status || changes.playback)
      .then(|| settings_view(app))
      .filter(|view| self.settings.as_deref() != Some(view))
      .map(Arc::new);
    if let Some(view) = &settings {
      self.settings = Some(Arc::clone(view));
    }
    let connection = changes.connection.then(|| Arc::new(connection_view(app)));
    self.shared.update(move |snapshot: &mut Snapshot| {
      if let Some(view) = playback {
        snapshot.playback = view;
        snapshot.stale.playback = false;
      }
      if let Some(view) = queue {
        snapshot.queue = view;
        snapshot.stale.queue = false;
      }
      if let Some(view) = history {
        snapshot.history = view;
        snapshot.stale.history = false;
      }
      if let Some(view) = library {
        snapshot.library = view;
      }
      if let Some(view) = home {
        snapshot.home = view;
      }
      if fresh {
        // The playlists are the main section: once they are in, the pages are no longer last session's.
        snapshot.stale.library = false;
        snapshot.stale.home = false;
      }
      if let Some(view) = devices {
        snapshot.devices = view;
      }
      if let Some(view) = status {
        snapshot.status = view;
      }
      if let Some(view) = settings {
        snapshot.settings = view;
      }
      if let Some(view) = connection {
        snapshot.connection = view;
      }
    });
  }

  /// The Home and Library views when something they read moved and they came out different from
  /// the ones on screen, and whether the engine has loaded the playlists (the pages are fresh).
  /// A changed view is also saved as a page snapshot.
  fn catalogue(
    &self,
    app: &App,
    changes: &Changes,
  ) -> (Option<Arc<LibraryView>>, Option<Arc<HomeView>>, bool) {
    let fresh = app.playlists().is_some();
    if !(changes.library || changes.discover || changes.history) {
      return (None, None, false);
    }
    let before = self.shared.snapshot();
    let library = catalogue::library_view(app, &before.library).0;
    let home = catalogue::home_view(
      &library,
      app.discover_view().shelves.as_deref(),
      app
        .recently_played
        .as_ref()
        .map(|page| page.items.as_slice()),
      &before.home,
    );
    let library = (library != *before.library).then(|| Arc::new(library));
    let home = (home != *before.home).then(|| Arc::new(home));
    if let Some(view) = &library {
      self.pages.store(&PageKey::Library, &**view);
    }
    if let Some(view) = &home {
      self.pages.store(&PageKey::Home, &**view);
    }
    (library, home, fresh)
  }

  /// The position is no revision: send it every tick, and wake the window only when it jumped
  /// (a seek while paused), because a playing window repaints on its own.
  fn publish_position(&mut self, app: &App, now: Instant) {
    let Some(ms) = app.playback_position_ms() else {
      return;
    };
    let next = Position::new(ms as u64, now);
    let playing = app
      .playback_view()
      .0
      .as_ref()
      .is_some_and(|snapshot| snapshot.is_playing);
    let jumped = self
      .position
      .is_some_and(|previous| previous.jumped_to(&next, playing));
    self.position = Some(next);
    if jumped {
      self.shared.update(|snapshot| snapshot.position = next);
    } else {
      self
        .shared
        .update_quietly(|snapshot| snapshot.position = next);
    }
  }
}

fn playback_view(app: &App) -> PlaybackView {
  let (snapshot, volume, device, liked, quality, _context) = app.playback_view();
  PlaybackView {
    item: snapshot.as_ref().map(|snapshot| NowPlaying {
      title: snapshot.metadata.title.clone(),
      artists: snapshot.metadata.artists.clone(),
      album: snapshot.metadata.album.clone(),
      image_url: snapshot.metadata.image_url.clone(),
      duration_ms: snapshot.metadata.duration_ms,
      uri: snapshot.item_uri.clone(),
      is_playing: snapshot.is_playing,
      is_live: snapshot.is_live,
    }),
    volume_percent: (*volume).min(100) as u8,
    device: device.clone(),
    liked: *liked,
    shuffle: snapshot.as_ref().is_some_and(|snapshot| snapshot.shuffle),
    repeat: match snapshot.as_ref().and_then(|snapshot| snapshot.repeat) {
      Some(RepeatState::Context) => Repeat::Context,
      Some(RepeatState::Track) => Repeat::Track,
      _ => Repeat::Off,
    },
    engine: engine_of(
      app.soloist_is_target(),
      app.is_streaming_active && app.native_device_id.is_some(),
      device.as_deref(),
      &app.user_config.behavior.streaming_device_name,
    ),
    quality: quality_label(quality.as_deref()).map(str::to_owned),
    context_image_url: snapshot.as_ref().and_then(|snapshot| {
      context_image(
        snapshot.context_uri.as_deref(),
        app.all_playlists(),
        snapshot.metadata.image_url.as_deref(),
      )
    }),
  }
}

/// The cover of the playing context: a playlist's own from the library, an album's is the
/// playing track's. Other contexts (Liked Songs, an artist) have none the engine knows cheaply.
fn context_image(
  uri: Option<&str>,
  playlists: &[PlaylistInfo],
  track_image: Option<&str>,
) -> Option<String> {
  let uri = uri?;
  match uri.split(':').nth(1)? {
    "playlist" => playlists
      .iter()
      .find(|playlist| playlist.uri == uri)
      .and_then(|playlist| playlist.image_url.clone()),
    "album" => track_image.map(str::to_owned),
    _ => None,
  }
}

/// Which engine plays on this app's own device, if the playback runs there: Soloist when it is
/// the target, librespot when its device is up and the playing device carries this app's name.
fn engine_of(
  soloist_is_target: bool,
  librespot_up: bool,
  playing_device: Option<&str>,
  own_device_name: &str,
) -> Option<PlaybackEngine> {
  if soloist_is_target {
    Some(PlaybackEngine::Soloist)
  } else if librespot_up && playing_device == Some(own_device_name) {
    Some(PlaybackEngine::Librespot)
  } else {
    None
  }
}

/// The rows the Soloist setup shows, in the order it shows them.
const SOLOIST_ROWS: [&str; 5] = [
  "behavior.playback_engine",
  "behavior.soloist_path",
  "behavior.soloist_api_key",
  "behavior.soloist_audio_quality",
  "behavior.streaming_bitrate",
];

/// One schema row as a view row. A password becomes "set or not" here and nowhere else, so the
/// key's text goes no further than this function's argument.
pub fn setting_row(
  item: &SettingItem,
  label_of: impl Fn(&str, &str) -> String,
  hint: Option<String>,
  button: Option<(String, bool)>,
) -> SettingRow {
  let value = match &item.value {
    SettingValue::Bool(value) => RowValue::Bool(*value),
    SettingValue::Number(value) => RowValue::Number(*value),
    SettingValue::String(value)
    | SettingValue::Color(value)
    | SettingValue::Key(value)
    | SettingValue::Preset(value) => RowValue::Text(value.clone()),
    SettingValue::Cycle(value, options) => RowValue::Choice {
      value: value.clone(),
      options: options
        .iter()
        .map(|option| ChoiceOption {
          value: (*option).to_owned(),
          label: label_of(&item.id, option),
        })
        .collect(),
    },
    SettingValue::Secret(value) => RowValue::Secret {
      set: !value.trim().is_empty(),
    },
  };
  SettingRow {
    id: item.id.clone(),
    name: item.name.clone(),
    description: item.description.clone(),
    value,
    button: button.map(|(label, busy)| RowButton { label, busy }),
    enabled: hint.is_none(),
    hint,
  }
}

/// How far Soloist has got, from the three facts that tell.
pub fn pairing_of(waiting_for_pairing: bool, logged_in: bool, running: bool) -> Pairing {
  if waiting_for_pairing {
    Pairing::Waiting
  } else if logged_in {
    Pairing::Paired
  } else if running {
    Pairing::Starting
  } else {
    Pairing::Off
  }
}

/// The engine's texts for the Soloist setup: the web GUI's offer and pairing dialogs, in the
/// language the engine runs in.
pub fn soloist_texts(strings: &crate::core::i18n::Strings, device: &str) -> SoloistTexts {
  let popups = &strings.popups;
  SoloistTexts {
    title: popups.soloist_offer_title.to_owned(),
    body: popups.soloist_offer_body.to_owned(),
    steps: vec![
      popups.soloist_offer_step_download.to_owned(),
      popups.soloist_offer_step_key.to_owned(),
      popups.soloist_offer_step_engine.to_owned(),
    ],
    pair_title: popups.soloist_pair_title.to_owned(),
    pair_steps: vec![
      popups.soloist_pair_open.to_owned(),
      popups.soloist_pair_pick(device),
    ],
    waiting: popups.soloist_pair_waiting.to_owned(),
    paired: strings.status.infra.soloist_paired.to_owned(),
    key_env: strings.status.infra.soloist_key_env_wins.to_owned(),
  }
}

/// The settings rows of the Soloist setup, with their option labels and availability from the
/// engine's schema, and the Soloist state beside them.
pub fn settings_view(app: &App) -> SettingsView {
  let items = app.behavior_setting_items();
  let strings = app.strings();
  let rows: Vec<SettingRow> = SOLOIST_ROWS
    .iter()
    .filter_map(|id| items.iter().find(|item| item.id == *id))
    .map(|item| {
      let hint = app
        .availability(crate::core::app::setting_requirement(&item.id))
        .localized_hint(strings);
      let label_of = |id: &str, option: &str| strings.settings.option_label(id, option).to_owned();
      setting_row(
        item,
        label_of,
        hint,
        app
          .setting_button_label(&item.id)
          .map(|(label, busy)| (label.to_owned(), busy)),
      )
    })
    .collect();
  let device = app.user_config.behavior.streaming_device_name.clone();
  let installed = rows.iter().any(|row| {
    row.id == "behavior.soloist_path"
      && matches!(&row.value, RowValue::Text(path) if !path.is_empty() && std::path::Path::new(path).is_file())
  });
  let logged_in = app
    .soloist_link()
    .is_some_and(|link| link.snapshot().logged_in);
  let running = app.soloist_engine_installed() || crate::infra::soloist::supervisor::running();
  SettingsView {
    has_soloist: rows.iter().any(|row| row.id == "behavior.playback_engine"),
    rows,
    installed,
    key_from_env: crate::infra::soloist::auth::key_with(
      std::env::var(crate::infra::soloist::auth::KEY_ENV).ok(),
      None,
    )
    .is_some(),
    pairing: pairing_of(app.soloist_pairing_device().is_some(), logged_in, running),
    texts: soloist_texts(strings, &device),
    device_name: device,
  }
}

fn history_view(app: &App) -> HistoryView {
  HistoryView {
    tracks: recently_played_snapshot(app),
  }
}

fn queue_view(app: &App) -> QueueView {
  QueueView {
    spotify: queue_snapshot(app),
    native: app.queue_view().1.clone(),
  }
}

fn status_view(app: &App) -> StatusView {
  StatusView {
    message: app.status_message().map(str::to_owned),
    is_error: app.status_message_is_error(),
    api_error: app.api_error().to_owned(),
    soloist_offer: app.soloist_offer_shows(),
    soloist_pairing: app.soloist_pairing_device().map(str::to_owned),
  }
}

fn connection_view(app: &App) -> ConnectionView {
  ConnectionView {
    spotify_connected: app.spotify_connected,
    user: app
      .user()
      .as_ref()
      .map(|user| user.display_name.clone().unwrap_or_else(|| user.id.clone())),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_playing_contexts_cover_is_the_playlists_own_or_the_albums_track_cover() {
    let mut playlist = crate::core::test_helpers::playlist_info("p1", "Mix", "me", false);
    playlist.image_url = Some("https://i.scdn.co/image/playlist".into());
    let lists = [playlist];
    let track = Some("https://i.scdn.co/image/track");
    let of = |uri| context_image(uri, &lists, track);
    assert_eq!(
      of(Some("spotify:playlist:p1")).as_deref(),
      Some("https://i.scdn.co/image/playlist")
    );
    assert_eq!(of(Some("spotify:playlist:other")), None);
    assert_eq!(of(Some("spotify:album:a1")).as_deref(), track);
    assert_eq!(of(Some("spotify:artist:a1")), None);
    assert_eq!(of(Some("spotify:user:me:collection")), None);
    assert_eq!(of(None), None);
  }

  fn seen() -> Seen {
    Seen {
      playback: 1,
      queue: 1,
      history: 1,
      devices: 1,
      status: 1,
      settings: 1,
      connection: 1,
      library: 1,
      discover: 1,
    }
  }

  #[test]
  fn soloist_is_the_engine_when_it_is_the_target_and_librespot_only_on_its_own_device() {
    assert_eq!(
      engine_of(true, false, Some("Phone"), "spotagui"),
      Some(PlaybackEngine::Soloist)
    );
    assert_eq!(
      engine_of(false, true, Some("spotagui"), "spotagui"),
      Some(PlaybackEngine::Librespot)
    );
    assert_eq!(engine_of(false, true, Some("Phone"), "spotagui"), None);
    assert_eq!(engine_of(false, false, Some("spotagui"), "spotagui"), None);
  }

  #[test]
  fn the_first_publish_rebuilds_every_view() {
    let changes = Changes::between(None, &seen());
    assert!(
      changes.playback && changes.queue && changes.devices && changes.status && changes.connection
    );
  }

  #[test]
  fn unchanged_revisions_rebuild_nothing() {
    let changes = Changes::between(Some(&seen()), &seen());
    assert!(!changes.any());
  }

  #[test]
  fn only_the_domain_that_moved_is_rebuilt() {
    let after = Seen { queue: 2, ..seen() };
    let changes = Changes::between(Some(&seen()), &after);
    assert_eq!(
      changes,
      Changes {
        queue: true,
        ..Changes::default()
      }
    );
  }

  #[test]
  fn a_wrapped_counter_still_counts_as_moved() {
    let before = Seen {
      status: u64::MAX,
      ..seen()
    };
    let after = Seen {
      status: 0,
      ..seen()
    };
    assert!(Changes::between(Some(&before), &after).status);
  }

  fn saved_pages(dir: &std::path::Path) -> Pages {
    Pages::open(
      dir.to_path_buf(),
      1 << 20,
      std::time::Duration::from_millis(1),
    )
  }

  fn playing_view() -> PlaybackView {
    PlaybackView {
      item: Some(NowPlaying {
        title: "Last song".into(),
        is_playing: true,
        duration_ms: 200_000,
        ..NowPlaying::default()
      }),
      ..PlaybackView::default()
    }
  }

  #[test]
  fn the_queue_and_history_views_survive_a_restart_through_the_page_cache() {
    let dir = tempfile::tempdir().unwrap();
    let pages = saved_pages(dir.path());
    let track = |name: &str| crate::core::plugin_api::TrackInfo {
      name: name.into(),
      uri: Some(format!("spotify:track:{name}")),
      ..crate::egui_ui::demo::track(name, "Someone", 1)
    };
    let queue = QueueView {
      spotify: Default::default(),
      native: vec![track("queued")],
    };
    let history = HistoryView {
      tracks: vec![track("heard"), track("heard before")],
    };
    pages.store(&PageKey::Queue, &queue);
    pages.store(&PageKey::History, &history);
    pages.flush();
    let mut snapshot = Snapshot::default();
    restore(&mut snapshot, &saved_pages(dir.path()), Instant::now());
    assert_eq!(*snapshot.queue, queue);
    assert_eq!(*snapshot.history, history);
    assert!(snapshot.stale.queue && snapshot.stale.history);
  }

  #[test]
  fn a_restored_playback_is_paused_at_the_saved_position_and_marked_stale() {
    let dir = tempfile::tempdir().unwrap();
    let pages = saved_pages(dir.path());
    let view = playing_view();
    pages.store(
      &PageKey::Playback,
      &SavedPlayback {
        view: &view,
        position_ms: 42_000,
      },
    );
    pages.flush();
    let mut snapshot = Snapshot::default();
    let now = Instant::now();
    restore(&mut snapshot, &saved_pages(dir.path()), now);
    assert!(snapshot.stale.playback && !snapshot.stale.queue);
    assert_eq!(snapshot.playback.item.as_ref().unwrap().title, "Last song");
    assert!(!snapshot.is_playing());
    let later = now + std::time::Duration::from_secs(30);
    assert_eq!(snapshot.position_now(later), 42_000);
  }

  #[test]
  fn a_fresh_view_replaces_the_stale_one_and_clears_the_stale_mark() {
    let dir = tempfile::tempdir().unwrap();
    let pages = Arc::new(saved_pages(dir.path()));
    let shared = Shared::new(eframe::egui::Context::default());
    shared.update(|snapshot| {
      snapshot.playback = Arc::new(playing_view());
      snapshot.stale = crate::egui_ui::model::Stale {
        playback: true,
        queue: true,
        history: true,
        home: false,
        library: false,
      };
    });
    let mut publisher = Publisher::new(Arc::clone(&shared), pages);
    publisher.publish(&App::default(), Instant::now());
    let snapshot = shared.snapshot();
    assert!(!snapshot.stale.any());
    assert!(snapshot.playback.item.is_none());
  }

  #[test]
  fn the_first_publish_fills_the_settings_view_and_an_unchanged_one_is_not_published_again() {
    let dir = tempfile::tempdir().unwrap();
    let pages = Arc::new(saved_pages(dir.path()));
    let shared = Shared::new(eframe::egui::Context::default());
    let mut publisher = Publisher::new(Arc::clone(&shared), pages);
    let app = App::default();
    publisher.publish(&app, Instant::now());
    let first = shared.snapshot().settings;
    assert!(first.has_soloist);
    assert_eq!(first.rows.len(), 5);
    // A status-only change rebuilds the view, finds it equal and keeps the same `Arc`.
    let mut app = app;
    app.set_status_message("hello", 5);
    publisher.publish(&app, Instant::now());
    assert!(Arc::ptr_eq(&first, &shared.snapshot().settings));
  }

  #[test]
  fn fresh_revisions_read_as_zero() {
    let revisions = DisplayRevisions::default();
    assert_eq!(Seen::of(&revisions).connection, 0);
  }

  #[test]
  fn home_and_library_survive_a_restart_stale_and_the_engines_answer_replaces_them_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let pages = Arc::new(saved_pages(dir.path()));
    pages.store(&PageKey::Home, &crate::egui_ui::demo::home());
    pages.store(&PageKey::Library, &crate::egui_ui::demo::library());
    pages.flush();
    let mut snapshot = Snapshot::default();
    restore(&mut snapshot, &saved_pages(dir.path()), Instant::now());
    assert_eq!(*snapshot.home, crate::egui_ui::demo::home());
    assert_eq!(*snapshot.library, crate::egui_ui::demo::library());
    assert!(snapshot.stale.home && snapshot.stale.library);

    let shared = Shared::new(eframe::egui::Context::default());
    shared.update(|s| *s = snapshot);
    let mut publisher = Publisher::new(Arc::clone(&shared), pages);
    // The engine is up but has loaded nothing yet: the saved pages stay, still stale.
    let mut app = App::default();
    publisher.publish(&app, Instant::now());
    let waiting = shared.snapshot();
    assert_eq!(*waiting.library, crate::egui_ui::demo::library());
    assert!(waiting.stale.library && waiting.stale.home);
    // The playlists arrive: that section is replaced, the others keep their saved content, and
    // the pages are no longer stale.
    *app.playlists_mut() = Some(Default::default());
    *app.all_playlists_mut() = vec![crate::core::test_helpers::playlist_info(
      "n", "New list", "me", false,
    )];
    publisher.publish(&app, Instant::now());
    let fresh = shared.snapshot();
    assert_eq!(fresh.library.playlists.len(), 1);
    assert_eq!(fresh.library.playlists[0].card.name, "New list");
    assert_eq!(fresh.library.albums, crate::egui_ui::demo::library().albums);
    assert_eq!(fresh.home.jump_back[0].name, "New list");
    assert!(!fresh.stale.library && !fresh.stale.home);
  }
}
