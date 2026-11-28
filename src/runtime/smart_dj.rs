//! The Smart DJ session on the engine thread: reads the playing playlist's tracks, asks the engine
//! for their sound features, builds the order off the loop, and takes over the play order at a
//! track boundary. The rules are the pure functions of `egui_ui::smartdj`; this file only does the
//! I/O. One session at a time, per session, never saved; it never edits a playlist.

use crate::core::action::Action;
use crate::core::app::App;
use crate::egui_ui::cache::{features, Pages};
use crate::egui_ui::link::Shared;
use crate::egui_ui::model::{PlaybackEngine, Snapshot};
use crate::egui_ui::smartdj::{self, DjView, Stage, Step};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc::UnboundedSender;

/// What the session's background work reports.
pub(super) enum Event {
  /// The playlist's tracks (None: could not be read).
  Read(String, Option<Vec<String>>),
  /// The order for the playlist.
  Ordered(String, Vec<String>),
}

struct Session {
  context: String,
  name: String,
  stage: Stage,
  all: Vec<String>,
  order: Vec<String>,
  /// The part of `order` already handed to the player.
  sent: Range<usize>,
  /// Shuffle was on when the session began: it is turned back on at the end.
  restore_shuffle: bool,
  /// Switched off after the order took over: the playlist resumes at the next track boundary.
  exiting: bool,
  done: usize,
  /// The engine is Soloist: the first hand-over is checked (it is built for it but unverified).
  soloist: bool,
  /// Set by the first hand-over under Soloist, until it is judged.
  verify: Option<Verify>,
}

/// What the first hand-over is judged against.
struct Verify {
  since: Instant,
  /// The errors the engine showed before it, so an old one does not count.
  api_error: String,
  status: Option<String>,
}

pub(super) struct Dj {
  session: Option<Session>,
  tx: UnboundedSender<Event>,
  pages: Arc<Pages>,
  shown: DjView,
}

impl Dj {
  pub(super) fn new(pages: Arc<Pages>, tx: UnboundedSender<Event>) -> Dj {
    Dj {
      session: None,
      tx,
      pages,
      shown: DjView::default(),
    }
  }

  /// Gives the engine's cache what earlier sessions saved.
  pub(super) fn seed(&self, app: &mut App) {
    let saved = features::load(&self.pages);
    if !saved.is_empty() {
      app.seed_track_features(saved);
    }
  }

  pub(super) fn toggle(&mut self, app: &mut App, snap: &Snapshot, on: bool) {
    if on {
      self.start(app, snap);
    } else {
      self.stop(app);
    }
  }

  fn start(&mut self, app: &mut App, snap: &Snapshot) {
    if self.session.is_some() {
      return;
    }
    let playback = &snap.playback;
    let Some(context) = playback
      .context_uri
      .clone()
      .filter(|uri| uri.starts_with("spotify:playlist:") || uri.starts_with("spotify:album:"))
    else {
      app.set_status_message("Smart DJ works on a playing playlist or album", 5);
      return;
    };
    let name = playback
      .context_label
      .as_ref()
      .map(|(_, name)| name.clone())
      .unwrap_or_default();
    // The DJ owns the order: shuffle would reshuffle every list it sends.
    let restore_shuffle = playback.shuffle;
    if restore_shuffle {
      app.apply(Action::SetShuffle(false));
    }
    self.session = Some(Session {
      context: context.clone(),
      name,
      stage: Stage::Reading,
      all: Vec::new(),
      order: Vec::new(),
      sent: 0..0,
      restore_shuffle,
      exiting: false,
      done: 0,
      soloist: snap.playback.engine == Some(PlaybackEngine::Soloist),
      verify: None,
    });
    let tx = self.tx.clone();
    tokio::spawn(async move {
      let uris = if context.starts_with("spotify:album:") {
        super::read_album_uris(&context).await
      } else {
        super::read_uris(&context).await
      }
      .ok();
      let _ = tx.send(Event::Read(context, uris));
    });
  }

