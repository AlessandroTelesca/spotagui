//! Soloist as a systemd user service ("Start Soloist at login", Linux only).
//!
//! `spotagui --soloist-service` runs Soloist with no window; the unit this file writes starts it
//! at login. The window attaches to that Soloist instead of spawning its own
//! (`supervisor::attach`). Pure decisions first (unit text, ExecStart quoting, attach / wait /
//! spawn, the close handover), the thin systemctl and process code after them. Why and limits:
//! `superdoc/features/shell/soloist-service.md`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::logline::{self, LogEvent};
use super::prefs;
use super::supervisor::Config;

pub const UNIT: &str = "spotagui-soloist.service";
pub const SERVICE_FLAG: &str = "--soloist-service";
/// Soloist's "build expired" exit code: the unit must not restart on it.
pub const EXPIRED_EXIT: i32 = 10;
/// The service's events for a window that attaches later, in the Soloist data dir.
pub const EVENTS_FILE: &str = ".spotagui-events";
/// How long a window waits for a service that is still coming up before it spawns its own.
pub const ATTACH_BUDGET: Duration = Duration::from_secs(25);

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The setting is on (kept here so the supervisor, which has no `App`, can read it at close).
pub fn enabled() -> bool {
  cfg!(target_os = "linux") && ENABLED.load(Ordering::SeqCst)
}

pub fn set_enabled(on: bool) {
  ENABLED.store(on, Ordering::SeqCst);
}

/// The row can work here: Linux with a systemd user manager running.
pub fn available() -> bool {
  cfg!(target_os = "linux")
    && available_with(
      std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .as_deref(),
    )
}

pub fn available_with(runtime_dir: Option<&Path>) -> bool {
  runtime_dir.is_some_and(|dir| dir.join("systemd").is_dir())
}

// ---- the unit text ----

/// A path as one ExecStart word: quoted, with `\`, `"`, `%` and `$` escaped the way systemd
/// reads them (`%` and `$` would otherwise be expanded).
pub fn quote_exec(path: &str) -> String {
  let mut out = String::from("\"");
  for c in path.chars() {
    match c {
      '\\' => out.push_str("\\\\"),
      '"' => out.push_str("\\\""),
      '%' => out.push_str("%%"),
      '$' => out.push_str("$$"),
      '\n' => out.push_str("\\n"),
      c => out.push(c),
    }
  }
  out.push('"');
  out
}

/// The unit for the binary at `exe`; `None` for a path that is not UTF-8. No key is in it.
pub fn unit_text(exe: &Path) -> Option<String> {
  let exe = quote_exec(exe.to_str()?);
  Some(format!(
    "[Unit]\n\
     Description=spotagui: Soloist at login (Spotify Connect device)\n\
     After=pipewire.service pipewire-pulse.service pulseaudio.service\n\
     StartLimitIntervalSec=300\n\
     StartLimitBurst=5\n\
     \n\
     [Service]\n\
     ExecStart={exe} {SERVICE_FLAG}\n\
     Restart=on-failure\n\
     RestartSec=10\n\
     RestartPreventExitStatus={EXPIRED_EXIT}\n\
     \n\
     [Install]\n\
     WantedBy=default.target\n"
  ))
}

/// The binary a unit's ExecStart names, unquoted again.
pub fn exec_path(unit: &str) -> Option<String> {
  let line = unit
    .lines()
    .find_map(|line| line.strip_prefix("ExecStart=\""))?;
  let mut out = String::new();
  let mut chars = line.chars().peekable();
  while let Some(c) = chars.next() {
    match c {
      '"' => return Some(out),
      '\\' => match chars.next()? {
        'n' => out.push('\n'),
        other => out.push(other),
      },
      '%' | '$' => {
        if chars.peek() == Some(&c) {
          chars.next();
        }
        out.push(c);
      }
      c => out.push(c),
    }
  }
  None
}

