use super::context_switch;
use super::*;
use crate::core::queue_plan::{self, Fix, Started};

/// A push is not compared against the cluster for this long: it has not echoed yet.
const PUSH_SETTLE: Duration = Duration::from_secs(3);
/// A start spotagui asked for makes the next track change no divergence for this long.
const START_MUTE: Duration = Duration::from_secs(12);
/// Pushes in a row the cluster may refuse to take over before the reconcile step gives up
/// (an edit or a track change starts it again).
const PUSH_RETRIES: u8 = 2;

/// The app-owned queue of Spotify tracks: `App::native_queue` is the master copy, Spotify's Connect
/// queue (librespot's or Soloist's) carries the leading Spotify run of it. Decisions are the pure
/// functions of `core/queue_plan.rs`.
///
/// Why: "Instead of using spotifys queue, add a fake queue, so spotagui controls it" and "Soloist
/// sometimes has a lot of issues with the queue. So it can sync to it, but the main queue would be
/// spotagui managed" (user, 2026-12-05). So the engine's queue is only a transport: a push after
/// every edit, a reconcile step after anything that drops it, a check at every track boundary.
impl App {
  /// The window hands the leading Spotify run of the own queue to Spotify's queue from now on.
  /// Not called by the terminal frontend, whose queue keeps its suspend/resume behaviour.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn enable_queue_delegation(&mut self) {
    self.queue_delegation = true;
  }

  /// Whether the own queue's Spotify run goes through Spotify's queue now: asked for, and a
  /// Spotify player (librespot or Soloist) is the owner and can take it.
  pub(crate) fn queue_delegating(&self) -> bool {
    self.queue_delegation && self.spotify_queue_is_editable()
  }

  /// The uris of the leading Spotify run of the own queue (what Spotify's queue should hold).
  /// Empty unless delegation is asked for.
  pub fn delegated_queue_uris(&self) -> Vec<String> {
    if !self.queue_delegation {
      return Vec::new();
    }
    let prefix = queue_plan::delegable_prefix(&self.native_queue);
    self.native_queue[..prefix]
      .iter()
      .filter_map(|track| track.uri.clone())
      .collect()
  }

  /// Whether the next entry of the own queue is one Spotify's player plays by itself, so the
  /// end of a context track must not suspend the context.
  pub(crate) fn queue_head_is_delegated(&self) -> bool {
    self.queue_delegating() && queue_plan::delegable_prefix(&self.native_queue) > 0
  }

  /// The own queue changed by hand: the push goes out with the next tick.
  pub(super) fn note_user_queue_edit(&mut self) {
    self.queue_push_pending = true;
    self.queue_push_retries = 0;
  }

  /// Sends the wanted push, once per tick however many edits came. Called by the driver.
  pub fn flush_user_queue(&mut self) {
    if !std::mem::take(&mut self.queue_push_pending) {
      return;
    }
    if !self.queue_delegating() {
      return;
    }
    let uris = self.delegated_queue_uris();
    if uris.is_empty() && self.queue_pushed.is_empty() {
      return;
    }
    self.queue_pushed = uris.clone();
    self.queue_push_settle_until = Some(Instant::now() + PUSH_SETTLE);
    self.dispatch(IoEvent::SetUserQueue(uris));
  }

  /// Play next: puts `tracks` in front of the own queue, keeping their order (a later press
  /// plays before an earlier one). Returns how many were queued.
  #[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
  pub fn queue_next_many(&mut self, tracks: Vec<TrackInfo>) -> usize {
    let mut queued = 0;
    // Last to first at the front: the selection ends up in row order.
    for track in tracks.into_iter().rev() {
      if self.queue_next(track) {
        queued += 1;
      }
    }
    queued
  }

  /// A track change was seen (`uri` plays now; `was_playing` when another track played before).
  /// Pops what was played off the own queue; when something else than the expected entry started
  /// at a boundary (the engine dropped the queue, skipped wrong, or went its own way), starts the
  /// right track ourselves, accepting a short cut. Never trusts Spotify's queue as truth.
  pub fn queue_track_started(&mut self, uri: &str, was_playing: bool) {
    if !self.queue_delegation || self.queue_owns_playback() {
      return;
    }
    let muted = self
      .queue_start_muted_until
      .take()
      .is_some_and(|until| until > Instant::now());
    self.queue_push_retries = 0;
    let queued = self.delegated_queue_uris();
    let queue_was_empty = self.native_queue.is_empty();
    match queue_plan::check_started(&queued, uri, muted) {
      Started::Nothing => {}
      Started::Pop(at) => {
        // Only the played entry leaves: an out-of-order start must not drop the ones before it.
        self.native_queue.remove(at);
        if let Some(pos) = self.queue_pushed.iter().position(|u| u == uri) {
          self.queue_pushed.remove(pos);
        }
        if at > 0 {
          // The engine's queue no longer matches ours: send it again.
          self.queue_push_pending = true;
        }
        #[cfg(feature = "ai-dj")]
        self.dj.reset_refill_backoff();
        self
          .plugin_data_generations
          .bump(crate::core::app::PluginDataKind::Queue);
      }
      Started::Correct => {
        if was_playing && self.queue_delegating() {
          crate::core::skip_trace::note("own queue: corrective start", Some(uri));
          self.start_queue_head(uri);
        }
      }
    }
    if context_switch::fires(
      self.context_switch.is_some(),
      queue_was_empty,
      muted,
      was_playing,
    ) {
      self.start_pending_context_switch();
    }
  }

  /// Starts the first entry of the own queue now (a jump to a queue row, or the correction of a
  /// wrong start): that track plus the context's continuation as one `PlayUris` list, because
  /// Spotify's player holds no way to start a single track and keep its context. The rest of the
  /// own queue reaches Spotify's queue by the push that follows. `avoid` is the uri that must not
  /// come again in the continuation (the wrong track that started).
  pub(super) fn start_queue_head(&mut self, avoid: &str) {
    let queued = self.delegated_queue_uris();
    let Some(head) = queued.first() else {
      return;
    };
    let continuation: Vec<String> = self
      .queue
      .as_ref()
      .map(|state| {
        state
          .queue
          .iter()
          .skip(self.queue_manual_count)
          .filter_map(|item| match item {
            PlayableInfo::Track(t) => t.uri.clone(),
            PlayableInfo::Episode(_) => None,
          })
          .filter(|uri| uri != avoid && uri != head)
          .collect()
      })
      .unwrap_or_default();
    let uris = queue_plan::correction_uris(&queued[..1], &continuation);
    self.queue_start_muted_until = Some(Instant::now() + START_MUTE);
    // Our own start is no hand-made one: it must not cancel a pending context switch.
    let pending = self.context_switch.take();
    self.dispatch(IoEvent::StartPlayback(None, Some(uris), Some(0)));
    self.context_switch = pending;
    // The cluster's queue is dropped by the new context: push the rest again once it settles.
    self.queue_push_pending = true;
  }

  /// A fetched Spotify queue is stored: compares its queue group with the own queue and fixes a
  /// difference (push again after a drop, adopt a phone's edit). Bounded, and silent while a push
  /// has not echoed yet.
  pub(crate) fn reconcile_user_queue(&mut self) {
    if !self.queue_delegating() || self.queue_push_pending {
      return;
    }
    if self
      .queue_push_settle_until
      .is_some_and(|until| until > Instant::now())
    {
      return;
    }
    let Some(state) = self.queue.as_ref() else {
      return;
    };
    // Nothing plays: there is no cluster queue to compare, a push would find no device.
    if state.currently_playing.is_none() {
      return;
    }
    let window = queue_plan::QUEUE_WINDOW;
    let cluster_items: Vec<&PlayableInfo> = state
      .queue
      .iter()
      .take(self.queue_manual_count.min(window))
      .collect();
    let cluster: Vec<String> = cluster_items
      .iter()
      .filter_map(|item| match item {
        PlayableInfo::Track(t) => t.uri.clone(),
        PlayableInfo::Episode(e) => e.uri.clone(),
      })
      .collect();
    let desired_all = self.delegated_queue_uris();
    let desired: Vec<String> = desired_all.iter().take(window).cloned().collect();
    let pushed: Vec<String> = self.queue_pushed.iter().take(window).cloned().collect();
    match queue_plan::reconcile(&desired, &pushed, &cluster) {
      Fix::Nothing => self.queue_push_retries = 0,
      Fix::Push => {
        if self.queue_push_retries < PUSH_RETRIES {
          self.queue_push_retries += 1;
          self.queue_push_pending = true;
        }
      }
      Fix::Adopt => {
        let adopted: Option<Vec<TrackInfo>> = cluster_items
          .iter()
          .map(|item| match item {
            PlayableInfo::Track(t) => Some(t.clone()),
            PlayableInfo::Episode(_) => None,
          })
          .collect();
        let Some(adopted) = adopted else {
          return;
        };
        let keep_from = desired_all.len().min(window);
        let prefix = queue_plan::delegable_prefix(&self.native_queue);
        let tail: Vec<TrackInfo> = self.native_queue[keep_from.min(prefix)..].to_vec();
        self.queue_pushed = adopted.iter().filter_map(|t| t.uri.clone()).collect();
        self.native_queue = adopted.into_iter().chain(tail).collect();
        self
          .plugin_data_generations
          .bump(crate::core::app::PluginDataKind::Queue);
      }
    }
  }

  /// Marks the next track change as one spotagui asked for (called from `dispatch`).
  pub(super) fn mute_queue_check_for(&mut self, event: &IoEvent) {
    let starts = match event {
      IoEvent::StartPlayback(context, uris, _) => context.is_some() || uris.is_some(),
      IoEvent::PreviousTrack
      | IoEvent::ForcePreviousTrack
      | IoEvent::PlayQueueEntry(..)
      | IoEvent::ResumeSpotifyContext(..) => true,
      _ => false,
    };
    // Playing something else by hand drops the switch (`PlayQueueEntry` and previous stay in the
    // context, so they keep it).
    if matches!(event, IoEvent::StartPlayback(context, uris, _) if context.is_some() || uris.is_some())
      || matches!(event, IoEvent::ResumeSpotifyContext(..))
    {
      self.cancel_context_switch();
    }
    if starts && self.queue_delegation {
      self.queue_start_muted_until = Some(Instant::now() + START_MUTE);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::app::test_support::session_free_app;
  use crate::core::test_helpers::queued_track;

  fn app_with_queue() -> (App, std::sync::mpsc::Receiver<IoEvent>) {
    let (mut app, rx) = session_free_app();
    app.spotify_connected = true;
    app.enable_queue_delegation();
    (app, rx)
  }

  fn spotify(uri: &str) -> TrackInfo {
    queued_track(uri, uri)
  }

  #[test]
  fn delegation_off_hands_nothing_over() {
    let mut app = App::default();
    app.native_queue.push(spotify("spotify:track:a"));
    assert!(app.delegated_queue_uris().is_empty());
  }

  #[test]
  fn delegated_uris_are_the_leading_spotify_run() {
    let mut app = App::default();
    app.enable_queue_delegation();
    app.native_queue = vec![
      spotify("spotify:track:a"),
      spotify("file:///x"),
      spotify("spotify:track:b"),
    ];
    assert_eq!(app.delegated_queue_uris(), ["spotify:track:a"]);
  }

  #[test]
  fn the_expected_track_starting_leaves_the_own_queue() {
    let mut app = App::default();
    app.enable_queue_delegation();
    app.native_queue = vec![spotify("spotify:track:a"), spotify("spotify:track:b")];
    app.queue_pushed = vec!["spotify:track:a".into(), "spotify:track:b".into()];
    app.queue_track_started("spotify:track:a", true);
    assert_eq!(app.delegated_queue_uris(), ["spotify:track:b"]);
    assert_eq!(app.queue_pushed, ["spotify:track:b"]);
  }

  #[test]
  fn a_started_context_is_not_corrected_and_keeps_the_queue() {
    let mut app = App::default();
    app.enable_queue_delegation();
    app.native_queue = vec![spotify("spotify:track:a")];
    app.queue_start_muted_until = Some(Instant::now() + Duration::from_secs(5));
    app.queue_track_started("spotify:track:ctx", true);
    assert_eq!(app.native_queue.len(), 1);
  }

  #[test]
  fn play_next_of_a_selection_keeps_row_order() {
    let mut app = App::default();
    app.enable_queue_delegation();
    app.native_queue = vec![spotify("spotify:track:old")];
    // Without a Spotify owner the tracks still land in the own queue.
    app.queue_next_many(vec![spotify("spotify:track:a"), spotify("spotify:track:b")]);
    let order: Vec<_> = app
      .native_queue
      .iter()
      .filter_map(|t| t.uri.as_deref())
      .collect();
    assert_eq!(
      order,
      ["spotify:track:a", "spotify:track:b", "spotify:track:old"]
    );
  }

  #[test]
  fn no_push_goes_out_while_not_delegating() {
    let (mut app, rx) = session_free_app();
    app.enable_queue_delegation();
    app.native_queue = vec![spotify("spotify:track:a")];
    app.note_user_queue_edit();
    app.flush_user_queue();
    assert!(rx.try_recv().is_err());
  }

  #[test]
  fn an_edit_pushes_the_leading_spotify_run_once_per_flush() {
    let (mut app, rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a"), spotify("file:///x")];
    app.note_user_queue_edit();
    app.note_user_queue_edit();
    app.flush_user_queue();
    app.flush_user_queue();
    assert!(matches!(
      rx.try_recv(),
      Ok(IoEvent::SetUserQueue(uris)) if uris == ["spotify:track:a"]
    ));
    assert!(rx.try_recv().is_err());
  }

  #[test]
  fn a_dropped_cluster_group_is_pushed_again_a_bounded_number_of_times() {
    let (mut app, rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a")];
    app.queue_pushed = vec!["spotify:track:a".into()];
    app.queue = Some(QueueState {
      currently_playing: Some(PlayableInfo::Track(spotify("spotify:track:now"))),
      queue: vec![PlayableInfo::Track(spotify("spotify:track:c"))],
    });
    app.set_queue_manual_count(0);
    for _ in 0..5 {
      app.reconcile_user_queue();
      app.flush_user_queue();
      app.queue_push_settle_until = None;
    }
    let pushes = std::iter::from_fn(|| rx.try_recv().ok()).count();
    assert_eq!(pushes, PUSH_RETRIES as usize);
  }

  #[test]
  fn a_foreign_track_in_the_queue_group_is_adopted() {
    let (mut app, _rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a"), spotify("spotify:track:b")];
    app.queue_pushed = vec!["spotify:track:a".into(), "spotify:track:b".into()];
    app.queue = Some(QueueState {
      currently_playing: Some(PlayableInfo::Track(spotify("spotify:track:now"))),
      queue: vec![
        PlayableInfo::Track(spotify("spotify:track:b")),
        PlayableInfo::Track(spotify("spotify:track:phone")),
        PlayableInfo::Track(spotify("spotify:track:a")),
      ],
    });
    app.set_queue_manual_count(3);
    app.reconcile_user_queue();
    assert_eq!(
      app.delegated_queue_uris(),
      ["spotify:track:b", "spotify:track:phone", "spotify:track:a"]
    );
  }

  /// Queue [A], play next B; the engine reports `cluster` after the push settled.
  fn play_next_then_echo(cluster: &[&str]) -> App {
    let (mut app, _rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a")];
    app.queue_next(spotify("spotify:track:b"));
    app.flush_user_queue();
    app.queue_push_settle_until = None;
    app.queue = Some(QueueState {
      currently_playing: Some(PlayableInfo::Track(spotify("spotify:track:now"))),
      queue: cluster
        .iter()
        .map(|u| PlayableInfo::Track(spotify(u)))
        .collect(),
    });
    app.set_queue_manual_count(cluster.len());
    app.reconcile_user_queue();
    app
  }

  #[test]
  fn play_next_keeps_its_place_when_the_cluster_echoes_the_old_order() {
    let app = play_next_then_echo(&["spotify:track:a"]);
    assert_eq!(
      app.delegated_queue_uris(),
      ["spotify:track:b", "spotify:track:a"]
    );
    assert!(app.queue_push_pending);
  }

  #[test]
  fn play_next_keeps_its_place_when_the_cluster_appends_it() {
    let app = play_next_then_echo(&["spotify:track:a", "spotify:track:b"]);
    assert_eq!(
      app.delegated_queue_uris(),
      ["spotify:track:b", "spotify:track:a"]
    );
  }

  #[test]
  fn play_next_keeps_its_place_when_the_cluster_list_is_empty() {
    let app = play_next_then_echo(&[]);
    assert_eq!(
      app.delegated_queue_uris(),
      ["spotify:track:b", "spotify:track:a"]
    );
  }

  #[test]
  fn the_engine_playing_the_later_entry_first_drops_only_that_one() {
    let mut app = App::default();
    app.enable_queue_delegation();
    app.native_queue = vec![spotify("spotify:track:b"), spotify("spotify:track:a")];
    app.queue_pushed = vec!["spotify:track:b".into(), "spotify:track:a".into()];
    app.queue_track_started("spotify:track:a", true);
    assert_eq!(app.delegated_queue_uris(), ["spotify:track:b"]);
    assert_eq!(app.queue_pushed, ["spotify:track:b"]);
    assert!(app.queue_push_pending);
  }

  #[test]
  fn a_stale_fetch_right_after_a_push_is_ignored() {
    let (mut app, _rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a")];
    app.note_user_queue_edit();
    app.flush_user_queue();
    app.queue = Some(QueueState {
      currently_playing: Some(PlayableInfo::Track(spotify("spotify:track:now"))),
      queue: vec![PlayableInfo::Track(spotify("spotify:track:z"))],
    });
    app.set_queue_manual_count(1);
    app.reconcile_user_queue();
    assert_eq!(app.delegated_queue_uris(), ["spotify:track:a"]);
  }

  #[test]
  fn the_corrective_start_plays_the_head_then_the_continuation() {
    let (mut app, rx) = app_with_queue();
    app.native_queue = vec![spotify("spotify:track:a"), spotify("spotify:track:b")];
    app.queue = Some(QueueState {
      currently_playing: None,
      queue: vec![
        PlayableInfo::Track(spotify("spotify:track:wrong")),
        PlayableInfo::Track(spotify("spotify:track:c")),
      ],
    });
    app.start_queue_head("spotify:track:wrong");
    match rx.try_recv() {
      Ok(IoEvent::StartPlayback(None, Some(uris), Some(0))) => {
        assert_eq!(uris, ["spotify:track:a", "spotify:track:c"]);
      }
      _ => panic!("expected a PlayUris start"),
    }
    assert!(app.queue_push_pending);
  }
}