  /// Off: before the order took over it ends at once; after, the playlist resumes at the next
  /// track boundary (a new list is never cut into the current track).
  fn stop(&mut self, app: &mut App) {
    let Some(session) = self.session.as_mut() else {
      return;
    };
    if session.stage == Stage::On && !session.sent.is_empty() {
      session.exiting = true;
    } else {
      self.finish(app);
    }
  }

  fn finish(&mut self, app: &mut App) {
    if let Some(session) = self.session.take() {
      if session.stage == Stage::Analysing {
        app.cancel_track_features();
      }
      if session.restore_shuffle {
        app.apply(Action::SetShuffle(true));
      }
    }
  }

  pub(super) fn on_event(&mut self, app: &mut App, event: Event) {
    match event {
      Event::Read(context, uris) => {
        if self.session.as_ref().is_none_or(|s| s.context != context) {
          return;
        }
        let Some(uris) = uris else {
          app.set_status_message("Smart DJ could not read the tracks", 5);
          self.finish(app);
          return;
        };
        let mut seen = HashSet::new();
        let all: Vec<String> = uris
          .into_iter()
          .filter(|uri| uri.starts_with("spotify:track:") && seen.insert(uri.clone()))
          .collect();
        if all.len() < 2 {
          app.set_status_message("Smart DJ needs at least two tracks", 5);
          self.finish(app);
          return;
        }
        app.request_track_features(all.clone());
        app.set_status_message(format!("Smart DJ is analysing {} tracks", all.len()), 5);
        if let Some(session) = self.session.as_mut() {
          session.all = all;
          session.stage = Stage::Analysing;
        }
      }
      Event::Ordered(context, order) => {
        if let Some(session) = self.session.as_mut().filter(|s| s.context == context) {
          session.order = order;
          session.sent = 0..0;
          session.stage = Stage::On;
        }
      }
    }
  }

  /// Builds the order off the loop, starting at `start`.
  fn begin_ordering(&mut self, app: &App, start: Option<String>) {
    let Some(session) = self.session.as_mut() else {
      return;
    };
    session.stage = Stage::Ordering;
    let known: HashMap<String, _> = session
      .all
      .iter()
      .filter_map(|uri| app.track_features(uri).map(|f| (uri.clone(), *f)))
      .collect();
    let all = session.all.clone();
    let context = session.context.clone();
    let tx = self.tx.clone();
    tokio::task::spawn_blocking(move || {
      let order = smartdj::plan(&all, start.as_deref(), |uri| known.get(uri).copied());
      let _ = tx.send(Event::Ordered(context, order));
    });
  }

  /// Saves what the run found, off the loop.
  fn persist(&self, app: &App) {
    let found = app.track_features_cached();
    let pages = Arc::clone(&self.pages);
    tokio::task::spawn_blocking(move || {
      let merged = features::merge(features::load(&pages), found, features::CAP);
      features::store(&pages, &merged);
    });
  }

  fn issue(&mut self, app: &mut App, from: usize) {
    let Some(session) = self.session.as_mut() else {
      return;
    };
    let list = smartdj::chunk(&session.order, from).to_vec();
    if list.is_empty() {
      return;
    }
    let first = session.sent.is_empty();
    session.sent = from..from + list.len();
    if session.soloist && first {
      session.verify = Some(Verify {
        since: Instant::now(),
        api_error: app.api_error().to_owned(),
        status: app
          .status_message_is_error()
          .then(|| app.status_message().unwrap_or_default().to_owned()),
      });
    }
    app.apply(Action::PlayUris {
      uris: list,
      offset: None,
    });
  }

