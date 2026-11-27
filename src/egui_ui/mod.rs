//! spotagui's window: an eframe/egui frontend on the engine, which runs on its own thread
//! (see `runtime/egui.rs`). The window never locks `App`. State arrives as plain view structs
//! through [`link::Shared`]; clicks leave as [`link::Command`]s that this module hands to the
//! engine. Regions of the window live in `bar`, `now` and `content`, laid out by `shell`.

mod bar;
pub mod cache;
mod catalogue;
mod cheat;
mod collections;
mod content;
pub mod demo;
mod dirs;
pub mod engine_choice;
mod keys;
pub mod link;
pub mod model;
mod nav;
mod now;
mod offline;
mod onboarding;
mod pages;
mod prefs;
pub mod publish;
mod settings;
mod shell;
mod soloist;
mod style;
mod theme;
mod trace;
pub mod viz;
mod widgets;

use cache::Covers;
use eframe::egui;
pub use link::{EngineLink, Inbound, Load};
pub use model::Phase;
pub use onboarding::Questions;
pub use settings::SettingsHandle;

use crate::core::action::{Action, SettingInput};
use anyhow::{anyhow, Result};
use link::{pair, Command, UiLink};
use model::PLAYHEAD_REPAINT;
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long closing the window waits for the engine to save its state and stop.
const ENGINE_STOP_GRACE: Duration = Duration::from_secs(12);

/// The engine thread, as the window sees it: a signal that it has stopped.
pub struct Engine {
  pub stopped: mpsc::Receiver<()>,
}

/// Where the creator callback leaves the engine for the code after the window closed.
type EngineSlot = Arc<Mutex<Option<(Engine, Arc<link::Shared>)>>>;

/// What the window is for.
pub enum Mode {
  /// Paint the first frame, report the time, and close. No engine, no lock, no network.
  Probe,
  /// The real window: `start` runs once the window exists and gets the engine's half of the link.
  Engine(Box<dyn FnOnce(EngineLink) -> Engine>),
  /// A development window with no engine: the views come from the page files in the folder (or
  /// the normal page cache), and [`offline::echo`] answers the controls in memory.
  Offline(Option<std::path::PathBuf>),
}

