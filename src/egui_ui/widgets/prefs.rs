//! The Preferences surface of `design/mockup.html` as widgets: the row (`.prow`: a label with a
//! secondary line at the left, one control at the right, a hairline under it) and its controls
//! (the switch `.sw`, the segmented `.seg`, the select `select.sel`, the pill button `.mini-btn`
//! and the text field `.field`). Panels build their pages from these, so a later Preferences page
//! can take them unchanged. Colours come only from the `Palette`.

use crate::egui_ui::style::{self, mix, Palette};
use eframe::egui::{
  self, vec2, Align, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, Response, RichText,
  Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};

/// `.prow`: `min-height:46px; padding:8px 0`.
pub const ROW_MIN: f32 = 46.0;
const ROW_PAD: f32 = 8.0;
/// `.prow`: `gap:12px`.
const ROW_GAP: f32 = 12.0;
/// Under this width the control moves below its label instead of beside it.
const STACK_BELOW: f32 = 460.0;
const PILL_HEIGHT: f32 = 30.0;

/// How a note under a row's description reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
  Quiet,
  Good,
  Bad,
}

/// One extra line under a row's description (a state, a path).
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
  pub text: String,
  pub tone: Tone,
}

impl Note {
  pub fn new(text: impl Into<String>, tone: Tone) -> Self {
    Note {
      text: text.into(),
      tone,
    }
  }
}

fn tone_colour(palette: &Palette, tone: Tone) -> Color32 {
  match tone {
    Tone::Quiet => palette.text_3,
    Tone::Good => palette.highlight_text,
    Tone::Bad => palette.error,
  }
}

/// The width a row gives its control: about half the row, never narrower than a button or wider
/// than a four-way segmented control.
pub fn control_width(row_width: f32) -> f32 {
  (row_width * 0.46).clamp(180.0, 320.0)
}

/// One row: `name`, a secondary `description`, `notes`, and `control` at the right (below the
/// label in a narrow row). The control is laid out right to left in a `control_width` wide box
/// as tall as the label block, so it is centred on it; add its parts in reverse order.
pub fn row(
  ui: &mut Ui,
  palette: &Palette,
  name: &str,
  description: &str,
  notes: &[Note],
  control_width: f32,
  control: impl FnOnce(&mut Ui),
) {
  let width = ui.available_width();
  let origin = ui.cursor().min;
  let stacked = width < STACK_BELOW;
  let label_width = if stacked {
    width
  } else {
    (width - control_width - ROW_GAP).max(80.0)
  };
  let labels =
    ui.allocate_ui_with_layout(vec2(label_width, 0.0), Layout::top_down(Align::Min), |ui| {
      ui.spacing_mut().item_spacing.y = 2.0;
      ui.add_space(ROW_PAD);
      ui.label(
        RichText::new(name)
          .font(style::regular(14.0))
          .color(palette.text),
      );
      if !description.is_empty() {
        ui.label(
          RichText::new(description)
            .font(style::regular(12.0))
            .color(palette.text_2),
        );
      }
      for note in notes {
        ui.label(
          RichText::new(&note.text)
            .font(style::regular(12.0))
            .color(tone_colour(palette, note.tone)),
        );
      }
      ui.add_space(ROW_PAD);
    });
  let label_height = labels.response.rect.height();
  if stacked {
    // Below the label, laid out the same way as beside it: right to left, in a row of its own.
    ui.allocate_ui_with_layout(
      vec2(width, PILL_HEIGHT + 8.0),
      Layout::right_to_left(Align::Center),
      control,
    );
  } else {
    let height = label_height.max(ROW_MIN);
    let rect = Rect::from_min_size(
      Pos2::new(origin.x + width - control_width, origin.y),
      vec2(control_width, height),
    );
    let mut child = ui.new_child(
      UiBuilder::new()
        .id_salt(("prow", name))
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center)),
    );
    control(&mut child);
    if height > label_height {
      ui.add_space(height - label_height);
    }
  }
  let bottom = ui.cursor().min.y;
  ui.painter().hline(
    origin.x..=origin.x + width,
    bottom + 0.5,
    Stroke::new(1.0, palette.hairline),
  );
  ui.add_space(1.0);
}

