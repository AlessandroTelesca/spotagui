use super::*;

/// The host sends its state every 2 s; a guest that heard none for longer stops relaying.
const HOST_STATE_FRESH: Duration = Duration::from_secs(5);

#[cfg(test)]
const PARTY_NEEDS_SPOTIFY: &str =
  "Listening Party needs Spotify. Press `d` and pick Spotify to log in.";

impl App {
  pub(crate) fn party_status(&self) -> &PartyStatus {
    &self.party_status
  }

  pub(crate) fn party_session(&self) -> Option<&PartySession> {
    self.party_session.as_ref()
  }

  pub(crate) fn set_party_status(&mut self, status: PartyStatus) {
    self.party_status = status;
    self.display_revisions.bump(DisplayDomain::Party);
  }

  pub(crate) fn set_party_session(&mut self, session: Option<PartySession>) {
    self.party_session = session;
    self.display_revisions.bump(DisplayDomain::Party);
  }

  /// The live session for an in-place update; bumps the party revision when one exists.
  pub(crate) fn party_session_mut(&mut self) -> Option<&mut PartySession> {
    let session = self.party_session.as_mut()?;
    self.display_revisions.bump(DisplayDomain::Party);
    Some(session)
  }

  /// Host a party; needs a Spotify session, the relay drives Spotify playback.
  pub(crate) fn start_party(&mut self) {
    if !self.spotify_connected {
      self.set_status_message(self.strings().status.app.party_needs_spotify, 6);
      return;
    }
    self.dispatch(IoEvent::StartParty(ControlMode::HostOnly));
  }

  /// Join a party; same session requirement as `start_party`.
  pub(crate) fn join_party(&mut self, code: String, name: String) {
    if !self.spotify_connected {
      self.set_status_message(self.strings().status.app.party_needs_spotify, 6);
      return;
    }
    self.dispatch(IoEvent::JoinParty { code, name });
    // The typed code and name are consumed only by a join that went out.
    self.view.party_input.clear();
    self.view.party_input_idx = 0;
    self.view.party_join_name.clear();
  }

  /// The local write is optimistic on purpose: the relay handler never writes
  /// the session back, so the popup's "Control" label renders from it.
  pub(crate) fn toggle_party_control_mode(&mut self) {
    let Some(session) = &mut self.party_session else {
      return;
    };
    let updated_mode = match session.control_mode {
      ControlMode::HostOnly => ControlMode::SharedControl,
      ControlMode::SharedControl => ControlMode::HostOnly,
    };
    session.control_mode = updated_mode.clone();
    self.display_revisions.bump(DisplayDomain::Party);
    self.dispatch(IoEvent::SetPartyControlMode(updated_mode));
  }

  /// The party follows Spotify transport only. Coarser than the transport
  /// guard on purpose: a queued Spotify track keeps librespot, but a guest must
  /// not drive the host's queue slot. A parked native backend has no Spotify
  /// playback to relay or follow.
  pub(crate) fn party_yields_to_local_playback(&self) -> bool {
    self.apple_music_owns_playback()
      || self.playback_owner().owns_local_sink()
      || self.native_parked_here()
  }

  /// A guest heard the host publish playback it can follow. No revision bump: nothing shows it.
  pub(crate) fn note_host_state(&mut self) {
    if let Some(session) = self.party_session.as_mut() {
      session.host_state_at = Some(Instant::now());
    }
  }

  /// A shared-control guest sends its transport to the host instead of playing it,
  /// while the host publishes playback the party follows.
  pub(crate) fn relay_party_transport(&mut self, action: PlaybackAction) -> bool {
    let relays = self.party_session().is_some_and(|session| {
      session.role == PartyRole::Guest
        && session.control_mode == ControlMode::SharedControl
        && session
          .host_state_at
          .is_some_and(|at| at.elapsed() < HOST_STATE_FRESH)
    }) && !self.party_yields_to_local_playback();
    if relays {
      self.dispatch(IoEvent::PartyPlaybackCommand(action));
    }
    relays
  }

