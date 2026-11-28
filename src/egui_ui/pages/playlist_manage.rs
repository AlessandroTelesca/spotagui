//! Rename, describe, delete: what the window offers on a playlist besides playing it. The three
//! places that list playlists (the page's "…" menu, a card's right-click menu, the rail's rows)
//! only *ask* ([`ask`]); one [`Dialogs`] in the shell shows the dialog and sends the commands, so
//! the three cannot disagree and a dialog opened from the rail also works on the player screen of
//! the small layout.
//!
//! Why a request in the egui memory and not a callback: the rows are drawn deep inside lists that
//! return only commands, and the dialogs must be drawn over the whole window once per frame.
//!
//! Ownership: only a playlist the user created (`LibraryView::owned`) can be renamed, described
//! or deleted. Any other one in the library (followed, collaborative) offers "Remove from library".
//! Deleting one's own playlist is, on Spotify, the same call as leaving a followed one: the
//! engine's `Action::UnfollowPlaylist`.

use super::name_dialog::{Answer, NameDialog};
use crate::core::action::Action;
use crate::egui_ui::link::{Call, Command};
use crate::egui_ui::menu;
use crate::egui_ui::model::{Cached, Card, CardKind, Collections, Kind, LibraryView, Snapshot};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::{note_menu_click, open_image, prefs, Icon};
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, vec2, Align, Color32, Context, Frame, Id, Layout, Margin, Modal, PointerButton, Popup,
  PopupCloseBehavior, Response, RichText, SetOpenCommand, Stroke, Ui,
};
use std::sync::Arc;

/// The playlist a request is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
  pub uri: String,
  pub name: String,
  /// What it says about itself when the window knows (an opened page does; the library list
  /// has no description), else empty.
  pub description: String,
  pub owned: bool,
}

/// One line of the playlist menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
  Rename,
  Describe,
  Delete,
  /// The same call as [`Item::Delete`] for a playlist that is not the user's own.
  Leave,
}

impl Item {
  pub fn label(self) -> &'static str {
    match self {
      Item::Rename => "Rename",
      Item::Describe => "Edit description",
      Item::Delete => "Delete playlist",
      Item::Leave => "Remove from library",
    }
  }

  /// Glyphs already in the icon set: the set has no pencil and no bin, so a rename keeps the
  /// lines glyph the page's menu always used, the description the prompt's, a delete the cross
  /// and a removal the minus.
  pub fn icon(self) -> Icon {
    match self {
      Item::Rename => Icon::Lyrics,
      Item::Describe => Icon::Prompt,
      Item::Delete => Icon::Close,
      Item::Leave => Icon::Minus,
    }
  }

  fn ask(self, playlist: Playlist) -> Ask {
    match self {
      Item::Rename => Ask::Rename(playlist),
      Item::Describe => Ask::Describe(playlist),
      Item::Delete | Item::Leave => Ask::Delete(playlist),
    }
  }
}

/// The lines the menu of a playlist lists.
pub fn items(owned: bool) -> Vec<Item> {
  if owned {
    vec![Item::Rename, Item::Describe, Item::Delete]
  } else {
    vec![Item::Leave]
  }
}

/// What a row asks the shell for.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
  Rename(Playlist),
  Describe(Playlist),
  /// Delete (an owned playlist) or remove from the library, after a confirmation.
  Delete(Playlist),
}

fn request_id() -> Id {
  Id::unique("playlist-manage-request")
}

fn known_id() -> Id {
  Id::unique("playlist-manage-known")
}

/// A row asks for a dialog.
pub fn ask(ctx: &Context, ask: Ask) {
  ctx.data_mut(|data| data.insert_temp(request_id(), ask));
  ctx.request_repaint();
}

/// What the rows of a frame can read about playlists without being handed the snapshot.
#[derive(Clone)]
struct Known {
  library: Arc<LibraryView>,
  collections: Arc<Collections>,
  cached: Arc<Vec<Cached>>,
}

/// Once a frame, before the rows: makes the library and the opened pages reachable for
/// [`playlist_of`].
pub fn share(ctx: &Context, view: &Snapshot) {
  let known = Known {
    library: Arc::clone(&view.library),
    collections: Arc::clone(&view.collections),
    cached: Arc::clone(&view.cached),
  };
  ctx.data_mut(|data| data.insert_temp(known_id(), known));
}

impl Known {
  fn description(&self, uri: &str) -> String {
    self
      .collections
      .playlist
      .iter()
      .chain(self.cached.iter().map(|held| &held.view))
      .find(|view| view.kind == Kind::Playlist && view.key == uri)
      .map(|view| view.description.clone())
      .unwrap_or_default()
  }
}

