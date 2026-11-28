//! The glow style's light: eight soft sprites on the page's edges and corners, each tinted by
//! the three bands (bass, mids, highs) and scaled by how much of them reaches that spot as the
//! tints go round (the mock's `drawGlow`, the user's quickshell `GlowPoint`s). No shader: one
//! pre-made radial falloff texture, generated here once, drawn as eight tinted quads in one
//! mesh. The mock paints the same gradient with canvas `createRadialGradient` and blurs it; a
//! smooth radial falloff stretched by the GPU is that already.

use crate::egui_ui::viz::{approach, POINT_TAU};
use eframe::egui::epaint::Vertex;
use eframe::egui::{pos2, Color32, ColorImage, Mesh, Painter, Rect, Shape, TextureId};

/// The sprite's side in texels.
pub const SPRITE_EDGE: usize = 256;
/// The mock's `GLOW_GAIN`: 1 is the quickshell's own opacity.
const GAIN: f32 = 1.2;
/// The sprite's falloff: alpha at 0, 25%, 50%, 75% and 100% of the radius (the mock's stops).
const FALLOFF: [(f32, f32); 5] = [
  (0.0, 0.6),
  (0.25, 0.512),
  (0.5, 0.3),
  (0.75, 0.0878),
  (1.0, 0.0),
];

/// The eight points: where on the page (0 to 1 each way) and the angle at which the tints are
/// over it (`GP`).
const POINTS: [(f32, f32, f32); 8] = [
  (0.0, 0.0, 225.0),
  (0.5, 0.0, 270.0),
  (1.0, 0.0, 315.0),
  (1.0, 0.5, 0.0),
  (1.0, 1.0, 45.0),
  (0.5, 1.0, 90.0),
  (0.0, 1.0, 135.0),
  (0.0, 0.5, 180.0),
];

/// The falloff's alpha at `at` (0 centre, 1 rim), straight from the stops.
pub fn falloff(at: f32) -> f32 {
  let at = at.clamp(0.0, 1.0);
  for pair in FALLOFF.windows(2) {
    let ((a, fa), (b, fb)) = (pair[0], pair[1]);
    if at <= b {
      return fa + (fb - fa) * (at - a) / (b - a);
    }
  }
  0.0
}

/// The sprite: white, with the falloff as its alpha, premultiplied. Nothing outside the rim.
pub fn sprite_image() -> ColorImage {
  let n = SPRITE_EDGE;
  let mut pixels = Vec::with_capacity(n * n);
  for y in 0..n {
    for x in 0..n {
      let (dx, dy) = (
        (x as f32 + 0.5) / n as f32 * 2.0 - 1.0,
        (y as f32 + 0.5) / n as f32 * 2.0 - 1.0,
      );
      let alpha = falloff((dx * dx + dy * dy).sqrt());
      pixels.push(Color32::from_white_alpha((alpha * 255.0 + 0.5) as u8));
    }
  }
  ColorImage::new([n, n], pixels)
}

/// How much light point `angle` gets at the tints' angle `phi`, per band: the mock's `bw`, times
/// the band's level (the mids and highs counted 3.5 times as much, as they are quieter), and
/// from that the point's intensity and the weight of each band's tint.
pub fn target(angle: f32, phi: f32, bands: &[f32; 3]) -> (f32, [f32; 3]) {
  let reach = |v: f32| 0.3 + 0.7 * (((v - angle).to_radians().cos() + 1.0) / 2.0).powf(1.5);
  let level = bands.map(|b| b.clamp(0.0, 1.0) * 1.5);
  let w = [
    reach(phi) * level[0],
    reach(phi + 120.0) * level[1] * 3.5,
    reach(phi + 240.0) * level[2] * 3.5,
  ];
  let total = (w[0] + w[1] + w[2]).max(0.001);
  let sum = w[0] + w[1] + w[2];
  let weights = if sum > 0.0 {
    [w[0] / sum, w[1] / sum, w[2] / sum]
  } else {
    [1.0 / 3.0; 3]
  };
  (total.min(1.0).powf(0.1), weights)
}

/// What each point shows now: its intensity and the weights of the three tints, both eased.
#[derive(Debug, Clone, PartialEq)]
pub struct Points {
  state: [(f32, [f32; 3]); 8],
}

impl Default for Points {
  fn default() -> Self {
    Points {
      state: [(0.5, [1.0 / 3.0; 3]); 8],
    }
  }
}

