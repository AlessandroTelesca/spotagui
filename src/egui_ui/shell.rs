//! The window's three regions as nested panes: a bottom bar across the whole window, a left
//! column above it, and the content area filling the rest. Each region lives in its own file
//! behind one entry function that takes the `Ui`, the snapshot and the palette and returns
//! commands, so a later step replaces one region's body without touching the others.

use super::cache::Covers;
use super::link::Command;
use super::model::Snapshot;
use super::theme::Theme;
use super::{bar, content, now, style};
use eframe::egui::{CentralPanel, Color32, Panel, Stroke, Ui};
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
  /// The link and selection colours the context style carries now: popups take that style, so
  /// it follows the palette (set again only when the palette's colours moved).
  tint: Option<(Color32, Color32)>,
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  theme: &Theme,
  at: Instant,
) -> Vec<Command> {
  let mut commands = Vec::new();
  let palette = &theme.app;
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
        at,
      ));
    });
  commands
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_left_column_is_250_wide_up_to_1000_and_280_above() {
    assert_eq!(left_width(999.0), 250.0);
    assert_eq!(left_width(1000.0), 250.0);
    assert_eq!(left_width(1001.0), 280.0);
    assert_eq!(left_width(1200.0), 280.0);
    assert_eq!(left_width(600.0), 250.0);
  }
}
