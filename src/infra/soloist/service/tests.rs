use super::*;
use std::os::unix::fs::PermissionsExt;

fn script(path: &Path, body: &str) {
  std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
  std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn the_unit_names_the_binary_quoted_and_carries_no_key() {
  let text = unit_text(Path::new("/opt/my apps/spotagui")).unwrap();
  assert!(text.contains("ExecStart=\"/opt/my apps/spotagui\" --soloist-service\n"));
  assert!(text.contains("Restart=on-failure\n"));
  assert!(text.contains("RestartPreventExitStatus=10\n"));
  assert!(text.contains("RestartSec=") && text.contains("StartLimitBurst="));
  assert!(text.contains("WantedBy=default.target\n"));
  // Ordered after the audio session, never required by it.
  assert!(text.contains("After=pipewire.service pipewire-pulse.service pulseaudio.service\n"));
  assert!(!text.contains("Requires=") && !text.contains("Wants=") && !text.contains("BindsTo="));
  let lower = text.to_lowercase();
  assert!(!lower.contains("key") && !lower.contains("secret") && !lower.contains("-k "));
}

#[test]
fn exec_start_escapes_what_systemd_would_read_as_syntax() {
  assert_eq!(quote_exec("/a b/c"), "\"/a b/c\"");
  assert_eq!(quote_exec("/100%/x"), "\"/100%%/x\"");
  assert_eq!(quote_exec("/q\"u\\o$te"), "\"/q\\\"u\\\\o$$te\"");
  for path in ["/a b/c", "/100%/x", "/q\"u\\o$te", "/plain"] {
    let text = unit_text(Path::new(path)).unwrap();
    assert_eq!(exec_path(&text).as_deref(), Some(path), "{path}");
  }
}

#[test]
fn a_path_that_is_not_utf8_gets_no_unit() {
  use std::os::unix::ffi::OsStrExt;
  assert!(unit_text(Path::new(std::ffi::OsStr::from_bytes(b"/x\xff"))).is_none());
}

#[test]
fn the_unit_is_refreshed_when_missing_or_moved_but_a_dev_build_never_overwrites_an_install() {
  let installed = Path::new("/usr/bin/spotagui");
  let dev = Path::new("/home/u/code/target/debug/spotagui");
  let unit = unit_text(installed).unwrap();
  let exists = |path: &Path| path == installed;
  assert_eq!(refresh_decision(None, installed, exists), Refresh::Rewrite);
  assert_eq!(
    refresh_decision(Some(&unit), installed, exists),
    Refresh::Keep
  );
  // The binary moved.
  let moved = Path::new("/opt/spotagui");
  assert_eq!(
    refresh_decision(Some(&unit), moved, exists),
    Refresh::Rewrite
  );
  // A cargo build keeps the installed unit while the installed binary exists ...
  assert_eq!(refresh_decision(Some(&unit), dev, exists), Refresh::Keep);
  // ... and takes over when it is gone.
  assert_eq!(
    refresh_decision(Some(&unit), dev, |_| false),
    Refresh::Rewrite
  );
  // An older unit text from the same binary is rewritten.
  let older = unit.replace("RestartSec=10", "RestartSec=1");
  assert_eq!(
    refresh_decision(Some(&older), installed, exists),
    Refresh::Rewrite
  );
}

#[test]
fn cargo_target_folders_are_recognised() {
  assert!(in_cargo_target(Path::new("/x/target/release/spotagui")));
  assert!(in_cargo_target(Path::new("/x/target/debug/deps/spotagui")));
  assert!(!in_cargo_target(Path::new(
    "/usr/local/target-practice/spotagui"
  )));
  assert!(!in_cargo_target(Path::new("/home/u/target/bin/spotagui")));
}

#[test]
fn attach_wait_or_spawn() {
  let budget = ATTACH_BUDGET;
  let short = Duration::from_secs(1);
  use UnitState::*;
  // Setting off: never attach, and never touch the unit.
  assert_eq!(
    decide(false, true, Active, short, budget),
    Step::Spawn { stop_unit: false }
  );
  // The service's Soloist is up.
  assert_eq!(decide(true, true, Active, short, budget), Step::Attach);
  assert_eq!(decide(true, true, Activating, short, budget), Step::Attach);
  // The unit is coming up: wait, within the budget.
  assert_eq!(decide(true, false, Activating, short, budget), Step::Wait);
  assert_eq!(decide(true, false, Active, short, budget), Step::Wait);
  // Out of budget: stop the unit and spawn.
  assert_eq!(
    decide(true, false, Active, budget, budget),
    Step::Spawn { stop_unit: true }
  );
  // The unit is not running: spawn at once, even if a Soloist holds the folder (not ours).
  assert_eq!(
    decide(true, false, Inactive, short, budget),
    Step::Spawn { stop_unit: false }
  );
  assert_eq!(
    decide(true, true, Inactive, short, budget),
    Step::Spawn { stop_unit: false }
  );
}

#[test]
fn only_a_child_the_window_spawned_gives_way_to_the_service_at_close() {
  assert!(start_unit_at_close(true, true));
  assert!(!start_unit_at_close(true, false));
  assert!(!start_unit_at_close(false, true));
}

#[test]
fn the_service_leaves_quietly_when_it_cannot_work() {
  assert!(service_verdict(true, true, true).is_ok());
  assert!(service_verdict(false, true, true).is_err());
  assert!(service_verdict(true, false, true).is_err());
  assert!(service_verdict(true, true, false).is_err());
}

#[test]
fn the_row_needs_a_systemd_user_manager() {
  let dir = tempfile::tempdir().unwrap();
  assert!(!available_with(None));
  assert!(!available_with(Some(dir.path())));
  std::fs::create_dir(dir.path().join("systemd")).unwrap();
  assert!(available_with(Some(dir.path())));
}

#[test]
fn the_events_file_gets_redacted_event_lines_only() {
  let key = "s3cret-key";
  assert_eq!(
    event_line("I [/f:1 ] logged in as alice key s3cret-key", key).as_deref(),
    Some("I [/f:1 ] logged in as *** key ***")
  );
  assert_eq!(
    event_line("I [/f:1 ] ready, device_name=x device_id=abc", key).as_deref(),
    Some("I [/f:1 ] ready, device_name=x device_id=abc")
  );
  // Chatter, argv-like lines and the key itself are not events.
  assert_eq!(
    event_line("I [/f:1 ] spawned with -k s3cret-key -D /data", key),
    None
  );
  assert_eq!(event_line("I [/f:1 ] session: alice connected", key), None);
  assert_eq!(event_line("", key), None);
}

#[test]
fn a_late_window_does_not_replay_a_pairing_wait_that_login_answered() {
  let waiting = LogEvent::WaitingForLogin;
  let ready = LogEvent::Ready {
    device_id: "d".into(),
  };
  let codec = LogEvent::Codec("flac".into());
  assert_eq!(
    replay(vec![waiting.clone(), ready.clone(), codec.clone()]),
    vec![ready.clone(), codec.clone()]
  );
  assert_eq!(
    replay(vec![ready.clone(), waiting.clone()]),
    vec![ready.clone(), waiting.clone()]
  );
  assert_eq!(replay(vec![waiting.clone()]), vec![waiting.clone()]);
  assert!(logged_in_by_events(&[waiting.clone(), LogEvent::LoggedIn]));
  assert!(!logged_in_by_events(&[ready, waiting]));
  assert!(!logged_in_by_events(&[]));
}

#[test]
fn new_lines_are_read_once_and_a_restarted_file_from_the_start() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("events");
  std::fs::write(&path, "one\ntwo\npart").unwrap();
  let (text, offset) = read_new(&path, 0);
  assert_eq!(text, "one\ntwo\n");
  std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
  let (text, offset) = read_new(&path, offset);
  assert_eq!(text, "three\n");
  // The service restarted and truncated the file.
  std::fs::write(&path, "x\n").unwrap();
  assert_eq!(read_new(&path, offset), ("x\n".to_string(), 2));
  assert_eq!(read_new(&dir.path().join("none"), 5), (String::new(), 5));
}

