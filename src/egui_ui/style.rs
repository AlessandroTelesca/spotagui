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
/// Text at 100%, 70% and 40% white.
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_2: Color32 = white(178);
pub const TEXT_3: Color32 = white(102);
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

/// The frame of the bottom bar.
pub fn bar_frame() -> egui::Frame {
  egui::Frame::new()
    .fill(BAR)
    .inner_margin(Margin::symmetric(16, 10))
}

/// The frame of the left column.
pub fn side_frame() -> egui::Frame {
  egui::Frame::new().fill(SIDE).inner_margin(Margin::same(16))
}

/// The frame of the content area.
pub fn content_frame() -> egui::Frame {
  egui::Frame::new()
    .fill(WINDOW)
    .inner_margin(Margin::symmetric(24, 20))
}

#[cfg(test)]
mod tests {
  use super::*;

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
