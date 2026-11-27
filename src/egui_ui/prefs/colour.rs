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

/// The line under the dropdown.
pub fn status_line(mode: Colouring, facts: &Facts) -> String {
  let (app, page) = choose(
    mode,
    facts.opened.is_some(),
    facts.context.is_some(),
    facts.track.is_some(),
  );
  let named = |source: Source| match source {
    Source::Opened => facts.opened,
    Source::Context => facts.context,
    Source::Track => facts.track,
    Source::Neutral => None,
  };
  let line = match (app, named(app)) {
    (Source::Neutral, _) if mode == Colouring::Off => "Off: neutral dark theme".to_owned(),
    (Source::Neutral, _) | (_, None) => {
      "No cover to take colours from: neutral dark theme".to_owned()
    }
    (Source::Opened, Some(n)) => format!("Colours from the opened {}{}", n.kind, suffix(n.name)),
    (Source::Context, Some(n)) => format!("Colours from the playing {}{}", n.kind, suffix(n.name)),
    (Source::Track, Some(n)) => format!("Colours from the current track{}", suffix(n.name)),
  };
  match page.and_then(named) {
    Some(n) => format!("{line}. The opened {} page keeps its own colours.", n.kind),
    None => line,
  }
}

fn suffix(name: &str) -> String {
  if name.is_empty() {
    String::new()
  } else {
    format!(": {name}")
  }
}

#[cfg(test)]
#[path = "colour_tests.rs"]
mod tests;
