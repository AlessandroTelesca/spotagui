//! Fonts, base colours and the frames every region uses. Colours follow the neutral palette of
//! `design/mockup.html`; the accent is its default and a later step can colour it from the cover.

use eframe::egui;
use eframe::egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, TextStyle};
use std::sync::Arc;

/// White at the given alpha (premultiplied, so a constant).
const fn white(alpha: u8) -> Color32 {
  Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

pub const WINDOW: Color32 = Color32::from_rgb(28, 28, 28);
pub const SIDE: Color32 = Color32::from_rgb(22, 22, 22);
pub const BAR: Color32 = Color32::from_rgb(18, 18, 18);
/// Text at 100%, 70% and about 49% white (the mock's 40% is only 3.8:1 on the window).
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_2: Color32 = white(178);
pub const TEXT_3: Color32 = white(124);
/// An empty slider track.
pub const TRACK: Color32 = white(46);
pub const FILL: Color32 = white(15);
pub const FILL_2: Color32 = white(28);
pub const LINE: Color32 = white(23);
pub const ACCENT: Color32 = Color32::from_rgb(0xe8, 0x74, 0x3b);
/// Text on the accent colour.
pub const ON_ACCENT: Color32 = Color32::BLACK;
pub const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x7a);

const REGULAR: &str = "Inter-Regular";
const MEDIUM: &str = "Inter-Medium";
const SEMIBOLD: &str = "Inter-SemiBold";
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

/// Instrument Serif, for lyrics and display text.
pub fn serif(size: f32) -> FontId {
  FontId::new(size, FontFamily::Name(SERIF.into()))
}

/// The fonts, embedded in the binary. egui's own fonts stay behind each as the fallback for symbols.
fn fonts() -> FontDefinitions {
  let mut fonts = FontDefinitions::default();
  let embedded: [(&str, &'static [u8]); 4] = [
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

/// Installs the fonts, the dark base theme and the text sizes. Call once, before the first frame.
pub fn install(ctx: &egui::Context) {
  ctx.set_fonts(fonts());
  ctx.set_theme(egui::ThemePreference::Dark);
  ctx.all_styles_mut(|style| {
    let visuals = &mut style.visuals;
    visuals.panel_fill = WINDOW;
    visuals.window_fill = WINDOW;
    visuals.extreme_bg_color = BAR;
    visuals.faint_bg_color = FILL;
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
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
  });
}

/// Every colour the bar and the left column use. The regions take it as a parameter and own no
/// colour literal; the theming step builds one from the cover and passes it down instead of
/// [`Palette::NEUTRAL`], the mock's neutral values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
  /// The bar's background.
  pub bar: Color32,
  /// The left column's background.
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
  /// The popup's background.
  pub popup: Color32,
  /// The slider knob.
  pub knob: Color32,
  /// An error line.
  pub error: Color32,
}

impl Palette {
  pub const NEUTRAL: Palette = Palette {
    bar: BAR,
    side: SIDE,
    raised: FILL,
    raised_hover: FILL_2,
    text: TEXT,
    text_2: TEXT_2,
    text_3: TEXT_3,
    track: TRACK,
    accent: ACCENT,
    on_accent: ON_ACCENT,
    highlight: Color32::from_rgb(0xee, 0x8a, 0x54),
    highlight_text: Color32::from_rgb(0xf2, 0xa4, 0x7f),
    hairline: LINE,
    popup: Color32::from_rgb(0x0e, 0x0f, 0x12),
    knob: Color32::WHITE,
    error: ERROR,
  };
}

/// `from` moved `t` (0 to 1) of the way to `to`, in premultiplied space.
pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
  from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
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

/// The frame of the content area.
pub fn content_frame() -> egui::Frame {
  egui::Frame::new()
    .fill(WINDOW)
    .inner_margin(Margin::symmetric(24, 20))
}

/// `fg` composited over the opaque `bg`.
#[allow(dead_code)] // the theming step
fn over(fg: Color32, bg: Color32) -> Color32 {
  let keep = 1.0 - f32::from(fg.a()) / 255.0;
  let channel = |f: u8, b: u8| (f32::from(f) + f32::from(b) * keep).round().min(255.0) as u8;
  Color32::from_rgb(
    channel(fg.r(), bg.r()),
    channel(fg.g(), bg.g()),
    channel(fg.b(), bg.b()),
  )
}

/// WCAG 2 relative luminance of an opaque colour.
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
  let (a, b) = (luminance(over(fg, bg)), luminance(bg));
  let (light, dark) = if a > b { (a, b) } else { (b, a) };
  (light + 0.05) / (dark + 0.05)
}

/// The smallest ratio body text may have (WCAG AA).
#[allow(dead_code)]
pub const MIN_TEXT_CONTRAST: f32 = 4.5;

#[cfg(test)]
mod tests {
  use super::*;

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
      ("side", p.side),
      ("bar", p.bar),
      ("raised", over(p.raised, WINDOW)),
      ("raised on the side", over(p.raised, p.side)),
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
    let (second, third) = (over(p.text_2, p.bar), over(p.text_3, p.bar));
    assert!(second.r() > third.r() + 40);
  }

  #[test]
  fn every_named_family_leads_with_its_own_embedded_font_and_keeps_the_fallbacks() {
    let fonts = fonts();
    for name in [MEDIUM, SEMIBOLD, SERIF] {
      let chain = &fonts.families[&FontFamily::Name(name.into())];
      assert_eq!(chain[0], name);
      assert!(chain.len() > 1, "{name} has no fallback fonts");
      assert!(fonts.font_data.contains_key(name));
    }
    assert_eq!(fonts.families[&FontFamily::Proportional][0], REGULAR);
  }
}
