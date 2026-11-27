# Library — five sections of cards, folders, filter and sort

The saved music of the user as a grid of cover cards: Playlists (with Spotify's folders), Albums, Artists, Podcasts, and a Liked songs card.

## How it works

- File: `src/egui_ui/pages/library.rs` (`show`, `visible`, `level`, `bar`, `new_playlist`, `filter_field`, `sort_select`, `liked`, `next_page`, `empty_text`). Cards come from `src/egui_ui/pages/card.rs` (see [Home](home.md)).
- Data: `Snapshot.library`, a `LibraryView` (`src/egui_ui/model.rs`): `playlists: Vec<Node>` (a tree: folders hold `children`), `albums`, `artists`, `podcasts` with `*_more` flags, `liked_total`, `editable` (URIs the user may add tracks to). Built by `catalogue::library_view` (`src/egui_ui/catalogue.rs`): the rootlist's folders when the engine has them, else a flat list in the engine sidebar's order; pinned playlists first either way. `catalogue::dress` then gives image-less playlist cards their remembered mosaic (see [playlist mosaics](../shell/playlist-mosaics.md)). Saved as page snapshot `PageKey::Library`.
- State (`library::State`, kept across frames): the section, filter text, sort, open-folder path (`folders`, URIs outermost first), `asked_at`, and the new-playlist name field.
- Sections: `Section::{Playlists, Albums, Artists, Podcasts, Liked}`. Switching clears the filter, the folder path, `asked_at` and the naming field.
- Folders: a folder card opens inside the page (path push); a "‹ Playlists · name" row pops one level. A path that no longer exists after a refresh falls back to the root (`level`). While a filter is typed, every playlist of every folder is searched and the folders themselves are skipped.
- Filter: lower-cased substring of the name or the quiet line (`sub`). Sort: `Sort::Library` (engine order, pinned first) or `Sort::Name` (case-insensitive; pinned stay first; stable). Neither applies to the Liked section.
- Layout: a `horizontal_wrapped` bar with the section switch (`prefs::segmented`), "New playlist" (Playlists only) and, at the right edge when at least `FILTER_SORT = 360` px remain on the row, the filter and sort; otherwise they get a row of their own below. *Why:* a frame cannot wrap inside a wrapping row (comment in `bar`). The grid is `Tile::Grid`, virtualised with `ScrollArea::show_rows` at a fixed row height, so thousands of cards only build what is visible.
- Paging: Albums, Artists and Podcasts send `Action::LoadMore(ListTarget::SavedAlbums | SavedArtists | SavedShows)` once per list length when the last rows scroll into view and the `*_more` flag is set (`next_page`).
- Liked: one wide card (`LIKED_URI = "spotify:collection:tracks"`, a stand-in that `Pick::page` maps to `Page::LikedSongs`) with a filled heart and `liked_line(total)`; its width is `min(available, 420)`.

## Using it

- Click a card: `Pick::Open` -> collection page. The hover play button on playlist, album, artist and podcast tiles sends `Pick::Play` -> `Action::PlayContext`. Folder tiles have no play button.
- "New playlist" opens a 180 px name field (focused at once); Enter or "Create" sends `Command::act(Action::CreatePlaylist { name, track_uris: [] })` through `pages::create_playlist` (trimmed; a blank name sends nothing); Escape or "Cancel" closes it. The new playlist shows once the engine reloads the lists.
- Ctrl+F focuses the filter (`State::focus_filter` in `pages/mod.rs` picks `library-filter` on this page).
- Opening Library sends `Command::Load(Load::Library)` at most once a minute; the engine then dispatches saved albums, followed artists and saved shows (`load` in `src/runtime/egui.rs`).

## States

- Empty text (`empty_text`): `Nothing named “x” in playlists.` for a filter miss, "Nothing in this folder." inside a folder, else "No <section> yet.".
- Cached: `view.stale.library` makes the strip's dot breathe; cards are drawn as usual.

## Invariants pinned by tests (`library.rs` `tests`)

`the_root_shows_playlists_and_folders_in_library_order`, `an_open_folder_shows_its_own_level`, `filtering_looks_through_every_folder_and_skips_the_folders_themselves`, `sorting_by_name_ignores_case_and_keeps_pinned_first`, `the_next_page_is_asked_once_per_length_and_only_near_the_end`, `the_empty_text_says_what_the_filter_missed_or_that_the_section_is_empty`. The builders are tested in `catalogue.rs` `tests`.

## Known limits

- The Liked card draws a hover play button (it is the shared `card::wide`), but `liked` reads only `out.open`, and a press on the button clears `open` in `card::wide` (`out.open &= !out.play`), so a click on the button does nothing: it neither plays nor opens the page. Play Liked from its own page.
- A filter only searches what is loaded; the paged lists load on scroll.

## Related links

- [Home](home.md), [Collection](collection.md), [Strip](strip.md)
- [Architecture overview](../../architecture/overview.md), [Page cache](../shell/page-cache.md)
