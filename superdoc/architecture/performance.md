# Performance — targets, how to measure, last measured values

The plan's acceptance numbers for the window, the exact way to measure each, what was measured last and what could not be. Safety rules for running the binary are in [building-and-testing.md](building-and-testing.md) and apply to every command here; the demo window used for measuring is in [../features/shell/offline-demo.md](../features/shell/offline-demo.md).

## Targets

| Target | Criterion |
| --- | --- |
| Paused CPU | window open and paused: under 1% of one core |
| Playing CPU | playing, Home page: under 3% of one core |
| Memory | after a minute of playback: under 300 MB resident |
| First frame | typically about 40 ms (`--probe-first-frame`) |
| Settings and layout | settings survive a restart; the small layout enters below 680 x 440 and leaves at 704 x 464 (tests, below) |
| Mergeability | `git merge --no-commit upstream/main` conflicts in no file outside `Cargo.toml`, `Cargo.lock`, `src/lib.rs` and `src/runtime/` |

## How to measure

All commands use a build folder outside the repository (`CARGO_TARGET_DIR`) and run the binary only inside a headless compositor with private `XDG_*_HOME` folders and the demo pages from `--write-demo-pages` ([building-and-testing.md](building-and-testing.md) rule 3).

- **Tests behind the settings and layout criterion:** `cargo test --no-default-features --features spotagui,self-update egui_ui::settings` and the same with `egui_ui::layout`, `egui_ui::remember`, `egui_ui::prefs`. A settings round trip through the file is pinned by `a_changed_value_survives_a_reload` and `the_window_size_and_every_kind_of_last_page_survive_a_round_trip` (`settings.rs`); the thresholds by `below_the_width_threshold_the_normal_layout_becomes_small`, `below_the_height_threshold_alone_the_normal_layout_becomes_small`, `at_the_entering_sizes_exactly_the_normal_layout_stays` and `the_small_layout_ends_at_704_wide_and_464_high_exactly` (`layout.rs`). The whole suite is the same command without a filter.
- **CPU:** `pidstat -u -p <pid> 1 30` after 10 s of settling. `pidstat` (package `sysstat`) was not installed where this was last measured, so the numbers came from the same quantity read directly: the process's `utime + stime` from `/proc/<pid>/stat` once a second for 30 s, in percent of one core. That sums every thread, including Mesa's software-rasteriser threads.
- **Memory:** `ps -o rss= -p <pid>` (the last measurement read `VmRSS` of `/proc/<pid>/status`, the same number) at start, after 60 s and after 120 s.
- **First frame:** `spotagui --probe-first-frame` ten times, in the headless compositor.
- **Binary size:** `ls -l <build folder>/release/spotagui` after `cargo build --release --no-default-features --features spotagui --bin spotagui`.
- **Mergeability:** `git fetch upstream`, then `git merge --no-commit --no-ff upstream/main` on a throwaway branch, `git diff --name-only --diff-filter=U`, then `git merge --abort`. Also `git diff --name-only upstream/main HEAD` outside `src/egui_ui/`, `superdoc/`, `design/` and `packaging/` lists the files a future upstream change could collide with.

## Last measured values

Measured in the offline demo, not with the real engine (an agent may not start it): the demo has no librespot, no login and no real position updates, so engine CPU and memory are in none of these numbers.

**The renderer was software.** The headless compositor has no GPU; the window's OpenGL context came from Mesa's Gallium with LLVM (`libgallium` and `libLLVM` mapped, twenty `llvmpipe-N` threads in the process: the llvmpipe software rasteriser). Every repainted frame is therefore drawn on the CPU and the numbers below overstate a desktop with a GPU. The headless compositor also drew with its pixman renderer, and the host has 20 logical CPUs, so a value over 100% means several threads at once.

Window 1200 x 750 except the last row; the demo's playhead is woken by one Space press (see "What could not be measured").

