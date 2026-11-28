# Player bar — transport, seek, volume, devices and like

The bottom bar of the normal layout (`src/egui_ui/bar/`): three columns holding the now-playing text and heart, the transport and scrubber, and the volume, device and window buttons. The small layout reuses the same parts, see [small-layout.md](small-layout.md).

## How it works

- **Files.** `bar/mod.rs` (`show`, `columns`, `Fit`, `State`, `volume_slider`, `cell`), `left.rs`, `centre.rs`, `right.rs`, `devices.rs`, and `logic.rs` (plain scalar state machines, no egui). The bar is `shell::BAR_HEIGHT` = 88 points tall.
- **Columns.** `columns(width)`: the middle is `clamp(0.52 * width, 240, 620)` (never wider than the window), the two side columns share the rest equally, so the play button sits on the window's centre even when the middle is too narrow for the transport. Each column is a box of exactly its computed size (`cell`); contents lay themselves out inside it and the side columns clip.
- **Narrow rules** (`Fit::of`): width <= 1000 (`is_narrow`) hides the volume slider and uses the tighter gaps; width <= 860 hides the heart. `shell::left_width` uses the same 1000 breakpoint for the left column (280, or 250 when narrow).
- **Data read.** `Snapshot.playback` (item, shuffle, repeat, liked, volume_percent, device, quality), `Snapshot::position_now(now)` (the interpolated playhead), `Snapshot.devices`, `view.stale.playback` (the whole bar is drawn at 0.7 opacity until the engine reports a track).
- **Held values.** `logic::Held<T>` keeps a value the user just set on screen for `HOLD` = 1500 ms or until the engine echoes it. *Why:* the engine echoes a change late, and showing its old value meanwhile makes the control jump back (the `State` doc says "values the user set that the engine has not echoed"). `bar::show` asks for a repaint when the earliest hold ends (+5 ms).

## Controls and what they send

| Control | Command |
| --- | --- |
| Shuffle / Previous / Play-Pause / Next / Repeat | `Action::ToggleShuffle`, `PreviousTrack`, `TogglePlayback`, `NextTrack`, `CycleRepeat` (`centre.rs:transport_row`). Repeat-track draws a small "1". |
| Heart (`left.rs:heart`) | `Action::ToggleSaveCurrentItem`; shows the new state at once (held); disabled tone with nothing playing. Hidden at width <= 860. |
| Scrubber (`centre.rs:scrubber`) | `Action::SeekTo(ms)`, exactly one, on release or click; dragging only moves the shown playhead. Dead when the duration is 0 or the item `is_live`. |
| Volume slider / wheel (`mod.rs:volume_slider`) | `Action::SetVolume(level)`; wheel: 5 per 50 points of scroll. |
| Speaker (`right.rs:mute`) | `Action::SetVolume(0)`, then back to the remembered level (50 when none). |
| Device button (`devices.rs`) | click or the `d` key: `Action::RefreshDevices` when opening; a row sends `Action::TransferPlayback { device_id, persist: false }` and closes. |
| Fullscreen, Lyrics buttons | no command: they push `keys::Cmd::Fullscreen` / `Cmd::Lyrics` into `State.asked`; the shell runs them (`take_asked`). |

Playback ownership and what these actions do in the engine: see the root [AGENTS.md](../../../AGENTS.md) ("Playback ownership").

## Details worth knowing

- **Seek.** `Seek::step` returns `(shown_ms, Option<seek>)`. After a release the target is held until the engine's position is within 800 ms of it (`SEEK_NEAR_MS`) or 1500 ms pass. Elapsed time is right-aligned in a 40-point column; the right-hand time is the remaining time with a leading minus (`remaining_clock`, rounded to the nearest second) when seeking is possible, else the plain duration. The track is 5 points high, 14 points above the bar's bottom (`SCRUB_INSET`), side padding 14, gap to the times 10.
- **Volume.** `Volume::choose` sends the first change at once, then at most one every `VOLUME_EVERY` = 80 ms while dragging; the last value always goes out on release. The bar's slider and the device popup's slider are driven by one `Volume`, so both always show the chosen level until the engine echoes it.
- **Sizes.** Transport buttons 36 (gap 14, narrow 6), play 42; the small layout passes 38 and 48 (`SMALL_BUTTONS`) and spreads them with `spread_gap` so they never overlap. Left column: 16 left pad, 56-point cover, 14 gap, text block 45 high (title 15.1 semibold, artists 12.9), heart 34. Right column: 14 right pad, buttons added right to left: fullscreen, lyrics, gap 12 (narrow 4), slider 96, speaker 28, device 34.
- **Artist line.** The artists ellipsise first; the codec text (` • FLAC 44.1`, from `quality_label`) stays whole and is left out entirely when it alone does not fit (`artist_line`, `artist_budget`).
- **Device popup.** 300 wide (border box), 12 margin, rows 50 high, closes on a click outside (`PopupCloseBehavior::CloseOnClickOutside`). Heading "Playing on NAME" or "Spotify Connect"; "No devices found" when empty; a device without an `id` is dimmed and not clickable; the type label comes from `kind_label` (unknown kinds shown raw with a capital). The popup ends in the shared volume row.
- **Repainting.** The window repaints twice a second while playing (`model::PLAYHEAD_REPAINT`), nothing while paused. Twice, not once, because the two clocks change at different instants: the elapsed time at whole seconds, the remaining time (`remaining_clock`, rounded to the nearest second) half a second off. Pages that animate add their own faster cadence (lyrics, visualizer, the playing row's bars); see [../../architecture/performance.md](../../architecture/performance.md).

## Tests that pin it

`bar/mod.rs` tests: the column grid (`columns`), the two volume sliders sharing one state and sending one throttled command, the play button centred on the window and between bar top and scrubber at 700/1200/1900 wide, and staying centred when the middle is too narrow. `bar/logic.rs` tests: clock formats, the remaining-time minus, seek on release only, seek hold, 80 ms volume throttle, mute restore, wheel steps and notches, volume echo. `bar/left.rs` tests: codec text wording, artist budget, the codec never cut. `bar/devices.rs` tests: `kind_label`.

## Known limits

- Fullscreen and Lyrics buttons do nothing until the shell drains `asked`; the bar alone cannot open a page.
- No queue or lyrics-offset controls here; those live in [now-column.md](now-column.md) and the pages.

## Related

[small-layout.md](small-layout.md), [now-column.md](now-column.md), [widgets.md](widgets.md), [keys.md](keys.md) (the `d` key), [theme-and-colour.md](theme-and-colour.md), [../../architecture/overview.md](../../architecture/overview.md)
