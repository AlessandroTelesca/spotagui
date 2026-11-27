//! The window's three regions as nested panes: a bottom bar across the whole window, a left
//! column above it, and the content area filling the rest. Each region lives in its own file
//! behind one entry function that takes the `Ui`, the snapshot and the palette and returns
//! commands, so a later step replaces one region's body without touching the others.

use super::cache::Covers;
use super::keys::{self, Cmd};
use super::link::Command;
use super::model::{Phase, Snapshot};
use super::nav::Page;
use super::pages::fullscreen::Fullscreen;
use super::pages::{LyricsEnv, VizEnv};
use super::settings::Colouring;
use super::theme::Theme;
use super::{bar, cheat, content, now, prefs, style};
use crate::core::action::Action;
use eframe::egui::{CentralPanel, Color32, Context, Panel, Popup, Stroke, Ui};
use std::time::Instant;

/// The bottom bar's height and the left column's width, in points.
pub const BAR_HEIGHT: f32 = 88.0;
pub const LEFT_WIDTH: f32 = 280.0;
/// The column's width in a window at or under the mock's 1000 px breakpoint (`--lc:250px`).
pub const LEFT_WIDTH_NARROW: f32 = 250.0;

/// The left column's width in a window `window_width` wide.
pub fn left_width(window_width: f32) -> f32 {
  if bar::is_narrow(window_width) {
    LEFT_WIDTH_NARROW
  } else {
    LEFT_WIDTH
  }
}

/// What the regions remember between frames.
#[derive(Default)]
pub struct State {
  pub bar: bar::State,
  pub now: now::State,
  pub content: content::State,
  /// The fullscreen ambient view: a mode of the window over all three regions, not a page.
  pub fullscreen: Fullscreen,
  /// The key cheat sheet is open.
  pub cheat: bool,
  /// The Preferences sheet (with the Soloist setup in it).
  pub prefs: prefs::State,
  /// A text field had the keyboard when the last frame ended.
  typing: bool,
  /// The link and selection colours the context style carries now: popups take that style, so
  /// it follows the palette (set again only when the palette's colours moved).
  tint: Option<(Color32, Color32)>,
}

impl State {
  /// The pages (and their search box) are what the content area shows, not the boot screen.
  fn pages_showing(&self, view: &Snapshot) -> bool {
    *view.phase == Phase::Running && view.onboarding.pending.is_none()
  }

