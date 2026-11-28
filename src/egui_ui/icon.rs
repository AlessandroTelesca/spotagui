//! The window icon: the repository's `icon.png` (1024 x 1024, embedded at build time), decoded
//! and scaled down in memory. It never touches the file on disk and never runs before the first
//! frame: the window sends it as a viewport command from a thread of its own.
//!
//! Why a command and not `ViewportBuilder::with_icon`: the builder needs the pixels before the
//! window exists, so the decode would sit on the first-frame path. On Wayland the compositor
//! takes the icon from the app id's desktop entry (see `superdoc/features/shell/packaging.md`);
//! this one serves X11, Windows and macOS.

use eframe::egui::IconData;

const PNG: &[u8] = include_bytes!("../../icon.png");

/// The size the icon is handed to the windowing system at: more than any title bar draws.
const SIDE: u32 = 256;

/// The decoded icon, or none when the embedded file cannot be read.
pub fn decode() -> Option<IconData> {
  from_png(PNG)
}

fn from_png(bytes: &[u8]) -> Option<IconData> {
  let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
  let small = image::imageops::resize(
    &image.to_rgba8(),
    SIDE,
    SIDE,
    image::imageops::FilterType::Triangle,
  );
  Some(IconData {
    width: small.width(),
    height: small.height(),
    rgba: small.into_raw(),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_embedded_icon_decodes_to_a_square_rgba_buffer_with_some_opaque_pixels() {
    let icon = decode().expect("icon.png decodes");
    assert_eq!((icon.width, icon.height), (SIDE, SIDE));
    assert_eq!(icon.rgba.len(), (SIDE * SIDE * 4) as usize);
    assert!(icon.rgba.chunks(4).any(|pixel| pixel[3] == 255));
  }

  #[test]
  fn bytes_that_are_no_png_give_no_icon() {
    assert!(from_png(b"not a png").is_none());
  }
}
