# Now column — cover, title and the Queue / History lists

The left column of the normal layout (`src/egui_ui/now/`): the big cover of the playing item, its title block, a "Playing from" line, and the Playlists | Queue | History switch over a virtualised list. The small layout shows the cover and the lists too (see [small-layout.md](small-layout.md)).

## How it works

- **Files.** `now/mod.rs` (`show`, `queue_and_history`, `cover_edge`, `Tab`, `State`), `head.rs` (cover, party badge, title block, "Playing from" line), `playing.rs` (what the playing track's cover and title do, shared with the bar), `tabs.rs` (the pill switch and Clear), `lists.rs` (Queue and History and the row commands), `rail.rs` (the Playlists tab). Rows are `widgets::track_row` (see [widgets.md](widgets.md)).
- **Width.** `shell::left_width`: 280, or 250 at window width <= 1000 (`LEFT_WIDTH`, `LEFT_WIDTH_NARROW`). Frame: `style::side_frame` (16 either side, 18 above the cover).
- **Cover edge.** `cover_edge(window_height, column_width)` = `min(height - 310, column - 32)` but at least 160, rounded (310 is the bar 88 plus 222 of other chrome, the mock's `fitCover()`). A short window shrinks the cover before it squeezes the list. The cover is 18-point rounded with a drop shadow, fetched at `Size::Large`.
- **Title block** (`head::title`): 44 high; title 17 semibold over artists 13.5 secondary, both ellipsised, whole text as the tooltip; "Nothing playing" when there is no item. The cover and title are dimmed (0.7) while `stale.playback`; the list is dimmed while `stale.queue` / `stale.history` for the tab shown.
- **Party badge** (`head::party_badge`): "Party · N" at the cover's top left while `view.party.in_party()`; its dot pulses (3 s) only while playing; a click pushes `Cmd::Party` into `State.asked` for the shell.
- **The playing track's spots** (`playing::spot`, used by the big cover, the title block, the bar's cover and title, and the small layout's player): a left click opens the track's album page (`Pick::page` of an album `Card`; an EP or a single is an album page too), with a pointing hand and an underlined title as the link feedback; a right click opens the song menu of the playing track (`Place::Playing`: the same entries as a table row minus the list ones: Add to playlist, Like, Add to queue, Go to artist / album, Show cover, Share); a drag carries the track ([dnd](widgets.md)). Nothing happens while nothing plays; a remembered stale track still gets the menu. *Why the lookup:* the engine's playback view has no album or artist ids, so `playing::track` finds the full `TrackInfo` by URI in the queue (its `currently_playing` first), the history and the loaded pages, preferring a copy with an album id; without one the track comes from the playback view alone (no album link, no artist entries, but like, queue and share work). The artist names stay plain text (they were never links). The small layout's now-playing strip keeps its tap = back to the player, so there the cover does not open the album; its right click still opens the song menu.
- **Links and text.** Title and artists are laid out by `now/words.rs`: only the painted words are clickable (title opens the album, each artist their page), never the empty space beside them; labels are not selectable (`style.rs`), so clicks are never swallowed. The window looks the track's album and artist ids up itself (`runtime/egui.rs:track_credits`, `Publisher.credits`) because the engine snapshot has names only. On a track change the texts are deleted and typed at 10 ms a character (`now/typing.rs`, shared by the bar and fullscreen) and the cover is revealed by a growing circle (`widgets/cover.rs:cover_swapping`). Double-click a row in the Playlists tab plays it.
- **"Playing from"** (`head::playing_from`, `playing::playing_from`): one muted 12.5-point line under the title block, ellipsised, a link to the context's page. The name comes from the library by URI (playlist, album, artist, show cards), else from the engine's published `context_label`, for an artist from the credit of the playing track with that id; Liked Songs is the `...:collection` context. Nothing when there is no context or no name. `PlaybackView.context_uri` carries the URI. There is no collection menu for cards beyond the image menu, so the line has no right-click menu.
- **Tabs** (`tabs::show`): a pill with 3-point inset, three 26-high tabs "Playlists", "Queue" (with the queued count when > 0) and "History"; the small layout has no Playlists tab (its Content screen has the Library). The tab padding shrinks (`tab_pad`, 13 down to 6) so the three still fit the narrowest column. "Clear" appears only on the Queue tab with items and sends `Action::ClearQueue`: at the right end of the pill row when `clear_fits`, else on a line of its own under it (three tabs leave no room beside the pill). The `q` / `h` keys set the tab (`Cmd::ShowQueue`, `Cmd::ShowHistory`, run by the shell); the default is still Queue and the choice lives only while the window runs (there is no key for Playlists).
- **Playlists tab** (`rail.rs`): Liked Songs first, then the library tree in the Library page's own order (`pages::arrange` with `library::State::order()`: the page's sort and "Folders first"), 44-high rows with a 34-point cover (the mosaic where the library has one) and the name and count; a folder row (folder tile, chevron) opens and closes in place (`State.folders`, kept while the window runs; nested folders indent 14), a click on a playlist opens its page, the playing playlist (or Liked Songs) is in the accent colour. Each editable playlist row is a drop target for dragged tracks (see [widgets](widgets.md), `widgets/dnd.rs`) and a collapsed folder opens after a drag rests on it 0.7 s. Virtualised like the others. Tests: `rail.rs` (rows of a nested library, closed and open folders, the engine's order, the playing marks), `tabs.rs` (`tab_pad`, `clear_fits`).

## Row behaviours (`lists.rs`)

| Gesture | Queue row | History row |
| --- | --- | --- |
| Click (double click; one tap in the small layout) | `Action::PlayQueueItem { uri, position }` (`play_queue_item`); a plain click only selects, see [selection](selection.md) | `Action::PlayUris { uris: [uri], offset: None }` (`play_history_item`) |
| Trailing button | `Action::RemoveFromQueue { uri, position }` (`remove_queue_item`), a close icon, shown on hover (always shown in the small layout: `Trailing::RemoveShown`), only on a row the app queued itself; the other rows keep the empty slot (`Trailing::Blank`, `queue_trailing`) so nothing shifts | add to queue (`middle_click_command`), shown on hover |
| Middle click | none | `Action::QueueTrack(track)` when the row has a track, else `Action::AddToQueue(uri)`; with Ctrl: `Call::QueueNext` (`play_next_command`, the front of the app's own queue) |
| Secondary click | the track context menu, `Place::Queue { position, removable: i < queue.native.len() }` | the same menu with `Place::History` |

A row without a URI sends nothing. *Why* only native rows are `removable` in the menu: "only what the app queued can be taken out (the engine's own queue is Spotify's)" (comment in `lists::queue`). The hover X follows the same check, so the button and the menu agree. The menu itself, and "Go to artist / album" (which asks the shell to open a page via `State.opens`), is described in [context-menu.md](../pages/context-menu.md).

- **Lists.** `lists::list` uses `ScrollArea::show_rows` with `ROW_HEIGHT` = 44, so 500 rows cost what the visible ones cost. The list box is 8 wider than the rows each side (the scrollbar lives in that gutter: a floating 6-point thumb, white at 20%, 35% under the pointer) and ends with 10 points of padding. Empty states: "Queue is empty." and "Nothing played yet." The History list is fed by the engine's local listen log, asked again every 60 s (`runtime/egui.rs:HISTORY_EVERY`).

## Tests that pin it

`now/mod.rs`: `cover_edge` in tall, short and very short windows and the 160 floor. `now/playing.rs`: the album from the history, a copy with an album id wins, the menu entries, the "Playing from" text for each context kind, the dragged payload. `now/lists.rs`: queue click and remove name the position, a click selects and Ctrl / Shift extend (no play), a queue drag carries rows with their origin and a drop sends moves, `move_commands`, a history click plays that one track, a secondary click opens the menu on every queue row, `only_a_row_the_app_queued_offers_the_remove_button_and_the_others_keep_its_slot`. Row-level behaviour (middle click, URI-less rows) is tested in `widgets/row.rs`.

## Queue groups

The Queue list has two groups (`lists::queue`, `Slot`): "Next in queue" (rows queued by hand: the app's own queue, then Spotify's entries queued by hand; `QueueView::manual`, `context_start`) and, under a hairline separator, "Next from <context>" (or "Next up") with the context's own upcoming tracks. Each heading takes a row-high slot (`lists.rs:heading`). The engine side and "Play next" are in [playlist-editing](../pages/playlist-editing.md).

## Known limits

- The Queue count in the tab uses `QueueView::len()` (the native queue first, then Spotify's); History shows no count.
- Queue rows built from an episode (`QueueView::row`) have no cover and no `track`.

## Related

[player-bar.md](player-bar.md), [small-layout.md](small-layout.md), [widgets.md](widgets.md), [cover-cache.md](cover-cache.md), [../pages/README.md](../pages/README.md), [../../architecture/overview.md](../../architecture/overview.md)

## The remembered "last played" state at start

On a fresh start the engine has no track to publish: Spotify's player state for a paused, idle device is empty, and Soloist (the engine behind Play when `playback_engine: soloist`) restores its own state inside its process and reports it only as a URI over its socket, with no title or cover; the engine's `current_playback_context` stays `None` until the first Play is answered. So the left column and the bar would read "Nothing playing", while Space resumes the right song (`App::toggle_playback` falls to `dispatch_spotify_fallback(StartPlayback(None, None, None))`, which under Soloist sends `Activate` and `Play`).

spotagui therefore shows what it remembers. The last published track, with its cover URL, duration, context name and playhead, is already saved in the page cache as `PageKey::Playback`, and `publish::restore` puts it into the snapshot paused and stale before the window opens. `Publisher::publish_views` keeps it there while the engine reports nothing:

- An engine playback view with no item, while the snapshot still holds a stale remembered item, is published as `remembered(...)`: the engine's own volume, device, shuffle and repeat, with the remembered item (never playing), context cover and context name. `stale.playback` stays true (cover, title and bar at 0.7 opacity) and `publish_position` leaves the remembered playhead alone.
- The first engine view that carries an item replaces it and clears the mark, so real playback always wins and a remembered track is never shown as playing.
- Saving is guarded the same way: `store_playback` and `finish` write only a view that has an item, so an idle engine no longer overwrites the saved track (before this, the first publish of every start saved "nothing" over it).
- The queue and the history are kept the same way while playback is still waiting (queue) or the engine has not loaded the list (history): an empty engine list never replaces a non-empty stale one.
- Play and Space send exactly what they sent before: the bar's button reads `is_playing`, which is false.

The track is only as old as the last clean quit or track change: the playhead is saved on each playback view change and again in `Publisher::finish`. With no saved file (a first run, or a file that is damaged: `Pages::load` removes it), the column reads "Nothing playing" as before.

Tests (`publish.rs`): `an_idle_engine_keeps_the_remembered_track_paused_and_does_not_overwrite_the_saved_one`, `real_playback_replaces_the_remembered_track_and_clears_the_stale_marks`, `nothing_remembered_and_nothing_playing_shows_nothing_playing`, `a_damaged_remembered_file_is_ignored`.

Queue and History rows take the shared multi-selection (click selects, double click plays, Ctrl/Shift extend, Ctrl+A, Escape; the small layout keeps one tap = play and has none) and the group menu; the app's own queue rows can be dragged to a new place (insertion line, edge scroll). Full description: [selection](selection.md).
