//! The maximum-volume setting under Soloist, applied to Soloist's own audio stream.
//!
//! Soloist has no gain setting, so the window lowers the volume of the sink-input(s) the audio
//! server (PipeWire through its Pulse layer, or PulseAudio) made for Soloist's process, and leaves
//! Soloist's own volume equal to the slider. Soloist is identified by pid: spotatui spawns it and
//! every Pulse/PipeWire playback stream carries `application.process.id`; Soloist's descendants
//! count too, in case it forks its audio into a child.
//!
//! The tools are the ones installed (no crate): `pactl` first, `pw-dump` + `wpctl` second. The
//! parsing, the pid match, the command lines and the "when to apply" decision are pure and tested;
//! the commands run on a tokio task with a 2 s timeout and never block a frame.
//!
//! *Volume mapping:* `pactl set-sink-input-volume N P%` and `wpctl set-volume ID V` both take a
//! cubic-scaled number (a stream at P % has the amplitude `(P/100)^3`, on PulseAudio and on
//! PipeWire alike; the JSON shows `value_percent` that way). The window hands over the linear
//! amplitude it wants (librespot's own curve at the cap, so a 40 % cap sounds like the old slider
//! at 40), and [`volume_for`] takes the cube root.

use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);
/// While playing with a cap below 100, the stream is checked again this often.
pub const RECHECK: Duration = Duration::from_secs(5);
/// While the stream has not been found yet, a try is made this often.
const RETRY: Duration = Duration::from_millis(500);
/// This many misses in a row while playing: the stream method is given up for the scaled one.
const MISSES_BEFORE_FALLBACK: u8 = 10;

/// How the cap is applied under Soloist right now.
///
/// *Why `Pending` exists:* the stream only exists once playback starts, and finding it takes up
/// to ~0.5 s. Until a run has set its volume and the command succeeded, Soloist would play at the
/// full slider volume (slider 100, cap 40: a loud burst). So the window keeps the scaled volume
/// (already safe) until that confirmation, and goes back to it when the stream is lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
  /// The stream method is wanted but not confirmed for this Soloist process (not found yet, or
  /// lost again): the window still scales the engine volume.
  Pending,
  /// A run set the stream's volume and the command succeeded: the engine volume is the slider.
  Stream,
  /// No tool, or no stream found after playback started: the window scales the volume instead.
  Unavailable,
}

/// The user's maximum volume (10..100) as the window last told it. A starting Soloist is given at
/// most this as its own volume (`supervisor::spawn`): the saved volume may be an unscaled slider
/// value from an older session, and a Soloist that starts at 100 plays its first sample at full
/// loudness before any later volume command reaches it.
static START_CAP: AtomicU8 = AtomicU8::new(100);

pub fn set_start_cap(cap: u8) {
  START_CAP.store(cap.clamp(1, 100), Ordering::Relaxed);
}

/// The volume Soloist is started with for the saved volume `saved`: never above the cap.
pub fn start_volume(saved: u8) -> u8 {
  start_volume_with(saved, START_CAP.load(Ordering::Relaxed))
}

/// [`start_volume`] with the cap given. Pure.
pub fn start_volume_with(saved: u8, cap: u8) -> u8 {
  saved.min(100).min(cap.clamp(1, 100))
}

static STATUS: AtomicU8 = AtomicU8::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
/// The last run's result, consumed by [`Controller::due`]: 0 none, 1 applied, 2 no stream, 3 no tool.
static RESULT: AtomicU8 = AtomicU8::new(0);
/// The Soloist pid the last run was made for. A result for another pid than the current child
/// (a run in flight while Soloist restarted) is discarded by [`Controller::due`].
static RESULT_PID: AtomicU32 = AtomicU32::new(0);

pub fn status() -> Status {
  match STATUS.load(Ordering::Relaxed) {
    1 => Status::Stream,
    2 => Status::Unavailable,
    _ => Status::Pending,
  }
}

