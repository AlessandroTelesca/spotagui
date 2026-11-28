//! The title and artist lines of the playing track, shared by the left column, the bar and the
//! small layout. Each line is laid out as one galley and its click area is exactly the text's own
//! rectangle: the empty space beside the words is not a click on them. The title opens the album,
//! each artist (named separately when several) opens that artist's page; all of them drag the
//! track and open the song menu, like the cover (`playing::spot`).

use super::playing::{self, Link, Out};
use crate::egui_ui::model::Snapshot;
use crate::egui_ui::style::Palette;
use eframe::egui::{self, Align2, Color32, FontId, Id, Rect, Stroke, Ui};
use eframe::epaint::text::{LayoutJob, TextFormat};
use eframe::epaint::Galley;
use std::sync::Arc;

/// `text` on one line at most `width` wide, an ellipsis at the end when it is longer.
pub fn lay(
  ui: &Ui,
  text: &str,
  font: &FontId,
  colour: Color32,
  width: f32,
  underline: bool,
) -> Arc<Galley> {
  let mut format = TextFormat::simple(font.clone(), colour);
  if underline {
    format.underline = Stroke::new(1.0, colour);
  }
  let mut job = LayoutJob::single_section(text.to_owned(), format);
  job.wrap.max_width = width.max(0.0);
  job.wrap.max_rows = 1;
  job.wrap.break_anywhere = true;
  job.wrap.overflow_character = Some('…');
  ui.painter().layout_job(job)
}

/// The text's own rectangle in the line box `rect`: left aligned, centred vertically.
fn text_rect(rect: Rect, size: egui::Vec2) -> Rect {
  Align2::LEFT_CENTER.anchor_size(egui::pos2(rect.left(), rect.center().y), size)
}

/// The title in the line box `rect`; a click on the words opens the album.
#[allow(clippy::too_many_arguments)]
pub fn title_line(
  ui: &Ui,
  rect: Rect,
  id: Id,
  view: &Snapshot,
  palette: &Palette,
  shown: &str,
  font: &FontId,
  tip: &str,
  out: Out,
) {
  let galley = lay(ui, shown, font, palette.text, rect.width(), false);
  let own = text_rect(rect, galley.size());
  let spot = playing::spot(ui, id, own, view, palette, Link::Album, out);
  let hot = spot
    .as_ref()
    .is_some_and(|(response, linked)| *linked && response.hovered());
  let galley = if hot {
    lay(ui, shown, font, palette.text, rect.width(), true)
  } else {
    galley
  };
  if let Some((response, _)) = spot {
    if !tip.is_empty() {
      response.on_hover_text(tip);
    }
  }
  ui.painter().galley(own.min, galley, palette.text);
}

/// One piece of the artist line: a name (with the index of that artist) or the ", " between two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
  pub artist: Option<usize>,
  pub text: String,
}

/// The pieces of the artist line as far as it is shown. While the line is being typed or deleted
/// `shown` is a prefix of the final text and the pieces are cut at that length; when it is some
/// other text (the old line being deleted) it is one piece with no link.
pub fn segments(names: &[String], shown: &str) -> Vec<Seg> {
  let joined = names.join(", ");
  if !joined.starts_with(shown) {
    return vec![Seg {
      artist: None,
      text: shown.to_owned(),
    }];
  }
  let mut left = shown.chars().count();
  let mut out = Vec::new();
  let mut push = |artist: Option<usize>, text: &str, left: &mut usize| {
    let take: String = text.chars().take(*left).collect();
    *left -= take.chars().count();
    if !take.is_empty() {
      out.push(Seg { artist, text: take });
    }
  };
  for (at, name) in names.iter().enumerate() {
    if at > 0 {
      push(None, ", ", &mut left);
    }
    push(Some(at), name, &mut left);
  }
  out
}

/// The artists in the line box `rect`, each name its own link to its page; returns where the
/// text ends (the codec text follows there).
#[allow(clippy::too_many_arguments)]
pub fn artists_line(
  ui: &Ui,
  rect: Rect,
  id: Id,
  view: &Snapshot,
  palette: &Palette,
  shown: &str,
  font: &FontId,
  tip: &str,
  out: Out,
) -> f32 {
  let Some(item) = view.playback.item.as_ref() else {
    return rect.left();
  };
  let mut x = rect.left();
  let Out { commands, opens } = out;
  for (at, seg) in segments(&item.artists, shown).into_iter().enumerate() {
    let room = rect.right() - x;
    if room < 1.0 {
      break;
    }
    let full = lay(ui, &seg.text, font, palette.text_2, f32::INFINITY, false);
    let cut = full.size().x > room;
    let galley = if cut {
      lay(ui, &seg.text, font, palette.text_2, room, false)
    } else {
      full
    };
    let own = text_rect(
      Rect::from_min_max(egui::pos2(x, rect.top()), rect.right_bottom()),
      galley.size(),
    );
    let mut galley = galley;
    if let Some(artist) = seg.artist {
      let spot = playing::spot(
        ui,
        id.with(at),
        own,
        view,
        palette,
        Link::Artist(artist),
        Out {
          commands: &mut *commands,
          opens: &mut *opens,
        },
      );
      if let Some((response, linked)) = spot {
        if linked && response.hovered() {
          galley = lay(ui, &seg.text, font, palette.text, own.width() + 1.0, true);
        }
        if !tip.is_empty() {
          response.on_hover_text(tip);
        }
      }
    }
    ui.painter().galley(own.min, galley.clone(), palette.text_2);
    x = own.right();
    if cut {
      break;
    }
  }
  x
}

