//! The top of the content area (the mock's `.bar1` and `.bar2`): back and forward, the place
//! of the search box, the tabs and the sync indicator. Nothing here knows the pages.

use super::omni;
use crate::egui_ui::cache::Covers;
use crate::egui_ui::keys::Cmd;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::nav::{History, Page, Tab};
use crate::egui_ui::style::{self, mix, Palette};
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{
  pos2, vec2, Align, Align2, Color32, CornerRadius, Id, Layout, Rect, RichText, Sense, Ui,
};
use std::time::Duration;

/// The search box's greatest width, and the width under which it takes a row of its own (the
/// mock's `.small` layout puts it under the buttons).
const OMNI_MAX: f32 = 460.0;
/// The box keeps at least this much (the mock's `.omniwrap` shares the free space with an equal
/// spacer, so at 1200 px it is about 320).
const OMNI_MIN: f32 = 300.0;
/// The `?` button's width and the gap before it.
const HELP: f32 = 34.0;
const GAP: f32 = 8.0;
const NARROW: f32 = 440.0;
const TAB_HEIGHT: f32 = 36.0;
const TAB_PAD: f32 = 12.0;
/// The sync dot and the gap before it, which the tabs leave room for.
const SYNC_MIN: f32 = 12.0 + 7.0;
/// The mock's tab and hover fades.
const FADE: f32 = 0.12;
/// The sync dot breathes this long when something refreshes, then holds still: a refresh the
/// engine never answers must not keep the window awake.
const BREATH_FOR: f64 = 10.0;
const BREATH_PERIOD: f64 = 2.4;
const BREATH_FRAME: Duration = Duration::from_millis(60);

/// What a click in the strip asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
  Back,
  Forward,
  Tab(Tab),
  /// The search box opens a page.
  Open(Page),
  /// The search box asks the engine for something (play a track, search).
  Command(Command),
  /// The search box runs a command of the window.
  Run(Cmd),
  /// A pasted track link (a track's `spotify:track:` URI): its album's page opens once the
  /// engine's details of the track name the album.
  Track(String),
}

/// What the strip remembers between frames.
#[derive(Default)]
pub struct State {
  /// The time the indicator began to show a refresh.
  busy_since: Option<f64>,
  /// The search and command box.
  pub omni: omni::State,
}

/// What the strip shows besides the history.
pub struct Props<'a> {
  pub view: &'a Snapshot,
  pub covers: &'a Covers,
  pub history: &'a History,
  /// A page on screen is stale or being refreshed.
  pub busy: bool,
  /// The words next to the dot.
  pub sync_text: &'a str,
}

pub fn show(ui: &mut Ui, palette: &Palette, state: &mut State, props: &Props) -> Vec<Go> {
  let mut go = Vec::new();
  let narrow = ui.available_width() < NARROW;
  ui.vertical(|ui| {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    ui.horizontal(|ui| {
      ui.spacing_mut().item_spacing.x = 0.0;
      let nav = [
        (Icon::Back, "Back", props.history.can_back(), Go::Back),
        (
          Icon::Forward,
          "Forward",
          props.history.can_forward(),
          Go::Forward,
        ),
      ];
      for (icon, label, enabled, target) in nav {
        let tone = if enabled { Tone::Plain } else { Tone::Disabled };
        let response = IconButton::new(icon, 34.0, 20.0, tone)
          .show(ui, palette, ui.scope_id().with(label))
          .on_hover_text(label);
        if enabled && response.clicked() {
          go.push(target);
        }
      }
      if !narrow {
        ui.add_space(12.0);
        let width = omni_width(ui.available_width(), right_group());
        omni::show(
          ui,
          palette,
          &mut state.omni,
          props.view,
          props.covers,
          width,
          &mut go,
        );
      }
      ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        // The mock's order, from the right: Preferences, then the keyboard shortcuts.
        let prefs = IconButton::new(Icon::Gear, HELP, 20.0, Tone::Plain)
          .show(ui, palette, ui.scope_id().with("prefs"))
          .on_hover_text("Preferences");
        if prefs.clicked() {
          go.push(Go::Run(Cmd::Preferences));
        }
        let help = IconButton::new(Icon::Help, HELP, 20.0, Tone::Plain)
          .show(ui, palette, ui.scope_id().with("help"))
          .on_hover_text("Keyboard shortcuts (?)");
        if help.clicked() {
          go.push(Go::Run(Cmd::Cheat));
        }
      });
    });
    if narrow {
      ui.add_space(6.0);
      let width = ui.available_width();
      omni::show(
        ui,
        palette,
        &mut state.omni,
        props.view,
        props.covers,
        width,
        &mut go,
      );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
      ui.spacing_mut().item_spacing.x = 2.0;
      // The tabs shrink their padding rather than push the row (and with it the whole page) wider
      // than the window.
      let words: Vec<f32> = Tab::ALL
        .iter()
        .map(|tab| {
          ui.painter()
            .layout_no_wrap(tab.label().to_owned(), style::medium(14.0), palette.text)
            .size()
            .x
        })
        .collect();
      let pad = tab_pad(ui.available_width(), &words);
      for tab in Tab::ALL {
        if let Some(clicked) = tab_button(ui, palette, tab, props.history.tab(), pad) {
          go.push(Go::Tab(clicked));
        }
      }
      ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        sync(ui, palette, state, props);
      });
    });
  });
  go
}