#[test]
fn systemctl_calls_write_enable_and_disable_the_unit() {
  let dir = tempfile::tempdir().unwrap();
  let fake = dir.path().join("systemctl");
  script(
    &fake,
    &format!("echo \"$@\" >> {}/log\nexit 0", dir.path().display()),
  );
  let ctl = Systemctl { program: fake };
  let units = dir.path().join("units");
  ctl.enable(&units, Path::new("/opt/spotagui")).unwrap();
  assert!(std::fs::read_to_string(units.join(UNIT))
    .unwrap()
    .contains("--soloist-service"));
  ctl.disable(&units).unwrap();
  assert!(!units.join(UNIT).exists());
  let log = std::fs::read_to_string(dir.path().join("log")).unwrap();
  let lines: Vec<&str> = log.lines().collect();
  // Enable never starts the unit now: the window's own child is running.
  assert_eq!(
    &lines[..2],
    [
      "--user daemon-reload",
      "--user enable spotagui-soloist.service"
    ]
  );
  assert!(!log.contains("--now") && !lines[..2].iter().any(|l| l.contains("start")));
  assert!(lines.contains(&"--user stop spotagui-soloist.service"));
  assert!(lines.contains(&"--user disable spotagui-soloist.service"));
}

#[test]
fn a_failing_systemctl_gives_its_message() {
  let dir = tempfile::tempdir().unwrap();
  let fake = dir.path().join("systemctl");
  script(&fake, "echo 'Failed to connect to bus' >&2\nexit 1");
  let ctl = Systemctl { program: fake };
  let error = ctl
    .enable(dir.path(), Path::new("/opt/spotagui"))
    .unwrap_err();
  assert_eq!(error, "Failed to connect to bus");
  assert_eq!(
    Systemctl {
      program: dir.path().join("missing")
    }
    .state(),
    UnitState::Inactive
  );
}

