# Track info

The "Track info" entry of a track's context menu opens a dialog with everything Spotify says about the track. Code: `src/egui_ui/pages/track_info.rs`; engine side `App::request_track_details`, `track_details`, `track_info_revision` (`src/core/app/track_info.rs`, `src/core/track_details.rs`).

## How it works

- **Asking.** The menu row (`menu::Entry::TrackInfo`, `Act::Info`) only *asks*: `run` puts a `track_info::Request { uri, title, artists, image_url }` into `Outcome.info`, `menu/draw.rs:show` hands it to `track_info::ask` (egui memory), and the one `track_info::Dialog` in `shell.rs` (`State::track_info`, next to the playlist dialogs) picks it up. *Why a request in memory:* the menu is drawn deep in lists that return only commands, the dialog must draw over the whole window once per frame; same pattern as [playlist-management](playlist-management.md). Listed for every Spotify track (table rows, queue and history rows, the playing track's cover and title menu); never for an episode or a group of rows.
- **The engine round trip.** The dialog's first frame sends `Call::TrackDetails { uri }`; `link::run_call` calls `App::request_track_details` and `runtime/egui.rs` tells the Publisher (`Publisher::watch_details`) to publish that track. `Publisher::publish_info` builds `Snapshot.info: InfoView { details, analysis, added_for, added }` only when its key moves (`track_info_revision`, number of watched tracks, the open playlist, its row count), so an idle tick builds nothing. The engine keeps 32 tracks' details; the window publishes the last 8 it asked for.
- **Loading.** The dialog draws at once from what the menu knew (cover, title, artists) and fills as `metadata_status` and `audio_status` change. A block with nothing yet says "Loading…"; one that settled with nothing (Spotify has no analysis, the request failed) says "Not available" once; a block that has rows but more may come shows "Loading more…".
- **Layout.** Top: cover, title, version title, artists (links to the artist page when the credit has a uri). Then three groups, built by pure functions: `release_block` (Album as a link, Type, Track "3 of 12", Disc only above 1, Released, Label, Rights lines with © / ℗, ISRC (click copies, flashes "Copied"), Language, Explicit, Ratings, Popularity as a small bar and the number), `audio_block` (Duration, Tempo rounded to BPM, Key as a name with the Camelot code, e.g. "A minor · 8A", Time signature, Loudness in dB, Energy / Valence / Danceability only when present, Formats, Lyrics) and `credits_block` (artists whose role the engine names). Rows whose value is absent are omitted, never "unknown".
- **No writer or producer rows.** Spotify's roles are main, featured, remixer, actor, composer, conductor, orchestra; the engine has no writer or producer credits, so none is ever shown. Canvas videos, artist biography and monthly listeners are not part of it.
- **Closing.** Escape, a click outside (egui `Modal::should_close`), or choosing an artist or album, which also opens that page (`Pick::page`, same as the left column's Go to artist). While open, Escape does not also leave the page (`State::run`, `Cmd::Escape`).
- **Offline.** `offline::echo_call` answers `Call::TrackDetails` with `demo::details` (invented: release, rights, formats, analysis), so the dialog can be looked at without an engine.

## Tests

`track_info.rs`: key names and Camelot codes, release date precision, clock and format names, the release block's rows and omissions, disc number, the loading / not-available states, the audio block's rounding and optional mood rows, credits without invented writers. `menu/tests.rs`: `track_info_is_listed_for_a_spotify_track_only_and_asks_for_that_track`.

## Known limits

- UNVERIFIED on the real engine: every field depends on Spotify's extended metadata and audio-analysis answers (`src/infra/spotify/details.rs`); the audio numbers come from per-track `audio-analysis` only, so energy, valence and danceability are usually absent.
- The icon of the entry is the existing help glyph (`Icon::Help`); no dedicated "info" glyph exists.

## Related

[context-menu.md](context-menu.md), [playlist-management.md](playlist-management.md), [../../architecture/engine-seam-rules.md](../../architecture/engine-seam-rules.md)
