//! The icons of `design/mockup.html`, as its own path data (24 by 24 viewBox, 1.8 stroke,
//! round caps). Painted by `svg`; parsed once per icon.

use super::svg::{self, Parsed, Part};
use eframe::egui::{pos2, Color32, Painter, Pos2, Rect};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
  Play,
  Pause,
  Next,
  Previous,
  Shuffle,
  Repeat,
  Heart,
  HeartFilled,
  Device,
  Speaker,
  Mute,
  Lyrics,
  Visualizer,
  Expand,
  AddToQueue,
  Close,
  Back,
  Forward,
  Search,
  Pin,
  Folder,
  Up,
  Down,
  Plus,
  Minus,
  More,
  Gear,
  Help,
  Prompt,
  Clock,
  Users,
  Copy,
  Check,
  /// An arrow leaving a box (generated, see `share_paths`).
  Share,
}

const ALL: [Icon; 34] = [
  Icon::Play,
  Icon::Pause,
  Icon::Next,
  Icon::Previous,
  Icon::Shuffle,
  Icon::Repeat,
  Icon::Heart,
  Icon::HeartFilled,
  Icon::Device,
  Icon::Speaker,
  Icon::Mute,
  Icon::Lyrics,
  Icon::Visualizer,
  Icon::Expand,
  Icon::AddToQueue,
  Icon::Close,
  Icon::Back,
  Icon::Forward,
  Icon::Search,
  Icon::Pin,
  Icon::Folder,
  Icon::Up,
  Icon::Down,
  Icon::Plus,
  Icon::Minus,
  Icon::More,
  Icon::Gear,
  Icon::Help,
  Icon::Prompt,
  Icon::Clock,
  Icon::Users,
  Icon::Copy,
  Icon::Check,
  Icon::Share,
];

const LINE: Option<f32> = Some(1.8);

const fn line(d: &'static str) -> Part {
  Part {
    d,
    fill: false,
    stroke: LINE,
  }
}

const fn solid(d: &'static str) -> Part {
  Part {
    d,
    fill: true,
    stroke: LINE,
  }
}

/// A filled dot with no outline (the mock's `class="f"` with `stroke:none`).
const fn dot(d: &'static str) -> Part {
  Part {
    d,
    fill: true,
    stroke: None,
  }
}

const HEART: &str = "M12 20s-7.5-4.6-9-9.2C2 7.6 4 5 6.8 5c1.8 0 3.2 1 5.2 3 2-2 3.4-3 5.2-3C20 5 22 7.6 21 10.8 19.5 15.4 12 20 12 20z";

/// The gear's teeth, and the radii of its tips, its roots and its hole, in viewBox units.
const TEETH: usize = 8;
const TIP: f32 = 9.0;
const ROOT: f32 = 6.9;
const HOLE: f32 = 3.0;
/// Half the angle a tooth spans at its root and at its tip, in degrees.
const ROOT_HALF: f32 = 12.0;
const TIP_HALF: f32 = 7.0;

/// The gear's outline and its hole as path data: every point is the centre plus a radius at an
/// angle, so the hole and the ring of teeth share the one centre by construction.
fn gear_paths(centre: f32) -> (String, String) {
  let at = |radius: f32, degrees: f32| {
    let angle = degrees.to_radians();
    (centre + radius * angle.cos(), centre + radius * angle.sin())
  };
  let pitch = 360.0 / TEETH as f32;
  let mut points = Vec::new();
  for tooth in 0..TEETH {
    // Tooth 0 points straight up.
    let middle = tooth as f32 * pitch - 90.0;
    points.push(at(ROOT, middle - ROOT_HALF));
    points.push(at(TIP, middle - TIP_HALF));
    points.push(at(TIP, middle + TIP_HALF));
    points.push(at(ROOT, middle + ROOT_HALF));
    // The root between two teeth follows its circle rather than a chord.
    points.push(at(ROOT, middle + pitch / 2.0));
  }
  let mut outline = String::new();
  for (n, (x, y)) in points.iter().enumerate() {
    outline.push_str(&format!("{}{x:.3} {y:.3}", if n == 0 { "M" } else { "L" }));
  }
  outline.push('z');
  let hole = format!(
    "M{:.3} {centre:.3}a{HOLE} {HOLE} 0 1 1 {:.3} 0 {HOLE} {HOLE} 0 0 1 {:.3} 0z",
    centre + HOLE,
    -2.0 * HOLE,
    2.0 * HOLE
  );
  (outline, hole)
}