/// The status after a run ended with `run`, `misses` misses in a row counted (this one
/// included), from `current`. Pure. Only a confirmed apply gives `Stream`; a miss drops a
/// confirmed stream back at once (the window lowers the engine volume first, `egui_ui/volume.rs`),
/// and enough misses in a row give the scaled fallback.
fn next_status(current: Status, run: Run, misses: u8) -> Status {
  match run {
    Run::Applied => Status::Stream,
    Run::NoTool => Status::Unavailable,
    Run::NoStream if current == Status::Unavailable || misses >= MISSES_BEFORE_FALLBACK => {
      Status::Unavailable
    }
    Run::NoStream => Status::Pending,
  }
}

fn status_code(status: Status) -> u8 {
  match status {
    Status::Pending => 0,
    Status::Stream => 1,
    Status::Unavailable => 2,
  }
}

/// The number the tools take for the wanted linear amplitude `factor` (0.0..1.0): its cube root,
/// as a percent.
pub fn volume_for(factor: f32) -> u8 {
  let factor = if factor.is_nan() {
    1.0
  } else {
    factor.clamp(0.0, 1.0)
  };
  (f64::from(factor).cbrt() * 100.0).round() as u8
}

fn pid_of(value: &Value) -> Option<u32> {
  match value {
    Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
    Value::String(s) => s.trim().parse().ok(),
    _ => None,
  }
}

/// The `index` of every sink-input in `pactl -f json list sink-inputs` whose
/// `application.process.id` is one of `pids`.
pub fn pactl_matches(json: &str, pids: &[u32]) -> Vec<u32> {
  let Ok(Value::Array(inputs)) = serde_json::from_str::<Value>(json) else {
    return Vec::new();
  };
  inputs
    .iter()
    .filter(|input| {
      input
        .pointer("/properties/application.process.id")
        .and_then(pid_of)
        .is_some_and(|pid| pids.contains(&pid))
    })
    .filter_map(|input| input.get("index").and_then(|i| i.as_u64()))
    .filter_map(|i| u32::try_from(i).ok())
    .collect()
}

/// The `id` of every playback-stream node in `pw-dump` whose `application.process.id` is one of
/// `pids`.
#[cfg(test)]
pub fn pw_dump_matches(json: &str, pids: &[u32]) -> Vec<u32> {
  let Ok(Value::Array(objects)) = serde_json::from_str::<Value>(json) else {
    return Vec::new();
  };
  objects
    .iter()
    .filter(|object| object.get("type").and_then(|t| t.as_str()) == Some("PipeWire:Interface:Node"))
    .filter(|node| {
      let props = node.pointer("/info/props");
      props
        .and_then(|p| p.get("media.class"))
        .and_then(|c| c.as_str())
        == Some("Stream/Output/Audio")
        && props
          .and_then(|p| p.get("application.process.id"))
          .and_then(pid_of)
          .is_some_and(|pid| pids.contains(&pid))
    })
    .filter_map(|node| node.get("id").and_then(|i| i.as_u64()))
    .filter_map(|i| u32::try_from(i).ok())
    .collect()
}

/// Whether a property value names Soloist (case-insensitive substring).
fn names_soloist(value: Option<&Value>) -> bool {
  value
    .and_then(|v| v.as_str())
    .is_some_and(|s| s.to_ascii_lowercase().contains("soloist"))
}

fn pid_prop(props: Option<&Value>, key: &str) -> Option<u32> {
  props.and_then(|p| p.get(key)).and_then(pid_of)
}

