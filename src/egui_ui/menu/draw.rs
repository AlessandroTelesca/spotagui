//! Paints the track menu with egui's own popup and submenu machinery, in the house popup style
//! (the mock's `.morem`: the popup colour, a hairline, a 10 point radius, 6 points of padding,
//! rows with rounded hover fills). The popup opens at the pointer on a secondary click, flips and
//! clamps inside the window, closes on a click outside or Escape, and only one is open at a time.

use super::{entries, run, Act, Entry, Outcome, Place, Subject};
use crate::egui_ui::model::LibraryView;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{prefs, Icon};
use eframe::egui::epaint::Shadow;
use eframe::egui::menu::{MenuState, SubMenu};
use eframe::egui::style::StyleModifier;
use eframe::egui::{
  self, pos2, vec2, Color32, CornerRadius, Id, Margin, PointerButton, Popup, PopupCloseBehavior,
  Pos2, Rect, Response, ScrollArea, Sense, SetOpenCommand, Stroke, Ui, Vec2,
};
use std::time::Duration;

/// `.morem button`: 36 high, 12 of padding, a 16 px icon column and a 12 gap before the label.
const ROW: f32 = 36.0;
const PAD: f32 = 12.0;
const ICON: f32 = 17.0;
const LABEL_AT: f32 = PAD + ICON + 12.0;
const ARROW: f32 = 14.0;
/// The content width of the menu and of its submenus.
const WIDTH: f32 = 244.0;
const SUB_WIDTH: f32 = 264.0;
const LIST_HEIGHT: f32 = 260.0;
/// "Copied" shows this long before the menu closes.
const FLASH: f64 = 0.7;

/// What the menus draw with.
pub struct Env<'a> {
  pub palette: &'a Palette,
  /// Where the playlists to add to come from.
  pub library: &'a LibraryView,
}

fn popup_id(response: &Response) -> Id {
  Popup::default_response_id(response)
}

/// The menu of `response`'s row is open: the row stays marked while it is.
pub fn is_open(response: &Response) -> bool {
  Popup::is_id_open(&response.ctx, popup_id(response))
}

/// The state one opening keeps (the filter, the focus request, the copy flash) starts over.
fn reset(ctx: &egui::Context, id: Id) {
  ctx.data_mut(|data| {
    data.remove::<String>(id.with("filter"));
    data.remove::<bool>(id.with("focused"));
    data.remove::<f64>(id.with("copied"));
    data.remove::<Pos2>(id.with("at"));
  });
}

/// `.morem`'s look for the popup and every submenu it opens (they inherit this style).
fn popup_style(palette: Palette) -> StyleModifier {
  StyleModifier::new(move |style| {
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.item_spacing = Vec2::ZERO;
    style.visuals.menu_corner_radius = CornerRadius::same(10);
    style.visuals.window_fill = palette.popup;
    style.visuals.window_stroke = Stroke::new(1.0, palette.hairline);
    style.visuals.popup_shadow = Shadow {
      offset: [0, 20],
      blur: 40,
      spread: 0,
      color: Color32::from_black_alpha(190),
    };
  })
}

/// The row's menu: opens on its secondary click (or, with `key`, from the keyboard beside the
/// row), and returns what was chosen. `build` says what the menu is for and is only called while
/// the menu is open.
pub fn show(
  response: &Response,
  key: bool,
  env: &Env,
  build: impl FnOnce() -> (Subject, Place),
) -> Option<Outcome> {
  let ctx = &response.ctx;
  let id = popup_id(response);
  let open = Popup::is_id_open(ctx, id);
  // The press is read from the input, not the response: a label inside the row (a truncated
  // title) can take the hover from the row's own response while the pointer is still on it.
  let secondary = response.contains_pointer()
    && ctx.input(|input| input.pointer.button_clicked(PointerButton::Secondary));
  let command = if secondary || key {
    reset(ctx, id);
    if key {
      // From the keyboard the menu hangs beside the row, not at the pointer.
      let at = pos2(response.rect.left() + 56.0, response.rect.center().y);
      ctx.data_mut(|data| data.insert_temp(id.with("at"), at));
      Popup::open_id(ctx, id);
    }
    Some(SetOpenCommand::Bool(true))
  } else if response.clicked() {
    Some(SetOpenCommand::Bool(false))
  } else {
    None
  };
  if !open && command.is_none() {
    return None;
  }
  // A key opening placed the popup already; the memory keeps it open.
  let command = if key { None } else { command };
  let palette = *env.palette;
  let keyed: Option<Pos2> = ctx.data(|data| data.get_temp(id.with("at")));
  let popup = Popup::menu(response).open_memory(command);
  let inner = match keyed {
    Some(at) => popup.at_position(at),
    None => popup.at_pointer_fixed(),
  }
  .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
  .style(popup_style(palette))
  .gap(2.0)
  .show(|ui| {
    let (subject, place) = build();
    let list = entries(&subject, &place);
    let act = body(ui, env, id, &place, &list)?;
    let mut outcome = run(&act, &subject, &place);
    if let Some(text) = outcome.copy.take() {
      ui.ctx().copy_text(text);
    }
    Some(outcome)
  })?;
  inner.inner
}