/// Opens the window and runs it until it is closed, then waits (bounded) for the engine to stop.
pub fn run_window(mode: Mode, began: Instant) -> Result<()> {
  let probe = matches!(mode, Mode::Probe);
  let offline = matches!(mode, Mode::Offline(_));
  let engine_slot: EngineSlot = Arc::default();
  let slot = Arc::clone(&engine_slot);
  let mut mode = Some(mode);
  let viewport = egui::ViewportBuilder::default()
    .with_title("spotagui")
    .with_app_id("spotagui")
    .with_inner_size([1200.0, 750.0])
    .with_min_inner_size([360.0, 480.0])
    // The compositor takes the icon from the app id's desktop entry, not egui's default one.
    .with_icon(egui::IconData::default());
  let options = eframe::NativeOptions {
    viewport,
    ..Default::default()
  };
  eframe::run_native(
    "spotagui",
    options,
    Box::new(move |cc| {
      style::install(&cc.egui_ctx);
      let language = crate::core::i18n::system_language();
      // Our own folders, our own settings, then the caches: all before the engine exists, so
      // the last session's pages and covers are on screen while it boots.
      let dirs = dirs::Dirs::resolve();
      let loaded = dirs
        .as_ref()
        .map_or_else(settings::Settings::default, |dirs| {
          settings::load(&dirs.config)
        });
      let mut services = cache::Services::open(dirs.as_ref(), &loaded, &cc.egui_ctx, !probe);
      if let Some(Mode::Offline(Some(folder))) = &mode {
        services.pages = Arc::new(cache::Pages::open(
          folder.clone(),
          64 << 20,
          Duration::from_secs(1),
        ));
      }
      let own_caches = dirs.as_ref().map(|dirs| {
        prefs::audio::Own::new(&dirs.cache, loaded.cover_cache_mb, loaded.page_cache_mb)
      });
      let settings =
        settings::SettingsHandle::new(dirs.map(|dirs| dirs.config).unwrap_or_default(), loaded);
      let (ui_link, engine_link) = pair(
        cc.egui_ctx.clone(),
        language,
        Arc::clone(&services.pages),
        Arc::clone(&settings),
      );
      let restored = Instant::now();
      engine_link
        .shared
        .update_quietly(|snapshot| publish::restore(snapshot, &services.pages, restored));
      if offline {
        engine_link.shared.update_quietly(offline::seed);
      }
      if let Some(Mode::Engine(start)) = mode.take() {
        let shared = Arc::clone(&engine_link.shared);
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((start(engine_link), shared));
      }
      let mut window = Window::new(
        ui_link,
        services.covers,
        settings,
        probe,
        began,
        Arc::clone(&services.pages),
      );
      window.offline = offline;
      window.shell.prefs.demo = offline;
      window.shell.prefs.own = own_caches.unwrap_or_default();
      if offline && (offline::wants_panel() || offline::prefs_open()) {
        window.shell.prefs.open(&cc.egui_ctx);
      }
      // The offline scenarios keep their screens unless they ask to see the panel open itself.
      window.shell.content.auto_opened = offline && !offline::wants_auto_panel();
      Ok(Box::new(window))
    }),
  )
  .map_err(|e| anyhow!("the window failed: {e}"))?;
  let engine = engine_slot
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    .take();
  if let Some((engine, shared)) = engine {
    // Before boot finished there is nothing to save, and a login may be waiting: do not linger.
    let grace = if matches!(*shared.snapshot().phase, Phase::Running) {
      ENGINE_STOP_GRACE
    } else {
      Duration::from_secs(1)
    };
    wait_for_engine(&engine.stopped, grace, stop_soloist);
  }
  Ok(())
}

/// How long the explicit Soloist stop may take, at most, when the engine did not stop in time.
const SOLOIST_STOP_BOUND: Duration = Duration::from_secs(3);

/// Waits up to `grace` for the engine's orderly shutdown (which stops Soloist itself). When it
/// does not come, `stop_soloist` runs with its own bound: a Soloist start the engine began while
/// it was still booting would otherwise outlive this process (its child is `kill_on_drop`, which
/// does not run on process exit). Either way this returns within `grace` plus that bound.
fn wait_for_engine(
  stopped: &mpsc::Receiver<()>,
  grace: Duration,
  stop_soloist: impl FnOnce(Duration),
) {
  if stopped.recv_timeout(grace).is_err() {
    log::warn!("the engine did not stop within {grace:?}; stopping Soloist and exiting");
    stop_soloist(SOLOIST_STOP_BOUND);
  }
}

/// Stops the Soloist supervisor from this thread: it refuses any later start, asks a running
/// child to leave and waits for it, at most `bound`. With no Soloist started it returns at once.
fn stop_soloist(bound: Duration) {
  let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
    .enable_time()
    .build()
  else {
    return;
  };
  // The supervisor's state is process-wide, so a runtime of our own can wait on it. The outer
  // timeout is the hard bound.
  let _ = runtime.block_on(tokio::time::timeout(
    bound,
    crate::infra::soloist::supervisor::stop(bound),
  ));
}

#[cfg(test)]
mod quit_tests {
  use super::*;

  #[test]
  fn an_engine_that_stops_in_time_needs_no_soloist_stop() {
    let (tx, rx) = mpsc::channel();
    tx.send(()).unwrap();
    let mut stopped = false;
    wait_for_engine(&rx, Duration::from_secs(5), |_| stopped = true);
    assert!(!stopped);
  }

  #[test]
  fn an_engine_that_does_not_stop_within_the_grace_gets_the_bounded_soloist_stop() {
    let (_tx, rx) = mpsc::channel::<()>();
    let began = Instant::now();
    let mut bound = None;
    wait_for_engine(&rx, Duration::from_millis(30), |b| bound = Some(b));
    assert_eq!(bound, Some(SOLOIST_STOP_BOUND));
    assert!(began.elapsed() < Duration::from_secs(2));
  }
}

