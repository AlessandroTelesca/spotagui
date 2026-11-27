//! The top of the left column: the big cover and the 44 point title block under it.

use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::cover as paint_cover;
use eframe::egui::{self, vec2, Layout, RichText, Sense, Ui};

const TITLE_HEIGHT: f32 = 44.0;
const TITLE_LINE: f32 = 22.0;
const ARTIST_LINE: f32 = 20.0;

/// The cover, square, `edge` points wide, with the mock's 18 point corners and drop shadow.
pub fn cover(ui: &mut Ui, view: &Snapshot, covers: &Covers, palette: &Palette, edge: f32) {
  let url = view
    .playback
    .item
    .as_ref()
    .and_then(|item| item.image_url.as_deref());
  paint_cover(ui, palette, covers, url, Size::Large, edge, 18.0, true);
}

/// The title (17 points, semibold) over the artists (13.5 points, secondary colour), both cut
/// off with an ellipsis; the whole text is the tooltip.
pub fn title(ui: &mut Ui, view: &Snapshot, palette: &Palette) {
  let width = ui.available_width();
  let (block, _) = ui.allocate_exact_size(vec2(width, TITLE_HEIGHT), Sense::hover());
  let mut inner = ui.new_child(
    egui::UiBuilder::new()
      .max_rect(block)
      .layout(Layout::top_down(egui::Align::Min)),
  );
  inner.set_clip_rect(block.intersect(ui.clip_rect()));
  let Some(item) = &view.playback.item else {
    line(
      &mut inner,
      "Nothing playing",
      style::regular(14.0),
      palette.text_3,
      TITLE_LINE,
      None,
    );
    return;
  };
  let artists = item.artists.join(", ");
  let tip = format!("{}\n{artists}", item.title);
  line(
    &mut inner,
    &item.title,
    style::semibold(17.0),
    palette.text,
    TITLE_LINE,
    Some(&tip),
  );
  line(
    &mut inner,
    &artists,
    style::regular(13.5),
    palette.text_2,
    ARTIST_LINE,
    Some(&tip),
  );
}

fn line(
  ui: &mut Ui,
  text: &str,
  font: egui::FontId,
  color: egui::Color32,
  height: f32,
  tip: Option<&str>,
) {
  ui.allocate_ui_with_layout(
    vec2(ui.available_width(), height),
    Layout::left_to_right(egui::Align::Center),
    |ui| {
      let label = egui::Label::new(RichText::new(text).font(font).color(color))
        .truncate()
        .sense(Sense::hover());
      let response = ui.add(label);
      if let Some(tip) = tip {
        response.on_hover_text(tip);
      }
    },
  );
}