  /// A shared-control guest sends the track it picked to the host instead of playing it, under
  /// the same conditions as [`Self::relay_party_transport`]. Why: the host's next sync state
  /// would overwrite a local start within 2 s, and the host is the one that must play it.
  pub(crate) fn relay_party_play_track(&mut self, uri: String) -> bool {
    let relayed = self.relay_party_transport(PlaybackAction::PlayTrack { uri: uri.clone() });
    log::debug!("[party] guest pick {uri}: relayed to host = {relayed}");
    relayed
  }

  /// A guest's pick of a track in a party: `true` when it was taken over (sent to the host in
  /// shared control, or refused with a status in host-controls), `false` to play it locally
  /// (no party, hosting, or the party yields to local playback). `uri` is `None` for a pick
  /// with no track (a whole context), which always stays local.
  pub(crate) fn party_guest_pick(&mut self, uri: Option<String>) -> bool {
    let Some(uri) = uri else {
      return false;
    };
    if self.relay_party_play_track(uri) {
      return true;
    }
    let host_only_guest = self.party_session().is_some_and(|session| {
      session.role == PartyRole::Guest && session.control_mode == ControlMode::HostOnly
    }) && !self.party_yields_to_local_playback();
    if host_only_guest {
      self.set_status_message(self.strings().status.app.party_host_controls, 4);
    }
    host_only_guest
  }

  /// Whether a guest should start `uri` because the host plays it; records the start so the
  /// next sync states do not repeat it while it settles.
  pub(crate) fn take_party_sync_start(&mut self, uri: &str) -> bool {
    let last = self
      .party_sync_start
      .as_ref()
      .map(|(last, at)| (last.as_str(), at.elapsed()));
    let due = sync_start_due(last, uri);
    if due {
      self.party_sync_start = Some((uri.to_string(), Instant::now()));
    }
    due
  }

  /// An OS play (`Some(true)`), pause (`Some(false)`) or play/pause (`None`) key for a relaying guest.
  #[cfg_attr(
    not(any(
      all(feature = "mpris", target_os = "linux"),
      all(feature = "macos-media", target_os = "macos"),
      all(feature = "windows-media", target_os = "windows")
    )),
    allow(dead_code)
  )]
  pub(crate) fn relay_party_play_key(&mut self, play: Option<bool>) -> bool {
    match play {
      None => self.relay_party_toggle(),
      Some(true) => self.relay_party_transport(PlaybackAction::Play),
      Some(false) => self.relay_party_transport(PlaybackAction::Pause),
    }
  }

  /// Play or pause for a relaying guest, flipped at once so quick presses alternate.
  pub(crate) fn relay_party_toggle(&mut self) -> bool {
    let playing = crate::core::plugin_api::playback_state(self).is_some_and(|p| p.is_playing);
    let action = if playing {
      PlaybackAction::Pause
    } else {
      PlaybackAction::Play
    };
    if !self.relay_party_transport(action) {
      return false;
    }
    if self.native_is_playing.is_some() {
      self.native_is_playing = Some(!playing);
    }
    true
  }
}

/// A guest does not repeat a sync start for the same track inside this window: Soloist and
/// librespot take a few seconds to report the new track, and the host's state arrives every 2 s.
const SYNC_START_DEBOUNCE: Duration = Duration::from_secs(6);