/// The eframe app: draws the snapshot and passes commands on.
struct Window {
  link: UiLink,
  covers: Covers,
  /// The loaded settings and their setter.
  settings: Arc<settings::SettingsHandle>,
  shell: shell::State,
  /// Decides and fades the colours the regions draw with.
  themer: theme::Themer,
  /// No engine: commands go to the in-memory echo.
  offline: bool,
  first_frame: FirstFrame,
  /// The page snapshots on disk, read when a collection page opens.
  pages: Arc<cache::Pages>,
}

impl Window {
  fn new(
    link: UiLink,
    covers: Covers,
    settings: Arc<settings::SettingsHandle>,
    probe: bool,
    began: Instant,
    pages: Arc<cache::Pages>,
  ) -> Self {
    let mut shell = shell::State::default();
    shell
      .content
      .pages
      .seed_party_name(&settings.get().party_name);
    Window {
      link,
      covers,
      settings,
      shell,
      themer: theme::Themer::new(Instant::now()),
      offline: false,
      pages,
      first_frame: FirstFrame {
        probe,
        began,
        drawn: false,
        reported: false,
      },
    }
  }

  /// Reads a collection page's snapshot from disk (off the window's thread) and hands it to the
  /// page as stale content; offline there is no engine to confirm it, so it counts as fresh.
  fn restore(&self, key: cache::PageKey) {
    let pages = Arc::clone(&self.pages);
    let shared = Arc::clone(&self.link.shared);
    let stale = !self.offline || std::env::var_os(offline::STALE_ENV).is_some();
    std::thread::spawn(move || {
      if let Some(view) = pages.load::<model::CollectionView>(&key) {
        shared.update(|snapshot| {
          // The engine may have answered while the disk was read: its content stays.
          let held = snapshot
            .collections
            .slot(view.kind)
            .is_some_and(|held| held.key == view.key);
          if !held {
            if !stale {
              // Offline there is no engine to say which songs are liked: the snapshot's hearts stand.
              Arc::make_mut(&mut snapshot.liked).extend(view.liked.iter().cloned());
            }
            snapshot.cached = Arc::new(model::Cached::push(&snapshot.cached, view, stale));
          }
        });
      }
    });
  }

  fn dispatch(&self, ctx: &egui::Context, commands: Vec<Command>) {
    for command in commands {
      match command {
        Command::Colour(colouring) => {
          self
            .settings
            .update(|settings| settings.colouring = colouring);
          // The theme reads the setting each frame: one more frame shows it.
          ctx.request_repaint();
        }
        Command::VizStyle(style) => {
          self.settings.update(|settings| settings.viz_style = style);
          ctx.request_repaint();
        }
        Command::ToggleVizStyle => {
          self
            .settings
            .update(|settings| settings.viz_style = settings.viz_style.other());
          ctx.request_repaint();
        }
        Command::LyricsOffset(ms) => {
          self
            .settings
            .update(|settings| settings.lyrics_offset_ms = ms);
          ctx.request_repaint();
        }
        Command::PartyName(name) => {
          self.settings.update(|settings| settings.party_name = name);
        }
        Command::DismissError if self.offline => {
          self.link.shared.update(offline::dismiss_party_error);
        }
        Command::DismissError => {
          let _ = self.link.inbox.send(Inbound::DismissError);
        }
        Command::Answer { yes, .. } if self.offline => {
          // No engine and no settings file: only the screen changes.
          self
            .link
            .shared
            .update(|snapshot| offline::answer_startup_question(snapshot, yes));
        }
        Command::Act(action) if self.offline => {
          let now = Instant::now();
          self
            .link
            .shared
            .update(|snapshot| offline::echo(snapshot, &action, now));
        }
        Command::Restore(key) => self.restore(key),
        Command::Load(_) if self.offline => {}
        Command::Load(load) => {
          let _ = self.link.inbox.send(Inbound::Load(load));
        }
        Command::Act(action) => {
          // Back to librespot in the panel: the startup question must not fight that choice.
          if let Action::SetSetting {
            id,
            value: SettingInput::Text(value),
          } = &*action
          {
            if engine_choice::is_switch_to_librespot(id, value) {
              self
                .settings
                .update(|settings| settings.keep_librespot = true);
            }
          }
          let _ = self.link.inbox.send(Inbound::Action(action));
        }
        Command::Answer { seq, yes } => self.link.questions.answer(seq, yes),
      }
    }
  }
}

