//! The Library page (the mock's `renderLibrary`): a section switch (playlists, albums, artists,
//! podcasts, liked songs), a filter and a sort, and the section's cards. Playlist folders open
//! inside the page. The lists the engine pages (albums, artists, podcasts) ask for the next
//! page when the grid scrolls near its end.

use super::card::{self, Grid, Tile};
use super::home::push_pick;
use super::{quiet, Pick, SIDE};
use crate::core::action::{Action, ListTarget};
use crate::egui_ui::cache::Covers;
use crate::egui_ui::link::Command;
use crate::egui_ui::model::{Card, CardKind, LibraryView, Node, Snapshot};
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::prefs;
use crate::egui_ui::widgets::Icon;
use eframe::egui::{self, Align, Id, Layout, Margin, RichText, ScrollArea, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
  #[default]
  Playlists,
  Albums,
  Artists,
  Podcasts,
  Liked,
}

impl Section {
  const ALL: [Section; 5] = [
    Section::Playlists,
    Section::Albums,
    Section::Artists,
    Section::Podcasts,
    Section::Liked,
  ];

  fn label(self) -> &'static str {
    match self {
      Section::Playlists => "Playlists",
      Section::Albums => "Albums",
      Section::Artists => "Artists",
      Section::Podcasts => "Podcasts",
      Section::Liked => "Liked songs",
    }
  }

  /// The engine's list this section pages through, with whether more of it exists.
  fn more(self, library: &LibraryView) -> Option<(ListTarget, bool)> {
    match self {
      Section::Albums => Some((ListTarget::SavedAlbums, library.albums_more)),
      Section::Artists => Some((ListTarget::SavedArtists, library.artists_more)),
      Section::Podcasts => Some((ListTarget::SavedShows, library.podcasts_more)),
      Section::Playlists | Section::Liked => None,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
  /// The engine's order: pinned first, then the sidebar's.
  #[default]
  Library,
  Name,
}

/// What the page remembers between frames.
#[derive(Default)]
pub struct State {
  pub section: Section,
  filter: String,
  sort: Sort,
  /// The folders opened, outermost first (their URIs).
  folders: Vec<String>,
  /// The length of the list the next page was last asked for, so one length asks once.
  asked_at: usize,
  /// The name being typed for a new playlist; `None` while the "New playlist" button is closed.
  naming: Option<String>,
}

impl State {
  /// The Library's main page: the playlists section at its top level, no filter.
  pub fn go_to_root(&mut self) {
    self.section = Section::Playlists;
    self.filter.clear();
    self.folders.clear();
    self.asked_at = 0;
    self.naming = None;
  }
}

/// The cards a section shows: the folder level that is open (or, while filtering, every playlist
/// of every folder), filtered by name and line, then sorted. Pinned playlists stay first.
pub fn visible<'a>(
  library: &'a LibraryView,
  section: Section,
  folders: &[String],
  filter: &str,
  sort: Sort,
) -> Vec<&'a Card> {
  let filter = filter.trim().to_lowercase();
  let mut cards: Vec<&Card> = match section {
    Section::Playlists if filter.is_empty() => level(&library.playlists, folders)
      .iter()
      .map(|node| &node.card)
      .collect(),
    Section::Playlists => library.playlist_cards(),
    Section::Albums => library.albums.iter().collect(),
    Section::Artists => library.artists.iter().collect(),
    Section::Podcasts => library.podcasts.iter().collect(),
    Section::Liked => Vec::new(),
  };
  if !filter.is_empty() {
    cards.retain(|card| {
      card.name.to_lowercase().contains(&filter) || card.sub.to_lowercase().contains(&filter)
    });
  }
  if sort == Sort::Name {
    // Stable: the pinned ones keep their lead.
    cards.sort_by_cached_key(|card| (!card.pinned, card.name.to_lowercase()));
  }
  cards
}

/// The nodes of the folder `path` leads to (the root for an empty path or one that no longer
/// exists after a refresh).
fn level<'a>(nodes: &'a [Node], path: &[String]) -> &'a [Node] {
  let Some((first, rest)) = path.split_first() else {
    return nodes;
  };
  match nodes.iter().find(|node| node.card.uri == *first) {
    Some(folder) => level(&folder.children, rest),
    None => nodes,
  }
}