  /// Runs what a key or the search box's command list asked for.
  fn run(&mut self, cmd: Cmd, view: &Snapshot, at: Instant, ctx: &Context, out: &mut Vec<Command>) {
    if self.cheat {
      // Over the sheet only its own key works; Escape and a click outside close it themselves.
      if cmd == Cmd::Cheat {
        self.cheat = false;
      }
      return;
    }
    if self.fullscreen.is_on() {
      match cmd {
        // Back from the view only leaves it; there is no page ahead of it.
        Cmd::Fullscreen | Cmd::Escape | Cmd::GoBack => {
          self.fullscreen.leave(ctx);
          ctx.request_repaint();
          return;
        }
        // Their targets are not on screen.
        Cmd::GoForward
        | Cmd::FocusSearch
        | Cmd::FocusFilter
        | Cmd::ShowQueue
        | Cmd::ShowHistory
        | Cmd::Devices => return,
        // A page of the window: the view ends and the page opens.
        Cmd::Lyrics
        | Cmd::Visualizer
        | Cmd::Home
        | Cmd::Library
        | Cmd::LikedSongs
        | Cmd::Party
        | Cmd::HostParty
        | Cmd::JoinParty => self.fullscreen.leave(ctx),
        _ => {}
      }
    }
    if cmd == Cmd::LeaveParty {
      self.content.pages.note_party_leave(view);
    }
    if let Some(action) = cmd.action() {
      // Before the engine runs there is nobody to answer; the action would only wait in line.
      if *view.phase == Phase::Running {
        out.push(Command::act(action));
      }
      return;
    }
    let pages = self.pages_showing(view);
    let go = |this: &mut State, page: Page, out: &mut Vec<Command>| {
      // As in the mock, going to a page closes the sheet.
      this.prefs.close(ctx);
      out.extend(this.content.pages.open(page, view, at));
    };
    match cmd {
      Cmd::FocusSearch if pages => self.content.pages.strip.omni.focus(),
      Cmd::FocusFilter if pages => self.content.pages.focus_filter(ctx),
      Cmd::ShowQueue => self.now.tab = now::Tab::Queue,
      Cmd::ShowHistory => self.now.tab = now::Tab::History,
      Cmd::Devices => bar::toggle_devices(ctx, out),
      Cmd::Cheat => self.cheat = true,
      Cmd::Preferences if *view.phase == Phase::Running => self.prefs.toggle(ctx),
      // Escape and Back close the sheet before anything else: it is the thing on top.
      Cmd::Escape | Cmd::GoBack
        if self.prefs.open && !self.prefs.editing() && !Popup::is_any_open(ctx) =>
      {
        self.prefs.close(ctx);
      }
      Cmd::Lyrics => go(self, Page::Lyrics, out),
      Cmd::Visualizer => go(self, Page::Visualizer, out),
      Cmd::VizStyle => out.push(Command::ToggleVizStyle),
      Cmd::Party => go(self, Page::Party, out),
      Cmd::HostParty => {
        go(self, Page::Party, out);
        if *view.phase == Phase::Running && view.party.is_idle() {
          out.push(Command::DismissError);
          out.push(Command::act(Action::StartParty));
        }
      }
      Cmd::JoinParty => {
        go(self, Page::Party, out);
        self.content.pages.focus_party_code();
      }
      Cmd::Fullscreen if pages => {
        // The mock's route change: the sheet does not wait behind the view.
        self.prefs.close(ctx);
        self.fullscreen.enter(ctx);
      }
      // The mock: on the lyrics page `f` resumes following, anywhere else it likes the track.
      Cmd::LikeOrFollow => {
        if pages && *self.content.pages.nav.current() == Page::Lyrics {
          self.content.pages.resume_lyrics();
        } else if *view.phase == Phase::Running {
          out.push(Command::act(Action::ToggleSaveCurrentItem));
        }
      }
      Cmd::Escape => {
        let taken = Popup::is_any_open(ctx) || self.content.pages.escape_taken();
        if pages && !taken {
          if self.content.pages.lyrics_paused() {
            self.content.pages.resume_lyrics();
          } else if *self.content.pages.nav.current() != Page::Home {
            out.extend(self.content.pages.back(view, at));
          }
        }
      }
      Cmd::Home => go(self, Page::Home, out),
      Cmd::Library => go(self, Page::Library, out),
      Cmd::LikedSongs => go(self, Page::LikedSongs, out),
      Cmd::GoBack => out.extend(self.content.pages.back(view, at)),
      Cmd::GoForward => out.extend(self.content.pages.forward(view, at)),
      Cmd::Colour(colouring) => out.push(Command::Colour(colouring)),
      _ => {}
    }
    // The effect shows in the next frame.
    ctx.request_repaint();
  }
}

