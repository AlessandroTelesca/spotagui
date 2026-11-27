//! The track table of a collection page (the mock's `.tbl`): a sticky header, then 54 point rows
//! with the number (or the playing bars), the cover with title and artists, the album, the time
//! and the actions that show under the pointer. Only the rows in view are built, so a playlist of
//! thousands scrolls like a short one. Sorting, filtering and the commands a row sends are plain
//! functions here, tested without a window.

use crate::core::action::Action;
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::link::Command;
use crate::egui_ui::model::TrackRow;
use crate::egui_ui::model::{CollectionView, Kind, Line};
use crate::egui_ui::style::{self, mix, Palette};
use crate::egui_ui::widgets::{middle_click_command, paint_cover, Icon, IconButton, Tone};
use eframe::egui::text::LayoutJob;
use eframe::egui::{
  self, pos2, vec2, Align, Color32, CornerRadius, FontId, Id, Layout, Rect, Sense, Stroke, Ui,
  UiBuilder,
};
use std::collections::HashSet;

/// `.tr{height:54px}` and `.th{height:34px}`.
pub const ROW: f32 = 54.0;
pub const HEAD: f32 = 34.0;
/// The grid's `padding:0 10px` and `gap:10px`.
const PAD: f32 = 10.0;
const GAP: f32 = 10.0;
/// `.ib.sm`.
const ICON: f32 = 28.0;
const COVER: f32 = 38.0;
/// Under this table width the album column goes (the mock's `.small` grid).
const WIDE: f32 = 640.0;
/// How often the playing bars redraw: smooth enough to read as motion.
const BARS_FRAME: std::time::Duration = std::time::Duration::from_millis(50);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Column {
  #[default]
  Number,
  Title,
  Album,
  Time,
}

/// The column the rows are ordered by and the direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
  pub column: Column,
  pub ascending: bool,
}

impl Default for Sort {
  fn default() -> Self {
    Sort {
      column: Column::Number,
      ascending: true,
    }
  }
}

impl Sort {
  /// A click on a column's title: a new column sorts ascending, the same one flips the direction.
  pub fn clicked(self, column: Column) -> Sort {
    if self.column == column {
      Sort {
        column,
        ascending: !self.ascending,
      }
    } else {
      Sort {
        column,
        ascending: true,
      }
    }
  }

  /// The rows are in the engine's order.
  pub fn is_original(self) -> bool {
    self == Sort::default()
  }
}

fn terms(query: &str) -> Vec<String> {
  query
    .to_lowercase()
    .split_whitespace()
    .map(str::to_owned)
    .collect()
}

fn matches(line: &Line, terms: &[String]) -> bool {
  let haystack = format!("{} {} {}", line.title, line.sub, line.album).to_lowercase();
  terms.iter().all(|term| haystack.contains(term))
}

/// The indices of the rows to show, in the order to show them: those whose title, artists or
/// album hold every word of `query`, ordered by `sort`.
pub fn order(view: &CollectionView, sort: Sort, query: &str) -> Vec<usize> {
  let terms = terms(query);
  let mut rows: Vec<usize> = (0..view.len())
    .filter(|&index| {
      terms.is_empty() || view.line(index).is_some_and(|line| matches(&line, &terms))
    })
    .collect();
  let text = |index: usize, album: bool| {
    view
      .line(index)
      .map(|line| if album { line.album } else { line.title }.to_lowercase())
      .unwrap_or_default()
  };
  match sort.column {
    Column::Number => {}
    Column::Title => rows.sort_by_cached_key(|&index| text(index, false)),
    Column::Album => rows.sort_by_cached_key(|&index| text(index, true)),
    Column::Time => rows.sort_by_key(|&index| view.line(index).map_or(0, |l| l.duration_ms)),
  }
  if !sort.ascending {
    rows.reverse();
  }
  rows
}

