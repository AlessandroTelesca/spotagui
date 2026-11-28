//! Fonts, base colours and the frames every region uses. [`Palette::NEUTRAL`] follows the neutral
//! palette of `design/mockup.html`; `theme` builds the others from covers.

use eframe::egui;
use eframe::egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, TextStyle};
use std::sync::Arc;

/// White at the given alpha (premultiplied, so a constant).
const fn white(alpha: u8) -> Color32 {
  Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

pub const WINDOW: Color32 = Color32::from_rgb(28, 28, 28);
pub const BAR: Color32 = Color32::from_rgb(18, 18, 18);
/// Text at 100% and 70% white (the quiet tone and the error colour are the neutral palette's own).
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_2: Color32 = white(178);
/// An empty slider track.
pub const TRACK: Color32 = white(46);
pub const FILL: Color32 = white(15);
pub const FILL_2: Color32 = white(28);
pub const LINE: Color32 = white(23);
/// Text on the accent colour.
pub const ON_ACCENT: Color32 = Color32::BLACK;

const REGULAR: &str = "Inter-Regular";
const MEDIUM: &str = "Inter-Medium";
const SEMIBOLD: &str = "Inter-SemiBold";
const BOLD: &str = "Inter-Bold";
const SERIF: &str = "InstrumentSerif-Regular";

/// Inter Regular: also the default proportional family.
pub fn regular(size: f32) -> FontId {
  FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
  FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

pub fn semibold(size: f32) -> FontId {
  FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Inter Bold, for the fullscreen clock.
pub fn bold(size: f32) -> FontId {
  FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Instrument Serif, for lyrics and display text.
pub fn serif(size: f32) -> FontId {
  FontId::new(size, FontFamily::Name(SERIF.into()))
}

/// The fonts, embedded in the binary. egui's own fonts stay behind each as the fallback for symbols.
fn fonts() -> FontDefinitions {
  let mut fonts = FontDefinitions::default();
  let embedded: [(&str, &'static [u8]); 5] = [
    (
      REGULAR,
      include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    ),
    (
      MEDIUM,
      include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    ),
    (
      SEMIBOLD,
      include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    ),
    (BOLD, include_bytes!("../../assets/fonts/Inter-Bold.ttf")),
    (
      SERIF,
      include_bytes!("../../assets/fonts/InstrumentSerif-Regular.ttf"),
    ),
  ];
  let fallback = fonts
    .families
    .get(&FontFamily::Proportional)
    .cloned()
    .unwrap_or_default();
  for (name, bytes) in embedded {
    fonts
      .font_data
      .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    let mut chain = vec![name.to_owned()];
    chain.extend(fallback.iter().cloned());
    let family = if name == REGULAR {
      FontFamily::Proportional
    } else {
      FontFamily::Name(name.into())
    };
    fonts.families.insert(family, chain);
  }
  fonts
}

/// Points one wheel notch scrolls at 100 %: three of the tables' 36 point rows. egui's own 40
/// is barely more than one row; winit reports a notch as one line, which egui multiplies by this.
/// A touchpad reports pixels, which are never multiplied.
pub const NOTCH_POINTS: f32 = 108.0;

/// The distance one wheel notch scrolls at `percent` of the standard speed.
pub fn notch_points(percent: u16) -> f32 {
  NOTCH_POINTS * f32::from(percent) / 100.0
}

/// Sets egui's wheel speed to the setting. Cheap: it only writes when the value changed, so the
/// bar calls it every frame and a change in Preferences shows on the next one.
pub fn sync_scroll(ctx: &egui::Context) {
  let want = notch_points(super::settings::scroll_percent());
  if ctx.options(|options| options.input_options.line_scroll_speed) != want {
    ctx.options_mut(|options| options.input_options.line_scroll_speed = want);
  }
}

/// Installs the fonts, the dark base theme and the text sizes. Call once, before the first frame.
pub fn install(ctx: &egui::Context) {
  sync_scroll(ctx);
  ctx.set_fonts(fonts());
  ctx.set_theme(egui::ThemePreference::Dark);
  ctx.all_styles_mut(|style| {
    let visuals = &mut style.visuals;
    visuals.panel_fill = WINDOW;
    visuals.window_fill = WINDOW;
    visuals.extreme_bg_color = BAR;
    visuals.faint_bg_color = FILL;
    visuals.hyperlink_color = Palette::NEUTRAL.highlight_text;
    visuals.selection.bg_fill = Palette::NEUTRAL.accent.gamma_multiply(0.45);
    visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    visuals.widgets.noninteractive.bg_stroke.color = LINE;
    visuals.widgets.inactive.bg_fill = FILL;
    visuals.widgets.inactive.weak_bg_fill = FILL;
    visuals.widgets.inactive.fg_stroke.color = TEXT;
    visuals.widgets.hovered.bg_fill = FILL_2;
    visuals.widgets.hovered.weak_bg_fill = FILL_2;
    visuals.widgets.active.bg_fill = FILL_2;
    visuals.widgets.active.weak_bg_fill = FILL_2;
    style.text_styles.insert(TextStyle::Body, regular(14.0));
    style.text_styles.insert(TextStyle::Button, medium(14.0));
    style.text_styles.insert(TextStyle::Small, regular(12.0));
    style.text_styles.insert(TextStyle::Heading, semibold(22.0));
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    // Text is not selectable unless a spot asks for it: a selectable label swallows the click.
    style.interaction.selectable_labels = false;
  });
}

/// Every colour the bar and the left column use. The regions take it as a parameter and own no
/// colour literal; the theming step builds one from the cover and passes it down instead of
/// [`Palette::NEUTRAL`], the mock's neutral values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
  /// The window's gradient, from the top edge to the bottom one (the mock's `--mt` and `--mb`).
  pub window_top: Color32,
  pub window_bottom: Color32,
  /// The table header's background.
  pub header: Color32,
  /// The bar's background: a translucent black over the gradient.
  pub bar: Color32,
  /// The left column's background: a translucent black over the gradient.
  pub side: Color32,
  /// A raised surface (the tab pill, a placeholder cover, a row on hover).
  pub raised: Color32,
  /// A raised surface under the pointer or selected.
  pub raised_hover: Color32,
  /// Primary text and the glyph under the pointer.
  pub text: Color32,
  /// Secondary text and resting glyphs.
  pub text_2: Color32,
  /// Quiet text.
  pub text_3: Color32,
  /// An empty slider track.
  pub track: Color32,
  /// The play button, the filled part of a slider.
  pub accent: Color32,
  /// Glyphs and text on the accent colour.
  pub on_accent: Color32,
  /// A switched-on glyph, the liked heart.
  pub highlight: Color32,
  /// Text in the highlight family (the mock's `--hlt`).
  pub highlight_text: Color32,
  /// Hairlines and outlines.
  pub hairline: Color32,
  /// The wide card's gradient, from its left edge to its right one (the mock's `--ca`, `--cb`).
  pub card_left: Color32,
  pub card_right: Color32,
  /// The popup's background.
  pub popup: Color32,
  /// The slider knob.
  pub knob: Color32,
  /// An error line.
  pub error: Color32,
  /// The cover's first three colours as the visualizer's bars take them (the mock's `tint`).
  pub bars: [Color32; 3],
  /// The same colours as the glow takes them: darker (the mock's `gtint`).
  pub glow: [Color32; 3],
}

impl Palette {
  /// The mock's own neutral, `NEU = derive([{h:0,s:0,l:.92,grey:true}])`: a grey window, a
  /// near-white accent with a black glyph on it. A test pins it to `theme::derive`.
  pub const NEUTRAL: Palette = Palette {
    window_top: Color32::from_rgb(43, 43, 43),
    window_bottom: Color32::from_rgb(28, 28, 28),
    header: Color32::from_rgb(18, 18, 18),
    bar: Color32::from_black_alpha(87),
    side: Color32::from_black_alpha(56),
    raised: FILL,
    raised_hover: FILL_2,
    text: TEXT,
    text_2: TEXT_2,
    text_3: white(148),
    track: TRACK,
    accent: Color32::from_rgb(234, 234, 234),
    on_accent: ON_ACCENT,
    highlight: Color32::from_rgb(234, 234, 234),
    highlight_text: Color32::from_rgb(234, 234, 234),
    hairline: LINE,
    card_left: Color32::from_rgb(68, 68, 68),
    card_right: Color32::from_rgb(40, 40, 40),
    popup: Color32::from_rgb(0x0e, 0x0f, 0x12),
    knob: Color32::WHITE,
    error: Color32::from_rgb(0xff, 0x96, 0x87),
    bars: [Color32::from_rgb(234, 234, 234); 3],
    glow: [Color32::from_rgb(89, 89, 89); 3],
  };
}

/// `from` moved `t` (0 to 1) of the way to `to`, in premultiplied space.
pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
  from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

impl Palette {
  /// `from` moved `t` (0 to 1) of the way to `to`, every colour on its own.
  pub fn lerp(from: &Palette, to: &Palette, t: f32) -> Palette {
    let m = |f: fn(&Palette) -> Color32| mix(f(from), f(to), t);
    let three =
      |f: fn(&Palette) -> [Color32; 3]| std::array::from_fn(|i| mix(f(from)[i], f(to)[i], t));
    Palette {
      window_top: m(|p| p.window_top),
      window_bottom: m(|p| p.window_bottom),
      header: m(|p| p.header),
      bar: m(|p| p.bar),
      side: m(|p| p.side),
      raised: m(|p| p.raised),
      raised_hover: m(|p| p.raised_hover),
      text: m(|p| p.text),
      text_2: m(|p| p.text_2),
      text_3: m(|p| p.text_3),
      track: m(|p| p.track),
      accent: m(|p| p.accent),
      on_accent: m(|p| p.on_accent),
      highlight: m(|p| p.highlight),
      highlight_text: m(|p| p.highlight_text),
      hairline: m(|p| p.hairline),
      card_left: m(|p| p.card_left),
      card_right: m(|p| p.card_right),
      popup: m(|p| p.popup),
      knob: m(|p| p.knob),
      error: m(|p| p.error),
      bars: three(|p| p.bars),
      glow: three(|p| p.glow),
    }
  }
}

/// The frame of the bottom bar: no margin, the columns pad themselves.
pub fn bar_frame(palette: &Palette) -> egui::Frame {
  egui::Frame::new().fill(palette.bar)
}

/// The frame of the left column: 16 points either side, the cover's 18 below the top edge.
pub fn side_frame(palette: &Palette) -> egui::Frame {
  egui::Frame::new().fill(palette.side).inner_margin(Margin {
    left: 16,
    right: 16,
    top: 18,
    bottom: 0,
  })
}

/// The frame of the small layout's single column (the mock's `.app.small .now` padding).
pub fn small_frame() -> egui::Frame {
  egui::Frame::new().inner_margin(Margin {
    left: 16,
    right: 16,
    top: 12,
    bottom: 12,
  })
}

/// The frame of the content area: the gradient is painted under it, the strip starts 16 points
/// below the top edge (the mock's `.main` padding) and the pages inset themselves.
pub fn content_frame() -> egui::Frame {
  egui::Frame::new().inner_margin(Margin {
    left: 0,
    right: 0,
    top: 16,
    bottom: 0,
  })
}

/// A vertical gradient from `top` to `bottom` over `rect`.
pub fn gradient(painter: &egui::Painter, rect: egui::Rect, top: Color32, bottom: Color32) {
  let mut mesh = egui::Mesh::default();
  for (pos, colour) in [
    (rect.left_top(), top),
    (rect.right_top(), top),
    (rect.right_bottom(), bottom),
    (rect.left_bottom(), bottom),
  ] {
    mesh.colored_vertex(pos, colour);
  }
  mesh.add_triangle(0, 1, 2);
  mesh.add_triangle(0, 2, 3);
  painter.add(egui::Shape::mesh(mesh));
}

/// `fg` composited over the opaque `bg`.
pub fn over(fg: Color32, bg: Color32) -> Color32 {
  let keep = 1.0 - f32::from(fg.a()) / 255.0;
  let channel = |f: u8, b: u8| (f32::from(f) + f32::from(b) * keep).round().min(255.0) as u8;
  Color32::from_rgb(
    channel(fg.r(), bg.r()),
    channel(fg.g(), bg.g()),
    channel(fg.b(), bg.b()),
  )
}

/// WCAG 2 relative luminance of an opaque colour.
fn luminance(colour: Color32) -> f32 {
  let linear = |value: u8| {
    let v = f32::from(value) / 255.0;
    if v <= 0.04045 {
      v / 12.92
    } else {
      ((v + 0.055) / 1.055).powf(2.4)
    }
  };
  0.2126 * linear(colour.r()) + 0.7152 * linear(colour.g()) + 0.0722 * linear(colour.b())
}

/// The WCAG 2 contrast ratio (1 to 21) of text `fg` on the opaque background `bg`; a
/// translucent `fg` is composited over `bg` first. The colour-theming step reuses it.
pub fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
  let (a, b) = (luminance(over(fg, bg)), luminance(bg));
  let (light, dark) = if a > b { (a, b) } else { (b, a) };
  (light + 0.05) / (dark + 0.05)
}

/// The smallest ratio body text may have (WCAG AA).
pub const MIN_TEXT_CONTRAST: f32 = 4.5;

#[cfg(test)]
mod tests {
  use super::*;

  /// How far a scroll area of the app's style moves after `event`, over a few settled frames.
  fn scrolled_by(event: egui::Event) -> f32 {
    let ctx = egui::Context::default();
    install(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 400.0));
    let mut offset = 0.0;
    for frame in 0..8 {
      let mut events = vec![egui::Event::PointerMoved(egui::pos2(100.0, 100.0))];
      if frame == 1 {
        events.push(event.clone());
      }
      let input = egui::RawInput {
        screen_rect: Some(screen),
        time: Some(f64::from(frame) * 0.1),
        events,
        ..Default::default()
      };
      let mut output = ctx.run_ui(input, |ui| {
        let out =
          egui::ScrollArea::vertical().show(ui, |ui| ui.allocate_space(egui::vec2(100.0, 5000.0)));
        offset = out.state.offset().y;
      });
      output.textures_delta.clear();
    }
    offset
  }

  fn wheel(unit: egui::MouseWheelUnit, y: f32, phase: egui::TouchPhase) -> egui::Event {
    egui::Event::MouseWheel {
      unit,
      delta: egui::vec2(0.0, y),
      phase,
      source: egui::MouseWheelSource::Unknown,
      modifiers: egui::Modifiers::NONE,
    }
  }

  #[test]
  fn one_wheel_notch_scrolls_three_table_rows_and_a_pixel_touchpad_stays_one_to_one() {
    // (A `Start` phase carries no movement in egui: the delta rides on the `Move` events.)
    let notch = scrolled_by(wheel(
      egui::MouseWheelUnit::Line,
      -1.0,
      egui::TouchPhase::Move,
    ));
    assert!((notch - NOTCH_POINTS).abs() < 1.0, "{notch}");
    let pixels = scrolled_by(wheel(
      egui::MouseWheelUnit::Point,
      -30.0,
      egui::TouchPhase::Move,
    ));
    assert!((pixels - 30.0).abs() < 1.0, "{pixels}");
  }

  #[test]
  fn the_scroll_speed_setting_scales_the_notch() {
    assert_eq!(notch_points(100), 108.0);
    assert_eq!(notch_points(50), 54.0);
    assert_eq!(notch_points(300), 324.0);
  }

  #[test]
  fn the_contrast_ratio_of_black_on_white_is_21_and_of_a_colour_on_itself_is_1() {
    assert!((contrast_ratio(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
    assert!((contrast_ratio(Color32::GRAY, Color32::GRAY) - 1.0).abs() < 0.001);
  }

  #[test]
  fn every_text_tone_of_the_neutral_palette_has_at_least_4_5_to_1_on_the_surfaces_it_is_used_on() {
    let p = Palette::NEUTRAL;
    let surfaces = [
      ("window", WINDOW),
      ("side", over(p.side, WINDOW)),
      ("bar", over(p.bar, WINDOW)),
      ("raised", over(p.raised, WINDOW)),
      ("raised on the side", over(p.raised, over(p.side, WINDOW))),
    ];
    let mut checks = Vec::new();
    for (surface, bg) in surfaces {
      for (tone, fg) in [
        ("text", p.text),
        ("text_2", p.text_2),
        ("text_3", p.text_3),
        ("highlight_text", p.highlight_text),
        ("error", p.error),
      ] {
        checks.push((tone, surface, fg, bg));
      }
    }
    checks.push((
      "text_2",
      "raised_hover",
      p.text_2,
      over(p.raised_hover, WINDOW),
    ));
    checks.push(("text", "raised_hover", p.text, over(p.raised_hover, WINDOW)));
    checks.push(("text", "popup", p.text, p.popup));
    checks.push(("text_2", "popup", p.text_2, p.popup));
    checks.push(("on_accent", "accent", p.on_accent, p.accent));
    for (tone, surface, fg, bg) in checks {
      let ratio = contrast_ratio(fg, bg);
      assert!(
        ratio >= MIN_TEXT_CONTRAST,
        "{tone} on {surface} is {ratio:.2}:1"
      );
    }
  }

  #[test]
  fn the_quiet_tone_stays_clearly_dimmer_than_the_secondary_one() {
    let p = Palette::NEUTRAL;
    let bar = over(p.bar, WINDOW);
    let (second, third) = (over(p.text_2, bar), over(p.text_3, bar));
    assert!(second.r() > third.r() + 20);
  }

  #[test]
  fn every_named_family_leads_with_its_own_embedded_font_and_keeps_the_fallbacks() {
    let fonts = fonts();
    for name in [MEDIUM, SEMIBOLD, BOLD, SERIF] {
      let chain = &fonts.families[&FontFamily::Name(name.into())];
      assert_eq!(chain[0], name);
      assert!(chain.len() > 1, "{name} has no fallback fonts");
      assert!(fonts.font_data.contains_key(name));
    }
    assert_eq!(fonts.families[&FontFamily::Proportional][0], REGULAR);
  }
}
