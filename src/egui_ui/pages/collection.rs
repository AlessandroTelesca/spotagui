//! The collection pages (playlist, album, artist, liked songs, podcast): a PLACEHOLDER. It
//! shows the hero the mock's playlist page opens with (cover, kind, title, one line) from what
//! the card that opened it already knew, and says the rest is loading.
//!
//! The next step replaces `show` (and calls the same `hero`): it reads the engine's answer for
//! the page (the page's own view struct, saved as a page snapshot under its `PageKey`) and
//! draws the tracks. The engine has already been asked for the data when the page opened:
//! `nav::Page::open_action` (`Action::Open(..)`, or `OpenLibrary(LikedSongs)`), sent by
//! `pages::State::arrive`.

use super::scroll;
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::nav::Page;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{cover, prefs, Icon};
use eframe::egui::{self, vec2, RichText, Ui};

/// The window width under which the hero's cover and title shrink (the mock's 1000 px rule).
const NARROW: f32 = 560.0;

/// What the hero shows.
pub struct Hero<'a> {
  pub kind: &'a str,
  pub title: &'a str,
  pub line: String,
  pub image_url: Option<&'a str>,
  /// A glyph on the cover when there is no picture (liked songs).
  pub glyph: Option<Icon>,
}

/// The title, line and cover of a page from what is known without the engine's answer.
pub fn hero<'a>(page: &'a Page, view: &Snapshot) -> Hero<'a> {
  match page {
    Page::LikedSongs => Hero {
      kind: page.kind(),
      title: "Liked Songs",
      line: crate::egui_ui::catalogue::liked_line(view.library.liked_total),
      image_url: None,
      glyph: Some(Icon::HeartFilled),
    },
    other => {
      let target = other.target();
      Hero {
        kind: other.kind(),
        title: target.map_or("", |t| t.title.as_str()),
        line: target.map(|t| t.sub.clone()).unwrap_or_default(),
        image_url: other.cover_url(),
        glyph: None,
      }
    }
  }
}

pub fn show(ui: &mut Ui, page: &Page, view: &Snapshot, covers: &Covers, palette: &Palette) {
  let hero = hero(page, view);
  scroll(ui, &format!("collection-{}", hero.title), |ui| {
    let narrow = ui.available_width() < NARROW * 1.5;
    let side = if narrow { 150.0 } else { 200.0 };
    ui.horizontal(|ui| {
      ui.spacing_mut().item_spacing.x = 26.0;
      let rect = cover(
        ui,
        palette,
        covers,
        hero.image_url,
        Size::Large,
        side,
        18.0,
        true,
      );
      if let (None, Some(glyph)) = (hero.image_url, hero.glyph) {
        glyph.paint(
          ui.painter(),
          egui::Rect::from_center_size(rect.center(), vec2(side * 0.3, side * 0.3)),
          palette.text_2,
        );
      }
      ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(side - 120.0);
        ui.label(
          RichText::new(hero.kind)
            .font(style::regular(12.6))
            .color(palette.text_2),
        );
        ui.add_space(6.0);
        ui.label(
          RichText::new(hero.title)
            .font(style::serif(if narrow { 44.8 } else { 61.6 }))
            .color(palette.text),
        );
        ui.add_space(10.0);
        ui.label(
          RichText::new(&hero.line)
            .font(style::regular(14.0))
            .color(palette.text_2),
        );
      });
    });
    ui.add_space(28.0);
    ui.horizontal(|ui| {
      prefs::busy(ui, palette, 16.0);
      ui.label(
        RichText::new("Loading from Spotify…")
          .font(style::regular(13.0))
          .color(palette.text_2),
      );
    });
  });
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::nav::Target;

  #[test]
  fn the_placeholder_hero_shows_what_the_card_that_opened_the_page_knew() {
    let page = Page::Album(Target {
      id: "a".into(),
      title: "Night Drive".into(),
      sub: "Oku · 2021".into(),
      image_url: Some("https://example.org/n.jpg".into()),
    });
    let hero = hero(&page, &Snapshot::default());
    assert_eq!(hero.kind, "Album");
    assert_eq!(hero.title, "Night Drive");
    assert_eq!(hero.line, "Oku · 2021");
    assert_eq!(hero.image_url, Some("https://example.org/n.jpg"));
  }

  #[test]
  fn the_liked_songs_hero_counts_the_songs_from_the_library() {
    let mut view = Snapshot::default();
    view.library = std::sync::Arc::new(crate::egui_ui::model::LibraryView {
      liked_total: 1,
      ..Default::default()
    });
    assert_eq!(hero(&Page::LikedSongs, &view).line, "1 song");
    assert_eq!(
      hero(&Page::LikedSongs, &Snapshot::default()).line,
      "Your saved tracks"
    );
  }
}
