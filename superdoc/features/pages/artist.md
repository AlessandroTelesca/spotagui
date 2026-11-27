# Artist page — header, Popular, discography shelves and related artists

An artist is a [collection page](collection.md) (`Kind::Artist`): the same hero, action row and [track table](track-table.md), with two differences. The table is titled "Popular" and shows the artist's top tracks 5 or 10 at a time, and shelves of cards follow under it: the discography grouped by type and "Fans also like". Everything that is the artist page's own is in `src/egui_ui/pages/artist.rs`; the rest is `pages/collection.rs`.

## How it works

- **Data.** `collections.rs:artist_view` builds the `CollectionView` from the engine's `App.artist` (`src/core/app/library.rs:Artist`): `tracks` = the top tracks, `albums` = the releases as cards, `related` = the related artists as cards, `saved` = the artist's id is in the followed set, `image_url`. `album_kinds` (`model.rs:CollectionView.album_kinds`) holds each release's `album_type` (`album`, `single`, `compilation`), parallel to `albums`: it is built from the same albums that survive `album_card` (one without an id has no card and no kind), so the two stay aligned (test `an_artist_the_engine_holds_publishes_its_albums_with_their_types_aligned`).
- **Header** (`collection.rs:hero`, `hero_ui`): the picture is a circle (`Hero.round`, set for the Artist kind), the kind label reads "Artist", and the counts line (`meta_line`) is "N releases · N similar artists · N top tracks", each part left out when its list is empty.
- **Play and Shuffle** are the collection page's (`play_all`): Play sends `Action::PlayContext { uri: "spotify:artist:<id>", offset: None }` (`CollectionView::context_uri`); Shuffle sends `Action::SetShuffle(true)` first. Test `an_artist_page_plays_its_artist_context_and_follow_toggles_with_the_saved_flag`.
- **Follow / Following pill** (`collection.rs:actions`, `save_command`): a text-only pill (no heart): "Follow" as an outline (`Look::Outline`), "Following" in the filled secondary style (`Look::Secondary`, as Shuffle) (tooltip "Following · click to unfollow" / "Follow"). It sends `Action::FollowArtist(id)` when not followed and `Action::UnfollowArtist(id)` when followed. Albums and shows have a round heart button instead.
- **Popular** (`pages/collection.rs:show`, `artist::popular_rows`, `can_expand`, `see_more`): the top-track table under a "Popular" heading, with no header row (no `#` / Title / Time, no sorting) and no filter field (Ctrl+F does nothing here), so it reads as a short list, not a playlist. It draws `POPULAR` = 5 rows, `POPULAR_MORE` = 10 after the "See more" link under the table (it reads "Show less" when open and is only there when more than 5 tracks exist, `can_expand`). (`popular_rows` still has a filtering branch, now unreachable from the page because the filter is hidden.) Playing a row queues the whole list: `table::play(view, all, at, reordered)` gets the full shown list, not the 5 or 10 drawn, so it sends `Action::PlayUris { uris: <every shown URI>, offset }` (an artist has no list context to continue in).
- **Shelves** (`artist::sections`, `shelves`): in order Albums, Singles and EPs, Compilations, Appears on (empty ones are not drawn), then "Fans also like" (the related artists, with their own line). Each shelf is sorted newest first by the release year its card line ends with (`year_of`, a stable sort: releases of one year keep the engine's order). A shelf shows one row of cards (`Grid::columns` of `Tile::Grid`); when it holds more, "Show all" / "Show less" sits at its right and the open shelves are remembered in `collection::State.shelves_open` (reset when the page changes). A release card's line is "YEAR · Album", "· Single" or "· Compilation" (`release_line`; a missing or unknown type reads as Album). Clicks come back as `Pick::Open` / `Pick::Play` through `home::push_pick`, as on Home.
- **Nothing to show.** An artist with no top tracks has no Popular heading, but its shelves still draw; "Nothing here yet." appears only when there are no top tracks, no releases and nobody related.
- **Appears on is a heuristic.** `shelves` puts a release in "Appears on" when its artist line (the card's line without the year) does not contain the page's artist name (case-insensitive) and both are non-empty. *Why:* the engine's `AlbumInfo` (`src/core/plugin_api.rs`) keeps only `album_type`, not Spotify's album group, so a release the artist is a guest on cannot be told apart by data; a feature credit that names the page's artist stays on its shelf, and a differently spelled name lands in "Appears on" (test `the_discography_is_grouped_by_type_and_each_shelf_is_newest_first`).
- **No followers, genres or monthly listeners.** *Why:* `Artist` in `src/core/app/library.rs` holds the id, name, picture, albums, related artists and top tracks and nothing else, and window code may not add engine data ([engine-seam-rules.md](../../architecture/engine-seam-rules.md)), so the page shows none of them.
- **Old snapshots.** `album_kinds` is `#[serde(default)]`, so a page snapshot saved before the shelves existed still loads (`PAGE_VERSION` stays 1) with an empty list; `shelves` then files every release as an album (tests `an_artist_snapshot_keeps_its_release_types_and_an_old_one_without_them_still_loads`, `an_artist_with_no_albums_has_no_shelves_and_an_old_snapshot_files_them_as_albums`).

## Using it

Open an artist from a card (Home, Library, a search hit, "Go to artist" in the [context menu](context-menu.md)). The page asks the engine with `Action::Open(OpenTarget::Artist { id, name })`. A row's actions are the table's; the cards of the shelves open the album or artist page.

## Offline demo

`demo.rs` has two artist pages: `artist_page` ("The Marlowe Set": 10 top tracks, 10 releases of every type with one guest release, 7 related artists, followed) and `artist_bare_page` ("Ines Calder": 3 top tracks, no releases, nobody related, not followed). Test `the_demo_artist_has_every_section_and_the_bare_one_has_none` ([offline-demo.md](../shell/offline-demo.md)).

## Invariants pinned by tests

`artist.rs` `tests`: `popular_shows_five_then_ten_and_everything_while_filtering`, `the_discography_is_grouped_by_type_and_each_shelf_is_newest_first`, `an_artist_with_no_albums_has_no_shelves_and_an_old_snapshot_files_them_as_albums`, `a_release_line_gives_the_year_and_what_it_is`. `collection.rs` `tests` and `collections.rs` `tests`: the ones named above.

## Known limits

- The engine holds one artist at a time; another artist's page shows only its saved snapshot until reopened ([collection.md](collection.md)).
- The year order compares the year text on the card's line; a release whose line has no trailing four-digit year sorts last in its shelf.

## Related links

- [Collection page](collection.md), [Track table](track-table.md), [Home](home.md) (the card widgets), [Context menu](context-menu.md)
- [Architecture overview](../../architecture/overview.md)
