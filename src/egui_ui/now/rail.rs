//! The Playlists tab of the left column: the library tree as a compact list. Liked Songs on top,
//! then the rootlist in the Library page's own order ([`arrange`], so the sort and "Folders first"
//! are the page's), folders that open and close in place. A click opens the playlist's page, a
//! double click plays it, a folder's click opens or closes it, and the playlist that plays is in the accent colour.
//! In the small layout a click plays the playlist at once (there the page would take the window
//! over from the player), see [`click_of`].
//! Virtualised like the other two lists.

use super::lists;
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::link::Command;
use crate::egui_ui::model::{Card, CardKind, LibraryView, Node, Snapshot};
use crate::egui_ui::pages::{arrange, Order, LIKED_URI};
use crate::egui_ui::style::{self, mix, Palette};
use crate::egui_ui::widgets::{
  dnd, image_menu, menu_took_click, paint_cover, Icon, ROW_HEIGHT as HEIGHT,
};
use eframe::egui::{self, pos2, vec2, Color32, Id, Rect, Sense, Ui};
use std::collections::HashSet;

const COVER: f32 = 34.0;
const GAP: f32 = 10.0;
const PAD: f32 = 4.0;
/// How far each folder level moves its rows in.
const INDENT: f32 = 14.0;

/// One line of the tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Row<'a> {
  Liked(u32),
  Folder {
    card: &'a Card,
    depth: usize,
    open: bool,
  },
  Playlist {
    card: &'a Card,
    depth: usize,
  },
}

impl Row<'_> {
  /// The URI a row stands for (the liked songs' stand-in URI for the first row).
  pub fn uri(&self) -> &str {
    match self {
      Row::Liked(_) => LIKED_URI,
      Row::Folder { card, .. } | Row::Playlist { card, .. } => &card.uri,
    }
  }
}

/// The rows of the tab: Liked Songs, then each level in [`arrange`]'s order, the folders in
/// `open` unfolded in place under their own row.
pub fn rows<'a>(library: &'a LibraryView, open: &HashSet<String>, order: Order) -> Vec<Row<'a>> {
  let mut out = vec![Row::Liked(library.liked_total)];
  walk(&library.playlists, 0, library, open, order, &mut out);
  out
}

fn walk<'a>(
  nodes: &'a [Node],
  depth: usize,
  library: &'a LibraryView,
  open: &HashSet<String>,
  order: Order,
  out: &mut Vec<Row<'a>>,
) {
  let cards = arrange(
    nodes.iter().map(|node| &node.card).collect(),
    order,
    &library.played,
  );
  for card in cards {
    if card.kind != CardKind::Folder {
      out.push(Row::Playlist { card, depth });
      continue;
    }
    let unfolded = open.contains(&card.uri);
    out.push(Row::Folder {
      card,
      depth,
      open: unfolded,
    });
    if let (true, Some(node)) = (unfolded, nodes.iter().find(|n| n.card.uri == card.uri)) {
      walk(&node.children, depth + 1, library, open, order, out);
    }
  }
}

/// The Liked Songs card the first row opens.
fn liked_card() -> Card {
  Card {
    kind: CardKind::Playlist,
    uri: LIKED_URI.into(),
    name: "Liked Songs".into(),
    sub: String::new(),
    image_url: None,
    pinned: false,
  }
}

/// Whether the row is the context that plays (Liked Songs is the `...:collection` context).
pub fn is_playing(row: &Row, context: Option<&str>) -> bool {
  let Some(context) = context else {
    return false;
  };
  match row {
    Row::Liked(_) => context.ends_with(":collection") || context == LIKED_URI,
    Row::Playlist { card, .. } => card.uri == context,
    Row::Folder { .. } => false,
  }
}

