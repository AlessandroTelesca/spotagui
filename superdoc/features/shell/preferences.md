# Preferences — the sheet opened by the gear

The right-hand sheet of the window (`src/egui_ui/prefs/`, building blocks in `widgets/prefs.rs`): playback engine setup, caches, appearance, sharing, keys. Every control writes at once; there is no Save button, and nothing here reads or holds engine state, it draws what the snapshot's views say.

## How it works

- **Open / close.** `prefs::State::{open, close, toggle}`. Opened and toggled by `Cmd::Preferences`, which the gear in the pages' top strip (`pages/strip.rs`) and the omnibox command both send (only while the engine runs); opened by `content.open_prefs` (taken by the shell) from the Soloist notices and the boot screen's link; or once by itself when the Soloist setup is missing (see [onboarding-and-engine.md](onboarding-and-engine.md)). Closed by its X, Escape or Back (unless the Soloist key field is being edited: `State::editing`), by a click beside it (below), by opening any page, and by going small. Closing drops what was typed into the key field.
- **Click beside the sheet closes it** (`prefs::outside_click`). While the sheet is open a window-sized `Area` (the scrim, `Order::Middle`, `Sense::click`) lies under the sheet and over the window, so the click lands on it and no page under it (a card, the play button, the gear) sees that click; `show` puts the sheet back on top of the scrim each frame (`move_to_top`), because a click on the scrim would otherwise raise it. A click on the gear is therefore a plain close (the gear never sees it, so it cannot close and reopen). Only a primary click whose press began on the scrim counts, so a slider or button pressed on the sheet and released outside closes nothing and acts on nothing. A list of a dropdown (a `Popup`, above the scrim) that is open at the press owns the click, and so does the Soloist key field when it has the focus at the press (`State::press_blocked`; the press itself takes the focus away, so the state is read at the press): the click then only closes the list or leaves the field, and the next one closes the sheet. A key typed into the field is thrown away only by closing the sheet (X, or a click beside it once the field is not being edited), as before. While the sheet is open the pages under it get no hover or wheel events either, as under a modal. Keys are not pointer events: Space, the media keys and the rest of [keys.md](keys.md) still act (`keys::poll` runs first in `shell::show`), unless a text field has the keyboard.
- **Geometry.** `prefs::show` paints an `Area` (`Order::Middle`) 440 wide (`min(440, window)`), as tall as the window above the bar (`BAR_HEIGHT` subtracted), sliding in over 0.28 s with a cubic easing; padding 20/24/28 sits inside the scroll area so the scrollbar is at the sheet's edge. Reopening scrolls back to the top (`to_top`).
- **Sections in order** (`prefs::content`): **Playback** (the Soloist setup panel `soloist::show`, plus `soloist::quality_section` when there is no Soloist build), **Cache** (`cache_rows`), **Appearance** (colouring dropdown and its status line, default visualizer segment, visualizer smoothing (Off / Low / Medium / High, `Command::VizSmoothing`; the four segments take `prefs::control_room` of the row via `segmented_within`, shrinking their padding, so the control stays on the label's line), lyrics timing), **Sharing** (only when the engine reports the rows), **Keys** (a "Show cheat sheet" pill sending `Cmd::Cheat`).
- **Cache sizes.** Opening starts `audio::Probe::start`, which measures the four cache folders on a thread of its own (a generation counter drops a stale result); offline (`State.demo`) it shows made-up sizes. `audio::Own` carries spotagui's two folders and caps from the loaded settings (see [cover-cache.md](cover-cache.md), [page-cache.md](page-cache.md)). *Why* there is no Clear button and the engine caches are read-only here: "both caches are in use by a running player, and the engine has no way to empty them safely" (`prefs/audio.rs` header).

## Frontend settings vs engine settings

| Row | Kind | What it does |
| --- | --- | --- |
| Dynamic colouring | frontend | `Command::Colour(Colouring)` -> `settings.yml` `colouring` ([settings-and-remembered-state.md](settings-and-remembered-state.md)) |
| Default visualizer | frontend | `Command::VizStyle` -> `viz_style` |
| Lyrics timing (earlier / later / Reset) | frontend | `Command::LyricsOffset(ms)` -> `lyrics_offset_ms`, steps of `lyrics_sync::STEP_MS` |
| Covers, Library data (cache size lines) | read-only, from the frontend's caps | none |
| Engine, player path, API key, quality, bitrate | engine | `Action::SetSetting { id, value: SettingInput::Text }`, `Action::PressSettingButton { id }` (`soloist/mod.rs` ids: `behavior.playback_engine`, `behavior.soloist_path`, `behavior.soloist_api_key`, `behavior.soloist_audio_quality`, `behavior.streaming_bitrate`) |
| Librespot audio cache, global song counter, Discord presence | engine switches | `prefs::set_bool(id, on)` = `Action::SetSetting { value: SettingInput::Bool }` with ids `behavior.streaming_audio_cache`, `behavior.enable_global_song_count`, `behavior.enable_discord_rpc` (`publish.rs` consts) |

The engine writes `config.yml` itself on `SetSetting`; see [../../../AGENTS.md](../../../AGENTS.md) ("Config & on-disk files") and `src/core/action/AGENTS.md`. The window never writes engine settings files. A switch row (`switch_row`) shows the engine's name, description and a hint when the requirement is unmet (disabled switch); the sent value is the opposite of the published one. Which engine row shows follows `soloist::engine_is_soloist`: Soloist's always-on 2 GB cache note, or librespot's switch (off by default, read at the next start, no size limit).

## The colouring status line

`colour::status_line(mode, facts)` says "Using: ..." and is derived from `theme::choose`, the very rule the window is coloured with, fed with `theme.resolved` (which sources had a palette this frame). See [theme-and-colour.md](theme-and-colour.md).

## The dropdown (`prefs/dropdown.rs`)

A pill button (34 high) opening a 330-wide list (6 padding, hairline, shadow) of choices with a check column, a name and a quieter sentence. Keys follow the mock: ArrowDown/ArrowUp wrap, Home/End jump, Enter picks, Escape closes and refocuses the button, Tab closes and moves on (`step`). On the focused closed button ArrowDown/ArrowUp open it on the chosen entry. The keys it uses are consumed from the input (except Tab) so they do not also reach the key map. `dropdown::show` returns the picked index. The generic rows and controls (`row`, `switch`, `segmented`, `select`, `pill_button`, `field`, `card`, `heading`) are in `widgets/prefs.rs`: a row's control goes below its label under 380 wide or when the label column would fall under 200 (`is_stacked`).

## Tests that pin it

`prefs/tests.rs` (a headless harness): the mock's sections and rows, a closed sheet draws nothing, quality and cache rows follow the engine, no Clear button, the colouring status line live, glow/bars clicks, cheat-sheet button and X, each control's command with its shown value, switch rows (published value, opposite sent, unmet rows off with hint), the Soloist section inside the sheet, engine-choice options untouched, reopening re-measures and drops a typed key, dropdown keys (open, wrap, jump, escape), the cache rows with caps, the X in the top right, scroll back to top, the "320 kbps" label; the click beside the sheet: closes and the button under the sheet sees nothing, a click on the sheet does not close it, a closed sheet has no scrim, a click that closes a dropdown list does not close the sheet, a press on the sheet released beside it does nothing, a click beside the sheet while the key field is edited only leaves the field; a click on a smoothing step, the smoothing control on its label's line, Space still asks for play/pause with the sheet open (the keys are polled by the shell before the sheet is drawn, and the scrim is only a pointer layer; a text field with the keyboard blocks Space as everywhere). `prefs/audio_tests.rs`: sizes, notes, caps. `prefs/colour_tests.rs`: status lines. `widgets/prefs.rs` tests: stacking and control width.

## Known limits

Preferences has no keyboard shortcut of its own (the omnibox command and the gear open it). The "Sharing" section disappears when the engine build has neither row.

## Related

[onboarding-and-engine.md](onboarding-and-engine.md), [settings-and-remembered-state.md](settings-and-remembered-state.md), [theme-and-colour.md](theme-and-colour.md), [widgets.md](widgets.md), [keys.md](keys.md), [../../../src/infra/soloist/AGENTS.md](../../../src/infra/soloist/AGENTS.md)