/// The commands that play the row at `at` of `shown`: a playlist or an album untouched plays
/// the track inside its context (so the rest of the list follows, even with shuffle on); a
/// sorted or filtered list, an artist's top tracks, the liked songs and a show play the URIs
/// as they are listed.
pub fn play(view: &CollectionView, shown: &[usize], at: usize, reordered: bool) -> Vec<Command> {
  let Some(uri) = shown
    .get(at)
    .and_then(|&index| view.line(index))
    .and_then(|line| line.uri.map(str::to_owned))
  else {
    return Vec::new();
  };
  let in_context = matches!(view.kind, Kind::Playlist | Kind::Album) && !reordered;
  if let (true, Some(context)) = (in_context, view.context_uri()) {
    return vec![Command::act(Action::PlayTrackInContext {
      context,
      track: uri,
    })];
  }
  let uris: Vec<String> = shown
    .iter()
    .filter_map(|&index| view.line(index)?.uri.map(str::to_owned))
    .collect();
  let offset = shown[..at]
    .iter()
    .filter(|&&index| view.line(index).is_some_and(|line| line.uri.is_some()))
    .count();
  vec![Command::act(Action::PlayUris {
    uris,
    offset: Some(offset),
  })]
}

/// A middle click or the queue button: the engine's queue takes the track (or the episode).
pub fn queue(view: &CollectionView, index: usize) -> Option<Command> {
  if view.kind == Kind::Podcast {
    let uri = view.episodes.get(index)?.uri.clone()?;
    return Some(Command::act(Action::AddToQueue(uri)));
  }
  middle_click_command(&TrackRow::of_track(view.tracks.get(index)?))
}

/// The heart: saves the track to the liked songs, or takes it out.
pub fn like(view: &CollectionView, index: usize) -> Option<Command> {
  let uri = view.tracks.get(index)?.uri.clone()?;
  Some(Command::act(Action::ToggleSaveTrack(uri)))
}

/// The playlist picker's choice.
pub fn add_to_playlist(view: &CollectionView, index: usize, playlist: &str) -> Option<Command> {
  let track = view.tracks.get(index)?.uri.clone()?;
  Some(Command::act(Action::AddTrackToPlaylist {
    playlist: playlist.to_owned(),
    track,
  }))
}

/// Takes the row out of its playlist; the engine addresses it by its position in the playlist.
pub fn remove(view: &CollectionView, index: usize) -> Option<Command> {
  if !view.editable {
    return None;
  }
  let track = view.tracks.get(index)?.uri.clone()?;
  let position = *view.positions.as_ref()?.get(index)?;
  Some(Command::act(Action::RemoveTrackFromPlaylist {
    playlist: view.key.clone(),
    track,
    position,
  }))
}

/// Whether the row's track may go to a playlist or the liked songs (a Spotify track).
fn is_spotify_track(line: &Line) -> bool {
  line
    .uri
    .is_some_and(|uri| uri.starts_with("spotify:track:"))
}

/// "3:42"; "1:02:03" from an hour up.
pub fn duration_text(ms: u64) -> String {
  let seconds = ms / 1000;
  let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
  if h > 0 {
    format!("{h}:{m:02}:{s:02}")
  } else {
    format!("{m}:{s:02}")
  }
}

/// The columns' widths for a table `width` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cols {
  number: f32,
  album: bool,
  time: f32,
  actions: f32,
}

/// Where each column of one row sits.
struct Cells {
  number: Rect,
  title: Rect,
  album: Option<Rect>,
  time: Rect,
  actions: Rect,
}

impl Cols {
  fn new(width: f32, album: bool, actions: usize) -> Cols {
    if width >= WIDE {
      Cols {
        number: 40.0,
        album,
        time: 52.0,
        actions: ICON * actions as f32,
      }
    } else {
      // The small layout: number, title, time, and only the heart among the actions.
      Cols {
        number: 34.0,
        album: false,
        time: 48.0,
        actions: ICON,
      }
    }
  }

  /// `grid-template-columns: number minmax(0,2fr) minmax(0,1.2fr) time actions`, gap 10, padding 0 10.
  fn cells(&self, row: Rect) -> Cells {
    let inner = row.shrink2(vec2(PAD, 0.0));
    let number = Rect::from_min_size(inner.min, vec2(self.number, row.height()));
    let actions = Rect::from_min_max(pos2(inner.right() - self.actions, row.top()), inner.max);
    let time = Rect::from_min_max(
      pos2(actions.left() - GAP - self.time, row.top()),
      pos2(actions.left() - GAP, row.bottom()),
    );
    let from = number.right() + GAP;
    let to = time.left() - GAP;
    let flexible = (to - from).max(0.0);
    let (title, album) = if self.album {
      let share = (flexible - GAP).max(0.0);
      let title_w = share * 2.0 / 3.2;
      (
        Rect::from_min_max(pos2(from, row.top()), pos2(from + title_w, row.bottom())),
        Some(Rect::from_min_max(
          pos2(from + title_w + GAP, row.top()),
          pos2(to, row.bottom()),
        )),
      )
    } else {
      (
        Rect::from_min_max(pos2(from, row.top()), pos2(to, row.bottom())),
        None,
      )
    };
    Cells {
      number,
      title,
      album,
      time,
      actions,
    }
  }
}

