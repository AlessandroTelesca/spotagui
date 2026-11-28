//! The Playlists | Queue | History switch (the mock's `.qtabs`): a pill with a 3 point inset
//! holding 26 point tall buttons. The pill always spans the full width of the column: the tabs
//! share the spare width equally and their text is centred. The queue's "Clear" is not here: it
//! sits on the "Next in queue" heading (`lists.rs`).

use super::Tab;
use crate::egui_ui::style::{self, mix, Palette};
use eframe::egui::{
  self, pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, Ui, WidgetText,
};

const ROW: f32 = 34.0;
const BELOW: f32 = 8.0;
const INSET: f32 = 3.0;
const BORDER: f32 = 1.0;
const TAB_HEIGHT: f32 = 26.0;
const COUNT_GAP: f32 = 6.0;
const FONT: f32 = 12.88;
const FADE: f32 = 0.15;
const MIN_PAD: f32 = 6.0;
/// The labels sit this much above the pill's middle, where the mock's text lands.
const LABEL_LIFT: f32 = 1.0;

/// How much padding each tab gets so that the pill spans `row_width` exactly: the spare width
/// is shared equally (never thinner than `MIN_PAD`, so the narrowest column still fits three tabs).
pub fn tab_pad(row_width: f32, content: f32, tabs: usize) -> f32 {
  let spare = row_width - 2.0 * (INSET + BORDER) - content;
  (spare / (2.0 * tabs as f32)).max(MIN_PAD)
}

/// Draws the switch. `queued` is how many rows the app's own queue holds (the "Next in queue"
/// group, not the context's upcoming tracks). `playlists` adds the Playlists tab in front (the
/// small layout has no room for it).
pub fn show(ui: &mut Ui, palette: &Palette, tab: &mut Tab, queued: usize, playlists: bool) {
  let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
  let mut labels = vec![(Tab::Queue, "Queue", queued), (Tab::History, "History", 0)];
  if playlists {
    labels.insert(0, (Tab::Playlists, "Playlists", 0));
  }
  let font = style::medium(FONT);
  let widths: Vec<(f32, f32)> = labels
    .iter()
    .map(|(_, label, count)| {
      let label_width = text_width(ui, label, &font);
      let count_width = if *count > 0 {
        text_width(ui, &count.to_string(), &font)
      } else {
        0.0
      };
      (label_width, count_width)
    })
    .collect();
  let content: f32 = widths
    .iter()
    .map(|(label, count)| label + if *count > 0.0 { COUNT_GAP + count } else { 0.0 })
    .sum();
  let pad = tab_pad(row.width(), content, labels.len());
  let tab_width = |(label, count): (f32, f32)| {
    2.0 * pad + label + if count > 0.0 { COUNT_GAP + count } else { 0.0 }
  };
  let pill_width = 2.0 * (INSET + BORDER) + widths.iter().copied().map(tab_width).sum::<f32>();
  let pill = Rect::from_min_size(row.min, vec2(pill_width, ROW));
  ui.painter().rect(
    pill,
    ROW / 2.0,
    palette.raised,
    Stroke::new(BORDER, palette.hairline),
    egui::StrokeKind::Inside,
  );
  let mut x = pill.left() + INSET + BORDER;
  for ((which, label, count), widths) in labels.iter().zip(&widths) {
    let rect = Rect::from_min_size(
      pos2(x, pill.top() + INSET + BORDER),
      vec2(tab_width(*widths), TAB_HEIGHT),
    );
    x = rect.right();
    let id = Id::unique(("now-tab", *label));
    let response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
      *tab = *which;
    }
    let selected = *tab == *which;
    let on = ui
      .ctx()
      .animate_bool_with_time(id.with("on"), selected, FADE);
    let hover = ui
      .ctx()
      .animate_bool_with_time(id.with("hover"), response.hovered(), FADE);
    ui.painter().rect_filled(
      rect,
      TAB_HEIGHT / 2.0,
      mix(Color32::TRANSPARENT, palette.raised_hover, on),
    );
    let colour = mix(palette.text_2, palette.text, on.max(hover));
    let used = widths.0
      + if *count > 0 {
        COUNT_GAP + widths.1
      } else {
        0.0
      };
    let baseline = pos2(rect.center().x - used / 2.0, rect.center().y - LABEL_LIFT);
    ui.painter()
      .text(baseline, Align2::LEFT_CENTER, label, font.clone(), colour);
    if *count > 0 {
      let at = pos2(baseline.x + widths.0 + COUNT_GAP, baseline.y);
      ui.painter()
        .text(at, Align2::LEFT_CENTER, count, font.clone(), colour);
    }
  }
  ui.add_space(BELOW);
}

fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
  let galley = WidgetText::from(text).into_galley(
    ui,
    Some(egui::TextWrapMode::Extend),
    f32::INFINITY,
    font.clone(),
  );
  galley.size().x
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_pad_makes_the_pill_span_the_row_and_shrinks_to_a_floor_in_the_narrowest_column() {
    // The narrowest column's content is 218 wide; the labels at 12.88 points take about 154.
    let pad = tab_pad(218.0, 154.0, 3);
    assert!(pad >= 6.0, "{pad}");
    let pill = 2.0 * (INSET + BORDER) + 154.0 + 6.0 * pad;
    assert!((pill - 218.0).abs() < 0.01, "{pill}");
    // A wide column no longer leaves the pill short of it.
    let pad = tab_pad(400.0, 100.0, 2);
    let pill = 2.0 * (INSET + BORDER) + 100.0 + 4.0 * pad;
    assert!((pill - 400.0).abs() < 0.01, "{pill}");
    assert_eq!(
      tab_pad(100.0, 154.0, 3),
      6.0,
      "never thinner than the floor"
    );
  }
}