/// Draws the tab. Folder clicks change `open`; a playlist's click pushes its card to `opens`;
/// tracks dropped on a playlist the user can edit become `commands`.
#[allow(clippy::too_many_arguments)]
pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  covers: &Covers,
  palette: &Palette,
  order: Order,
  click_plays: bool,
  open: &mut HashSet<String>,
  opens: &mut Vec<Card>,
  commands: &mut Vec<Command>,
) {
  let rows = rows(&view.library, open, order);
  let context = view.playback.context_uri.as_deref();
  let mut toggled = None;
  lists::list(
    ui,
    "now-playlists",
    rows.len(),
    "No playlists yet.",
    palette,
    |ui, i| {
      let Some(row) = rows.get(i) else { return };
      let playing = is_playing(row, context);
      let takes =
        matches!(row, Row::Playlist { .. }) && dnd::accepts(&view.library.editable, row.uri());
      match line(ui, palette, covers, row, (playing, takes), click_plays) {
        Click::Open(card) => opens.push(card),
        Click::Toggle(uri) => toggled = Some(uri),
        Click::Added(sent) => commands.extend(sent),
        Click::Play(card) => {
          // The same command the page's Play button sends; Liked Songs plays once loaded.
          commands.extend(crate::egui_ui::pages::play_pick(&card, view).unwrap_or_default());
        }
        Click::None => {}
      }
    },
  );
  if let Some(uri) = toggled {
    if !open.remove(&uri) {
      open.insert(uri);
    }
  }
}

enum Click {
  None,
  /// Tracks were dropped on the row: what adds them.
  Added(Vec<Command>),
  Open(Card),
  /// A double click on a playlist: start it from its beginning.
  Play(Card),
  Toggle(String),
}