/// The playback-stream nodes of `pw-dump` that are Soloist's, as node ids. Three tiers, the first
/// that finds anything wins:
///
/// 1. the node's own `application.process.id` is one of `pids`;
/// 2. the owning client object (`client.id` of the node) has `application.process.id` or
///    `pipewire.sec.pid` in `pids`. *Why:* a stream made through PipeWire's native API (Soloist
///    links `libpipewire`, not `libpulse`) carries no pid on the node, only its client does, so
///    tier 1 alone never matched;
/// 3. exactly one stream whose node or client names Soloist (`application.name`,
///    `application.process.binary`, `node.name`). Two or more candidates are ambiguous: none.
pub fn pw_dump_choose(json: &str, pids: &[u32]) -> Vec<u32> {
  let Ok(Value::Array(objects)) = serde_json::from_str::<Value>(json) else {
    return Vec::new();
  };
  let client_props = |id: u64| {
    objects
      .iter()
      .find(|o| {
        o.get("type").and_then(|t| t.as_str()) == Some("PipeWire:Interface:Client")
          && o.get("id").and_then(|i| i.as_u64()) == Some(id)
      })
      .and_then(|o| o.pointer("/info/props"))
  };
  let streams: Vec<(u32, &Value, Option<&Value>)> = objects
    .iter()
    .filter(|o| o.get("type").and_then(|t| t.as_str()) == Some("PipeWire:Interface:Node"))
    .filter_map(|node| {
      let props = node.pointer("/info/props")?;
      if props.get("media.class").and_then(|c| c.as_str()) != Some("Stream/Output/Audio") {
        return None;
      }
      let id = u32::try_from(node.get("id")?.as_u64()?).ok()?;
      let client = props
        .get("client.id")
        .and_then(|c| c.as_u64())
        .and_then(client_props);
      Some((id, props, client))
    })
    .collect();
  let own: Vec<u32> = streams
    .iter()
    .filter(|(_, props, _)| {
      pid_prop(Some(props), "application.process.id").is_some_and(|p| pids.contains(&p))
    })
    .map(|s| s.0)
    .collect();
  if !own.is_empty() {
    return own;
  }
  let by_client: Vec<u32> = streams
    .iter()
    .filter(|(_, _, client)| {
      ["application.process.id", "pipewire.sec.pid"]
        .iter()
        .filter_map(|k| pid_prop(*client, k))
        .any(|p| pids.contains(&p))
    })
    .map(|s| s.0)
    .collect();
  if !by_client.is_empty() {
    return by_client;
  }
  let named: Vec<u32> = streams
    .iter()
    .filter(|(_, props, client)| {
      [
        "application.name",
        "application.process.binary",
        "node.name",
      ]
      .iter()
      .any(|k| names_soloist(props.get(*k)) || names_soloist(client.and_then(|c| c.get(*k))))
    })
    .map(|s| s.0)
    .collect();
  if named.len() == 1 {
    named
  } else {
    Vec::new()
  }
}

/// The sink-input `index` that is Soloist's in `pactl -f json list sink-inputs` when the pid
/// property is missing: exactly one input naming Soloist (`application.name`,
/// `application.process.binary`, `node.name`), else none.
pub fn pactl_named(json: &str) -> Vec<u32> {
  let Ok(Value::Array(inputs)) = serde_json::from_str::<Value>(json) else {
    return Vec::new();
  };
  let named: Vec<u32> = inputs
    .iter()
    .filter(|input| {
      [
        "application.name",
        "application.process.binary",
        "node.name",
      ]
      .iter()
      .any(|k| names_soloist(input.pointer(&format!("/properties/{k}"))))
    })
    .filter_map(|input| input.get("index").and_then(|i| i.as_u64()))
    .filter_map(|i| u32::try_from(i).ok())
    .collect();
  if named.len() == 1 {
    named
  } else {
    Vec::new()
  }
}

/// `pactl`'s arguments to set sink-input `index` to `percent`.
pub fn pactl_set_args(index: u32, percent: u8) -> Vec<String> {
  vec![
    "set-sink-input-volume".into(),
    index.to_string(),
    format!("{percent}%"),
  ]
}

/// `wpctl`'s arguments to set node `id` to `percent`.
pub fn wpctl_set_args(id: u32, percent: u8) -> Vec<String> {
  vec![
    "set-volume".into(),
    id.to_string(),
    format!("{:.2}", f64::from(percent) / 100.0),
  ]
}

