//! The device button and its popup (the mock's `#devBtn` and `.devpop`): a menu above the
//! button listing the Connect devices. Opening it asks the engine for a fresh list; choosing a
//! device transfers playback to it, the way the web page's picker does (without saving it as
//! the preferred device).

use crate::core::action::Action;
use crate::core::plugin_api::DeviceInfo;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, pos2, vec2, Align2, Frame, Id, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Stroke,
  Ui,
};

/// Whether the popup is open lives in egui's memory; nothing else is remembered.
#[derive(Default)]
pub struct State;

const WIDTH: f32 = 300.0;
const MARGIN: f32 = 12.0;
const ROW: f32 = 50.0;

pub fn button(
  ui: &mut Ui,
  view: &Snapshot,
  _state: &mut State,
  palette: &Palette,
  commands: &mut Vec<Command>,
) {
  let id = Id::unique("bar-device");
  let popup_id = id.with("popup");
  let was_open = Popup::is_id_open(ui.ctx(), popup_id);
  let tone = if was_open { Tone::On } else { Tone::Plain };
  let mut response = IconButton::new(Icon::Device, 34.0, 20.0, tone).show(ui, palette, id);
  if !was_open {
    let tip = match &view.playback.device {
      Some(name) => format!("Playing on {name} · change device"),
      None => "Choose a device".to_owned(),
    };
    response = response.on_hover_text(tip);
  }
  if response.clicked() && !was_open {
    commands.push(Command::act(Action::RefreshDevices));
  }
  let frame = Frame::new()
    .fill(palette.popup)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(12.0)
    .inner_margin(MARGIN)
    .shadow(Shadow {
      offset: [0, 20],
      blur: 50,
      spread: 0,
      color: egui::Color32::from_black_alpha(190),
    });
  Popup::from_toggle_button_response(&response)
    .align(RectAlign::TOP_END)
    .gap(8.0)
    .width(WIDTH)
    .frame(frame)
    .close_behavior(PopupCloseBehavior::CloseOnClick)
    .show(|ui| {
      ui.set_width(WIDTH - 2.0 * MARGIN);
      ui.spacing_mut().item_spacing.y = 2.0;
      if let Some(command) = list(ui, view, palette) {
        commands.push(command);
      }
    });
}

fn list(ui: &mut Ui, view: &Snapshot, palette: &Palette) -> Option<Command> {
  let heading = match &view.playback.device {
    Some(name) => format!("Playing on {name}"),
    None => "Spotify Connect".to_owned(),
  };
  let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
  Icon::Device.paint(
    ui.painter(),
    Rect::from_min_size(pos2(row.left(), row.center().y - 7.5), vec2(15.0, 15.0)),
    palette.text_2,
  );
  ui.painter().text(
    pos2(row.left() + 21.0, row.center().y),
    Align2::LEFT_CENTER,
    heading,
    style::medium(11.9),
    palette.text_2,
  );
  if view.devices.is_empty() {
    ui.add_space(4.0);
    ui.label(
      egui::RichText::new("No devices found")
        .font(style::regular(12.0))
        .color(palette.text_2),
    );
    return None;
  }
  let mut chosen = None;
  for device in view.devices.iter() {
    if row_for(ui, palette, device) {
      chosen = device.id.clone();
    }
  }
  chosen.map(|device_id| {
    Command::act(Action::TransferPlayback {
      device_id,
      persist: false,
    })
  })
}

/// One device; true when it was clicked.
fn row_for(ui: &mut Ui, palette: &Palette, device: &DeviceInfo) -> bool {
  let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
  let id = Id::unique(("bar-device-row", &device.id, &device.name));
  let usable = device.id.is_some();
  let response = ui.interact(
    rect,
    id,
    if usable {
      Sense::click()
    } else {
      Sense::hover()
    },
  );
  let t = ui
    .ctx()
    .animate_bool_with_time(id.with("hover"), response.hovered() && usable, 0.12);
  let painter = ui.painter().with_clip_rect(rect);
  painter.rect_filled(
    rect,
    8.0,
    style::mix(egui::Color32::TRANSPARENT, palette.raised, t),
  );
  let tint = if device.is_active {
    palette.highlight_text
  } else {
    palette.text_2
  };
  let dim = if usable { 1.0 } else { 0.5 };
  Icon::Device.paint(
    &painter,
    Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(20.0, 20.0)),
    tint.gamma_multiply(dim),
  );
  let left = rect.left() + 38.0;
  painter.text(
    pos2(left, rect.center().y - 1.0),
    Align2::LEFT_BOTTOM,
    &device.name,
    style::regular(14.0),
    palette.text.gamma_multiply(dim),
  );
  painter.text(
    pos2(left, rect.center().y + 1.0),
    Align2::LEFT_TOP,
    kind_label(&device.kind),
    style::regular(11.2),
    palette.text_2.gamma_multiply(dim),
  );
  if device.is_active {
    painter.text(
      pos2(rect.right() - 8.0, rect.center().y),
      Align2::RIGHT_CENTER,
      "Playing",
      style::regular(11.2),
      palette.highlight_text,
    );
  }
  usable && response.clicked()
}

/// The device type as a label: `smartphone` becomes `Smartphone`.
fn kind_label(kind: &str) -> String {
  if kind.len() <= 2 {
    return kind.to_uppercase();
  }
  let mut chars = kind.chars();
  chars
    .next()
    .map(|first| first.to_uppercase().chain(chars).collect())
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_device_kind_is_shown_capitalised() {
    assert_eq!(kind_label("smartphone"), "Smartphone");
    assert_eq!(kind_label(""), "");
    assert_eq!(kind_label("tv"), "TV");
  }
}