impl Points {
  /// One frame with the calm easing (the Smooth style).
  pub fn step(&mut self, bands: &[f32; 3], phi: f32, dt: f32, smoothing: f32) {
    self.step_with(bands, phi, dt, smoothing, POINT_TAU);
  }

  /// One frame with `base_tau` as the easing time constant before the smoothing setting scales it.
  pub fn step_with(&mut self, bands: &[f32; 3], phi: f32, dt: f32, smoothing: f32, base_tau: f32) {
    let tau = base_tau * smoothing.max(0.0);
    for ((_, _, angle), (intensity, weights)) in POINTS.iter().zip(&mut self.state) {
      let (want, want_weights) = target(*angle, phi, bands);
      *intensity = approach(*intensity, want, dt, tau);
      for (w, to) in weights.iter_mut().zip(want_weights) {
        *w = approach(*w, to, dt, tau);
      }
    }
  }
}

impl Points {
  /// The weights of the three tints at point `index` (a test's window onto the easing).
  #[cfg(test)]
  pub(crate) fn weights_of(&self, index: usize) -> [f32; 3] {
    self.state[index].1
  }
}

/// The bands, and the angle of the tints, the Static style rests at: a calm level, none of the
/// three tints missing, the tints a little round from where the page starts.
const STATIC_BANDS: [f32; 3] = [0.25, 0.12, 0.09];
const STATIC_PHI: f32 = 30.0;

impl Points {
  /// The Static style: every point at its target for the fixed calm level and position.
  pub fn rest(&mut self) {
    for ((_, _, angle), point) in POINTS.iter().zip(&mut self.state) {
      *point = target(*angle, STATIC_PHI, &STATIC_BANDS);
    }
  }
}

/// Paints the eight sprites over `rect`. `tints` are the three glow colours (0 to 255 each).
pub fn paint(
  painter: &Painter,
  rect: Rect,
  sprite: TextureId,
  points: &Points,
  tints: &[[f32; 3]; 3],
) {
  let mut mesh = Mesh::with_texture(sprite);
  let radius_base = rect.height() * 1.5;
  for ((px, py, _), (intensity, weights)) in POINTS.iter().zip(&points.state) {
    let centre = pos2(
      rect.left() + px * rect.width(),
      rect.top() + py * rect.height(),
    );
    let r = radius_base * (0.55 + 0.4 * intensity);
    let colour: [f32; 3] = std::array::from_fn(|c| {
      tints[0][c] * weights[0] + tints[1][c] * weights[1] + tints[2][c] * weights[2]
    });
    let alpha = ((0.05 + 0.25 * intensity) * GAIN).min(1.0);
    let tint =
      Color32::from_rgb(colour[0] as u8, colour[1] as u8, colour[2] as u8).gamma_multiply(alpha);
    let at = mesh.vertices.len() as u32;
    for (dx, dy, u, v) in [
      (-1.0, -1.0, 0.0, 0.0),
      (1.0, -1.0, 1.0, 0.0),
      (1.0, 1.0, 1.0, 1.0),
      (-1.0, 1.0, 0.0, 1.0),
    ] {
      mesh.vertices.push(Vertex {
        pos: pos2(centre.x + dx * r, centre.y + dy * r),
        uv: pos2(u, v),
        color: tint,
      });
    }
    mesh
      .indices
      .extend([at, at + 1, at + 2, at, at + 2, at + 3]);
  }
  painter.add(Shape::mesh(mesh));
}

/// The mock's `.vig`: darker in the middle (so the text reads) and at the top and bottom, the
/// edges and corners left to the glow. An ellipse of 68% by 60% of the page, then a vertical
/// gradient over it.
pub fn vignette(painter: &Painter, rect: Rect) {
  const SEGMENTS: u32 = 72;
  // (share of the radius, alpha) from the middle out.
  const RINGS: [(f32, u8); 3] = [(0.0, 0xd9), (0.55, 0xa6), (1.0, 0x00)];
  let centre = rect.center();
  let radii = (rect.width() * 0.68, rect.height() * 0.60);
  let mut mesh = Mesh::default();
  let vertex = |pos, alpha| Vertex {
    pos,
    uv: eframe::egui::epaint::WHITE_UV,
    color: Color32::from_black_alpha(alpha),
  };
  mesh.vertices.push(vertex(centre, RINGS[0].1));
  for (share, alpha) in &RINGS[1..] {
    for k in 0..SEGMENTS {
      let a = k as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
      mesh.vertices.push(vertex(
        pos2(
          centre.x + a.cos() * radii.0 * share,
          centre.y + a.sin() * radii.1 * share,
        ),
        *alpha,
      ));
    }
  }
  // The fan from the middle to the first ring, then the strip between the rings.
  for k in 0..SEGMENTS {
    mesh.indices.extend([0, 1 + k, 1 + (k + 1) % SEGMENTS]);
  }
  for k in 0..SEGMENTS {
    let (a, b) = (1 + k, 1 + (k + 1) % SEGMENTS);
    let (c, d) = (a + SEGMENTS, b + SEGMENTS);
    mesh.indices.extend([a, b, d, a, d, c]);
  }
  painter.add(Shape::mesh(mesh));
  super::super::lyrics::backdrop::veil(
    painter,
    rect,
    &[
      (0.0, 0x8c),
      (0.24, 0x26),
      (0.40, 0x00),
      (0.62, 0x00),
      (1.0, 0x73),
    ],
  );
}

