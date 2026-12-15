//! The attach path against a fake Soloist: a WebSocket on loopback, the data-dir files, a fake
//! `systemctl` and a fake Soloist script. Never the real Soloist or the user's systemd.

use super::*;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex as StdMutex;
use tokio::net::TcpListener;

struct Fixture {
  dir: tempfile::TempDir,
  config: Config,
}

fn script(path: &Path, body: &str) {
  std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
  std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `soloist_pid`: what the fake `ctl status` reports; `spawn_lines`: what a spawn prints.
fn fixture(soloist_pid: u32, spawn_lines: &str, unit_state: &str) -> Fixture {
  let dir = tempfile::tempdir().unwrap();
  let root = dir.path();
  let soloist = root.join("soloist");
  script(
    &soloist,
    &format!(
      "echo \"$@\" >> {root}/calls\n\
       if [ \"$1\" = ctl ]; then echo 'running (pid {soloist_pid})'; exit 0; fi\n\
       if [ \"$1\" = setup-api-key ]; then cat > /dev/null; exit 0; fi\n\
       echo spawned >> {root}/spawned\n\
       {spawn_lines}\n\
       exec sleep 30",
      root = root.display()
    ),
  );
  let systemctl = root.join("systemctl");
  script(
    &systemctl,
    &format!(
      "echo \"$@\" >> {root}/systemctl.log\n\
       if [ \"$2\" = is-active ]; then echo {unit_state}; fi\n\
       exit 0",
      root = root.display()
    ),
  );
  let data_dir = root.join("data");
  std::fs::create_dir_all(&data_dir).unwrap();
  let config = Config {
    path: soloist,
    device_name: "dev".into(),
    key: super::super::auth::key_with(Some("secret".into()), None).unwrap(),
    data_dir,
    cache_dir: root.join("cache"),
    quality: 5,
    normalize: false,
    initial_volume: 80,
    startup_behavior: None,
    startup_shuffle: false,
    systemctl: Systemctl { program: systemctl },
    at_login: Some(true),
  };
  Fixture { dir, config }
}

/// A fake WebSocket Soloist: sends the login and a state, records what it receives.
async fn fake_socket(status: &'static str) -> (u16, Arc<StdMutex<Vec<String>>>) {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let port = listener.local_addr().unwrap().port();
  let received = Arc::new(StdMutex::new(Vec::new()));
  let log = received.clone();
  tokio::spawn(async move {
    while let Ok((stream, _)) = listener.accept().await {
      let log = log.clone();
      tokio::spawn(async move {
        let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
          return;
        };
        let state = format!(
          r#"{{"type":"playback_state","status":"{status}","volume":30,"is_active":true,"options":{{"shuffle":false,"repeat":"off"}}}}"#
        );
        let _ = ws
          .send(Message::Text(
            r#"{"type":"auth_state","logged_in":true,"is_active":true}"#.into(),
          ))
          .await;
        let _ = ws.send(Message::Text(state.into())).await;
        while let Some(Ok(message)) = ws.next().await {
          if let Message::Text(text) = message {
            log.lock().unwrap().push(text.to_string());
          }
        }
      });
    }
  });
  (port, received)
}

fn make_app() -> Arc<Mutex<App>> {
  let (tx, _rx) = std::sync::mpsc::channel();
  Arc::new(Mutex::new(App::new(
    tx,
    crate::core::user_config::UserConfig::new(),
    None,
  )))
}

