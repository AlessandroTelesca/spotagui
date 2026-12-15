//! The Library tab's music-folder rows: the folder the Local files list is made from (a typed
//! path), what the scan says about it, and "Rescan".
//!
//! The folder is the engine's `behavior.local_music_path`, shared with the terminal app, so the
//! window writes it through `Action::SetSetting` like every engine row and never keeps a copy: the
//! field shows what the runtime published (`Snapshot.local.folder`) until the user types. A path
//! has no folder picker (no dependency for one); the field takes the full path, and a leading `~`
//! is expanded here because the engine uses the text as saved.

use super::{Out, State};
use crate::core::action::{Action, SettingInput};
use crate::egui_ui::link::{Command, Load};
use crate::egui_ui::model::{LocalState, LocalStatus, Snapshot, LOCAL_FOLDER};
use crate::egui_ui::style::Palette;
use crate::egui_ui::widgets::prefs::{self, Note, Pill, Tone};
use eframe::egui::Ui;
use std::path::Path;

/// The widest the folder row's field gets.
const COLUMN: f32 = 640.0;

/// What the typed path is, between frames.
#[derive(Default)]
pub struct Folder {
  /// The text typed, once the user changed it; none shows the saved folder.
  edit: Option<String>,
  /// The field had the focus when it was last drawn: Escape then only leaves the field.
  focused: bool,
}

impl Folder {
  /// The path field is being edited, so Escape must only leave the field.
  pub fn editing(&self) -> bool {
    self.focused
  }

  /// A field holding `text` that the user typed (the tests' stand-in for typing).
  #[cfg(test)]
  pub fn typed(text: &str) -> Folder {
    Folder {
      edit: Some(text.to_owned()),
      focused: false,
    }
  }

  /// What the field shows: the typed text, else the folder the engine holds.
  fn shown(&self, status: &LocalStatus) -> String {
    self.edit.clone().unwrap_or_else(|| status.folder.clone())
  }
}

/// What the scan says about the folder, as the row's note.
pub fn note(status: &LocalStatus) -> Note {
  let tone = match status.state {
    LocalState::Ready => Tone::Good,
    LocalState::Missing | LocalState::Empty => Tone::Bad,
    LocalState::NoFolder | LocalState::Scanning { .. } => Tone::Quiet,
  };
  Note::new(status.line(), tone)
}

/// The command that sets the music folder to what was typed: the text trimmed, `~` expanded with
/// `home`. Blank sends nothing: a cleared setting would not stay cleared (the engine falls back to
/// the system's music folder at the next start).
pub fn save_command(text: &str, home: Option<&Path>) -> Option<Command> {
  let text = text.trim();
  if text.is_empty() {
    return None;
  }
  let path = crate::infra::local::expand_home(text, home);
  Some(Command::act(Action::SetSetting {
    id: LOCAL_FOLDER.to_owned(),
    value: SettingInput::Text(path.to_string_lossy().into_owned()),
  }))
}

/// Whether Save has something to save: a typed path that is not the folder already held.
fn save_enabled(typed: &str, status: &LocalStatus) -> bool {
  let typed = typed.trim();
  !typed.is_empty() && typed != status.folder
}

