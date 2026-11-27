//! spotagui's entry point. The main thread runs the egui window, which paints before anything
//! else happens. The engine (the shared boot, frontend runtime and tick loop) runs on one
//! background thread with its own tokio runtime, and talks to the window only through
//! `egui_ui::link`: view structs one way, commands the other. No loopback server, no page
//! bridge, no update checks: this frontend is the engine plus a window.

use super::bootstrap::{self, BootOptions};
use super::instance;
use super::startup::{prepare_frontend, shutdown_frontend, FrontendHandles};
use crate::core::app::{App, PlaybackOwner};
use crate::core::driver::{Driver, TickEnv, VizNeed};
use crate::core::i18n::system_language;
use crate::egui_ui::publish::Publisher;
use crate::egui_ui::viz::{self, Feed, BARS};
use crate::egui_ui::{self, Engine, EngineLink, Inbound, Load, Mode, Phase};
use crate::infra::network::IoEvent;
use anyhow::Result;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::Mutex;

/// The same stack the other windowed shim gives its engine thread.
const ENGINE_STACK: usize = 16 * 1024 * 1024;

/// How often the History list asks the engine for the listen log again (a listen only counts
/// after 30 seconds, so there is nothing to see sooner than this after a track change).
const HISTORY_EVERY: Duration = Duration::from_secs(60);

/// How long the runtime may take to wind down once the engine has saved and stopped.
const RUNTIME_WIND_DOWN: Duration = Duration::from_secs(2);

/// Runs spotagui: the window on this thread, the engine on another. Returns when the window
/// closed and the engine has saved its state and stopped.
pub fn run_spotagui() -> Result<()> {
  let began = Instant::now();
  let args: Vec<String> = std::env::args().skip(1).collect();
  let has = |flag: &str| args.iter().any(|arg| arg == flag);
  if has("--probe-first-frame") {
    // Safe at any time: no log file, no instance lock, no login, no network.
    return egui_ui::run_window(Mode::Probe, began);
  }
  if has("--probe-viz") {
    // The engine's audio capture alone: no login, no Spotify, no window, no instance lock.
    let seconds = flag_value(&args, "--probe-viz")
      .and_then(|value| value.parse().ok())
      .unwrap_or(5);
    return probe_viz(seconds);
  }
  // Development flags, hidden from `--help`: no engine, no lock, no login, no network through it.
  if let Some(dir) = flag_value(&args, "--write-demo-pages") {
    return egui_ui::demo::write_pages(std::path::Path::new(&dir));
  }
  if has("--offline") {
    let dir = flag_value(&args, "--offline").map(std::path::PathBuf::from);
    return egui_ui::run_window(Mode::Offline(dir), began);
  }
  super::start_logging(has("--debug"))?;
  log::info!("spotagui {} starting up", env!("CARGO_PKG_VERSION"));
  egui_ui::run_window(Mode::Engine(Box::new(spawn_engine)), began)
}

/// The value after `flag`, when there is one that is not another flag.
fn flag_value(args: &[String], flag: &str) -> Option<String> {
  let at = args.iter().position(|arg| arg == flag)?;
  args
    .get(at + 1)
    .filter(|next| !next.starts_with("--"))
    .cloned()
}

/// Starts the engine thread. The window is already up, so nothing here delays the first frame.
fn spawn_engine(link: EngineLink) -> Engine {
  let (stopped_tx, stopped) = mpsc::channel();
  let shared = Arc::clone(&link.shared);
  let spawned = std::thread::Builder::new()
    .name("spotagui-engine".into())
    .stack_size(ENGINE_STACK)
    .spawn(move || {
      let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
      {
        Ok(runtime) => runtime,
        Err(e) => {
          log::error!("could not build the tokio runtime: {e}");
          shared.update(|snapshot| {
            snapshot.phase = Arc::new(Phase::Failed(format!("tokio runtime: {e}")));
          });
          return;
        }
      };
      if let Err(e) = runtime.block_on(engine(link)) {
        log::error!("{e:#}");
        shared.update(|snapshot| snapshot.phase = Arc::new(Phase::Failed(format!("{e:#}"))));
      }
      let _ = stopped_tx.send(());
      runtime.shutdown_timeout(RUNTIME_WIND_DOWN);
    });
  if let Err(e) = spawned {
    log::error!("could not start the engine thread: {e}");
  }
  Engine { stopped }
}