/// The mock's `.noise`: a 96 by 96 tile of grey static, laid over the page at 3% (its `rng(5)`
/// is ours: any fixed noise looks the same). It also breaks up the 8-bit steps of the dark
/// gradients, which would otherwise show as bands.
pub const NOISE_EDGE: usize = 96;
const NOISE_OPACITY: f32 = 0.03;

pub fn noise_image() -> ColorImage {
  let mut state = 0x9e37_79b9_u32;
  let pixels = (0..NOISE_EDGE * NOISE_EDGE)
    .map(|_| {
      state ^= state << 13;
      state ^= state >> 17;
      state ^= state << 5;
      let v = (state >> 8) as u8;
      Color32::from_rgb(v, v, v)
    })
    .collect();
  ColorImage::new([NOISE_EDGE, NOISE_EDGE], pixels)
}

/// Lays the noise tile (a texture that repeats) over `rect`, one point per texel.
pub fn paint_noise(painter: &Painter, rect: Rect, noise: TextureId) {
  let edge = NOISE_EDGE as f32;
  let mut mesh = Mesh::with_texture(noise);
  mesh.add_rect_with_uv(
    rect,
    Rect::from_min_size(pos2(0.0, 0.0), rect.size() / edge),
    Color32::WHITE.gamma_multiply(NOISE_OPACITY),
  );
  painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_falloff_follows_the_mocks_stops_and_ends_at_the_rim() {
    assert!((falloff(0.0) - 0.6).abs() < 1e-6);
    assert!((falloff(0.25) - 0.512).abs() < 1e-6);
    assert!((falloff(0.5) - 0.3).abs() < 1e-6);
    assert!((falloff(0.75) - 0.0878).abs() < 1e-6);
    assert_eq!(falloff(1.0), 0.0);
    assert_eq!(falloff(2.0), 0.0);
    // Between two stops it is on the line between them.
    assert!((falloff(0.375) - 0.406).abs() < 1e-3);
    // Never rising on the way out.
    let mut last = 1.0;
    for k in 0..=100 {
      let a = falloff(k as f32 / 100.0);
      assert!(a <= last + 1e-6);
      last = a;
    }
  }

  #[test]
  fn the_sprite_is_a_centred_white_falloff_with_nothing_in_its_corners() {
    let image = sprite_image();
    assert_eq!(image.size, [SPRITE_EDGE, SPRITE_EDGE]);
    let at = |x: usize, y: usize| image.pixels[y * SPRITE_EDGE + x];
    let mid = SPRITE_EDGE / 2;
    assert!(
      at(mid, mid).a() >= 150 && at(mid, mid).a() <= 156,
      "{:?}",
      at(mid, mid)
    );
    assert_eq!(at(mid, mid).r(), at(mid, mid).a(), "premultiplied white");
    assert_eq!(at(0, 0).a(), 0);
    assert_eq!(at(SPRITE_EDGE - 1, 0).a(), 0);
    assert!(at(mid + SPRITE_EDGE / 4, mid).a() < at(mid, mid).a());
  }

  #[test]
  fn a_point_takes_the_tint_whose_band_is_over_it_and_its_intensity_stays_in_range() {
    // At phi = 0 the bass tint is over the point at angle 0, the mids 120 degrees away.
    let (intensity, weights) = target(0.0, 0.0, &[0.8, 0.8, 0.8]);
    assert!((0.0..=1.0).contains(&intensity));
    assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    let (_, bass_here) = target(0.0, 0.0, &[0.9, 0.1, 0.1]);
    let (_, bass_away) = target(180.0, 0.0, &[0.9, 0.1, 0.1]);
    assert!(bass_here[0] > bass_away[0]);
    // Silence: equal thirds and a quiet point (but not a dead one: the mock's idle glow).
    let (quiet, thirds) = target(90.0, 10.0, &[0.0; 3]);
    assert_eq!(thirds, [1.0 / 3.0; 3]);
    assert!((0.0..=1.0).contains(&quiet));
  }

  #[test]
  fn the_noise_tile_is_opaque_grey_static_that_is_the_same_every_time() {
    let (a, b) = (noise_image(), noise_image());
    assert_eq!(a.pixels, b.pixels);
    assert!(a
      .pixels
      .iter()
      .all(|p| p.a() == 255 && p.r() == p.g() && p.g() == p.b()));
    let distinct: std::collections::HashSet<u8> = a.pixels.iter().map(|p| p.r()).collect();
    assert!(distinct.len() > 200, "{}", distinct.len());
  }

  /// Pinned before the glow styles were added: the Smooth glow is exactly this, bit for bit.
  #[test]
  fn smooth_points_match_the_numbers_captured_before_the_glow_styles() {
    use crate::egui_ui::viz::{golden, Levels};
    type Point = (f32, [f32; 3]);
    let want: [(usize, Point, Point); 4] = [
      (
        10,
        (0.84494954, [0.17233121, 0.3446952, 0.48297364]),
        (0.84527606, [0.2208851, 0.56223005, 0.21688487]),
      ),
      (
        30,
        (0.9831975, [0.105318025, 0.38239482, 0.51228714]),
        (0.98323286, [0.19963993, 0.62733847, 0.17302158]),
      ),
      (
        59,
        (0.9984587, [0.09413366, 0.43350765, 0.47235867]),
        (0.99846184, [0.2338612, 0.59464985, 0.1714889]),
      ),
      (
        89,
        (0.99970883, [0.090417154, 0.47124636, 0.43833658]),
        (0.9997094, [0.2591537, 0.56458783, 0.17625844]),
      ),
    ];
    let mut levels = Levels::default();
    let mut points = Points::default();
    for n in 0..90 {
      let (targets, playing, dt) = golden::input(n);
      levels.step(&targets, playing, dt, 1.0);
      points.step(&levels.bands, levels.phi, dt, 1.0);
      if let Some(row) = want.iter().find(|row| row.0 == n) {
        assert_eq!(
          (points.state[0], points.state[5]),
          (row.1, row.2),
          "frame {n}"
        );
      }
    }
  }

  #[test]
  fn the_quick_easing_reaches_a_target_in_a_few_frames_where_the_calm_one_does_not() {
    let bands = [0.9, 0.5, 0.3];
    let (mut quick, mut calm) = (Points::default(), Points::default());
    for _ in 0..6 {
      quick.step_with(
        &bands,
        80.0,
        1.0 / 60.0,
        1.0,
        crate::egui_ui::viz::POINT_TAU_REACTIVE,
      );
      calm.step(&bands, 80.0, 1.0 / 60.0, 1.0);
    }
    let want = target(POINTS[0].2, 80.0, &bands).0;
    let miss = |p: &Points| (p.state[0].0 - want).abs();
    assert!(
      miss(&quick) < miss(&calm) * 0.3,
      "{} {}",
      miss(&quick),
      miss(&calm)
    );
  }

  #[test]
  fn the_static_rest_is_one_fixed_picture_with_every_tint_present() {
    let (mut a, mut b) = (Points::default(), Points::default());
    a.rest();
    b.step(&[1.0; 3], 200.0, 0.05, 1.0);
    b.rest();
    assert_eq!(a, b, "the rest does not depend on what came before");
    for (intensity, weights) in &a.state {
      assert!((0.0..=1.0).contains(intensity));
      assert!(weights.iter().all(|w| *w > 0.05), "{weights:?}");
    }
    // The points differ from each other (the tints are over them unevenly), so it is not flat.
    assert!(a.state[0].1 != a.state[4].1);
  }

  #[test]
  fn the_points_ease_towards_their_targets_and_settle() {
    let mut points = Points::default();
    for _ in 0..600 {
      points.step(&[0.9, 0.5, 0.3], 80.0, 1.0 / 60.0, 1.0);
    }
    let again = points.clone();
    points.step(&[0.9, 0.5, 0.3], 80.0, 1.0 / 60.0, 1.0);
    for (a, b) in points.state.iter().zip(&again.state) {
      assert!((a.0 - b.0).abs() < 1e-3);
    }
    assert!(points
      .state
      .iter()
      .all(|(i, w)| (0.0..=1.0).contains(i) && (w.iter().sum::<f32>() - 1.0).abs() < 1e-3));
  }
}