/// The rows: the folder and what the scan found, the typed path with Save, and Rescan.
pub fn rows(ui: &mut Ui, view: &Snapshot, state: &mut State, palette: &Palette, out: &mut Out) {
  let status = &*view.local;
  prefs::row(
    ui,
    palette,
    "Music folder",
    "The Local files list in the Library holds every song in this folder and in the folders \
     below it. Type the full path.",
    &[note(status)],
    0.0,
    |_| {},
  );
  let width = (ui.available_width().min(COLUMN) - 110.0).max(200.0);
  let mut text = state.folder.shown(status);
  let mut changed = false;
  let mut submit = false;
  prefs::row(ui, palette, "Folder path", "", &[], width, |ui| {
    // Right to left: Save, then the field takes the rest.
    let ready = save_enabled(&text, status);
    if prefs::pill_button(ui, palette, "Save", ready, Pill::Primary).clicked() {
      submit = ready;
    }
    let room = ui.available_width();
    let response = prefs::field(
      ui,
      palette,
      &mut text,
      "/path/to/your/music",
      false,
      true,
      room,
    );
    changed = response.changed();
    state.folder.focused = response.has_focus();
    // Enter in the field saves, as Save does.
    if response.lost_focus() && ui.input(|input| input.key_pressed(eframe::egui::Key::Enter)) {
      submit = ready;
    }
  });
  if changed {
    state.folder.edit = Some(text.clone());
  }
  if submit {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    out.commands.extend(save_command(&text, home.as_deref()));
    state.folder.edit = None;
  }
  let scanning = status.is_scanning();
  let width = prefs::pill_width(ui, "Rescan");
  prefs::row(
    ui,
    palette,
    "Rescan the folder",
    "Read it again after adding or removing songs.",
    &[],
    width,
    |ui| {
      if prefs::pill_button(ui, palette, "Rescan", !scanning, Pill::Quiet).clicked() {
        out.commands.push(Command::Load(Load::LocalFiles));
      }
    },
  );
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::path::PathBuf;

  fn status(state: LocalState, folder: &str, songs: usize) -> LocalStatus {
    LocalStatus {
      folder: folder.to_owned(),
      state,
      songs,
    }
  }

  #[test]
  fn the_note_says_what_the_scan_found_in_the_tone_it_deserves() {
    let ready = note(&status(LocalState::Ready, "/m", 1204));
    assert_eq!(
      (ready.text.as_str(), ready.tone),
      ("1204 songs", Tone::Good)
    );
    let one = note(&status(LocalState::Ready, "/m", 1));
    assert_eq!(one.text, "1 song");
    let scanning = note(&status(LocalState::Scanning { done: 0, total: 0 }, "/m", 0));
    assert_eq!(
      (scanning.text.as_str(), scanning.tone),
      ("Scanning…", Tone::Quiet)
    );
    let reading = note(&status(
      LocalState::Scanning {
        done: 64,
        total: 900,
      },
      "/m",
      0,
    ));
    assert_eq!(reading.text, "Reading 64 of 900 songs…");
    let missing = note(&status(LocalState::Missing, "/m", 0));
    assert_eq!(
      (missing.text.as_str(), missing.tone),
      ("Folder not found", Tone::Bad)
    );
    let empty = note(&status(LocalState::Empty, "/m", 0));
    assert_eq!(
      (empty.text.as_str(), empty.tone),
      ("No songs found", Tone::Bad)
    );
    assert_eq!(
      note(&status(LocalState::NoFolder, "", 0)).text,
      "No music folder set"
    );
  }

  #[test]
  fn saving_sets_the_engines_music_folder_with_the_tilde_expanded_and_blank_sends_nothing() {
    let home = PathBuf::from("/home/someone");
    assert_eq!(
      save_command("  ~/Music ", Some(&home)),
      Some(Command::act(Action::SetSetting {
        id: "behavior.local_music_path".into(),
        value: SettingInput::Text("/home/someone/Music".into()),
      }))
    );
    assert_eq!(
      save_command("/data/Music/", None),
      Some(Command::act(Action::SetSetting {
        id: "behavior.local_music_path".into(),
        value: SettingInput::Text("/data/Music/".into()),
      }))
    );
    assert_eq!(save_command("   ", Some(&home)), None);
  }

  #[test]
  fn save_waits_for_a_path_that_differs_from_the_held_folder() {
    let held = status(LocalState::Ready, "/m", 3);
    assert!(!save_enabled("/m", &held));
    assert!(!save_enabled("  ", &held));
    assert!(save_enabled("/other", &held));
  }
}