/// A path inside a cargo target folder (`.../target/debug/...`).
pub fn in_cargo_target(path: &Path) -> bool {
  let parts: Vec<_> = path.components().collect();
  parts.windows(2).any(|pair| {
    pair[0].as_os_str() == "target"
      && (pair[1].as_os_str() == "debug" || pair[1].as_os_str() == "release")
  })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refresh {
  Keep,
  Rewrite,
}

/// At window start with the setting on: rewrite the unit when it is missing or names another
/// binary, but not from a cargo build folder over an installed binary that still exists.
pub fn refresh_decision(
  existing: Option<&str>,
  exe: &Path,
  path_exists: impl Fn(&Path) -> bool,
) -> Refresh {
  let (Some(existing), Some(wanted)) = (existing, unit_text(exe)) else {
    return Refresh::Rewrite;
  };
  if existing == wanted {
    return Refresh::Keep;
  }
  match exec_path(existing) {
    Some(old) if in_cargo_target(exe) && path_exists(Path::new(&old)) && Path::new(&old) != exe => {
      Refresh::Keep
    }
    _ => Refresh::Rewrite,
  }
}

/// `<config home>/systemd/user`, beside the engine's config folder (honours `XDG_CONFIG_HOME`).
pub fn unit_dir() -> Option<PathBuf> {
  Some(
    crate::core::paths::app_config_dir()?
      .parent()?
      .join("systemd")
      .join("user"),
  )
}

// ---- the decisions of the window ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitState {
  Active,
  Activating,
  Inactive,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
  Attach,
  Wait,
  Spawn { stop_unit: bool },
}

/// Attach to the service's Soloist, wait for it to come up, or spawn our own. A Soloist that
/// runs while the unit does not belongs to somebody else: it is not attached.
pub fn decide(
  enabled: bool,
  soloist_up: bool,
  unit: UnitState,
  waited: Duration,
  budget: Duration,
) -> Step {
  match (enabled, soloist_up, unit) {
    (false, ..) | (_, _, UnitState::Inactive) => Step::Spawn { stop_unit: false },
    (true, true, _) => Step::Attach,
    (true, false, _) if waited < budget => Step::Wait,
    (true, false, _) => Step::Spawn { stop_unit: true },
  }
}

/// At window close: hand a Soloist the window spawned over to the service.
pub fn start_unit_at_close(had_own_child: bool, enabled: bool) -> bool {
  had_own_child && enabled
}

/// The start of `--soloist-service`: run, or leave with a reason (exit code 0, so the unit does
/// not restart).
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn service_verdict(
  engine_is_soloist: bool,
  binary_exists: bool,
  key_present: bool,
) -> Result<(), &'static str> {
  if !engine_is_soloist {
    Err("the playback engine is not Soloist")
  } else if !binary_exists {
    Err("the Soloist binary is missing; set it in Preferences")
  } else if !key_present {
    Err("no Soloist API key is saved")
  } else {
    Ok(())
  }
}

// ---- the events file ----

/// A line of Soloist's output for the events file: only one that means something, redacted.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn event_line(line: &str, key: &str) -> Option<String> {
  logline::parse_line(line)?;
  Some(logline::redact(line, key))
}

pub fn parse_events(text: &str) -> Vec<LogEvent> {
  text.lines().filter_map(logline::parse_line).collect()
}

/// The events a late window takes from the file: a pairing wait or a failed login that a later
/// ready/login line answers is over, so it is dropped.
pub fn replay(events: Vec<LogEvent>) -> Vec<LogEvent> {
  let settled = events
    .iter()
    .rposition(|event| matches!(event, LogEvent::Ready { .. } | LogEvent::LoggedIn));
  events
    .into_iter()
    .enumerate()
    .filter(|(at, event)| {
      !matches!(event, LogEvent::WaitingForLogin | LogEvent::LoginFailed)
        || settled.is_none_or(|settled| *at > settled)
    })
    .map(|(_, event)| event)
    .collect()
}

/// The service has logged in, as far as its events say: the last of them about the login says so.
pub fn logged_in_by_events(events: &[LogEvent]) -> bool {
  events
    .iter()
    .rev()
    .find_map(|event| match event {
      LogEvent::Ready { .. } | LogEvent::LoggedIn => Some(true),
      LogEvent::WaitingForLogin | LogEvent::LoginFailed => Some(false),
      _ => None,
    })
    .unwrap_or(false)
}

/// The complete lines written since `offset`, and the new offset; a shorter file (a restarted
/// service truncated it) is read from the start.
pub fn read_new(path: &Path, offset: u64) -> (String, u64) {
  let Ok(bytes) = std::fs::read(path) else {
    return (String::new(), offset);
  };
  let start = if (bytes.len() as u64) < offset {
    0
  } else {
    offset as usize
  };
  let rest = &bytes[start..];
  let end = rest
    .iter()
    .rposition(|b| *b == b'\n')
    .map_or(0, |at| at + 1);
  (
    String::from_utf8_lossy(&rest[..end]).into_owned(),
    (start + end) as u64,
  )
}

