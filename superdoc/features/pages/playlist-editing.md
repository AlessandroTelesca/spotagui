# Queue groups, play next, playlist editing and membership marks

How the window edits playlists and the queue (`src/egui_ui/link.rs:Call`, `edit.rs`, `cache/membership.rs`, `now/next.rs`) and what it asks of the engine.

## Calls and optimistic edits

- `Command::Call(Call)` carries what is not an `Action`: `QueueNext`, `MovePlaylistItems`, `AddTracksAt`, `RenamePlaylist`, `RemoveFromPlaylist`. The engine side is `link.rs:run_call` (the `App` methods `queue_next`, `move_playlist_items`, `add_tracks_to_playlist_at`, `rename_playlist`; one `[playlist]` debug line per call with the id cut to 8 characters) and, for the removal, an async request in `runtime/egui.rs` (`remove_uris`, `DELETE playlists/{id}/items` by uri, so no position is needed).
- `edit.rs:optimistic` applies the visible part at once (rows moved, inserted or removed, new title in Library, rail and page); the engine's reload replaces it. The offline echo uses the same function. A rename that is answered by an error toast within 15 s is reverted (`Window::settle_renames`).
- `Command::Notice` raises a window-side toast, optionally with an action label (`toast.rs:Notice`).
- *Wire format unverified:* the move and insert-at requests (`infra/spotify/playlists.rs:move_target`) were not checked against Spotify.

## Queue tab

- Two groups: "Next in queue" (the app's own queue plus Spotify entries whose provider is `queue`; `QueueView::manual`) and, under a hairline, "Next from <context>" (or "Next up"). The engine reports `manual_count` from `infra/spotify/player.rs:queue`, stored by `get_queue` (`App::queue_manual_count`).
- The runtime asks for the queue at start, on a track change, after queue edits and when the Queue tab comes into view (`Load::Queue`, `App::refresh_up_next`; `up_next_always` keeps the driver's follow-up on without the terminal's panel). Never in a loop.
- Empty text "Upcoming tracks are not available from this player." when a fetch succeeded (`QueueView::loaded`) with nothing while a context plays.

## Faster track switch

- `now/next.rs`: with at most 10 s left, the expected next track's cover is fetched once per track (`AHEAD_MS`, `due`).
- `publish.rs:show_known`: when Soloist reports a different item uri (`App::soloist_reported_uri`) the playback view shows the known track (title, artists, cover from queue or pages) before the engine's poll; Soloist events bump the Playback display revision.

## Play next

Ctrl+middle click on a row (all selected rows in order) and "Play next" in the song menu send `Call::QueueNext` (`App::queue_next`, the front of the app's own queue). *Front* means the front of the app's own queue only: under librespot the app's queue plays before Spotify's own context queue, but Spotify's already queued entries are not reordered; Soloist refuses queue edits with its own message. The engine's status message reaches the toast.

## Own playlist table

For an editable playlist in its own order with no filter (`pages/collection.rs`, `reorder` prop): dragging its rows shows an accent insertion line (`table.rs:drag_line`, edge scroll) and the drop moves them (`move_calls`: a contiguous block is one call with a guard uri; scattered rows are single moves, stopping at the first error). Rows from elsewhere insert at the line (`AddTracksAt`, split at 100). Tracks the playlist already holds are skipped with an "Already in <playlist>" toast and an "Add anyway" action; with a sort or filter a hint toast explains. Rename: click the title of an own playlist or "Rename" in its "..." menu opens `name_dialog.rs`.

## Membership marks

`cache/membership.rs:Membership` (shared through `Shared::membership`, saved as the `membership` page): per own playlist the set of track uri hashes, at most 2000 playlists. Filled from a playlist page open whole, from the window's own adds and removals, and by a paced reader in `runtime/egui.rs` (one playlist a second, session budget, idle only; those the picker lists first through `Membership::want`; `GET playlists/{id}/items?uris_only=1` answers the bare uris, `infra/spotify/playlists.rs:playlist_uris`). In "Add to playlist" a full check mark means every selected track is in it (click removes, `Act::RemoveFrom`), a dim one some (click adds the rest, `Act::AddNew`); Ctrl+click keeps the menu open for either. The collection page's own row picker (`pages/collection.rs:picker`) draws the same rows through `menu::playlist_row` and applies the same click and Ctrl rules (`menu::run`, `keeps_open`). Dropping tracks onto a playlist card or row (Library, Playlists tab) checks the record too (`dnd::add_checked`): tracks already in the target are skipped with the "Already in <playlist>" / "N already there" toast and "Add anyway"; an unknown playlist adds as before. *Not done:* the record is not marked stale by playlist revision, the menu's add to a playlist that holds the track shows no "Already in" toast (the mark says it), no Undo toast.