impl eframe::App for Window {
  fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
    self.first_frame.after_paint(ctx);
  }

  fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
    let now = Instant::now();
    let view = self.link.shared.snapshot();
    // The cover of the opened album, artist or playlist tints the page; Home and Library are no
    // collection, so they have none.
    let opened = self
      .shell
      .content
      .pages
      .nav
      .current()
      .cover_url()
      .map(str::to_owned);
    let sources = theme::Sources {
      mode: self.settings.get().colouring,
      opened: opened.as_deref(),
      context: view.playback.context_image_url.as_deref(),
      track: view
        .playback
        .item
        .as_ref()
        .and_then(|item| item.image_url.as_deref()),
    };
    let theme = self.themer.frame(ui.ctx(), &self.covers, sources, now);
    let settings = self.settings.get();
    let viz = pages::VizEnv {
      slot: &self.link.shared.viz,
      style: settings.viz_style,
      synthetic: self.offline.then(offline::viz_source),
    };
    let commands = shell::show(
      ui,
      &view,
      &mut self.shell,
      &self.covers,
      &theme,
      settings.lyrics_offset_ms,
      settings.colouring,
      &viz,
      now,
    );
    self.dispatch(ui.ctx(), commands);
    // A playing window moves the playhead twice a second; a paused or idle one never wakes itself.
    if view.is_playing() {
      ui.ctx().request_repaint_after(PLAYHEAD_REPAINT);
    }
    self.first_frame.ui_ran(ui.ctx());
  }

  fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
    self.link.shared.close();
    let _ = self.link.inbox.send(Inbound::Quit);
  }
}

#[cfg(test)]
mod window_tests {
  use super::*;

  #[test]
  fn the_colour_command_changes_the_colouring_the_theme_reads_and_saves_it() {
    let dir = tempfile::tempdir().unwrap();
    let settings =
      settings::SettingsHandle::new(dir.path().to_path_buf(), settings::Settings::default());
    let ctx = egui::Context::default();
    let pages = Arc::new(cache::Pages::open(
      dir.path().join("pages"),
      1 << 20,
      Duration::from_millis(1),
    ));
    let (ui_link, _engine) = pair(
      ctx.clone(),
      crate::core::i18n::Language::En,
      Arc::clone(&pages),
      Arc::clone(&settings),
    );
    let window = Window::new(
      ui_link,
      Covers::off(),
      Arc::clone(&settings),
      false,
      Instant::now(),
      pages,
    );
    assert_eq!(settings.get().colouring, settings::Colouring::PlaylistFirst);
    window.dispatch(&ctx, vec![Command::Colour(settings::Colouring::Off)]);
    assert_eq!(settings.get().colouring, settings::Colouring::Off);
    settings.wait_saved();
    assert_eq!(
      settings::load(dir.path()).colouring,
      settings::Colouring::Off
    );
  }

  /// Sends `DismissError` through the window and returns what reached the engine's inbox.
  fn dismiss_roundtrip(window: &Window, ctx: &egui::Context) -> Option<Inbound> {
    let (ui_link, mut engine) = pair(
      ctx.clone(),
      crate::core::i18n::Language::En,
      Arc::clone(&window.pages),
      Arc::clone(&window.settings),
    );
    let probe = Window::new(
      ui_link,
      Covers::off(),
      Arc::clone(&window.settings),
      false,
      Instant::now(),
      Arc::clone(&window.pages),
    );
    probe.dispatch(ctx, vec![Command::DismissError]);
    engine.inbox.try_recv().ok()
  }

