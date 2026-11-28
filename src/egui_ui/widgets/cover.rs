//! A square cover: the texture once it is ready, a flat placeholder while it loads. Also the big
//! image view: a right click on a cover offers "Open image" ([`image_menu`]), and
//! [`open_image`] opens the same view from anywhere that has a `Context` (the track menu's
//! "Show cover", the now-playing cover later). [`viewer`] draws it once a frame, last.

use crate::egui_ui::cache::{largest_url, save_unique, Covers, Size};
use crate::egui_ui::menu::{menu_row, popup_style, MENU_WIDTH};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::Icon;
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, pos2, vec2, Align, Color32, Context, CornerRadius, Id, Key, Layout, Modifiers,
  PointerButton, Popup, PopupCloseBehavior, Rect, Response, Sense, SetOpenCommand, Ui, UiBuilder,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// A cover of `side` points with rounded corners; `lifted` adds the big cover's drop shadow.
/// Call it every frame the cover is visible: `Covers::get` repaints when the picture arrives.
#[allow(clippy::too_many_arguments)]
pub fn cover(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  url: Option<&str>,
  bucket: Size,
  side: f32,
  radius: f32,
  lifted: bool,
) -> Rect {
  let side = side.max(0.0);
  let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
  if !ui.is_rect_visible(rect) {
    return rect;
  }
  if lifted {
    let shadow = Shadow {
      offset: [0, 14],
      blur: 40,
      spread: 0,
      color: Color32::from_black_alpha(150),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
  }
  paint(ui, palette, covers, url, bucket, rect, radius);
  rect
}

/// The cover (or the flat placeholder) painted into `rect`, which the caller has placed.
pub fn paint(
  ui: &Ui,
  palette: &Palette,
  covers: &Covers,
  url: Option<&str>,
  bucket: Size,
  rect: Rect,
  radius: f32,
) {
  match url.and_then(|url| covers.get(url, bucket)) {
    Some(texture) => {
      egui::Image::from_texture(&texture)
        .fit_to_exact_size(rect.size())
        .corner_radius(radius)
        .paint_at(ui, rect);
    }
    None => {
      ui.painter().rect_filled(rect, radius, palette.raised);
    }
  }
}

/// The room kept round the big image.
const MARGIN: f32 = 40.0;
/// How long the save's answer stays at the bottom of the view.
const STATUS_FOR: f64 = 4.0;
/// The original is only asked for after this long when the largest size does not come.
const FALLBACK_AFTER: f64 = 3.0;

type Saving = Arc<Mutex<Option<Result<PathBuf, String>>>>;

/// The picture being shown big.
#[derive(Clone)]
struct Viewing {
  url: String,
  name: String,
  opened: f64,
  saving: Option<Saving>,
  status: Option<(String, f64)>,
}

fn viewing_id() -> Id {
  Id::unique("image-viewing")
}

/// Shows the picture at `url` big (named `name` for a download). Safe to call every frame it
/// is wanted; the view closes on a click outside the picture or Escape.
pub fn open_image(ctx: &Context, url: &str, name: &str) {
  let opened = ctx.input(|input| input.time);
  ctx.data_mut(|data| {
    data.insert_temp(
      viewing_id(),
      Viewing {
        url: url.to_owned(),
        name: name.to_owned(),
        opened,
        saving: None,
        status: None,
      },
    );
  });
  ctx.request_repaint();
}

/// Whether the big view is open.
#[cfg(test)]
fn image_open(ctx: &Context) -> bool {
  ctx.data(|data| data.get_temp::<Viewing>(viewing_id()).is_some())
}

fn close_image(ctx: &Context) {
  ctx.data_mut(|data| data.remove::<Viewing>(viewing_id()));
  ctx.request_repaint();
}

/// A menu of one line that opens at the pointer on a secondary click on `response`; true when
/// the line was chosen.
fn one_line_menu(response: &Response, palette: &Palette, label: &str, icon: Icon) -> bool {
  let ctx = &response.ctx;
  let id = Popup::default_response_id(response);
  let open = Popup::is_id_open(ctx, id);
  let secondary = response.contains_pointer()
    && ctx.input(|input| input.pointer.button_clicked(PointerButton::Secondary));
  if !open && !secondary {
    return false;
  }
  let command = secondary.then_some(SetOpenCommand::Bool(true));
  let palette = *palette;
  let chosen = Popup::menu(response)
    .open_memory(command)
    .at_pointer_fixed()
    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
    .style(popup_style(palette))
    .gap(2.0)
    .show(|ui| {
      ui.set_width(MENU_WIDTH);
      menu_row(
        ui,
        &palette,
        id.with("line"),
        Some((icon, palette.text_2)),
        label,
        false,
      )
      .clicked()
    });
  let clicked = chosen.is_some_and(|chosen| chosen.inner);
  if clicked {
    Popup::close_id(ctx, id);
  }
  clicked
}

/// The right-click menu of a cover painted into `rect`: "Open image" shows the picture big.
/// Nothing for a cover with no picture. No click sense is taken, so the card around the cover
/// keeps its own clicks.
pub fn image_menu(ui: &Ui, palette: &Palette, rect: Rect, url: Option<&str>, name: &str) {
  let Some(url) = url.filter(|url| !url.is_empty()) else {
    return;
  };
  if !ui.is_rect_visible(rect) {
    return;
  }
  let id = ui
    .scope_id()
    .with(("image-menu", url, rect.min.x as i32, rect.min.y as i32));
  let response = ui.interact(rect, id, Sense::hover());
  if one_line_menu(&response, palette, "Open image", Icon::Expand) {
    open_image(ui.ctx(), url, name);
    // The card under the menu must not also take the click (it would open its page).
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| data.insert_temp(took_click_id(), pass));
  }
}

