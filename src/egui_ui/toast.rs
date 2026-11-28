//! The toast: what the engine says happened ("Added to playlist", an error) as a small pill
//! centred over the content area, just above the player bar. It sits in its own layer above the
//! pages and below the menus, takes no pointer input and shifts no layout. It fades in and out in
//! 150 ms; the message lives as long as the engine keeps it (its TTL), and a new message replaces
//! the one shown. Loading messages are not toasts: the strip's sync pill says "Loading…".

use super::link::Command;
use super::model::StatusView;
use super::style::Palette;
use eframe::egui::{
  self, pos2, Align2, Area, Color32, Context, CornerRadius, Frame, Id, Margin, Order, RichText,
  Stroke,
};

/// How long the pill takes to fade in or out.
const FADE: f32 = 0.15;
/// The widest the text may get before it wraps.
const MAX_TEXT: f32 = 460.0;
/// The gap between the pill and the bar under it.
pub const BAR_GAP: f32 = 14.0;

/// The text to show now and whether it is an error: the engine's status message (not a loading
/// one), else its live API error.
pub fn current(status: &StatusView) -> Option<(String, bool)> {
  if let Some(message) = status.message.as_deref().filter(|text| !text.is_empty()) {
    return Some((message.to_owned(), status.is_error));
  }
  (!status.api_error.is_empty()).then(|| (status.api_error.clone(), true))
}

/// A notice the window itself raises (the engine knows nothing of it): a line and, when there is
/// something to take back or force, one button that sends commands.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
  pub text: String,
  /// The button's label and what it sends.
  pub action: Option<(String, Vec<Command>)>,
}

impl Notice {
  pub fn plain(text: impl Into<String>) -> Notice {
    Notice {
      text: text.into(),
      action: None,
    }
  }
}

/// How long a notice with a button stays up.
const NOTICE_SECS: f64 = 7.0;

#[derive(Default)]
pub struct Toast {
  shown: Option<(String, bool)>,
  /// The window's own notice and the time it ends; it takes the pill over the engine's line.
  notice: Option<(Notice, f64)>,
}

impl Toast {
  /// Raises a notice of the window's own (it replaces the one shown).
  pub fn raise(&mut self, ctx: &Context, notice: Notice) {
    let until = ctx.input(|input| input.time) + NOTICE_SECS;
    self.notice = Some((notice, until));
  }