/// The width of what sits right of the box: the `?` and the gear button and the gap between.
fn right_group() -> f32 {
  2.0 * HELP + GAP
}

/// The box and an equal spacer share what the nav buttons and the right group leave (the mock's
/// `.omniwrap{flex:1;max-width:460px}` beside `.grow{flex:1}`).
pub fn omni_width(available: f32, right: f32) -> f32 {
  ((available - right - 2.0 * GAP) / 2.0).clamp(OMNI_MIN, OMNI_MAX)
}

/// The padding each side of a tab's words: the mock's 12, less when the row would not fit in
/// `available` (the sync dot and the gap before it keep their room).
fn tab_pad(available: f32, words: &[f32]) -> f32 {
  let gaps = 2.0 * words.len().saturating_sub(1) as f32;
  let free = available - SYNC_MIN - gaps - words.iter().sum::<f32>();
  (free / (2.0 * words.len().max(1) as f32)).clamp(4.0, TAB_PAD)
}

/// One tab: a pill that lights under the pointer, the open one underlined in the highlight. A tab
/// that is not built yet is dimmed and does not answer.
fn tab_button(ui: &mut Ui, palette: &Palette, tab: Tab, current: Tab, pad: f32) -> Option<Tab> {
  let font = style::medium(14.0);
  let label = tab.label();
  let enabled = tab.page().is_some();
  let galley = ui
    .painter()
    .layout_no_wrap(label.to_owned(), font.clone(), palette.text);
  let size = vec2(galley.size().x + 2.0 * pad, TAB_HEIGHT);
  let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
  let id = Id::unique(("content-tab", label));
  let response = ui.interact(
    rect,
    id,
    if enabled {
      Sense::click()
    } else {
      Sense::hover()
    },
  );
  let hover =
    ui.ctx()
      .animate_bool_with_time(id.with("hover"), enabled && response.hovered(), FADE);
  let on = ui
    .ctx()
    .animate_bool_with_time(id.with("on"), enabled && tab == current, FADE);
  let painter = ui.painter();
  painter.rect_filled(
    rect,
    CornerRadius::same(99),
    mix(Color32::TRANSPARENT, palette.raised, hover),
  );
  let colour = if enabled {
    mix(palette.text_2, palette.text, hover.max(on))
  } else {
    palette.text_3
  };
  painter.text(rect.center(), Align2::CENTER_CENTER, label, font, colour);
  if on > 0.0 {
    let bar = Rect::from_min_max(
      pos2(rect.left() + pad, rect.bottom() - 4.0),
      pos2(rect.right() - pad, rect.bottom() - 2.0),
    );
    painter.rect_filled(
      bar,
      CornerRadius::same(2),
      palette.highlight.gamma_multiply(on),
    );
  }
  if !enabled {
    response.on_hover_text("Comes in a later step");
    return None;
  }
  response.clicked().then_some(tab)
}

/// The dot and its words: the highlight when everything is up to date, a dim breathing white
/// while a page on screen is refreshed.
fn sync(ui: &mut Ui, palette: &Palette, state: &mut State, props: &Props) {
  let now = ui.input(|input| input.time);
  if !props.busy {
    state.busy_since = None;
  }
  ui.add_space(12.0);
  ui.spacing_mut().item_spacing.x = 7.0;
  let since = *state.busy_since.get_or_insert(now);
  let breathing = props.busy && now - since < BREATH_FOR;
  let t = ui
    .ctx()
    .animate_bool_with_time(Id::unique("content-sync"), props.busy, 0.3);
  let breath = if breathing {
    ui.ctx().request_repaint_after(BREATH_FRAME);
    0.7 + 0.3 * (std::f64::consts::TAU * (now - since) / BREATH_PERIOD).cos() as f32
  } else {
    1.0
  };
  let busy_dot = Color32::from_white_alpha(128).gamma_multiply(breath);
  let dot = mix(palette.highlight, busy_dot, t);
  // The words go (the dot stays) when they would leave less than a gap to the last tab.
  let words = ui.painter().layout_no_wrap(
    props.sync_text.to_owned(),
    style::regular(11.9),
    palette.text_2,
  );
  let needed = words.size().x + 7.0 + 7.0 + SYNC_GAP;
  if ui.available_width() >= needed {
    ui.label(
      RichText::new(props.sync_text)
        .font(style::regular(11.9))
        .color(palette.text_2),
    );
  }
  let (rect, response) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
  response.on_hover_text(props.sync_text);
  ui.painter().circle_filled(rect.center(), 3.5, dot);
}

