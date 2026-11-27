//! The mock's `.dd`: a pill button with the chosen name and a chevron that opens a list of
//! options, each with a check column, a name and a quieter sentence under it (`.ddb`, `.ddp`,
//! `.ddo`).

use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::Icon;
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  pos2, vec2, Color32, Context, CornerRadius, Frame, Id, Key, Modifiers, Popup, PopupCloseBehavior,
  Rect, RectAlign, Sense, Stroke, Ui,
};

/// The keys the mock's list answers to (`design/mockup.html`, the `dl` keydown handler).
const LIST_KEYS: [Key; 7] = [
  Key::ArrowDown,
  Key::ArrowUp,
  Key::Home,
  Key::End,
  Key::Enter,
  Key::Escape,
  Key::Tab,
];

/// What one key does to an open list of `len` entries with `highlighted` under the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
  /// Move the highlight.
  Highlight(usize),
  /// Choose the highlighted entry.
  Pick,
  /// Close the list and give the focus back to the button.
  Close {
    refocus: bool,
  },
  Nothing,
}

/// The mock's keys: arrows wrap round, Home and End jump, Enter picks, Escape closes and
/// refocuses the button, Tab closes and lets the focus move on.
pub fn step(key: Key, highlighted: usize, len: usize) -> Step {
  if len == 0 {
    return Step::Nothing;
  }
  match key {
    Key::ArrowDown => Step::Highlight((highlighted + 1) % len),
    Key::ArrowUp => Step::Highlight((highlighted + len - 1) % len),
    Key::Home => Step::Highlight(0),
    Key::End => Step::Highlight(len - 1),
    Key::Enter => Step::Pick,
    Key::Escape => Step::Close { refocus: true },
    Key::Tab => Step::Close { refocus: false },
    _ => Step::Nothing,
  }
}

/// Takes the list's keys out of this frame's input, in the order they came.
fn pressed_keys(ctx: &Context) -> Vec<Key> {
  ctx.input_mut(|input| {
    let pressed: Vec<Key> = input
      .events
      .iter()
      .filter_map(|event| match event {
        eframe::egui::Event::Key {
          key,
          pressed: true,
          modifiers,
          ..
        } if LIST_KEYS.contains(key) && !modifiers.any() => Some(*key),
        _ => None,
      })
      .collect();
    for key in &pressed {
      // Tab keeps working as focus movement: only the other keys are ours alone.
      if *key != Key::Tab {
        input.consume_key(Modifiers::NONE, *key);
      }
    }
    pressed
  })
}

/// `.ddb`: 34 high, 14 left padding, 10 right, 8 between the text and the chevron.
const BUTTON_HEIGHT: f32 = 34.0;
const CHEVRON: f32 = 14.0;
/// `.ddp`: `width:min(330px,...)`, 6 padding, a hairline.
const LIST_WIDTH: f32 = 330.0;
const LIST_PAD: f32 = 6.0;
/// `.ddo`: padding 9 and 10, a 16 wide check column and an 8 gap.
const OPTION_PAD_Y: f32 = 9.0;
const OPTION_PAD_X: f32 = 10.0;
const CHECK: f32 = 16.0;
const OPTION_GAP: f32 = 8.0;

/// One entry of the list.
pub struct Choice<'a> {
  pub name: &'a str,
  pub detail: &'a str,
  pub selected: bool,
}

/// The button's width for `shown`.
pub fn button_width(ui: &Ui, shown: &str) -> f32 {
  ui.painter()
    .layout_no_wrap(shown.to_owned(), style::regular(14.0), Color32::WHITE)
    .size()
    .x
    + 14.0
    + 8.0
    + CHEVRON
    + 10.0
}