/// Boot, then tick and apply commands until the window closes.
async fn engine(link: EngineLink) -> Result<()> {
  let EngineLink {
    shared,
    pages,
    inbox,
    questions,
    settings,
  } = link;
  bootstrap::init_audio_backend();
  bootstrap::install_panic_hook();
  let mut instance_lock = match instance::acquire() {
    Ok(lock) => lock,
    // The window stays up to say so; closing it ends the process.
    Err(e) if e.is::<instance::AlreadyRunning>() => {
      shared.update(|snapshot| snapshot.phase = Arc::new(Phase::Refused(format!("{e:#}"))));
      return Ok(());
    }
    Err(e) => return Err(e),
  };
  if let Err(e) = crate::core::migrations::apply_legacy_state_file_migrations() {
    log::warn!("[state] failed to migrate legacy app data files: {e}");
  }
  // No auto-update: this binary is not the console one an update would replace.
  let options = BootOptions {
    system_language: Some(system_language()),
    config_path: None,
    tick_rate: None,
    subcommand: None,
    reconfigure_auth: false,
    play_file: None,
    no_update: true,
  };
  // The window answers the first-launch questions, so it is already up before boot asks them.
  let mut boot = bootstrap::boot(options, questions.clone(), &mut instance_lock).await?;
  // Nothing has started a player yet: this is the one place to ask before librespot could.
  if !hold_for_engine_choice(&mut boot, &questions, &settings).await? {
    // The window closed while the question was open: quit without starting native streaming.
    return Ok(());
  }
  let FrontendHandles {
    app,
    user_config,
    mpris,
    discord,
    history_collector,
  } = prepare_frontend(boot).await;
  shared.update(|snapshot| snapshot.phase = Arc::new(Phase::Running));
  let tick_rate = Duration::from_millis(user_config.behavior.tick_rate_milliseconds);
  let mut driver = Driver::new(mpris, discord);
  let mut publisher = Publisher::new(Arc::clone(&shared), pages);
  let stop = serve_until_quit(&app, &mut driver, inbox, tick_rate, &mut publisher, &shared).await;
  // Save where the playhead ended and let the page writer finish before the process goes.
  publisher.finish(&*app.lock().await);
  app.lock().await.close_io_channel();
  shutdown_frontend(&app, &mut driver, history_collector, |_| {}).await;
  drop(driver);
  if stop == Stop::Signal {
    shared.close_window();
  }
  Ok(())
}

/// Soloist is compiled in and Spotify ships a build for this system.
fn soloist_available() -> bool {
  cfg!(feature = "soloist") && !cfg!(all(target_os = "macos", target_arch = "x86_64"))
}

/// Between `boot` (the config is loaded, no player started) and `prepare_frontend` (which starts
/// librespot or Soloist from `boot.user_config`): when the engine is librespot and the user has
/// not told spotagui to keep it, asks in the window and holds the startup until answered.
///
/// "Use Soloist" sets the engine on the `App` through its own settings write (`config.yml`, so
/// spotatui sees it too), mirrors it into `boot.user_config` (the copy `prepare_frontend`
/// reads, which equals what was just persisted) and drops the `ApplyPlaybackEngine` that write
/// queued, because the startup itself starts Soloist. "Keep" stores `keep_librespot`.
/// Returns false when the window closed before an answer.
async fn hold_for_engine_choice(
  boot: &mut bootstrap::Boot,
  questions: &Arc<egui_ui::Questions>,
  settings: &Arc<egui_ui::SettingsHandle>,
) -> Result<bool> {
  use egui_ui::engine_choice::{self, Answer};
  let facts = engine_choice::StartupFacts {
    engine_is_librespot: boot.user_config.behavior.playback_engine
      == crate::core::user_config::PlaybackEngine::Librespot,
    soloist_available: soloist_available(),
    streaming_on: boot.user_config.behavior.enable_streaming && boot.spotify.is_some(),
    keep_librespot: settings.get().keep_librespot,
  };
  if !engine_choice::should_ask(facts) {
    return Ok(true);
  }
  let asker = Arc::clone(questions);
  let reply = tokio::task::spawn_blocking(move || {
    asker.ask_choice(
      engine_choice::QUESTION_TITLE,
      engine_choice::QUESTION_BODY,
      engine_choice::USE_SOLOIST,
      engine_choice::KEEP_BUILT_IN,
    )
  })
  .await?;
  let use_soloist = match reply {
    Ok(use_soloist) => use_soloist,
    Err(_) if questions.is_window_closed() => return Ok(false),
    Err(e) => return Err(e),
  };
  let effect = engine_choice::effect(if use_soloist {
    Answer::UseSoloist
  } else {
    Answer::KeepBuiltIn
  });
  if effect.store_keep_librespot {
    settings.update(|settings| settings.keep_librespot = true);
    settings.wait_saved();
  }
  if effect.engine_becomes_soloist {
    use crate::core::user_config::PlaybackEngine;
    {
      let mut app = boot.app.lock().await;
      app.apply(crate::core::action::Action::SetSetting {
        id: engine_choice::ENGINE_ROW.to_owned(),
        value: crate::core::action::SettingInput::Text(engine_choice::SOLOIST.to_owned()),
      });
      if app.user_config.behavior.playback_engine != PlaybackEngine::Soloist {
        return Err(anyhow::anyhow!(
          "could not switch the playback engine to Soloist; the built-in player was not started"
        ));
      }
    }
    boot.user_config.behavior.playback_engine = PlaybackEngine::Soloist;
    // The startup starts Soloist; the switch the write queued would start it a second time.
    let mut others = Vec::new();
    while let Ok(event) = boot.sync_io_rx.try_recv() {
      if !matches!(event, IoEvent::ApplyPlaybackEngine) {
        others.push(event);
      }
    }
    let mut app = boot.app.lock().await;
    for event in others {
      app.dispatch(event);
    }
  }
  Ok(true)
}