// ---- systemctl ----

#[derive(Debug, Clone)]
pub struct Systemctl {
  pub program: PathBuf,
}

impl Default for Systemctl {
  fn default() -> Self {
    Self {
      program: "systemctl".into(),
    }
  }
}

impl Systemctl {
  fn run(&self, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new(&self.program)
      .arg("--user")
      .args(args)
      .stdin(Stdio::null())
      .output()
      .map_err(|error| format!("systemctl: {error}"))?;
    if output.status.success() {
      return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Err(text.lines().next().map_or_else(
      || format!("systemctl {}: {}", args.join(" "), output.status),
      str::to_string,
    ))
  }

  pub fn state(&self) -> UnitState {
    // `is-active` exits non-zero for an inactive unit but still prints its state.
    let output = std::process::Command::new(&self.program)
      .args(["--user", "is-active", UNIT])
      .stdin(Stdio::null())
      .stderr(Stdio::null())
      .output();
    match output.as_ref().map(|o| String::from_utf8_lossy(&o.stdout)) {
      Ok(text) if text.trim() == "active" => UnitState::Active,
      Ok(text) if matches!(text.trim(), "activating" | "reloading") => UnitState::Activating,
      _ => UnitState::Inactive,
    }
  }

  pub fn stop(&self) -> Result<(), String> {
    self.run(&["stop", UNIT]).map(drop)
  }

  /// Without waiting for the unit to be up (the window is closing).
  pub fn start_no_block(&self) -> Result<(), String> {
    self.run(&["start", "--no-block", UNIT]).map(drop)
  }

  /// Write the unit, reload and enable it (not `--now`: the window's own child is running).
  pub fn enable(&self, dir: &Path, exe: &Path) -> Result<(), String> {
    write_unit(dir, exe)?;
    self.run(&["daemon-reload"])?;
    self.run(&["enable", UNIT]).map(drop)
  }

  /// Stop, disable and remove the unit.
  pub fn disable(&self, dir: &Path) -> Result<(), String> {
    let _ = self.stop();
    let disabled = self.run(&["disable", UNIT]);
    match std::fs::remove_file(dir.join(UNIT)) {
      Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
        return Err(format!("could not remove the unit: {error}"))
      }
      _ => {}
    }
    let reloaded = self.run(&["daemon-reload"]);
    disabled.and(reloaded).map(drop)
  }

  /// At window start with the setting on: bring the unit in line with this binary.
  pub fn refresh(&self, dir: &Path, exe: &Path) -> Result<(), String> {
    let existing = std::fs::read_to_string(dir.join(UNIT)).ok();
    let missing = existing.is_none();
    match refresh_decision(existing.as_deref(), exe, Path::exists) {
      Refresh::Keep => Ok(()),
      Refresh::Rewrite if missing => self.enable(dir, exe),
      Refresh::Rewrite => {
        write_unit(dir, exe)?;
        self.run(&["daemon-reload"]).map(drop)
      }
    }
  }
}

fn write_unit(dir: &Path, exe: &Path) -> Result<(), String> {
  let text = unit_text(exe).ok_or("the program path is not valid UTF-8")?;
  std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
  std::fs::write(dir.join(UNIT), text).map_err(|e| format!("could not write the unit: {e}"))
}

/// Run a blocking systemctl call off the async threads.
pub async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
  tokio::task::spawn_blocking(work).await.ok()
}

// ---- the runner: `spotagui --soloist-service` ----

/// Is `pid` a live process (Linux: its `/proc` entry).
pub fn pid_alive(pid: u32) -> bool {
  cfg!(target_os = "linux") && Path::new(&format!("/proc/{pid}")).exists()
}