/// What the table needs to draw.
pub struct Props<'a> {
  pub view: &'a CollectionView,
  /// Which rows (indices into the view), in what order.
  pub shown: &'a [usize],
  pub sort: Sort,
  /// The liked ids to read hearts from.
  pub liked: &'a HashSet<String>,
  /// The playing item's URI, and whether it plays (the bars move).
  pub playing: Option<(&'a str, bool)>,
  /// The hearts a snapshot from disk was saved with (shown until the engine says which songs are liked).
  pub liked_in_page: Option<&'a [String]>,
  /// The row that stays "under the pointer" while its playlist picker is open.
  pub keep: Option<usize>,
  /// The table's own id, for its rows and header cells.
  pub id: Id,
}

/// What happened in the table this frame.
#[derive(Default)]
pub struct Out {
  pub commands: Vec<Command>,
  /// The header column that was clicked.
  pub sort: Option<Column>,
  /// The row (an index into the view) whose "add to playlist" button was pressed, and the button.
  pub add_to: Option<(usize, Rect)>,
  /// The row that was double clicked or whose play was asked for (an index into `shown`).
  pub play: Option<usize>,
  /// The index into `shown` after the last row that was built.
  pub built_to: usize,
}

fn single_line(
  ui: &Ui,
  text: &str,
  font: FontId,
  colour: Color32,
  width: f32,
) -> std::sync::Arc<egui::Galley> {
  let mut job = LayoutJob::simple(text.to_owned(), font, colour, width.max(1.0));
  job.wrap.max_rows = 1;
  job.wrap.break_anywhere = true;
  ui.painter().layout_job(job)
}

/// Paints one line of text left aligned (or right aligned) in the middle of `rect`'s height
/// plus `dy`, cut with an ellipsis at `rect`'s width.
#[allow(clippy::too_many_arguments)]
fn text(ui: &Ui, rect: Rect, dy: f32, text: &str, font: FontId, colour: Color32, align: Align) {
  let galley = single_line(ui, text, font, colour, rect.width());
  let x = match align {
    Align::Max => rect.right() - galley.size().x,
    Align::Center => rect.center().x - galley.size().x / 2.0,
    Align::Min => rect.left(),
  };
  let y = rect.center().y - galley.size().y / 2.0 + dy;
  ui.painter().galley(pos2(x, y), galley, colour);
}

/// The table: the header (sticky), the rows in view, and the spacers for the rest.
pub fn show(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  props: &Props,
  selected: &mut Option<usize>,
) -> Out {
  let mut out = Out::default();
  let view = props.view;
  let width = ui.available_width();
  // A fixed column (the mock's 104 px), so Time sits at the same x on every page.
  let actions = 4;
  let cols = Cols::new(
    width,
    view.kind != Kind::Album && view.kind != Kind::Artist,
    actions,
  );
  let (head, _) = ui.allocate_exact_size(vec2(width, HEAD), Sense::hover());
  let count = props.shown.len();
  let top = head.bottom();
  let clip = ui.clip_rect();
  // The rows in view, one more each side so a scroll never shows an unbuilt edge.
  let first = (((clip.top() - top) / ROW).floor().max(0.0) as usize).min(count);
  let last = (((clip.bottom() - top) / ROW).ceil().max(0.0) as usize + 1).min(count);
  let last = last.max(first);
  out.built_to = last;
  // The header sticks to the top of the view while the table is under it, and stops at its end.
  let bottom = top + count as f32 * ROW;
  let sticky = head
    .top()
    .max(clip.top())
    .min((bottom - HEAD).max(head.top()));
  let header = Rect::from_min_size(pos2(head.left(), sticky), vec2(width, HEAD));
  ui.add_space(first as f32 * ROW);
  for at in first..last {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    row(
      ui, palette, covers, props, &cols, rect, header, at, selected, &mut out,
    );
  }
  ui.add_space((count - last) as f32 * ROW);
  head_row(ui, palette, props, &cols, header, &mut out);
  out
}