/// `.sw`: a 40 by 24 switch. Returns the new value when it was clicked.
#[allow(dead_code)] // the Preferences page takes it
pub fn switch(ui: &mut Ui, palette: &Palette, on: bool, enabled: bool, id: Id) -> Option<bool> {
  let (rect, _) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::hover());
  let response = ui.interact(
    rect,
    id,
    if enabled {
      Sense::click()
    } else {
      Sense::hover()
    },
  );
  let t = ui.ctx().animate_bool_with_time(id.with("on"), on, 0.16);
  let track = mix(palette.track, palette.accent, t);
  let track = if enabled {
    track
  } else {
    track.gamma_multiply(0.5)
  };
  ui.painter().rect_filled(rect, 12.0, track);
  let knob_x = rect.left() + 12.0 + 16.0 * t;
  ui.painter()
    .circle_filled(Pos2::new(knob_x, rect.center().y), 9.0, palette.knob);
  (enabled && response.clicked()).then_some(!on)
}

/// `.seg`: a pill of options, the chosen one filled with the primary text colour. Returns the
/// raw value that was clicked when it differs from `current`.
pub fn segmented(
  ui: &mut Ui,
  palette: &Palette,
  options: &[(String, String)],
  current: &str,
  enabled: bool,
  id: Id,
) -> Option<String> {
  let font = style::medium(12.9);
  let galleys: Vec<_> = options
    .iter()
    .map(|(_, label)| {
      ui.painter()
        .layout_no_wrap(label.clone(), font.clone(), palette.text_2)
    })
    .collect();
  let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 28.0).collect();
  let total = widths.iter().sum::<f32>() + 6.0 + 2.0;
  let (rect, _) = ui.allocate_exact_size(vec2(total, PILL_HEIGHT + 8.0), Sense::hover());
  let painter = ui.painter();
  painter.rect(
    rect,
    CornerRadius::same(99),
    palette.raised,
    Stroke::new(1.0, palette.hairline),
    StrokeKind::Inside,
  );
  let mut picked = None;
  let mut x = rect.left() + 4.0;
  for (index, (value, _)) in options.iter().enumerate() {
    let cell = Rect::from_min_size(
      Pos2::new(x, rect.top() + 4.0),
      vec2(widths[index], PILL_HEIGHT),
    );
    x += widths[index];
    let response = ui.interact(
      cell,
      id.with(index),
      if enabled {
        Sense::click()
      } else {
        Sense::hover()
      },
    );
    let chosen = value == current;
    let hover = enabled && response.hovered();
    if chosen {
      let fill = if enabled {
        palette.text
      } else {
        palette.text.gamma_multiply(0.4)
      };
      ui.painter().rect_filled(cell, CornerRadius::same(99), fill);
    }
    let colour = if chosen {
      Color32::BLACK
    } else if hover {
      palette.text
    } else if enabled {
      palette.text_2
    } else {
      palette.text_3
    };
    let galley = ui
      .painter()
      .layout_no_wrap(options[index].1.clone(), font.clone(), colour);
    let at = cell.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, colour);
    if enabled && response.clicked() && !chosen {
      picked = Some(value.clone());
    }
  }
  picked
}

/// `select.sel`: a pill that opens a list. Returns the raw value chosen when it differs.
pub fn select(
  ui: &mut Ui,
  palette: &Palette,
  options: &[(String, String)],
  current: &str,
  enabled: bool,
  id: Id,
) -> Option<String> {
  let shown = options
    .iter()
    .find(|(value, _)| value == current)
    .map_or(current, |(_, label)| label.as_str());
  let mut picked = None;
  ui.add_enabled_ui(enabled, |ui| {
    ui.visuals_mut().widgets.inactive.corner_radius = CornerRadius::same(99);
    ui.visuals_mut().widgets.hovered.corner_radius = CornerRadius::same(99);
    ui.visuals_mut().widgets.active.corner_radius = CornerRadius::same(99);
    ui.visuals_mut().widgets.open.corner_radius = CornerRadius::same(99);
    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, palette.hairline);
    ui.spacing_mut().interact_size.y = 34.0;
    ui.spacing_mut().button_padding = vec2(12.0, 6.0);
    egui::ComboBox::from_id_salt(id)
      .selected_text(RichText::new(shown).font(style::regular(13.0)))
      .show_ui(ui, |ui| {
        for (value, label) in options {
          if ui.selectable_label(value == current, label).clicked() && value != current {
            picked = Some(value.clone());
          }
        }
      });
  });
  picked
}

