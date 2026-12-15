use super::*;
use crate::core::mixed_plan::{self as plan, Entry, Kind, Played, Repeat, Step};
use rspotify::model::enums::RepeatState;
use std::collections::HashSet;
use std::sync::Arc;

/// How long before the end of a Spotify song its boundary acts, on top of one tick: the pump, the
/// existence check of the file and the pause of the player take this long to land, and the tick
/// only sees the position every `tick_rate_milliseconds` (250 by default), so the song's last
/// part is seen at a random point of that interval. Measured in code, not on a stopwatch: the
/// window's tick is `behavior.tick_rate_milliseconds`, and the start of a file is one IoEvent
/// through the serial pump plus a blocking existence check.
const LEAD_MS: u64 = 150;
/// A track change this close to the end of the song before it is a natural end (not a jump).
const NATURAL_END_MS: u64 = 1_500;
/// How long a start of ours may take before it is judged failed.
const START_PATIENCE: Duration = Duration::from_secs(10);
/// How long a file may take to decode and start before it is judged failed (a decode takes well
/// under a second; a refused or rejected file leaves silence until this is over).
const FILE_PATIENCE: Duration = Duration::from_secs(6);
/// How long a window start waits for the playlist's order before it falls back to a plain start.
const READ_PATIENCE: Duration = Duration::from_secs(8);
/// How long after an edit of the playlist its order is read again.
const REFRESH_DELAY: Duration = Duration::from_millis(2_500);
/// A queue head is also started from the playlist's continuation: at most this many uris.
const CONTINUATION_MAX: usize = 50;

/// What a transport key asks of a mixed session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
  Next,
  /// A previous press: a song past 3 seconds restarts, else it steps back.
  Previous,
  /// A previous that always steps back.
  ForcePrevious,
}

/// Where a window start of a mixed playlist begins.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub enum Target {
  /// The first playable entry (the Play button of a playlist).
  First,
  /// This entry: its uri as the playlist holds it, the row it was clicked at (a hint for a
  /// playlist that holds the song twice) and, for a local entry, the file.
  Entry {
    uri: String,
    position: Option<usize>,
    file: Option<String>,
  },
}

/// A start the window asks for in a playlist that holds local songs.
#[derive(Debug, Clone, PartialEq)]
pub struct MixedPlay {
  pub playlist: String,
  /// Every entry in the order they are to play; `None` when the window does not hold the whole
  /// playlist (the engine reads it).
  pub order: Option<Vec<Entry>>,
  /// `Some(sort)` when `order` is a sorted or filtered view (`sort` is the table's
  /// `sorting.criteria`), not the playlist's own order.
  pub shown: Option<Option<String>>,
  /// The shuffle state the start is for, when the window knows it before the engine does (a
  /// shuffle press and a Play in one gesture); `None` reads the engine's own.
  pub shuffle: Option<bool>,
  pub target: Target,
}

/// Which side plays now.
#[derive(Debug, Clone, PartialEq)]
enum Phase {
  /// The Spotify player plays the playlist context.
  Spotify,
  /// One of our files plays. `entry` is its place in the order; a queued file has none.
  Local {
    entry: Option<usize>,
    file: String,
    since: Instant,
    confirmed: bool,
    /// The Spotify song that was playing when the file was started (to tell, at the end, whether
    /// the player moved on by itself).
    from_uri: Option<String>,
  },
}

#[derive(Debug)]
struct Session {
  playlist: String,
  order: Arc<Vec<Entry>>,
  /// A sorted or filtered view: its `sorting.criteria`.
  shown: Option<Option<String>>,
  /// The last known place in the order (the last context song while a queued song plays).
  index: usize,
  phase: Phase,
  played: HashSet<usize>,
  history: Vec<Played>,
  last_uri: Option<String>,
  last_remaining: Option<u64>,
  /// Counts the Spotify songs seen; a boundary acts once per song.
  seq: u64,
  acted_seq: Option<u64>,
  /// A Spotify start of ours: the uri to wait for before judging track changes again.
  expect: Option<(String, Instant)>,
  /// A queued song that plays now: the context's place stays where it was.
  queued_uri: Option<String>,
  on_queued: bool,
  shuffle: bool,
  repeat: Repeat,
  /// The repeat state the Spotify player last reported: what the player holds while a file plays.
  spotify_repeat: Repeat,
}

/// The order of one playlist, kept after a session ends so a restart costs no read.
#[derive(Debug)]
struct Orders {
  playlist: String,
  entries: Arc<Vec<Entry>>,
  /// Whether any entry is a playable local song, counted once (the tick asks every time).
  has_local: bool,
}

impl Orders {
  fn new(playlist: String, entries: Arc<Vec<Entry>>) -> Self {
    let has_local = plan::has_local(&entries);
    Self {
      playlist,
      entries,
      has_local,
    }
  }
}

/// A window start waiting for the order to be read.
#[derive(Debug)]
struct Pending {
  play: MixedPlay,
  since: Instant,
}

/// The random source of the shuffle's inserts. A script makes a test deterministic.
#[derive(Debug)]
struct Dice {
  state: u64,
  script: Vec<f64>,
}

impl Dice {
  fn seeded() -> Self {
    let nanos = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map_or(1, |d| d.as_nanos() as u64);
    Self {
      state: nanos | 1,
      script: Vec::new(),
    }
  }

  fn next(&mut self) -> f64 {
    if !self.script.is_empty() {
      return self.script.remove(0);
    }
    // xorshift64*: plenty for a choice of which song comes next.
    self.state ^= self.state >> 12;
    self.state ^= self.state << 25;
    self.state ^= self.state >> 27;
    let value = self.state.wrapping_mul(0x2545_F491_4F6C_DD1D);
    (value >> 11) as f64 / (1u64 << 53) as f64
  }
}

/// Everything the mixed playlist keeps on `App` (private; `core/app/mixed_playlist.rs` only).
#[derive(Debug)]
pub(super) struct MixedState {
  /// The runtime has a local library to match entries against. Without one nothing is read.
  library_ready: bool,
  cache: Option<Orders>,
  session: Option<Session>,
  /// The playlist the runtime should read now (taken by `mixed_take_read`).
  want_read: Option<String>,
  /// The playlist being read.
  reading: Option<String>,
  pending: Option<Pending>,
  /// A playlist was edited: its order is read again once the service has taken the edit in.
  refresh_after: Option<(String, Instant)>,
  /// Set while spotagui itself dispatches a start, so it is not read as the user's start.
  own_dispatch: bool,
  dice: Dice,
  /// What the Spotify player holds now, where a test needs to say.
  #[cfg(test)]
  held_item_for_test: Option<Option<String>>,
}

impl Default for MixedState {
  fn default() -> Self {
    Self {
      library_ready: false,
      cache: None,
      session: None,
      want_read: None,
      reading: None,
      pending: None,
      refresh_after: None,
      own_dispatch: false,
      dice: Dice::seeded(),
      #[cfg(test)]
      held_item_for_test: None,
    }
  }
}

/// What the tick reads about playback, so the decisions run on plain values.
#[derive(Debug, Clone, Default)]
pub(super) struct Observation {
  /// Spotify's player (ours: Soloist or the native player) is the owner of the sound.
  pub(super) ours: bool,
  /// The playing item's uri and the playlist context it plays in.
  pub(super) uri: Option<String>,
  pub(super) context: Option<String>,
  pub(super) remaining_ms: Option<u64>,
  pub(super) playing: bool,
  pub(super) shuffle: bool,
  pub(super) repeat: Repeat,
  /// How long before the end a boundary acts.
  pub(super) lead_ms: u64,
  /// The decoded local session, when one exists.
  pub(super) local: Option<LocalObservation>,
  /// The decoded repeat mode (what the bar shows while a file plays).
  pub(super) decoded_repeat: Repeat,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LocalObservation {
  pub(super) file: Option<String>,
  pub(super) advancing: bool,
  pub(super) finished: bool,
}

fn repeat_of_state(state: RepeatState) -> Repeat {
  match state {
    RepeatState::Off => Repeat::Off,
    RepeatState::Context => Repeat::All,
    RepeatState::Track => Repeat::One,
  }
}

fn repeat_of_mode(mode: RepeatMode) -> Repeat {
  match mode {
    RepeatMode::Off => Repeat::Off,
    RepeatMode::Context => Repeat::All,
    RepeatMode::Track => Repeat::One,
  }
}

fn mode_of_repeat(repeat: Repeat) -> RepeatMode {
  match repeat {
    Repeat::Off => RepeatMode::Off,
    Repeat::All => RepeatMode::Context,
    Repeat::One => RepeatMode::Track,
  }
}

/// A playlist that mixes Spotify songs with local files, played in its order.
///
/// Spotify's player keeps playing the real playlist context (it skips the local entries by
/// itself); spotagui only knows the playlist's order and inserts the local files: it starts the
/// file just before the Spotify song before it ends (or right after, when the player stepped over
/// it), and starts the playlist again at the right song when the file ends. Decisions are the pure
/// functions of `core/mixed_plan.rs`; the tick feeds them an [`Observation`].
///
/// Why watch and insert, and not an own list of songs for the player: an own list would replace
/// Spotify's queue view, its shuffle, its repeat and what other devices show of the context, and
/// would have to copy every playlist edit. Why on `App` and not in the runtime (as the Smart DJ
/// is): Next and Previous also come from MPRIS and other paths that only pass `App` methods or
/// IoEvents.
///
/// Why: "having them in a playlist with not local songs is still broken. it does not just play the
/// next song in the playlist, and if i play a not localsong and the next is a local song it just
/// skips to te next not local song" (user).
impl App {
  /// The runtime has (or no longer has) a local library the entries can match against. A change
  /// forgets every known order (the files an entry matches may differ now) and refreshes the
  /// playlist of a running session.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_set_library(&mut self, ready: bool) {
    self.mixed.library_ready = ready;
    self.mixed.cache = None;
    if let Some(session) = self.mixed.session.as_ref() {
      if ready && session.shown.is_none() {
        self.mixed.want_read = Some(session.playlist.clone());
      }
    }
  }

