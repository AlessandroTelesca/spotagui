# Start Soloist at login (systemd user service)

Opt-in setting `behavior.soloist_at_login` (default off), Preferences, Playback tab, next to the
Soloist rows. Soloist then runs in the background from login, so the Spotify Connect device is
ready before the window is opened and stays after it is closed. Files: `src/infra/soloist/service.rs`
(unit, runner, decisions), `supervisor.rs` (attach, close), `startup.rs:apply_at_login`,
`runtime/egui.rs` (`--soloist-service`), `core/app/soloist.rs` (`soloist_at_login_changed`).
Linux only; the row exists only where `$XDG_RUNTIME_DIR/systemd` does (a user manager runs).

## How it works

- **The unit.** `<config home>/systemd/user/spotagui-soloist.service` (honours `XDG_CONFIG_HOME`).
  `ExecStart` is the absolute `current_exe` path, quoted and escaped (`quote_exec`: `\ " % $`),
  plus `--soloist-service`. `Restart=on-failure`, `RestartSec=10`, a start limit,
  `RestartPreventExitStatus=10` (Soloist's "expired"), `After=` the user's pipewire/pulse
  services without requiring them, `WantedBy=default.target`. No key, no linger.
- **Turning it on** (`IoEvent::SoloistAtLogin(true)`, on the pump, systemctl off the async threads):
  write the unit, `daemon-reload`, `enable` (never `--now`: the window's own child is running).
  A failure turns the setting back off with an error message (`soloist_at_login_failed`).
  At window start with the setting on the unit is refreshed if the binary moved
  (`refresh_decision`), but a build under a cargo `target/debug|release` folder never overwrites
  an installed path that still exists.
- **The runner** `spotagui --soloist-service`: no window, no instance lock, no librespot, no
  login of ours. Loads `config.yml` and the key, writes the quality prefs, `store_key`, spawns
  Soloist (same argv as the window), drains its output and exits with Soloist's exit code;
  SIGTERM stops the child. Engine not Soloist, binary or key missing, or another Soloist holding
  the data folder: it exits 0 with a message (no restart loop). It writes
  `<soloist data dir>/.spotagui-events`: truncated at each start, only lines `logline::parse_line`
  knows, passed through `redact`. It never writes `.spotatui-child.pid`, so `clear_orphan`
  never kills it.
- **Attach** (`supervisor::run_once`, before `clear_orphan`): with the setting on, `service::decide`
  picks Attach (Soloist verified by `ctl status` + the data-dir files, and the unit active),
  Wait (unit active/activating but Soloist not up, up to `ATTACH_BUDGET` 25 s) or Spawn (unit
  inactive, or the budget spent: the unit is stopped first). Attached, the same event loop
  (`drive`) runs as for an own child, over the service's WebSocket; the log events come from the
  events file (replayed, then followed; a pairing wait that a later login answered is dropped,
  `service::replay`). `child_pid()` is the attached pid.
- **Login and startup when attached.** The WebSocket has no known "send state" command, and it
  is unverified whether a late client gets `auth_state`/`playback_state`. So: the first
  `playback_state` decides. Not playing: the saved volume (capped, `stream_gain::start_volume`)
  and the configured startup behaviour run as for an own child. Playing (a phone may use it):
  nothing is touched. If no state arrives within 2 s, and the events say it logged in, a
  synthetic login is applied (the link, `soloist_logged_in`), again touching nothing.
- **Close.** Attached: pause and deactivate as before, the process stays. Own child with the
  setting on: stop it, then `systemctl --user start --no-block` the unit (`start_unit_at_close`).
  A restart (engine change, key) is not a close: attached it also stops the unit
  (`stop_for_restart`), then the own-child path runs; changed to librespot, nothing starts the
  unit again. Turning the setting off while attached: restart as above, disable and remove the
  unit, start an own child. If the service's Soloist dies while attached the normal
  crash/restart path runs; its next `run_once` waits for systemd's own restart instead of
  racing it.

## Why

- *Attach, not a hidden window:* a window costs the whole engine, librespot standby, the
  instance lock and a login of ours; only Soloist has to be up for the device to be ready.
- *Handover at close:* so the next open is instant, and the audio keeps working with no window.
- *A login-time user service, not a system one:* Soloist needs the user's audio session.

## Limits and unverified

Not verified against the real Soloist: what its WebSocket sends a late client, `ctl status`
against a service-started instance, the log line `logged in as` (taken from `logline::redact`'s
masks). The service seeds the quality prefs only at its start, and does not restart for a new
account's first login (pair once with the window first). Quality/device-name changes apply at
the next Soloist start, as without the service. The window's slow-quit fallback
(`egui_ui::stop_soloist`) uses the same `stop`, so it hands over too.

## Tests

`service/tests.rs` (unit text, escaping, refresh decision, attach/wait/spawn, close rule, events
file redaction and replay, the runner against a fake Soloist, fake `systemctl`),
`supervisor/attach_tests.rs`-style tests in `infra/soloist/attach_tests.rs` (fake WebSocket Soloist:
attach without spawn, close leaves the process alive, playing Soloist keeps its volume, own child
gives way at close, restart does not), `runtime/egui.rs:args_tests`.
