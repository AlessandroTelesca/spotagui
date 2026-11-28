//! The chrome of the Preferences modal: its tabs, its size on a given window and the tab list.
//! The rows themselves are in `mod.rs`; nothing here knows a setting.

use crate::egui_ui::layout::{SMALL_BELOW_HEIGHT, SMALL_BELOW_WIDTH};
use crate::egui_ui::style::{self, Palette};
use eframe::egui::{
  self, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Rect, ScrollArea, Sense, Ui,
};

/// The modal on a normal window: as wide and tall as this when the window has the room.
pub const WIDTH: f32 = 760.0;
pub const HEIGHT: f32 = 560.0;
/// The room kept round the modal on a window too small for its full size.
pub const MARGIN: f32 = 24.0;
/// The title bar: "Preferences" and the close button.
pub const HEADER: f32 = 56.0;
/// The vertical tab list's width.
pub const TAB_COLUMN: f32 = 176.0;
/// Below this width the tabs are a scrolling row under the title instead of a list at the left.
const SIDE_TABS_FROM: f32 = 640.0;
/// The tab row of the narrow form.
pub const TAB_ROW: f32 = 52.0;
const TAB_HEIGHT: f32 = 40.0;

/// The groups the settings are sorted into, in the order of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
  #[default]
  Playback,
  Audio,
  Appearance,
  Library,
  Keyboard,
  Advanced,
}

impl Tab {
  pub const ALL: [Tab; 6] = [
    Tab::Playback,
    Tab::Audio,
    Tab::Appearance,
    Tab::Library,
    Tab::Keyboard,
    Tab::Advanced,
  ];

  pub fn name(self) -> &'static str {
    match self {
      Tab::Playback => "Playback",
      Tab::Audio => "Audio",
      Tab::Appearance => "Appearance",
      Tab::Library => "Library",
      Tab::Keyboard => "Keyboard",
      Tab::Advanced => "Advanced",
    }
  }
}

/// Where the modal sits and how its parts are arranged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
  pub rect: Rect,
  /// The small layout: the modal is the whole window, without rounded corners.
  pub full: bool,
  /// The tabs are a list at the left (else a row under the title).
  pub side_tabs: bool,
}

/// The modal on a window of `screen`: 760 x 560 centred, shrinking with a margin on a smaller
/// window, the whole window on the small layout.
pub fn geometry(screen: Rect) -> Geometry {
  let full = screen.width() < SMALL_BELOW_WIDTH || screen.height() < SMALL_BELOW_HEIGHT;
  let rect = if full {
    screen
  } else {
    let size = vec2(
      WIDTH.min(screen.width() - 2.0 * MARGIN),
      HEIGHT.min(screen.height() - 2.0 * MARGIN),
    );
    Rect::from_center_size(screen.center(), size)
  };
  Geometry {
    rect,
    full,
    side_tabs: rect.width() >= SIDE_TABS_FROM,
  }
}

impl Geometry {
  /// The height of the part below the title (and the narrow form's tab row).
  pub fn body_height(&self) -> f32 {
    let row = if self.side_tabs { 0.0 } else { TAB_ROW + 1.0 };
    self.rect.height() - HEADER - 1.0 - row
  }
}

/// One tab's button: `width` wide, picked or not. True when clicked.
fn tab_button(
  ui: &mut Ui,
  palette: &Palette,
  tab: Tab,
  picked: bool,
  width: f32,
  height: f32,
) -> bool {
  let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
  let response = response.on_hover_cursor(CursorIcon::PointingHand);
  let fill = if picked {
    palette.raised_hover
  } else if response.hovered() {
    palette.raised
  } else {
    Color32::TRANSPARENT
  };
  ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
  ui.painter().text(
    egui::pos2(rect.left() + 14.0, rect.center().y),
    egui::Align2::LEFT_CENTER,
    tab.name(),
    if picked {
      style::semibold(14.0)
    } else {
      style::medium(14.0)
    },
    if picked { palette.text } else { palette.text_2 },
  );
  response.clicked()
}

/// The tabs as a list (the wide form). Returns the one clicked.
pub fn tab_list(ui: &mut Ui, palette: &Palette, current: Tab) -> Option<Tab> {
  let mut clicked = None;
  ui.spacing_mut().item_spacing.y = 2.0;
  ui.add_space(12.0);
  for tab in Tab::ALL {
    ui.horizontal(|ui| {
      ui.add_space(10.0);
      if tab_button(
        ui,
        palette,
        tab,
        tab == current,
        TAB_COLUMN - 20.0,
        TAB_HEIGHT,
      ) {
        clicked = Some(tab);
      }
    });
  }
  clicked
}

/// The tabs as a row that scrolls sideways (the narrow form). Returns the one clicked.
pub fn tab_row(ui: &mut Ui, palette: &Palette, current: Tab, width: f32) -> Option<Tab> {
  let mut clicked = None;
  ui.allocate_ui_with_layout(
    vec2(width, TAB_ROW),
    Layout::left_to_right(Align::Center),
    |ui| {
      ScrollArea::horizontal()
        .id_salt("prefs-tab-row")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(ui, |ui| {
          ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            for tab in Tab::ALL {
              let text_width = ui
                .painter()
                .layout_no_wrap(tab.name().to_owned(), style::semibold(14.0), Color32::WHITE)
                .size()
                .x;
              if tab_button(ui, palette, tab, tab == current, text_width + 28.0, 34.0) {
                clicked = Some(tab);
              }
            }
            ui.add_space(12.0);
          });
        });
    },
  );
  clicked
}

/// The id of a tab's scroll area: one each, so a tab keeps its place while another is shown.
pub fn scroll_id(tab: Tab) -> (&'static str, &'static str) {
  ("prefs-scroll", tab.name())
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui::pos2;

  fn screen(w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))
  }

  #[test]
  fn on_a_normal_window_the_modal_is_760_by_560_and_centred() {
    let g = geometry(screen(1200.0, 750.0));
    assert_eq!(g.rect.size(), vec2(760.0, 560.0));
    assert_eq!(g.rect.center(), pos2(600.0, 375.0));
    assert!(!g.full && g.side_tabs);
  }

  #[test]
  fn on_a_smaller_normal_window_it_shrinks_and_keeps_a_margin_all_round() {
    let g = geometry(screen(704.0, 464.0));
    assert_eq!(g.rect.size(), vec2(704.0 - 48.0, 464.0 - 48.0));
    assert!(!g.full && g.side_tabs);
    // A little narrower, still a normal window: the tabs move to a row.
    let g = geometry(screen(680.0, 600.0));
    assert!(!g.full && !g.side_tabs);
  }

  #[test]
  fn on_the_small_layout_it_is_the_whole_window_with_the_tabs_in_a_row() {
    let g = geometry(screen(360.0, 640.0));
    assert!(g.full && !g.side_tabs);
    assert_eq!(g.rect, screen(360.0, 640.0));
    assert!(
      geometry(screen(900.0, 420.0)).full,
      "short windows are small too"
    );
  }

  #[test]
  fn the_body_is_the_modal_less_the_title_and_the_narrow_forms_tab_row() {
    let wide = geometry(screen(1200.0, 750.0));
    assert_eq!(wide.body_height(), 560.0 - HEADER - 1.0);
    let narrow = geometry(screen(360.0, 640.0));
    assert_eq!(narrow.body_height(), 640.0 - HEADER - 1.0 - TAB_ROW - 1.0);
  }
}