  /// Draws the toast with its bottom edge centred on `at`; call once per frame. Returns what the
  /// notice's button sent, when it was pressed.
  pub fn show(
    &mut self,
    ctx: &Context,
    palette: &Palette,
    status: &StatusView,
    at: egui::Pos2,
  ) -> Vec<Command> {
    let now = ctx.input(|input| input.time);
    if self.notice.as_ref().is_some_and(|(_, until)| *until <= now) {
      self.notice = None;
    }
    if let Some((notice, until)) = self.notice.clone() {
      ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.0)));
      let mut sent = Vec::new();
      Area::new(Id::unique("toast-notice"))
        .order(Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(at)
        .show(ctx, |ui| {
          ui.set_max_width(MAX_TEXT);
          Frame::new()
            .fill(palette.popup)
            .stroke(Stroke::new(1.0, palette.hairline))
            .corner_radius(CornerRadius::same(99))
            .inner_margin(Margin::symmetric(16, 9))
            .show(ui, |ui| {
              ui.horizontal(|ui| {
                ui.add(
                  egui::Label::new(
                    RichText::new(&notice.text)
                      .font(super::style::regular(13.0))
                      .color(palette.text),
                  )
                  .selectable(false),
                );
                if let Some((label, commands)) = &notice.action {
                  let button = ui.add(
                    egui::Label::new(
                      RichText::new(label)
                        .font(super::style::semibold(13.0))
                        .color(palette.accent),
                    )
                    .selectable(false)
                    .sense(egui::Sense::click()),
                  );
                  if button
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                  {
                    sent = commands.clone();
                  }
                }
              });
            });
        });
      if !sent.is_empty() {
        self.notice = None;
      }
      return sent;
    }
    self.show_status(ctx, palette, status, at);
    Vec::new()
  }

  fn show_status(&mut self, ctx: &Context, palette: &Palette, status: &StatusView, at: egui::Pos2) {
    let want = current(status);
    let visible = want.is_some();
    if let Some(want) = want {
      if self.shown.as_ref() != Some(&want) {
        self.shown = Some(want);
      }
    }
    let amount = ctx.animate_bool_with_time(Id::unique("toast-fade"), visible, FADE);
    if amount <= 0.0 && !visible {
      self.shown = None;
      return;
    }
    let Some((text, error)) = &self.shown else {
      return;
    };
    let colour = if *error { palette.error } else { palette.text };
    Area::new(Id::unique("toast"))
      .order(Order::Middle)
      .pivot(Align2::CENTER_BOTTOM)
      .fixed_pos(pos2(at.x, at.y + (1.0 - amount) * 6.0))
      .interactable(false)
      .show(ctx, |ui| {
        ui.multiply_opacity(amount);
        ui.set_max_width(MAX_TEXT);
        Frame::new()
          .fill(palette.popup)
          .stroke(Stroke::new(1.0, palette.hairline))
          .corner_radius(CornerRadius::same(99))
          .inner_margin(Margin::symmetric(16, 9))
          .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(110),
          })
          .show(ui, |ui| {
            ui.add(
              egui::Label::new(
                RichText::new(text)
                  .font(super::style::regular(13.0))
                  .color(colour),
              )
              .selectable(false),
            );
          });
      });
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn status(message: Option<&str>, error: bool, api: &str) -> StatusView {
    StatusView {
      message: message.map(str::to_owned),
      is_error: error,
      api_error: api.to_owned(),
      ..StatusView::default()
    }
  }

  #[test]
  fn the_engines_message_is_the_toast_and_an_error_is_marked() {
    assert_eq!(
      current(&status(Some("Added to Mix"), false, "")),
      Some(("Added to Mix".into(), false))
    );
    assert_eq!(
      current(&status(Some("Could not add"), true, "")),
      Some(("Could not add".into(), true))
    );
  }

  #[test]
  fn with_no_message_a_live_api_error_stays_up_as_an_error() {
    assert_eq!(
      current(&status(None, false, "No network")),
      Some(("No network".into(), true))
    );
    assert_eq!(current(&status(None, false, "")), None);
    assert_eq!(current(&status(Some(""), false, "")), None);
  }

  /// One frame at `time`; returns the toast's layer rectangle, when it is drawn.
  fn frame(ctx: &Context, toast: &mut Toast, status: &StatusView, time: f64) -> Option<egui::Rect> {
    let input = egui::RawInput {
      screen_rect: Some(egui::Rect::from_min_size(
        pos2(0.0, 0.0),
        egui::vec2(800.0, 600.0),
      )),
      time: Some(time),
      ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
      toast.show(ui.ctx(), &Palette::NEUTRAL, status, pos2(400.0, 500.0));
    });
    output.textures_delta.clear();
    ctx.memory(|memory| memory.area_rect(Id::unique("toast")))
  }

  #[test]
  fn the_toast_sits_centred_above_its_anchor_fades_in_and_is_gone_after_fading_out() {
    let ctx = Context::default();
    super::super::style::install(&ctx);
    let mut toast = Toast::default();
    let on = status(Some("Saved"), false, "");
    frame(&ctx, &mut toast, &on, 0.0);
    let rect = frame(&ctx, &mut toast, &on, 0.5).expect("drawn");
    assert!((rect.center().x - 400.0).abs() < 1.0, "{rect:?}");
    assert!(rect.bottom() <= 500.5, "above the anchor: {rect:?}");
    let off = status(None, false, "");
    frame(&ctx, &mut toast, &off, 1.0);
    frame(&ctx, &mut toast, &off, 1.4);
    frame(&ctx, &mut toast, &off, 1.8);
    assert!(toast.shown.is_none(), "the text is dropped once faded out");
  }
}
