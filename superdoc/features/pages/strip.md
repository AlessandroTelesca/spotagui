# Strip — back/forward, search box, help and gear, tabs, sync dot

The top of the content area: two rows above every page. It knows nothing about the pages; it returns `Go` values and `pages::show` acts on them.

## How it works

- File: `src/egui_ui/pages/strip.rs` (`show`, `Go`, `Props`, `State`, `tab_pad`, `tab_button`, `sync`, `sync_text`, `omni_width`). It is drawn by `pages::show` in `src/egui_ui/pages/mod.rs` inside a 20 px side margin; the same function reads the mouse's back and forward buttons (`PointerButton::Extra1/Extra2`).
- Row 1: Back and Forward (34 px icon buttons, `Tone::Disabled` and silent when the history cannot move), the [omnibox](omnibox.md), and, right to left, the gear ("Preferences", `Go::Run(Cmd::Preferences)`) and the `?` ("Keyboard shortcuts (?)", `Go::Run(Cmd::Cheat)`). The box is `omni_width(available, right_group())`: the free width shared with an equal spacer, clamped to 300..460. Under `NARROW = 440` px of available width the box moves to a row of its own below the buttons.
- Row 2: the five tabs (`nav::Tab::ALL`: Home, Library, Lyrics, Visualizer, Party; `Tab::page()` maps each to a `Page`) and, right aligned, the sync dot with its words. The lit tab is `History::tab()` in `nav.rs`: a collection page (playlist, album, artist, show, liked songs) lights Library however it was reached; the others light themselves.
- Tab padding: `tab_pad(available, words)` is the mock's 12 px each side, shrunk (to at least 4) so the five tabs, the 2 px gaps and the sync dot's room (`SYNC_MIN = 19`) fit in the row. *Why:* the code comment in `show` says the tabs shrink "rather than push the row (and with it the whole page) wider than the window".
- Sync dot (`sync`): the highlight colour when up to date, a dim white breathing for `BREATH_FOR = 10` s while a page on screen is stale or refreshing, then still. *Why:* a refresh the engine never answers must not keep the window awake (comment on `BREATH_FOR`). The words (`sync_text`) are "Up to date", "Refreshing…", or "Offline" (stale, engine running, no Spotify session); they are dropped (the dot stays, the tooltip keeps them) when they would leave less than `SYNC_GAP = 16` px to the last tab.
- `busy` comes from `pages/mod.rs` `is_busy`: Home/Library by `view.stale.*`, a collection page until the engine's content for its key is Live, Lyrics/Visualizer/Party never.

## Using it

- Back / Forward: `Go::Back` / `Go::Forward` -> `State::back` / `forward`, each re-running `arrive` (restore snapshot, ask the engine, refresh Home/Library at most once a minute).
- A tab click opens its page (`Go::Tab`); the omnibox returns `Go::Open(page)` (also the [search page](search.md)), `Go::Command(..)`, `Go::Run(Cmd)` or `Go::Track(uri)` (a pasted track link: `pages/mod.rs` asks the engine for the track's details and opens its album); the last is queued in `pages::State.asked` and drained by the shell with `take_asked`.
- A tab whose `page()` is `None` would be dimmed with the tooltip "Comes in a later step"; today all five tabs have pages, so this path is unused.

## Invariants pinned by tests (`strip.rs` `tests`)

`the_tabs_shrink_their_padding_to_fit_a_narrow_row_and_keep_the_mocks_12_when_wide`, `the_box_shares_the_free_width_with_an_equal_spacer_and_stays_between_300_and_460`, `the_sync_words_follow_whether_the_page_is_stale_and_the_engine_can_refresh_it`, `a_disabled_back_button_does_not_answer_a_click`, `an_enabled_back_button_answers_a_click`.

Loading: the engine's "Loading ..." status shows as the sync pill (`sync_text`), never as a line at the page top; pages show placeholder rows meanwhile. Notices and errors are a toast above the bar (`toast.rs`). Mouse Back inside a Library folder goes up one level (folders are history steps, `nav.rs`).

## Tab clicks (`nav.rs:Tab::click`)

A tab click from another page opens the tab's page; Library or Home clicked from a page reached
through them returns to their root as a history step; clicked on the root it scrolls to the top
(no history step). Why: the tab is a way back, not only a way to a page.

## Known limits

- The history keeps at most 100 pages (`nav.rs` `LIMIT`).
- In the small layout this top strip is drawn on the Content screen only, never on the Player screen. The bottom now-playing strip of that layout (`bar/small.rs:strip`) is a different thing: see [small-layout](../shell/small-layout.md).

## Related links

- [Omnibox](omnibox.md), [Home](home.md), [Library](library.md), [Collection](collection.md)
- [Preferences](../shell/preferences.md), [Small layout](../shell/small-layout.md), [Keys](../shell/keys.md), [Architecture overview](../../architecture/overview.md)
