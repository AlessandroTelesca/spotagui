//! The top of the content area (the mock's `.bar1` and `.bar2`): back and forward, the place
//! of the search box, the tabs and the sync indicator. Nothing here knows the pages.

use crate::egui_ui::nav::{History, Tab};
use crate::egui_ui::style::{self, mix, Palette};
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::{
  pos2, vec2, Align, Align2, Color32, CornerRadius, Id, Layout, Rect, RichText, Sense, Stroke,
  StrokeKind, Ui,
};
use std::time::Duration;

/// The search box's greatest width, and the width under which it takes a row of its own (the
/// mock's `.small` layout puts it under the buttons).
const OMNI_MAX: f32 = 460.0;
const OMNI_HEIGHT: f32 = 40.0;
const NARROW: f32 = 440.0;
const TAB_HEIGHT: f32 = 36.0;
const TAB_PAD: f32 = 12.0;
/// The mock's tab and hover fades.
const FADE: f32 = 0.12;
/// The sync dot breathes this long when something refreshes, then holds still: a refresh the
/// engine never answers must not keep the window awake.
const BREATH_FOR: f64 = 10.0;
const BREATH_PERIOD: f64 = 2.4;
const BREATH_FRAME: Duration = Duration::from_millis(60);

/// What a click in the strip asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
  Back,
  Forward,
  Tab(Tab),
  /// The "Playback engine…" link.
  Engine,
}

/// What the strip remembers between frames.
#[derive(Default)]
pub struct State {
  /// The time the indicator began to show a refresh.
  busy_since: Option<f64>,
}

/// What the strip shows besides the history.
pub struct Props<'a> {
  pub history: &'a History,
  /// A page on screen is stale or being refreshed.
  pub busy: bool,
  /// The words next to the dot.
  pub sync_text: &'a str,
  /// The engine page can be opened (Soloist exists for this system).
  pub engine_link: bool,
}

pub fn show(ui: &mut Ui, palette: &Palette, state: &mut State, props: &Props) -> Option<Go> {
  let mut go = None;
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
          go = Some(target);
        }
      }
      if !narrow {
        ui.add_space(12.0);
        let width = (ui.available_width() - 160.0).clamp(160.0, OMNI_MAX);
        omni(ui, palette, width);
      }
      ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if props.engine_link {
          let link = ui.link(RichText::new("Playback engine…").font(style::regular(13.0)));
          if link.clicked() {
            go = Some(Go::Engine);
          }
        }
      });
    });
    if narrow {
      ui.add_space(6.0);
      let width = ui.available_width();
      omni(ui, palette, width);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
      ui.spacing_mut().item_spacing.x = 2.0;
      for tab in Tab::ALL {
        if let Some(clicked) = tab_button(ui, palette, tab, props.history.tab()) {
          go = Some(Go::Tab(clicked));
        }
      }
      ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        sync(ui, palette, state, props);
      });
    });
  });
  go
}

/// The place of the search and command box: it looks like the mock's and does nothing yet.
fn omni(ui: &mut Ui, palette: &Palette, width: f32) {
  let (rect, response) = ui.allocate_exact_size(vec2(width, OMNI_HEIGHT), Sense::hover());
  response.on_hover_text("Search and commands come later");
  let painter = ui.painter();
  let dim = 0.6;
  painter.rect(
    rect,
    CornerRadius::same(99),
    palette.raised.gamma_multiply(dim),
    Stroke::new(1.0, palette.hairline.gamma_multiply(dim)),
    StrokeKind::Inside,
  );
  let icon = Rect::from_center_size(
    pos2(rect.left() + 12.0 + 9.0, rect.center().y),
    vec2(18.0, 18.0),
  );
  Icon::Search.paint(painter, icon, palette.text_2.gamma_multiply(dim));
  painter.text(
    pos2(icon.right() + 10.0, rect.center().y),
    Align2::LEFT_CENTER,
    "Search or type a command",
    style::regular(14.0),
    palette.text_2.gamma_multiply(dim),
  );
  // The `/` key cap.
  let key = Rect::from_center_size(
    pos2(rect.right() - 12.0 - 9.0, rect.center().y),
    vec2(18.0, 18.0),
  );
  painter.rect(
    key,
    CornerRadius::same(5),
    palette.raised_hover.gamma_multiply(dim),
    Stroke::new(1.0, palette.hairline.gamma_multiply(dim)),
    StrokeKind::Inside,
  );
  painter.text(
    key.center(),
    Align2::CENTER_CENTER,
    "/",
    style::semibold(11.0),
    palette.text_2.gamma_multiply(dim),
  );
}

/// One tab: a pill that lights under the pointer, the open one underlined in the highlight. A tab
/// that is not built yet is dimmed and does not answer.
fn tab_button(ui: &mut Ui, palette: &Palette, tab: Tab, current: Tab) -> Option<Tab> {
  let font = style::medium(14.0);
  let label = tab.label();
  let enabled = tab.page().is_some();
  let galley = ui
    .painter()
    .layout_no_wrap(label.to_owned(), font.clone(), palette.text);
  let size = vec2(galley.size().x + 2.0 * TAB_PAD, TAB_HEIGHT);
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
      pos2(rect.left() + TAB_PAD, rect.bottom() - 4.0),
      pos2(rect.right() - TAB_PAD, rect.bottom() - 2.0),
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
pub fn sync_text(busy: bool, running: bool, connected: bool) -> &'static str {
  match (busy, running, connected) {
    (false, _, _) => "Up to date",
    (true, true, false) => "Offline",
    (true, _, _) => "Refreshing…",
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui;

  #[test]
  fn the_sync_words_follow_whether_the_page_is_stale_and_the_engine_can_refresh_it() {
    assert_eq!(sync_text(false, true, true), "Up to date");
    assert_eq!(sync_text(true, true, true), "Refreshing…");
    assert_eq!(sync_text(true, false, false), "Refreshing…");
    assert_eq!(sync_text(true, true, false), "Offline");
  }

  /// Runs one frame per entry of `frames` on one context and returns what the strip asked for.
  fn run(history: &History, frames: Vec<Vec<egui::Event>>) -> Option<Go> {
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut state = State::default();
    let mut out = None;
    let props = Props {
      history,
      busy: false,
      sync_text: "Up to date",
      engine_link: false,
    };
    for events in frames {
      let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 300.0))),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        out = out.or(show(ui, &Palette::NEUTRAL, &mut state, &props));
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
