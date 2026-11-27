# Building and Testing spotagui

Commands, the safety rules for running the app from an agent session, and the facts of the test
harness. Architecture is in [overview.md](overview.md); the rules a change must keep are in
[engine-seam-rules.md](engine-seam-rules.md).

## Commands

Always point cargo at a build folder outside the repository (`CARGO_TARGET_DIR=<build folder>`),
never the repo's own `target/`.

```bash
# release build of the window
cargo build --release --no-default-features --features spotagui --bin spotagui

# lint (the bin target only, as upstream CI does)
cargo clippy --no-default-features --features spotagui --bin spotagui -- -D warnings

# tests
cargo test --no-default-features --features spotagui,self-update

# upstream still builds without the fork's feature (the fast upstream gate)
cargo check --locked --no-default-features --features telemetry,tui
```

Regenerate `Cargo.lock` after any `Cargo.toml` edit (CI passes `--locked`). Upstream's other
gates, the CI legs and the `gui/` and `desktop/` checks are in the root `AGENTS.md`; no workflow in
`.github/workflows/` builds the `spotagui` feature, so these commands are the only gate for it.
Check a test filter ran: a filter that matches nothing still exits 0, so read the
`N filtered out` count.

## Safety rules for running the app

1. **NEVER run the `spotagui` binary bare, and never with the real engine, from an agent
   session.** Not even `--help` or `--version` is a safe habit: a bare start opens a window on
   the user's desktop with their real Spotify login and starts the real player. *Why:* this
   happened once, when a reviewer ran the binary with `--help` before argument parsing was made
   safe. `runtime/egui.rs:parse_args` now answers help, version and unknown arguments before the
   lock, log, login or window, but the rule stays: any start that is not one of the safe modes
   below reaches the real player, and `--debug` alone is a real start.
2. **Run it only in a safe mode**, and only inside a headless compositor (rule 3):

   | Flag | What it does | Engine, login, lock |
   | --- | --- | --- |
   | `--offline [DIR]` | Demo window with an in-memory echo for the controls; pages come from `DIR`, or from the normal page cache when `DIR` is omitted | none |
   | `--write-demo-pages DIR` | Writes the demo pages into `DIR` and exits (no window); needs a folder | none |
   | `--probe-first-frame` | Opens the window, times the first painted frame, prints the line and closes | none |
   | `--probe-viz [SECONDS]` | Opens only the engine's audio capture (default 5 seconds), prints one line a second (peak and three band averages), exits; no window | none (audio capture only) |
   | `--debug` | Starts the real player with debug logging: **not safe** | real |
   | `-h`, `--help`, `-V`, `--version` | Print text and exit | none |

   An unknown argument exits with code 2 and a usage text; help, version and an unknown argument
   win over any mode wherever they stand (`args_tests` in `src/runtime/egui.rs`).
3. **Headless compositor, private folders.** Start a headless sway
   (`WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c <your own config>`), point the app's
   `WAYLAND_DISPLAY` at that sway's socket, and set `WAYLAND_DISPLAY` and all four `XDG_*_HOME`
   variables (config, cache, data, state) to private folders. *Why:* even `--offline` opens
   spotagui's own settings and caches and writes into them (the remembered window size and page,
   page and cover caches; folders are siblings of spotatui's, `egui_ui/dirs.rs`), and a test
   window must never open on the user's desktop. Screenshots with `grim`, input with `swaymsg` and
   `wtype`.
4. **Stop only the processes you started**, by exact pid. No name-based kills (`pkill spotagui`
   and the like): the user may be running their own instance.
5. **Never read, print, log or commit the app's real config or cache folders.** They hold login
   tokens. Private folders from rule 3 are the only ones an agent may look into.

## Harness facts

- **`wtype` drops leading characters and cannot type `>` reliably.** Check the typed text in a
  screenshot before trusting it, and do not rely on `wtype` for the omnibox's `>` command mode.
- **`Response::has_focus()` is false without OS keyboard focus** (a test window has none). Ask
  `ctx.memory(|m| m.has_focus(id))` instead, as `src/egui_ui/shell.rs` and `pages/party.rs` do.
- **Time is injected.** The fullscreen page has a test-only field `Fullscreen.wall` that
  `Fullscreen::wall_now` returns instead of the local wall clock under `#[cfg(test)]`; fullscreen
  tests set it (a fixed date at 12:00:05) so the minute wake-up and clock text do not depend on
  when the test runs. Other time-dependent code takes `now: Instant` as an argument
  (`Publisher::publish`, `backfill_next`, `remember::Debounce`) so tests pass their own.
- **Tests run in a private path root.** Under `cfg(test)`, `core/paths.rs` resolves every
  implicit config, cache and state path to a process-private temp folder, so tests that call
  `dirs::Dirs::resolve` never touch real folders. Do not set environment variables in a test
  (root `AGENTS.md`); split the read into a function that takes the value.
- **Window logic is tested without a window**: `bar/logic.rs`, `layout.rs`, `nav.rs`,
  `viz.rs`, `cache/backfill.rs`, `engine_choice.rs` and `remember.rs` are plain functions over
  scalars; region tests run a headless `egui::Context` (`bar/mod.rs` uses `Context::default()` and
  `ctx.run_ui`).
- **Test names are behaviour sentences** without a `test_` prefix, colocated in
  `#[cfg(test)] mod tests` (or a `tests.rs` or `*_tests.rs` sibling, as in `menu/`, `prefs/`,
  `soloist/`).

## Environment switches

Read only by `--offline` (and the first-frame trace). All values are comma separated lists unless
noted. `egui_ui/offline.rs` holds the full list of words.

| Variable | Effect |
| --- | --- |
| `SPOTAGUI_OFFLINE_STALE` | When set, restored pages are shown dimmed (stale); offline they otherwise count as fresh |
| `SPOTAGUI_OFFLINE_LYRICS` | Lyrics page state: `none`, `loading`, `unsynced`, `episode`, `nothing`, `playing`, `at=MS`; default is synced lyrics |
| `SPOTAGUI_OFFLINE_VIZ` | What the visualizer hears with no capture: `beat` (default), `silence`, `loud` |
| `SPOTAGUI_OFFLINE_PARTY` | Party state: `none` (default), `nosession`, `connecting`, `hosting`, `guest`, `guest-shared`, `error` |
| `SPOTAGUI_OFFLINE_SOLOIST` | Soloist scenarios: `offer`, `soloist`, `installed`, `downloading`, `key`, `waiting`, `paired`, `codec`, `panel`, `ask`, `autopanel`; empty or `1` means `offer,soloist` |
| `SPOTAGUI_OFFLINE_PREFS` | Preferences sheet: `librespot` or `soloist` picks the engine the quality and cache rows follow, `open` opens the sheet at the start |
| `SPOTAGUI_TRACE_STARTUP` | When set, prints the first-frame timing line to stderr (the probe always does) |
