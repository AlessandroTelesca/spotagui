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
          let (app, _) = decide(
            mode,
            has_opened.then_some(o),
            has_context.then_some(c),
            has_track.then_some(t),
          );
          let line = status_line(mode, &facts);
          let expected = if mode == Colouring::Off {
            "Using: neutral dark"
          } else if app == o {
            "Using: opened playlist “Road Trip”"
          } else if app == c {
            "Using: playing album “Blue Hour”"
          } else if app == t {
            "Using: track “Slow Dancing”"
          } else {
            "Using: neutral dark (no cover to take colours from)"
          };
          assert!(
            line.starts_with(expected),
            "{mode:?} {facts:?}: {line} (wanted {expected})"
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
    "Using: opened playlist “Road Trip”"
  );
  assert_eq!(
    first(facts(None, Some(CONTEXT), Some(TRACK))),
    "Using: playing album “Blue Hour”"
  );
  assert_eq!(
    first(facts(None, None, Some(TRACK))),
    "Using: track “Slow Dancing” (no playlist open or playing)"
  );
  assert_eq!(
    first(Facts::default()),
    "Using: neutral dark (no cover to take colours from)"
  );
}

#[test]
fn the_track_lines_carry_the_mocks_suffix_for_their_mode() {
  let facts = Facts {
    track: Some(TRACK),
    ..Facts::default()
  };
  assert_eq!(
    status_line(Colouring::PlaylistFirst, &facts),
    "Using: track “Slow Dancing” (no playlist open or playing)"
  );
  assert_eq!(
    status_line(Colouring::PlaylistAndTrack, &facts),
    "Using: track “Slow Dancing”, pages use their own playlist"
  );
  assert_eq!(
    status_line(Colouring::Track, &facts),
    "Using: track “Slow Dancing”"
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
    "Using: playing playlist"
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
