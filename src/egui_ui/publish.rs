//! The engine's half of the one-way state flow. After each tick and each handled event the
//! loop calls [`Publisher::publish`]: it compares the display revisions with the last ones
//! it published, rebuilds only the views whose domain moved, and wakes the window. When
//! nothing moved it does no snapshot work at all. The window never locks `App`.

use super::cache::{PageKey, Pages};
use super::link::Shared;
use super::model::{
  ConnectionView, HistoryView, NowPlaying, PlaybackEngine, PlaybackView, Position, QueueView,
  Repeat, SavedPlayback, Snapshot, StatusView,
};
use crate::core::app::{App, DisplayDomain, DisplayRevisions};
use crate::core::plugin_api::{device_list, queue_snapshot, recently_played_snapshot};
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
  connection: u64,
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
      // The user loads with the library, and a login finishing bumps the settings.
      connection: get(DisplayDomain::Library)
        .wrapping_add(get(DisplayDomain::Settings))
        .wrapping_add(get(DisplayDomain::Source)),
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
  pub connection: bool,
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
        connection: true,
      };
    };
    Changes {
      playback: before.playback != after.playback,
      queue: before.queue != after.queue,
      history: before.history != after.history,
      devices: before.devices != after.devices,
      status: before.status != after.status,
      connection: before.connection != after.connection,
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
}

pub struct Publisher {
  shared: Arc<Shared>,
  pages: Arc<Pages>,
  seen: Option<Seen>,
  position: Option<Position>,
  playback: Option<Arc<PlaybackView>>,
}

impl Publisher {
  pub fn new(shared: Arc<Shared>, pages: Arc<Pages>) -> Self {
    Publisher {
      shared,
      pages,
      seen: None,
      position: None,
      playback: None,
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
    let playback = changes.playback.then(|| Arc::new(playback_view(app)));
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
    let devices = changes.devices.then(|| Arc::new(device_list(app)));
    let status = changes.status.then(|| Arc::new(status_view(app)));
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
      if let Some(view) = devices {
        snapshot.devices = view;
      }
      if let Some(view) = status {
        snapshot.status = view;
      }
      if let Some(view) = connection {
        snapshot.connection = view;
      }
    });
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
  let (snapshot, volume, device, liked, _quality, _context) = app.playback_view();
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

  fn seen() -> Seen {
    Seen {
      playback: 1,
      queue: 1,
      history: 1,
      devices: 1,
      status: 1,
      connection: 1,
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
      };
    });
    let mut publisher = Publisher::new(Arc::clone(&shared), pages);
    publisher.publish(&App::default(), Instant::now());
    let snapshot = shared.snapshot();
    assert!(!snapshot.stale.any());
    assert!(snapshot.playback.item.is_none());
  }

  #[test]
  fn fresh_revisions_read_as_zero() {
    let revisions = DisplayRevisions::default();
    assert_eq!(Seen::of(&revisions).connection, 0);
  }
}
