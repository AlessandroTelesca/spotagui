# Omnibox — search and command mode in one box

A pill in the strip (`/` or Ctrl+K focuses it). Typing shows what the library already holds at once and, after a pause, what Spotify finds; a leading `>` switches to a command list.

## How it works

- File: `src/egui_ui/pages/omni.rs` (`State`, `show`, `build_with`, `local`, `remote`, `commands`, `COMMANDS`, `activate`, `debounce`, `take_keys`, `dropdown`, `footer`). It is drawn by `strip::show` (see [strip](strip.md)); the strip passes its width (`strip::omni_width`).
- Data, all from the published snapshot (no network on the UI thread):
  - Library hits (`local`): cards of `Snapshot.library` (albums, artists, playlists with folders flattened, podcasts; 2 per group) and tracks (up to 4) found in the history, the engine's live collection slots and the restored page snapshots (`Snapshot.history`, `.collections`, `.cached`). Every word of the query must be a substring, any case.
  - Spotify hits (`remote`): the published `SearchView` (`Snapshot.search`), only when its `query` equals the box's current query, so a slow answer for an older query is never shown under a newer one. 3 tracks and 2 each of albums, artists, playlists, shows. Hits the library already shows are not listed again (`Item::same_as`).
  - Command mode: `COMMANDS` filtered by every word of what follows `>`; hosting or joining a party is offered only outside a party and leaving only inside one (`view.party.is_idle()`; while it connects, leaving is the way to cancel).
- Sending the search: `debounce(query, sent, answered, quiet)` waits `DELAY = 0.32` s after the last keystroke, then `Go::Command(Command::act(Action::Search(query)))` once per query. If no answer arrives within `ANSWER_WAIT = 8` s the dropdown says "No more results on Spotify." and does not resend (`Remote::Silent`).
- Caching: the built lines are held in `State.built` under a `BuiltKey` (text, silent flag, and the addresses of the six snapshot `Arc`s it read), so a frame rebuilds only when the text or the data changed.
- Result kinds (`Group`): Tracks, Albums, Artists, Playlists, Podcasts, or `None` for commands. A command row shows its icon on a raised tile; a result row its cover (artists round).

## Using it

| Key / action | Result (`activate`) |
| --- | --- |
| Up / Down | move the selection (stops at both ends); hovering with the pointer moves it too |
| Enter or click | track: plays inside its album (`PlayTrackInContext`, album context) when it has an album id and is a Spotify track, else `PlayUris`; collection: `Action::PlayContext` of its URI; command: runs it (`Go::Run(Cmd)`); the box clears and closes |
| Shift+Enter, Shift+click, middle click | track: `Action::QueueTrack`; the box stays open. Does nothing for a collection |
| Tab | opens the track's album page, or the collection's page (`Go::Open`) |
| Escape | clears the text and gives up the focus |
| Secondary click on a track | the [context menu](context-menu.md) with `Place::Search` |

- The box takes the arrow, Enter, Tab and Escape keys itself (`take_keys`, `consume_key`) while focused, so the text field does not also read them. Shift+Tab goes nowhere: the box keeps the focus.
- A press inside the dropdown keeps the box focused (`holding`), as the mock's mousedown handler does. A row menu being open keeps the dropdown open (`Popup::is_any_open`).
- The command list (`COMMANDS`): transport (play/pause, next, previous, shuffle, repeat, volume, like, clear queue), navigation (Home, Library, Liked Songs, Lyrics, Visualizer, Party, back, forward), visualizer style, cycle glow style (`Cmd::GlowStyle`), fullscreen, the four colour modes, party host/join/leave, preferences and the shortcut sheet. Each maps to a `keys::Cmd`; the shell runs it. Test `every_command_has_a_name_a_line_under_it_and_runs_something_real` keeps the table honest. The doc comment above `COMMANDS` still says preferences have no target; that is stale, "Open preferences" is in the list.

## Layout rules

- The box is 40 px high; its width is `clamp((free - right group - 2 * gap) / 2, 300, 460)`. Under a 440 px strip it takes a row of its own under the buttons (`strip.rs` `NARROW`).
- The dropdown is the box's width plus 60 px (`PANEL_EXTRA`), at most 520 px high and 70% of the screen, constrained to the window; rows are 46 px with a 34 px thumb.
- Footer hints: "Enter play · Shift+Enter add to queue · Tab open · Esc close" in search mode, "Enter run · Esc close" for commands. Below a dropdown width of 420 px the four hints wrap two to a line (`footer`: "Four hints need about 400 px"). The selected row shows its own hint on the right ("Enter play", "Enter play · Tab open", "Enter run").
- When the window changes to the small layout the box is closed with no pending focus (`State::close`, called by `shell.rs` `close_overlays`).

## States

- Empty text, search mode: "From your library" (tagged "cached") and "From Spotify" sections; "Type to search Spotify." until something is typed.
- Waiting: three shimmer lines while the answer is pending. No match: "Nothing in your library matches." / "No more results on Spotify." Commands: "No command matches."

## Invariants pinned by tests (`omni.rs` `tests`)

`the_local_matcher_takes_every_word_in_any_case_from_the_library_and_the_loaded_lists`, `local_matches_open_the_page_their_card_does`, `spotify_results_are_shown_only_under_the_query_they_answer`, `a_hit_the_library_has_is_not_listed_again_under_spotify`, `the_debounce_sends_nothing_before_the_delay_and_one_search_after_it`, `enter_plays_a_track_in_its_album_and_a_modifier_queues_it`, `enter_plays_a_spotify_playlist_album_artist_or_show_and_tab_opens_its_page`, `the_command_mode_lists_the_commands_and_filters_by_every_word`, `the_party_commands_follow_whether_a_party_runs`, `a_query_nobody_answers_ends_in_the_empty_line_and_is_not_sent_again`, `the_lines_are_built_again_only_when_the_text_or_the_data_changes`, `shift_enter_queues_the_selected_track_and_keeps_the_box_open`, `escape_clears_and_closes_the_box`, `tab_with_the_box_focused_does_not_leave_the_box`. Focus keys: `keys.rs` and `shell.rs` `tests`.

## Known limits

- Shift+Enter on a collection does nothing (the mock queues its first three tracks; the list is not at hand here, per the comment in `activate`).
- Search covers only what is loaded locally plus Spotify's top hits; no "show more".

## Related links

- [Strip](strip.md), [Context menu](context-menu.md), [Party](party.md), [Lyrics](lyrics.md)
- [Architecture overview](../../architecture/overview.md); [Keys](../shell/keys.md) and [Theme and colour](../shell/theme-and-colour.md)
