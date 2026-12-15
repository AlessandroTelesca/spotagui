//! The Soloist engine's bring-up: the session gate, the binary, the key, then the supervisor.

use std::sync::Arc;

use tokio::sync::Mutex;

use super::{auth, service, supervisor, Notice};
use crate::core::app::App;
use crate::core::user_config::{BehaviorConfig, StartupBehavior};

pub(crate) struct SoloistStart {
  pub soloist_path: Option<String>,
  pub device_name: String,
  pub quality: u8,
  pub normalize: bool,
  pub initial_volume: u8,
  pub startup_behavior: Option<StartupBehavior>,
  pub startup_shuffle: bool,
  pub at_login: bool,
}

impl SoloistStart {
  pub(crate) fn from_behavior(
    behavior: &BehaviorConfig,
    initial_volume: u8,
    startup_behavior: Option<StartupBehavior>,
    startup_shuffle: bool,
  ) -> Self {
    service::set_enabled(behavior.soloist_at_login);
    Self {
      soloist_path: behavior.soloist_path.clone(),
      device_name: behavior.streaming_device_name.clone(),
      quality: behavior.soloist_audio_quality.enumeration(),
      normalize: behavior.normalize_volume,
      initial_volume,
      startup_behavior,
      startup_shuffle,
      at_login: behavior.soloist_at_login,
    }
  }
}

/// Stop a running Soloist, then start the engine the settings name, with the saved key.
pub(crate) async fn apply_engine(app: Arc<Mutex<App>>) {
  if !supervisor::stop_for_restart(std::time::Duration::from_secs(5)).await {
    log::warn!("soloist: the old engine did not stop; not switching");
    return;
  }
  let start = app.lock().await.apply_playback_engine();
  if let Some(start) = start {
    deferred_soloist_startup(app, start);
  }
}

/// Runs after the first frame, like librespot's deferred start.
pub(crate) fn deferred_soloist_startup(app: Arc<Mutex<App>>, start: SoloistStart) {
  tokio::spawn(async move {
    if let Err(unavailable) = crate::infra::spotify::session::current().await {
      log::info!("soloist: not started: {}", unavailable.message());
      app.lock().await.soloist_failed(None);
      return;
    }
    let Some(path) = start.soloist_path else {
      app.lock().await.soloist_failed(Some(Notice::PathUnset));
      return;
    };
    let Some(key) = auth::current_key() else {
      let file = crate::core::paths::soloist_credentials_path().unwrap_or_default();
      app
        .lock()
        .await
        .soloist_failed(Some(Notice::KeyMissing(file)));
      return;
    };
    let (Some(data_dir), Some(cache_dir)) = (
      crate::core::paths::soloist_data_dir(),
      crate::core::paths::soloist_cache_dir(),
    ) else {
      app
        .lock()
        .await
        .soloist_failed(Some(Notice::StartFailed("no state directory".to_string())));
      return;
    };
    if start.at_login {
      refresh_unit();
    }
    supervisor::start(
      app,
      supervisor::Config {
        path: path.into(),
        device_name: start.device_name,
        key,
        data_dir,
        cache_dir,
        quality: start.quality,
        normalize: start.normalize,
        initial_volume: start.initial_volume,
        startup_behavior: start.startup_behavior,
        startup_shuffle: start.startup_shuffle,
        systemctl: service::Systemctl::default(),
        at_login: None,
      },
    );
  });
}

/// With the setting on, bring the unit in line with this binary (it may have moved).
fn refresh_unit() {
  let (Some(dir), Ok(exe)) = (service::unit_dir(), std::env::current_exe()) else {
    return;
  };
  if !service::available() {
    return;
  }
  tokio::task::spawn_blocking(move || {
    if let Err(error) = service::Systemctl::default().refresh(&dir, &exe) {
      log::warn!("soloist service: could not refresh the unit: {error}");
    }
  });
}

/// "Start Soloist at login" changed (an `IoEvent`): write and enable the unit, or stop, disable
/// and remove it. A failure turns the setting back off with an error message.
pub(crate) async fn apply_at_login(app: Arc<Mutex<App>>, on: bool) {
  let (Some(dir), Ok(exe)) = (service::unit_dir(), std::env::current_exe()) else {
    app
      .lock()
      .await
      .soloist_at_login_failed("no config folder or program path");
    return;
  };
  let ctl = service::Systemctl::default();
  let result = if on {
    service::off_thread(move || ctl.enable(&dir, &exe)).await
  } else {
    // Attached, the restart stops the unit's Soloist (and is the hand-over below); the unit is
    // disabled after it.
    let was_attached = supervisor::attached();
    if was_attached && !supervisor::stop_for_restart(std::time::Duration::from_secs(5)).await {
      log::warn!("soloist service: the supervisor did not stop");
    }
    let result = service::off_thread(move || ctl.disable(&dir)).await;
    if was_attached {
      let start = app.lock().await.soloist_start_now();
      if let Some(start) = start {
        deferred_soloist_startup(Arc::clone(&app), start);
      }
    }
    result
  };
  match result {
    Some(Err(error)) if on => app.lock().await.soloist_at_login_failed(&error),
    Some(Err(error)) => log::warn!("soloist service: {error}"),
    _ => {}
  }
}