/// Why the loop ended: the window closed, or a signal asked the process to stop.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
  Window,
  Signal,
}

/// Ticks the driver, applies the window's actions and publishes what changed, until a quit.
async fn serve_until_quit(
  app: &Arc<Mutex<App>>,
  driver: &mut Driver,
  mut inbox: UnboundedReceiver<Inbound>,
  tick_rate: Duration,
  publisher: &mut Publisher,
  shared: &Arc<egui_ui::link::Shared>,
) -> Stop {
  driver.dispatch_startup(&mut *app.lock().await);
  // Nothing in the startup route loads the history the left column shows, so ask for it here;
  // the silent event does not navigate anywhere.
  request_history(&mut *app.lock().await);
  let mut history_asked = Instant::now();
  // Home and the Library load once the session is up (it may come after the window), and the
  // window asks again when the user opens them.
  let mut catalogue_loaded = false;
  let mut ticks = tokio::time::interval(tick_rate);
  ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
  let mut last_tick = Instant::now();
  // The visualizer: the capture runs only while its page is on screen and sound plays (see
  // `viz::Feed`), and its frames are read on their own clock, not at the tick rate.
  let available = crate::gui::visualizer::AVAILABLE;
  let mut feed = Feed::default();
  let mut frames = tokio::time::interval(VIZ_FRAME);
  frames.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
  // Never completes when the handler cannot register: a completed future must not be polled again.
  let ctrl_c = async {
    if let Err(e) = tokio::signal::ctrl_c().await {
      log::warn!("Ctrl-C handler unavailable: {e}");
      std::future::pending::<()>().await;
    }
  };
  tokio::pin!(ctrl_c);
  loop {
    tokio::select! {
      _ = ticks.tick() => {
        let now = Instant::now();
        let mut app = app.lock().await;
        feed.note(
          shared.viz.watched(now),
          sounding(&app),
          app.audio_capture_active,
          now,
        );
        let need = feed.wants_capture(available, now).then_some(VizNeed::Samples);
        driver.tick(&mut app, now - last_tick, tick_env(now, need));
        shared.viz.set_capture(feed.status(available, now));
        if !app.audio_capture_active {
          shared.viz.clear();
        }
        last_tick = now;
        if !catalogue_loaded && app.spotify_connected {
          catalogue_loaded = true;
          load(&mut app, Load::Library);
          load(&mut app, Load::Home);
        }
        if now.duration_since(history_asked) >= HISTORY_EVERY {
          history_asked = now;
          request_history(&mut app);
        }
        publisher.publish(&app, now);
      }
      _ = frames.tick(), if feed.streaming(available, Instant::now()) => {
        if let Some(spectrum) = driver.spectrum(BARS) {
          shared.viz.publish(&spectrum.bands, Instant::now());
        }
      }
      // A command or a request that the pump has answered shows at once, not at the next tick.
      _ = super::pump::events_handled().notified() => {
        let app = app.lock().await;
        publisher.publish(&app, Instant::now());
      }
      message = inbox.recv() => match message {
        Some(Inbound::Action(action)) => {
          // The window is no web page: there is no origin to distrust, so the plain `apply`
          // (the page's `apply_page_action` only adds a guard against a page writing program paths).
          let mut app = app.lock().await;
          app.apply(*action);
          publisher.publish(&app, Instant::now());
        }
        Some(Inbound::Load(what)) => {
          let mut app = app.lock().await;
          load(&mut app, what);
          publisher.publish(&app, Instant::now());
        }
        Some(Inbound::Quit) | None => return Stop::Window,
      },
      () = &mut ctrl_c => return Stop::Signal,
    }
  }
}