fn folder_name<'a>(nodes: &'a [Node], path: &[String]) -> Option<&'a str> {
  let (first, rest) = path.split_first()?;
  let folder = nodes.iter().find(|node| node.card.uri == *first)?;
  if rest.is_empty() {
    Some(&folder.card.name)
  } else {
    folder_name(&folder.children, rest)
  }
}

/// The engine's request for the next page, when the grid shows its last rows, the list has more
/// and this length has not been asked yet.
fn next_page(
  section: Section,
  library: &LibraryView,
  shown_end: usize,
  len: usize,
  asked_at: &mut usize,
) -> Option<Command> {
  let (target, more) = section.more(library)?;
  if !more || shown_end < len || *asked_at == len {
    return None;
  }
  *asked_at = len;
  Some(Command::act(Action::LoadMore(target)))
}

pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  palette: &Palette,
  picks: &mut Vec<Pick>,
  commands: &mut Vec<Command>,
) {
  let library = &view.library;
  // Read before anything is drawn: a row that overflows widens the ui and its `available_width`.
  let page_width = ui.available_width();
  // The mock's switcher sits 2 points higher than the page gap alone puts it; the grid stays put.
  ui.add_space(-2.0);
  egui::Frame::new()
    .inner_margin(Margin {
      left: SIDE,
      right: SIDE,
      top: 0,
      bottom: 0,
    })
    .show(ui, |ui| bar(ui, palette, state, commands));
  ui.add_space(19.0);
  if state.section == Section::Liked {
    egui::Frame::new()
      .inner_margin(Margin::symmetric(SIDE, 0))
      .show(ui, |ui| liked(ui, palette, covers, library, picks));
    return;
  }
  let cards = visible(
    library,
    state.section,
    &state.folders,
    &state.filter,
    state.sort,
  );
  let in_folder = state.section == Section::Playlists
    && state.filter.trim().is_empty()
    && !state.folders.is_empty();
  if in_folder {
    egui::Frame::new()
      .inner_margin(Margin::symmetric(SIDE, 0))
      .show(ui, |ui| {
        let name = folder_name(&library.playlists, &state.folders).unwrap_or("Folder");
        ui.horizontal(|ui| {
          if ui
            .link(RichText::new("‹ Playlists").font(crate::egui_ui::style::regular(13.0)))
            .clicked()
          {
            state.folders.pop();
          }
          quiet(ui, palette, &format!("·  {name}"));
        });
        ui.add_space(10.0);
      });
  }
  if cards.is_empty() {
    egui::Frame::new()
      .inner_margin(Margin::symmetric(SIDE, 0))
      .show(ui, |ui| {
        quiet(ui, palette, &empty_text(state, library));
      });
    return;
  }
  // Rows are a fixed height, so a library of thousands only builds what is on screen.
  let spacing = ui.spacing().scroll.allocated_width();
  let grid = Grid::new(grid_width(page_width, spacing), Tile::Grid);
  let rows = grid.rows(cards.len());
  let mut opened_folder = None;
  let mut area = ScrollArea::vertical()
    .id_salt(("library-scroll", state.section.label()))
    .auto_shrink([false, false]);
  if super::take_scroll_top(ui.ctx()) {
    area = area.vertical_scroll_offset(0.0);
  }
  area.show_rows(ui, grid.row_height(), rows, |ui, range| {
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::Frame::new()
      .inner_margin(Margin::symmetric(SIDE, 0))
      .show(ui, |ui| {
        for row in range.clone() {
          grid.row(ui, row, cards.len(), |ui, index| {
            let card = cards[index];
            let out = card::tile(ui, palette, covers, card, grid.width, Tile::Grid);
            if card.kind == CardKind::Folder && out.open {
              opened_folder = Some(card.uri.clone());
            } else {
              push_pick(out, card, picks);
            }
          });
        }
      });
    commands.extend(next_page(
      state.section,
      library,
      range.end * grid.columns,
      cards.len(),
      &mut state.asked_at,
    ));
  });
  if let Some(folder) = opened_folder {
    state.folders.push(folder);
  }
}

/// The width the card grid may fill: the page less its side gutters and the scroll bar's room.
fn grid_width(page_width: f32, scroll_bar: f32) -> f32 {
  page_width - 2.0 * f32::from(SIDE) - scroll_bar
}

