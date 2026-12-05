# Omnibox — search and command mode in one box

A pill in the strip (`/` or Ctrl+K focuses it). Typing shows what the library already holds at once and, after a pause, what Spotify finds; a leading `>` switches to a command list.

## How it works

- File: `src/egui_ui/pages/omni.rs` (`State`, `show`, `build_with`, `local`, `remote`, `commands`, `COMMANDS`, `activate`, `debounce`, `take_keys`, `dropdown`, `footer`). It is drawn by `strip::show` (see [strip](strip.md)); the strip passes its width (`strip::omni_width`).
- Data, all from the published snapshot (no network on the UI thread):
  - Library hits (`local`): cards of `Snapshot.library` (albums, artists, playlists with folders flattened, podcasts; 2 per group) and tracks (up to 4) found in the history, the engine's live collection slots and the restored page snapshots (`Snapshot.history`, `.collections`, `.cached`). Every word of the query must be a substring, any case.
  - Spotify hits (`remote`): the published `SearchView` (`Snapshot.search`), only when its `query` equals the box's current query, so a slow answer for an older query is never shown under a newer one. 3 tracks and 2 each of albums, artists, playlists, shows. Hits the library already shows are not listed again (`Item::same_as`).
  - Link mode: when the whole text is a Spotify link (`spotify_link::parse`, see below) the dropdown is one row "Open <kind>" (`Mode::Link`, `link_item`), with no library hits, no Spotify section and no search sent (`query_of` returns `None` for a link).
  - Command mode: `COMMANDS` filtered by every word of what follows `>`; hosting or joining a party is offered only outside a party and leaving only inside one (`view.party.is_idle()`; while it connects, leaving is the way to cancel).
- Sending the search: `debounce(query, sent, answered, quiet)` waits `DELAY = 0.32` s after the last keystroke, then `Go::Command(Command::act(Action::Search(query)))` once per query. If no answer arrives within `ANSWER_WAIT = 8` s the dropdown says "No more results on Spotify." and does not resend (`Remote::Silent`).
- Caching: the built lines are held in `State.built` under a `BuiltKey` (text, silent flag, and the addresses of the six snapshot `Arc`s it read), so a frame rebuilds only when the text or the data changed.
- The last row of a search with something typed is "Show all results for “query”" (`all_item`, `What::All`, `Built.has_all`), drawn under the Spotify section. It opens the [search page](search.md).
- Result kinds (`Group`): Tracks, Albums, Artists, Playlists, Podcasts, or `None` for commands. A command row shows its icon on a raised tile; a result row its cover (artists round).

## Using it

| Key / action | Result (`activate`) |
| --- | --- |
| Up / Down | move the selection (stops at both ends); hovering with the pointer moves it too |
| Enter or click | track: plays inside its album (`PlayTrackInContext`, album context) when it has an album id and is a Spotify track, else `PlayUris`; collection: `Action::PlayContext` of its URI; command: runs it (`Go::Run(Cmd)`); the box clears and closes |
| Shift+Enter, Shift+click, middle click | track: `Action::QueueTrack`; the box stays open. Does nothing for a collection |
| Alt+Enter (`How::PlayNext`) | track: `Call::QueueNext` (plays right after the current one, in front of the own queue); the box stays open. Does nothing for a collection or a link |
| Tab | opens the track's album page, or the collection's page (`Go::Open`) |
| Ctrl+Enter | opens the search page of the typed query (`How::All`, `Go::Open(Page::Search)`), whatever row is selected; in command or link mode it is Enter |
| Enter on the "Show all results" row, or a click on it | the same |
| Enter on the "Open <kind>" row of a pasted link | `link_go`: playlist, album, artist and show open their page (the page shows its title and cover when the engine answers; a playlist is addressed by its URI, the others by id); a track opens its album's page (`Go::Track`); an episode plays (`PlayUris`); the box clears and closes |
| Escape | clears the text and gives up the focus |
| Secondary click on a track | the [context menu](context-menu.md) with `Place::Search` |

- The box takes the arrow, Enter, Tab and Escape keys itself (`take_keys`, `consume_key`) while focused, so the text field does not also read them. Shift+Tab goes nowhere: the box keeps the focus.
- A press inside the dropdown keeps the box focused (`holding`), as the mock's mousedown handler does. A row menu being open keeps the dropdown open (`Popup::is_any_open`).
- The command list (`COMMANDS`): transport (play/pause, next, previous, shuffle, repeat, volume, like, clear queue), navigation (Home, Library, Liked Songs, Lyrics, Visualizer, Party, back, forward), visualizer style, cycle glow style (`Cmd::GlowStyle`), fullscreen, the four colour modes, party host/join/leave, preferences and the shortcut sheet. Each maps to a `keys::Cmd`; the shell runs it. Test `every_command_has_a_name_a_line_under_it_and_runs_something_real` keeps the table honest. The doc comment above `COMMANDS` still says preferences have no target; that is stale, "Open preferences" is in the list.