fn line(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  row: &Row,
  (playing, takes): (bool, bool),
  click_plays: bool,
) -> Click {
  let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
  let id = Id::unique(("now-playlist-row", row.uri()));
  let response = ui.interact(rect, id, Sense::click());
  let t = ui
    .ctx()
    .animate_bool_with_time(id.with("hover"), response.hovered(), 0.12);
  if t > 0.0 {
    let fill = mix(Color32::TRANSPARENT, palette.raised, t);
    ui.painter().rect_filled(rect, 10.0, fill);
  }
  let (depth, card) = match row {
    Row::Liked(_) => (0, liked_card()),
    Row::Folder { card, depth, .. } | Row::Playlist { card, depth } => (*depth, (*card).clone()),
  };
  let left = rect.left() + PAD + INDENT * depth as f32;
  let tile = Rect::from_min_size(
    pos2(left, rect.center().y - COVER / 2.0),
    vec2(COVER, COVER),
  );
  match row {
    Row::Liked(_) | Row::Folder { .. } => {
      ui.painter().rect_filled(tile, 7.0, palette.raised);
      let icon = if matches!(row, Row::Liked(_)) {
        Icon::HeartFilled
      } else {
        Icon::Folder
      };
      let glyph = Rect::from_center_size(tile.center(), vec2(18.0, 18.0));
      icon.paint(ui.painter(), glyph, palette.text_2);
    }
    Row::Playlist { .. } => {
      paint_cover(
        ui,
        palette,
        covers,
        card.image_url.as_deref(),
        Size::Thumb,
        tile,
        7.0,
      );
      if crate::egui_ui::pages::playlist_manage::playlist_of(ui.ctx(), &card).is_some() {
        // The row's own menu: rename, describe, delete, "Open image".
        crate::egui_ui::pages::playlist_manage::context_menu(&response, palette, &card);
      } else {
        image_menu(ui, palette, tile, card.image_url.as_deref(), &card.name);
      }
    }
  }
  let sub = match row {
    Row::Liked(total) => format!("{total} songs"),
    _ => card.sub.clone(),
  };
  let text_left = tile.right() + GAP;
  let chevron = if matches!(row, Row::Folder { .. }) {
    22.0
  } else {
    0.0
  };
  let width = (rect.right() - PAD - chevron - text_left).max(0.0);
  let name_colour = if playing {
    palette.highlight_text
  } else {
    palette.text
  };
  let mut text = ui.new_child(
    egui::UiBuilder::new()
      .max_rect(Rect::from_min_size(
        pos2(text_left, rect.top()),
        vec2(width, HEIGHT),
      ))
      .layout(egui::Layout::top_down(egui::Align::Min)),
  );
  text.set_clip_rect(rect.intersect(ui.clip_rect()));
  text.spacing_mut().item_spacing.y = 1.0;
  text.add_space(6.0);
  text.add(
    egui::Label::new(
      egui::RichText::new(crate::egui_ui::glyphs::readable(&card.name))
        .font(style::medium(13.3))
        .color(name_colour),
    )
    .truncate()
    .selectable(false),
  );
  if !sub.is_empty() {
    text.add(
      egui::Label::new(
        egui::RichText::new(sub)
          .font(style::regular(11.9))
          .color(palette.text_2),
      )
      .truncate()
      .selectable(false),
    );
  }
  if let Row::Folder { open, .. } = row {
    let icon = if *open { Icon::Down } else { Icon::Forward };
    let glyph = Rect::from_center_size(
      pos2(rect.right() - PAD - 10.0, rect.center().y),
      vec2(14.0, 14.0),
    );
    icon.paint(ui.painter(), glyph, palette.text_2);
  }
  // Tracks dragged over: an editable playlist lights up and takes the drop; a collapsed folder
  // under the drag opens after a moment.
  if let Row::Folder {
    card, open: false, ..
  } = row
  {
    if dnd::dwell(ui.ctx(), &response) {
      return Click::Toggle(card.uri.clone());
    }
  }
  if let dnd::Over::Drop(tracks) = dnd::over(ui, &response, rect, 10.0, palette, takes) {
    let title = match row {
      Row::Folder { card, .. } | Row::Playlist { card, .. } => card.name.as_str(),
      Row::Liked(_) => "Liked Songs",
    };
    return Click::Added(dnd::add_checked(ui.ctx(), &tracks, row.uri(), title));
  }
  if !response.clicked() || menu_took_click(ui.ctx()) {
    return Click::None;
  }
  match click_of(
    matches!(row, Row::Folder { .. }),
    response.double_clicked(),
    click_plays,
  ) {
    Act::Nothing => Click::None,
    Act::Toggle => Click::Toggle(card.uri.clone()),
    Act::Play => Click::Play(card),
    Act::Open => Click::Open(card),
  }
}

/// What a click on a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
  Nothing,
  Toggle,
  Play,
  Open,
}