/// Half the side of the share icon's box, in viewBox units.
const SHARE_HALF: f32 = 8.0;

/// The share icon: a box open at its top right and an arrow leaving through the gap. Every point
/// is the centre plus an offset, so the icon's bounds are centred on `centre` by construction.
fn share_paths(centre: f32) -> (String, String) {
  let (lo, hi) = (centre - SHARE_HALF, centre + SHARE_HALF);
  let box_path = format!(
    "M{:.3} {lo:.3}L{lo:.3} {lo:.3}L{lo:.3} {hi:.3}L{hi:.3} {hi:.3}L{hi:.3} {:.3}",
    centre - 1.0,
    centre + 1.0
  );
  let arrow = format!(
    "M{:.3} {lo:.3}L{hi:.3} {lo:.3}L{hi:.3} {:.3}M{hi:.3} {lo:.3}L{:.3} {:.3}",
    centre + 2.0,
    centre - 2.0,
    centre,
    centre
  );
  (box_path, arrow)
}

/// The dots' radius and the distance between two neighbouring centres, in viewBox units.
const DOT_RADIUS: f32 = 1.5;
const DOT_PITCH: f32 = 6.5;
/// A dot is a polygon of this many points: smooth at 20 px, and exact about its centre.
const DOT_POINTS: usize = 48;

/// The three dots of "More options": equal circles, equal gaps, the middle one on the viewBox's
/// centre. Every point is a centre plus a radius at an angle, so the spacing is exact by
/// construction instead of depending on how an arc path is flattened.
fn more_paths(centre: f32) -> [String; 3] {
  [-1.0f32, 0.0, 1.0].map(|n| {
    let x = centre + n * DOT_PITCH;
    let mut path = String::new();
    for k in 0..DOT_POINTS {
      let angle = std::f32::consts::TAU * k as f32 / DOT_POINTS as f32;
      path.push_str(&format!(
        "{}{:.4} {:.4}",
        if k == 0 { "M" } else { "L" },
        x + DOT_RADIUS * angle.cos(),
        centre + DOT_RADIUS * angle.sin()
      ));
    }
    path.push('z');
    path
  })
}

/// The three dot centres of "More options" inside `rect`, on the pixel grid of `ppp` pixels per
/// point: the middle one on the centre, the others a whole number of pixels either side.
fn more_dots(rect: Rect, ppp: f32) -> [Pos2; 3] {
  let snap = |v: f32| (v * ppp).round() / ppp;
  let pitch = snap(DOT_PITCH * rect.width() / 24.0).max(1.0 / ppp);
  let centre = pos2(snap(rect.center().x), snap(rect.center().y));
  [-1.0f32, 0.0, 1.0].map(|n| pos2(centre.x + n * pitch, centre.y))
}

fn more() -> &'static [String; 3] {
  static MORE: OnceLock<[String; 3]> = OnceLock::new();
  MORE.get_or_init(|| more_paths(12.0))
}

fn share() -> &'static (String, String) {
  static SHARE: OnceLock<(String, String)> = OnceLock::new();
  SHARE.get_or_init(|| share_paths(12.0))
}

fn gear() -> &'static (String, String) {
  static GEAR: OnceLock<(String, String)> = OnceLock::new();
  GEAR.get_or_init(|| gear_paths(12.0))
}

