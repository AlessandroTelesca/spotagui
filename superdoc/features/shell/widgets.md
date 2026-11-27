# Widgets — the shared building blocks

`src/egui_ui/widgets/`: icon buttons, the slider, covers, the track row, the icon set and its SVG painter, the `kbd` chip, and the Preferences controls. Regions (bar, column, pages) build from these and pass a `Palette` in; widgets own no colour literal. `widgets/mod.rs` re-exports the public ones (`IconButton`, `Tone`, `cover`, `paint_cover`, `Icon`, `kbd`, `kbd_size`, `track_row`, `middle_click_command`, `Trailing`, `ROW_HEIGHT`, `Slide`, `Slider`, `TRACK_HEIGHT`).

## The parts

| File | What | Key facts |
| --- | --- | --- |
| `button.rs` | `IconButton::new(icon, diameter, glyph, tone).show(ui, palette, id)` | a circle that fades its fill in under the pointer over `FADE` = 0.12 s; `Tone::{Plain, On, Liked, Primary, Disabled}` (`Primary` = filled accent circle with `on_accent` glyph; `Disabled` = dimmed, hover-only sense, no click). It is allocated as a `diameter` square in the parent. Sizes used: 34 / glyph 20 (bar buttons), 42 / 22 (play), 28 / 17 (small), the small layout scales the same ratios. |
| `slider.rs` | `Slider { width, fraction, enabled, knob_always }.show(...)` -> `SliderOut { slide, response }` | track `TRACK_HEIGHT` = 5, knob 12, grab area 6 above and below; `Slide::{Idle, Dragging(f), Released(f)}` (click counts as `Released`); disabled draws a dimmed dead track; the seek knob shows only under the pointer, the volume knob always. |
| `cover.rs` | `cover(...)` places a square, `paint(...)` paints into a placed rect | the texture from `Covers::get(url, bucket)` or the flat `raised` placeholder; `lifted` adds the big cover's shadow (offset 14, blur 40, alpha 150). Call it every frame it is visible: that keeps the texture from eviction ([cover-cache.md](cover-cache.md)). |
| `row.rs` | `track_row(ui, palette, covers, id, row, trailing, tip) -> RowOut` | the shared track row: `HEIGHT` 44, 34 cover, 8 gap, 4 pad, a 28 trailing button (`Trailing::Blank` reserves its slot with no button); hover fill (radius 10, 0.12 s) that also holds while the row's menu is open (`menu::is_open`). `RowOut { response, clicked, middle_clicked, trailing_clicked }`; `clicked` is false when the trailing button took the click. `middle_click_command(row)` = `Action::QueueTrack(track)` with a track, `Action::AddToQueue(uri)` with only a URI, none without a URI. |
| `icons.rs`, `svg.rs` | `Icon` (34 variants) and the painter | paths are the mock's own, 24 x 24 viewBox, stroke 1.8, round caps; `svg.rs` has a small path parser (M L H V C S A Z, absolute and relative), flattens curves to polylines, triangulates fills by ear clipping, and draws round caps and joins as circles so heavy lines look like the browser's. Parsed once per icon (`OnceLock`). |
| `kbd.rs` | the key chip | see [keys.md](keys.md) |
| `prefs.rs` | row, switch, segmented (`segmented_within` shrinks its padding to a given width), select, pill button, field, card, heading | see [preferences.md](preferences.md) |

## House rules visible in the code

- **A control that appears and disappears keeps its slot.** The row's trailing button, when its fade is 0, still `allocate_space`s its 28-point square (`row.rs`), so the title never reflows under the pointer; the same box is just not painted. Do the same for any hover-only control. (The bar's heart and volume slider are the exception by design: they are removed by window width in `bar::Fit`, a layout rule, not by hover.)
- **Only colours from the `Palette`.** `IconButton`, `Slider`, `cover` and the rows read `palette.*`; a region never hard-codes a colour. See [theme-and-colour.md](theme-and-colour.md).
- **The gear icon is generated geometry, centred on the viewBox.** `icons.rs:gear_paths(centre)` builds the outline and the hole from one centre (eight teeth, tip radius 9, root 6.9, hole 3), so the two share the centre by construction; `Icon::Gear` uses `gear_paths(12.0)`. *Why:* the mock's own path is not symmetric, which put its hole off centre (comment in `icons.rs`). `Help` and `Prompt` are the mock's own paths. **`Icon::Share` is generated too**: the mock has no link or external icon, so `icons.rs:share_paths(centre)` builds a box open at its top right plus an arrow leaving through the gap, every point the centre plus an offset (half side 8), so its bounds are centred on the viewBox (test `the_share_icons_box_and_arrow_are_centred_together_on_the_viewbox`).
- **Controls are nested boxes, not hand-placed positions.** Regions allocate an exact-size box (`allocate_exact_size`, `bar::cell`) and lay the contents out inside it; `IconButton::show` takes its square from the parent.
- **Ids.** `IconButton::show` and `Slider::show` take an `Id`; the bar passes `Id::unique("bar-...")` so a test can read the placed rectangle back with `Context::read_response`.

## Tests that pin it

`widgets/slider.rs`: pointer position to fraction clamped, zero width reads zero. `widgets/icons.rs`: filled icons have triangles, the gear's hole and teeth share the viewBox centre (within 0.02 units), the gear's geometry moves as one with its centre, every icon parses inside its viewBox. `widgets/svg.rs`: relative and absolute lines make the same square, an arc stays on its circle, glued numbers, a concave polygon is filled with its exact area. `widgets/row.rs`: middle click queues the track / adds the URI / does nothing without one. `widgets/prefs.rs`: stacking threshold, control position, control width bounds.

## Adding an icon

Add the variant to `Icon` and to `ALL` (the count `[Icon; 34]` must match) and give it `Part`s in `Icon::parts` (`line`, `solid`, `dot` helpers). The viewBox test then checks it. Path data comes from `design/mockup.html`.

## Related

[player-bar.md](player-bar.md), [now-column.md](now-column.md), [preferences.md](preferences.md), [keys.md](keys.md), [cover-cache.md](cover-cache.md), [../../architecture/overview.md](../../architecture/overview.md)