/// The playlist a card stands for, as the dialogs need it, or `None` for a card that is not a
/// playlist or before the window has shared what it knows.
pub fn playlist_of(ctx: &Context, card: &Card) -> Option<Playlist> {
  if card.kind != CardKind::Playlist || !card.uri.starts_with("spotify:playlist:") {
    return None;
  }
  let known: Known = ctx.data(|data| data.get_temp(known_id()))?;
  // Only a playlist of the library can be left or deleted (a card of Spotify's own shelves is not).
  if !known
    .library
    .playlist_cards()
    .iter()
    .any(|held| held.uri == card.uri)
  {
    return None;
  }
  Some(Playlist {
    uri: card.uri.clone(),
    name: card.name.clone(),
    description: known.description(&card.uri),
    owned: known.library.owned.contains(&card.uri),
  })
}

/// The right-click menu of a playlist card or row: [`items`], each asking for its dialog. Does
/// nothing for a card that is not a playlist.
pub fn context_menu(response: &Response, palette: &Palette, card: &Card) {
  let ctx = &response.ctx;
  let Some(playlist) = playlist_of(ctx, card) else {
    return;
  };
  let id = Popup::default_response_id(response);
  let open = Popup::is_id_open(ctx, id);
  // Read from the input, as the track menu does: a label inside the row may take the hover.
  let secondary = response.contains_pointer()
    && ctx.input(|input| input.pointer.button_clicked(PointerButton::Secondary));
  let command = if secondary {
    Some(SetOpenCommand::Bool(true))
  } else if response.clicked() {
    Some(SetOpenCommand::Bool(false))
  } else {
    None
  };
  if !open && command.is_none() {
    return;
  }
  let palette = *palette;
  Popup::menu(response)
    .open_memory(command)
    .at_pointer_fixed()
    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
    .style(menu::popup_style(palette))
    .gap(2.0)
    .show(|ui| {
      ui.set_width(menu::MENU_WIDTH);
      for item in items(playlist.owned) {
        let line = menu::menu_row(
          ui,
          &palette,
          ui.scope_id().with(item.label()),
          Some((item.icon(), palette.text_2)),
          item.label(),
          false,
        );
        if line.clicked() {
          self::ask(ui.ctx(), item.ask(playlist.clone()));
          note_menu_click(ui.ctx());
          ui.close();
        }
      }
      if let Some(url) = card.image_url.as_deref().filter(|url| !url.is_empty()) {
        let line = menu::menu_row(
          ui,
          &palette,
          ui.scope_id().with("open-image"),
          Some((Icon::Expand, palette.text_2)),
          "Open image",
          false,
        );
        if line.clicked() {
          open_image(ui.ctx(), url, &card.name);
          note_menu_click(ui.ctx());
          ui.close();
        }
      }
    });
}

/// The same lines for the page's own "…" menu, drawn by the page in its popup: `rows` gets each
/// item to draw (true when clicked).
pub fn page_items(ctx: &Context, playlist: &Playlist, mut row: impl FnMut(Item) -> bool) -> bool {
  let mut clicked = false;
  for item in items(playlist.owned) {
    if row(item) {
      self::ask(ctx, item.ask(playlist.clone()));
      clicked = true;
    }
  }
  clicked
}

/// What the dialogs did in a frame.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
  pub commands: Vec<Command>,
  /// A playlist was deleted (or left): the shell takes its pages out of the history.
  pub deleted: Option<String>,
}

enum Active {
  Rename(String, String, NameDialog),
  Describe(String, String, NameDialog),
  Delete(Playlist),
}

/// The dialog on screen, if any. One at a time: a new request replaces it.
#[derive(Default)]
pub struct Dialogs {
  active: Option<Active>,
}

impl Dialogs {
  /// Whether a dialog is up: the Escape that closes it must not also leave the page.
  pub fn is_open(&self) -> bool {
    self.active.is_some()
  }

  /// Opens the delete confirmation at once, for a test of the shell's key rules.
  #[cfg(test)]
  pub fn open_delete_for_test(&mut self, playlist: Playlist) {
    self.active = Some(Active::Delete(playlist));
  }

