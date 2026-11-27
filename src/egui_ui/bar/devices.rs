//! The device button and its popup (the mock's `#devBtn` and `.devpop`): a menu above the
//! button listing the Connect devices. Opening it asks the engine for a fresh list; choosing a
//! device transfers playback to it, the way the web page's picker does (without saving it as
//! the preferred device).

use super::logic::Volume;
use crate::core::action::Action;
use crate::core::plugin_api::DeviceInfo;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{Icon, IconButton, Tone};
use eframe::egui::epaint::Shadow;
use eframe::egui::Layout;
use eframe::egui::{
  self, pos2, vec2, Align2, Frame, Id, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Stroke,
  Ui,
};
use std::time::Instant;

/// Whether the popup is open lives in egui's memory; nothing else is remembered.
#[derive(Default)]
pub struct State;

const WIDTH: f32 = 300.0;
const MARGIN: f32 = 12.0;
const ROW: f32 = 50.0;
/// The mock's `.devpop .volrow`: 8 above, 2 below, 4 on each side, 10 between glyph and slider.
const VOLUME_MARGIN: [f32; 3] = [8.0, 2.0, 4.0];
const VOLUME_GAP: f32 = 10.0;
const VOLUME_GLYPH: f32 = 20.0;

/// The `d` key and the command: opens or closes the popup of the device button.
pub fn toggle(ctx: &egui::Context, commands: &mut Vec<Command>) {
  let popup_id = Id::unique(BUTTON).with("popup");
  if !Popup::is_id_open(ctx, popup_id) {
    commands.push(Command::act(Action::RefreshDevices));
  }
  Popup::toggle_id(ctx, popup_id);
}

const BUTTON: &str = "bar-device";

#[allow(clippy::too_many_arguments)]
pub fn button(
  ui: &mut Ui,
  view: &Snapshot,
  _state: &mut State,
  volume: &mut Volume,
  palette: &Palette,
  now: Instant,
  size: f32,
  commands: &mut Vec<Command>,
) {
  let id = Id::unique(BUTTON);
  let popup_id = id.with("popup");
  let was_open = Popup::is_id_open(ui.ctx(), popup_id);
  let mut response = IconButton::new(Icon::Device, size, 20.0, Tone::Plain).show(ui, palette, id);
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
    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| {
      // The mock's 300 is the border box: 1 border and 12 padding on each side.
      ui.set_width(WIDTH - 2.0 * (MARGIN + 1.0));
      ui.spacing_mut().item_spacing.y = 2.0;
      if let Some(command) = list(ui, view, palette) {
        commands.push(command);
        ui.close();
      }
      volume_row(
        ui,
        view.playback.volume_percent,
        volume,
        palette,
        now,
        commands,
      );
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

/// The popup's last row: a speaker glyph and a slider across the rest, the same slider as the
/// bar's and driven by the same [`Volume`].
fn volume_row(
  ui: &mut Ui,
  actual: u8,
  volume: &mut Volume,
  palette: &Palette,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let [above, below, side] = VOLUME_MARGIN;
  let level = volume.shown(actual, now);
  ui.add_space(above - ui.spacing().item_spacing.y);
  let width = ui.available_width() - 2.0 * side;
  let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), VOLUME_GLYPH), Sense::hover());
  let inner = Rect::from_min_max(row.min + vec2(side, 0.0), row.max - vec2(side, 0.0));
  let mut child = ui.new_child(
    egui::UiBuilder::new()
      .max_rect(inner)
      .layout(Layout::left_to_right(egui::Align::Center)),
  );
  child.spacing_mut().item_spacing.x = VOLUME_GAP;
  let glyph = if level == 0 {
    Icon::Mute
  } else {
    Icon::Speaker
  };
  let (glyph_rect, _) = child.allocate_exact_size(vec2(VOLUME_GLYPH, VOLUME_GLYPH), Sense::hover());
  glyph.paint(child.painter(), glyph_rect, palette.text_2);
  super::volume_slider(
    &mut child,
    volume,
    level,
    width - VOLUME_GLYPH - VOLUME_GAP,
    palette,
    Id::unique("device-volume"),
    now,
    commands,
  );
  ui.add_space(below - ui.spacing().item_spacing.y);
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

/// The device type as a label. The engine reports the lower-cased variant names of the Web API's
/// device types (`smartphone`, `audiodongle`, `castvideo`, ...); anything else is shown as it is
/// with its first letter upper-cased.
fn kind_label(kind: &str) -> String {
  match kind.to_ascii_lowercase().as_str() {
    "computer" => "Computer".into(),
    "tablet" => "Tablet".into(),
    "smartphone" => "Phone".into(),
    "smartwatch" => "Smartwatch".into(),
    "speaker" => "Speaker".into(),
    "tv" => "TV".into(),
    "avr" => "AV receiver".into(),
    "stb" => "Set-top box".into(),
    "audiodongle" => "Audio dongle".into(),
    "gameconsole" => "Game console".into(),
    "castvideo" | "castaudio" => "Cast device".into(),
    "automobile" => "Car".into(),
    _ => {
      let mut chars = kind.chars();
      chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_device_kind_is_shown_with_a_proper_label() {
    for (kind, label) in [
      ("computer", "Computer"),
      ("smartphone", "Phone"),
      ("tablet", "Tablet"),
      ("speaker", "Speaker"),
      ("tv", "TV"),
      ("TV", "TV"),
      ("gameconsole", "Game console"),
      ("automobile", "Car"),
      ("castvideo", "Cast device"),
      ("castaudio", "Cast device"),
      ("avr", "AV receiver"),
      ("audiodongle", "Audio dongle"),
    ] {
      assert_eq!(kind_label(kind), label, "{kind}");
    }
  }

  #[test]
  fn an_unknown_device_kind_is_its_raw_name_with_a_capital() {
    assert_eq!(kind_label("unknown"), "Unknown");
    assert_eq!(kind_label("toaster"), "Toaster");
    assert_eq!(kind_label(""), "");
  }
}