/// The least room kept between the last tab and the sync indicator.
const SYNC_GAP: f32 = 16.0;

/// The sync indicator's words: what is true of the page on screen.
pub fn sync_text(loading: bool, busy: bool, running: bool, connected: bool) -> &'static str {
  match (busy || loading, running, connected) {
    (false, _, _) => "Up to date",
    (true, true, false) => "Offline",
    (true, _, _) if loading => "Loading…",
    (true, _, _) => "Refreshing…",
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui;

  #[test]
  fn the_tabs_shrink_their_padding_to_fit_a_narrow_row_and_keep_the_mocks_12_when_wide() {
    let words = [38.0, 50.0, 42.0, 66.0, 38.0];
    assert_eq!(tab_pad(900.0, &words), TAB_PAD);
    let pad = tab_pad(320.0, &words);
    assert!((4.0..TAB_PAD).contains(&pad), "{pad}");
    let row = words.iter().sum::<f32>() + 10.0 * pad + 8.0 + SYNC_MIN;
    assert!(row <= 320.5, "{row}");
  }

  #[test]
  fn the_box_shares_the_free_width_with_an_equal_spacer_and_stays_between_300_and_460() {
    // Free 800 beside the nav buttons and the two icon buttons.
    let right = right_group();
    // The mock has four icon buttons at the right and spotagui two, so its box is wider here.
    let at_1200 = omni_width(800.0, right);
    assert!((at_1200 - 354.0).abs() < 1.0, "{at_1200}");
    assert_eq!(omni_width(500.0, right), OMNI_MIN);
    assert_eq!(omni_width(2000.0, right), OMNI_MAX);
    assert!(omni_width(1000.0, right) > omni_width(800.0, right));
  }

  #[test]
  fn the_sync_words_follow_whether_the_page_is_stale_and_the_engine_can_refresh_it() {
    assert_eq!(sync_text(false, false, true, true), "Up to date");
    assert_eq!(sync_text(false, true, true, true), "Refreshing…");
    assert_eq!(sync_text(false, true, false, false), "Refreshing…");
    assert_eq!(sync_text(false, true, true, false), "Offline");
    // The engine's loading message turns the pill, not a line on the page.
    assert_eq!(sync_text(true, false, true, true), "Loading…");
  }

  /// Runs one frame per entry of `frames` on one context and returns what the strip asked for.
  fn run(history: &History, frames: Vec<Vec<egui::Event>>) -> Option<Go> {
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut state = State::default();
    let mut out = None;
    let view = Snapshot::default();
    let covers = Covers::off();
    let props = Props {
      view: &view,
      covers: &covers,
      history,
      busy: false,
      sync_text: "Up to date",
    };
    for events in frames {
      let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 300.0))),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        let asked = show(ui, &Palette::NEUTRAL, &mut state, &props);
        if out.is_none() {
          out = asked.into_iter().next();
        }
      });
      output.textures_delta.clear();
    }
    out
  }

  fn click_at(pos: egui::Pos2) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton {
      pos,
      button: egui::PointerButton::Primary,
      pressed,
      modifiers: egui::Modifiers::NONE,
    };
    vec![
      vec![egui::Event::PointerMoved(pos)],
      vec![button(true)],
      vec![button(false)],
      vec![],
    ]
  }

  #[test]
  fn a_disabled_back_button_does_not_answer_a_click() {
    // Back sits at the strip's top left corner: 17 points in, 17 down.
    let history = History::default();
    assert_eq!(run(&history, click_at(pos2(17.0, 17.0))), None);
  }

  #[test]
  fn an_enabled_back_button_answers_a_click() {
    let mut history = History::default();
    history.push(crate::egui_ui::nav::Page::Library);
    assert_eq!(run(&history, click_at(pos2(17.0, 17.0))), Some(Go::Back));
  }
}