  /// Takes a pending request and draws the open dialog for one frame.
  pub fn show(&mut self, ctx: &Context, palette: &Palette) -> Done {
    let asked: Option<Ask> = ctx.data_mut(|data| {
      let asked = data.get_temp(request_id());
      data.remove::<Ask>(request_id());
      asked
    });
    if let Some(asked) = asked {
      self.active = Some(match asked {
        Ask::Rename(p) => Active::Rename(
          p.uri,
          p.name.clone(),
          NameDialog::new("Rename playlist", "Rename", "Playlist name", &p.name),
        ),
        Ask::Describe(p) => {
          Active::Describe(p.uri, p.name, NameDialog::description(&p.description))
        }
        Ask::Delete(p) => Active::Delete(p),
      });
    }
    let mut done = Done::default();
    let Some(active) = self.active.as_mut() else {
      return done;
    };
    let close = match active {
      Active::Rename(uri, old, dialog) => match dialog.show(ctx, palette) {
        Answer::Open => false,
        Answer::Cancel => true,
        Answer::Confirm(name) => {
          if name != *old {
            done.commands.push(Command::Call(Call::RenamePlaylist {
              playlist: uri.clone(),
              name,
            }));
          }
          true
        }
      },
      Active::Describe(uri, name, dialog) => match dialog.show(ctx, palette) {
        Answer::Open => false,
        Answer::Cancel => true,
        Answer::Confirm(description) => {
          done.commands.push(Command::Call(Call::DescribePlaylist {
            playlist: uri.clone(),
            name: name.clone(),
            description,
          }));
          true
        }
      },
      Active::Delete(playlist) => match confirm_delete(ctx, palette, playlist) {
        Verdict::Open => false,
        Verdict::Cancel => true,
        Verdict::Delete => {
          done.commands = delete_commands(&playlist.uri);
          done.deleted = Some(playlist.uri.clone());
          true
        }
      },
    };
    if close {
      self.active = None;
    }
    done
  }
}

/// What deleting sends: the engine's unfollow, and the window's own records going.
pub fn delete_commands(uri: &str) -> Vec<Command> {
  vec![
    Command::act(Action::UnfollowPlaylist(uri.to_owned())),
    Command::Call(Call::ForgetPlaylist {
      uri: uri.to_owned(),
    }),
  ]
}

/// What the confirmation says after a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
  Open,
  Delete,
  Cancel,
}

/// Only the red button deletes. Enter does nothing (a keystroke meant for a text field must
/// never destroy a playlist) and Escape, a click outside and "Cancel" cancel, and win.
pub fn decide_delete(delete_clicked: bool, cancel: bool) -> Verdict {
  if cancel {
    Verdict::Cancel
  } else if delete_clicked {
    Verdict::Delete
  } else {
    Verdict::Open
  }
}

/// The wording of the confirmation: title, explanation and the red button's label.
pub fn delete_text(playlist: &Playlist) -> (String, &'static str, &'static str) {
  if playlist.owned {
    (
      format!("Delete {}?", playlist.name),
      "It leaves your library. Spotify keeps it for a while, so it can be restored from your account page.",
      "Delete",
    )
  } else {
    (
      format!("Remove {} from your library?", playlist.name),
      "The playlist stays on Spotify; you can follow it again at any time.",
      "Remove",
    )
  }
}

const WIDTH: f32 = 380.0;