fn body(ui: &mut Ui, env: &Env, id: Id, place: &Place, list: &[Entry]) -> Option<Act> {
  ui.set_width(WIDTH);
  let mut act = None;
  let mut group = list.first().map_or(0, Entry::group);
  for (n, entry) in list.iter().enumerate() {
    if entry.group() != group {
      group = entry.group();
      divider(ui, env.palette);
    }
    let key = ui.scope_id().with(("entry", n));
    act = act.or(entry_ui(ui, env, id, key, entry, place));
  }
  if list.is_empty() {
    ui.label(
      egui::RichText::new("Nothing to do with this one.")
        .font(style::regular(13.0))
        .color(env.palette.text_2),
    );
  }
  // The copy keeps the menu a moment to say "Copied".
  if act.as_ref().is_some_and(|act| *act != Act::CopyLink) {
    ui.close();
  }
  act
}

fn entry_ui(ui: &mut Ui, env: &Env, id: Id, key: Id, entry: &Entry, place: &Place) -> Option<Act> {
  let palette = env.palette;
  let tint = match entry {
    Entry::Like { liked: true } => palette.highlight,
    _ => palette.text_2,
  };
  let response = row(
    ui,
    palette,
    key,
    Some((entry.icon(), tint)),
    entry.label(),
    entry.has_submenu(),
  );
  match entry {
    Entry::AddToPlaylist => submenu(ui, &response, |ui| playlists(ui, env, id, place)),
    Entry::Like { .. } => response.clicked().then_some(Act::Like),
    Entry::AddToQueue => response.clicked().then_some(Act::Queue),
    Entry::RemoveFromPlaylist => response.clicked().then_some(Act::RemoveFromPlaylist),
    Entry::RemoveFromQueue => response.clicked().then_some(Act::RemoveFromQueue),
    Entry::GoToArtist(artists) if artists.len() == 1 => {
      response.clicked().then_some(Act::Artist(0))
    }
    Entry::GoToArtist(artists) => submenu(ui, &response, |ui| {
      ui.set_width(WIDTH);
      let mut act = None;
      for (at, artist) in artists.iter().enumerate() {
        let item = row(
          ui,
          palette,
          ui.scope_id().with(at),
          None,
          &artist.name,
          false,
        );
        if item.clicked() {
          act = Some(Act::Artist(at));
        }
      }
      act
    }),
    Entry::GoToAlbum { .. } => response.clicked().then_some(Act::Album),
    Entry::Share { what, .. } => submenu(ui, &response, |ui| copy_row(ui, palette, id, what)),
  }
}

/// The submenu of `response`'s row (the row opens it on hover, to the side with room).
fn submenu(
  ui: &mut Ui,
  response: &Response,
  content: impl FnOnce(&mut Ui) -> Option<Act>,
) -> Option<Act> {
  SubMenu::new().show(ui, response, content)?.inner
}

/// "Copy song link": says "Copied" for a moment after the copy, then closes the menu.
fn copy_row(ui: &mut Ui, palette: &Palette, id: Id, what: &str) -> Option<Act> {
  ui.set_width(WIDTH - 20.0);
  let stamp = id.with("copied");
  let now = ui.input(|input| input.time);
  let at: Option<f64> = ui.data(|data| data.get_temp(stamp));
  let flashing = at.is_some_and(|at| now - at < FLASH);
  let (icon, label) = if flashing {
    (Icon::Check, "Copied".to_owned())
  } else {
    (Icon::Copy, format!("Copy {what} link"))
  };
  let tint = if flashing {
    palette.highlight_text
  } else {
    palette.text_2
  };
  let response = row(
    ui,
    palette,
    ui.scope_id().with("copy"),
    Some((icon, tint)),
    &label,
    false,
  );
  match at {
    Some(at) if flashing => ui
      .ctx()
      .request_repaint_after(Duration::from_secs_f64(FLASH - (now - at) + 0.02)),
    Some(_) => {
      ui.data_mut(|data| data.remove::<f64>(stamp));
      ui.close();
    }
    None => {}
  }
  if response.clicked() && !flashing {
    ui.data_mut(|data| data.insert_temp(stamp, now));
    return Some(Act::CopyLink);
  }
  None
}

