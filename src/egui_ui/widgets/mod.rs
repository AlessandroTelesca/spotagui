//! The widgets the regions share: icon buttons, sliders, covers and the track row, all painted
//! from the mock's own icon paths and colours (passed in as a `Palette`).

mod button;
mod cover;
pub mod dnd;
pub mod icons;
mod kbd;
pub mod prefs;
pub mod reorder;
mod row;
pub mod select;
mod slider;
mod svg;

pub use button::{IconButton, Tone};
pub use cover::{
  cover, cover_swapping, image_menu, menu_took_click, open_image, paint as paint_cover,
  paint_reveal, viewer as image_viewer,
};
pub use icons::Icon;
pub use kbd::{kbd, size as kbd_size};
pub use row::{
  middle_click_command, play_next_command, track_row, RowOut, Trailing, HEIGHT as ROW_HEIGHT,
};
pub use slider::{Slide, Slider, TRACK_HEIGHT};
