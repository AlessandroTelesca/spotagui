# Widgets — the shared building blocks

`src/egui_ui/widgets/`: icon buttons, the slider, covers, the track row, the icon set and its SVG painter, the `kbd` chip, and the Preferences controls. Regions (bar, column, pages) build from these and pass a `Palette` in; widgets own no colour literal. `widgets/mod.rs` re-exports the public ones (`IconButton`, `Tone`, `cover`, `paint_cover`, `Icon`, `kbd`, `kbd_size`, `track_row`, `middle_click_command`, `Trailing`, `ROW_HEIGHT`, `Slide`, `Slider`, `TRACK_HEIGHT`).

## The parts

| File | What | Key facts |
| --- | --- | --- |
| `button.rs` | `IconButton::new(icon, diameter, glyph, tone).show(ui, palette, id)` | a circle that fades its fill in under the pointer over `FADE` = 0.12 s; `Tone::{Plain, On, Liked, Primary, Disabled}` (`Primary` = filled accent circle with `on_accent` glyph; `Disabled` = dimmed, hover-only sense, no click). It is allocated as a `diameter` square in the parent. Sizes used: 34 / glyph 20 (bar buttons), 42 / 22 (play), 28 / 17 (small), the small layout scales the same ratios. |
| `slider.rs` | `Slider { width, fraction, enabled, knob_always }.show(...)` -> `SliderOut { slide, response }` | track `TRACK_HEIGHT` = 5, knob 12, grab area 6 above and below; `Slide::{Idle, Dragging(f), Released(f)}` (click counts as `Released`); disabled draws a dimmed dead track; the seek knob shows only under the pointer, the volume knob always. |
| `cover.rs` | `cover(...)` places a square, `paint(...)` paints into a placed rect | the texture from `Covers::get(url, bucket)` or the flat `raised` placeholder; `lifted` adds the big cover's shadow (offset 14, blur 40, alpha 150). Call it every frame it is visible: that keeps the texture from eviction ([cover-cache.md](cover-cache.md)). |
| `row.rs` | `track_row(ui, palette, covers, id, row, trailing, selected, tip) -> RowOut` (the caller handles the drag and the selection; `RowOut.double_clicked`; the labels are not selectable so they leave clicks to the row) | the shared track row: `HEIGHT` 44, 34 cover, 8 gap, 4 pad, a 28 trailing button (`Trailing::Blank` reserves its slot with no button); hover fill (radius 10, 0.12 s) that also holds while the row's menu is open (`menu::is_open`). `RowOut { response, clicked, middle_clicked, trailing_clicked }`; `clicked` is false when the trailing button took the click. `middle_click_command(row)` = `Action::QueueTrack(track)` with a track, `Action::AddToQueue(uri)` with only a URI, none without a URI. |
| `icons.rs`, `svg.rs` | `Icon` (34 variants) and the painter | paths are the mock's own, 24 x 24 viewBox, stroke 1.8, round caps; `svg.rs` has a small path parser (M L H V C S A Z, absolute and relative), flattens curves to polylines, triangulates fills by ear clipping, and draws round caps and joins as circles so heavy lines look like the browser's. Parsed once per icon (`OnceLock`). |
| `select.rs`, `reorder.rs` | the selection model and the move planner | see [selection](selection.md). |
| `dnd.rs` | dragging tracks onto playlists | on egui's payload API (`Response::dnd_*`; Escape or a release elsewhere cancel by themselves). `Tracks { uris, label, image_url, from }` is the payload (`of_rows` builds it from a selection: Spotify tracks in list order; `from: Option<Origin>` names the list and rows a drag left when that list can reorder them); `drag_source(&response, make)` on a `Sense::click_and_drag` response (egui's drag threshold keeps a still click a click); `over(ui, &response, rect, radius, palette, accepting)` / `zone(..)` paint the highlight and return `Over::{Nothing, Hover, Drop(tracks)}`; `accepts(&library.editable, uri)` is the list the song menu's "Add to playlist" uses; `add_commands(tracks, playlist)` is `menu::run(Act::AddTo)` per URI, so a drop sends exactly what the menu sends (the engine's own toast follows); `dwell(ctx, &response)` opens a collapsed folder after `DWELL` = 0.7 s (`dwell_step` is the pure rule); `ghost(ctx, covers, palette)` is the small cover-and-text pill at the pointer, drawn once a frame by the shell. Sources: the playing cover and title (`now::playing::tracks`), `track_row` (Queue, History), the table rows; Spotify tracks only. Targets: Playlists tab rows, Library page playlist tiles (`card::tile`'s `takes_tracks`, `Out.dropped`) and folder tiles (dwell), the table of an own playlist page (`dnd::zone`, appended). Tests: `dnd.rs` (a still press is a click and carries nothing; a drag onto an accepting target highlights and drops, onto another nothing; accepts; per-track command; ghost text; dwell timing). |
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

## More options dots

- `Icon::More` is generated (`icons.rs:more_paths`: three 48-point circles, equal size and gap,
  centred; test pins it), not a copied path, but it is painted as three discs on the pixel grid
  (`icons.rs:more_dots`, used by `Icon::paint`). *Why:* the path landed at fractional pixels, so
  the gaps showed as 5 and 6 pixels on screen; the gap is now a whole number of pixels.
- A menu hangs on a rectangle that does not move: `image_menu` derives its popup id from the
  rectangle, so a card passes its resting cover, not the hover-lifted one (the lift's 2 points
  changed the id mid-click and closed the menu before the click reached its line).
- The one-line image menu ("Open image" / "Download image", `cover.rs:one_line_menu`) is set to
  `MENU_WIDTH`; with only a minimum it stretched over the window.
- Colour emoji: see "Colour emoji" under Missing glyphs below.

## Related

[player-bar.md](player-bar.md), [now-column.md](now-column.md), [preferences.md](preferences.md), [keys.md](keys.md), [cover-cache.md](cover-cache.md), [../../architecture/overview.md](../../architecture/overview.md)

## Missing glyphs (`src/egui_ui/glyphs.rs`)

Inter has no block elements, CJK or emoji; Instrument Serif (the lyrics) has no "♪" either, and egui's bundled fonts (`eframe` is built with `default_fonts`, and `style.rs` keeps them behind each embedded font) miss those too, so a character with no glyph drew the hollow box. `glyphs::install` (called in `mod.rs` right after `style::install`) adds a discovering `FontProvider` to the context: egui asks it once per (family, character) that no installed font has. The provider answers with the first system font whose `cmap` has the character, appended after the embedded fonts and egui's own (`FontPriority::Lowest` for the family asked, proportional or the serif), so normal text renders exactly as before.

- Nothing is read at startup. The first miss walks the standard font folders (`/usr/share/fonts`, `/usr/local/share/fonts`, the user's `fonts` folder and `~/.fonts` on Linux; the system and user folders on macOS; `%WINDIR%\Fonts` on Windows, depth 4) for a short list of well-known file names (`CANDIDATES`: Noto Sans Symbols/Symbols 2, Noto Music, Noto Sans Math, DejaVu Sans, Noto Emoji, Segoe UI Symbol, Apple Symbols, the Noto Sans CJK/JP collection and other CJK fallbacks, Noto Sans and a few scripts), reads only the `cmap` table of each candidate (format 4 and 12) and loads the one file that covers the character. A missing file is skipped silently; with none installed the box stays as it did.
- `glyphs::readable(title)` is what titles are drawn through (cards, track rows, the hero): a title made only of emoji that no font here has would be empty, so it shows "•"; a title with other text keeps its text and the emoji vanish. *Why:* an empty line is worse than a placeholder mark. It asks the installed provider whether a system font covers the character (`SystemFallback::covers`).
- Colour emoji are drawn in colour from a **system** colour font. `COLOUR_CANDIDATES` (Noto Color Emoji, Noto COLRv1, Twemoji Mozilla, Apple Color Emoji, Segoe UI Emoji) are searched with the same lazy walk, tried before `CANDIDATES`, and only for emoji-like characters (`emoji_like`: the `blankable` ranges plus the joiner and keycap mark): such a font also maps digits and `#`, which Inter draws. egui paints them because `Cargo.toml` enables `epaint`'s `color_fonts` (bitmap `CBDT`/`sbix` and `COLR` outlines; an optional dependency of the `spotagui` feature, there only to switch the feature on through unification). No emoji font is bundled and none is read until an emoji is first drawn. *Why this rung:* egui's bundled emoji fonts are not in the build (`default_fonts` leaves them to `monochrome_emoji_fonts`, ~0.7 MB of monochrome glyphs), and the machines this app targets already ship a colour font, so colour costs ~0.3 MB of binary instead of a bundled font. A row never grows for an emoji: the line height comes from the text's own font, not the glyph's.
- Sequences: ZWJ families, skin tones and subdivision flags are shaped by the colour font into one glyph; regional-indicator flags render as flags; a keycap "2️⃣" draws as the plain digit (the variation selector and keycap mark are invisible). A plain "❤" or "☀" that Inter itself has stays Inter's monochrome glyph; the variation selector does not switch it to colour.
- With no emoji font installed at all, `blank_font` and the "•" rule above apply as before: emoji vanish, an emoji-only title shows "•".
- No new asset (the `system_fonts` feature of `eframe` is not enabled in `Cargo.toml`; this is its small stand-in).

Tests: the `cmap` reader against the embedded fonts (Inter has the note, Instrument Serif lacks it, neither has block elements or CJK), a format 12 group, the walk finds names in list order and skips missing ones, no system font offers nothing, a found font is offered as the last fallback for both the proportional and the serif family and not for a character it lacks.