/// Run Soloist as the service's only child until it exits or `shutdown` resolves; returns the
/// exit code. Writes the events file (truncated first) and never `.spotatui-child.pid`.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub async fn run_child(config: &Config, shutdown: impl std::future::Future<Output = ()>) -> i32 {
  use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
  if let Err(error) = std::fs::create_dir_all(&config.data_dir)
    .and_then(|_| std::fs::create_dir_all(&config.cache_dir))
  {
    eprintln!("spotagui-soloist: {error}");
    return 1;
  }
  if super::supervisor::ctl_pid(config).await.is_some() {
    eprintln!("spotagui-soloist: a Soloist already holds the data folder; not starting another");
    return 0;
  }
  super::supervisor::remove_stale(&config.data_dir);
  match prefs::write_quality(&config.data_dir, config.quality, config.normalize) {
    Ok(_) => {
      let _ = prefs::mark_seeded(&config.data_dir, &prefs::user_dirs(&config.data_dir));
    }
    Err(error) => eprintln!("spotagui-soloist: could not write the prefs keys: {error}"),
  }
  let key_stored = super::supervisor::store_key(config).await;
  let Ok(mut events) = std::fs::File::create(config.data_dir.join(EVENTS_FILE)) else {
    eprintln!("spotagui-soloist: could not write the events file");
    return 1;
  };
  let mut child = match super::supervisor::spawn(config, key_stored) {
    Ok(child) => child,
    Err(error) => {
      eprintln!("spotagui-soloist: could not start Soloist: {error}");
      return 1;
    }
  };
  let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
  fn pump(
    reader: impl AsyncRead + Unpin + Send + 'static,
    tx: tokio::sync::mpsc::UnboundedSender<String>,
    key: String,
  ) {
    tokio::spawn(async move {
      let mut reader = BufReader::new(reader);
      let mut buf = Vec::new();
      loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
          Ok(0) | Err(_) => break,
          Ok(_) => {}
        }
        let line = logline::strip_ansi(String::from_utf8_lossy(&buf).trim_end());
        if let Some(line) = event_line(&line, &key) {
          let _ = tx.send(line);
        }
      }
    });
  }
  let key = config.key.expose().to_string();
  if let Some(stdout) = child.stdout.take() {
    pump(stdout, tx.clone(), key.clone());
  }
  if let Some(stderr) = child.stderr.take() {
    pump(stderr, tx.clone(), key);
  }
  drop(tx);
  tokio::pin!(shutdown);
  loop {
    tokio::select! {
      Some(line) = rx.recv() => {
        let _ = writeln!(events, "{line}");
        let _ = events.flush();
      }
      status = child.wait() => {
        return status.ok().and_then(|status| status.code()).unwrap_or(1);
      }
      _ = &mut shutdown => {
        super::supervisor::terminate_child(&mut child).await;
        return 0;
      }
    }
  }
}

/// Load the config the way the window does, then run Soloist. The process exit code.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
#[cfg(unix)]
pub fn run_soloist_service() -> i32 {
  use crate::core::user_config::{PlaybackEngine, UserConfig};
  let mut user_config = UserConfig::new();
  if let Err(error) = user_config.load_config() {
    eprintln!("spotagui-soloist: could not read the config: {error:#}");
    return 1;
  }
  let behavior = &user_config.behavior;
  let key = super::auth::current_key();
  let path = behavior.soloist_path.clone().map(PathBuf::from);
  if let Err(why) = service_verdict(
    behavior.playback_engine == PlaybackEngine::Soloist,
    path.as_deref().is_some_and(Path::is_file),
    key.is_some(),
  ) {
    eprintln!("spotagui-soloist: not starting: {why}");
    return 0;
  }
  let (Some(path), Some(key), Some(data_dir), Some(cache_dir)) = (
    path,
    key,
    crate::core::paths::soloist_data_dir(),
    crate::core::paths::soloist_cache_dir(),
  ) else {
    eprintln!("spotagui-soloist: not starting: no state folder");
    return 0;
  };
  let volume = crate::core::state::default_state_path()
    .ok()
    .and_then(|path| crate::core::state::load(&path).ok())
    .and_then(|state| state.volume_percent)
    .unwrap_or(100);
  let config = Config {
    path,
    device_name: behavior.streaming_device_name.clone(),
    key,
    data_dir,
    cache_dir,
    quality: behavior.soloist_audio_quality.enumeration(),
    normalize: behavior.normalize_volume,
    initial_volume: volume,
    startup_behavior: None,
    startup_shuffle: false,
    systemctl: Systemctl::default(),
    at_login: None,
  };
  let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()
  else {
    return 1;
  };
  runtime.block_on(async {
    use tokio::signal::unix::{signal, SignalKind};
    let (Ok(mut term), Ok(mut int)) = (
      signal(SignalKind::terminate()),
      signal(SignalKind::interrupt()),
    ) else {
      return 1;
    };
    run_child(&config, async {
      tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
    })
    .await
  })
}

#[cfg(not(unix))]
pub fn run_soloist_service() -> i32 {
  eprintln!("spotagui-soloist: the Soloist service needs Linux");
  0
}

#[cfg(test)]
mod tests;