| State | Average CPU | Max sample | RSS start / 60 s / 120 s (kB) |
| --- | --- | --- | --- |
| Paused on Home | 0.00% | 0% | 140868 / 141320 / 141320 |
| Playing on Home | 184.00% | 188% | 134588 / 138852 / 139372 |
| Playing on Lyrics (synced demo lyrics) | 125.83% | 213% | 138304 / 145476 / 145476 |
| Playing on Visualizer, Bars (synthetic beat) | 179.10% | 183% | 139636 / 145948 / 145948 |
| Playing on Visualizer, Glow | 560.03% | 570% | 148516 / 167412 / 167412 |
| Small layout 360 x 640, paused | 0.00% | 0% | 133760 / 134204 / 134204 |
| Small layout 360 x 640, playing (Player screen, 6 s only) | 1.50% | 2% | not taken |

- **Paused: under 1%, met** (0.00%, no frame is drawn at all while nothing changes).
- **Playing on Home: under 3%, not met in this measurement** (184%), and the cause is open. With the demo playing, the window commits a frame about 60 times a second in the normal layout (read from `WAYLAND_DEBUG` request logs: one `wl_surface.commit` about every 16 ms), although the code asks for a repaint only twice a second while playing (`mod.rs`, `PLAYHEAD_REPAINT`). The small layout's Player screen, playing, draws about twice a second and costs 1.5%. So something in the normal layout (the now column, the top strip or the page) asks for an immediate repaint every frame while the music plays, or a frame callback loop keeps going; which one was not found. Next step: log `egui::Context::repaint_causes` (file and line of each repaint request) for a playing Home window, and measure once in a real desktop session with a GPU renderer.
- **Memory: under 300 MB after a minute, met** in the demo: 139 MB on Home, 146 MB on Lyrics and Bars, 167 MB on Glow after 60 s, and no growth between 60 s and 120 s except on Home (+0.5 MB).
- **Visualizer and Glow have no criterion.** Glow cost 560% in software rendering.
- **First frame:** ten runs, in ms: 150, 40, 30, 40, 30, 40, 40, 30, 40, 40. Typical 40 ms (the first run was cold).
- **Binary size:** 26742856 bytes (25.5 MiB) with the unchanged upstream release profile (`opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`). The CPU numbers are dominated by software rasterisation, so they say nothing against `opt-level = "s"`; no profile change is recommended, and `Cargo.toml` stays untouched so it does not become a merge conflict.
- **Tests:** the four filters (`settings` 12, `layout` 7, `remember` 14, `prefs` 34) and the full suite (2609 passed, 8 ignored) pass with `--no-default-features --features spotagui,self-update`.
- **Mergeability:** `git merge --no-commit --no-ff upstream/main` reported "Already up to date": upstream's main was already contained in the fork's history, so there was nothing to merge and no conflict. That check is vacuous until upstream moves; the files that differ from upstream and so could conflict then are `Cargo.toml` (+13 lines), `Cargo.lock`, `src/lib.rs` (+4), `src/runtime/mod.rs` (+4), `src/runtime/logging.rs` (+1), the new `src/runtime/egui.rs`, `src/bin/spotagui.rs`, the new `assets/fonts/`, and **`CLAUDE.md`** (the fork appends the docs block under upstream's one-line `@AGENTS.md`). `CLAUDE.md` is outside the allowed list: if upstream edits it, it conflicts. `git diff upstream/main --stat -- src/tui src/gui gui desktop` is empty.

## What could not be measured

- **The real engine**: playing CPU and memory with librespot or Soloist running, real position updates and the real visualizer capture. Needs a session where the real player may be started.
- **A GPU renderer**: all CPU numbers are software-rendered. A real desktop result needs the same procedure on a normal session (and the window left alone, see below).
- **A waking input.** In the demo, a window that has not yet seen a key press shows the pause icon but draws nothing and costs nothing, and its playhead stands still; the first Space press starts the running playhead (and the window then repaints as in the table), the second pauses it. The likely cause is the demo's seed (the icon and the repainting disagree about "playing" until the first toggle); not confirmed in code. Every "playing" row was taken after one Space, every "paused" row after two, each checked in a screenshot.
- **Idle-baseline of the process alone**: the split of the playing CPU into the app's own thread and the rasteriser threads was not taken.

## Related

[building-and-testing.md](building-and-testing.md), [overview.md](overview.md), [../features/shell/offline-demo.md](../features/shell/offline-demo.md), [../features/shell/small-layout.md](../features/shell/small-layout.md), [../features/shell/packaging.md](../features/shell/packaging.md)