#[allow(clippy::too_many_arguments)]
fn row(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  props: &Props,
  cols: &Cols,
  rect: Rect,
  header: Rect,
  at: usize,
  selected: &mut Option<usize>,
  out: &mut Out,
) {
  let view = props.view;
  let index = props.shown[at];
  let Some(line) = view.line(index) else { return };
  let id = props.id.with(("row", index));
  let response = ui.interact(rect, id, Sense::click());
  let pointer = ui.input(|input| input.pointer.hover_pos());
  // Half open, so a pointer exactly on the line between two rows belongs to the lower one.
  let hovered = props.keep == Some(index)
    || (ui.ui_contains_pointer()
      && pointer.is_some_and(|p| {
        p.y >= rect.top()
          && p.y < rect.bottom()
          && rect.x_range().contains(p.x)
          && !header.contains(p)
      }));
  let t = ui
    .ctx()
    .animate_bool_with_time(id.with("hover"), hovered, 0.12);
  let is_selected = *selected == Some(index);
  let fill = if is_selected {
    palette.raised_hover
  } else {
    mix(Color32::TRANSPARENT, palette.raised, t)
  };
  if fill != Color32::TRANSPARENT {
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
  }
  let cells = cols.cells(rect);
  let playing = line
    .uri
    .zip(props.playing)
    .filter(|(uri, (now, _))| uri == now)
    .map(|(_, (_, moving))| moving);
  let lit = playing.is_some();
  let colour = |base| if lit { palette.highlight_text } else { base };
  // The number, or the three bars of the playing row.
  match playing {
    Some(moving) => bars(ui, palette, cells.number, moving),
    None => text(
      ui,
      cells.number,
      0.0,
      &(at + 1).to_string(),
      style::regular(13.0),
      palette.text_2,
      Align::Max,
    ),
  }
  // The title cell: cover, title and artists.
  let cover = Rect::from_min_size(
    pos2(cells.title.left(), rect.center().y - COVER / 2.0),
    vec2(COVER, COVER),
  );
  if ui.is_rect_visible(cover) {
    paint_cover(ui, palette, covers, line.image_url, Size::Thumb, cover, 6.0);
  }
  let words = Rect::from_min_max(
    pos2(cover.right() + 12.0, rect.top()),
    pos2(cells.title.right(), rect.bottom()),
  );
  let title_colour = if line.uri.is_none() {
    palette.text_3
  } else {
    colour(palette.text)
  };
  text(
    ui,
    words,
    -9.0,
    line.title,
    style::medium(13.3),
    title_colour,
    Align::Min,
  );
  text(
    ui,
    words,
    9.0,
    &line.sub,
    style::regular(11.9),
    palette.text_2,
    Align::Min,
  );
  if let Some(album) = cells.album {
    text(
      ui,
      album,
      0.0,
      line.album,
      style::regular(13.0),
      palette.text_2,
      Align::Min,
    );
  }
  text(
    ui,
    cells.time,
    0.0,
    &duration_text(line.duration_ms),
    style::regular(13.0),
    palette.text_2,
    Align::Max,
  );
  let mut button_pressed = false;
  button_pressed |= actions(
    ui,
    palette,
    view,
    &line,
    index,
    id,
    cells.actions,
    t,
    cols,
    props,
    out,
  );
  if response.double_clicked() && !button_pressed {
    out.play = Some(at);
  } else if response.clicked() && !button_pressed {
    *selected = Some(index);
  }
  if response.middle_clicked() {
    out.commands.extend(queue(view, index));
  }
}

