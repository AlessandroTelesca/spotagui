//! The engine's half of the one-way state flow. After each tick and each handled event the
//! loop calls [`Publisher::publish`]: it compares the display revisions with the last ones
//! it published, rebuilds only the views whose domain moved, and wakes the window. When
//! nothing moved it does no snapshot work at all. The window never locks `App`.

use super::link::Shared;
use super::model::{
  ConnectionView, NowPlaying, PlaybackView, Position, QueueView, Snapshot, StatusView,
};
use crate::core::app::{App, DisplayDomain, DisplayRevisions};
use crate::core::plugin_api::{device_list, queue_snapshot};
use std::sync::Arc;
use std::time::Instant;

/// The revisions that matter to the views, one counter per view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
  playback: u64,
  queue: u64,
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
        devices: true,
        status: true,
        connection: true,
      };
    };
    Changes {
      playback: before.playback != after.playback,
      queue: before.queue != after.queue,
      devices: before.devices != after.devices,
      status: before.status != after.status,
      connection: before.connection != after.connection,
    }
  }

  pub fn any(&self) -> bool {
    *self != Changes::default()
  }
}

pub struct Publisher {
  shared: Arc<Shared>,
  seen: Option<Seen>,
  position: Option<Position>,
}

impl Publisher {
  pub fn new(shared: Arc<Shared>) -> Self {
    Publisher {
      shared,
      seen: None,
      position: None,
    }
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
    let devices = changes.devices.then(|| Arc::new(device_list(app)));
    let status = changes.status.then(|| Arc::new(status_view(app)));
    let connection = changes.connection.then(|| Arc::new(connection_view(app)));
    self.shared.update(move |snapshot: &mut Snapshot| {
      if let Some(view) = playback {
        snapshot.playback = view;
      }
      if let Some(view) = queue {
        snapshot.queue = view;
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
      devices: 1,
      status: 1,
      connection: 1,
    }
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

  #[test]
  fn fresh_revisions_read_as_zero() {
    let revisions = DisplayRevisions::default();
    assert_eq!(Seen::of(&revisions).connection, 0);
  }
}
