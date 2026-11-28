### The Soloist engine (feature `soloist`)

Spotify Soloist plays the audio behind spotatui's own Connect device when
`behavior.playback_engine: soloist`. Soloist IS the device: it registers itself
under `streaming_device_name`, and spotatui starts no librespot Spirc device.

- In soloist mode `App.streaming_player` and `streaming_recovery_tx` stay `None`
  and `native_parked` is never set, so every librespot path stays off. The owner
  stays `PlaybackOwner::Spotify`; the engine adds narrow
  `App::soloist_is_target()` arms instead of a new owner.
- The librespot recovery supervisor runs under both engines. Under Soloist its
  sender waits in `App.librespot_standby`. A Playback Engine change in Settings
  dispatches `IoEvent::ApplyPlaybackEngine`: Soloist stops, then
  `App::apply_playback_engine` shuts librespot down before Soloist starts, or
  moves the sender back and asks for an idle librespot player. A rebuild that
  ends under Soloist is refused (`accept_rebuilt_native_backend`).
- When librespot fails three tracks in a row (the audio-key block), the player
  event handler calls `App::offer_soloist_setup`: once per run, a modal offers
  Soloist and opens Settings at the Playback Engine row.
- Call sites outside this folder and `core/app/soloist.rs` use only the
  ungated bool predicates
  `soloist_is_target()` and `soloist_engine_installed()`.
- Every write from the supervisor or the WebSocket reader goes through an `App`
  method that checks `Arc::ptr_eq` against the installed link first. A restart
  installs a new link, so a reader of a replaced child cannot write.
- Transports go over the loopback WebSocket. Context and URI-list starts go over
  connect-state with `device_id=<soloist id>`, because WS `play` takes no offset;
  they pay one round trip on the serial pump. WS transports skip the 429 hold
  only while Soloist is the target (`soloist_ws_transport`).
- `stream_gain.rs` applies the Preferences maximum volume to Soloist's own sink-input
  (found by `supervisor::child_pid` and its descendants; `pactl`, else `pw-dump` + `wpctl`),
  because Soloist has no gain. The tools take cubic-scaled volumes: `volume_for` is the
  cube root of the wanted amplitude. No stream found: the window scales the volume instead.
  The stream method counts only once a run's `pactl`/`wpctl` set exited successfully
  (`Status::Stream`); until then, for a new Soloist pid (`Controller::process`) and after a
  lost stream, the status is `Pending` and the window keeps the scaled volume, so the first
  half-second of playback is never louder than the cap.
- State comes from WebSocket events, never from `command_result`, which only
  means "dispatched".
- The key reaches Soloist through `soloist setup-api-key` (stdin; it stores the key in
  the data dir) before each start, so it is not on argv (`supervisor::store_key`). Only if
  that fails does `-k` carry it, and then other local programs can read it from the
  process list. Never log the argv, the key, or the account name:
  `logline::redact` runs on every stdout line before it reaches the log.
- The playback keys in `settings/Users/*/prefs` (quality,
  `audio.normalize_v2` from `behavior.normalize_volume`) are undocumented internal
  state; the official quality path is the per-device menu in the Spotify mobile app.
  The playbar badge shows what the log measured, never the setting.
- Never host, bundle or redistribute the Soloist binary. The Soloist Path
  row's button downloads the official build from Spotify's CDN
  (`download.rs`), and only when the user presses it.
