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
const THUMB_GAP: f32 = 10.0;
const HEART: f32 = 34.0;
const HEART_GAP: f32 = 4.0;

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
  ui.allocate_ui_with_layout(
    vec2(text_width, 40.0),
    Layout::top_down(egui::Align::Min),
    |ui| {
      ui.spacing_mut().item_spacing.y = 1.0;
      match item {
        Some(item) => {
          let artists = item.artists.join(", ");
          let tip = format!("{}\n{artists}", item.title);
          let title = RichText::new(&item.title)
            .font(style::semibold(15.1))
            .color(palette.text);
          ui.add(egui::Label::new(title).truncate().sense(Sense::hover()))
            .on_hover_text(&tip);
          let artists = RichText::new(artists)
            .font(style::regular(12.9))
            .color(palette.text_2);
          ui.add(egui::Label::new(artists).truncate().sense(Sense::hover()))
            .on_hover_text(tip);
        }
        None => {
          ui.label(
            RichText::new("Nothing playing")
              .font(style::regular(13.0))
              .color(palette.text_3),
          );
        }
      }
    },
  );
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
