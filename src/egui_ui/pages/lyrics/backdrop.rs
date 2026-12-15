//! The lyrics page's background (the mock's `.bd`): the playing track's cover, pre-blurred (see
//! `Covers::backdrop`), drawn much larger than the page and drifting slowly, under a dark scrim.
//! A new cover fades in over the old one in 2.5 s (the mock's `fade 2.5s`). No shader and no
//! live blur: a frame only places two textures and one gradient.

use super::timing::cubic_bezier;
use crate::egui_ui::cache::Covers;
use crate::egui_ui::style::{self, Palette};
use eframe::egui::{epaint::Vertex, pos2, vec2, Color32, Mesh, Rect, Shape, TextureHandle, Ui};
use std::f64::consts::TAU;

/// How long a new cover takes to come in.
const FADE_SECONDS: f64 = 2.5;
/// The drift's periods along x and y, in seconds (`sin(t*2π/64)`, `sin(t*2π/96)`).
const PERIOD_X: f64 = 64.0;
const PERIOD_Y: f64 = 96.0;

/// How a backdrop looks: the mock's `makeBD` options.
#[derive(Debug, Clone, Copy)]
pub struct Look {
  /// How far the cover drifts, as a share of the page's size (`amp`).
  pub amplitude: f32,
  /// The `.scrim`: black at each alpha at each share of the height.
  pub scrim: &'static [(f32, u8)],
}

impl Look {
  /// The lyrics page: `{amp:.12, dark:1}`, a dark scrim of 65%, 70% (at 55% down) and 80%.
  pub const LYRICS: Look = Look {
    amplitude: 0.12,
    scrim: &[(0.0, 0xa6), (0.55, 0xb3), (1.0, 0xcc)],
  };
  /// The visualizer's glow: `{glow:true}` (`amp` .3) under the lighter scrim of a plain backdrop.
  pub const GLOW: Look = Look {
    amplitude: 0.3,
    scrim: &[(0.0, 0x59), (0.55, 0x66), (1.0, 0x8c)],
  };
}

struct Layer {
  url: String,
  texture: TextureHandle,
}

/// The longest gap (seconds) the drift clock follows in one frame.
const MAX_DRIFT_STEP: f64 = 0.05;

#[derive(Default)]
pub struct Backdrop {
  shown: Option<Layer>,
  /// A cover on its way in, and when it started.
  incoming: Option<(Layer, f64)>,
  /// The page was just opened: a cover that is ready is there at once instead of fading in.
  entering: bool,
  /// The drift clock: it only advances by the gap between frames of one continuous repaint, so a
  /// slow repaint or a pause never makes the cover jump.
  drift_clock: f64,
  last_frame: Option<f64>,
  /// The cover stays where it is (the Static glow style: nothing moves, so nothing repaints).
  frozen: bool,
}

impl Backdrop {
  /// The page opens: what is ready shows without a fade.
  pub fn enter(&mut self) {
    self.entering = true;
  }

  /// The cover to show now at `time` (seconds), and the opacity of the cover coming in over it.
  fn step(&mut self, want: Option<(&str, TextureHandle)>, time: f64, snap: bool) -> f32 {
    if let Some((url, texture)) = want {
      let have = |layer: &Option<Layer>| layer.as_ref().is_some_and(|layer| layer.url == url);
      let coming = self
        .incoming
        .as_ref()
        .is_some_and(|(layer, _)| layer.url == url);
      if !have(&self.shown) && !coming {
        let layer = Layer {
          url: url.to_owned(),
          texture,
        };
        // `snap`: the track changed while the window was hidden (`link::snapping`).
        if snap || (self.shown.is_none() && self.entering) {
          self.shown = Some(layer);
          self.incoming = None;
        } else {
          self.incoming = Some((layer, time));
        }
      }
    }
    self.entering = false;
    let Some((_, since)) = &self.incoming else {
      return 0.0;
    };
    let k = ((time - since) / FADE_SECONDS).clamp(0.0, 1.0) as f32;
    if k >= 1.0 {
      self.shown = self.incoming.take().map(|(layer, _)| layer);
      return 0.0;
    }
    // CSS `ease`, the default of the mock's animation.
    cubic_bezier(0.25, 0.1, 0.25, 1.0, k)
  }

  /// Whether a fade is running (the page must repaint).
  pub fn fading(&self) -> bool {
    self.incoming.is_some()
  }

  /// Holds the drift still (or lets it run again). A fade still runs on the real clock.
  pub fn freeze(&mut self, frozen: bool) {
    self.frozen = frozen;
  }

  /// Forgets the covers (the colouring is Off, or nothing plays).
  pub fn clear(&mut self) {
    self.shown = None;
    self.incoming = None;
  }

