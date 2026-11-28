//! The top of the left column: the big cover and the 44 point title block under it.

use super::playing::{self, Out};
use super::{typing, words};
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::model::{Card, Snapshot};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::cover_swapping;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Id, Layout, Rect, Sense, Ui};
use eframe::epaint::text::{LayoutJob, TextFormat};

const TITLE_HEIGHT: f32 = 44.0;
const TITLE_LINE: f32 = 22.0;
const ARTIST_LINE: f32 = 20.0;
const FROM_LINE: f32 = 20.0;

/// The cover, square, `edge` points wide, with the mock's 18 point corners and drop shadow.
pub fn cover(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  edge: f32,
  out: Out,
) -> Rect {
  let url = view
    .playback
    .item
    .as_ref()
    .and_then(|item| item.image_url.as_deref());
  let swap = ui.scope_id().with("playing-cover-swap");
  let rect = cover_swapping(
    ui,
    palette,
    covers,
    url,
    Size::Large,
    edge,
    18.0,
    true,
    swap,
  );
  // A click opens the album, a right click the song menu, a drag carries the track.
  let id = ui.scope_id().with("playing-cover");
  playing::spot(ui, id, rect, view, palette, playing::Link::Album, out);
  rect
}

/// `.partybadge`: "Party · N" on the cover's top left corner while in a party, with a dot that
/// pulses every 3 s. Returns whether it was clicked.
pub fn party_badge(
  ui: &mut Ui,
  palette: &Palette,
  cover: Rect,
  members: usize,
  playing: bool,
) -> bool {
  let galley = ui.painter().layout_no_wrap(
    format!("Party · {members}"),
    style::semibold(12.0),
    Color32::WHITE,
  );
  // Padding 5 and 10 (8 before the dot), a 7 px dot and a 6 px gap.
  let size = vec2(
    8.0 + 7.0 + 6.0 + galley.size().x + 10.0,
    galley.size().y + 10.0,
  );
  let rect = Rect::from_min_size(cover.min + vec2(10.0, 10.0), size);
  let response = ui.interact(rect, ui.scope_id().with("party-badge"), Sense::click());
  ui.painter().rect_filled(
    rect,
    CornerRadius::same(99),
    Color32::from_black_alpha(0xa6),
  );
  // `pulse`: the dot dips to .35 at the middle of its 3 s. It pulses only while the music
  // plays, in the steps of the playhead's own repaints (twice a second); a paused window keeps
  // the dot still and the badge asks for no repaint at all.
  let opacity = if playing {
    let time = ui.input(|input| input.time) as f32;
    let phase = (time % 3.0) / 3.0;
    1.0 - 0.65 * (1.0 - (phase * 2.0 - 1.0).abs())
  } else {
    1.0
  };
  ui.painter().circle_filled(
    pos2(rect.left() + 8.0 + 3.5, rect.center().y),
    3.5,
    palette.highlight.gamma_multiply(opacity),
  );
  ui.painter().galley(
    pos2(
      rect.left() + 8.0 + 7.0 + 6.0,
      rect.center().y - galley.size().y / 2.0,
    ),
    galley,
    Color32::WHITE,
  );
  response.on_hover_text("Open the party").clicked()
}

/// The title (17 points, semibold) over the artists (13.5 points, secondary colour), both cut
/// off with an ellipsis; the whole text is the tooltip. Only the words themselves are links.
pub fn title(ui: &mut Ui, view: &Snapshot, palette: &Palette, out: Out) {
  let width = ui.available_width();
  let (block, _) = ui.allocate_exact_size(vec2(width, TITLE_HEIGHT), Sense::hover());
  let title_box = Rect::from_min_size(block.min, vec2(width, TITLE_LINE));
  let artist_box = Rect::from_min_size(
    pos2(block.left(), block.top() + TITLE_LINE),
    vec2(width, ARTIST_LINE),
  );
  let Some(item) = &view.playback.item else {
    typing::visible(ui.ctx(), "", "");
    let galley = words::lay(
      ui,
      "Nothing playing",
      &style::regular(14.0),
      palette.text_3,
      width,
      false,
    );
    let at = pos2(
      title_box.left(),
      title_box.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, palette.text_3);
    return;
  };
  let artists = item.artists.join(", ");
  let tip = format!("{}\n{artists}", item.title);
  let id = ui.scope_id().with("playing-title");
  let (shown_title, shown_artists) = typing::visible(ui.ctx(), &item.title, &artists);
  words::title_line(
    ui,
    title_box,
    id,
    view,
    palette,
    &shown_title,
    &style::semibold(17.0),
    &tip,
    Out {
      commands: &mut *out.commands,
      opens: &mut *out.opens,
    },
  );
  words::artists_line(
    ui,
    artist_box,
    id.with("artists"),
    view,
    palette,
    &shown_artists,
    &style::regular(13.5),
    &tip,
    out,
  );
}

/// "Playing from NAME" under the title block: one muted line, ellipsised, a link to that
/// context's page. Nothing when nothing plays from a named context.
pub fn playing_from(ui: &mut Ui, view: &Snapshot, palette: &Palette, opens: &mut Vec<Card>) {
  let Some(from) = playing::playing_from(view) else {
    return;
  };
  // The underline follows the hover of the last frame (the link's rectangle is only known once
  // the text is laid out).
  let hover_id = Id::unique("playing-from-hover");
  let hot = ui
    .data(|data| data.get_temp::<bool>(hover_id))
    .unwrap_or(false);
  let mut job = LayoutJob::default();
  let faint = |colour| TextFormat {
    font_id: style::regular(12.5),
    color: colour,
    underline: if hot {
      egui::Stroke::new(1.0, colour)
    } else {
      egui::Stroke::NONE
    },
    ..Default::default()
  };
  job.append("Playing from ", 0.0, faint(palette.text_3));
  job.append(&from.name, 0.0, faint(palette.text_2));
  let response = ui
    .allocate_ui_with_layout(
      vec2(ui.available_width(), FROM_LINE),
      Layout::left_to_right(egui::Align::Center),
      |ui| ui.add(egui::Label::new(job).truncate().sense(Sense::click())),
    )
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(format!("Playing from {}", from.name));
  if response.hovered() != hot {
    ui.data_mut(|data| data.insert_temp(hover_id, response.hovered()));
    ui.ctx().request_repaint();
  }
  if response.clicked() {
    opens.push(from.card);
  }
}