/// The section switch, the filter and the sort.
fn bar(ui: &mut Ui, palette: &Palette, state: &mut State, commands: &mut Vec<Command>) {
  let mut second_row = false;
  let row_width = ui.available_width();
  ui.horizontal_wrapped(|ui| {
    ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
    let options: Vec<(String, String)> = Section::ALL
      .iter()
      .map(|section| (section.label().to_owned(), section.label().to_owned()))
      .collect();
    if let Some(picked) = prefs::segmented_within(
      ui,
      palette,
      &options,
      state.section.label(),
      true,
      Id::unique("library-section"),
      row_width,
    ) {
      if let Some(section) = Section::ALL.iter().find(|s| s.label() == picked) {
        state.section = *section;
        state.filter.clear();
        state.folders.clear();
        state.asked_at = 0;
        state.naming = None;
      }
    }
    if state.section == Section::Playlists {
      new_playlist(ui, palette, state, commands);
    }
    if state.section != Section::Liked {
      // `.spacer{flex:1}`: filter and sort go to the right edge when they fit on the row.
      let left = ui.available_size_before_wrap().x;
      if left >= FILTER_SORT {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
          sort_select(ui, palette, state);
          filter_field(
            ui,
            palette,
            &mut state.filter,
            "Filter",
            "library-filter",
            None,
          );
        });
      } else {
        second_row = true;
      }
    }
  });
  // A frame cannot wrap inside a wrapping row, so what does not fit beside the switch gets a
  // row of its own below it.
  if second_row {
    ui.add_space(8.0);
    // Wrapping: the filter and the sort share the row only when both fit in it.
    ui.horizontal_wrapped(|ui| {
      ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
      filter_field(
        ui,
        palette,
        &mut state.filter,
        "Filter",
        "library-filter",
        None,
      );
      // The select does not shrink to what is left: it starts a row of its own instead.
      if ui.available_size_before_wrap().x < prefs::select_width(ui, &sort_options()) {
        ui.end_row();
      }
      sort_select(ui, palette, state);
    });
  }
}

fn sort_options() -> [(String, String); 2] {
  [
    ("library".to_owned(), "Library order".to_owned()),
    ("name".to_owned(), "Name".to_owned()),
  ]
}

/// "New playlist": a button that opens a name field; Enter or "Create" makes the playlist.
fn new_playlist(ui: &mut Ui, palette: &Palette, state: &mut State, commands: &mut Vec<Command>) {
  let Some(name) = state.naming.as_mut() else {
    if prefs::pill_button(ui, palette, "New playlist", true, prefs::Pill::Quiet).clicked() {
      state.naming = Some(String::new());
    }
    return;
  };
  let field = prefs::field(ui, palette, name, "Playlist name", false, true, 180.0);
  field.request_focus();
  let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
  let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
  let create = prefs::pill_button(ui, palette, "Create", true, prefs::Pill::Primary).clicked();
  let cancel = prefs::pill_button(ui, palette, "Cancel", true, prefs::Pill::Quiet).clicked();
  if enter || create {
    if let Some(command) = super::create_playlist(name) {
      commands.push(command);
      state.naming = None;
    }
  } else if escape || cancel {
    state.naming = None;
  }
}

/// The room the filter and the sort need beside the section switch to share its row.
const FILTER_SORT: f32 = 360.0;

/// `.field`: a 34 high pill with a 16 point search icon, a gap of 8 and a 150 wide input.
pub(super) fn filter_field(
  ui: &mut Ui,
  palette: &Palette,
  text: &mut String,
  hint: &str,
  id: &str,
  shortcut: Option<&str>,
) -> egui::Response {
  use crate::egui_ui::style;
  let edit_id = Id::unique(id);
  // `.field:focus-within{border-color:var(--hl)}`
  let focused = ui.memory(|memory| memory.has_focus(edit_id));
  let border = if focused {
    palette.highlight
  } else {
    palette.hairline
  };
  let frame = egui::Frame::new()
    .fill(palette.raised)
    .stroke(egui::Stroke::new(1.0, border))
    .corner_radius(egui::CornerRadius::same(99))
    .inner_margin(egui::Margin::symmetric(12, 0));
  // The pill is the mock's width: 12 + icon 16 + 8 + input 150 (+ 8 + the chip) + 12.
  let width = if shortcut.is_some() { 258.0 } else { 204.0 };
  ui.allocate_ui_with_layout(
    egui::vec2(width, 34.0),
    Layout::left_to_right(Align::Center),
    |ui| {
      frame
        .show(ui, |ui| {
          ui.set_height(32.0);
          ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            Icon::Search.paint(ui.painter(), rect, palette.text_2);
            let edit = ui.add(
              egui::TextEdit::singleline(text)
                .id(edit_id)
                .hint_text(egui::RichText::new(hint).color(palette.text_2))
                .font(style::regular(13.0))
                .text_color(palette.text)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_width(150.0),
            );
            // `kbd`: 600 11px, padding 3 6, radius 5, fill2 and a hairline border; it stays while typing.
            if let Some(keys) = shortcut {
              crate::egui_ui::widgets::kbd(ui, palette, keys);
            }
            edit
          })
          .inner
        })
        .inner
    },
  )
  .inner
}