impl Icon {
  fn parts(self) -> Vec<Part> {
    match self {
      Icon::Play => vec![solid(
        "M7.5 5.2v13.6a.6.6 0 0 0 .9.5l11-6.8a.6.6 0 0 0 0-1l-11-6.8a.6.6 0 0 0-.9.5z",
      )],
      Icon::Pause => vec![Part {
        d: "M8 5.5v13M16 5.5v13",
        fill: false,
        stroke: Some(3.4),
      }],
      Icon::Next => vec![solid("M6 6v12l9.5-6z"), line("M18.5 5.5v13")],
      Icon::Previous => vec![solid("M18 6v12l-9.5-6z"), line("M5.5 5.5v13")],
      Icon::Shuffle => vec![line(
        "M3 7h3.2c5 0 5.6 10 11 10H21M3 17h3.2c1.6 0 2.8-.7 3.8-1.8M13.4 8.6C14.4 7.5 15.6 7 17 7h4M18.5 4.5 21 7l-2.5 2.5M18.5 14.5 21 17l-2.5 2.5",
      )],
      Icon::Repeat => vec![line(
        "M4 11V9.5A2.5 2.5 0 0 1 6.5 7H20M17 4l3 3-3 3M20 13v1.5a2.5 2.5 0 0 1-2.5 2.5H4M7 20l-3-3 3-3",
      )],
      Icon::Heart => vec![line(HEART)],
      Icon::HeartFilled => vec![solid(HEART)],
      // The cabinet speaker: a body, a tweeter dot and a woofer ring with a centre dot.
      Icon::Device => vec![
        line("M8.5 3h7A2.5 2.5 0 0 1 18 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 6 18.5v-13A2.5 2.5 0 0 1 8.5 3z"),
        dot("M13 7.2a1 1 0 1 1-2 0 1 1 0 0 1 2 0z"),
        line("M15.2 14.2a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 0 1 6.4 0z"),
        dot("M12.8 14.2a.8.8 0 1 1-1.6 0 .8.8 0 0 1 1.6 0z"),
      ],
      Icon::Speaker => vec![
        line("M4 9.5v5h3.5L12 18V6L7.5 9.5z"),
        line("M15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11"),
      ],
      Icon::Mute => vec![line("M4 9.5v5h3.5L12 18V6L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5")],
      Icon::Lyrics => vec![line("M5 7h14M5 12h14M5 17h8")],
      Icon::Visualizer => vec![line("M6 18V10M10 18V5M14 18V8M18 18V12")],
      Icon::Expand => vec![line("M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5")],
      Icon::AddToQueue => vec![line("M4 6h11M4 11h11M4 16h6M17 13v7M13.5 16.5h7")],
      Icon::Close => vec![line("M6 6l12 12M18 6L6 18")],
      Icon::Back => vec![line("M15 5l-7 7 7 7")],
      Icon::Forward => vec![line("M9 5l7 7-7 7")],
      Icon::Search => vec![line("M17.5 11a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0zM16 16l5 5")],
      Icon::Pin => vec![line("M9 4h6l-1 5.5 3 3H7l3-3zM12 12.5V20")],
      Icon::Folder => vec![line("M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z")],
      Icon::Up => vec![line("M6 14l6-6 6 6")],
      Icon::Down => vec![line("M6 10l6 6 6-6")],
      Icon::Check => vec![line("M5 12.5l4.5 4.5L19 7")],
      Icon::Plus => vec![line("M12 5v14M5 12h14")],
      Icon::Minus => vec![line("M5 12h14")],
      // The gear is built round the viewBox's centre (see `gear_paths`): the mock's own path is
      // not symmetric, which put its hole off centre. `help` and `cmd` (the prompt) are the mock's.
      Icon::Gear => vec![line(gear().0.as_str()), line(gear().1.as_str())],
      Icon::Help => vec![
        line("M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z"),
        line("M9.6 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1.1.9-1.1 1.7M12 17v.01"),
      ],
      Icon::Prompt => vec![line("M7 8l4 4-4 4M13 16h4")],
      // The mock's `clock` (its circle written as an arc path).
      Icon::Clock => vec![
        line("M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0z"),
        line("M12 7.5V12l3 2"),
      ],
      // The mock's `users` (its circle written as an arc path) and `copy` (its rect as a path).
      Icon::Users => vec![
        line("M12.2 9a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 0 1 6.4 0z"),
        line("M3.5 19a5.5 5.5 0 0 1 11 0M16 6.3a3.2 3.2 0 0 1 0 5.8M18 14.5a5.5 5.5 0 0 1 3 4.5"),
      ],
      Icon::Copy => vec![
        line("M10.5 8h7A2.5 2.5 0 0 1 20 10.5v7a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 8 17.5v-7A2.5 2.5 0 0 1 10.5 8z"),
        line("M16 8V6.5A2.5 2.5 0 0 0 13.5 4h-7A2.5 2.5 0 0 0 4 6.5v7A2.5 2.5 0 0 0 6.5 16H8"),
      ],
      Icon::Share => vec![line(share().0.as_str()), line(share().1.as_str())],
      // Generated like the gear (see `more_paths`): the mock's three arc paths were meant to be
      // evenly spaced but were not drawn so.
      Icon::More => more().iter().map(|d| dot(d.as_str())).collect(),
    }
  }