/// The row's buttons, right to left: the heart (always there when liked), then, while the
/// pointer is on the row, the queue, the playlist picker and the remove button. Returns whether
/// one was pressed.
#[allow(clippy::too_many_arguments)]
fn actions(
  ui: &mut Ui,
  palette: &Palette,
  view: &CollectionView,
  line: &Line,
  index: usize,
  id: Id,
  rect: Rect,
  t: f32,
  cols: &Cols,
  props: &Props,
  out: &mut Out,
) -> bool {
  let mut pressed = false;
  let mut child = ui.new_child(
    UiBuilder::new()
      .max_rect(rect)
      .layout(Layout::right_to_left(Align::Center)),
  );
  child.spacing_mut().item_spacing.x = 0.0;
  let spotify = is_spotify_track(line);
  let liked = line.id.is_some_and(|track| {
    props.liked.contains(track)
      || props
        .liked_in_page
        .is_some_and(|ids| ids.iter().any(|id| id == track))
  });
  if spotify && (liked || t > 0.0) {
    child.scope(|ui| {
      ui.set_opacity(if liked { 1.0 } else { t });
      let (icon, tone) = if liked {
        (Icon::HeartFilled, Tone::Liked)
      } else {
        (Icon::Heart, Tone::Plain)
      };
      let button = IconButton::new(icon, ICON, 17.0, tone)
        .show(ui, palette, id.with("heart"))
        .on_hover_text(if liked {
          "Remove from Liked Songs"
        } else {
          "Save to Liked Songs"
        });
      if button.clicked() {
        out.commands.extend(like(view, index));
        pressed = true;
      }
    });
  } else {
    child.allocate_space(vec2(ICON, ICON));
  }
  if cols.actions <= ICON {
    return pressed;
  }
  if t <= 0.0 {
    return pressed;
  }
  child.scope(|ui| {
    ui.set_opacity(t);
    let tip = "Add to queue · middle click";
    let button = IconButton::new(Icon::AddToQueue, ICON, 17.0, Tone::Plain)
      .show(ui, palette, id.with("queue"))
      .on_hover_text(tip);
    if button.clicked() {
      out.commands.extend(queue(view, index));
      pressed = true;
    }
    if spotify && view.kind != Kind::Podcast {
      let button = IconButton::new(Icon::Folder, ICON, 17.0, Tone::Plain)
        .show(ui, palette, id.with("add"))
        .on_hover_text("Add to a playlist");
      if button.clicked() {
        out.add_to = Some((index, button.rect));
        pressed = true;
      }
    }
    if view.editable && spotify {
      let button = IconButton::new(Icon::Minus, ICON, 17.0, Tone::Plain)
        .show(ui, palette, id.with("remove"))
        .on_hover_text("Remove from this playlist");
      if button.clicked() {
        out.commands.extend(remove(view, index));
        pressed = true;
      }
    }
  });
  pressed
}

/// `.eq`: three 3 point bars that rise and fall; they hold still while paused.
fn bars(ui: &Ui, palette: &Palette, cell: Rect, moving: bool) {
  let time = ui.input(|input| input.time) as f32;
  let height = 14.0;
  let right = cell.right();
  for n in 0..3 {
    let phase = if moving {
      let turn = (time / 1.4 + [0.0, -0.45 / 1.4, -0.9 / 1.4][n]).fract();
      0.625 + 0.375 * (turn * std::f32::consts::TAU).cos()
    } else {
      0.6
    };
    let x = right - 3.0 - n as f32 * 5.0;
    let bar = Rect::from_min_max(
      pos2(
        x - 3.0 + 3.0,
        cell.center().y + height / 2.0 - height * phase,
      ),
      pos2(x + 3.0, cell.center().y + height / 2.0),
    );
    ui.painter()
      .rect_filled(bar, CornerRadius::same(2), palette.highlight_text);
  }
  if moving {
    ui.ctx().request_repaint_after(BARS_FRAME);
  }
}

