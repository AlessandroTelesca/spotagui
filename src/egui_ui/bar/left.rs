//! The bar's left column (the mock's `.zl`): the 56 point cover, the title and artists, the heart.

use super::logic::Held;
use super::State;
use crate::core::action::Action;
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::link::Command;
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{cover, Icon, IconButton, Tone};
use eframe::egui::{self, vec2, Id, Layout, RichText, Sense, Ui};
use std::time::Instant;

const PAD_LEFT: f32 = 16.0;
const PAD_RIGHT: f32 = 12.0;
const THUMB: f32 = 56.0;
const THUMB_GAP: f32 = 14.0;
const HEART: f32 = 34.0;
const HEART_GAP: f32 = 4.0;
/// The mock's `.tt` block (2 points of padding, a title line box of 15.12 px at 1.45 and an artist
/// one of 12.88 px at 1.45, 44.6 in all), centred in the bar; the line boxes are trimmed by a
/// point so the glyphs land where the mock's do (measured on a render).
const TEXT_TOP: f32 = 2.0;
const TEXT_BLOCK: f32 = 45.0;
const TITLE_LINE: f32 = 20.0;
const ARTIST_LINE: f32 = 19.0;

#[allow(clippy::too_many_arguments)]
pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  palette: &Palette,
  fit: super::Fit,
  now: Instant,
  commands: &mut Vec<Command>,
) {
  let item = view.playback.item.as_ref();
  ui.add_space(PAD_LEFT);
  cover(
    ui,
    palette,
    covers,
    item.and_then(|item| item.image_url.as_deref()),
    Size::Thumb,
    THUMB,
    8.0,
    false,
  );
  ui.add_space(THUMB_GAP);
  let heart = if fit.heart { HEART + HEART_GAP } else { 0.0 };
  let text_width = (ui.available_width() - PAD_RIGHT - heart).max(0.0);
  let (block, _) = ui.allocate_exact_size(vec2(text_width, TEXT_BLOCK), Sense::hover());
  let mut inner = ui.new_child(
    egui::UiBuilder::new()
      .max_rect(block)
      .layout(Layout::top_down(egui::Align::Min)),
  );
  inner.set_clip_rect(block.intersect(ui.clip_rect()));
  inner.spacing_mut().item_spacing.y = 0.0;
  inner.add_space(TEXT_TOP);
  {
    let ui = &mut inner;
    match item {
      Some(item) => {
        let artists = item.artists.join(", ");
        let tip = format!("{}\n{artists}", item.title);
        let title = RichText::new(&item.title)
          .font(style::semibold(15.1))
          .color(palette.text);
        line(ui, TITLE_LINE, |ui| {
          ui.add(egui::Label::new(title).truncate().sense(Sense::hover()))
            .on_hover_text(&tip);
        });
        let artists = RichText::new(artists)
          .font(style::regular(12.9))
          .color(palette.text_2);
        line(ui, ARTIST_LINE, |ui| {
          ui.add(egui::Label::new(artists).truncate().sense(Sense::hover()))
            .on_hover_text(tip);
        });
      }
      None => {
        line(ui, TITLE_LINE, |ui| {
          ui.label(
            RichText::new("Nothing playing")
              .font(style::regular(13.0))
              .color(palette.text_3),
          );
        });
      }
    }
  }
  if fit.heart {
    ui.add_space(HEART_GAP);
    let liked = Held::shown(state.liked, view.playback.liked, now, |held, actual| {
      held == actual
    });
    let (icon, tone) = match (item.is_some(), liked) {
      (false, _) => (Icon::Heart, Tone::Disabled),
      (true, true) => (Icon::HeartFilled, Tone::Liked),
      (true, false) => (Icon::Heart, Tone::Plain),
    };
    let tip = if liked {
      "Remove from Liked Songs"
    } else {
      "Save to Liked Songs"
    };
    let response = IconButton::new(icon, HEART, 20.0, tone)
      .show(ui, palette, Id::unique("bar-heart"))
      .on_hover_text(tip);
    if response.clicked() {
      state.liked = Some(Held::new(!liked, now));
      commands.push(Command::act(Action::ToggleSaveCurrentItem));
    }
  }
}

/// One line box of exactly `height`, its text centred in it.
fn line(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
  ui.allocate_ui_with_layout(
    vec2(ui.available_width(), height),
    Layout::left_to_right(egui::Align::Center),
    add,
  );
}