/// The click's meaning. A folder folds or unfolds (the first click of a double click already
/// did: the second is not a toggle back). A playlist opens its page and a double click plays it;
/// with `click_plays` (the small layout) one click plays it and the second click of a double
/// click does nothing more.
///
/// Why: in the small layout this list is on the player screen, and opening a page from there
/// pulled the window over to the content screen; a click that just starts the playlist keeps the
/// player where the user is.
fn click_of(folder: bool, double: bool, click_plays: bool) -> Act {
  match (folder, click_plays, double) {
    (true, _, true) => Act::Nothing,
    (true, _, false) => Act::Toggle,
    (false, true, true) => Act::Nothing,
    (false, true, false) => Act::Play,
    (false, false, true) => Act::Play,
    (false, false, false) => Act::Open,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::pages::Sort;

  #[test]
  fn a_click_opens_in_the_normal_layout_and_plays_in_the_small_one() {
    assert_eq!(click_of(false, false, false), Act::Open);
    assert_eq!(click_of(false, true, false), Act::Play);
    assert_eq!(click_of(false, false, true), Act::Play);
    assert_eq!(click_of(false, true, true), Act::Nothing, "no second start");
    assert_eq!(click_of(true, false, false), Act::Toggle);
    assert_eq!(
      click_of(true, false, true),
      Act::Toggle,
      "folders still fold"
    );
    assert_eq!(click_of(true, true, true), Act::Nothing);
  }

  fn card(kind: CardKind, uri: &str, name: &str, pinned: bool) -> Card {
    Card {
      kind,
      uri: uri.into(),
      name: name.into(),
      sub: String::new(),
      image_url: None,
      pinned,
    }
  }

  fn node(kind: CardKind, uri: &str, name: &str, children: Vec<Node>) -> Node {
    Node {
      card: card(kind, uri, name, false),
      children,
    }
  }

  fn nested() -> LibraryView {
    LibraryView {
      liked_total: 12,
      playlists: vec![
        node(CardKind::Playlist, "p:zed", "Zed", vec![]),
        node(
          CardKind::Folder,
          "f:work",
          "Work",
          vec![
            node(CardKind::Playlist, "p:b", "Bravo", vec![]),
            node(
              CardKind::Folder,
              "f:deep",
              "Deep",
              vec![node(CardKind::Playlist, "p:d", "Delta", vec![])],
            ),
            node(CardKind::Playlist, "p:a", "Alpha", vec![]),
          ],
        ),
        node(CardKind::Playlist, "p:mid", "Mid", vec![]),
      ],
      ..LibraryView::default()
    }
  }

  fn shown(rows: &[Row]) -> Vec<String> {
    rows
      .iter()
      .map(|row| match row {
        Row::Liked(_) => "liked".to_owned(),
        Row::Folder { card, depth, open } => {
          format!(
            "{}{}{}",
            "-".repeat(*depth),
            card.name,
            if *open { " (open)" } else { "" }
          )
        }
        Row::Playlist { card, depth } => format!("{}{}", "-".repeat(*depth), card.name),
      })
      .collect()
  }

  const ORDER: Order = Order {
    sort: Sort::Name,
    folders_first: true,
  };

  #[test]
  fn closed_folders_show_only_their_own_row_after_liked_songs() {
    let library = nested();
    let rows = rows(&library, &HashSet::new(), ORDER);
    assert_eq!(shown(&rows), ["liked", "Work", "Mid", "Zed"]);
  }

  #[test]
  fn an_open_folder_unfolds_in_place_with_its_levels_in_the_pages_order() {
    let library = nested();
    let open: HashSet<String> = ["f:work".to_owned(), "f:deep".to_owned()].into();
    let rows = rows(&library, &open, ORDER);
    assert_eq!(
      shown(&rows),
      [
        "liked",
        "Work (open)",
        "-Deep (open)",
        "--Delta",
        "-Alpha",
        "-Bravo",
        "Mid",
        "Zed"
      ]
    );
  }

  #[test]
  fn an_open_folder_nested_in_a_closed_one_stays_hidden() {
    let library = nested();
    let open: HashSet<String> = ["f:deep".to_owned()].into();
    let rows = rows(&library, &open, ORDER);
    assert_eq!(shown(&rows), ["liked", "Work", "Mid", "Zed"]);
  }

  #[test]
  fn the_engines_order_without_folders_first_keeps_folders_where_the_rootlist_has_them() {
    let library = nested();
    let order = Order {
      sort: Sort::Library,
      folders_first: false,
    };
    let rows = rows(&library, &HashSet::new(), order);
    assert_eq!(shown(&rows), ["liked", "Zed", "Work", "Mid"]);
  }

  #[test]
  fn the_playing_playlist_and_the_liked_songs_context_are_marked() {
    let library = nested();
    let rows = rows(&library, &HashSet::new(), ORDER);
    let marked = |context: &str| -> Vec<String> {
      rows
        .iter()
        .filter(|row| is_playing(row, Some(context)))
        .map(|row| row.uri().to_owned())
        .collect()
    };
    assert_eq!(marked("p:mid"), ["p:mid"]);
    assert_eq!(marked("spotify:user:me:collection"), [LIKED_URI]);
    assert!(marked("p:unknown").is_empty());
    assert!(!is_playing(&rows[1], None));
  }
}