/// How a pill button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pill {
  /// `.mini-btn`: a quiet filled pill.
  Quiet,
  /// The accent-filled call to action.
  Primary,
}

/// `.mini-btn`: padding 6 by 12, `fill2`, lighter under the pointer. A disabled one does not click.
pub fn pill_button(
  ui: &mut Ui,
  palette: &Palette,
  label: &str,
  enabled: bool,
  look: Pill,
) -> Response {
  let font: FontId = style::medium(12.9);
  let colour = match (look, enabled) {
    (Pill::Primary, true) => palette.on_accent,
    (_, true) => palette.text,
    (_, false) => palette.text_3,
  };
  let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour);
  let size = vec2(galley.size().x + 24.0, PILL_HEIGHT);
  let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
  let response = ui.interact(
    rect,
    ui.scope_id().with(("pill", label)),
    if enabled {
      Sense::click()
    } else {
      Sense::hover()
    },
  );
  let hover = enabled && response.hovered();
  let fill = match (look, enabled, hover) {
    (_, false, _) => palette.raised,
    (Pill::Primary, true, false) => palette.accent,
    (Pill::Primary, true, true) => mix(palette.accent, Color32::WHITE, 0.1),
    (Pill::Quiet, true, false) => palette.raised_hover,
    (Pill::Quiet, true, true) => palette.track,
  };
  ui.painter().rect_filled(rect, CornerRadius::same(99), fill);
  ui.painter()
    .galley(rect.center() - galley.size() / 2.0, galley, colour);
  response
}

/// `.field`: a pill around a text edit. `secret` masks the text. The text lives in `text`, which
/// the caller owns.
pub fn field(
  ui: &mut Ui,
  palette: &Palette,
  text: &mut String,
  hint: &str,
  secret: bool,
  enabled: bool,
  width: f32,
) -> Response {
  let frame = egui::Frame::new()
    .fill(palette.raised)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(CornerRadius::same(99))
    .inner_margin(egui::Margin::symmetric(12, 6));
  // A box of the pill's own height, so the row's layout centres the pill, not stretches it.
  ui.allocate_ui_with_layout(
    vec2(width, PILL_HEIGHT),
    Layout::left_to_right(Align::Center),
    |ui| {
      frame
        .show(ui, |ui| {
          ui.spacing_mut().interact_size.y = 18.0;
          ui.add_enabled(
            enabled,
            TextEdit::singleline(text)
              .password(secret)
              .hint_text(RichText::new(hint).color(palette.text_3))
              .font(style::regular(13.0))
              .text_color(palette.text)
              .frame(egui::Frame::NONE)
              .margin(egui::Margin::ZERO)
              .desired_width((width - 26.0).max(40.0)),
          )
        })
        .inner
    },
  )
  .inner
}

/// How often a busy indicator redraws: slow enough to cost next to nothing, fast enough to read as motion.
const BUSY_FRAME: std::time::Duration = std::time::Duration::from_millis(80);

/// A small busy ring: a three-quarter arc turning once a second. It repaints the window only
/// while it is on screen, 12 times a second, and never otherwise.
pub fn busy(ui: &mut Ui, palette: &Palette, size: f32) {
  let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
  if !ui.is_rect_visible(rect) {
    return;
  }
  let turn = (ui.input(|input| input.time) % 1.0) as f32 * std::f32::consts::TAU;
  let radius = size / 2.0 - 1.5;
  let points: Vec<Pos2> = (0..=18)
    .map(|step| {
      let angle = turn + step as f32 / 18.0 * std::f32::consts::TAU * 0.75;
      rect.center() + vec2(angle.cos(), angle.sin()) * radius
    })
    .collect();
  ui.painter()
    .add(egui::Shape::line(points, Stroke::new(1.8, palette.text_2)));
  ui.ctx().request_repaint_after(BUSY_FRAME);
}

/// A quiet section heading (`.sheet h3`).
pub fn heading(ui: &mut Ui, palette: &Palette, text: &str) {
  ui.add_space(22.0);
  ui.label(
    RichText::new(text)
      .font(style::medium(13.3))
      .color(palette.text_2),
  );
  ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_control_gets_under_half_the_row_and_stays_between_a_button_and_a_four_way_choice() {
    assert_eq!(control_width(1000.0), 320.0);
    assert_eq!(control_width(600.0), 600.0 * 0.46);
    assert_eq!(control_width(200.0), 180.0);
  }
}