async fn until<T>(
  mut probe: impl FnMut() -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<T>> + Send>>,
) -> T {
  for _ in 0..200 {
    if let Some(value) = probe().await {
      return value;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
  }
  panic!("timed out");
}

fn sleeper() -> std::process::Child {
  std::process::Command::new("sleep")
    .arg("30")
    .spawn()
    .unwrap()
}

async fn linked(app: &Arc<Mutex<App>>) -> Arc<SoloistLink> {
  let app = app.clone();
  until(move || {
    let app = app.clone();
    Box::pin(async move { app.lock().await.soloist_link() })
  })
  .await
}

fn calls(dir: &Path, file: &str) -> String {
  std::fs::read_to_string(dir.join(file)).unwrap_or_default()
}

#[tokio::test]
async fn attach_installs_a_link_without_spawning_and_close_leaves_the_process_alive() {
  let mut service_soloist = sleeper();
  let fx = fixture(service_soloist.id(), "", "active");
  let (port, received) = fake_socket("paused").await;
  let data = &fx.config.data_dir;
  std::fs::write(data.join("soloist.pid"), service_soloist.id().to_string()).unwrap();
  std::fs::write(data.join(".device_id"), "dev-1\n").unwrap();
  std::fs::write(data.join("ws.port"), port.to_string()).unwrap();
  std::fs::write(
    data.join(service::EVENTS_FILE),
    "I [/f:1 ] waiting for login\nI [/f:2 ] ready, device_name=dev device_id=dev-1\ncodec: flac\nsample rate: 44100\n",
  )
  .unwrap();

  let app = make_app();
  let shared = Arc::new(Shared::default());
  let task = {
    let (app, shared) = (app.clone(), shared.clone());
    let config = fx.config.clone();
    tokio::spawn(async move { supervise(&app, &config, &shared).await })
  };
  let link = linked(&app).await;
  assert_eq!(link.device_id(), "dev-1");
  assert_eq!(shared.mode.load(Ordering::SeqCst), MODE_ATTACHED);
  assert!(
    !fx.dir.path().join("spawned").exists(),
    "attach must not spawn"
  );
  // The replayed quality line reached the badge; the stale pairing wait did not show.
  let l = link.clone();
  until(move || {
    let l = l.clone();
    Box::pin(async move { l.quality() })
  })
  .await;
  assert!(app.lock().await.soloist_pairing_device().is_none());
  // Not playing: the saved volume goes out once, capped by `start_volume`.
  let sent = received.clone();
  until(move || {
    let sent = sent.clone();
    Box::pin(async move {
      sent
        .lock()
        .unwrap()
        .iter()
        .find(|text| text.contains("set_volume"))
        .cloned()
    })
  })
  .await;

  stop_with(&shared, Duration::from_secs(3), Some(true)).await;
  let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
  assert!(received
    .lock()
    .unwrap()
    .iter()
    .any(|text| text.contains("deactivate")));
  assert!(
    service_soloist.try_wait().unwrap().is_none(),
    "closing must leave the service's Soloist running"
  );
  let log = calls(fx.dir.path(), "systemctl.log");
  assert!(!log.contains("stop") && !log.contains("start"), "{log}");
  assert!(!data.join(CHILD_PID).exists());
  assert!(
    data.join("soloist.pid").exists(),
    "the service's files stay"
  );
  service_soloist.kill().unwrap();
  let _ = service_soloist.wait();
}

#[tokio::test]
async fn attach_leaves_music_that_is_already_playing_alone() {
  let mut service_soloist = sleeper();
  let fx = fixture(service_soloist.id(), "", "active");
  let (port, received) = fake_socket("playing").await;
  let data = &fx.config.data_dir;
  std::fs::write(data.join("soloist.pid"), service_soloist.id().to_string()).unwrap();
  std::fs::write(data.join(".device_id"), "dev-1").unwrap();
  std::fs::write(data.join("ws.port"), port.to_string()).unwrap();
  let app = make_app();
  let shared = Arc::new(Shared::default());
  let config = fx.config.clone();
  let task = {
    let (app, shared) = (app.clone(), shared.clone());
    tokio::spawn(async move { supervise(&app, &config, &shared).await })
  };
  let link = linked(&app).await;
  let l = link.clone();
  until(move || {
    let l = l.clone();
    Box::pin(async move { l.snapshot().status.is_playing().then_some(()) })
  })
  .await;
  tokio::time::sleep(Duration::from_millis(400)).await;
  assert!(
    !received
      .lock()
      .unwrap()
      .iter()
      .any(|text| text.contains("set_volume")),
    "a playing Soloist keeps its volume"
  );
  stop_with(&shared, Duration::from_secs(3), Some(true)).await;
  let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
  service_soloist.kill().unwrap();
  let _ = service_soloist.wait();
}

#[tokio::test]
async fn an_own_child_gives_way_to_the_service_at_close_and_restart_does_not() {
  let (port, _received) = fake_socket("paused").await;
  // Unit inactive: nothing to attach to, so the window spawns its own child.
  let fx = fixture(
    0,
    &format!(
      "echo 'I [/f:1 ] ready, device_name=dev device_id=dev-2'\n\
       echo 'I [/f:2 ] api: websocket server listening on 127.0.0.1:{port}'"
    ),
    "inactive",
  );
  let app = make_app();
  let shared = Arc::new(Shared::default());
  let config = fx.config.clone();
  let task = {
    let (app, shared) = (app.clone(), shared.clone());
    tokio::spawn(async move { supervise(&app, &config, &shared).await })
  };
  let link = linked(&app).await;
  assert_eq!(link.device_id(), "dev-2");
  assert_eq!(shared.mode.load(Ordering::SeqCst), MODE_OWN);
  assert!(fx.dir.path().join("spawned").exists());

  // A restart (engine change) never starts the unit.
  assert!(stop_for_restart_with(&shared, Duration::from_secs(5)).await);
  let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
  assert!(!calls(fx.dir.path(), "systemctl.log").contains("start"));
}

#[tokio::test]
async fn closing_an_own_child_starts_the_unit_without_waiting() {
  let (port, _received) = fake_socket("paused").await;
  let fx = fixture(
    0,
    &format!(
      "echo 'I [/f:1 ] ready, device_name=dev device_id=dev-2'\n\
       echo 'I [/f:2 ] api: websocket server listening on 127.0.0.1:{port}'"
    ),
    "inactive",
  );
  let app = make_app();
  let shared = Arc::new(Shared::default());
  let config = fx.config.clone();
  let task = {
    let (app, shared) = (app.clone(), shared.clone());
    tokio::spawn(async move { supervise(&app, &config, &shared).await })
  };
  linked(&app).await;
  stop_with(&shared, Duration::from_secs(5), Some(true)).await;
  let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
  assert!(
    calls(fx.dir.path(), "systemctl.log").contains("start --no-block spotagui-soloist.service")
  );
}