/// `.th`: the header's cells, the sorted one lit with its arrow.
fn head_row(ui: &mut Ui, palette: &Palette, props: &Props, cols: &Cols, rect: Rect, out: &mut Out) {
  ui.painter()
    .rect_filled(rect, CornerRadius::ZERO, palette.header);
  ui.painter().hline(
    rect.x_range(),
    rect.bottom() - 0.5,
    Stroke::new(1.0, Color32::from_white_alpha(20)),
  );
  let cells = cols.cells(rect);
  let headers = [
    (Column::Number, "#", cells.number, Align::Max),
    (Column::Title, "Title", cells.title, Align::Min),
    (Column::Time, "Time", cells.time, Align::Max),
  ];
  let album = cells.album.map(|cell| {
    let label = if props.view.kind == Kind::Podcast {
      "Description"
    } else {
      "Album"
    };
    (Column::Album, label, cell, Align::Min)
  });
  for (column, label, cell, align) in headers.into_iter().chain(album) {
    // The whole cell clicks; the arrow sits after the label (before it, right aligned).
    let id = props.id.with(("head", label));
    let response = ui.interact(cell, id, Sense::click());
    let lit = props.sort.column == column;
    let hover = ui
      .ctx()
      .animate_bool_with_time(id.with("hover"), response.hovered(), 0.12);
    let colour = mix(palette.text_2, palette.text, hover.max(f32::from(lit)));
    let font = style::regular(11.9);
    let galley = single_line(ui, label, font, colour, cell.width());
    let arrow = if lit { 12.0 + 4.0 } else { 0.0 };
    let total = galley.size().x + arrow;
    let x = match align {
      Align::Max => cell.right() - total,
      _ => cell.left(),
    };
    let y = cell.center().y - galley.size().y / 2.0;
    let galley_width = galley.size().x;
    ui.painter().galley(pos2(x, y), galley, colour);
    if lit {
      let icon = if props.sort.ascending {
        Icon::Up
      } else {
        Icon::Down
      };
      let at = Rect::from_center_size(
        pos2(x + galley_width + 4.0 + 6.0, cell.center().y),
        vec2(12.0, 12.0),
      );
      icon.paint(ui.painter(), at, palette.highlight_text);
    }
    if response.clicked() {
      out.sort = Some(column);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::demo;
  use crate::egui_ui::model::CollectionView;

  fn playlist(rows: &[(&str, &str, &str, u64)]) -> CollectionView {
    let tracks = rows
      .iter()
      .enumerate()
      .map(|(n, (title, artist, album, ms))| {
        let mut track = demo::track(title, artist, n as u32 + 1);
        track.album = (*album).to_owned();
        track.duration_ms = *ms;
        track
      })
      .collect::<Vec<_>>();
    CollectionView {
      kind: Kind::Playlist,
      key: "spotify:playlist:p".into(),
      positions: Some((0..tracks.len()).map(|n| n + 100).collect()),
      editable: true,
      tracks,
      ..CollectionView::default()
    }
  }

  fn sample() -> CollectionView {
    playlist(&[
      ("Charlie", "Oku", "Low", 200_000),
      ("alpha", "Hush Parade", "High", 100_000),
      ("Bravo", "Oku", "Mid", 300_000),
    ])
  }

  fn only(commands: Vec<Command>) -> Action {
    match commands.as_slice() {
      [Command::Act(action)] => (**action).clone(),
      other => panic!("expected one action, got {other:?}"),
    }
  }

  #[test]
  fn sorting_by_a_column_orders_the_rows_and_a_second_click_reverses_them() {
    let view = sample();
    let by = |column, ascending| order(&view, Sort { column, ascending }, "");
    assert_eq!(by(Column::Number, true), [0, 1, 2]);
    assert_eq!(by(Column::Number, false), [2, 1, 0]);
    // Case does not matter: alpha, Bravo, Charlie.
    assert_eq!(by(Column::Title, true), [1, 2, 0]);
    assert_eq!(by(Column::Album, true), [1, 0, 2]);
    assert_eq!(by(Column::Time, false), [2, 0, 1]);
    let clicked = Sort::default().clicked(Column::Title);
    assert_eq!((clicked.column, clicked.ascending), (Column::Title, true));
    assert!(!clicked.clicked(Column::Title).ascending);
    assert!(Sort::default().is_original() && !clicked.is_original());
  }

  #[test]
  fn filtering_keeps_the_rows_holding_every_word_in_the_title_artists_or_album() {
    let view = sample();
    let shown = |query| order(&view, Sort::default(), query);
    assert_eq!(shown(""), [0, 1, 2]);
    assert_eq!(shown("OKU"), [0, 2]);
    assert_eq!(shown("oku mid"), [2]);
    assert_eq!(shown("hush  high"), [1]);
    assert!(shown("nothing like it").is_empty());
    // Filtering and sorting compose.
    let by_time = Sort {
      column: Column::Time,
      ascending: false,
    };
    assert_eq!(order(&view, by_time, "oku"), [2, 0]);
  }

  #[test]
  fn double_clicking_a_row_of_an_untouched_playlist_plays_it_inside_its_context() {
    let view = sample();
    let shown = order(&view, Sort::default(), "");
    let track = view.tracks[1].uri.clone().unwrap();
    assert_eq!(
      only(play(&view, &shown, 1, false)),
      Action::PlayTrackInContext {
        context: "spotify:playlist:p".into(),
        track
      }
    );
  }

  #[test]
  fn a_sorted_or_filtered_list_plays_the_uris_in_the_order_shown_from_the_row() {
    let view = sample();
    let shown = order(
      &view,
      Sort {
        column: Column::Title,
        ascending: true,
      },
      "",
    );
    let uris: Vec<String> = shown
      .iter()
      .map(|&i| view.tracks[i].uri.clone().unwrap())
      .collect();
    assert_eq!(
      only(play(&view, &shown, 2, true)),
      Action::PlayUris {
        uris,
        offset: Some(2)
      }
    );
    // An artist's top tracks and the liked songs have no context to play inside.
    let liked = CollectionView {
      kind: Kind::Liked,
      key: "liked".into(),
      ..sample()
    };
    assert!(matches!(
      only(play(&liked, &[0, 1, 2], 0, false)),
      Action::PlayUris {
        offset: Some(0),
        ..
      }
    ));
  }

  #[test]
  fn a_middle_click_or_the_queue_button_queues_the_track_and_an_episode_by_its_uri() {
    let view = sample();
    assert_eq!(
      only(vec![queue(&view, 0).unwrap()]),
      Action::QueueTrack(view.tracks[0].clone())
    );
    let show = CollectionView {
      kind: Kind::Podcast,
      episodes: vec![crate::core::plugin_api::EpisodeInfo {
        id: None,
        uri: Some("spotify:episode:e".into()),
        name: "Ep".into(),
        duration_ms: 1,
        show_name: String::new(),
        description: String::new(),
        release_date: String::new(),
        is_playable: true,
        resume_point: None,
        image_url: None,
      }],
      ..CollectionView::default()
    };
    assert_eq!(
      only(vec![queue(&show, 0).unwrap()]),
      Action::AddToQueue("spotify:episode:e".into())
    );
  }

  #[test]
  fn the_heart_saves_the_track_and_adding_names_the_playlist_and_the_track() {
    let view = sample();
    let uri = view.tracks[2].uri.clone().unwrap();
    assert_eq!(
      only(vec![like(&view, 2).unwrap()]),
      Action::ToggleSaveTrack(uri.clone())
    );
    assert_eq!(
      only(vec![
        add_to_playlist(&view, 2, "spotify:playlist:other").unwrap()
      ]),
      Action::AddTrackToPlaylist {
        playlist: "spotify:playlist:other".into(),
        track: uri
      }
    );
  }

  #[test]
  fn removing_sends_the_tracks_position_in_the_playlist_and_only_from_an_editable_one() {
    let mut view = sample();
    let uri = view.tracks[1].uri.clone().unwrap();
    assert_eq!(
      only(vec![remove(&view, 1).unwrap()]),
      Action::RemoveTrackFromPlaylist {
        playlist: "spotify:playlist:p".into(),
        track: uri,
        position: 101
      }
    );
    view.editable = false;
    assert_eq!(remove(&view, 1), None);
  }

  #[test]
  fn creating_a_playlist_sends_its_trimmed_name_and_no_tracks() {
    assert_eq!(
      only(
        crate::egui_ui::pages::create_playlist("  Road mix ")
          .into_iter()
          .collect()
      ),
      Action::CreatePlaylist {
        name: "Road mix".into(),
        track_uris: Vec::new()
      }
    );
    assert!(crate::egui_ui::pages::create_playlist("   ").is_none());
  }

  #[test]
  fn durations_read_as_minutes_and_seconds_and_hours_from_an_hour_up() {
    assert_eq!(duration_text(222_000), "3:42");
    assert_eq!(duration_text(3_723_000), "1:02:03");
    assert_eq!(duration_text(0), "0:00");
  }

  #[test]
  fn the_album_column_goes_when_the_table_is_narrow_and_the_title_takes_its_room() {
    let row = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, ROW));
    let wide = Cols::new(900.0, true, 3).cells(row);
    assert!(wide.album.is_some());
    let narrow =
      Cols::new(500.0, true, 3).cells(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, ROW)));
    assert!(narrow.album.is_none());
    assert!(narrow.title.width() > 250.0);
    // Number, title, album, time and actions never overlap.
    let (title, album) = (wide.title, wide.album.unwrap());
    assert!(wide.number.right() <= title.left());
    assert!(title.right() <= album.left());
    assert!(album.right() <= wide.time.left());
    assert!(wide.time.right() <= wide.actions.left());
  }
}
