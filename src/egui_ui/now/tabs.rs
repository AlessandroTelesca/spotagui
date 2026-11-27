//! The Queue | History switch (the mock's `.qtabs`): a pill with a 3 point inset holding two
//! 26 point tall buttons, and "Clear" at the right end while the queue tab has items.

use super::Tab;
use crate::core::action::Action;
use crate::egui_ui::link::Command;
use crate::egui_ui::style::{self, mix, Palette};
use eframe::egui::{
  self, pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, Ui, WidgetText,
};

const ROW: f32 = 34.0;
const BELOW: f32 = 8.0;
const INSET: f32 = 3.0;
const BORDER: f32 = 1.0;
const TAB_HEIGHT: f32 = 26.0;
const TAB_PAD: f32 = 13.0;
const COUNT_GAP: f32 = 6.0;
const FONT: f32 = 12.88;
const FADE: f32 = 0.15;
/// The labels sit this much above the pill's middle, where the mock's text lands.
const LABEL_LIFT: f32 = 1.0;

/// Draws the switch and returns the command a click on "Clear" asks for.
pub fn show(ui: &mut Ui, palette: &Palette, tab: &mut Tab, queued: usize) -> Option<Command> {
  let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
  let labels = [(Tab::Queue, "Queue", queued), (Tab::History, "History", 0)];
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
  let tab_width = |(label, count): (f32, f32)| {
    2.0 * TAB_PAD + label + if count > 0.0 { COUNT_GAP + count } else { 0.0 }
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
    let baseline = pos2(rect.left() + TAB_PAD, rect.center().y - LABEL_LIFT);
    ui.painter()
      .text(baseline, Align2::LEFT_CENTER, label, font.clone(), colour);
    if *count > 0 {
      let at = pos2(baseline.x + widths.0 + COUNT_GAP, baseline.y);
      ui.painter()
        .text(at, Align2::LEFT_CENTER, count, font.clone(), colour);
    }
  }
  let clear = (*tab == Tab::Queue && queued > 0).then(|| clear_button(ui, palette, row));
  ui.add_space(BELOW);
  clear.flatten()
}

fn clear_button(ui: &mut Ui, palette: &Palette, row: Rect) -> Option<Command> {
  let font = style::regular(12.6);
  let width = text_width(ui, "Clear", &font) + 16.0;
  let rect = Rect::from_min_size(
    pos2(row.right() - width, row.center().y - 11.0),
    vec2(width, 22.0),
  );
  let id = Id::unique("now-clear");
  let response = ui.interact(rect, id, Sense::click());
  let t = ui
    .ctx()
    .animate_bool_with_time(id.with("hover"), response.hovered(), FADE);
  ui.painter()
    .rect_filled(rect, 11.0, mix(Color32::TRANSPARENT, palette.raised, t));
  ui.painter().text(
    rect.center(),
    Align2::CENTER_CENTER,
    "Clear",
    font,
    mix(palette.text_2, palette.text, t),
  );
  response.clicked().then(|| Command::act(Action::ClearQueue))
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