/// The decision behind [`App::take_party_sync_start`]: `last` is the uri of the previous
/// sync-issued start and how long ago it was.
fn sync_start_due(last: Option<(&str, Duration)>, uri: &str) -> bool {
  !matches!(last, Some((last, ago)) if last == uri && ago < SYNC_START_DEBOUNCE)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::action::Action;
  use crate::core::app::test_support::*;

  #[test]
  fn start_party_without_a_session_dispatches_nothing_and_says_why() {
    let (mut app, rx) = session_free_app();

    app.apply(Action::StartParty);

    assert!(rx.try_recv().is_err());
    assert_eq!(app.status_message.as_deref(), Some(PARTY_NEEDS_SPOTIFY));
  }

  #[test]
  fn join_party_without_a_session_dispatches_nothing_and_keeps_the_input() {
    let (mut app, rx) = session_free_app();
    app.view.party_input = "ABC123".chars().collect();
    app.view.party_input_idx = 6;
    app.view.party_join_name = "Guest".chars().collect();

    app.apply(Action::JoinParty {
      code: "ABC123".to_string(),
      name: "Guest".to_string(),
    });

    assert!(rx.try_recv().is_err());
    assert_eq!(app.status_message.as_deref(), Some(PARTY_NEEDS_SPOTIFY));
    assert_eq!(app.view.party_input.iter().collect::<String>(), "ABC123");
    assert_eq!(app.view.party_input_idx, 6);
    assert_eq!(app.view.party_join_name.iter().collect::<String>(), "Guest");
  }

  #[test]
  fn join_party_with_a_session_dispatches_and_clears_the_input() {
    let (tx, rx) = channel();
    let mut app = App::new(tx, UserConfig::new(), Some(SystemTime::now()));
    app.view.party_input = "ABC123".chars().collect();
    app.view.party_input_idx = 6;
    app.view.party_join_name = "Guest".chars().collect();

    app.apply(Action::JoinParty {
      code: "ABC123".to_string(),
      name: "Guest".to_string(),
    });

    assert!(matches!(rx.try_recv(), Ok(IoEvent::JoinParty { .. })));
    assert!(app.view.party_input.is_empty());
    assert_eq!(app.view.party_input_idx, 0);
    assert!(app.view.party_join_name.is_empty());
  }

  fn app_in_party(
    role: PartyRole,
    control_mode: ControlMode,
  ) -> (App, std::sync::mpsc::Receiver<IoEvent>) {
    let (tx, rx) = channel();
    let mut app = App::new(tx, UserConfig::new(), Some(SystemTime::now()));
    app.set_party_session(Some(PartySession {
      role,
      code: "ABC123".to_string(),
      guests: Vec::new(),
      control_mode,
      host_name: "Host".to_string(),
      host_state_at: Some(Instant::now()),
    }));
    (app, rx)
  }

  fn relayed(rx: &std::sync::mpsc::Receiver<IoEvent>) -> Vec<PlaybackAction> {
    rx.try_iter()
      .filter_map(|event| match event {
        IoEvent::PartyPlaybackCommand(action) => Some(action),
        _ => None,
      })
      .collect()
  }

  #[test]
  fn a_shared_control_guest_sends_its_transport_to_the_host() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::SharedControl);
    // The host's sync has the guest's native player playing.
    app.current_playback_context = Some(make_external_context());
    app.is_streaming_active = true;
    app.native_track_info = Some(NativeTrackInfo::default());
    app.native_is_playing = Some(true);

    app.apply(Action::TogglePlayback);
    app.apply(Action::TogglePlayback);
    app.apply(Action::NextTrack);
    app.apply(Action::PreviousTrack);
    app.apply(Action::ForcePreviousTrack);

    assert_eq!(
      relayed(&rx),
      vec![
        PlaybackAction::Pause,
        PlaybackAction::Play,
        PlaybackAction::NextTrack,
        PlaybackAction::PrevTrack,
        PlaybackAction::ForcePrevTrack,
      ]
    );
  }

  #[test]
  fn a_shared_control_guest_sends_os_play_and_pause_keys_to_the_host() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::SharedControl);

    assert!(app.relay_party_play_key(Some(false)));
    assert!(app.relay_party_play_key(Some(true)));

    assert_eq!(
      relayed(&rx),
      vec![PlaybackAction::Pause, PlaybackAction::Play]
    );
  }

  #[test]
  fn a_guest_whose_host_publishes_nothing_to_follow_keeps_its_transport_local() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::SharedControl);
    if let Some(session) = app.party_session.as_mut() {
      session.host_state_at = None;
    }

    app.apply(Action::NextTrack);

    assert!(relayed(&rx).is_empty());
  }

  #[test]
  fn a_host_only_guest_keeps_its_transport_local() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::HostOnly);

    app.apply(Action::NextTrack);

    assert!(relayed(&rx).is_empty());
  }

  fn starts(rx: &std::sync::mpsc::Receiver<IoEvent>) -> usize {
    rx.try_iter()
      .filter(|event| matches!(event, IoEvent::StartPlayback(..)))
      .count()
  }

  #[test]
  fn a_shared_control_guest_sends_a_picked_track_to_the_host() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::SharedControl);

    app.apply(Action::PlayTrackInContext {
      context: "spotify:playlist:x".into(),
      track: "spotify:track:a".into(),
    });
    app.apply(Action::PlayUris {
      uris: vec!["spotify:track:b".into(), "spotify:track:c".into()],
      offset: Some(1),
    });

    let events: Vec<IoEvent> = rx.try_iter().collect();
    let sent: Vec<&PlaybackAction> = events
      .iter()
      .filter_map(|e| match e {
        IoEvent::PartyPlaybackCommand(a) => Some(a),
        _ => None,
      })
      .collect();
    assert_eq!(
      sent,
      vec![
        &PlaybackAction::PlayTrack {
          uri: "spotify:track:a".into()
        },
        &PlaybackAction::PlayTrack {
          uri: "spotify:track:c".into()
        },
      ]
    );
    assert!(!events
      .iter()
      .any(|e| matches!(e, IoEvent::StartPlayback(..))));
  }

  #[test]
  fn a_host_controls_guest_cannot_start_a_track_and_is_told_so() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::HostOnly);

    app.apply(Action::PlayUris {
      uris: vec!["spotify:track:a".into()],
      offset: None,
    });

    assert_eq!(starts(&rx), 0);
    assert_eq!(app.status_message(), Some("The host controls playback"));
  }

  #[test]
  fn a_pick_outside_a_party_or_while_hosting_plays_locally() {
    let (mut app, rx) = session_free_app();
    app.apply(Action::PlayUris {
      uris: vec!["spotify:track:a".into()],
      offset: None,
    });
    assert_eq!(starts(&rx), 1);

    let (mut host, rx) = app_in_party(PartyRole::Host, ControlMode::SharedControl);
    host.apply(Action::PlayUris {
      uris: vec!["spotify:track:a".into()],
      offset: None,
    });
    assert_eq!(starts(&rx), 1);
  }

  #[test]
  fn a_guest_pick_with_a_stale_host_state_in_shared_control_plays_locally() {
    let (mut app, rx) = app_in_party(PartyRole::Guest, ControlMode::SharedControl);
    if let Some(session) = app.party_session.as_mut() {
      session.host_state_at = None;
    }
    app.apply(Action::PlayUris {
      uris: vec!["spotify:track:a".into()],
      offset: None,
    });
    assert_eq!(starts(&rx), 1);
  }

  #[test]
  fn a_sync_start_for_the_same_track_is_not_repeated_within_the_window() {
    let secs = Duration::from_secs;
    assert!(sync_start_due(None, "a"));
    assert!(!sync_start_due(Some(("a", secs(2))), "a"));
    assert!(sync_start_due(Some(("a", secs(7))), "a"));
    assert!(sync_start_due(Some(("b", secs(1))), "a"));
  }

  #[test]
  fn a_host_never_relays_its_own_transport() {
    let (mut app, rx) = app_in_party(PartyRole::Host, ControlMode::SharedControl);

    app.apply(Action::NextTrack);
    app.apply(Action::TogglePlayback);

    assert!(relayed(&rx).is_empty());
  }
}
