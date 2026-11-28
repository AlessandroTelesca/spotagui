# Smart DJ

A button left of the device selector (the big bar, `bar/dj.rs`; in the small layout's volume row too) that plays the playing **playlist or album** in a smooth order: tempo, key and loudness change gently (`core::smart_order::smart_order`, engine row 86). It never edits a playlist. Per session; nothing about it is saved except the features it fetched.

Code: pure rules `src/egui_ui/smartdj.rs`; the session on the engine thread `src/runtime/smart_dj.rs` (mounted from `runtime/egui.rs` with `#[path]`); cache `src/egui_ui/cache/features.rs`.

## Flow

1. **Click** sends `Call::SmartDj(true)`. Refused with a toast when the playing context is neither a playlist nor an album ("Smart DJ works on a playing playlist or album") or when the list has under two tracks. Liked Songs is left out: its track list needs a hydrated page of the saved-tracks route per 20 to 50 tracks (hundreds of fetches for a big library) and `read_uris` has no uris-only form for it. Soloist is no longer refused: the take-over is tried and checked, see "Soloist" below. Shuffle is switched off (and remembered): shuffle would reshuffle every list the DJ sends.
2. **Reading** the uris (`read_uris` for a playlist, the membership read's funnel call; `read_album_uris` for an album: `albums/{id}/tracks` in pages of 50 until the total), then `App::request_track_features` and the toast "Smart DJ is analysing N tracks". **Analysing**: the button is lit and a thin progress line runs under it (`DjView::fraction`); the tooltip says "analysing X of N".
3. **Ordering** runs in `spawn_blocking` (`smartdj::plan`, starts at the playing track). The features are merged into `features.json` (`PageKey::Features`, JSON, newest 20 000, `features::merge`) and seeded into the engine at start (`App::seed_track_features`).
4. **On.** The playlist keeps playing; the order takes over at a track boundary. *Why not restart:* a `PlayUris` list that starts with the *next* track, sent when `LEAD_MS` (1.5 s) of the current track remain, leaves the current track untouched. `smartdj::step` decides: the next chunk is due when the next track is not inside the part already sent. A chunk is at most 100 uris (`CHUNK`, the `PlayUris` limit); near its last track the next one follows the same way. **Next** while on goes down the order, not the playlist's (`Dj::intercept_next`, `smartdj::next_from`).
5. The Queue tab's context heading reads "Smart DJ: <playlist>" instead of "Next from ...".

## Ending

- **Off** (click again): before the order took over it ends at once; after, the playlist resumes at the next track boundary with `PlayContext` at the track after the current one in the playlist's own order (`exit_offset`); shuffle is restored then, not before.
- **Over by itself** (`smartdj::session_over`): another context starts (before the take-over), a track outside the order plays (after), or nothing plays. Before the take-over, when the playlist moved on to another track meanwhile, the order is planned again from the playing track (`needs_replan`).

## Soloist

Row 87 refused Soloist because the engine's `PlayUris` for Soloist (a `pages:[{tracks}]` context) was unverified. It now tries (`Session.soloist`): the first hand-over of a session sets `Session.verify` (time, and the engine's `api_error` and error status as they were). On each tick until it is judged `smartdj::start_outcome(playing, sent, elapsed, engine_error)` says `Playing` (one of the sent uris plays: all is well, the check ends), `Failed` (the engine showed a new `api_error` or error status, or `VERIFY_MS` = 8 s passed with none of the sent uris playing) or `Waiting`. `Failed` shows the error toast "Smart DJ could not start on this player" and ends the session through the usual `finish`, which turns shuffle back on if it was on. While it waits, the "playing nothing ends the session" rule is held back (the old track ending leaves a moment with nothing playing). The check is for Soloist only; other engines behave as before. UNVERIFIED against a real Soloist: whether it accepts the list is exactly what this finds out. After a failed start nothing is resumed; the playlist's own context is not restarted.

## Known limits

- UNVERIFIED on the real engine: the `PlayUris` take-over and the exit's `PlayContext` offset (also for an album context), and Soloist accepting the list. The hand-over happens 1.5 s before the track ends (the player cannot be told "after this track"); `App::set_upcoming` over `set_queue_command` was not built.
- The glyph is the visualizer's bars as a stand-in; the icon set has no wand, and icons are not drawn here.
- Tracks Spotify has no analysis for are spread through the order, not dropped (`smart_order`).

## Offline

`SPOTAGUI_OFFLINE_DJ=analysing|on` shows those states; clicking the button toggles On/Off locally.

## Tests

`smartdj.rs` (chunking, when the next chunk is due, Next, session end, replan, plan, exit offset, button text, `a_first_hand_over_that_does_not_play_or_errors_ends_the_session`: the pure half of "start failed: the session ends"; the shuffle restore is `finish`, the same path as every other end, and has no test of its own because the `Dj` needs a live `App` and pump), `cache/features.rs` (round trip, merge, cap).
