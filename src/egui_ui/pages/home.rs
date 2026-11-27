//! Home (the mock's `renderHome`): a greeting, where to jump back in, Spotify's made-for-you
//! shelves and the albums played lately. A shelf the engine cannot fill is not drawn.

use super::card::{self, Grid, Tile};
use super::{heading, quiet, scroll, Pick};
use crate::egui_ui::cache::Covers;
use crate::egui_ui::model::{Card, Phase, Snapshot};
use crate::egui_ui::style::{self, Palette};
use chrono::Timelike;
use eframe::egui::{vec2, Align2, Sense, Ui};

/// The wide cards' columns: two when the area is wide enough, as the mock does above 1000 px.
const WIDE_TWO_COLUMNS: f32 = 600.0;
const WIDE_GAP: f32 = 12.0;
/// At most this many made-for-you shelves.
const SHELVES: usize = 3;

/// The greeting for an hour of the day (0 to 23).
pub fn greeting(hour: u32) -> &'static str {
  match hour {
    5..=11 => "Good morning",
    12..=17 => "Good afternoon",
    _ => "Good evening",
  }
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  picks: &mut Vec<Pick>,
) {
  let home = &view.home;
  scroll(ui, "home", |ui| {
    // `.greet`: margin 8 and 2, line height 1.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.4), Sense::hover());
    ui.painter().text(
      rect.left_top() - vec2(0.0, 12.0),
      Align2::LEFT_TOP,
      greeting(chrono::Local::now().hour()),
      style::serif(36.4),
      palette.text,
    );
    ui.add_space(2.0);
    quiet(ui, palette, "Pick up where you left off.");
    ui.add_space(4.0);
    if home.is_empty() {
      ui.add_space(22.0);
      let hint = if *view.phase == Phase::Running && !view.connection.spotify_connected {
        "Connect to Spotify and your playlists and recent listening show up here."
      } else {
        "Your playlists and recent listening show up here once Spotify has answered."
      };
      quiet(ui, palette, hint);
      return;
    }
    if !home.jump_back.is_empty() {
      heading(ui, palette, "Jump back in", false);
      tiles(ui, palette, covers, &home.jump_back, Tile::Grid, picks);
    }
    let many = home.made_for_you.len() > 1;
    for shelf in home.made_for_you.iter().take(SHELVES) {
      let title = if many {
        shelf.title.as_str()
      } else {
        "Made for you"
      };
      heading(ui, palette, title, false);
      wide_cards(ui, palette, covers, &shelf.cards, picks);
    }
    if !home.recent.is_empty() {
      heading(ui, palette, "Recently played", false);
      tiles(ui, palette, covers, &home.recent, Tile::Small, picks);
    }
  });
}

/// A grid of tiles that fills the width.
fn tiles(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  cards: &[Card],
  look: Tile,
  picks: &mut Vec<Pick>,
) {
  let grid = Grid::new(ui.available_width(), look);
  for row in 0..grid.rows(cards.len()) {
    grid.row(ui, row, cards.len(), |ui, index| {
      let card = &cards[index];
      push_pick(
        card::tile(ui, palette, covers, card, grid.width, look),
        card,
        picks,
      );
    });
  }
}

/// The two-column (or one-column) grid of wide cards.
fn wide_cards(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  cards: &[Card],
  picks: &mut Vec<Pick>,
) {
  let columns = if ui.available_width() >= WIDE_TWO_COLUMNS {
    2
  } else {
    1
  };
  let width = (ui.available_width() - WIDE_GAP * (columns as f32 - 1.0)) / columns as f32;
  for pair in cards.chunks(columns) {
    ui.horizontal_top(|ui| {
      ui.spacing_mut().item_spacing = vec2(WIDE_GAP, 0.0);
      for card in pair {
        push_pick(
          card::wide(ui, palette, covers, card, width, None),
          card,
          picks,
        );
      }
    });
    ui.add_space(WIDE_GAP);
  }
}

pub(super) fn push_pick(out: card::Out, card: &Card, picks: &mut Vec<Pick>) {
  if out.play {
    picks.push(Pick::Play(card.clone()));
  } else if out.open {
    picks.push(Pick::Open(card.clone()));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_greeting_follows_the_hour() {
    assert_eq!(greeting(4), "Good evening");
    assert_eq!(greeting(5), "Good morning");
    assert_eq!(greeting(11), "Good morning");
    assert_eq!(greeting(12), "Good afternoon");
    assert_eq!(greeting(17), "Good afternoon");
    assert_eq!(greeting(18), "Good evening");
    assert_eq!(greeting(23), "Good evening");
  }

  #[test]
  fn a_play_click_wins_over_the_open_click_of_the_same_card() {
    let card = Card {
      kind: crate::egui_ui::model::CardKind::Album,
      uri: "spotify:album:a".into(),
      name: "A".into(),
      sub: String::new(),
      image_url: None,
      pinned: false,
    };
    let mut picks = Vec::new();
    push_pick(
      card::Out {
        open: true,
        play: true,
      },
      &card,
      &mut picks,
    );
    push_pick(card::Out::default(), &card, &mut picks);
    assert_eq!(picks.len(), 1);
    assert!(matches!(picks[0], Pick::Play(_)));
  }
}
