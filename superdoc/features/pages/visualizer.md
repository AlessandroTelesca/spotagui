# Visualizer — bars or glow driven by the engine's audio capture

The visualizer page draws the engine's own audio capture in one of two styles: cava-style rounded bars with a faint reflection, or the Glow, an ambient wallpaper (a blurred drifting cover under eight soft tinted lights that follow bass, mids and highs). The three-line lyric stack sits in the bars' reflection or in the middle of the glow. [Fullscreen](fullscreen.md) reuses the same scene.

## How it works

- Files: `src/egui_ui/pages/visualizer/mod.rs` (`show`, `scene`, `targets`, `paint_bars`, `head`, `switch`, `State`, `Env`, `Scene`), `src/egui_ui/pages/visualizer/glow.rs` (`sprite_image`, `noise_image`, `target`, `Points`, `paint`, `vignette`, `paint_noise`), and the numbers in `src/egui_ui/viz.rs` (`Levels`, `Feed`, `VizSlot`, `Capture`, `Synthetic`). The engine half is in `src/runtime/egui.rs` (the capture clock and `probe_viz`).
- The Glow is not a shader. *Why:* the module docs of `glow.rs` and `backdrop.rs` say so: one pre-made radial falloff texture, generated once, drawn as eight tinted quads in a single mesh (a smooth radial falloff stretched by the GPU is the mock's blurred radial gradient already), plus a CPU-built vignette mesh and a 96x96 grey noise tile laid over at 3% (it also breaks up 8-bit banding of the dark gradients). The backdrop under the lights is the lyrics page's pre-blurred cover (`Look::GLOW`, amplitude 0.3).
- Audio feed (engine thread, `src/runtime/egui.rs`): each tick `Feed::note(watched, sounding, capturing, now)` decides whether the driver's capture should run; `Feed::wants_capture` is true only while the page was seen and this process played sound at volume above 0, each within `LINGER = 5` s (the capture hears the whole computer, so it is only worth showing then). That becomes `TickEnv.viz = Some(VizNeed::Samples)`. A second interval (`VIZ_FRAME` = 33 ms) reads `driver.spectrum(BARS)` only while `Feed::streaming` (capture open and page still on screen) and leaves the frame in the `VizSlot` (`publish`, clamped 0..1, `BARS = 48`), then wakes the window. `Feed::status` reports `Capture::{Idle, Open, Unavailable}` (unavailable when not supported on the build, `crate::gui::visualizer::AVAILABLE`, or not open within `OPEN_LIMIT = 6` s of being wanted).
- `VizSlot` is the lock-free meeting point: the window calls `watch(now)` every frame it draws the scene (skipped while the window is minimised) and `unwatch()` when another page is open (`pages::show`); the engine reads `watched(now)` (fresh for 1.5 s). The frame sits behind one tiny mutex.
- Window side: `targets()` picks the bars' target: idle look when not playing, the synthetic source offline, else the engine frame if it is younger than `STALE = 600` ms, else idle. `Levels::step` smooths at the window's own frame rate (attack 0.1 s, decay 0.5 s playing / 0.33 s paused, the three band averages 0.27 s, tints 0.65 s), exact for a steady target so the result does not depend on frame rate; bars rise fast and fall calm. Bass/mids/highs are the thirds of the 48 bars (`fold_bands`); the tints go once round every 40 s and up to 2.5 times faster when loud (`rotation_speed`).
- Colours ease towards the track palette's `bars` and `glow` stops (`Env.track` of the lyrics `Env`; Off colouring is neutral grey).
- Layout: bars have 6% side margin, bar width 62% of the slot, reflection at 14% alpha and 45% height; they make room for the lyric stack when synced lyrics are on (`room`, eased 0.35 s). The head (top left) holds the Bars/Glow switch, the "Show cover" and "Show lyrics" chips (session only, `hide_cover`/`hide_lyrics`), and a cover (96 px, 64 when the window is at most 1000 px wide) with title and "artists · album". With no capture on a playing page: "No audio capture on this system: the bars rest."
- Repainting: every frame while levels, colours, room, the cover fade or the stack still move (`Scene::moving`); a playing glow or stack with everything settled ticks every 33 ms for the drift and sweep; paused and settled it asks for nothing.

## Using it

- Open with `v` (or the Visualizer tab). The style switch sends `Command::VizStyle(style)`; `Shift+V` / the command "Switch visualizer style" sends `Command::ToggleVizStyle`; the window stores `viz_style` in spotagui's settings (`src/egui_ui/settings.rs`, default Bars).
- `a` goes to the [fullscreen](fullscreen.md) glow view.

## Options

| Setting | Default | Meaning |
| --- | --- | --- |
| `viz_style` (spotagui settings) | `bars` | `bars` or `glow` |
| `SPOTAGUI_OFFLINE_VIZ` (env, `--offline` only) | `beat` | `beat`, `silence`, `loud`: a deterministic synthetic level source (`Synthetic`) since no capture runs; the other offline variables are in [offline-demo.md](../shell/offline-demo.md) |

## Probe flag

`spotagui --probe-viz [SECONDS]` (default 5; `Args::ProbeViz`, `probe_viz` in `src/runtime/egui.rs`) opens the visualizer's own audio capture directly, with no driver, config or scripts, prints one `[probe-viz]` line a second (capture open/closed, peak bar, mean bass/mids/highs, reads), closes and exits. It checks that capture works on a machine without opening the window. It starts no engine and no login, but it does listen to the computer's audio output, so run it only as [building and testing](../../architecture/building-and-testing.md) describes. The unrelated `--probe-first-frame` times the first frame ([offline-demo.md](../shell/offline-demo.md)).

## Invariants pinned by tests

- `viz.rs` `tests`: a bar rises without overshoot, falls calmly to the idle look within four seconds, a paused player falls faster, the same result at 30 and 60 fps, thirds fold into bass/mids/highs, levels stay in 0..1, the angle stays within one turn and long frames are cut, synthetic sources are deterministic and in range, capture is wanted only while the page is seen and sound plays within the linger, an unopened capture is called unavailable after a while and recovers, frames are read only while the page is shown, the slot carries the watch flag and latest frame between threads.
- `visualizer/mod.rs` `tests`: `the_bars_follow_the_engines_fresh_frame_while_playing_and_rest_otherwise`, `a_synthetic_source_moves_the_bars_offline_only_while_playing`, `the_gradient_runs_from_the_first_tint_through_the_second_to_the_third`, `a_paused_page_with_settled_bars_asks_for_no_repaint_and_a_playing_one_does`, `the_page_says_it_is_watched_and_the_glow_draws_in_a_real_frame`.
- `glow.rs` `tests`: the falloff follows the mock's stops, the sprite is a centred falloff with empty corners, a point takes the tint of the band over it, the noise tile is fixed, points ease and settle.

## Known limits

- The capture is system-wide, not per application, so other programs' sound shows too; it is only opened while this app plays.
- The capture backends and availability are upstream's (`src/gui/visualizer.rs`; root `AGENTS.md`, "Feature flags": `audio-viz`, `audio-viz-cpal`).

## Related links

- [Lyrics](lyrics.md) (the stack and backdrop), [Fullscreen](fullscreen.md)
- [Architecture overview](../../architecture/overview.md), [Settings](../shell/settings-and-remembered-state.md), [Theme and colour](../shell/theme-and-colour.md)
- Engine capture: [root AGENTS.md](../../../AGENTS.md) and `src/infra/audio/AGENTS.md`