#[test]
fn the_unit_state_comes_from_is_active() {
  let dir = tempfile::tempdir().unwrap();
  for (said, state) in [
    ("active", UnitState::Active),
    ("activating", UnitState::Activating),
    ("failed", UnitState::Inactive),
    ("inactive", UnitState::Inactive),
  ] {
    let fake = dir.path().join("systemctl");
    script(&fake, &format!("echo {said}\nexit 3"));
    assert_eq!(Systemctl { program: fake }.state(), state, "{said}");
  }
}

#[tokio::test]
async fn the_service_runner_writes_events_only_and_returns_the_exit_code() {
  let dir = tempfile::tempdir().unwrap();
  let root = dir.path();
  let soloist = root.join("soloist");
  script(
    &soloist,
    &format!(
      "if [ \"$1\" = ctl ]; then echo 'not running'; exit 0; fi\n\
       if [ \"$1\" = setup-api-key ]; then cat > /dev/null; exit 0; fi\n\
       echo \"$@\" > {root}/argv\n\
       echo 'I [/f:1 ] ready, device_name=dev device_id=abc'\n\
       echo 'argv-ish line with secret-key'\n\
       echo 'I [/f:2 ] logged in as bob'\n\
       exit 10",
      root = root.display()
    ),
  );
  let config = Config {
    path: soloist,
    device_name: "dev".into(),
    key: super::super::auth::key_with(Some("secret-key".into()), None).unwrap(),
    data_dir: root.join("data"),
    cache_dir: root.join("cache"),
    quality: 5,
    normalize: false,
    initial_volume: 50,
    startup_behavior: None,
    startup_shuffle: false,
    systemctl: Systemctl::default(),
    at_login: None,
  };
  let code = run_child(&config, std::future::pending()).await;
  // Soloist's "expired" code passes through, so the unit does not restart on it.
  assert_eq!(code, EXPIRED_EXIT);
  let events = std::fs::read_to_string(config.data_dir.join(EVENTS_FILE)).unwrap();
  assert_eq!(
    events,
    "I [/f:1 ] ready, device_name=dev device_id=abc\nI [/f:2 ] logged in as ***\n"
  );
  assert!(!config.data_dir.join(".spotatui-child.pid").exists());
  // The key went through `setup-api-key`, not argv.
  assert!(!std::fs::read_to_string(root.join("argv"))
    .unwrap()
    .contains("secret-key"));
}

#[tokio::test]
async fn a_second_start_truncates_the_events_and_a_shutdown_stops_the_child() {
  let dir = tempfile::tempdir().unwrap();
  let root = dir.path();
  let soloist = root.join("soloist");
  script(
    &soloist,
    "if [ \"$1\" = ctl ]; then echo 'not running'; exit 0; fi\n\
     if [ \"$1\" = setup-api-key ]; then cat > /dev/null; exit 0; fi\n\
     echo 'I [/f:1 ] waiting for login'\n\
     exec sleep 30",
  );
  let data_dir = root.join("data");
  std::fs::create_dir_all(&data_dir).unwrap();
  std::fs::write(data_dir.join(EVENTS_FILE), "old line\n").unwrap();
  let config = Config {
    path: soloist,
    device_name: "dev".into(),
    key: super::super::auth::key_with(Some("k".into()), None).unwrap(),
    data_dir: data_dir.clone(),
    cache_dir: root.join("cache"),
    quality: 5,
    normalize: false,
    initial_volume: 50,
    startup_behavior: None,
    startup_shuffle: false,
    systemctl: Systemctl::default(),
    at_login: None,
  };
  let code = run_child(&config, async {
    tokio::time::sleep(Duration::from_millis(800)).await;
  })
  .await;
  assert_eq!(code, 0);
  let events = std::fs::read_to_string(data_dir.join(EVENTS_FILE)).unwrap();
  assert_eq!(events, "I [/f:1 ] waiting for login\n");
}
