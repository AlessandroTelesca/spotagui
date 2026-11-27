//! The left column: a square where the cover will go, the playing title and artists under it,
//! and the queue as a plain list of titles.

use super::cache::{Covers, Size};
use super::link::Command;
use super::model::Snapshot;
use super::{style, widgets};
use eframe::egui;
use eframe::egui::{RichText, ScrollArea, Ui};

pub fn show(ui: &mut Ui, view: &Snapshot, covers: &Covers) -> Vec<Command> {
  ui.vertical(|ui| {
    cover(ui, view, covers);
    ui.add_space(10.0);
    heading(ui, view);
    ui.add_space(14.0);
    queue(ui, view);
  });
  Vec::new()
}

/// The cover's place: a square as wide as the column (never taller than half of it).
fn cover(ui: &mut Ui, view: &Snapshot, covers: &Covers) {
  let side = ui
    .available_width()
    .min(ui.available_height() * 0.5)
    .max(0.0);
  let url = view
    .playback
    .item
    .as_ref()
    .and_then(|item| item.image_url.as_deref());
  widgets::cover(ui, covers, url, Size::Large, side, 14.0);
}

fn heading(ui: &mut Ui, view: &Snapshot) {
  match &view.playback.item {
    Some(item) => {
      ui.add(egui::Label::new(RichText::new(&item.title).font(style::semibold(16.0))).truncate());
      ui.add(
        egui::Label::new(
          RichText::new(item.artists.join(", "))
            .font(style::regular(13.0))
            .color(style::TEXT_2),
        )
        .truncate(),
      );
    }
    None => {
      ui.label(
        RichText::new("Nothing playing")
          .font(style::regular(14.0))
          .color(style::TEXT_3),
      );
    }
  }
}

fn queue(ui: &mut Ui, view: &Snapshot) {
  let titles = view.queue.titles();
  ui.horizontal(|ui| {
    ui.label(RichText::new("Up next").font(style::semibold(13.0)));
    ui.label(
      RichText::new(titles.len().to_string())
        .font(style::regular(13.0))
        .color(style::TEXT_3),
    );
  });
  ScrollArea::vertical()
    .auto_shrink([false, false])
    .show(ui, |ui| {
      for title in &titles {
        ui.add(
          egui::Label::new(
            RichText::new(title)
              .font(style::regular(13.0))
              .color(style::TEXT_2),
          )
          .truncate(),
        );
      }
    });
}