#[cfg(test)]
#[allow(deprecated)]
mod tests {
  use super::*;
  use crate::core::plugin_api::ArtistRef;
  use crate::egui_ui::link::Command;
  use crate::egui_ui::model::{Card, CardKind, NowPlaying, PlaybackView};
  use crate::egui_ui::style;
  use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

  fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
  }

  fn view() -> Snapshot {
    Snapshot {
      playback: Arc::new(PlaybackView {
        item: Some(NowPlaying {
          title: "A Song".into(),
          artists: names(&["First Band", "Second Act"]),
          album: "A Record".into(),
          uri: Some("spotify:track:t1".into()),
          album_id: Some("alb1".into()),
          artist_refs: vec![
            ArtistRef {
              id: Some("ar1".into()),
              name: "First Band".into(),
            },
            ArtistRef {
              id: Some("ar2".into()),
              name: "Second Act".into(),
            },
          ],
          ..NowPlaying::default()
        }),
        ..PlaybackView::default()
      }),
      ..Snapshot::default()
    }
  }

  const TITLE_BOX: Rect = Rect {
    min: Pos2::new(10.0, 10.0),
    max: Pos2::new(410.0, 30.0),
  };
  const ARTIST_BOX: Rect = Rect {
    min: Pos2::new(10.0, 40.0),
    max: Pos2::new(410.0, 60.0),
  };

  /// Draws both lines for a few frames, pressing and releasing at `at` on the way, and returns
  /// the pages opened and the right end of the artist text.
  fn click(view: &Snapshot, at: Pos2) -> (Vec<Card>, f32) {
    let ctx = Context::default();
    style::install(&ctx);
    let mut opens = Vec::new();
    let mut commands: Vec<Command> = Vec::new();
    let mut end = 0.0;
    let button = |pressed| Event::PointerButton {
      pos: at,
      button: PointerButton::Primary,
      pressed,
      modifiers: Modifiers::NONE,
    };
    let frames = [
      vec![],
      vec![Event::PointerMoved(at)],
      vec![button(true)],
      vec![button(false)],
      vec![],
    ];
    for events in frames {
      let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(430.0, 80.0))),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        let palette = Palette::NEUTRAL;
        title_line(
          ui,
          TITLE_BOX,
          Id::new("t"),
          view,
          &palette,
          "A Song",
          &style::semibold(15.0),
          "",
          Out {
            commands: &mut commands,
            opens: &mut opens,
          },
        );
        end = artists_line(
          ui,
          ARTIST_BOX,
          Id::new("a"),
          view,
          &palette,
          "First Band, Second Act",
          &style::regular(13.0),
          "",
          Out {
            commands: &mut commands,
            opens: &mut opens,
          },
        );
      });
      output.textures_delta.clear();
    }
    (opens, end)
  }

  #[test]
  fn clicking_the_title_text_opens_the_album() {
    let (opens, _) = click(&view(), Pos2::new(14.0, 20.0));
    assert_eq!(opens.len(), 1);
    assert_eq!(
      (opens[0].kind, opens[0].uri.as_str()),
      (CardKind::Album, "spotify:album:alb1")
    );
  }

  #[test]
  fn clicking_the_empty_space_beside_the_title_does_nothing() {
    let (opens, _) = click(&view(), Pos2::new(400.0, 20.0));
    assert!(
      opens.is_empty(),
      "a click far right of the text is not on it"
    );
  }

  #[test]
  fn each_artist_opens_its_own_page_and_the_space_beside_the_names_none() {
    let (_, end) = click(&view(), Pos2::new(14.0, 50.0));
    let (first, _) = click(&view(), Pos2::new(14.0, 50.0));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].uri, "spotify:artist:ar1");
    let (second, _) = click(&view(), Pos2::new(end - 4.0, 50.0));
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].uri, "spotify:artist:ar2");
    let (beside, _) = click(&view(), Pos2::new(end + 40.0, 50.0));
    assert!(beside.is_empty());
  }

  #[test]
  fn names_without_ids_are_not_links() {
    let mut bare = view();
    Arc::make_mut(&mut bare.playback)
      .item
      .as_mut()
      .unwrap()
      .artist_refs
      .clear();
    let (opens, _) = click(&bare, Pos2::new(14.0, 50.0));
    assert!(opens.is_empty());
  }

  #[test]
  fn the_artist_line_is_cut_into_names_and_separators() {
    let list = names(&["Ann", "Bo"]);
    let all = segments(&list, "Ann, Bo");
    assert_eq!(
      all
        .iter()
        .map(|seg| (seg.artist, seg.text.as_str()))
        .collect::<Vec<_>>(),
      [(Some(0), "Ann"), (None, ", "), (Some(1), "Bo")]
    );
    let part = segments(&list, "Ann, B");
    assert_eq!(part.last().unwrap().text, "B");
    assert_eq!(part.last().unwrap().artist, Some(1));
    let other = segments(&list, "Old Name");
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].artist, None);
    assert!(segments(&list, "").is_empty());
  }
}