  #[test]
  fn the_guest_name_is_saved_by_a_command_and_a_new_window_starts_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let settings =
      settings::SettingsHandle::new(dir.path().to_path_buf(), settings::Settings::default());
    let ctx = egui::Context::default();
    let pages = Arc::new(cache::Pages::open(
      dir.path().join("pages"),
      1 << 20,
      Duration::from_millis(1),
    ));
    let make = |settings: &Arc<settings::SettingsHandle>| {
      let (ui_link, _engine) = pair(
        ctx.clone(),
        crate::core::i18n::Language::En,
        Arc::clone(&pages),
        Arc::clone(settings),
      );
      Window::new(
        ui_link,
        Covers::off(),
        Arc::clone(settings),
        false,
        Instant::now(),
        Arc::clone(&pages),
      )
    };
    let window = make(&settings);
    assert_eq!(window.shell.content.pages.party_name(), "");
    assert!(matches!(
      dismiss_roundtrip(&window, &ctx),
      Some(Inbound::DismissError)
    ));
    window.dispatch(&ctx, vec![Command::PartyName("Mo".into())]);
    settings.wait_saved();
    let reloaded =
      settings::SettingsHandle::new(dir.path().to_path_buf(), settings::load(dir.path()));
    assert_eq!(make(&reloaded).shell.content.pages.party_name(), "Mo");
  }
}

#[cfg(test)]
mod viz_style_tests {
  use super::*;

  #[test]
  fn the_style_commands_set_and_switch_the_saved_visualizer_style() {
    let dir = tempfile::tempdir().unwrap();
    let settings =
      settings::SettingsHandle::new(dir.path().to_path_buf(), settings::Settings::default());
    let ctx = egui::Context::default();
    let pages = Arc::new(cache::Pages::open(
      dir.path().join("pages"),
      1 << 20,
      Duration::from_millis(1),
    ));
    let (ui_link, _engine) = pair(
      ctx.clone(),
      crate::core::i18n::Language::En,
      Arc::clone(&pages),
      Arc::clone(&settings),
    );
    let window = Window::new(
      ui_link,
      Covers::off(),
      Arc::clone(&settings),
      false,
      Instant::now(),
      pages,
    );
    assert_eq!(settings.get().viz_style, settings::VizStyle::Bars);
    window.dispatch(&ctx, vec![Command::ToggleVizStyle]);
    assert_eq!(settings.get().viz_style, settings::VizStyle::Glow);
    window.dispatch(&ctx, vec![Command::VizStyle(settings::VizStyle::Bars)]);
    assert_eq!(settings.get().viz_style, settings::VizStyle::Bars);
    window.dispatch(&ctx, vec![Command::ToggleVizStyle]);
    settings.wait_saved();
    assert_eq!(
      settings::load(dir.path()).viz_style,
      settings::VizStyle::Glow
    );
  }
}

/// Measures the time to the end of the first painted frame: the frame after the first `ui` call
/// begins once the first one has been presented.
struct FirstFrame {
  probe: bool,
  began: Instant,
  drawn: bool,
  reported: bool,
}

impl FirstFrame {
  /// The first frame's `ui` ran: make sure another frame follows to see it presented.
  fn ui_ran(&mut self, ctx: &egui::Context) {
    if !self.drawn {
      self.drawn = true;
      ctx.request_repaint();
    }
  }

  fn after_paint(&mut self, ctx: &egui::Context) {
    if !self.drawn || self.reported {
      return;
    }
    self.reported = true;
    let line = trace::first_frame_line(trace::process_age(self.began));
    log::info!("{line}");
    if self.probe || std::env::var_os("SPOTAGUI_TRACE_STARTUP").is_some() {
      eprintln!("{line}");
    }
    if self.probe {
      ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
  }
}
