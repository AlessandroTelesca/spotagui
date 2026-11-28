# Smart DJ

A button left of the device selector (the big bar, `bar/dj.rs`; in the small layout's volume row too) that plays the playing **playlist** in a smooth order: tempo, key and loudness change gently (`core::smart_order::smart_order`, engine row 86). It never edits a playlist. Per session; nothing about it is saved except the features it fetched.

Code: pure rules `src/egui_ui/smartdj.rs`; the session on the engine thread `src/runtime/smart_dj.rs` (mounted from `runtime/egui.rs` with `#[path]`); cache `src/egui_ui/cache/features.rs`.

## Flow

1. **Click** sends `Call::SmartDj(true)`. Refused with a toast when the engine is Soloist ("Smart DJ is not available with this player"), when the playing context is not a playlist ("Smart DJ works on a playing playlist", albums are already ordered), or when the list has under two tracks. Shuffle is switched off (and remembered): shuffle would reshuffle every list the DJ sends.
2. **Reading** the playlist's uris (`read_uris`, the membership read's funnel call), then `App::request_track_features` and the toast "Smart DJ is analysing N tracks". **Analysing**: the button is lit and a thin progress line runs under it (`DjView::fraction`); the tooltip says "analysing X of N".
3. **Ordering** runs in `spawn_blocking` (`smartdj::plan`, starts at the playing track). The features are merged into `features.json` (`PageKey::Features`, JSON, newest 20 000, `features::merge`) and seeded into the engine at start (`App::seed_track_features`).
4. **On.** The playlist keeps playing; the order takes over at a track boundary. *Why not restart:* a `PlayUris` list that starts with the *next* track, sent when `LEAD_MS` (1.5 s) of the current track remain, leaves the current track untouched. `smartdj::step` decides: the next chunk is due when the next track is not inside the part already sent. A chunk is at most 100 uris (`CHUNK`, the `PlayUris` limit); near its last track the next one follows the same way. **Next** while on goes down the order, not the playlist's (`Dj::intercept_next`, `smartdj::next_from`).
5. The Queue tab's context heading reads "Smart DJ: <playlist>" instead of "Next from ...".

## Ending

- **Off** (click again): before the order took over it ends at once; after, the playlist resumes at the next track boundary with `PlayContext` at the track after the current one in the playlist's own order (`exit_offset`); shuffle is restored then, not before.
- **Over by itself** (`smartdj::session_over`): another context starts (before the take-over), a track outside the order plays (after), or nothing plays. Before the take-over, when the playlist moved on to another track meanwhile, the order is planned again from the playing track (`needs_replan`).

## Known limits

- UNVERIFIED on the real engine: the `PlayUris` take-over and the exit's `PlayContext` offset. Soloist is refused up front. The hand-over happens 1.5 s before the track ends (the player cannot be told "after this track"); `App::set_upcoming` over `set_queue_command` was not built.
- The glyph is the visualizer's bars as a stand-in; the icon set has no wand, and icons are not drawn here.
- Tracks Spotify has no analysis for are spread through the order, not dropped (`smart_order`).

## Offline

`SPOTAGUI_OFFLINE_DJ=analysing|on` shows those states; clicking the button toggles On/Off locally.

## Tests

`smartdj.rs` (chunking, when the next chunk is due, Next, session end, replan, plan, exit offset, button text), `cache/features.rs` (round trip, merge, cap).