## Layout rules

- The box is 40 px high; its width is `clamp((free - right group - 2 * gap) / 2, 300, 460)`. Under a 440 px strip it takes a row of its own under the buttons (`strip.rs` `NARROW`).
- The dropdown is the box's width plus 60 px (`PANEL_EXTRA`), at most 520 px high and 70% of the screen, constrained to the window; rows are 46 px with a 34 px thumb.
- Footer hints: "Enter play · Shift+Enter add to queue · Alt+Enter play next · Tab open · Ctrl+Enter all results · Esc close" in search mode, "Enter run · Esc close" for commands, "Enter open · Esc close" for a link. Below a dropdown width of 420 px the hints wrap two to a line, below 560 px three (`footer`). The selected row shows its own hint on the right ("Enter play", "Enter play · Tab open", "Enter run").
- When the window changes to the small layout the box is closed with no pending focus (`State::close`, called by `shell.rs` `close_overlays`).

## Spotify links

`src/egui_ui/spotify_link.rs:parse` (pure, tested) reads the text as one link and nothing else around it (surrounding blanks are ignored, text with a blank inside is refused):

- `https://open.spotify.com/{track,album,artist,playlist,show,episode}/<id>`, with `http` or no scheme, an optional `intl-xx/` path prefix, a `?si=...` query or `#fragment`, a trailing slash, any case in the scheme and host; also the old `.../user/<name>/playlist/<id>`.
- `spotify:<kind>:<id>` and `spotify:user:<name>:playlist:<id>`.
- The id must be 22 base62 characters; anything else (other hosts such as `open.spotify.com.evil.example`, `genre`, `user` alone, short ids) is refused and searched as text.
- `spotify.link/...` short links are not read: they redirect, and resolving one takes a network request that the window does not make. Pasted, they are searched as text.
- What each opens: see the table above. *Why a track opens its album page:* the window has no track page; the album id comes from the engine's track details (`Call::TrackDetails`, the route `tracks/{id}/details`): `pages::State::resolve_track` waits for them (`track_link_outcome`, 12 s) and opens `Page::Album`, or shows a toast ("Spotify has no such track.", "Spotify did not answer for that track link."). The track is not highlighted on the album page: the page has no row-to-highlight state. *Why an episode plays:* the window has no episode page and no lookup of an episode's show, so playing it is the one thing the link can do.
- Pasting while the box is not focused is not handled: Ctrl+V over the window is `widgets/clip.rs`'s paste of copied songs into a playlist (`clip::pressed`), and a global link paste would race it for the same key. Focus the box (`/`, Ctrl+K) and paste there.

## States

- Empty text, search mode: "From your library" (tagged "cached") and "From Spotify" sections; "Type to search Spotify." until something is typed.
- Waiting: three shimmer lines while the answer is pending. No match: "Nothing in your library matches." / "No more results on Spotify." Commands: "No command matches."

## Invariants pinned by tests (`omni.rs` `tests`)

`the_local_matcher_takes_every_word_in_any_case_from_the_library_and_the_loaded_lists`, `local_matches_open_the_page_their_card_does`, `spotify_results_are_shown_only_under_the_query_they_answer`, `a_hit_the_library_has_is_not_listed_again_under_spotify`, `the_debounce_sends_nothing_before_the_delay_and_one_search_after_it`, `enter_plays_a_track_in_its_album_and_a_modifier_queues_it`, `enter_plays_a_spotify_playlist_album_artist_or_show_and_tab_opens_its_page`, `the_command_mode_lists_the_commands_and_filters_by_every_word`, `a_pasted_link_shows_one_open_row_and_asks_spotify_nothing`, `enter_on_a_link_opens_its_page_or_track_or_plays_its_episode_and_closes_the_box`, `ctrl_enter_opens_the_search_page_whatever_row_is_selected_and_enter_on_the_last_row_does_too`, `the_party_commands_follow_whether_a_party_runs`, `a_query_nobody_answers_ends_in_the_empty_line_and_is_not_sent_again`, `the_lines_are_built_again_only_when_the_text_or_the_data_changes`, `shift_enter_queues_the_selected_track_and_keeps_the_box_open`, `escape_clears_and_closes_the_box`, `tab_with_the_box_focused_does_not_leave_the_box`. Focus keys: `keys.rs` and `shell.rs` `tests`.

## Known limits

- Shift+Enter on a collection does nothing (the mock queues its first three tracks; the list is not at hand here, per the comment in `activate`).
- The dropdown lists only what is loaded locally plus Spotify's top hits; "Show all results" and Ctrl+Enter open the [search page](search.md) for more.

## Related links

- [Search page](search.md), [Strip](strip.md), [Context menu](context-menu.md), [Party](party.md), [Lyrics](lyrics.md)
- [Architecture overview](../../architecture/overview.md); [Keys](../shell/keys.md) and [Theme and colour](../shell/theme-and-colour.md)