fn took_click_id() -> Id {
  Id::unique("image-menu-took-click")
}

/// Whether the image menu's line took the click of this pass, so a card around the cover does
/// not also count it as an open.
pub fn menu_took_click(ctx: &Context) -> bool {
  let pass = ctx.cumulative_pass_nr();
  ctx.data(|data| data.get_temp::<u64>(took_click_id())) == Some(pass)
}

/// The text the save's answer shows.
fn saved_text(result: &Result<PathBuf, String>) -> String {
  match result {
    Ok(path) => {
      let file = path.file_name().and_then(|f| f.to_str()).unwrap_or("image");
      let folder = path
        .parent()
        .and_then(|dir| dir.file_name())
        .and_then(|f| f.to_str())
        .unwrap_or("Downloads");
      format!("Saved {file} to {folder}")
    }
    Err(e) => format!("Could not save the image: {e}"),
  }
}

/// Saves the picture on a thread of its own: the largest size when it can be fetched, else the
/// one the view was opened with.
fn start_save(ctx: &Context, covers: &Covers, viewing: &Viewing) -> Saving {
  let slot: Saving = Arc::default();
  let (covers, ctx, slot_out) = (covers.clone(), ctx.clone(), Arc::clone(&slot));
  let (url, name) = (viewing.url.clone(), viewing.name.clone());
  let spawned = std::thread::Builder::new()
    .name("spotagui-save-image".into())
    .spawn(move || {
      let result = covers
        .bytes(&largest_url(&url))
        .or_else(|_| covers.bytes(&url))
        .and_then(|bytes| {
          let dir = crate::egui_ui::dirs::downloads_dir().ok_or("no downloads folder")?;
          save_unique(&dir, &name, &bytes).map_err(|e| e.to_string())
        });
      *slot_out.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
      ctx.request_repaint();
    });
  if let Err(e) = spawned {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Err(e.to_string()));
  }
  slot
}