fn confirm_delete(ctx: &Context, palette: &Palette, playlist: &Playlist) -> Verdict {
  let frame = Frame::new()
    .fill(palette.popup)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(18.0)
    .inner_margin(Margin::symmetric(24, 22))
    .shadow(Shadow {
      offset: [0, 40],
      blur: 80,
      spread: 0,
      color: Color32::BLACK,
    });
  let (title, body, button) = delete_text(playlist);
  let mut delete = false;
  let mut cancel = false;
  let modal = Modal::new(Id::unique("playlist-delete-confirm"))
    .backdrop_color(Color32::from_black_alpha(0xa6))
    .frame(frame)
    .show(ctx, |ui: &mut Ui| {
      ui.set_width(WIDTH - 50.0);
      ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
      ui.add(
        egui::Label::new(
          RichText::new(title)
            .font(style::serif(24.0))
            .color(palette.text),
        )
        .wrap(),
      );
      ui.add_space(10.0);
      ui.add(
        egui::Label::new(
          RichText::new(body)
            .font(style::regular(13.0))
            .color(palette.text_2),
        )
        .wrap(),
      );
      ui.add_space(18.0);
      ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        delete = prefs::pill_button(ui, palette, button, true, prefs::Pill::Danger).clicked();
        cancel |= prefs::pill_button(ui, palette, "Cancel", true, prefs::Pill::Quiet).clicked();
      });
    });
  cancel |= modal.should_close();
  decide_delete(delete, cancel)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::demo;

  fn playlist(owned: bool) -> Playlist {
    Playlist {
      uri: "spotify:playlist:p".into(),
      name: "Night Drive".into(),
      description: "slow".into(),
      owned,
    }
  }

  #[test]
  fn an_owned_playlist_offers_rename_description_and_delete_and_another_one_only_a_removal() {
    assert_eq!(
      items(true),
      [Item::Rename, Item::Describe, Item::Delete],
      "own"
    );
    assert_eq!(items(false), [Item::Leave], "followed or collaborative");
  }

  #[test]
  fn the_confirmation_says_delete_for_an_own_playlist_and_remove_for_another() {
    let (title, _, button) = delete_text(&playlist(true));
    assert_eq!((title.as_str(), button), ("Delete Night Drive?", "Delete"));
    let (title, _, button) = delete_text(&playlist(false));
    assert_eq!(
      (title.as_str(), button),
      ("Remove Night Drive from your library?", "Remove")
    );
  }

  #[test]
  fn only_the_red_button_deletes_and_a_cancel_in_the_same_frame_wins() {
    assert_eq!(decide_delete(false, false), Verdict::Open);
    assert_eq!(decide_delete(true, false), Verdict::Delete);
    assert_eq!(decide_delete(true, true), Verdict::Cancel);
    assert_eq!(decide_delete(false, true), Verdict::Cancel);
  }

  #[test]
  fn deleting_unfollows_it_on_the_engine_and_makes_the_window_forget_it() {
    assert_eq!(
      delete_commands("spotify:playlist:p"),
      vec![
        Command::act(Action::UnfollowPlaylist("spotify:playlist:p".into())),
        Command::Call(Call::ForgetPlaylist {
          uri: "spotify:playlist:p".into()
        }),
      ]
    );
  }

  fn frame(
    ctx: &Context,
    palette: &Palette,
    dialogs: &mut Dialogs,
    events: Vec<egui::Event>,
  ) -> Done {
    let input = egui::RawInput {
      screen_rect: Some(egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        vec2(800.0, 600.0),
      )),
      events,
      ..Default::default()
    };
    let mut done = Done::default();
    let mut output = ctx.run_ui(input, |ui| {
      let _ = ui;
      done = dialogs.show(ui.ctx(), palette);
    });
    output.textures_delta.clear();
    done
  }

  #[test]
  fn enter_does_not_confirm_a_delete_and_escape_closes_it() {
    let ctx = Context::default();
    style::install(&ctx);
    let palette = Palette::NEUTRAL;
    let mut dialogs = Dialogs::default();
    ask(&ctx, Ask::Delete(playlist(true)));
    frame(&ctx, &palette, &mut dialogs, vec![]);
    assert!(dialogs.is_open());
    let key = |key, pressed| egui::Event::Key {
      key,
      physical_key: Some(key),
      pressed,
      repeat: false,
      modifiers: egui::Modifiers::NONE,
    };
    let done = frame(
      &ctx,
      &palette,
      &mut dialogs,
      vec![key(egui::Key::Enter, true), key(egui::Key::Enter, false)],
    );
    assert!(dialogs.is_open(), "Enter leaves the question open");
    assert_eq!(done, Done::default());
    frame(
      &ctx,
      &palette,
      &mut dialogs,
      vec![key(egui::Key::Escape, true), key(egui::Key::Escape, false)],
    );
    assert!(!dialogs.is_open(), "Escape cancels");
  }

  #[test]
  fn a_card_knows_whether_the_user_owns_it_and_what_the_open_page_says_about_it() {
    let ctx = Context::default();
    let mut view = Snapshot::default();
    let mut library = demo::library();
    library.owned = vec!["spotify:playlist:pl0".into()];
    view.library = Arc::new(library);
    share(&ctx, &view);
    let card = |uri: &str, kind| Card {
      kind,
      uri: uri.into(),
      name: "N".into(),
      sub: String::new(),
      image_url: None,
      pinned: false,
    };
    let own = playlist_of(&ctx, &card("spotify:playlist:pl0", CardKind::Playlist)).unwrap();
    assert!(own.owned);
    let other = playlist_of(&ctx, &card("spotify:playlist:pl1", CardKind::Playlist)).unwrap();
    assert!(!other.owned);
    assert!(
      playlist_of(&ctx, &card("spotify:playlist:unknown", CardKind::Playlist)).is_none(),
      "not in the library"
    );
    assert!(playlist_of(&ctx, &card("spotify:album:a", CardKind::Album)).is_none());
    assert!(playlist_of(&ctx, &card("spotify:user:me:folder:f", CardKind::Folder)).is_none());
  }
}
