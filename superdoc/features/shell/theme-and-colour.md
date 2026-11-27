# Theme and colour — palettes from covers

The window's colours come from cover art. `src/egui_ui/theme.rs` extracts a palette from a cover, decides which cover colours the window and the open page take, and fades between palettes; `style.rs` holds the neutral palette, the fonts and the shared frames.

## How it works

- **Per frame** (`mod.rs:Window::ui`): `Themer::frame(ctx, covers, Sources, now)` -> `Theme { app, page, track, resolved }`. `Sources` = the mode (`settings.colouring`) plus three cover URLs: `opened` (the open album/artist/playlist page's cover, `Page::cover_url`; Home and Library have none), `context` (`playback.context_image_url`, the playing playlist or album) and `track` (the playing item's cover).
- **The rule** (`theme::choose(mode, opened, context, track) -> (app Source, page Source option)`; `decide` applies it to palettes). A source with no palette is neutral.

| Mode (`Colouring`) | Window (`app`) | Open page (`page`) |
| --- | --- | --- |
| `PlaylistFirst` (default) | opened page, else playing context, else track | the app's |
| `PlaylistAndTrack` | track | the opened page's own |
| `Track` | track | the app's |
| `Off` | neutral | the app's |

- **Who draws with what.** `shell::show` draws the bar, left column and chrome with `theme.app`; the content area with `theme.page`, painting the page's own gradient over the content when `page != app`, ending short of the bar's gradient bottom as in the mock. `theme.track` (the playing track's palette whatever the mode but Off, not faded) is what the lyrics page, visualizer and fullscreen view use for their backdrops. The shell also writes `highlight_text` and `accent` into egui's link and selection colours when they move, because popups take the context style.
- **Palette from a cover** (`Covers::palette(url)`, see [cover-cache.md](cover-cache.md)): a worker fetches the cover, resizes it to 72 x 72 (`SAMPLE`), and `palette_of` = `derive(extract(rgba))`. Results are cached by URL (64 at most, `PALETTE_CAP`). `Themer` keeps each source's previous palette while the next is extracted (`Held`), so a new track does not flash neutral.
- **`extract`** (the mock's `extractPalette`): pixels with alpha >= 128; skip saturation < 0.18, lightness < 0.08 or > 0.92; 12 hue bins of 30 degrees keeping the most saturated pixel per bin; most frequent bins first, hues at least 45 degrees apart (`MIN_HUE_GAP`), the rest appended. A cover with no colour gives one grey: dark (0.08) for a light cover, light (0.92) for a dark one.
- **`derive`** (the mock's `derive`): colours clamped to lightness 0.4 to 0.72; the window gradient from dim versions of colours 1 and 0 (lightness 0.17 and 0.11); highlight at 0.6, raised until 5:1 against the top; text tones raised by `legible` to `MIN_TEXT_CONTRAST` = 4.5 on the lightest surface they sit on; `on_accent` is black or white by contrast.
- **Fades** (`Themer::fade`): 0.6 s for navigation (`NAVIGATION_FADE`: the mode, the opened page's cover URL or its palette changed), 2 s for playback (`PLAYBACK_FADE`: a new track or context), eased like CSS `ease`; the first cover palette ever shown snaps instead of fading from neutral. The window repaints only while a fade runs. *Why* a late page palette counts as navigation: the palette arrives a frame or more after the page opens (comment on `Nav`).

## style.rs

- Fonts embedded from `assets/fonts` (Inter Regular, Medium, SemiBold, Bold, Instrument Serif), each family leading with its own font and keeping egui's as fallback; `regular/medium/semibold/bold/serif(size)` return the `FontId`.
- `install(ctx)`: dark theme, base visuals from `Palette::NEUTRAL`, text styles, item spacing (8, 6). `Palette` holds every colour the regions use; regions take it as a parameter and own no colour literal. `NEUTRAL` follows the mock's neutral palette.
- Frames: `bar_frame`, `side_frame` (16/16/18/0), `small_frame` (16/16/12/12), `content_frame` (16 above). Helpers: `mix`, `over`, `gradient`, `contrast_ratio`.

## Tests that pin it

`theme.rs`: grey covers give a grey palette with readable text; bright yellow stays readable; every hue at every lightness is legible on every surface (`assert_legible`); transparent pixels do not count; every mode picks the right palette for every combination of inputs; Playlist first order; the default mode; fades start and end exactly and move steadily; the ease matches CSS; the first palette snaps; a late page palette fades with the navigation length but a new track does not; the neutral palette equals the mock's. `style.rs`: the quiet tone stays dimmer than the secondary one, every font family leads with its own embedded font.

## Related

[preferences.md](preferences.md) (the colouring dropdown and its status line), [cover-cache.md](cover-cache.md), [settings-and-remembered-state.md](settings-and-remembered-state.md), [widgets.md](widgets.md), [../pages/README.md](../pages/README.md)