/// The submenu of playlists: a filter on top, "New playlist" first, then the ones the track may
/// go to (the user's own and collaborative ones, not the page's own).
fn playlists(ui: &mut Ui, env: &Env, id: Id, place: &Place) -> Option<Act> {
  let palette = env.palette;
  ui.set_width(SUB_WIDTH);
  let filter_id = id.with("filter");
  let mut filter: String = ui.data(|data| data.get_temp(filter_id)).unwrap_or_default();
  let width = ui.available_width();
  let field = prefs::field(
    ui,
    palette,
    &mut filter,
    "Find a playlist",
    false,
    true,
    width,
  );
  let asked = id.with("focused");
  if !ui
    .data(|data| data.get_temp::<bool>(asked))
    .unwrap_or(false)
  {
    field.request_focus();
    ui.data_mut(|data| data.insert_temp(asked, true));
  }
  ui.data_mut(|data| data.insert_temp(filter_id, filter.clone()));
  ui.add_space(6.0);
  let mut act = None;
  let new = row(
    ui,
    palette,
    ui.scope_id().with("new"),
    Some((Icon::Plus, palette.text_2)),
    "New playlist",
    false,
  );
  if new.clicked() {
    act = Some(Act::NewPlaylist);
  }
  let terms = filter.trim().to_lowercase();
  let own = match place {
    Place::Playlist { uri, .. } => Some(uri.as_str()),
    _ => None,
  };
  let mut any = false;
  ScrollArea::vertical()
    .max_height(LIST_HEIGHT)
    .auto_shrink([true, true])
    .show(ui, |ui| {
      for card in env.library.playlist_cards() {
        let wanted = env.library.editable.contains(&card.uri)
          && Some(card.uri.as_str()) != own
          && (terms.is_empty() || card.name.to_lowercase().contains(&terms));
        if !wanted {
          continue;
        }
        any = true;
        if row(
          ui,
          palette,
          ui.scope_id().with(&card.uri),
          None,
          &card.name,
          false,
        )
        .clicked()
        {
          act = Some(Act::AddTo(card.uri.clone()));
        }
      }
    });
  if !any {
    ui.add_space(4.0);
    ui.label(
      egui::RichText::new(if terms.is_empty() {
        "You have no playlist to add to."
      } else {
        "No playlist matches."
      })
      .font(style::regular(12.0))
      .color(palette.text_2),
    );
  }
  act
}

/// The hairline between two groups.
fn divider(ui: &mut Ui, palette: &Palette) {
  let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
  ui.painter().hline(
    rect.shrink2(vec2(4.0, 0.0)).x_range(),
    rect.center().y,
    Stroke::new(1.0, palette.hairline),
  );
}

/// One line: an icon (when it has one), the label, and an arrow when it opens a submenu. It fills
/// under the pointer, and while its submenu is open.
fn row(
  ui: &mut Ui,
  palette: &Palette,
  id: Id,
  icon: Option<(Icon, Color32)>,
  label: &str,
  arrow: bool,
) -> Response {
  let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
  let response = ui.interact(rect, id, Sense::click());
  let open = arrow
    && MenuState::from_ui(ui, |state, _| state.open_item) == Some(SubMenu::id_from_widget_id(id));
  if response.hovered() || response.has_focus() || open {
    ui.painter()
      .rect_filled(rect, CornerRadius::same(7), palette.raised);
  }
  let middle = rect.center().y;
  let label_at = if icon.is_some() { LABEL_AT } else { PAD };
  if let Some((icon, tint)) = icon {
    icon.paint(
      ui.painter(),
      Rect::from_center_size(
        pos2(rect.left() + PAD + ICON / 2.0, middle),
        vec2(ICON, ICON),
      ),
      tint,
    );
  }
  let galley = ui.painter().layout(
    label.to_owned(),
    style::regular(14.0),
    palette.text,
    rect.width() - label_at - PAD - if arrow { ARROW + 8.0 } else { 0.0 },
  );
  ui.painter().galley(
    pos2(rect.left() + label_at, middle - galley.size().y / 2.0),
    galley,
    palette.text,
  );
  if arrow {
    Icon::Forward.paint(
      ui.painter(),
      Rect::from_center_size(
        pos2(rect.right() - PAD - ARROW / 2.0, middle),
        vec2(ARROW, ARROW),
      ),
      palette.text_2,
    );
  }
  response
}
