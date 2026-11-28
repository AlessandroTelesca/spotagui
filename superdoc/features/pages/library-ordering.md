# Library ordering by drag and drop

In the Library's Playlists section, the sort menu has "Custom order" (`library.rs:Sort::Custom`). Only in that mode can a playlist or folder card be dragged into a new place; in any other mode a drag shows the toast "Switch to Custom order to rearrange" (no filter active, Playlists section).

- **Custom order** is the engine's own list order: no pinned-first and no folders-first grouping (`arrange`), so what you see is what Spotify's rootlist holds. The left column's Playlists tab follows the page's sort, so it shows the same order.
- **Drag payload:** `library_order::Dragged { uri, name }`. *Why its own type:* egui keys the drag payload by type, so the track drag (`widgets::dnd::Tracks`, which drops onto playlists) and a card drag never answer each other's targets; `dnd::over` ignores a `Dragged`.
- **Drop target** (`library_order::spot`, pure): over a plain tile the left half is the gap before it and the right half the gap after it; over a folder the middle half is "into the folder" (a highlight ring) and the outer quarters are gaps (an accent insertion line next to the tile). `library_order::plan` turns that into `(before, into)` for `Call::MoveLibraryItem`: a gap names the card it lands before, the end of a level names the open folder (or the top level). A gap next to the card itself and a folder onto itself do nothing.
- **Engine:** `Call::MoveLibraryItem` runs `App::move_library_item` (UNVERIFIED on the wire; the list is fetched again afterwards). The window applies the move to its own library view at once (`edit::move_node`), so the card does not jump back while the engine works. `library_entry_uri` is not needed: the library view's cards already carry the playlist and folder URIs of the rootlist.
- Not built: scrolling the page while a drag rests near its edge; dragging inside the left column's rows. A folder opens no longer on dwell for a card drag (only a track drag does).

Tests: `library_order.rs` (spot zones, plan, no-ops), `edit.rs` (`move_node`), `library.rs` (custom order keeps the engine's order).
