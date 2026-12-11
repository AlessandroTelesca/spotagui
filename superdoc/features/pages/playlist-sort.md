# Playlist and Liked Songs sort — recently added, least recently added

A sort menu on a playlist page and on the Liked Songs page, in the action row after the "More" button and before the filter: "Custom order", "Recently added", "Least recently added". The header cells of the [track table](track-table.md) still sort by any column; the menu is the short way to the two orders Spotify's own sort menu has for dates.

## How it works

- Files: `src/egui_ui/pages/collection.rs` (`sort_menu`, `play_sorted`, `next_page`'s `all` flag), `src/egui_ui/pages/table.rs` (`has_date_menu`, `menu_options`, `menu_sort`, `menu_value`, `sort_needs_all_rows`, `order`). The menu is `widgets::prefs::select`, the pill the Library's sort uses. It sets `collection::State.sort`, the same `Sort` a header click sets, so the menu and the header always agree.
- Playlist: "Custom order" is `Sort::default()` (the engine's order, and the only one in which rows can be dragged); "Recently added" is the Added column descending, "Least recently added" the Added column ascending. The dates are the engine's per-row added-on stamps ([track-info.md](track-info.md), `table::added_dates`), so they sort by real date, not by position. Rows with no date (a Spotify-made playlist, a very old item) stay last in both directions (`order`); rows with the same stamp keep their playlist order oldest first and reverse it newest first.
- Liked Songs: the rows carry no dates, but the engine lists them newest saved first. So "Recently added" is `Sort::default()` and "Least recently added" is the `#` column descending (the list reversed). There is no "Custom order" entry (there is no custom order).
- Albums, shows and artists have no menu (`has_date_menu`).
- While the table is sorted by a header column the menu has no entry for, its first entry says so ("Sorted by Title, ascending"); choosing one of the three leaves it.
- State is the page's `State.sort`: it starts over on another page and is not remembered between launches. *Why:* Spotify remembers a sort per playlist, and the window has no per-playlist store; a global setting would apply "Least recently added" to every playlist opened afterwards, which is worse than starting from the custom order. A per-playlist map in `settings.yml` is the obvious follow-up.

## The whole list, not the loaded pages

A sort of the loaded rows only would put the unloaded tail in the wrong place (the newest rows of a long playlist are at its end). `table::sort_needs_all_rows` is true for a playlist or Liked list with any sort but the engine's order; then `next_page(.., all = true)` asks the engine for the next page (`Action::LoadMore`) at every row count, wherever the table is scrolled, until `has_more` is false (the normal infinite-scroll rule needs the table scrolled to its end; the engine path is the same `LoadMore`). The row order is rebuilt as pages and dates arrive (`Shown::rows`, `publish_info`), and a note beside the menu counts "Loading every track to sort: N of M". This also lifts the old limit that header sorts only saw loaded rows, for these two page kinds. *Why not the engine's `FetchAllPlaylistTracksAndSort`:* it drops each row's playlist position, which the dates are keyed by, its `DateAdded` sort is a no-op on tracks (`core/sort.rs:Sorter::sort_tracks`), and it replaces the engine's table, which the page's remove, reorder and position logic read.

## Playing from a sorted list

A double click, Enter or the hover play slot on a row of a sorted (or filtered) list plays the shown URIs from that row (`table::play`, `Action::PlayUris`), so next and previous follow the displayed order. The Play button does the same from the first shown row while the sort is not the engine's order (`collection::play_sorted`); Shuffle still shuffles the context. Untouched lists keep playing inside their context.

## Tests

`table.rs`: `sorting_by_added_puts_the_oldest_first_and_rows_without_a_date_last_in_either_direction`, `rows_added_at_the_same_moment_keep_their_playlist_order_oldest_first_and_reverse_it_newest_first`, `the_sort_menu_maps_each_entry_to_a_sort_and_back`, `the_sort_menu_names_a_header_sort_it_has_no_entry_for_and_liked_has_no_custom_order`, `only_a_sorted_playlist_or_liked_list_needs_every_row_loaded`. `collection.rs`: `a_sort_asks_for_every_page_wherever_the_table_is_scrolled`, `play_follows_the_sorted_order_only_when_the_rows_shown_belong_to_the_view_and_sort`.

## Known limits

- Not remembered between launches or per playlist (see above).
- The Play button after a sort, and a row's play, hand the engine every shown URI of a long list in one `PlayUris`; how many Spotify takes at once is the engine's (unchanged) behaviour for sorted lists.
- Spotify-made playlists may carry no dates; "Recently added" then leaves them in their own order.
- Not verified against a live account: the headless window has no playlist with dates to show.