/// The big image view, drawn over everything once a frame: the picture as large as fits on a
/// dimmed window, a right click on it offers "Download image", a click outside or Escape closes.
pub fn viewer(ctx: &Context, palette: &Palette, covers: &Covers) {
  let Some(mut viewing) = ctx.data(|data| data.get_temp::<Viewing>(viewing_id())) else {
    return;
  };
  let now = ctx.input(|input| input.time);
  if let Some(saving) = viewing.saving.clone() {
    let done = saving.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(result) = done {
      viewing.status = Some((saved_text(&result), now));
      viewing.saving = None;
    }
  }
  let big = largest_url(&viewing.url);
  let texture = covers
    .get(&big, Size::Original)
    .or_else(|| {
      (big != viewing.url && now - viewing.opened > FALLBACK_AFTER)
        .then(|| covers.get(&viewing.url, Size::Original))
        .flatten()
    })
    .or_else(|| covers.get(&viewing.url, Size::Large));
  let screen = ctx.content_rect();
  let inner = screen.shrink(MARGIN);
  let size = match &texture {
    Some(texture) => {
      let natural = texture.size_vec2();
      let scale = (inner.width() / natural.x).min(inner.height() / natural.y);
      natural * scale
    }
    None => {
      let side = inner.width().min(inner.height()).min(480.0);
      vec2(side, side)
    }
  };
  let mut close = false;
  let mut download = false;
  egui::Area::new(Id::unique("image-viewer"))
    .order(egui::Order::Foreground)
    .fixed_pos(screen.min)
    .show(ctx, |ui| {
      let (rect, background) = ui.allocate_exact_size(screen.size(), Sense::click());
      ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(205));
      let mut column = ui.new_child(
        UiBuilder::new()
          .max_rect(inner)
          .layout(Layout::top_down(Align::Center)),
      );
      column.add_space(((inner.height() - size.y) / 2.0).max(0.0));
      let (picture, _) = column.allocate_exact_size(size, Sense::hover());
      ui.painter().add(
        Shadow {
          offset: [0, 18],
          blur: 48,
          spread: 0,
          color: Color32::from_black_alpha(190),
        }
        .as_shape(picture, 10.0),
      );
      match &texture {
        Some(texture) => {
          egui::Image::from_texture(texture)
            .fit_to_exact_size(size)
            .corner_radius(10)
            .paint_at(ui, picture);
        }
        None => {
          ui.painter().rect_filled(picture, 10.0, palette.raised);
        }
      }
      // Registered after the background, so a click on the picture never reaches it.
      let on_picture = ui.interact(picture, viewing_id().with("picture"), Sense::click());
      download = one_line_menu(&on_picture, palette, "Download image", Icon::Down);
      close = background.clicked() && !download;
      if let Some((text, _)) = &viewing.status {
        let galley = ui
          .painter()
          .layout_no_wrap(text.clone(), style::medium(13.0), palette.text);
        let pill = Rect::from_center_size(
          pos2(screen.center().x, screen.bottom() - 28.0),
          galley.size() + vec2(28.0, 16.0),
        );
        ui.painter()
          .rect_filled(pill, CornerRadius::same(99), palette.popup);
        ui.painter()
          .galley(pill.center() - galley.size() / 2.0, galley, palette.text);
      }
    });
  let menu_open = Popup::is_any_open(ctx);
  let escape = !menu_open && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
  if download && viewing.saving.is_none() {
    viewing.saving = Some(start_save(ctx, covers, &viewing));
    viewing.status = None;
  }
  if let Some((_, at)) = viewing.status {
    if now - at > STATUS_FOR {
      viewing.status = None;
    } else {
      ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
  }
  if viewing.saving.is_some() {
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
  }
  if close || escape {
    close_image(ctx);
  } else {
    ctx.data_mut(|data| data.insert_temp(viewing_id(), viewing));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn frame(ctx: &Context, events: Vec<egui::Event>) {
    let input = egui::RawInput {
      screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
      events,
      ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
      viewer(ui.ctx(), &Palette::NEUTRAL, &Covers::off());
    });
    output.textures_delta.clear();
  }

  #[test]
  fn the_big_view_opens_and_escape_closes_it() {
    let ctx = Context::default();
    style::install(&ctx);
    assert!(!image_open(&ctx));
    open_image(&ctx, "https://i.scdn.co/image/abc", "Night");
    assert!(image_open(&ctx));
    frame(&ctx, vec![]);
    assert!(image_open(&ctx), "a frame alone leaves it open");
    frame(
      &ctx,
      vec![egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
      }],
    );
    assert!(!image_open(&ctx));
  }

  #[test]
  fn a_click_outside_the_picture_closes_the_view_and_one_on_it_does_not() {
    let ctx = Context::default();
    style::install(&ctx);
    let click = |at| {
      vec![
        egui::Event::PointerMoved(at),
        egui::Event::PointerButton {
          pos: at,
          button: PointerButton::Primary,
          pressed: true,
          modifiers: Modifiers::NONE,
        },
        egui::Event::PointerButton {
          pos: at,
          button: PointerButton::Primary,
          pressed: false,
          modifiers: Modifiers::NONE,
        },
      ]
    };
    open_image(&ctx, "https://i.scdn.co/image/abc", "Night");
    frame(&ctx, vec![]);
    // The placeholder is a 480 square in the middle of an 800 x 600 window.
    frame(&ctx, click(pos2(400.0, 300.0)));
    assert!(image_open(&ctx), "a click on the picture keeps it open");
    frame(&ctx, click(pos2(5.0, 5.0)));
    assert!(!image_open(&ctx));
  }

  #[test]
  fn the_save_text_names_the_file_and_the_folder_or_the_error() {
    let saved = saved_text(&Ok(PathBuf::from("/home/u/Downloads/Night-1.jpg")));
    assert_eq!(saved, "Saved Night-1.jpg to Downloads");
    assert_eq!(
      saved_text(&Err("disk full".into())),
      "Could not save the image: disk full"
    );
  }
}
