use super::*;
use crate::egui_ui::style::Palette;
use crate::egui_ui::theme::decide;
use eframe::egui::Color32;

fn marker(r: u8) -> Palette {
  Palette {
    accent: Color32::from_rgb(r, 0, 0),
    ..Palette::NEUTRAL
  }
}

const OPENED: Named = Named {
  kind: "playlist",
  name: "Road Trip",
};
const CONTEXT: Named = Named {
  kind: "album",
  name: "Blue Hour",
};
const TRACK: Named = Named {
  kind: "track",
  name: "Slow Dancing",
};

#[test]
fn the_status_line_names_the_source_the_theme_decides_for_every_mode_and_combination() {
  let (o, c, t) = (marker(1), marker(2), marker(3));
  for mode in MODES.map(|(mode, ..)| mode) {
    for has_opened in [false, true] {
      for has_context in [false, true] {
        for has_track in [false, true] {
          let facts = Facts {
            opened: has_opened.then_some(OPENED),
            context: has_context.then_some(CONTEXT),
            track: has_track.then_some(TRACK),
          };
          let (app, page) = decide(
            mode,
            has_opened.then_some(o),
            has_context.then_some(c),
            has_track.then_some(t),
          );
          let line = status_line(mode, &facts);
          let expected = if mode == Colouring::Off {
            "Off: neutral dark theme"
          } else if app == o {
            "Colours from the opened playlist: Road Trip"
          } else if app == c {
            "Colours from the playing album: Blue Hour"
          } else if app == t {
            "Colours from the current track: Slow Dancing"
          } else {
            "No cover to take colours from: neutral dark theme"
          };
          assert!(
            line.starts_with(expected),
            "{mode:?} {facts:?}: {line} (wanted {expected})"
          );
          assert_eq!(
            line.contains("keeps its own colours"),
            page.is_some(),
            "{mode:?} {facts:?}: {line}"
          );
        }
      }
    }
  }
}

#[test]
fn playlist_first_reads_the_opened_page_then_the_playing_playlist_then_the_track() {
  let facts = |o, c, t| Facts {
    opened: o,
    context: c,
    track: t,
  };
  let first = |f| status_line(Colouring::PlaylistFirst, &f);
  assert_eq!(
    first(facts(Some(OPENED), Some(CONTEXT), Some(TRACK))),
    "Colours from the opened playlist: Road Trip"
  );
  assert_eq!(
    first(facts(None, Some(CONTEXT), Some(TRACK))),
    "Colours from the playing album: Blue Hour"
  );
  assert_eq!(
    first(facts(None, None, Some(TRACK))),
    "Colours from the current track: Slow Dancing"
  );
  assert_eq!(
    first(Facts::default()),
    "No cover to take colours from: neutral dark theme"
  );
}

#[test]
fn a_source_without_a_known_name_is_described_without_one() {
  let facts = Facts {
    context: Some(Named {
      kind: "playlist",
      name: "",
    }),
    ..Facts::default()
  };
  assert_eq!(
    status_line(Colouring::PlaylistFirst, &facts),
    "Colours from the playing playlist"
  );
}

#[test]
fn the_dropdown_lists_the_four_modes_in_the_mocks_order() {
  let names: Vec<_> = MODES.iter().map(|(_, name, _)| *name).collect();
  assert_eq!(
    names,
    ["Playlist + Track", "Playlist first", "Track", "Off"]
  );
  assert_eq!(mode_name(Colouring::PlaylistFirst), "Playlist first");
}