  /// The playlist was edited (an add, a removal, a move): its known order is stale, and the one
  /// of a running session is read again a moment later (the service takes an edit in
  /// asynchronously, and a read right away would still show the old list).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_playlist_edited(&mut self, playlist: &str) {
    if self
      .mixed
      .cache
      .as_ref()
      .is_some_and(|c| c.playlist == playlist)
    {
      self.mixed.cache = None;
    }
    if self.mixed.library_ready {
      self.mixed.refresh_after = Some((playlist.to_owned(), Instant::now() + REFRESH_DELAY));
    }
  }

  /// The playlist the runtime should read the order of now, once.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_take_read(&mut self) -> Option<String> {
    if self.mixed.reading.is_some() {
      return None;
    }
    let playlist = self.mixed.want_read.take()?;
    self.mixed.reading = Some(playlist.clone());
    log::info!("[mixed] order requested");
    Some(playlist)
  }

  /// The runtime read `playlist` and resolved its local entries (`None`: it could not be read).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_order_read(&mut self, playlist: String, entries: Option<Vec<Entry>>) {
    if self.mixed.reading.as_deref() == Some(playlist.as_str()) {
      self.mixed.reading = None;
    }
    let Some(entries) = entries else {
      log::info!("[mixed] order not read, falling back to a plain start where one waits");
      self.mixed_read_failed(&playlist);
      return;
    };
    let locals = entries.iter().filter(|e| e.is_local()).count();
    let skipped = entries.iter().filter(|e| e.kind == Kind::Skip).count();
    log::info!(
      "[mixed] adopted: {} entries, {locals} local, {skipped} unplayable",
      entries.len()
    );
    let entries = Arc::new(entries);
    self.mixed.cache = Some(Orders::new(playlist.clone(), Arc::clone(&entries)));
    // A running session on this playlist takes the fresh order, keeping its place.
    if let Some(session) = self.mixed.session.as_mut() {
      if session.playlist == playlist && session.shown.is_none() {
        let anchor = session.last_uri.clone().or_else(|| match &session.phase {
          Phase::Local { file, .. } => Some(file.clone()),
          Phase::Spotify => None,
        });
        session.order = Arc::clone(&entries);
        if let Some(at) = anchor.and_then(|uri| plan::find_from(&entries, &uri, 0)) {
          session.index = at;
        } else {
          session.index = session.index.min(entries.len().saturating_sub(1));
        }
        session.played.clear();
      }
    }
    if let Some(pending) = self.mixed.pending.take_if(|p| p.play.playlist == playlist) {
      let mut play = pending.play;
      play.order = Some((*entries).clone());
      self.mixed_play(play);
    }
  }

  /// A read failed: a waiting start goes ahead plainly, and nothing is read again for this
  /// playlist until it is edited or the library changes.
  fn mixed_read_failed(&mut self, playlist: &str) {
    self.mixed.cache = Some(Orders::new(playlist.to_owned(), Arc::new(Vec::new())));
    if let Some(pending) = self.mixed.pending.take_if(|p| p.play.playlist == playlist) {
      self.mixed_plain_start(&pending.play);
    }
  }

  /// The window asks to play a playlist that holds local songs, from `play.target`.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_play(&mut self, play: MixedPlay) {
    let order: Option<Arc<Vec<Entry>>> = match (&play.order, play.shown.is_some()) {
      (Some(order), shown) => {
        let order = Arc::new(order.clone());
        if !shown {
          self.mixed.cache = Some(Orders::new(play.playlist.clone(), Arc::clone(&order)));
        }
        Some(order)
      }
      (None, _) => self
        .mixed
        .cache
        .as_ref()
        .filter(|c| c.playlist == play.playlist)
        .map(|c| Arc::clone(&c.entries)),
    };
    let Some(order) = order else {
      // The order is not known: the runtime reads it, and the start waits for it.
      log::info!("[mixed] start waits for the order");
      self.mixed.want_read = Some(play.playlist.clone());
      self.mixed.pending = Some(Pending {
        play,
        since: Instant::now(),
      });
      return;
    };
    if !plan::has_local(&order) {
      // Nothing local to insert: the start is the plain one and nothing is kept.
      self.mixed_end("no local song in the playlist");
      self.mixed_plain_start(&play);
      return;
    }
    let start = match &play.target {
      Target::First => plan::first_playable(&order),
      Target::Entry { uri, position, .. } => position
        .filter(|&at| {
          order
            .get(at)
            .is_some_and(|e| &e.uri == uri && e.is_playable())
        })
        .or_else(|| {
          order
            .iter()
            .position(|entry| &entry.uri == uri && entry.is_playable())
        }),
    };
    let Some(start) = start else {
      self.mixed_plain_start(&play);
      return;
    };
    self.mixed_end("a new start");
    // The window's start is the user's own: it drops a pending context switch like any start.
    self.cancel_context_switch();
    let shuffle = play.shuffle.unwrap_or_else(|| self.mixed_shuffle_now());
    let repeat = self.mixed_repeat_now();
    let session = Session {
      playlist: play.playlist.clone(),
      order: Arc::clone(&order),
      shown: play.shown.clone(),
      index: start,
      phase: Phase::Spotify,
      played: HashSet::new(),
      history: Vec::new(),
      last_uri: None,
      last_remaining: None,
      seq: 0,
      acted_seq: None,
      expect: None,
      queued_uri: None,
      on_queued: false,
      shuffle,
      repeat,
      spotify_repeat: repeat,
    };
    // A whole-playlist start with shuffle on begins at a random song: nothing to aim at, and no
    // local song comes first.
    let aimed = !(matches!(play.target, Target::First) && shuffle);
    let local_start = aimed && order[start].is_local();
    log::info!(
      "[mixed] start: entry {start} of {}, {}",
      order.len(),
      if local_start { "local" } else { "spotify" }
    );
    self.mixed.session = Some(session);
    if local_start {
      self.mixed_start_local(Some(start), None, "start");
    } else if aimed {
      self.mixed_resume_context(start);
    } else {
      self.mixed.own_dispatch = true;
      self.start_playback_context(play.playlist.clone(), None);
      self.mixed.own_dispatch = false;
    }
  }

  /// A start with no mixed session: what the window would have sent before.
  fn mixed_plain_start(&mut self, play: &MixedPlay) {
    self.mixed.own_dispatch = true;
    match &play.target {
      Target::First => self.start_playback_context(play.playlist.clone(), None),
      Target::Entry {
        uri,
        file,
        position,
      } => {
        if let Some(file) = file {
          self.start_playback_uris(vec![file.clone()], Some(0));
        } else if let (Some(sort), Some(order)) = (&play.shown, &play.order) {
          // A sorted or filtered list: the Spotify songs in the shown order, from this one.
          let spotify: Vec<String> = order
            .iter()
            .filter(|e| e.kind == Kind::Spotify)
            .map(|e| e.uri.clone())
            .collect();
          let before = position
            .filter(|&at| order.get(at).is_some_and(|e| &e.uri == uri))
            .map(|at| {
              order[..at]
                .iter()
                .filter(|e| e.kind == Kind::Spotify)
                .count()
            })
            .or_else(|| spotify.iter().position(|u| u == uri));
          self.start_playback_uris_in_context(play.playlist.clone(), spotify, before, sort.clone());
        } else if uri.starts_with("spotify:track:") || uri.starts_with("spotify:episode:") {
          self.start_playback_track_in_context(play.playlist.clone(), uri.clone());
        }
      }
    }
    self.mixed.own_dispatch = false;
  }

  /// The playlist a mixed session plays from, while one does (for the window's labels).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_context(&self) -> Option<&str> {
    self.mixed.session.as_ref().map(|s| s.playlist.as_str())
  }

  /// Whether the runtime has a local library (the window asks before it waits for a read).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_library_ready(&self) -> bool {
    self.mixed.library_ready
  }

  /// The order of `playlist` when it is already known (a start then needs no read).
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn mixed_known_without_local(&self, playlist: &str) -> bool {
    self
      .mixed
      .cache
      .as_ref()
      .is_some_and(|c| c.playlist == playlist && !c.has_local)
  }

  fn mixed_end(&mut self, why: &str) {
    if self.mixed.session.take().is_some() {
      log::info!("[mixed] session ended: {why}");
    }
  }

  /// The shuffle state the next song is judged by.
  fn mixed_shuffle_now(&self) -> bool {
    crate::infra::media_metadata::tracking_playback_snapshot(self)
      .map_or(self.runtime_state.shuffle_enabled, |s| s.shuffle)
  }

  fn mixed_repeat_now(&self) -> Repeat {
    crate::infra::media_metadata::tracking_playback_snapshot(self)
      .and_then(|s| s.repeat)
      .map_or(Repeat::Off, repeat_of_state)
  }

  /// Called by `dispatch` for every event: a start that is not ours ends the session.
  pub(super) fn mixed_note_dispatch(&mut self, event: &IoEvent) {
    if self.mixed.session.is_none() && self.mixed.pending.is_none() {
      return;
    }
    if self.mixed.own_dispatch {
      return;
    }
    let why = match event {
      IoEvent::StartPlayback(context, uris, _) if context.is_some() || uris.is_some() => {
        "another start"
      }
      IoEvent::ResumeSpotifyContext(..) => "another start",
      IoEvent::TransferPlaybackToDevice(..) => "device change",
      _ => return,
    };
    self.mixed.pending = None;
    self.mixed_end(why);
  }

  /// The driver saw the own queue's head start (a queued song plays now): the context's place
  /// stays where it was while it plays.
  pub(super) fn mixed_note_queued_start(&mut self, uri: &str) {
    if let Some(session) = self.mixed.session.as_mut() {
      session.queued_uri = Some(uri.to_owned());
    }
  }

  /// Runs on every tick, before the decoded sources' auto-advance.
  pub fn mixed_tick(&mut self) {
    let waiting = self.mixed.pending.as_ref().map(|p| p.since);
    if let Some(since) = waiting {
      if since.elapsed() > READ_PATIENCE {
        if let Some(pending) = self.mixed.pending.take() {
          log::info!("[mixed] fallback: the order did not arrive in time");
          self.mixed.reading = None;
          self.mixed_plain_start(&pending.play);
        }
      }
    }
    if self
      .mixed
      .refresh_after
      .as_ref()
      .is_some_and(|(_, due)| *due <= Instant::now())
    {
      if let Some((playlist, _)) = self.mixed.refresh_after.take() {
        let running = self
          .mixed
          .session
          .as_ref()
          .is_some_and(|s| s.playlist == playlist && s.shown.is_none());
        if running {
          self.mixed.want_read = Some(playlist);
        }
      }
    }
    if self.mixed.session.is_none() && !self.mixed.library_ready {
      return;
    }
    let obs = self.mixed_observe_playback();
    self.mixed_apply(&obs, Instant::now());
  }

  /// Gathers what the decisions need. Cheap: one snapshot of the playback.
  fn mixed_observe_playback(&self) -> Observation {
    let snapshot = crate::infra::media_metadata::tracking_playback_snapshot(self);
    let owner = self.playback_owner();
    let spotify_side = matches!(owner, PlaybackOwner::Spotify | PlaybackOwner::NativeSpotify);
    let ours = spotify_side && self.mixed_engine_is_ours();
    let (polled, context, playing, shuffle, repeat, duration, progress) = match snapshot.as_ref() {
      Some(s) if ours => (
        s.item_uri.clone(),
        s.context_uri.clone(),
        s.is_playing,
        s.shuffle,
        s.repeat.map_or(Repeat::Off, repeat_of_state),
        s.metadata.duration_ms as u64,
        s.progress_ms as u64,
      ),
      _ => (None, None, false, false, Repeat::Off, 0, 0),
    };
    // Soloist's push names a new song long before the polled item shows it, and a boundary or a
    // missed one must be seen at once: the song is the one Soloist reports. The polled item
    // brings the duration, so the time left is known only while both name the same song.
    let live = if ours {
      self.soloist_reported_uri()
    } else {
      None
    };
    let consistent = live.is_none() || live == polled;
    let uri = live.clone().or(polled);
    // Soloist's own report of the position is exact; the tick's clock is at most a tick behind.
    let position = self.soloist_position_ms().unwrap_or(progress);
    let remaining_ms = (duration > 0 && consistent).then(|| duration.saturating_sub(position));
    Observation {
      ours,
      uri,
      context,
      remaining_ms,
      playing,
      shuffle,
      repeat,
      lead_ms: LEAD_MS + self.user_config.behavior.tick_rate_milliseconds,
      local: self.mixed_local_observation(),
      decoded_repeat: repeat_of_mode(self.decoded_repeat),
    }
  }

  /// Whether the Spotify side that plays is spotagui's own (Soloist, or the native player), not
  /// another device.
  fn mixed_engine_is_ours(&self) -> bool {
    if self.soloist_is_target() {
      return true;
    }
    #[cfg(feature = "streaming")]
    if self.is_native_streaming_active_for_playback() {
      return true;
    }
    false
  }

  #[cfg(feature = "local-files")]
  fn mixed_local_observation(&self) -> Option<LocalObservation> {
    self.local_playback.as_ref().map(|local| LocalObservation {
      file: local.queue.get(local.index).cloned(),
      advancing: local.advancing,
      finished: local.player.is_finished(),
    })
  }

  #[cfg(not(feature = "local-files"))]
  fn mixed_local_observation(&self) -> Option<LocalObservation> {
    None
  }

  /// Latches the decoded session's own auto-advance: the mixed session decides what follows.
  fn mixed_latch_local(&mut self) {
    #[cfg(feature = "local-files")]
    if let Some(local) = self.local_playback.as_mut() {
      local.advancing = true;
    }
  }

  /// Takes the decoded session down (stopping its player off the lock) and gives the sink back.
  fn mixed_drop_local(&mut self) {
    #[cfg(feature = "local-files")]
    if let Some(local) = self.local_playback.take() {
      std::sync::Arc::clone(&local.player).stop_detached_holding(local);
    }
    self.release_decoded_sink_claim();
  }

  /// The decisions of one tick.
  pub(super) fn mixed_apply(&mut self, obs: &Observation, now: Instant) {
    if self.mixed.session.is_none() {
      self.mixed_adopt(obs);
      return;
    }
    let local_phase = matches!(
      self.mixed.session.as_ref().map(|s| &s.phase),
      Some(Phase::Local { .. })
    );
    if local_phase {
      self.mixed_watch_local(obs, now);
    } else {
      self.mixed_watch_spotify(obs, now);
    }
  }

  /// A Spotify playlist plays on our player with a session of none: its order is needed.
  fn mixed_adopt(&mut self, obs: &Observation) {
    if !self.mixed.library_ready || !obs.ours || !self.spotify_connected {
      return;
    }
    let (Some(context), Some(uri)) = (obs.context.as_deref(), obs.uri.as_deref()) else {
      return;
    };
    if !context.starts_with("spotify:playlist:") || !uri.starts_with("spotify:") {
      return;
    }
    if self.mixed.reading.is_some()
      || self.mixed.want_read.is_some()
      || self.mixed.pending.is_some()
      || self.mixed.refresh_after.is_some()
    {
      return;
    }
    let known = self.mixed.cache.as_ref().filter(|c| c.playlist == context);
    let Some(known) = known else {
      self.mixed.want_read = Some(context.to_owned());
      return;
    };
    if !known.has_local {
      return;
    }
    let order = Arc::clone(&known.entries);
    let Some(index) = plan::find_from(&order, uri, 0) else {
      return;
    };
    log::info!(
      "[mixed] session adopted at entry {index} of {}",
      order.len()
    );
    let mut played = HashSet::new();
    played.insert(index);
    self.mixed.session = Some(Session {
      playlist: context.to_owned(),
      order,
      shown: None,
      index,
      phase: Phase::Spotify,
      played,
      history: vec![Played::Spotify(uri.to_owned())],
      last_uri: Some(uri.to_owned()),
      last_remaining: obs.remaining_ms,
      seq: 0,
      acted_seq: None,
      expect: None,
      queued_uri: None,
      on_queued: false,
      shuffle: obs.shuffle,
      repeat: obs.repeat,
      spotify_repeat: obs.repeat,
    });
  }

  fn mixed_watch_spotify(&mut self, obs: &Observation, now: Instant) {
    // Another source took the sound, or the Spotify side is not ours: the session is over.
    if !self.spotify_connected || !obs.ours {
      let why = if self.spotify_connected {
        "another player has the sound"
      } else {
        "no Spotify session"
      };
      self.mixed_end(why);
      return;
    }
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    session.shuffle = obs.shuffle;
    session.repeat = obs.repeat;
    session.spotify_repeat = obs.repeat;
    if let Some((expected, at)) = session.expect.clone() {
      if obs.uri.as_deref() == Some(expected.as_str()) {
        session.expect = None;
      } else if now.duration_since(at) > START_PATIENCE {
        log::info!("[mixed] the start did not show: judging tracks again");
        session.expect = None;
      } else {
        return;
      }
    }
    let Some(uri) = obs.uri.clone() else {
      return;
    };
    if session.last_uri.as_deref() != Some(uri.as_str()) {
      let natural = session
        .last_remaining
        .is_some_and(|remaining| remaining <= NATURAL_END_MS.max(obs.lead_ms));
      if !self.mixed_track_changed(&uri, natural) {
        return;
      }
    }
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    session.last_remaining = obs.remaining_ms;
    if !plan::boundary_due(obs.remaining_ms, obs.lead_ms, obs.playing)
      || session.acted_seq == Some(session.seq)
    {
      return;
    }
    session.acted_seq = Some(session.seq);
    self.mixed_boundary(obs.remaining_ms.unwrap_or(0));
  }

  /// The Spotify player moved to `uri`. Returns whether the session goes on.
  fn mixed_track_changed(&mut self, uri: &str, natural: bool) -> bool {
    let Some(session) = self.mixed.session.as_mut() else {
      return false;
    };
    session.seq += 1;
    let previous = session.index;
    let was_playing_uri = session.last_uri.replace(uri.to_owned());
    let queued_next = self
      .native_queue
      .first()
      .and_then(|track| track.uri.as_deref())
      == Some(uri);
    let Some(session) = self.mixed.session.as_mut() else {
      return false;
    };
    if session.queued_uri.as_deref() == Some(uri) || queued_next {
      // A queued song (handed to the player, or just started): the playlist's place does not
      // move while it plays.
      session.queued_uri = Some(uri.to_owned());
      session.on_queued = true;
      return true;
    }
    session.on_queued = false;
    session.queued_uri = None;
    let start = if was_playing_uri.is_some() {
      session.index + 1
    } else {
      session.index
    };
    let Some(found) = plan::find_from(&session.order, uri, start) else {
      self.mixed_end("a track outside the playlist plays");
      return false;
    };
    let session = self.mixed.session.as_mut().expect("checked above");
    if !session.shuffle && natural {
      if let Some(skipped) = plan::skipped_local(&session.order, previous, found) {
        // The player stepped over a local song that was due: it plays now, and the song the
        // player went to is started again after it.
        session.acted_seq = Some(session.seq);
        log::info!("[mixed] fallback: the player skipped a due local song");
        session.index = found;
        let from = Some(uri.to_owned());
        self.mixed_start_local_from(Some(skipped), None, "fallback", from);
        return false;
      }
    }
    session.index = found;
    session.played.insert(found);
    plan::remember(&mut session.history, Played::Spotify(uri.to_owned()));
    true
  }

  /// A Spotify song is near its end: a local song may be due next.
  fn mixed_boundary(&mut self, remaining_ms: u64) {
    // The own queue goes first: a queued Spotify song is handed to the player by itself; a queued
    // file is ours to start.
    if let Some(head) = self.native_queue.first() {
      let file = head
        .uri
        .as_deref()
        .filter(|u| u.starts_with("file:"))
        .map(str::to_owned);
      if let Some(file) = file {
        self.native_queue.remove(0);
        self.queue_push_pending = true;
        log::info!("[mixed] boundary: a queued file is due, {remaining_ms} ms left");
        self.mixed_start_local(None, Some(file), "queued file");
      } else {
        log::info!("[mixed] boundary: the own queue plays first, {remaining_ms} ms left");
      }
      return;
    }
    let Some(session) = self.mixed.session.as_ref() else {
      return;
    };
    if session.on_queued && session.index >= session.order.len() {
      return;
    }
    let shuffle = session.shuffle;
    let repeat = session.repeat;
    if shuffle {
      if repeat == Repeat::One {
        return;
      }
      let session = self.mixed.session.as_mut().expect("checked above");
      if plan::unplayed(&session.order, &session.played).0 == 0 {
        session.played.clear();
      }
      let roll = self.mixed.dice.next();
      let pick = self.mixed.dice.next();
      let session = self.mixed.session.as_ref().expect("checked above");
      match plan::shuffle_pick(&session.order, &session.played, roll, pick) {
        Some(entry) => {
          log::info!("[mixed] boundary: shuffle inserts a local song, {remaining_ms} ms left");
          self.mixed_start_local(Some(entry), None, "shuffle insert");
        }
        None => {
          log::info!("[mixed] boundary: shuffle goes on with Spotify, {remaining_ms} ms left")
        }
      }
      return;
    }
    match plan::step_forward(&session.order, session.index, repeat) {
      Step::To(next) if session.order[next].is_local() => {
        log::info!("[mixed] boundary: the next entry is local, {remaining_ms} ms left");
        self.mixed_start_local(Some(next), None, "boundary");
      }
      Step::To(_) => log::info!("[mixed] boundary: the next entry is Spotify, left to the player"),
      Step::Same => log::info!("[mixed] boundary: repeat one, left to the player"),
      Step::End => log::info!("[mixed] boundary: the playlist ends here"),
    }
  }

  fn mixed_start_local(&mut self, entry: Option<usize>, queued_file: Option<String>, why: &str) {
    let from = self.mixed.session.as_ref().and_then(|s| s.last_uri.clone());
    self.mixed_start_local_from(entry, queued_file, why, from);
  }

  /// Starts a local file: the playlist's `entry`, or a queued file. The decoded start pauses the
  /// Spotify player by itself (`claim_decoded_sink`, `release_native_for_decoded`).
  fn mixed_start_local_from(
    &mut self,
    entry: Option<usize>,
    queued_file: Option<String>,
    why: &str,
    from_uri: Option<String>,
  ) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    let file = match (&queued_file, entry) {
      (Some(file), _) => file.clone(),
      (None, Some(at)) => match session.order.get(at).and_then(|e| e.file.clone()) {
        Some(file) => file,
        None => {
          self.mixed_end("a local entry has no file");
          return;
        }
      },
      (None, None) => return,
    };
    if let Some(at) = entry {
      session.index = at;
      session.played.insert(at);
      plan::remember(&mut session.history, Played::Local(at));
    }
    session.phase = Phase::Local {
      entry,
      file: file.clone(),
      since: Instant::now(),
      confirmed: false,
      from_uri,
    };
    session.expect = None;
    let repeat = session.repeat;
    log::info!("[mixed] local start ({why})");
    // The file's own end is ours to judge: latch the old session while the new one decodes.
    self.mixed_latch_local();
    self.decoded_repeat = mode_of_repeat(repeat);
    self.mixed_dispatch_own(IoEvent::StartPlayback(None, Some(vec![file]), Some(0)));
  }

  /// One of our own starts: not the user's, so it neither ends the session nor cancels a pending
  /// context switch.
  fn mixed_dispatch_own(&mut self, event: IoEvent) {
    let switch = self.context_switch.take();
    self.mixed.own_dispatch = true;
    self.dispatch(event);
    self.mixed.own_dispatch = false;
    self.context_switch = switch;
  }

  /// The repeat mode set while a file played goes back to the Spotify player when it resumes.
  fn mixed_sync_repeat(&mut self) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    if session.repeat == session.spotify_repeat {
      return;
    }
    let state = match session.repeat {
      Repeat::Off => RepeatState::Off,
      Repeat::All => RepeatState::Context,
      Repeat::One => RepeatState::Track,
    };
    session.spotify_repeat = session.repeat;
    log::info!("[mixed] repeat mode carried back to the player");
    self.dispatch(IoEvent::Repeat(state));
  }

  /// The playlist goes on with the Spotify song at `at`: the context starts at that song, as a
  /// click on its row does.
  fn mixed_resume_context(&mut self, at: usize) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    let Some(entry) = session.order.get(at) else {
      return;
    };
    let uri = entry.uri.clone();
    let playlist = session.playlist.clone();
    let shown = session.shown.clone();
    let spotify_uris: Vec<String> = session
      .order
      .iter()
      .filter(|e| e.kind == Kind::Spotify)
      .map(|e| e.uri.clone())
      .collect();
    let offset = session.order[..at]
      .iter()
      .filter(|e| e.kind == Kind::Spotify)
      .count();
    session.phase = Phase::Spotify;
    session.index = at;
    session.last_uri = None;
    session.last_remaining = None;
    session.queued_uri = None;
    session.on_queued = false;
    session.played.insert(at);
    plan::remember(&mut session.history, Played::Spotify(uri.clone()));
    session.expect = Some((uri.clone(), Instant::now()));
    log::info!("[mixed] resume the playlist at entry {at}");
    self.mixed_drop_local();
    // Our own start: it neither ends the session nor cancels a pending context switch.
    let switch = self.context_switch.take();
    self.mixed.own_dispatch = true;
    match shown {
      Some(sort) => self.start_playback_uris_in_context(playlist, spotify_uris, Some(offset), sort),
      None => self.start_playback_track_in_context(playlist, uri),
    }
    self.mixed.own_dispatch = false;
    self.context_switch = switch;
    self.mixed_sync_repeat();
  }

  /// The file at the end: the own queue first, then the playlist's next entry.
  fn mixed_watch_local(&mut self, obs: &Observation, now: Instant) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    let Phase::Local {
      entry,
      file,
      since,
      confirmed,
      ..
    } = session.phase.clone()
    else {
      return;
    };
    let mut seen = confirmed;
    let mut ended = false;
    match obs.local.as_ref() {
      Some(local) => {
        if !local.advancing && local.file.as_deref() == Some(file.as_str()) {
          seen = true;
        }
        if seen && !local.advancing && local.finished {
          ended = true;
        } else if !seen && local.advancing && now.duration_since(since) > FILE_PATIENCE {
          log::info!("[mixed] a local start failed: moving on");
          ended = true;
        }
      }
      None => {
        if seen {
          // The session was taken down by someone else (a lost device, a user's stop).
          self.mixed_end("the local session is gone");
          return;
        }
        if now.duration_since(since) > FILE_PATIENCE {
          log::info!("[mixed] a local start failed: moving on");
          ended = true;
        }
      }
    }
    if seen && !confirmed {
      if let Some(Phase::Local { confirmed, .. }) =
        self.mixed.session.as_mut().map(|s| &mut s.phase)
      {
        *confirmed = true;
      }
    }
    if ended {
      let repeat = obs.decoded_repeat;
      self.mixed_latch_local();
      self.mixed_continue_after_local(entry, false, repeat);
    }
  }

  /// What follows a local song, at its end or when Next is pressed.
  fn mixed_continue_after_local(&mut self, entry: Option<usize>, pressed: bool, repeat: Repeat) {
    // The own queue first.
    if let Some(head) = self.native_queue.first().cloned() {
      match head.uri.as_deref() {
        Some(file) if file.starts_with("file:") => {
          self.native_queue.remove(0);
          self.queue_push_pending = true;
          self.mixed_start_local(None, Some(file.to_owned()), "queued file");
        }
        Some(uri) if uri.starts_with("spotify:track:") => {
          self.mixed_play_queue_head(uri.to_owned())
        }
        _ => self.mixed_end("another source is queued"),
      }
      return;
    }
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    session.repeat = repeat;
    let current = entry.unwrap_or(session.index);
    if session.shuffle {
      self.mixed_resume_shuffled();
      return;
    }
    let step = if pressed {
      plan::step_next_pressed(&session.order, current, repeat)
    } else {
      plan::step_forward(&session.order, current, repeat)
    };
    match step {
      Step::To(next) if session.order[next].is_local() => {
        self.mixed_start_local(Some(next), None, "after a local song")
      }
      Step::To(next) => self.mixed_resume_context(next),
      Step::Same => {
        if let Some(entry) = entry {
          self.mixed_start_local(Some(entry), None, "repeat one");
        } else {
          self.mixed_end("a queued file ended under repeat one");
        }
      }
      Step::End => {
        if pressed {
          // A press at the last entry changes nothing.
          return;
        }
        self.mixed_drop_local();
        self.mixed_end("the playlist is over");
      }
    }
  }

  /// A queued Spotify song is next: it starts as the corrective start does (the song and the
  /// playlist's following Spotify songs as one list), and the playlist goes on behind it. Why a
  /// list and not the queue's own hand-over: the player under a decoded start has no handed head.
  fn mixed_play_queue_head(&mut self, head: String) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    let from = match &session.phase {
      Phase::Local { entry, .. } => entry.unwrap_or(session.index),
      Phase::Spotify => session.index,
    };
    let following: Vec<String> = session
      .order
      .iter()
      .enumerate()
      .skip(from + 1)
      .filter(|(_, e)| e.kind == Kind::Spotify)
      .map(|(_, e)| e.uri.clone())
      .filter(|uri| *uri != head)
      .take(CONTINUATION_MAX - 1)
      .collect();
    session.phase = Phase::Spotify;
    session.index = from;
    session.last_uri = None;
    session.last_remaining = None;
    session.queued_uri = Some(head.clone());
    session.on_queued = false;
    session.expect = Some((head.clone(), Instant::now()));
    log::info!("[mixed] a queued Spotify song starts, the playlist follows");
    self.mixed_drop_local();
    let mut uris = vec![head];
    uris.extend(following);
    self.queue_start_muted_until = Some(Instant::now() + Duration::from_secs(12));
    self.mixed_dispatch_own(IoEvent::StartPlayback(None, Some(uris), Some(0)));
    self.queue_pushed.clear();
    self.queue_push_pending = true;
  }

  /// After a local song in a shuffle: Soloist's own shuffle goes on with its next song.
  ///
  /// Why next and then play, not a plain resume: the file was started just before the Spotify
  /// song's end, so a plain resume would replay its last moment. A skip when the player has not
  /// moved on by itself, then play (a skip of a paused player may leave it paused); when the
  /// player already stepped over the end (the pause came late), it only plays.
  fn mixed_resume_shuffled(&mut self) {
    let Some(session) = self.mixed.session.as_mut() else {
      return;
    };
    let from = match &session.phase {
      Phase::Local { from_uri, .. } => from_uri.clone(),
      Phase::Spotify => None,
    };
    session.phase = Phase::Spotify;
    session.expect = None;
    session.queued_uri = None;
    session.on_queued = false;
    session.last_remaining = None;
    self.mixed_drop_local();
    let now = self.mixed_spotify_item_uri();
    let moved_on = from.is_some() && now.is_some() && now != from;
    if let Some(session) = self.mixed.session.as_mut() {
      // The song the player ends up on is a new one for the boundary logic.
      session.last_uri = from;
    }
    log::info!(
      "[mixed] resume the shuffle: {}",
      if moved_on {
        "the player had moved on, play"
      } else {
        "skip, then play"
      }
    );
    self.mixed_sync_repeat();
    if !moved_on {
      self.dispatch_spotify_fallback(IoEvent::NextTrack);
    }
    self.dispatch(IoEvent::StartPlayback(None, None, None));
  }

  /// The Spotify item the player holds now (Soloist's own report first).
  fn mixed_spotify_item_uri(&self) -> Option<String> {
    #[cfg(test)]
    if let Some(held) = self.mixed.held_item_for_test.clone() {
      return held;
    }
    self.soloist_reported_uri().or_else(|| {
      crate::infra::media_metadata::tracking_playback_snapshot(self).and_then(|s| s.item_uri)
    })
  }

  /// A Next or Previous press. Returns whether the session took it; `false` leaves it to the
  /// usual transport (which is also what runs when no mixed session exists).
  pub(crate) fn mixed_transport(&mut self, key: Transport) -> bool {
    let Some(session) = self.mixed.session.as_ref() else {
      return false;
    };
    match session.phase.clone() {
      Phase::Local { entry, .. } => self.mixed_local_transport(key, entry),
      Phase::Spotify => self.mixed_spotify_transport(key),
    }
  }

  /// A skip event that reached the local router: ours only while a file of the session plays.
  #[cfg_attr(not(feature = "local-files"), allow(dead_code))]
  pub(crate) fn mixed_transport_for_file(&mut self, key: Transport) -> bool {
    let local = matches!(
      self.mixed.session.as_ref().map(|s| &s.phase),
      Some(Phase::Local { .. })
    );
    local && self.mixed_transport(key)
  }

  fn mixed_local_transport(&mut self, key: Transport, entry: Option<usize>) -> bool {
    let repeat = repeat_of_mode(self.decoded_repeat);
    match key {
      Transport::Next => {
        log::info!("[mixed] next pressed during a local song");
        self.mixed_latch_local();
        self.mixed_continue_after_local(entry, true, repeat);
        true
      }
      Transport::Previous | Transport::ForcePrevious => {
        if key == Transport::Previous && self.song_progress_ms >= 3_000 {
          self.dispatch(IoEvent::Seek(0));
          self.song_progress_ms = 0;
          return true;
        }
        let Some(session) = self.mixed.session.as_mut() else {
          return false;
        };
        let current = entry.unwrap_or(session.index);
        let target = if session.shuffle {
          match plan::step_back_in_history(&mut session.history) {
            Some(Played::Local(at)) => Some((at, true)),
            Some(Played::Spotify(uri)) => {
              plan::find_from(&session.order, &uri, 0).map(|at| (at, false))
            }
            None => None,
          }
        } else {
          plan::step_back_pressed(&session.order, current, repeat).map(|at| {
            let local = session.order[at].is_local();
            (at, local)
          })
        };
        match target {
          Some((at, true)) => self.mixed_start_local(Some(at), None, "previous"),
          Some((at, false)) => {
            self.mixed_latch_local();
            self.mixed_resume_context(at)
          }
          // At the front: the song starts again.
          None => match entry {
            Some(entry) => self.mixed_start_local(Some(entry), None, "previous at the front"),
            None => return false,
          },
        }
        true
      }
    }
  }

  fn mixed_spotify_transport(&mut self, key: Transport) -> bool {
    let Some(session) = self.mixed.session.as_ref() else {
      return false;
    };
    // The own queue goes first, and a queued song plays through: the usual transport handles both.
    if !self.native_queue.is_empty() && key == Transport::Next {
      if self
        .native_queue
        .first()
        .and_then(|t| t.uri.as_deref())
        .is_some_and(|u| u.starts_with("file:"))
      {
        let file = self.native_queue.remove(0).uri.unwrap_or_default();
        self.queue_push_pending = true;
        self.mixed_start_local(None, Some(file), "queued file");
        return true;
      }
      return false;
    }
    if session.on_queued || session.expect.is_some() {
      return false;
    }
    let shuffle = session.shuffle;
    let repeat = session.repeat;
    match key {
      Transport::Next => {
        if shuffle {
          if repeat == Repeat::One {
            return false;
          }
          let session = self.mixed.session.as_mut().expect("checked above");
          if plan::unplayed(&session.order, &session.played).0 == 0 {
            session.played.clear();
          }
          let roll = self.mixed.dice.next();
          let pick = self.mixed.dice.next();
          let session = self.mixed.session.as_ref().expect("checked above");
          return match plan::shuffle_pick(&session.order, &session.played, roll, pick) {
            Some(entry) => {
              log::info!("[mixed] next pressed: shuffle inserts a local song");
              self.mixed_start_local(Some(entry), None, "next in a shuffle");
              true
            }
            None => false,
          };
        }
        match plan::step_next_pressed(&session.order, session.index, repeat) {
          Step::To(next) if session.order[next].is_local() => {
            log::info!("[mixed] next pressed: the next entry is local");
            self.mixed_start_local(Some(next), None, "next pressed");
            true
          }
          _ => false,
        }
      }
      Transport::Previous | Transport::ForcePrevious => {
        if key == Transport::Previous && self.song_progress_ms >= 3_000 {
          return false;
        }
        let session = self.mixed.session.as_mut().expect("checked above");
        let target = if shuffle {
          match session
            .history
            .len()
            .checked_sub(2)
            .and_then(|i| session.history.get(i))
          {
            Some(Played::Local(at)) => Some(*at),
            _ => None,
          }
        } else {
          plan::step_back_pressed(&session.order, session.index, repeat)
            .filter(|&at| session.order[at].is_local())
        };
        match target {
          Some(at) => {
            if shuffle {
              plan::step_back_in_history(&mut session.history);
            }
            log::info!("[mixed] previous pressed: the previous entry is local");
            self.mixed_start_local(Some(at), None, "previous pressed");
            true
          }
          None => false,
        }
      }
    }
  }

  /// A queued local file may be accepted while Soloist plays when a mixed session carries it.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub(crate) fn mixed_carries_queued_files(&self) -> bool {
    self.mixed.session.is_some()
  }

  #[cfg(test)]
  fn mixed_resume_shuffled_for_test(&mut self, held: Option<String>) {
    self.mixed.held_item_for_test = Some(held);
    self.mixed_resume_shuffled();
  }

  /// A hook for `start_queue_head`: the corrective start is spotagui's own.
  pub(super) fn mixed_enter_own(&mut self) -> bool {
    std::mem::replace(&mut self.mixed.own_dispatch, true)
  }

  pub(super) fn mixed_leave_own(&mut self, before: bool) {
    self.mixed.own_dispatch = before;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::app::test_support::session_free_app;
  use crate::core::test_helpers::queued_track;
  use std::sync::mpsc::Receiver;

  const LIST: &str = "spotify:playlist:p";

  fn sp(name: &str) -> Entry {
    Entry::spotify(format!("spotify:track:{name}"))
  }

  fn lo(name: &str) -> Entry {
    Entry::local(
      format!("spotify:local:{name}"),
      format!("file:///music/{name}.mp3"),
    )
  }

  fn file(name: &str) -> String {
    format!("file:///music/{name}.mp3")
  }

  fn track(name: &str) -> String {
    format!("spotify:track:{name}")
  }

  /// Two Spotify songs, two local ones in a row, then Spotify songs (the user's own case).
  fn two_in_a_row() -> Vec<Entry> {
    vec![sp("r1"), sp("r2"), lo("r3"), lo("r4"), sp("r5"), sp("r6")]
  }

  fn mixed_app() -> (App, Receiver<IoEvent>) {
    let (mut app, rx) = session_free_app();
    app.spotify_connected = true;
    app.enable_queue_delegation();
    app.mixed_set_library(true);
    (app, rx)
  }

  fn spotify_obs(name: &str, remaining_ms: u64) -> Observation {
    Observation {
      ours: true,
      uri: Some(track(name)),
      context: Some(LIST.to_owned()),
      remaining_ms: Some(remaining_ms),
      playing: true,
      lead_ms: 400,
      ..Observation::default()
    }
  }

  fn file_obs(name: &str, advancing: bool, finished: bool) -> Observation {
    Observation {
      local: Some(LocalObservation {
        file: Some(file(name)),
        advancing,
        finished,
      }),
      ..Observation::default()
    }
  }

  fn at(app: &mut App, obs: Observation) {
    app.mixed_apply(&obs, Instant::now());
  }

  fn drain(rx: &Receiver<IoEvent>) -> Vec<IoEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
  }

  fn is_file_start(event: &IoEvent, name: &str) -> bool {
    matches!(event, IoEvent::StartPlayback(None, Some(uris), Some(0)) if uris == &[file(name)])
  }

  fn is_context_start(event: &IoEvent, name: &str) -> bool {
    matches!(
      event,
      IoEvent::StartPlayback(Some(context), Some(uris), Some(0))
        if context == LIST && uris == &[track(name)]
    )
  }

  /// A session adopted from a playing Spotify song, as the tick does it.
  fn adopted(order: Vec<Entry>, playing: &str) -> (App, Receiver<IoEvent>) {
    let (mut app, rx) = mixed_app();
    at(&mut app, spotify_obs(playing, 120_000));
    assert_eq!(app.mixed_take_read().as_deref(), Some(LIST));
    app.mixed_order_read(LIST.to_owned(), Some(order));
    at(&mut app, spotify_obs(playing, 119_000));
    assert_eq!(app.mixed_context(), Some(LIST));
    drain(&rx);
    (app, rx)
  }

  #[test]
  fn a_spotify_song_before_two_local_songs_plays_them_and_the_next_song_by_itself() {
    let (mut app, rx) = adopted(two_in_a_row(), "r1");
    at(&mut app, spotify_obs("r1", 200));
    // r2 follows r1 by itself: nothing is inserted at that boundary.
    assert!(drain(&rx).is_empty());
    at(&mut app, spotify_obs("r2", 90_000));
    at(&mut app, spotify_obs("r2", 300));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_file_start(&events[0], "r3"));
    // The file plays, then the second one.
    at(&mut app, file_obs("r3", true, true));
    at(&mut app, file_obs("r3", false, false));
    at(&mut app, file_obs("r3", false, true));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_file_start(&events[0], "r4"));
    at(&mut app, file_obs("r3", true, true));
    at(&mut app, file_obs("r4", false, false));
    at(&mut app, file_obs("r4", false, true));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_context_start(&events[0], "r5"));
    // The playlist is back on r5, and r6 follows by itself.
    at(&mut app, spotify_obs("r5", 100_000));
    at(&mut app, spotify_obs("r5", 300));
    assert!(drain(&rx).is_empty());
    at(&mut app, spotify_obs("r6", 100_000));
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn a_click_on_the_second_of_two_local_songs_goes_on_with_the_playlist() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(two_in_a_row()),
      shown: None,
      shuffle: Some(false),
      target: Target::Entry {
        uri: "spotify:local:r4".to_owned(),
        position: Some(3),
        file: Some(file("r4")),
      },
    });
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_file_start(&events[0], "r4"));
    at(&mut app, file_obs("r4", false, false));
    at(&mut app, file_obs("r4", false, true));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_context_start(&events[0], "r5"));
  }

  #[test]
  fn a_click_on_a_spotify_row_starts_it_in_its_context_and_inserts_the_files_later() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(two_in_a_row()),
      shown: None,
      shuffle: Some(false),
      target: Target::Entry {
        uri: track("r2"),
        position: Some(1),
        file: None,
      },
    });
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_context_start(&events[0], "r2"));
    // The old song may still be reported for a moment: nothing is judged until r2 shows.
    at(&mut app, spotify_obs("old", 100_000));
    at(&mut app, spotify_obs("r2", 100_000));
    at(&mut app, spotify_obs("r2", 250));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
  }

  #[test]
  fn the_play_button_starts_a_local_first_entry_and_then_the_playlist() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(vec![lo("a"), sp("b"), sp("c")]),
      shown: None,
      shuffle: Some(false),
      target: Target::First,
    });
    assert!(is_file_start(&drain(&rx)[0], "a"));
    at(&mut app, file_obs("a", false, false));
    at(&mut app, file_obs("a", false, true));
    assert!(is_context_start(&drain(&rx)[0], "b"));
  }

  #[test]
  fn the_play_button_with_a_spotify_first_entry_starts_the_plain_context() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(vec![sp("a"), lo("b")]),
      shown: None,
      shuffle: Some(false),
      target: Target::First,
    });
    assert!(is_context_start(&drain(&rx)[0], "a"));
  }

  #[test]
  fn the_play_button_with_shuffle_on_starts_the_plain_context_whatever_comes_first() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(vec![lo("a"), sp("b"), sp("c")]),
      shown: None,
      shuffle: Some(true),
      target: Target::First,
    });
    assert!(matches!(
      drain(&rx)[0],
      IoEvent::StartPlayback(Some(ref context), None, None) if context == LIST
    ));
  }

  #[test]
  fn a_playlist_never_opened_waits_for_its_order_and_then_starts_once() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: None,
      shown: None,
      shuffle: Some(false),
      target: Target::First,
    });
    assert!(drain(&rx).is_empty());
    assert_eq!(app.mixed_take_read().as_deref(), Some(LIST));
    app.mixed_order_read(LIST.to_owned(), Some(vec![lo("a"), sp("b")]));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_file_start(&events[0], "a"));
  }

  #[test]
  fn a_playlist_that_cannot_be_read_starts_plainly() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: None,
      shown: None,
      shuffle: Some(false),
      target: Target::First,
    });
    app.mixed_take_read();
    app.mixed_order_read(LIST.to_owned(), None);
    assert!(matches!(
      drain(&rx)[0],
      IoEvent::StartPlayback(Some(ref context), None, None) if context == LIST
    ));
    assert!(app.mixed_context().is_none());
    // And it is not read again and again.
    at(&mut app, spotify_obs("x", 100_000));
    assert!(app.mixed_take_read().is_none());
  }

  #[test]
  fn a_playlist_without_a_local_song_starts_plainly_and_costs_one_read() {
    let (mut app, rx) = mixed_app();
    at(&mut app, spotify_obs("a", 100_000));
    assert_eq!(app.mixed_take_read().as_deref(), Some(LIST));
    app.mixed_order_read(LIST.to_owned(), Some(vec![sp("a"), sp("b")]));
    for _ in 0..3 {
      at(&mut app, spotify_obs("a", 100_000));
      at(&mut app, spotify_obs("a", 200));
    }
    assert!(app.mixed_take_read().is_none());
    assert!(app.mixed_context().is_none());
    assert!(drain(&rx).is_empty());
    assert!(app.mixed_known_without_local(LIST));
  }

  #[test]
  fn the_boundary_acts_once_per_song_and_never_while_paused() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    let mut paused = spotify_obs("r2", 100);
    paused.playing = false;
    at(&mut app, paused);
    assert!(drain(&rx).is_empty());
    at(&mut app, spotify_obs("r2", 380));
    at(&mut app, spotify_obs("r2", 130));
    at(&mut app, spotify_obs("r2", 20));
    assert_eq!(drain(&rx).len(), 1);
  }

  #[test]
  fn a_song_with_an_unknown_length_never_fires_a_boundary() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    let mut obs = spotify_obs("r2", 0);
    obs.remaining_ms = None;
    at(&mut app, obs);
    assert!(drain(&rx).is_empty());
  }

  #[test]
  fn a_track_change_that_skipped_due_local_songs_starts_them_late() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    // The boundary was missed: the player is at r5 right after r2's end.
    at(&mut app, spotify_obs("r2", 700));
    at(&mut app, spotify_obs("r5", 200_000));
    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    assert!(is_file_start(&events[0], "r3"));
    // After both files the playlist resumes at r5, the song the player had gone to.
    at(&mut app, file_obs("r3", false, false));
    at(&mut app, file_obs("r3", false, true));
    assert!(is_file_start(&drain(&rx)[0], "r4"));
    at(&mut app, file_obs("r3", true, true));
    at(&mut app, file_obs("r4", false, false));
    at(&mut app, file_obs("r4", false, true));
    assert!(is_context_start(&drain(&rx)[0], "r5"));
  }

  #[test]
  fn a_jump_far_from_the_end_is_no_missed_boundary() {
    let (mut app, rx) = adopted(two_in_a_row(), "r1");
    at(&mut app, spotify_obs("r1", 100_000));
    at(&mut app, spotify_obs("r5", 200_000));
    assert!(drain(&rx).is_empty());
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn a_song_outside_the_playlist_ends_the_session() {
    let (mut app, rx) = adopted(two_in_a_row(), "r1");
    at(&mut app, spotify_obs("elsewhere", 100_000));
    assert!(app.mixed_context().is_none());
    assert!(drain(&rx).is_empty());
  }

  #[test]
  fn next_on_a_song_before_a_local_one_plays_the_file_and_on_a_spotify_one_leaves_it() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    assert!(app.mixed_transport(MixedTransport::Next));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
    let (mut app, rx) = adopted(two_in_a_row(), "r1");
    assert!(!app.mixed_transport(MixedTransport::Next));
    assert!(drain(&rx).is_empty());
  }

  #[test]
  fn next_and_previous_walk_the_order_across_a_local_stretch() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    assert!(app.mixed_transport(MixedTransport::Next));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
    at(&mut app, file_obs("r3", false, false));
    assert!(app.mixed_transport(MixedTransport::Next));
    assert!(is_file_start(&drain(&rx)[0], "r4"));
    at(&mut app, file_obs("r4", false, false));
    // Previous steps back across the files, and from the first one to the Spotify song before.
    app.song_progress_ms = 500;
    assert!(app.mixed_transport(MixedTransport::Previous));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
    at(&mut app, file_obs("r3", false, false));
    assert!(app.mixed_transport(MixedTransport::Previous));
    let events = drain(&rx);
    assert!(is_context_start(&events[0], "r2"));
    // Next from the last file resumes the playlist at the next Spotify song.
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    app.mixed_transport(MixedTransport::Next);
    app.mixed_transport(MixedTransport::Next);
    drain(&rx);
    at(&mut app, file_obs("r4", false, false));
    assert!(app.mixed_transport(MixedTransport::Next));
    assert!(is_context_start(&drain(&rx)[0], "r5"));
  }

  #[test]
  fn previous_past_three_seconds_restarts_a_file_and_leaves_a_spotify_song_to_the_usual_restart() {
    let (mut app, rx) = adopted(two_in_a_row(), "r5");
    app.song_progress_ms = 10_000;
    assert!(!app.mixed_transport(MixedTransport::Previous));
    app.song_progress_ms = 1_000;
    assert!(app.mixed_transport(MixedTransport::Previous));
    assert!(is_file_start(&drain(&rx)[0], "r4"));
    at(&mut app, file_obs("r4", false, false));
    app.song_progress_ms = 10_000;
    assert!(app.mixed_transport(MixedTransport::Previous));
    assert!(matches!(drain(&rx)[0], IoEvent::Seek(0)));
    // A forced previous steps back at once, whatever the position.
    assert!(app.mixed_transport(MixedTransport::ForcePrevious));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
  }

  #[test]
  fn previous_before_a_spotify_song_follows_the_playlist_when_the_entry_before_is_spotify() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    app.song_progress_ms = 500;
    // r1 is Spotify: the usual previous takes it.
    assert!(!app.mixed_transport(MixedTransport::Previous));
    assert!(drain(&rx).is_empty());
  }

  #[test]
  fn repeat_all_wraps_from_a_last_spotify_song_to_a_first_local_one() {
    let order = vec![lo("a"), sp("b"), sp("c")];
    let (mut app, rx) = adopted(order, "b");
    let mut obs = spotify_obs("c", 100_000);
    obs.repeat = Repeat::All;
    at(&mut app, obs.clone());
    obs.remaining_ms = Some(300);
    at(&mut app, obs);
    assert!(is_file_start(&drain(&rx)[0], "a"));
    // After the last file's turn the loop is whole: the file is the first and Spotify follows.
    at(&mut app, file_obs("a", false, false));
    app.decoded_repeat = RepeatMode::Context;
    let mut ended = file_obs("a", false, true);
    ended.decoded_repeat = Repeat::All;
    at(&mut app, ended);
    assert!(is_context_start(&drain(&rx)[0], "b"));
  }

  #[test]
  fn repeat_one_never_inserts_at_a_boundary_and_replays_a_file() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    let mut obs = spotify_obs("r2", 300);
    obs.repeat = Repeat::One;
    at(&mut app, obs);
    assert!(drain(&rx).is_empty());
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    app.mixed_transport(MixedTransport::Next);
    drain(&rx);
    at(&mut app, file_obs("r3", false, false));
    let mut ended = file_obs("r3", false, true);
    ended.decoded_repeat = Repeat::One;
    at(&mut app, ended);
    assert!(is_file_start(&drain(&rx)[0], "r3"));
  }

  #[test]
  fn a_playlist_ending_with_a_local_song_stops_after_it() {
    let (mut app, rx) = adopted(vec![sp("a"), lo("b")], "a");
    at(&mut app, spotify_obs("a", 300));
    assert!(is_file_start(&drain(&rx)[0], "b"));
    at(&mut app, file_obs("b", false, false));
    at(&mut app, file_obs("b", false, true));
    assert!(drain(&rx).is_empty());
    assert!(app.mixed_context().is_none());
  }

  #[test]
  fn a_local_entry_with_no_file_is_stepped_over() {
    let order = vec![sp("a"), Entry::skipped("spotify:local:gone"), sp("b")];
    let (mut app, rx) = adopted_with_no_local_needed(order);
    at(&mut app, spotify_obs("a", 300));
    assert!(drain(&rx).is_empty());
  }

  /// A mix that holds one local song elsewhere, so the session is adopted.
  fn adopted_with_no_local_needed(mut order: Vec<Entry>) -> (App, Receiver<IoEvent>) {
    order.push(lo("z"));
    adopted(order, "a")
  }

  #[test]
  fn a_playlist_with_a_song_twice_finds_the_next_copy_forward() {
    let order = vec![sp("a"), lo("x"), sp("a"), sp("b")];
    let (mut app, rx) = adopted(order, "a");
    // The same song again: the second copy, whose next entry is Spotify.
    at(&mut app, spotify_obs("a", 1_000));
    at(&mut app, spotify_obs("x2", 1_000));
    drain(&rx);
    let order = vec![sp("a"), lo("x"), sp("a"), sp("b")];
    let (mut app, rx) = adopted(order, "a");
    at(&mut app, spotify_obs("a", 300));
    assert!(is_file_start(&drain(&rx)[0], "x"));
    at(&mut app, file_obs("x", false, false));
    at(&mut app, file_obs("x", false, true));
    // The context starts at the second copy's song: the uri names it.
    assert!(is_context_start(&drain(&rx)[0], "a"));
  }

  #[test]
  fn a_start_that_is_not_ours_ends_the_session() {
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.dispatch(IoEvent::StartPlayback(
      Some("spotify:playlist:other".into()),
      None,
      None,
    ));
    assert!(app.mixed_context().is_none());
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.dispatch(IoEvent::StartPlayback(None, Some(vec![file("z")]), Some(0)));
    assert!(app.mixed_context().is_none());
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.dispatch(IoEvent::TransferPlaybackToDevice("d".into(), false));
    assert!(app.mixed_context().is_none());
  }

  #[test]
  fn a_pause_resume_or_volume_keeps_the_session() {
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.dispatch(IoEvent::PausePlayback);
    app.dispatch(IoEvent::StartPlayback(None, None, None));
    app.dispatch(IoEvent::ChangeVolume(30));
    app.dispatch(IoEvent::Seek(1_000));
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn our_own_starts_do_not_end_the_session_or_cancel_a_pending_switch() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    assert!(app.request_context_switch("spotify:playlist:next".into(), "Next".into()));
    at(&mut app, spotify_obs("r2", 300));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
    assert!(app.pending_context_switch().is_some());
    assert_eq!(app.mixed_context(), Some(LIST));
    // The user's own start of another playlist does end it.
    app.dispatch(IoEvent::StartPlayback(
      Some("spotify:playlist:manual".into()),
      None,
      None,
    ));
    assert!(app.mixed_context().is_none());
  }

  #[test]
  fn the_window_start_drops_a_pending_switch_like_any_start() {
    let (mut app, _rx) = mixed_app();
    app.request_context_switch("spotify:playlist:next".into(), "Next".into());
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(vec![lo("a"), sp("b")]),
      shown: None,
      shuffle: Some(false),
      target: Target::First,
    });
    assert!(app.pending_context_switch().is_none());
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn another_player_taking_the_sound_ends_the_session() {
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    let mut obs = spotify_obs("r1", 100_000);
    obs.ours = false;
    at(&mut app, obs);
    assert!(app.mixed_context().is_none());
  }

  #[test]
  fn a_queued_spotify_song_goes_first_and_the_playlist_goes_on_after_it() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    app.native_queue.push(queued_track(&track("q"), "q"));
    // At r2's end the queued song is next: nothing is inserted.
    at(&mut app, spotify_obs("r2", 300));
    assert!(drain(&rx).is_empty());
    // The queued song plays (the driver popped it); its end is the boundary for r3.
    app.native_queue.clear();
    app.mixed_note_queued_start(&track("q"));
    at(&mut app, spotify_obs("q", 100_000));
    at(&mut app, spotify_obs("q", 300));
    assert!(is_file_start(&drain(&rx)[0], "r3"));
  }

  #[test]
  fn a_queued_spotify_song_after_a_local_one_starts_with_the_playlist_behind_it() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    at(&mut app, spotify_obs("r2", 300));
    drain(&rx);
    app.native_queue.push(queued_track(&track("q"), "q"));
    at(&mut app, file_obs("r3", false, false));
    at(&mut app, file_obs("r3", false, true));
    let events = drain(&rx);
    match &events[0] {
      IoEvent::StartPlayback(None, Some(uris), Some(0)) => {
        // The queued song, then the playlist's Spotify songs after the file.
        assert_eq!(uris[0], track("q"));
        assert_eq!(uris[1..], [track("r5"), track("r6")]);
      }
      _ => panic!("expected the queued song's start"),
    }
    // It plays, the playlist's place stays at the local song, and r5 comes by itself.
    app.native_queue.clear();
    app.mixed_note_queued_start(&track("q"));
    at(&mut app, spotify_obs("q", 100_000));
    at(&mut app, spotify_obs("r5", 100_000));
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn a_queued_local_file_starts_at_the_next_boundary_and_the_playlist_goes_on() {
    let (mut app, rx) = adopted(vec![sp("a"), sp("b"), sp("c"), lo("z")], "a");
    app.native_queue.push(queued_track(&file("q"), "q"));
    at(&mut app, spotify_obs("a", 300));
    assert!(is_file_start(&drain(&rx)[0], "q"));
    assert!(app.native_queue.is_empty());
    at(&mut app, file_obs("q", false, false));
    at(&mut app, file_obs("q", false, true));
    // The playlist goes on with the song after a.
    assert!(is_context_start(&drain(&rx)[0], "b"));
  }

  #[test]
  fn a_shuffle_inserts_a_local_song_at_a_boundary_and_goes_on_with_the_players_next() {
    let order = vec![sp("a"), sp("b"), lo("z")];
    let (mut app, rx) = adopted(order, "a");
    app.mixed.dice.script = vec![0.0, 0.0];
    let mut obs = spotify_obs("a", 300);
    obs.shuffle = true;
    at(&mut app, obs);
    let events = drain(&rx);
    assert!(is_file_start(&events[0], "z"));
    // The file ends: the player skips to its next song and plays.
    at(&mut app, file_obs("z", false, false));
    at(&mut app, file_obs("z", false, true));
    let events = drain(&rx);
    assert!(matches!(events[0], IoEvent::NextTrack));
    assert!(matches!(
      events[1],
      IoEvent::StartPlayback(None, None, None)
    ));
  }

  #[test]
  fn a_shuffle_that_rolls_high_goes_on_with_spotify() {
    let (mut app, rx) = adopted(vec![sp("a"), sp("b"), sp("c"), lo("z")], "a");
    app.mixed.dice.script = vec![0.99, 0.0];
    let mut obs = spotify_obs("a", 300);
    obs.shuffle = true;
    at(&mut app, obs);
    assert!(drain(&rx).is_empty());
  }

  #[test]
  fn each_local_song_of_a_shuffle_plays_once_per_round() {
    let order = vec![sp("a"), sp("b"), lo("x"), lo("y")];
    let (mut app, rx) = adopted(order, "a");
    let mut heard = Vec::new();
    for round in 0..6 {
      // Every boundary rolls "insert".
      app.mixed.dice.script = vec![0.0, 0.0];
      let name = if round % 2 == 0 { "a" } else { "b" };
      let mut obs = spotify_obs(name, 100_000);
      obs.shuffle = true;
      at(&mut app, obs.clone());
      obs.remaining_ms = Some(300);
      at(&mut app, obs);
      for event in drain(&rx) {
        if let IoEvent::StartPlayback(None, Some(uris), Some(0)) = event {
          heard.push(uris[0].clone());
          // The file plays and ends; the shuffle goes on.
          at(&mut app, file_obs("q", true, true));
          let latest = uris[0]
            .rsplit('/')
            .next()
            .unwrap()
            .trim_end_matches(".mp3")
            .to_owned();
          at(&mut app, file_obs(&latest, false, false));
          at(&mut app, file_obs(&latest, false, true));
          drain(&rx);
        }
      }
    }
    // Two local songs: heard once each within the round, not twice before both.
    assert_eq!(&heard[..2].iter().collect::<HashSet<_>>().len(), &2);
  }

  #[test]
  fn previous_from_a_local_song_in_a_shuffle_goes_to_the_song_before_it() {
    let order = vec![sp("a"), sp("b"), lo("z")];
    let (mut app, rx) = adopted(order, "a");
    app.mixed.dice.script = vec![0.0, 0.0];
    let mut obs = spotify_obs("a", 300);
    obs.shuffle = true;
    at(&mut app, obs);
    drain(&rx);
    at(&mut app, file_obs("z", false, false));
    app.song_progress_ms = 100;
    assert!(app.mixed_transport(MixedTransport::Previous));
    assert!(is_context_start(&drain(&rx)[0], "a"));
  }

  #[test]
  fn a_late_pause_after_the_player_changed_tracks_resumes_without_skipping() {
    let (mut app, rx) = adopted(vec![sp("a"), sp("b"), lo("z")], "a");
    app.mixed.dice.script = vec![0.0, 0.0];
    let mut obs = spotify_obs("a", 300);
    obs.shuffle = true;
    at(&mut app, obs);
    drain(&rx);
    // The player went to its next song before the pause landed: the item it holds is not a's.
    if let Some(session) = app.mixed.session.as_mut() {
      if let Phase::Local { from_uri, .. } = &mut session.phase {
        *from_uri = Some(track("a"));
      }
    }
    app.mixed_resume_shuffled_for_test(Some(track("b")));
    let events = drain(&rx);
    assert!(matches!(
      events[0],
      IoEvent::StartPlayback(None, None, None)
    ));
    assert_eq!(events.len(), 1);
  }

  #[test]
  fn a_start_that_never_shows_is_given_up_and_tracks_are_judged_again() {
    let (mut app, _rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(two_in_a_row()),
      shown: None,
      shuffle: Some(false),
      target: Target::Entry {
        uri: track("r2"),
        position: Some(1),
        file: None,
      },
    });
    let late = Instant::now() + START_PATIENCE + Duration::from_secs(1);
    app.mixed_apply(&spotify_obs("r1", 100_000), late);
    assert_eq!(app.mixed_context(), Some(LIST));
  }

  #[test]
  fn a_local_start_that_fails_moves_on_to_the_next_entry() {
    let (mut app, rx) = adopted(two_in_a_row(), "r2");
    app.mixed_transport(MixedTransport::Next);
    drain(&rx);
    // The old session stays latched and nothing new ever shows.
    let late = Instant::now() + START_PATIENCE + Duration::from_secs(1);
    app.mixed_apply(&file_obs("r2", true, true), late);
    assert!(is_file_start(&drain(&rx)[0], "r4"));
  }

  #[test]
  fn no_session_means_no_events_and_the_usual_transport() {
    let (mut app, rx) = session_free_app();
    app.mixed_tick();
    assert!(!app.mixed_transport(MixedTransport::Next));
    assert!(!app.mixed_transport(MixedTransport::Previous));
    assert!(!app.mixed_transport(MixedTransport::ForcePrevious));
    assert!(drain(&rx).is_empty());
    // A library alone costs nothing until a playlist plays.
    let (mut app, rx) = mixed_app();
    at(&mut app, Observation::default());
    assert!(drain(&rx).is_empty());
    assert!(app.mixed_take_read().is_none());
  }

  #[test]
  fn a_start_from_the_local_files_page_is_not_a_mixed_session() {
    let (mut app, rx) = mixed_app();
    app.start_playback_uris(vec![file("a"), file("b")], Some(0));
    assert!(app.mixed_context().is_none());
    assert!(matches!(
      drain(&rx)[0],
      IoEvent::StartPlayback(None, Some(_), Some(0))
    ));
    assert!(!app.mixed_transport(MixedTransport::Next));
  }

  #[test]
  fn an_edit_of_the_playlist_reads_its_order_again_a_moment_later() {
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.mixed_playlist_edited(LIST);
    assert!(app.mixed_take_read().is_none());
    app.mixed.refresh_after = Some((LIST.to_owned(), Instant::now()));
    app.mixed_tick();
    assert_eq!(app.mixed_take_read().as_deref(), Some(LIST));
    // The fresh order keeps the place: r1 still plays, the order has a new song up front.
    let mut fresh = vec![sp("new")];
    fresh.extend(two_in_a_row());
    app.mixed_order_read(LIST.to_owned(), Some(fresh));
    at(&mut app, spotify_obs("r1", 100_000));
    at(&mut app, spotify_obs("r2", 300));
    assert!(drain(&_rx).iter().any(|e| is_file_start(e, "r3")));
  }

  #[test]
  fn a_changed_library_forgets_what_it_knew() {
    let (mut app, _rx) = adopted(two_in_a_row(), "r1");
    app.mixed_set_library(true);
    assert_eq!(app.mixed_take_read().as_deref(), Some(LIST));
  }

  #[test]
  fn a_sorted_start_without_a_matched_local_song_is_the_plain_sorted_list_start() {
    let (mut app, rx) = mixed_app();
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(vec![sp("c"), Entry::skipped("spotify:local:gone"), sp("a")]),
      shown: Some(Some("title".to_owned())),
      shuffle: Some(false),
      target: Target::Entry {
        uri: track("a"),
        position: Some(2),
        file: None,
      },
    });
    match &drain(&rx)[0] {
      IoEvent::StartPlayback(None, Some(uris), Some(1)) => {
        assert_eq!(uris, &[track("c"), track("a")]);
      }
      _ => panic!("expected the sorted list start"),
    }
    assert!(app.mixed_context().is_none());
  }

  #[test]
  fn a_sorted_view_resumes_with_the_shown_order_and_its_sort() {
    let (mut app, rx) = mixed_app();
    let shown = vec![sp("c"), lo("y"), sp("a")];
    app.mixed_play(MixedPlay {
      playlist: LIST.to_owned(),
      order: Some(shown),
      shown: Some(Some("title".to_owned())),
      shuffle: Some(false),
      target: Target::Entry {
        uri: "spotify:local:y".to_owned(),
        position: Some(1),
        file: Some(file("y")),
      },
    });
    assert!(is_file_start(&drain(&rx)[0], "y"));
    at(&mut app, file_obs("y", false, false));
    at(&mut app, file_obs("y", false, true));
    match &drain(&rx)[0] {
      IoEvent::StartPlayback(None, Some(uris), Some(1)) => {
        assert_eq!(uris, &[track("c"), track("a")]);
      }
      _ => panic!("expected the ordered start at the shown a"),
    }
  }
}