  /// One engine tick.
  pub(super) fn tick(&mut self, app: &mut App, snap: &Snapshot, now: Instant) {
    let Some(session) = self.session.as_ref() else {
      return;
    };
    let playing = snap
      .playback
      .item
      .as_ref()
      .and_then(|item| item.uri.clone());
    if let Some(verify) = &session.verify {
      let error = (!app.api_error().is_empty() && app.api_error() != verify.api_error)
        || (app.status_message_is_error() && app.status_message() != verify.status.as_deref());
      let sent = &session.order[session.sent.clone()];
      let elapsed = verify.since.elapsed().as_millis() as u64;
      match smartdj::start_outcome(playing.as_deref(), sent, elapsed, error) {
        smartdj::Start::Waiting => return,
        smartdj::Start::Playing => {
          if let Some(session) = self.session.as_mut() {
            session.verify = None;
          }
        }
        smartdj::Start::Failed => {
          // The player did not take the list: the session ends and shuffle comes back.
          app.set_error_status_message("Smart DJ could not start on this player", 6);
          self.finish(app);
          return;
        }
      }
    }
    let Some(session) = self.session.as_ref() else {
      return;
    };
    let took_over = !session.sent.is_empty();
    if smartdj::session_over(
      playing.as_deref(),
      snap.playback.context_uri.as_deref(),
      &session.context,
      &session.order,
      took_over,
    ) && session.stage != Stage::Reading
    {
      self.finish(app);
      return;
    }
    match session.stage {
      Stage::Analysing => {
        let progress = app.track_features_progress();
        let done = session
          .all
          .iter()
          .filter(|uri| app.track_features_known(uri))
          .count();
        if let Some(session) = self.session.as_mut() {
          session.done = done;
        }
        if !progress.running {
          self.persist(app);
          self.begin_ordering(app, playing);
        }
      }
      Stage::On => self.tick_on(app, snap, now, playing),
      Stage::Off | Stage::Reading | Stage::Ordering => {}
    }
  }

  fn tick_on(&mut self, app: &mut App, snap: &Snapshot, now: Instant, playing: Option<String>) {
    let (Some(session), Some(playing)) = (self.session.as_ref(), playing) else {
      return;
    };
    let item = snap.playback.item.as_ref();
    let duration = item.map_or(0, |item| u64::from(item.duration_ms));
    let at = snap
      .position
      .at(now, item.is_some_and(|i| i.is_playing), duration as u32);
    let remaining = duration.saturating_sub(at);
    if session.exiting {
      if remaining <= smartdj::LEAD_MS {
        let offset = smartdj::exit_offset(&session.all, &playing);
        let context = session.context.clone();
        if let Some(offset) = offset {
          app.apply(Action::PlayContext {
            uri: context,
            offset: Some(offset),
          });
        }
        self.finish(app);
      }
      return;
    }
    if smartdj::needs_replan(
      &session.order,
      &playing,
      !session.sent.is_empty(),
      &session.all,
    ) {
      self.begin_ordering(app, Some(playing));
      return;
    }
    if let Step::Issue { from } = smartdj::step(&session.order, &playing, remaining, &session.sent)
    {
      self.issue(app, from);
    }
  }

  /// A Next press while the order plays: when the next track is not inside what was sent, the
  /// chunk from there plays now instead of the playlist's own next. True when it was handled.
  pub(super) fn intercept_next(&mut self, app: &mut App, snap: &Snapshot) -> bool {
    let Some(session) = self
      .session
      .as_ref()
      .filter(|s| s.stage == Stage::On && !s.exiting)
    else {
      return false;
    };
    let Some(playing) = snap.playback.item.as_ref().and_then(|i| i.uri.as_deref()) else {
      return false;
    };
    let Some(from) = smartdj::next_from(&session.order, playing, &session.sent) else {
      return false;
    };
    self.issue(app, from);
    true
  }

  /// What the window shows; pushed into the snapshot when it changed.
  pub(super) fn publish(&mut self, shared: &Shared) {
    let view = match &self.session {
      Some(s) if !s.exiting => DjView {
        stage: s.stage,
        name: s.name.clone(),
        done: s.done,
        total: s.all.len(),
      },
      _ => DjView::default(),
    };
    if view != self.shown {
      self.shown = view.clone();
      shared.update(|snapshot| snapshot.smart_dj = Arc::new(view));
    }
  }
}