  /// Paints the backdrop over `rect`: the track's colours, the cover(s) and the scrim. `url` is
  /// the playing track's cover; `time` is the clock the drift and the fade run on.
  #[allow(clippy::too_many_arguments)]
  pub fn paint(
    &mut self,
    ui: &Ui,
    rect: Rect,
    covers: &Covers,
    url: Option<&str>,
    track: &Palette,
    time: f64,
    look: Look,
  ) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    style::gradient(&painter, rect, track.window_top, track.window_bottom);
    // Ask for every cover in use each frame: that keeps their textures from being evicted.
    let wanted = url.and_then(|url| covers.backdrop(url).map(|texture| (url, texture)));
    let fade = self.step(wanted, time, crate::egui_ui::link::snapping(ui.ctx()));
    if self.shown.is_none() && self.incoming.is_none() {
      veil(&painter, rect, look.scrim);
      return;
    }
    let amplitude = look.amplitude;
    let side =
      (2.4 * rect.width()).max((1.0 + 2.0 * amplitude) * rect.width().max(rect.height()) * 1.15);
    if let Some(last) = self.last_frame.filter(|_| !self.frozen) {
      self.drift_clock += (time - last).clamp(0.0, MAX_DRIFT_STEP);
    }
    self.last_frame = Some(time);
    let clock = self.drift_clock;
    let drift = vec2(
      (clock * TAU / PERIOD_X).sin() as f32 * amplitude * rect.width(),
      (clock * TAU / PERIOD_Y).sin() as f32 * amplitude * rect.height(),
    );
    let pan = Rect::from_center_size(rect.center() + drift, vec2(side, side));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some(layer) = &self.shown {
      painter.image(layer.texture.id(), pan, uv, Color32::WHITE);
    }
    if let Some((layer, _)) = &self.incoming {
      painter.image(
        layer.texture.id(),
        pan,
        uv,
        Color32::WHITE.gamma_multiply(fade),
      );
    }
    veil(&painter, rect, look.scrim);
  }
}

/// A black veil over `rect` that is `alpha` dark at each share of the height (a CSS
/// `linear-gradient` of black stops): keeps the text legible on any cover.
pub fn veil(painter: &eframe::egui::Painter, rect: Rect, stops: &[(f32, u8)]) {
  let mut mesh = Mesh::default();
  for (at, alpha) in stops {
    let (at, alpha) = (*at, *alpha);
    let y = rect.top() + at * rect.height();
    let colour = Color32::from_black_alpha(alpha);
    for x in [rect.left(), rect.right()] {
      mesh.vertices.push(Vertex {
        pos: pos2(x, y),
        uv: eframe::egui::epaint::WHITE_UV,
        color: colour,
      });
    }
  }
  for row in 0..stops.len() as u32 - 1 {
    let top = row * 2;
    mesh
      .indices
      .extend([top, top + 1, top + 3, top, top + 3, top + 2]);
  }
  painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui::{ColorImage, Context, TextureOptions};

  fn texture(ctx: &Context, name: &str) -> TextureHandle {
    ctx.load_texture(name, ColorImage::example(), TextureOptions::LINEAR)
  }

  #[test]
  fn the_first_cover_is_there_at_once_when_the_page_opens_and_fades_in_when_it_comes_later() {
    let ctx = Context::default();
    let mut backdrop = Backdrop::default();
    backdrop.enter();
    assert_eq!(
      backdrop.step(Some(("a", texture(&ctx, "a"))), 10.0, false),
      0.0
    );
    assert!(backdrop.shown.is_some() && !backdrop.fading());
    // A new track's cover comes in over it for 2.5 s, then it is the shown one.
    let early = backdrop.step(Some(("b", texture(&ctx, "b"))), 11.0, false);
    assert!(early < 1e-3, "the fade starts at nothing: {early}");
    let mid = backdrop.step(Some(("b", texture(&ctx, "b"))), 12.25, false);
    assert!(mid > 0.3 && mid < 0.9, "{mid}");
    assert!(backdrop.fading());
    assert_eq!(
      backdrop.step(Some(("b", texture(&ctx, "b"))), 14.0, false),
      0.0
    );
    assert!(!backdrop.fading());
    assert_eq!(backdrop.shown.as_ref().unwrap().url, "b");
  }

  #[test]
  fn a_cover_that_arrives_after_the_page_opened_fades_in_from_the_track_colours() {
    let ctx = Context::default();
    let mut backdrop = Backdrop::default();
    backdrop.enter();
    // Not loaded yet.
    assert_eq!(backdrop.step(None, 1.0, false), 0.0);
    backdrop.step(Some(("a", texture(&ctx, "a"))), 2.0, false);
    assert!(backdrop.fading() && backdrop.shown.is_none());
  }

  #[test]
  fn a_cover_whose_change_the_window_was_hidden_for_is_shown_at_once() {
    let ctx = Context::default();
    let mut backdrop = Backdrop::default();
    backdrop.step(Some(("a", texture(&ctx, "a"))), 10.0, false);
    backdrop.step(Some(("a", texture(&ctx, "a"))), 11.0, false);
    // Hidden; the next cover is shown whole on the first frame, not faded in.
    assert_eq!(
      backdrop.step(Some(("b", texture(&ctx, "b"))), 99.0, true),
      0.0
    );
    assert!(!backdrop.fading());
    assert_eq!(backdrop.shown.as_ref().unwrap().url, "b");
  }
}