#[allow(clippy::too_many_arguments)]
pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  theme: &Theme,
  lyrics_offset_ms: i64,
  colouring: Colouring,
  viz: &VizEnv,
  at: Instant,
) -> Vec<Command> {
  let mut commands = Vec::new();
  let palette = &theme.app;
  state.fullscreen.settle(ui.ctx());
  // The keys go first, so a widget that still holds the focus never also acts on them.
  for cmd in keys::poll(ui.ctx(), state.typing) {
    state.run(cmd, view, at, ui.ctx(), &mut commands);
  }
  {
    // Links and selections are egui's own widgets: they take the accent too. This frame's root
    // `Ui` has its own copy of the style; the context's is what popups and tooltips start from.
    let (link, selection) = (palette.highlight_text, palette.accent.gamma_multiply(0.45));
    let visuals = &mut ui.style_mut().visuals;
    visuals.hyperlink_color = link;
    visuals.selection.bg_fill = selection;
    if state.tint != Some((link, selection)) {
      state.tint = Some((link, selection));
      ui.ctx().all_styles_mut(|style| {
        style.visuals.hyperlink_color = link;
        style.visuals.selection.bg_fill = selection;
      });
    }
  }
  if state.fullscreen.is_on() {
    let lyrics = LyricsEnv {
      track: theme.track,
      offset_ms: lyrics_offset_ms,
    };
    state.fullscreen.show(ui, view, covers, &lyrics, viz, at);
    if state.fullscreen.is_on() {
      if state.cheat && cheat::show(ui.ctx(), palette) {
        state.cheat = false;
      }
      state.typing = ui.ctx().text_edit_focused();
      return commands;
    }
  }
  let hairline = Stroke::new(1.0, palette.hairline);
  // The window's gradient goes under everything; the bar and the column are translucent on it.
  let window = ui.max_rect();
  style::gradient(
    ui.painter(),
    window,
    palette.window_top,
    palette.window_bottom,
  );
  // Panels take their space from the parent in the order they are shown: the bar first, so it
  // spans the window; then the column above it; the content area gets what is left.
  let bar = Panel::bottom("bar")
    .exact_size(BAR_HEIGHT)
    .resizable(false)
    .show_separator_line(false)
    .frame(style::bar_frame(palette))
    .show(ui, |ui| {
      commands.extend(bar::show(ui, view, &mut state.bar, covers, palette, at));
    });
  let top = bar.response.rect;
  ui.painter().hline(top.x_range(), top.top() + 0.5, hairline);
  let column = Panel::left("now")
    .exact_size(left_width(ui.ctx().content_rect().width()))
    .resizable(false)
    .show_separator_line(false)
    .frame(style::side_frame(palette))
    .show(ui, |ui| {
      commands.extend(now::show(ui, view, &mut state.now, covers, palette));
    });
  let side = column.response.rect;
  ui.painter()
    .vline(side.right() - 0.5, side.y_range(), hairline);
  let page_before = state.content.pages.nav.current().clone();
  CentralPanel::default()
    .frame(style::content_frame())
    .show(ui, |ui| {
      // An open page with a palette of its own paints its gradient over the content area; as in
      // the mock it runs on under the bar, so the area ends short of the gradient's bottom.
      let page = &theme.page;
      if page != palette {
        let area = ui.max_rect();
        let rise = area.height() / (area.height() + BAR_HEIGHT);
        let bottom = style::mix(page.window_top, page.window_bottom, rise);
        style::gradient(ui.painter(), area, page.window_top, bottom);
      }
      // The pages draw with the page's palette: the app's own unless the open page tints it.
      commands.extend(content::show(
        ui,
        view,
        &mut state.content,
        covers,
        page,
        &LyricsEnv {
          track: theme.track,
          offset_ms: lyrics_offset_ms,
        },
        viz,
        at,
      ));
    });
  // A page opened from the strip or a card closes the sheet too, as in the mock.
  if std::mem::take(&mut state.content.open_prefs) {
    state.prefs.open(ui.ctx());
  } else if *state.content.pages.nav.current() != page_before {
    state.prefs.close(ui.ctx());
  }
  if *view.phase == Phase::Running {
    let env = prefs::Env {
      colouring,
      lyrics_offset_ms,
      viz_style: viz.style,
      page: state.content.pages.nav.current(),
      resolved: theme.resolved,
    };
    let sheet = prefs::show(ui.ctx(), view, &mut state.prefs, palette, &env);
    commands.extend(sheet.commands);
    if sheet.close {
      state.prefs.close(ui.ctx());
    }
    for cmd in sheet.asked {
      state.run(cmd, view, at, ui.ctx(), &mut commands);
    }
  }
  for cmd in state
    .content
    .pages
    .take_asked()
    .into_iter()
    .chain(state.bar.take_asked())
    .chain(state.now.take_asked())
  {
    state.run(cmd, view, at, ui.ctx(), &mut commands);
  }
  if state.cheat && cheat::show(ui.ctx(), palette) {
    state.cheat = false;
  }
  state.typing = ui.ctx().text_edit_focused();
  commands
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::action::Action;
  use crate::egui_ui::settings::Colouring;
  use eframe::egui::Context;
  use std::sync::Arc;

  fn running() -> Snapshot {
    Snapshot {
      phase: Arc::new(Phase::Running),
      ..Snapshot::default()
    }
  }

  /// Runs `cmd` on `state` and returns what it asked the engine for.
  fn run(state: &mut State, view: &Snapshot, cmd: Cmd) -> Vec<Command> {
    let mut out = Vec::new();
    state.run(cmd, view, Instant::now(), &Context::default(), &mut out);
    out
  }

  #[test]
  fn the_transport_commands_become_their_engine_actions_once_the_engine_runs() {
    let cases = [
      (Cmd::PlayPause, Action::TogglePlayback),
      (Cmd::Next, Action::NextTrack),
      (Cmd::Previous, Action::PreviousTrack),
      (Cmd::SeekBack, Action::SeekBackward),
      (Cmd::SeekForward, Action::SeekForward),
      (Cmd::VolumeUp, Action::VolumeUp),
      (Cmd::VolumeDown, Action::VolumeDown),
      (Cmd::Like, Action::ToggleSaveCurrentItem),
      (Cmd::Shuffle, Action::ToggleShuffle),
      (Cmd::Repeat, Action::CycleRepeat),
      (Cmd::ClearQueue, Action::ClearQueue),
    ];
    for (cmd, action) in cases {
      let mut state = State::default();
      assert_eq!(run(&mut state, &running(), cmd), vec![Command::act(action)]);
      // Before the engine runs there is nobody to answer: nothing is queued up for later.
      assert!(run(&mut state, &Snapshot::default(), cmd).is_empty());
    }
  }

  #[test]
  fn the_colouring_commands_send_the_mode_to_save() {
    let mut state = State::default();
    for mode in [
      Colouring::PlaylistAndTrack,
      Colouring::PlaylistFirst,
      Colouring::Track,
      Colouring::Off,
    ] {
      assert_eq!(
        run(&mut state, &running(), Cmd::Colour(mode)),
        vec![Command::Colour(mode)]
      );
    }
  }

  #[test]
  fn the_navigation_commands_open_pages_and_walk_the_history() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    run(&mut state, &view, Cmd::LikedSongs);
    assert_eq!(*state.content.pages.nav.current(), Page::LikedSongs);
    run(&mut state, &view, Cmd::GoBack);
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    run(&mut state, &view, Cmd::GoForward);
    assert_eq!(*state.content.pages.nav.current(), Page::LikedSongs);
    run(&mut state, &view, Cmd::Home);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
  }

  #[test]
  fn the_visualizer_command_opens_its_page_and_the_style_command_asks_for_the_switch() {
    let mut state = State::default();
    let view = running();
    assert!(run(&mut state, &view, Cmd::Visualizer).is_empty());
    assert_eq!(*state.content.pages.nav.current(), Page::Visualizer);
    assert_eq!(
      run(&mut state, &view, Cmd::VizStyle),
      vec![Command::ToggleVizStyle]
    );
  }

  #[test]
  fn the_queue_and_history_keys_pick_the_left_column_list() {
    let mut state = State::default();
    run(&mut state, &running(), Cmd::ShowHistory);
    assert_eq!(state.now.tab, now::Tab::History);
    run(&mut state, &running(), Cmd::ShowQueue);
    assert_eq!(state.now.tab, now::Tab::Queue);
  }

  #[test]
  fn the_search_key_focuses_the_box_but_not_behind_the_boot_screen() {
    let mut state = State::default();
    run(&mut state, &Snapshot::default(), Cmd::FocusSearch);
    assert!(!state.content.pages.strip.omni.wants_focus());
    run(&mut state, &running(), Cmd::FocusSearch);
    assert!(state.content.pages.strip.omni.wants_focus());
  }

  #[test]
  fn the_cheat_sheet_opens_from_a_command_and_the_help_key_closes_it_while_nothing_else_works() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Cheat);
    assert!(state.cheat);
    // Over the sheet the other keys do nothing.
    assert!(run(&mut state, &view, Cmd::PlayPause).is_empty());
    run(&mut state, &view, Cmd::Library);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
    run(&mut state, &view, Cmd::Cheat);
    assert!(!state.cheat);
  }

  #[test]
  fn escape_goes_back_a_page_but_not_off_home_nor_over_the_cheat_sheet() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Escape);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
    run(&mut state, &view, Cmd::Library);
    state.cheat = true;
    run(&mut state, &view, Cmd::Escape);
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    state.cheat = false;
    run(&mut state, &view, Cmd::Escape);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
  }

  #[test]
  fn the_preferences_command_opens_the_sheet_and_escape_or_back_close_it_before_leaving_a_page() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    run(&mut state, &view, Cmd::Preferences);
    assert!(state.prefs.open);
    run(&mut state, &view, Cmd::Escape);
    assert!(!state.prefs.open);
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    // The command toggles; Back leaves the sheet and not the page, too.
    run(&mut state, &view, Cmd::Preferences);
    run(&mut state, &view, Cmd::Preferences);
    assert!(!state.prefs.open);
    run(&mut state, &view, Cmd::Preferences);
    run(&mut state, &view, Cmd::GoBack);
    assert!(!state.prefs.open);
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    // Going to a page closes it, as in the mock.
    run(&mut state, &view, Cmd::Preferences);
    run(&mut state, &view, Cmd::Lyrics);
    assert!(!state.prefs.open);
    assert_eq!(*state.content.pages.nav.current(), Page::Lyrics);
    // The fullscreen view closes it too.
    run(&mut state, &view, Cmd::Preferences);
    run(&mut state, &view, Cmd::Fullscreen);
    assert!(!state.prefs.open);
    assert!(state.fullscreen.is_on());
  }

  #[test]
  fn the_preferences_command_does_nothing_before_the_engine_runs() {
    let mut state = State::default();
    run(&mut state, &Snapshot::default(), Cmd::Preferences);
    assert!(!state.prefs.open);
  }

  #[test]
  fn escape_leaves_the_sheet_alone_while_the_soloist_key_is_being_edited() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Preferences);
    state.prefs.soloist = crate::egui_ui::soloist::State::editing_with("x");
    run(&mut state, &view, Cmd::Escape);
    assert!(state.prefs.open);
  }

  #[test]
  fn the_left_column_is_250_wide_up_to_1000_and_280_above() {
    assert_eq!(left_width(999.0), 250.0);
    assert_eq!(left_width(1000.0), 250.0);
    assert_eq!(left_width(1001.0), 280.0);
    assert_eq!(left_width(1200.0), 280.0);
    assert_eq!(left_width(600.0), 250.0);
  }

  #[test]
  fn the_fullscreen_command_toggles_the_mode_and_asks_the_window_for_it() {
    use eframe::egui::{RawInput, ViewportCommand, ViewportId};
    let ctx = Context::default();
    let mut state = State::default();
    let view = running();
    let run_in_frame = |state: &mut State, cmd: Cmd| {
      let mut out = Vec::new();
      let mut output = ctx.run_ui(RawInput::default(), |ui| {
        state.run(cmd, &view, Instant::now(), ui.ctx(), &mut out);
      });
      output.textures_delta.clear();
      let mut sent = output.viewport_output[&ViewportId::ROOT].commands.clone();
      sent.retain(|command| matches!(command, ViewportCommand::Fullscreen(_)));
      sent
    };
    let sent = run_in_frame(&mut state, Cmd::Fullscreen);
    assert!(state.fullscreen.is_on());
    assert!(matches!(sent[..], [ViewportCommand::Fullscreen(true)]));
    let sent = run_in_frame(&mut state, Cmd::Fullscreen);
    assert!(!state.fullscreen.is_on());
    assert!(matches!(sent[..], [ViewportCommand::Fullscreen(false)]));
    // Not behind the boot screen.
    run(&mut state, &Snapshot::default(), Cmd::Fullscreen);
    assert!(!state.fullscreen.is_on());
  }

  #[test]
  fn escape_leaves_the_fullscreen_view_before_anything_else_and_does_not_go_back() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    run(&mut state, &view, Cmd::Fullscreen);
    assert!(state.fullscreen.is_on());
    run(&mut state, &view, Cmd::Escape);
    assert!(!state.fullscreen.is_on());
    assert_eq!(*state.content.pages.nav.current(), Page::Library);
    run(&mut state, &view, Cmd::Escape);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
  }

  #[test]
  fn entering_and_leaving_the_fullscreen_view_adds_nothing_to_the_history() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    let before = state.content.pages.nav.current().clone();
    run(&mut state, &view, Cmd::Fullscreen);
    run(&mut state, &view, Cmd::Fullscreen);
    assert_eq!(*state.content.pages.nav.current(), before);
    // Back goes to Home, not to a fullscreen entry.
    run(&mut state, &view, Cmd::GoBack);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
    run(&mut state, &view, Cmd::GoBack);
    assert_eq!(*state.content.pages.nav.current(), Page::Home);
  }

  #[test]
  fn back_in_the_fullscreen_view_only_leaves_it_and_forward_does_nothing() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    run(&mut state, &view, Cmd::LikedSongs);
    run(&mut state, &view, Cmd::Fullscreen);
    run(&mut state, &view, Cmd::GoBack);
    assert!(!state.fullscreen.is_on());
    assert_eq!(*state.content.pages.nav.current(), Page::LikedSongs);
    run(&mut state, &view, Cmd::Fullscreen);
    run(&mut state, &view, Cmd::GoForward);
    assert!(state.fullscreen.is_on());
  }

  #[test]
  fn a_page_key_ends_the_fullscreen_view_and_opens_the_page() {
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Fullscreen);
    run(&mut state, &view, Cmd::Lyrics);
    assert!(!state.fullscreen.is_on());
    assert_eq!(*state.content.pages.nav.current(), Page::Lyrics);
    // The search key has no target over the view and does nothing.
    run(&mut state, &view, Cmd::Fullscreen);
    run(&mut state, &view, Cmd::FocusSearch);
    assert!(state.fullscreen.is_on());
    assert!(!state.content.pages.strip.omni.wants_focus());
  }

  /// One whole frame of the shell, for the watch tests.
  fn shell_frame(state: &mut State, slot: &crate::egui_ui::viz::VizSlot, ctx: &Context) {
    use crate::egui_ui::pages::VizEnv;
    use crate::egui_ui::settings::VizStyle;
    use crate::egui_ui::style::Palette;
    let view = running();
    let theme = Theme {
      app: Palette::NEUTRAL,
      page: Palette::NEUTRAL,
      track: None,
      resolved: Default::default(),
    };
    let viz = VizEnv {
      slot,
      style: VizStyle::Bars,
      synthetic: None,
    };
    let covers = Covers::off();
    let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
      show(
        ui,
        &view,
        state,
        &covers,
        &theme,
        0,
        Colouring::PlaylistFirst,
        &viz,
        Instant::now(),
      );
    });
    output.textures_delta.clear();
  }

  #[test]
  fn the_fullscreen_view_watches_the_visualizer_slot_and_leaving_to_another_page_unwatches() {
    let ctx = Context::default();
    super::super::style::install(&ctx);
    let slot = crate::egui_ui::viz::VizSlot::default();
    let mut state = State::default();
    let view = running();
    run(&mut state, &view, Cmd::Library);
    run(&mut state, &view, Cmd::Fullscreen);
    shell_frame(&mut state, &slot, &ctx);
    assert!(
      slot.watched(Instant::now()),
      "the view is a visualizer on screen"
    );
    run(&mut state, &view, Cmd::Escape);
    shell_frame(&mut state, &slot, &ctx);
    assert!(
      !slot.watched(Instant::now()),
      "the Library is no visualizer"
    );
  }
}
