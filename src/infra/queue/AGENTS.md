### Alternative sources (Local / Subsonic / Radio / YouTube / Qobuz)

- Repeat/shuffle for decoded sources live in the pure module
  `src/infra/queue/mod.rs` (`advance_decision`, `resume_index_after_queue`, …);
  state is player-global on `App` (`decoded_repeat`, `decoded_shuffle`).
  Repeat-one affects auto-advance only, never a manual skip. Note
  `resume_index_after_queue` returning `None` means "context exhausted, tear
  down" - the *opposite* of `advance_index`'s `None` ("clamp, no-op").

### The own queue of Spotify tracks (window only, `core/queue_plan.rs`, `core/app/queue_own.rs`)

`App::native_queue` is the master copy; spotagui's window calls `App::enable_queue_delegation`
(the terminal frontend does not, and keeps the suspend/resume path for every item). While a
Spotify player owns playback (`spotify_queue_is_editable`) the *leading run of Spotify tracks*
(`queue_plan::delegable_prefix`) is delegated: pushed into Spotify's Connect queue as one
`set_queue` (`IoEvent::SetUserQueue`, `infra/spotify/player.rs:set_user_queue`, a fresh cluster so
the context's continuation stays, provider `queue`), once per tick after any edit
(`flush_user_queue`). The first non-Spotify item ends the run and keeps the old boundary
interception (`handle_native_spotify_track_end` suspends the context only when the head is *not*
delegated). Rules:

- Pop on start: the driver reports every track change to `queue_track_started`; only the entry
  that started leaves the queue (`check_started`, among the first 5). An out-of-order start (the
  engine played the second entry first) keeps the entries before it and pushes again.
- Reconcile after each stored queue fetch (`reconcile_user_queue`): a dropped cluster group is
  pushed again (at most 2 in a row, reset by an edit or a track change, silent for 3 s after a
  push); any other difference (old order echoed, appended order, stale or short list) is pushed
  again too: spotagui's order is the master. The group is adopted only when it holds a uri that is
  in neither the own nor the last pushed group (a phone added a track). A phone *clearing* the queue cannot be told
  from a drop and is pushed again: Clear in spotagui is the way.
- Check at every boundary: a started track that is not the expected head, when spotagui did not
  ask for a start itself (`dispatch` mutes the check for 12 s on a context/uri start, previous,
  queue-entry start or resume), is corrected: the head plus the context's continuation start as one
  `PlayUris` (a short cut, the context label is lost). This runs under librespot as a safety net.
- A queue row click on a delegated head does the same corrective start.
- Not delegated (the old queue slot path): another Connect device playing (Spotify items go to the
  end of its queue, no front insert), a parked backend, decoded owners.

*Why (reconcile/pop):* "'Play next' still adds songs at the end (at least visually in the queue).
Right now, it just skipped the song that was queued before it" (user, 2026-12-05). Adopting every
difference turned a pushed [B, A] back into the engine's lagging/appended [A, B], and popping
"through" a played entry then dropped A.

*Why:* "Instead of using spotifys queue, add a fake queue, so spotagui controls it" (user,
2026-12-05); a push rather than a one-track-at-a-time sequencer keeps gapless playback and
Spotify's context.

### Context switch (`core/app/context_switch.rs`)

`App::request_context_switch(uri, name)` holds one pending context (a later call replaces it). The hook sits at the end of `queue_track_started`: when a track change is seen that is no start spotagui asked for (not muted), a track played before, and the own queue was empty *before* the pop (so it is the old context's continuation, not a queued entry), the pending context starts with `start_playback_context` (current shuffle applies) and the switch clears. Any other `StartPlayback` with a context or uris, and `ResumeSpotifyContext`, cancel it in `mute_queue_check_for`; the corrective start in `start_queue_head` sets it aside so it does not cancel itself. It does not touch push/reconcile. The short cut of the continuation's first moment is accepted; a gapless swap would need `set_queue` to replace the continuation (`infra/spotify/player.rs:splice_queue`), not done.

*Why:* "switch to the other playlist, while letting the current song and queue finish before" (user, 2026-12-05).