  fn parsed(self) -> &'static [Parsed] {
    static CACHE: OnceLock<Vec<Vec<Parsed>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
      ALL
        .iter()
        .map(|icon| icon.parts().iter().map(svg::prepare).collect())
        .collect()
    });
    let index = ALL.iter().position(|icon| *icon == self).unwrap_or(0);
    &cache[index]
  }

  /// Paints the icon into the square `rect` (the mock sets its size by CSS, e.g. 20 px).
  pub fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
    if self == Icon::More {
      // Dots on a pixel grid: their gaps stay equal on screen (a path would land 5 and 6 pixels
      // apart at a fractional position).
      let r = DOT_RADIUS * rect.width() / 24.0;
      for centre in more_dots(rect, painter.ctx().pixels_per_point()) {
        painter.circle_filled(centre, r, color);
      }
      return;
    }
    for part in self.parsed() {
      svg::paint(painter, rect, part, color);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_filled_icons_have_triangles() {
    for icon in [Icon::Play, Icon::HeartFilled, Icon::Next] {
      assert!(
        icon
          .parsed()
          .iter()
          .any(|part| part.triangles.iter().any(|t| !t.is_empty())),
        "{icon:?}"
      );
    }
  }

  fn centre_of(part: &Parsed) -> (f32, f32) {
    let points: Vec<_> = part.subs.iter().flat_map(|sub| sub.points.iter()).collect();
    let (min_x, max_x) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
      (lo.min(p.x), hi.max(p.x))
    });
    let (min_y, max_y) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
      (lo.min(p.y), hi.max(p.y))
    });
    ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
  }

  #[test]
  fn the_gears_hole_and_teeth_share_the_viewboxs_centre() {
    let parsed = Icon::Gear.parsed();
    assert_eq!(parsed.len(), 2);
    for part in parsed {
      let (x, y) = centre_of(part);
      // 0.02 of 24 units is under 0.02 px at the 20 px the strip paints it.
      assert!(
        (x - 12.0).abs() < 0.02 && (y - 12.0).abs() < 0.02,
        "{x} {y}"
      );
    }
  }

  #[test]
  fn the_share_icons_box_and_arrow_are_centred_together_on_the_viewbox() {
    let parsed = Icon::Share.parsed();
    assert_eq!(parsed.len(), 2);
    let points: Vec<_> = parsed
      .iter()
      .flat_map(|part| part.subs.iter().flat_map(|sub| sub.points.iter()))
      .collect();
    let range = |f: fn(&&eframe::egui::Pos2) -> f32| {
      let lo = points.iter().map(f).fold(f32::MAX, f32::min);
      let hi = points.iter().map(f).fold(f32::MIN, f32::max);
      (lo + hi) / 2.0
    };
    assert!((range(|p| p.x) - 12.0).abs() < 0.02);
    assert!((range(|p| p.y) - 12.0).abs() < 0.02);
  }

  #[test]
  fn the_painted_dots_are_a_whole_number_of_pixels_apart_wherever_the_icon_sits() {
    for ppp in [1.0f32, 1.25, 2.0] {
      for offset in [0.0f32, 0.3, 0.5, 0.77] {
        let rect = Rect::from_min_size(
          pos2(100.0 + offset, 40.0 + offset),
          eframe::egui::vec2(20.0, 20.0),
        );
        let [a, b, c] = more_dots(rect, ppp);
        let gaps = ((b.x - a.x) * ppp, (c.x - b.x) * ppp);
        assert!((gaps.0 - gaps.1).abs() < 1e-3, "{gaps:?} at {ppp}");
        assert!((gaps.0 - gaps.0.round()).abs() < 1e-3, "{gaps:?} at {ppp}");
        assert!(a.y == b.y && b.y == c.y);
      }
    }
  }

  #[test]
  fn the_three_dots_are_equal_equally_spaced_and_centred_on_the_viewbox() {
    let parsed = Icon::More.parsed();
    assert_eq!(parsed.len(), 3);
    let centres: Vec<(f32, f32)> = parsed.iter().map(centre_of).collect();
    for (x, y) in &centres {
      assert!((y - 12.0).abs() < 0.01, "{y}");
      let _ = x;
    }
    let first_gap = centres[1].0 - centres[0].0;
    let second_gap = centres[2].0 - centres[1].0;
    assert!(
      (first_gap - second_gap).abs() < 0.01,
      "{first_gap} {second_gap}"
    );
    assert!(
      (centres[1].0 - 12.0).abs() < 0.01,
      "the middle dot is on the centre"
    );
    let widths: Vec<f32> = parsed
      .iter()
      .map(|part| {
        let xs: Vec<f32> = part
          .subs
          .iter()
          .flat_map(|s| s.points.iter().map(|p| p.x))
          .collect();
        xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
      })
      .collect();
    assert!(
      widths.iter().all(|w| (w - widths[0]).abs() < 0.01),
      "{widths:?}"
    );
  }

  #[test]
  fn the_gears_geometry_moves_as_one_with_its_centre() {
    let (outline, hole) = gear_paths(10.0);
    let (outline_at_12, _) = gear_paths(12.0);
    assert_ne!(outline, outline_at_12);
    let parts = [
      svg::prepare(&Part {
        d: Box::leak(outline.into_boxed_str()),
        fill: false,
        stroke: LINE,
      }),
      svg::prepare(&Part {
        d: Box::leak(hole.into_boxed_str()),
        fill: false,
        stroke: LINE,
      }),
    ];
    for part in &parts {
      let (x, y) = centre_of(part);
      assert!(
        (x - 10.0).abs() < 0.02 && (y - 10.0).abs() < 0.02,
        "{x} {y}"
      );
    }
  }

  #[test]
  fn every_icon_parses_into_shapes_inside_its_viewbox() {
    for icon in ALL {
      let parsed = icon.parsed();
      assert!(!parsed.is_empty(), "{icon:?}");
      for part in parsed {
        assert!(!part.subs.is_empty(), "{icon:?} has no path");
        for sub in &part.subs {
          for p in &sub.points {
            assert!(
              (-0.5..=24.5).contains(&p.x) && (-0.5..=24.5).contains(&p.y),
              "{icon:?} leaves the viewBox at {p:?}"
            );
          }
        }
      }
    }
  }
}
