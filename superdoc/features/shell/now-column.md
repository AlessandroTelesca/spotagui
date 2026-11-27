# Now column — cover, title and the Queue / History lists

The left column of the normal layout (`src/egui_ui/now/`): the big cover of the playing item, its title block, and the Queue | History switch over a virtualised list. The small layout shows the cover and the lists too (see [small-layout.md](small-layout.md)).

## How it works

- **Files.** `now/mod.rs` (`show`, `queue_and_history`, `cover_edge`, `Tab`, `State`), `head.rs` (cover, party badge, title block), `tabs.rs` (the pill switch and Clear), `lists.rs` (the two lists and the row commands). Rows are `widgets::track_row` (see [widgets.md](widgets.md)).
- **Width.** `shell::left_width`: 280, or 250 at window width <= 1000 (`LEFT_WIDTH`, `LEFT_WIDTH_NARROW`). Frame: `style::side_frame` (16 either side, 18 above the cover).
- **Cover edge.** `cover_edge(window_height, column_width)` = `min(height - 310, column - 32)` but at least 160, rounded (310 is the bar 88 plus 222 of other chrome, the mock's `fitCover()`). A short window shrinks the cover before it squeezes the list. The cover is 18-point rounded with a drop shadow, fetched at `Size::Large`.
- **Title block** (`head::title`): 44 high; title 17 semibold over artists 13.5 secondary, both ellipsised, whole text as the tooltip; "Nothing playing" when there is no item. The cover and title are dimmed (0.7) while `stale.playback`; the list is dimmed while `stale.queue` / `stale.history` for the tab shown.
- **Party badge** (`head::party_badge`): "Party · N" at the cover's top left while `view.party.in_party()`; its dot pulses (3 s) only while playing; a click pushes `Cmd::Party` into `State.asked` for the shell.
- **Tabs** (`tabs::show`): a pill with 3-point inset, two 26-high tabs "Queue" (with the queued count when > 0) and "History". "Clear" appears at the right end only on the Queue tab with items and sends `Action::ClearQueue`. The `q` / `h` keys set the tab (`Cmd::ShowQueue`, `Cmd::ShowHistory`, run by the shell).

## Row behaviours (`lists.rs`)

| Gesture | Queue row | History row |
| --- | --- | --- |
| Click | `Action::PlayQueueItem { uri, position }` (`play_queue_item`) | `Action::PlayUris { uris: [uri], offset: None }` (`play_history_item`) |
| Trailing button | `Action::RemoveFromQueue { uri, position }` (`remove_queue_item`), a close icon, shown on hover (always shown in the small layout: `Trailing::RemoveShown`) | add to queue (`middle_click_command`), shown on hover |
| Middle click | none | `Action::QueueTrack(track)` when the row has a track, else `Action::AddToQueue(uri)` |
| Secondary click | the track context menu, `Place::Queue { position, removable: i < queue.native.len() }` | the same menu with `Place::History` |

A row without a URI sends nothing. *Why* only native rows are `removable` in the menu: "only what the app queued can be taken out (the engine's own queue is Spotify's)" (comment in `lists::queue`). Note the hover X on a queue row is not gated by that check and sends `RemoveFromQueue` for any row; what the engine does with a Spotify-side entry is its concern. The menu itself, and "Go to artist / album" (which asks the shell to open a page via `State.opens`), is described in [context-menu.md](../pages/context-menu.md).

- **Lists.** `lists::list` uses `ScrollArea::show_rows` with `ROW_HEIGHT` = 44, so 500 rows cost what the visible ones cost. The list box is 8 wider than the rows each side (the scrollbar lives in that gutter: a floating 6-point thumb, white at 20%, 35% under the pointer) and ends with 10 points of padding. Empty states: "Queue is empty." and "Nothing played yet." The History list is fed by the engine's local listen log, asked again every 60 s (`runtime/egui.rs:HISTORY_EVERY`).

## Tests that pin it

`now/mod.rs`: `cover_edge` in tall, short and very short windows and the 160 floor. `now/lists.rs`: queue click and remove name the position, a history click plays that one track, a secondary click opens the menu on every queue row. Row-level behaviour (middle click, URI-less rows) is tested in `widgets/row.rs`.

## Known limits

- The hover remove button of a queue row sends `RemoveFromQueue` for every row, while the context menu offers "Remove from queue" only for rows the app queued itself (`removable: i < queue.native.len()`): the two disagree for Spotify-side rows ([context-menu.md](../pages/context-menu.md)).
- The Queue count in the tab uses `QueueView::len()` (the native queue first, then Spotify's); History shows no count.
- Queue rows built from an episode (`QueueView::row`) have no cover and no `track`.

## Related

[player-bar.md](player-bar.md), [small-layout.md](small-layout.md), [widgets.md](widgets.md), [cover-cache.md](cover-cache.md), [../pages/README.md](../pages/README.md), [../../architecture/overview.md](../../architecture/overview.md)