/// The button and its list. Returns the index of the entry that was picked.
pub fn show(
  ui: &mut Ui,
  palette: &Palette,
  id: Id,
  shown: &str,
  choices: &[Choice],
) -> Option<usize> {
  let galley = ui
    .painter()
    .layout_no_wrap(shown.to_owned(), style::regular(14.0), palette.text);
  let size = vec2(button_width(ui, shown), BUTTON_HEIGHT);
  let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
  let response = ui.interact(rect, id, Sense::click());
  let list_id = id.with("list");
  let highlight_id = id.with("highlight");
  let selected = choices.iter().position(|c| c.selected).unwrap_or(0);
  // ArrowUp and ArrowDown on the focused button open the list on the chosen entry.
  if response.has_focus() && !Popup::is_id_open(ui.ctx(), list_id) {
    let opening = ui.ctx().input_mut(|input| {
      input.consume_key(Modifiers::NONE, Key::ArrowDown)
        | input.consume_key(Modifiers::NONE, Key::ArrowUp)
    });
    if opening {
      Popup::open_id(ui.ctx(), list_id);
    }
  }
  let open = Popup::is_id_open(ui.ctx(), list_id);
  let mut highlighted = None;
  let mut picked = None;
  if open {
    let mut at = ui
      .data(|data| data.get_temp::<usize>(highlight_id))
      .unwrap_or(selected)
      .min(choices.len().saturating_sub(1));
    // The key that opened the list was taken above, so only keys of later frames land here.
    for key in pressed_keys(ui.ctx()) {
      match step(key, at, choices.len()) {
        Step::Highlight(next) => at = next,
        Step::Pick => picked = Some(at),
        Step::Close { refocus } => {
          Popup::close_id(ui.ctx(), list_id);
          if refocus {
            response.request_focus();
          }
        }
        Step::Nothing => {}
      }
    }
    ui.data_mut(|data| data.insert_temp(highlight_id, at));
    highlighted = Some(at);
    if picked.is_some() {
      Popup::close_id(ui.ctx(), list_id);
      response.request_focus();
    }
  } else {
    ui.data_mut(|data| data.remove::<usize>(highlight_id));
  }
  let fill = if response.hovered() || open {
    palette.track
  } else {
    palette.raised
  };
  ui.painter().rect_filled(rect, CornerRadius::same(99), fill);
  ui.painter().galley(
    pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0),
    galley,
    palette.text,
  );
  Icon::Down.paint(
    ui.painter(),
    Rect::from_center_size(
      pos2(rect.right() - 10.0 - CHEVRON / 2.0, rect.center().y),
      vec2(CHEVRON, CHEVRON),
    ),
    palette.text_2,
  );
  let frame = Frame::new()
    .fill(palette.popup)
    .stroke(Stroke::new(1.0, palette.hairline))
    .corner_radius(12.0)
    .inner_margin(LIST_PAD)
    .shadow(Shadow {
      offset: [0, 24],
      blur: 50,
      spread: 0,
      color: Color32::from_black_alpha(204),
    });
  Popup::from_toggle_button_response(&response)
    .id(id.with("list"))
    .align(RectAlign::BOTTOM_END)
    .gap(6.0)
    .width(LIST_WIDTH)
    .frame(frame)
    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| {
      ui.set_width(LIST_WIDTH - 2.0 * (LIST_PAD + 1.0));
      ui.spacing_mut().item_spacing.y = 0.0;
      for (index, choice) in choices.iter().enumerate() {
        if option(
          ui,
          palette,
          id.with(index),
          choice,
          highlighted == Some(index),
        ) {
          picked = Some(index);
          ui.close();
        }
      }
    });
  picked
}

/// `.ddo`: the check column, the name and the sentence under it; true when clicked.
fn option(ui: &mut Ui, palette: &Palette, id: Id, choice: &Choice, highlighted: bool) -> bool {
  let width = ui.available_width();
  let text_width = width - 2.0 * OPTION_PAD_X - CHECK - OPTION_GAP;
  let name = ui.painter().layout(
    choice.name.to_owned(),
    style::medium(14.0),
    palette.text,
    text_width,
  );
  let detail = ui.painter().layout(
    choice.detail.to_owned(),
    style::regular(11.5),
    palette.text_2,
    text_width,
  );
  let height = 2.0 * OPTION_PAD_Y + name.size().y + 2.0 + detail.size().y;
  let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
  let response = ui.interact(rect, id, Sense::click());
  if response.hovered() || highlighted {
    ui.painter()
      .rect_filled(rect, CornerRadius::same(8), palette.raised);
  }
  if choice.selected {
    // The check sits level with the name's first line (`padding-top:2px`).
    Icon::Check.paint(
      ui.painter(),
      Rect::from_min_size(
        pos2(rect.left() + OPTION_PAD_X, rect.top() + OPTION_PAD_Y + 2.0),
        vec2(CHECK, CHECK),
      ),
      palette.highlight_text,
    );
  }
  let x = rect.left() + OPTION_PAD_X + CHECK + OPTION_GAP;
  let top = rect.top() + OPTION_PAD_Y;
  let below = top + name.size().y + 2.0;
  ui.painter().galley(pos2(x, top), name, palette.text);
  ui.painter().galley(pos2(x, below), detail, palette.text_2);
  response.clicked()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_keys_move_pick_and_close_as_the_mocks_handler() {
    assert_eq!(step(Key::ArrowDown, 3, 4), Step::Highlight(0));
    assert_eq!(step(Key::ArrowDown, 1, 4), Step::Highlight(2));
    assert_eq!(step(Key::ArrowUp, 0, 4), Step::Highlight(3));
    assert_eq!(step(Key::ArrowUp, 2, 4), Step::Highlight(1));
    assert_eq!(step(Key::Home, 2, 4), Step::Highlight(0));
    assert_eq!(step(Key::End, 0, 4), Step::Highlight(3));
    assert_eq!(step(Key::Enter, 2, 4), Step::Pick);
    assert_eq!(step(Key::Escape, 2, 4), Step::Close { refocus: true });
    assert_eq!(step(Key::Tab, 2, 4), Step::Close { refocus: false });
    assert_eq!(step(Key::A, 2, 4), Step::Nothing);
    assert_eq!(step(Key::ArrowDown, 0, 0), Step::Nothing);
  }
}