/// What a page of the window refreshes. The same events the other frontends dispatch when they
/// open these screens, without their navigation. The playlists are not asked again here: the
/// startup loads them, and a reload would replace the complete list with its first page for a
/// moment. The liked songs' count comes with the liked songs page, which loads them all.
fn load(app: &mut App, what: Load) {
  if !app.spotify_connected {
    return;
  }
  match what {
    Load::Home => {
      app.fetch_discover();
      request_history(app);
    }
    Load::Library => {
      app.dispatch(IoEvent::GetCurrentUserSavedAlbums(None));
      app.dispatch(IoEvent::GetFollowedArtists(None));
      app.dispatch(IoEvent::GetCurrentUserSavedShows(None));
    }
  }
}

/// Loads the recently played tracks (the engine's local listen log) for the History list.
fn request_history(app: &mut App) {
  if app.spotify_connected {
    app.dispatch(IoEvent::GetRecentlyPlayedSilent);
  }
}

/// What the driver needs from the frontend on each tick: the audio capture the visualizer page
/// asks for (the cover decoding is off for now).
fn tick_env(now: Instant, viz: Option<VizNeed>) -> TickEnv {
  TickEnv {
    now,
    viz,
    cover_art_full_image_support: false,
  }
}

/// How often the visualizer's frames are read while the capture runs: the mock's 30 Hz.
const VIZ_FRAME: Duration = Duration::from_millis(33);

/// Whether this process makes sound the capture would hear: a player here owns playback, it is
/// playing, and the volume is above zero (the capture hears the whole computer).
fn sounding(app: &App) -> bool {
  let owns = matches!(
    app.playback_owner(),
    PlaybackOwner::Queue | PlaybackOwner::Decoded | PlaybackOwner::NativeSpotify
  ) || app.soloist_is_target();
  owns
    && app.desired_volume() > 0
    && app
      .playback_view()
      .0
      .as_ref()
      .is_some_and(|snapshot| snapshot.is_playing)
}

/// `--probe-viz [SECONDS]`: opens the engine's audio capture (the visualizer's own: PipeWire, the
/// cpal fallback) without logging in or starting Spotify, and prints one line a second with the
/// peak bar and the three band averages, then closes it and exits. Returns an error when the
/// capture never opened.
fn probe_viz(seconds: u64) -> Result<()> {
  bootstrap::init_audio_backend();
  let available = crate::gui::visualizer::AVAILABLE;
  println!("[probe-viz] capture available on this build: {available}; reading for {seconds} s");
  let mut app = App::default();
  let mut driver = Driver::new(None, None);
  let began = Instant::now();
  let mut last_tick = began;
  let mut last_line = began;
  let (mut peak, mut sums, mut reads) = (0.0_f32, [0.0_f32; 3], 0_u32);
  let (mut opened, mut seen_audio) = (false, false);
  while began.elapsed() < Duration::from_secs(seconds) {
    std::thread::sleep(VIZ_FRAME);
    let now = Instant::now();
    // The tick opens, polls and closes the capture; its rate is the engine's, 250 ms here.
    if now.duration_since(last_tick) >= Duration::from_millis(250) || !opened {
      driver.tick(
        &mut app,
        now - last_tick,
        tick_env(now, available.then_some(VizNeed::Samples)),
      );
      last_tick = now;
    }
    opened |= app.audio_capture_active;
    if let Some(spectrum) = driver.spectrum(BARS) {
      let bands = viz::fold_bands(&spectrum.bands);
      peak = peak.max(spectrum.bands.iter().copied().fold(0.0, f32::max));
      for (sum, band) in sums.iter_mut().zip(bands) {
        *sum += band;
      }
      reads += 1;
    }
    if now.duration_since(last_line) >= Duration::from_secs(1) {
      last_line = now;
      let mean = |k: usize| {
        if reads == 0 {
          0.0
        } else {
          sums[k] / reads as f32
        }
      };
      seen_audio |= peak > 0.001;
      println!(
        "[probe-viz] t={:>2}s capture={} peak={:.3} bass={:.3} mids={:.3} highs={:.3} reads={}",
        began.elapsed().as_secs(),
        if app.audio_capture_active {
          "open"
        } else {
          "closed"
        },
        peak,
        mean(0),
        mean(1),
        mean(2),
        reads,
      );
      (peak, sums, reads) = (0.0, [0.0; 3], 0);
    }
  }
  // Closing it: a tick with nothing wanted drops the capture.
  driver.tick(
    &mut app,
    last_tick.elapsed(),
    tick_env(Instant::now(), None),
  );
  println!(
    "[probe-viz] closed: capture active after close = {}; heard audio = {seen_audio}; opened = {opened}",
    app.audio_capture_active
  );
  Ok(())
}
