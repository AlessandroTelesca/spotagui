//! The colouring row of Preferences: the four modes with the mock's words, and the status line
//! under the dropdown that says where the colours come from right now. The line is derived from
//! `theme::choose`, the very rule `theme::decide` colours the window with.

use crate::egui_ui::settings::Colouring;
use crate::egui_ui::theme::{choose, Source};

/// The dropdown's entries, in the mock's order (`MODES`): the mode, its name and its sentence.
pub const MODES: [(Colouring, &str, &str); 4] = [
  (
    Colouring::PlaylistAndTrack,
    "Playlist + Track",
    "Pages take their playlist\u{2019}s colours, the player keeps the track\u{2019}s.",
  ),
  (
    Colouring::PlaylistFirst,
    "Playlist first",
    "The opened playlist colours the whole window, else the playing playlist, else the track.",
  ),
  (
    Colouring::Track,
    "Track",
    "The playing track colours the whole window.",
  ),
  (Colouring::Off, "Off", "Neutral dark, no cover colours."),
];

/// The name of a mode as the dropdown shows it.
pub fn mode_name(mode: Colouring) -> &'static str {
  MODES
    .iter()
    .find(|(m, ..)| *m == mode)
    .map_or("", |(_, name, _)| name)
}

/// A source that has a cover: what it is (`playlist`, `album`, `track`) and what it is called
/// (empty when the engine knows no name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
  pub kind: &'a str,
  pub name: &'a str,
}

/// Which of the three sources have a cover right now, the same facts the theme decides on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts<'a> {
  pub opened: Option<Named<'a>>,
  pub context: Option<Named<'a>>,
  pub track: Option<Named<'a>>,
}

/// The line under the dropdown, in the words of the mock's `colStatus()`.
pub fn status_line(mode: Colouring, facts: &Facts) -> String {
  if mode == Colouring::Off {
    return "Using: neutral dark".to_owned();
  }
  let (app, _) = choose(
    mode,
    facts.opened.is_some(),
    facts.context.is_some(),
    facts.track.is_some(),
  );
  let source = match app {
    Source::Opened => facts.opened,
    Source::Context => facts.context,
    Source::Track => facts.track,
    Source::Neutral | Source::Lyrics => None,
  };
  let Some(n) = source else {
    return "Using: neutral dark (no cover to take colours from)".to_owned();
  };
  match app {
    Source::Opened => format!("Using: opened {}{}", n.kind, quoted(n.name)),
    Source::Context => format!("Using: playing {}{}", n.kind, quoted(n.name)),
    _ => {
      let track = format!("Using: track{}", quoted(n.name));
      match mode {
        Colouring::PlaylistFirst => format!("{track} (no playlist open or playing)"),
        Colouring::PlaylistAndTrack => format!("{track}, pages use their own playlist"),
        _ => track,
      }
    }
  }
}

/// ` \u{201c}name\u{201d}`, or nothing when the engine knows no name.
fn quoted(name: &str) -> String {
  if name.is_empty() {
    String::new()
  } else {
    format!(" \u{201c}{name}\u{201d}")
  }
}

#[cfg(test)]
#[path = "colour_tests.rs"]
mod tests;