/// `pid` and its descendants (Linux: `/proc/<pid>/task/*/children`, a few levels deep).
pub fn family(pid: u32) -> Vec<u32> {
  let mut all = vec![pid];
  let mut next = 0;
  while next < all.len() && all.len() < 64 {
    let parent = all[next];
    next += 1;
    if let Ok(tasks) = std::fs::read_dir(format!("/proc/{parent}/task")) {
      for task in tasks.flatten() {
        let children = std::fs::read_to_string(task.path().join("children")).unwrap_or_default();
        all.extend(
          children
            .split_whitespace()
            .filter_map(|c| c.parse::<u32>().ok()),
        );
      }
    }
  }
  all.dedup();
  all
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
  /// A stream was found and the tool that set its volume exited successfully.
  Applied,
  NoStream,
  NoTool,
}

async fn output(program: &str, args: &[String]) -> Result<String, std::io::ErrorKind> {
  let mut command = tokio::process::Command::new(program);
  command
    .args(args)
    .stdin(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .kill_on_drop(true);
  match tokio::time::timeout(TIMEOUT, command.output()).await {
    Ok(Ok(out)) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
    Ok(Ok(_)) => Err(std::io::ErrorKind::Other),
    Ok(Err(e)) => Err(e.kind()),
    Err(_) => Err(std::io::ErrorKind::TimedOut),
  }
}

async fn run(pid: u32, percent: u8) -> Run {
  let pids = family(pid);
  let list = ["-f", "json", "list", "sink-inputs"].map(String::from);
  let mut tool_seen = false;
  let mut pactl_json = None;
  match output("pactl", &list).await {
    Ok(json) => {
      tool_seen = true;
      let found = pactl_matches(&json, &pids);
      let mut set = false;
      for index in &found {
        set |= output("pactl", &pactl_set_args(*index, percent))
          .await
          .is_ok();
      }
      if set {
        return Run::Applied;
      }
      pactl_json = Some(json);
    }
    Err(kind) => log::debug!("soloist stream volume: pactl failed: {kind:?}"),
  }
  match output("pw-dump", &[]).await {
    Ok(json) => {
      tool_seen = true;
      let found = pw_dump_choose(&json, &pids);
      let mut set = false;
      for id in &found {
        set |= output("wpctl", &wpctl_set_args(*id, percent)).await.is_ok();
      }
      if set {
        return Run::Applied;
      }
    }
    Err(kind) => log::debug!("soloist stream volume: pw-dump failed: {kind:?}"),
  }
  if let Some(json) = pactl_json {
    let mut set = false;
    for index in pactl_named(&json) {
      set |= output("pactl", &pactl_set_args(index, percent))
        .await
        .is_ok();
    }
    if set {
      return Run::Applied;
    }
  }
  if tool_seen {
    Run::NoStream
  } else {
    Run::NoTool
  }
}

/// Sets Soloist's stream to the linear amplitude `factor` on a background task. One run at a time;
/// a call while one is running is dropped (the controller asks again). The result lands in
/// [`status`] and the controller.
pub fn apply(pid: u32, factor: f32) {
  let Ok(handle) = tokio::runtime::Handle::try_current() else {
    return;
  };
  if BUSY.swap(true, Ordering::SeqCst) {
    return;
  }
  let percent = volume_for(factor);
  handle.spawn(async move {
    let code = match run(pid, percent).await {
      Run::Applied => 1,
      Run::NoStream => 2,
      Run::NoTool => 3,
    };
    RESULT_PID.store(pid, Ordering::SeqCst);
    RESULT.store(code, Ordering::SeqCst);
    BUSY.store(false, Ordering::SeqCst);
  });
}

/// Decides when [`apply`] runs: when the cap changes, when playback starts or the track changes,
/// while the stream is not found yet, and from a slow re-check while playing below 100.
#[derive(Debug, Default)]
pub struct Controller {
  /// The cap and track the stream was last set for (None until a run found the stream).
  applied: Option<(u8, Option<String>)>,
  last_try: Option<Instant>,
  pid: Option<u32>,
  misses: u8,
  was_playing: bool,
  /// The cap and track of the run in flight, taken as applied when it succeeds.
  pending: Option<(u8, Option<String>)>,
}

impl Controller {
  /// Tells which Soloist process is the engine now (None: none). A different one than before (a
  /// start, a restart) forgets everything: its stream is not set yet, so the window scales the
  /// volume again until a run confirms it. Called before [`Controller::due`].
  pub fn process(&mut self, pid: Option<u32>) {
    if self.pid != pid {
      self.pid = pid;
      self.applied = None;
      self.misses = 0;
      self.pending = None;
      RESULT.store(0, Ordering::SeqCst);
      STATUS.store(status_code(Status::Pending), Ordering::Relaxed);
    }
  }

  /// Whether to run now, given the cap (10..100), whether Soloist is the engine and playing, and
  /// the playing item. Takes the last run's result first.
  pub fn due(
    &mut self,
    now: Instant,
    soloist: bool,
    playing: bool,
    cap: u8,
    track: Option<&str>,
  ) -> bool {
    let code = RESULT.swap(0, Ordering::SeqCst);
    // A result made for another Soloist process than the current one is stale: drop it.
    // (0 = no pid recorded, never stored by `apply`; accepted.)
    let made_for = RESULT_PID.load(Ordering::SeqCst);
    let for_current = made_for == 0 || Some(made_for) == self.pid;
    let run = match code {
      _ if !for_current => None,
      1 => Some(Run::Applied),
      2 => Some(Run::NoStream),
      3 => Some(Run::NoTool),
      _ => None,
    };
    if let Some(run) = run {
      self.misses = if run == Run::NoStream {
        self.misses.saturating_add(1)
      } else {
        0
      };
      if run == Run::Applied {
        self.applied = self.pending.take();
      } else if status() == Status::Stream {
        // The stream is lost: ask again at once (and the window lowers the engine volume).
        self.applied = None;
      }
      STATUS.store(
        status_code(next_status(status(), run, self.misses)),
        Ordering::Relaxed,
      );
    }
    let started = playing && !self.was_playing;
    self.was_playing = playing;
    if !soloist || !playing {
      return false;
    }
    let since = self
      .last_try
      .map_or(Duration::MAX, |t| now.saturating_duration_since(t));
    let want = (cap, track.map(str::to_owned));
    let changed = self.applied.as_ref() != Some(&want);
    let go = if status() == Status::Unavailable {
      // No tool or no stream: look again now and then, only where a cap is in force.
      cap < 100 && since >= RECHECK
    } else if changed || started {
      since
        >= if self.misses > 0 {
          RETRY
        } else {
          Duration::ZERO
        }
    } else {
      cap < 100 && since >= RECHECK
    };
    if go && !BUSY.load(Ordering::SeqCst) {
      self.last_try = Some(now);
      self.pending = Some(want);
      return true;
    }
    false
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  static STATICS: std::sync::Mutex<()> = std::sync::Mutex::new(());

  const PACTL: &str = r#"[
    {"index":11,"properties":{"application.name":"player-a","application.process.id":"4242"}},
    {"index":12,"properties":{"application.name":"player-b","application.process.id":4300}},
    {"index":13,"properties":{"application.name":"no-pid"}}
  ]"#;

  #[test]
  fn pactl_matches_a_pid_given_as_a_string() {
    assert_eq!(pactl_matches(PACTL, &[4242]), vec![11]);
  }

  #[test]
  fn pactl_matches_a_pid_given_as_a_number() {
    assert_eq!(pactl_matches(PACTL, &[4300]), vec![12]);
  }

  #[test]
  fn pactl_matches_every_pid_of_the_family_and_skips_streams_without_the_property() {
    assert_eq!(pactl_matches(PACTL, &[4242, 4300]), vec![11, 12]);
  }

  #[test]
  fn pactl_finds_nothing_for_an_unknown_pid_or_bad_json() {
    assert!(pactl_matches(PACTL, &[1]).is_empty());
    assert!(pactl_matches("not json", &[4242]).is_empty());
    assert!(pactl_matches("{}", &[4242]).is_empty());
  }

  #[test]
  fn pw_dump_matches_only_playback_stream_nodes_with_the_pid() {
    let dump = r#"[
      {"id":50,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","application.process.id":4242}}},
      {"id":51,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Input/Audio","application.process.id":"4242"}}},
      {"id":52,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio"}}},
      {"id":53,"type":"PipeWire:Interface:Client","info":{"props":{"application.process.id":4242}}}
    ]"#;
    assert_eq!(pw_dump_matches(dump, &[4242]), vec![50]);
  }

  /// Anonymised: invented ids; a native PipeWire stream has no pid on the node, its client has.
  const DUMP_NATIVE: &str = r#"[
    {"id":30,"type":"PipeWire:Interface:Client","info":{"props":{"application.name":"player","application.process.id":700,"pipewire.sec.pid":700}}},
    {"id":31,"type":"PipeWire:Interface:Client","info":{"props":{"application.name":"other","application.process.id":800,"pipewire.sec.pid":800}}},
    {"id":60,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","client.id":30,"node.name":"x"}}},
    {"id":61,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","client.id":31,"node.name":"y"}}},
    {"id":62,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Input/Audio","client.id":30}}}
  ]"#;

  #[test]
  fn pw_dump_choose_falls_back_to_the_owning_clients_pid() {
    assert_eq!(pw_dump_choose(DUMP_NATIVE, &[700]), vec![60]);
    assert_eq!(pw_dump_choose(DUMP_NATIVE, &[800, 700]), vec![60, 61]);
    assert!(pw_dump_choose(DUMP_NATIVE, &[1]).is_empty());
  }

  #[test]
  fn pw_dump_choose_prefers_the_nodes_own_pid() {
    let dump = r#"[
      {"id":60,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","application.process.id":5}}},
      {"id":61,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","client.id":9}}},
      {"id":9,"type":"PipeWire:Interface:Client","info":{"props":{"pipewire.sec.pid":5}}}
    ]"#;
    assert_eq!(pw_dump_choose(dump, &[5]), vec![60]);
  }

  #[test]
  fn pw_dump_choose_matches_a_single_stream_by_name_and_refuses_two() {
    let one = r#"[
      {"id":30,"type":"PipeWire:Interface:Client","info":{"props":{"application.process.binary":"Soloist"}}},
      {"id":60,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","client.id":30}}},
      {"id":61,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","node.name":"other"}}}
    ]"#;
    assert_eq!(pw_dump_choose(one, &[1]), vec![60]);
    let two = r#"[
      {"id":60,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","node.name":"soloist"}}},
      {"id":61,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","application.name":"my soloist"}}}
    ]"#;
    assert!(pw_dump_choose(two, &[1]).is_empty());
  }

  #[test]
  fn pactl_named_needs_exactly_one_soloist_input() {
    let one = r#"[{"index":5,"properties":{"node.name":"Soloist"}},{"index":6,"properties":{"node.name":"cs"}}]"#;
    assert_eq!(pactl_named(one), vec![5]);
    let two = r#"[{"index":5,"properties":{"node.name":"soloist"}},{"index":6,"properties":{"application.process.binary":"soloist"}}]"#;
    assert!(pactl_named(two).is_empty());
    assert!(pactl_named("nope").is_empty());
  }

  #[test]
  fn a_result_for_an_old_soloist_pid_is_discarded() {
    let _guard = STATICS.lock().unwrap_or_else(|e| e.into_inner());
    RESULT.store(0, Ordering::SeqCst);
    STATUS.store(0, Ordering::Relaxed);
    BUSY.store(false, Ordering::SeqCst);
    let mut c = Controller::default();
    c.process(Some(20));
    RESULT_PID.store(10, Ordering::SeqCst);
    RESULT.store(1, Ordering::SeqCst);
    let _ = c.due(Instant::now(), true, false, 40, None);
    assert_eq!(status(), Status::Pending);
    RESULT_PID.store(0, Ordering::SeqCst);
  }

  #[test]
  fn the_command_lines_carry_the_index_and_the_percent() {
    assert_eq!(
      pactl_set_args(11, 25),
      ["set-sink-input-volume", "11", "25%"]
    );
    assert_eq!(wpctl_set_args(50, 25), ["set-volume", "50", "0.25"]);
  }

  #[test]
  fn the_tools_volume_is_the_cube_root_of_the_amplitude() {
    assert_eq!(volume_for(1.0), 100);
    assert_eq!(volume_for(0.125), 50);
    assert_eq!(volume_for(0.0), 0);
    assert_eq!(volume_for(f32::NAN), 100);
  }

  #[test]
  fn the_family_includes_the_pid_itself() {
    assert_eq!(family(u32::MAX), vec![u32::MAX]);
  }

  #[test]
  fn only_a_confirmed_apply_gives_the_stream_status() {
    use Status::*;
    assert_eq!(next_status(Pending, Run::Applied, 0), Stream);
    assert_eq!(next_status(Unavailable, Run::Applied, 0), Stream);
    // A miss drops a confirmed stream back at once; the fallback needs many in a row.
    assert_eq!(next_status(Stream, Run::NoStream, 1), Pending);
    assert_eq!(next_status(Pending, Run::NoStream, 1), Pending);
    assert_eq!(
      next_status(Pending, Run::NoStream, MISSES_BEFORE_FALLBACK),
      Unavailable
    );
    assert_eq!(next_status(Unavailable, Run::NoStream, 1), Unavailable);
    assert_eq!(next_status(Stream, Run::NoTool, 0), Unavailable);
  }

  /// The statics are shared, so the controller's decisions are tested in one sequence.
  #[test]
  fn the_controller_applies_on_change_and_rechecks_slowly() {
    let _guard = STATICS.lock().unwrap_or_else(|e| e.into_inner());
    RESULT_PID.store(0, Ordering::SeqCst);
    RESULT.store(0, Ordering::SeqCst);
    STATUS.store(0, Ordering::Relaxed);
    BUSY.store(false, Ordering::SeqCst);
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut c = Controller::default();
    c.process(Some(1));
    assert_eq!(status(), Status::Pending);
    // Not Soloist, or not playing: nothing.
    assert!(!c.due(t0, false, true, 40, Some("a")));
    assert!(!c.due(t0, true, false, 40, Some("a")));
    // Playback starts: apply at once.
    assert!(c.due(t0, true, true, 40, Some("a")));
    RESULT.store(1, Ordering::SeqCst);
    // Applied, nothing changed, inside the re-check window: quiet.
    assert!(!c.due(t0 + s(1), true, true, 40, Some("a")));
    assert_eq!(status(), Status::Stream);
    // The slow re-check at 5 s.
    assert!(c.due(t0 + s(5), true, true, 40, Some("a")));
    RESULT.store(1, Ordering::SeqCst);
    // A track change applies at once.
    assert!(c.due(t0 + s(6), true, true, 40, Some("b")));
    RESULT.store(1, Ordering::SeqCst);
    // A cap change applies at once, also back up to 100 (the restore).
    assert!(c.due(t0 + s(7), true, true, 100, Some("b")));
    RESULT.store(1, Ordering::SeqCst);
    // At cap 100, applied: no more work.
    assert!(!c.due(t0 + s(30), true, true, 100, Some("b")));
    // The stream is lost: back to pending at once, a retry follows.
    assert_eq!(status(), Status::Stream);
    assert!(c.due(t0 + s(31), true, true, 50, Some("b")));
    RESULT.store(2, Ordering::SeqCst);
    let _ = c.due(t0 + s(32), true, true, 50, Some("b"));
    assert_eq!(status(), Status::Pending);
    RESULT.store(1, Ordering::SeqCst);
    let _ = c.due(t0 + s(33), true, true, 50, Some("b"));
    assert_eq!(status(), Status::Stream);
    // A restarted Soloist (another pid) is unconfirmed again.
    c.process(Some(2));
    assert_eq!(status(), Status::Pending);
    // Misses retry fast and end in the fallback.
    assert!(c.due(t0 + s(40), true, true, 50, Some("b")));
    for i in 0..u64::from(MISSES_BEFORE_FALLBACK) {
      RESULT.store(2, Ordering::SeqCst);
      let _ = c.due(t0 + s(41 + i), true, true, 50, Some("b"));
    }
    assert_eq!(status(), Status::Unavailable);
    STATUS.store(0, Ordering::Relaxed);
  }
}