fn sort_select(ui: &mut Ui, palette: &Palette, state: &mut State) {
  {
    let sorts = sort_options();
    let current = if state.sort == Sort::Name {
      "name"
    } else {
      "library"
    };
    if let Some(picked) = prefs::select(
      ui,
      palette,
      &sorts,
      current,
      true,
      Id::unique("library-sort"),
    ) {
      state.sort = if picked == "name" {
        Sort::Name
      } else {
        Sort::Library
      };
    }
  }
}

/// The liked songs: one wide card; the songs themselves are the collection page's.
fn liked(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  library: &LibraryView,
  picks: &mut Vec<Pick>,
) {
  let card = Card {
    kind: CardKind::Playlist,
    uri: LIKED_URI.into(),
    name: "Liked Songs".into(),
    sub: crate::egui_ui::catalogue::liked_line(library.liked_total),
    image_url: None,
    pinned: false,
  };
  let width = ui.available_width().min(420.0);
  let out = card::wide(ui, palette, covers, &card, width, Some(Icon::HeartFilled));
  push_pick(out, &card, picks);
}

/// A stand-in URI for the liked songs card; `Pick::page` turns it into the liked songs page.
pub const LIKED_URI: &str = "spotify:collection:tracks";

fn empty_text(state: &State, library: &LibraryView) -> String {
  let filter = state.filter.trim();
  if !filter.is_empty() {
    return format!(
      "Nothing named “{filter}” in {}.",
      state.section.label().to_lowercase()
    );
  }
  let loaded = match state.section {
    Section::Playlists => !library.playlists.is_empty(),
    Section::Albums => !library.albums.is_empty(),
    Section::Artists => !library.artists.is_empty(),
    Section::Podcasts => !library.podcasts.is_empty(),
    Section::Liked => true,
  };
  if loaded {
    "Nothing in this folder.".to_owned()
  } else {
    format!("No {} yet.", state.section.label().to_lowercase())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::model::CardKind;

  fn card(kind: CardKind, uri: &str, name: &str, pinned: bool) -> Card {
    Card {
      kind,
      uri: uri.into(),
      name: name.into(),
      sub: format!("sub of {name}"),
      image_url: None,
      pinned,
    }
  }

  fn node(card: Card, children: Vec<Node>) -> Node {
    Node { card, children }
  }

  fn library() -> LibraryView {
    LibraryView {
      playlists: vec![
        node(card(CardKind::Playlist, "p:zed", "Zed", true), vec![]),
        node(
          card(CardKind::Folder, "f:1", "Road", false),
          vec![
            node(card(CardKind::Playlist, "p:in", "Inside", false), vec![]),
            node(
              card(CardKind::Folder, "f:2", "Deeper", false),
              vec![node(
                card(CardKind::Playlist, "p:deep", "Deep one", false),
                vec![],
              )],
            ),
          ],
        ),
        node(card(CardKind::Playlist, "p:alpha", "alpha", false), vec![]),
      ],
      albums: vec![card(CardKind::Album, "a:1", "Night", false)],
      albums_more: true,
      ..LibraryView::default()
    }
  }

  fn names(cards: &[&Card]) -> Vec<String> {
    cards.iter().map(|c| c.name.clone()).collect()
  }

  #[test]
  fn the_root_shows_playlists_and_folders_in_library_order() {
    let lib = library();
    let cards = visible(&lib, Section::Playlists, &[], "", Sort::Library);
    assert_eq!(names(&cards), ["Zed", "Road", "alpha"]);
  }

  #[test]
  fn an_open_folder_shows_its_own_level() {
    let lib = library();
    let path = vec!["f:1".to_owned()];
    assert_eq!(
      names(&visible(&lib, Section::Playlists, &path, "", Sort::Library)),
      ["Inside", "Deeper"]
    );
    let deeper = vec!["f:1".to_owned(), "f:2".to_owned()];
    assert_eq!(
      names(&visible(
        &lib,
        Section::Playlists,
        &deeper,
        "",
        Sort::Library
      )),
      ["Deep one"]
    );
    // A folder that is gone after a refresh falls back to the root instead of showing nothing.
    let gone = vec!["f:9".to_owned()];
    assert_eq!(
      visible(&lib, Section::Playlists, &gone, "", Sort::Library).len(),
      3
    );
    assert_eq!(folder_name(&lib.playlists, &deeper), Some("Deeper"));
  }

  #[test]
  fn filtering_looks_through_every_folder_and_skips_the_folders_themselves() {
    let lib = library();
    let found = visible(&lib, Section::Playlists, &[], "DEEP", Sort::Library);
    assert_eq!(names(&found), ["Deep one"]);
    // The filter also matches the quiet line.
    let by_line = visible(
      &lib,
      Section::Playlists,
      &[],
      "sub of inside",
      Sort::Library,
    );
    assert_eq!(names(&by_line), ["Inside"]);
  }

  #[test]
  fn sorting_by_name_ignores_case_and_keeps_pinned_first() {
    let lib = library();
    let sorted = visible(&lib, Section::Playlists, &[], "", Sort::Name);
    assert_eq!(names(&sorted), ["Zed", "alpha", "Road"]);
  }

  #[test]
  fn the_next_page_is_asked_once_per_length_and_only_near_the_end() {
    let lib = library();
    let mut asked = 0;
    // Not at the end yet.
    assert_eq!(next_page(Section::Albums, &lib, 3, 10, &mut asked), None);
    // At the end: asks, then not again for the same length.
    let first = next_page(Section::Albums, &lib, 12, 10, &mut asked);
    assert_eq!(
      first,
      Some(Command::act(Action::LoadMore(ListTarget::SavedAlbums)))
    );
    assert_eq!(next_page(Section::Albums, &lib, 12, 10, &mut asked), None);
    // The list grew: it may ask again.
    assert!(next_page(Section::Albums, &lib, 24, 20, &mut asked).is_some());
    // Playlists have everything; artists have no more here.
    assert_eq!(
      next_page(Section::Playlists, &lib, 12, 10, &mut asked),
      None
    );
    assert_eq!(next_page(Section::Artists, &lib, 12, 10, &mut 0), None);
  }

  #[test]
  fn the_empty_text_says_what_the_filter_missed_or_that_the_section_is_empty() {
    let lib = library();
    let mut state = State::default();
    state.filter = "xyz".into();
    assert_eq!(
      empty_text(&state, &lib),
      "Nothing named “xyz” in playlists."
    );
    state.filter.clear();
    state.section = Section::Podcasts;
    assert_eq!(empty_text(&state, &lib), "No podcasts yet.");
  }

  /// Draws the page in a window `width` wide (two frames, the second sees the first's layout)
  /// and gives the right edge of what it drew.
  fn drawn_right_edge(width: f32, section: Section) -> f32 {
    use crate::egui_ui::cache::Covers;
    let ctx = egui::Context::default();
    crate::egui_ui::style::install(&ctx);
    let albums = (0..20)
      .map(|i| {
        card(
          CardKind::Album,
          &format!("u:{i}"),
          &format!("Item {i}"),
          false,
        )
      })
      .collect();
    let view = Snapshot {
      library: std::sync::Arc::new(LibraryView {
        albums,
        ..library()
      }),
      ..Snapshot::default()
    };
    let mut state = State {
      section,
      ..State::default()
    };
    let mut edge = 0.0;
    for _ in 0..2 {
      let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
          egui::Pos2::ZERO,
          egui::vec2(width, 600.0),
        )),
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        show(
          ui,
          &view,
          &mut state,
          &Covers::off(),
          &Palette::NEUTRAL,
          &mut Vec::new(),
          &mut Vec::new(),
        );
        edge = ui.min_rect().right();
      });
      output.textures_delta.clear();
    }
    edge
  }

  #[test]
  fn the_section_chips_and_the_card_grid_fit_a_360_and_a_420_wide_window() {
    for width in [360.0, 420.0] {
      for section in [Section::Playlists, Section::Albums] {
        let edge = drawn_right_edge(width, section);
        assert!(
          edge <= width + 0.5,
          "{section:?} at {width}: right edge {edge}"
        );
      }
    }
    // The grid is built from the page width less the gutters and the scroll bar.
    assert_eq!(grid_width(360.0, 10.0), 360.0 - 40.0 - 10.0);
  }
}
