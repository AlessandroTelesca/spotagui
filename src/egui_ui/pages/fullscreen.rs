//! The fullscreen ambient view (the mock's `.amb`): the Glow visualizer's scene over the whole
//! window, the cover with title, artist and a thin progress bar at the bottom, the clock in the
//! middle (it moves up and shrinks when the three-line lyric stack takes the middle), and a row
//! of pills at the top right that fade away with the pointer after 2.5 s of rest.
//!
//! The window goes really fullscreen on the output it is on: entering sends
//! `Fullscreen(true)`, leaving `Fullscreen(false)` unless the window was fullscreen before. The
//! view is a mode of the window, not a page: the history never sees it.

use super::lyrics::{situation, timing, Env as LyricsEnv, Situation};
use super::visualizer::{self, Env as VizEnv};
use crate::egui_ui::cache::{Covers, Size};
use crate::egui_ui::model::{NowPlaying, Snapshot};
use crate::egui_ui::settings::VizStyle;
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::paint_cover;
use chrono::{NaiveDateTime, Timelike};
use eframe::egui::{
  pos2, vec2, Align, Align2, Color32, Context, CornerRadius, CursorIcon, Label, Layout, Pos2, Rect,
  RichText, Sense, Ui, UiBuilder, ViewportCommand,
};
use eframe::epaint::Shadow;
use std::time::{Duration, Instant};

/// The mock's idle time: after this long without the pointer moving, the controls and the
/// pointer go away (`ambWake`).
pub const IDLE_SECS: f64 = 2.5;
/// The controls' fade (`.amb .ctrls { transition: opacity .5s }`).
const CONTROLS_FADE: f32 = 0.5;
/// The clock's glide between the middle and the top (`.9s`).
const CLOCK_GLIDE: f32 = 0.9;
/// The cover's fade on a new track (`.layer`).
const COVER_FADE: f64 = 0.8;
/// The card's cover and the gap after it.
const COVER_SIDE: f32 = 110.0;
const COVER_GAP: f32 = 20.0;

/// The view of the window's mode, and what it remembers between frames.
#[derive(Default)]
pub struct Fullscreen {
  on: bool,
  /// The window was fullscreen before the view began: leaving leaves it so.
  was_fullscreen: bool,
  /// The window has reported being fullscreen since the view began.
  confirmed: bool,
  /// The input time of the last pointer movement.
  woke: Option<f64>,
  /// Where the pointer was at the last frame.
  pointer: Option<Pos2>,
  /// The controls and the pointer are hidden this frame.
  idle: bool,
  scene: visualizer::State,
  clock: bool,
  lyrics: bool,
  started: bool,
  track: Option<String>,
  cover: CoverFade,
}

impl Fullscreen {
  pub fn is_on(&self) -> bool {
    self.on
  }

  /// Takes the window fullscreen (unless it already is) and starts the view.
  pub fn enter(&mut self, ctx: &Context) {
    if self.on {
      return;
    }
    self.was_fullscreen = ctx.input(|input| input.viewport().fullscreen) == Some(true);
    self.on = true;
    self.confirmed = self.was_fullscreen;
    self.woke = None;
    self.pointer = None;
    self.started = false;
    self.track = None;
    self.cover = CoverFade::default();
    self.scene.enter();
    self.clock = true;
    self.lyrics = true;
    if !self.was_fullscreen {
      ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
    }
  }

  /// Ends the view and puts the window back as it was.
  pub fn leave(&mut self, ctx: &Context) {
    if !self.on {
      return;
    }
    self.on = false;
    if !self.was_fullscreen {
      ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
    }
  }

  /// The controls and the pointer are hidden (the last frame's answer).
  #[cfg(test)]
  fn idle(&self) -> bool {
    self.idle
  }

  /// One frame of the view over the whole of `ui`.
  pub fn show(
    &mut self,
    ui: &mut Ui,
    view: &Snapshot,
    covers: &Covers,
    lyrics: &LyricsEnv,
    viz: &VizEnv,
    at: Instant,
  ) {
    let ctx = ui.ctx().clone();
    let time = ui.input(|input| input.time);
    // The window was taken out of fullscreen from outside (the compositor, a window key): the
    // mock does the same on `fullscreenchange`.
    match ctx.input(|input| input.viewport().fullscreen) {
      Some(true) => self.confirmed = true,
      Some(false) if self.confirmed && !self.was_fullscreen => {
        self.on = false;
        return;
      }
      _ => {}
    }
    let pointer = ui.input(|input| input.pointer.latest_pos());
    let moved = pointer != self.pointer
      || ui.input(|input| input.pointer.any_pressed() || input.pointer.any_click());
    self.pointer = pointer;
    if moved || self.woke.is_none() {
      self.woke = Some(time);
    }
    let woke = self.woke.unwrap_or(time);
    self.idle = is_idle(woke, time);
    if self.idle {
      ctx.set_cursor_icon(CursorIcon::None);
    } else {
      ctx.request_repaint_after(Duration::from_secs_f64(
        (IDLE_SECS - (time - woke)).max(0.0),
      ));
    }

    let area = ui.max_rect();
    let item = view.playback.item.as_ref();
    let key = item.map(|item| item.uri.clone().unwrap_or_else(|| item.title.clone()));
    if self.started && key != self.track {
      self.scene.reset_stack();
    }
    self.track = key;
    self
      .cover
      .set(item.and_then(|item| item.image_url.as_deref()), time);
    self.started = true;

    ui.scope_builder(UiBuilder::new().id_salt("fullscreen-view"), |ui| {
      ui.style_mut().interaction.selectable_labels = false;
      ui.painter().rect_filled(area, 0.0, Color32::BLACK);
      let palette = lyrics.track.unwrap_or(Palette::NEUTRAL);
      let env = VizEnv {
        slot: viz.slot,
        style: VizStyle::Glow,
        synthetic: viz.synthetic,
      };
      let fs = (area.height() * 0.065)
        .min(area.width() * 0.07)
        .clamp(16.0, 64.0);
      let scene = visualizer::scene(
        ui,
        view,
        &mut self.scene,
        covers,
        lyrics,
        &env,
        at,
        area,
        area,
        fs,
        self.lyrics,
      );

      let stacked = self.lyrics && situation(view) == Situation::Synced;
      if self.clock {
        self.clock_block(ui, &palette, area, stacked);
      }
      let opacity =
        ctx.animate_bool_with_time(ui.scope_id().with("controls"), !self.idle, CONTROLS_FADE);
      if let Some(item) = item {
        self.card(ui, &palette, covers, area, item, view, at, time, opacity);
      }
      if opacity > 0.01 {
        self.controls(ui, &palette, area, opacity);
      }
      scene.request_repaint(&ctx);
    });
    if self.cover.fading(time) {
      ctx.request_repaint();
    }
    // The clock changes once a minute: one wake-up, aimed at the next minute.
    ctx.request_repaint_after(
      until_next_minute(chrono::Local::now().naive_local()) + Duration::from_millis(50),
    );
  }

  /// The time and the date: in the middle, or at 13% of the height when the stack takes the middle.
  fn clock_block(&self, ui: &mut Ui, palette: &Palette, area: Rect, stacked: bool) {
    let t = ui.ctx().animate_bool_with_time_and_easing(
      ui.scope_id().with("clock-glide"),
      stacked,
      CLOCK_GLIDE,
      timing::ease,
    );
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let time_size = lerp(
      140.0f32.min(area.width() * 0.13),
      60.0f32.min(area.width() * 0.10),
    );
    let date_size = lerp(21.0, 13.3);
    let (time_text, date_text) = clock_text(chrono::Local::now().naive_local());
    let time_font = style::semibold(time_size);
    let date_font = style::regular(date_size);
    // The time has `line-height: 1`: a slot exactly its size tall, the glyphs centred in it.
    let date_height = ui
      .painter()
      .layout_no_wrap(date_text.clone(), date_font.clone(), palette.text_2)
      .size()
      .y;
    let height = time_size + date_height;
    let middle = area.top() + area.height() * lerp(0.5, 0.13);
    let rect = Rect::from_min_size(
      pos2(area.left(), middle - height / 2.0),
      vec2(area.width(), height),
    );
    let mut clock = ui.new_child(
      UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::top_down(Align::Center)),
    );
    clock.spacing_mut().item_spacing.y = 0.0;
    let (slot, _) = clock.allocate_exact_size(vec2(area.width(), time_size), Sense::hover());
    clock.painter().text(
      slot.center(),
      Align2::CENTER_CENTER,
      time_text,
      time_font,
      palette.text,
    );
    clock.add(Label::new(
      RichText::new(date_text)
        .font(date_font)
        .color(palette.text_2),
    ));
  }

  /// The cover, title, artist and progress bar, centred at the bottom (`.amb .card`).
  #[allow(clippy::too_many_arguments)]
  fn card(
    &self,
    ui: &mut Ui,
    palette: &Palette,
    covers: &Covers,
    area: Rect,
    item: &NowPlaying,
    view: &Snapshot,
    at: Instant,
    time: f64,
    controls: f32,
  ) {
    let width = 640.0f32.min(area.width() - 32.0).max(120.0);
    let rect = Rect::from_min_size(
      pos2(
        area.center().x - width / 2.0,
        area.bottom() - area.height() * 0.06 - COVER_SIDE,
      ),
      vec2(width, COVER_SIDE),
    );
    let mut card = ui.new_child(
      UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::left_to_right(Align::Center)),
    );
    card.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let (side, _) = card.allocate_exact_size(vec2(COVER_SIDE, COVER_SIDE), Sense::hover());
    card.painter().add(
      Shadow {
        offset: [0, 22],
        blur: 44,
        spread: 0,
        color: Color32::from_black_alpha(0xdd),
      }
      .as_shape(side, 18.0),
    );
    paint_cover(
      &card,
      palette,
      covers,
      self.cover.from.as_deref(),
      Size::Large,
      side,
      18.0,
    );
    let mut layer = card.new_child(UiBuilder::new().max_rect(side));
    layer.set_opacity(self.cover.progress(time));
    paint_cover(
      &layer,
      palette,
      covers,
      self.cover.shown.as_deref(),
      Size::Large,
      side,
      18.0,
    );
    card.add_space(COVER_GAP);
    let text = vec2(card.available_width(), COVER_SIDE);
    card.allocate_ui_with_layout(text, Layout::top_down(Align::Min), |ui| {
      ui.spacing_mut().item_spacing.y = 0.0;
      // Two lines of about 1.2 x their size, a gap and the bar, centred on the cover.
      ui.add_space((COVER_SIDE - (27.0 + 19.0) * 1.2 - 14.0 - 5.0) / 2.0);
      ui.add(
        Label::new(
          RichText::new(&item.title)
            .font(style::semibold(27.0))
            .color(palette.text),
        )
        .truncate(),
      );
      let artists = item.artists.join(", ");
      ui.add(
        Label::new(
          RichText::new(artists)
            .font(style::regular(19.0))
            .color(Color32::from_white_alpha(0xb3)),
        )
        .truncate(),
      );
      ui.add_space(14.0);
      let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
      // The bar goes with the controls.
      ui.set_opacity(controls);
      let round = CornerRadius::same(99);
      ui.painter().rect_filled(bar, round, palette.track);
      let done = if item.duration_ms == 0 {
        0.0
      } else {
        (view.position_now(at) as f32 / item.duration_ms as f32).clamp(0.0, 1.0)
      };
      let mut filled = bar;
      filled.set_width(bar.width() * done);
      ui.painter().rect_filled(filled, round, palette.highlight);
    });
  }

  /// The pills at the top right: Clock and Lyrics switch their parts, Close leaves. The mock's
  /// "Fullscreen" pill has no job here: the view is the window's fullscreen already.
  fn controls(&mut self, ui: &mut Ui, palette: &Palette, area: Rect, opacity: f32) {
    let rect = Rect::from_min_max(
      pos2(area.left(), area.top() + 16.0),
      pos2(area.right() - 18.0, area.top() + 16.0 + 32.0),
    );
    let mut row = ui.new_child(
      UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Min)),
    );
    row.set_opacity(opacity);
    row.spacing_mut().item_spacing.x = 8.0;
    if pill(&mut row, palette, "Close", true, "close") {
      let ctx = row.ctx().clone();
      self.leave(&ctx);
    }
    self.lyrics ^= pill(&mut row, palette, "Lyrics", self.lyrics, "lyrics");
    self.clock ^= pill(&mut row, palette, "Clock", self.clock, "clock");
  }
}

/// `.pill`: a dark capsule, 32 tall. Returns whether it was clicked.
fn pill(ui: &mut Ui, palette: &Palette, label: &str, on: bool, id: &str) -> bool {
  let font = style::medium(12.3);
  let galley = ui
    .painter()
    .layout_no_wrap(label.to_owned(), font.clone(), palette.text);
  let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 26.0, 32.0), Sense::hover());
  let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
  let fill = if response.hovered() { 0xd0 } else { 0xa0 };
  ui.painter().rect_filled(
    rect,
    CornerRadius::same(99),
    Color32::from_black_alpha(fill),
  );
  let colour = if on { palette.text } else { palette.text_2 };
  ui.painter()
    .text(rect.center(), Align2::CENTER_CENTER, label, font, colour);
  response.clicked()
}

/// The pointer has rested for the mock's idle time.
fn is_idle(woke: f64, now: f64) -> bool {
  now - woke >= IDLE_SECS
}

/// The clock's two lines: `HH:MM` and the long date (the mock's `en-GB` weekday, day, month).
fn clock_text(now: NaiveDateTime) -> (String, String) {
  (
    now.format("%H:%M").to_string(),
    now.format("%A %-d %B").to_string(),
  )
}

/// How long until the minute changes.
fn until_next_minute(now: NaiveDateTime) -> Duration {
  let into = Duration::new(u64::from(now.second()), now.nanosecond().min(999_999_999));
  Duration::from_secs(60) - into
}

/// The cover shown and the one it replaces, fading over `COVER_FADE`.
#[derive(Default)]
struct CoverFade {
  shown: Option<String>,
  from: Option<String>,
  since: Option<f64>,
  set: bool,
}

impl CoverFade {
  fn set(&mut self, url: Option<&str>, time: f64) {
    if self.set && self.shown.as_deref() == url {
      return;
    }
    // The first cover of the view is there at once.
    self.since = self.set.then_some(time);
    self.set = true;
    self.from = self.shown.take();
    self.shown = url.map(str::to_owned);
  }

  /// 0 to 1: how far the new cover has come in.
  fn progress(&self, time: f64) -> f32 {
    self.since.map_or(1.0, |since| {
      ((time - since) / COVER_FADE).clamp(0.0, 1.0) as f32
    })
  }

  fn fading(&self, time: f64) -> bool {
    self.progress(time) < 1.0
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::model::{NowPlaying, PlaybackView};
  use crate::egui_ui::viz::VizSlot;
  use chrono::NaiveDate;
  use eframe::egui::{Event, PointerButton, RawInput, ViewportId, ViewportInfo};
  use std::sync::Arc;

  fn at(h: u32, m: u32, s: u32, milli: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 27)
      .unwrap()
      .and_hms_milli_opt(h, m, s, milli)
      .unwrap()
  }

  fn playing(playing: bool) -> Snapshot {
    let mut view = Snapshot::default();
    view.playback = Arc::new(PlaybackView {
      item: Some(NowPlaying {
        title: "Song".into(),
        artists: vec!["Band".into()],
        duration_ms: 60_000,
        is_playing: playing,
        ..NowPlaying::default()
      }),
      ..PlaybackView::default()
    });
    view
  }

  /// One frame of the view in `ctx` at input time `time`; returns whether it wants a repaint
  /// sooner than `soon` (the clock's wake-up is a minute away).
  fn frame(
    ctx: &Context,
    fullscreen: &mut Fullscreen,
    view: &Snapshot,
    slot: &VizSlot,
    time: f64,
    events: Vec<Event>,
  ) -> bool {
    let input = RawInput {
      screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0))),
      time: Some(time),
      events,
      ..Default::default()
    };
    let covers = Covers::off();
    let lyrics = LyricsEnv {
      track: None,
      offset_ms: 0,
    };
    let viz = VizEnv {
      slot,
      style: VizStyle::Bars,
      synthetic: None,
    };
    let mut output = ctx.run_ui(input, |ui| {
      if fullscreen.is_on() {
        fullscreen.show(ui, view, &covers, &lyrics, &viz, Instant::now());
      }
    });
    output.textures_delta.clear();
    output
      .viewport_output
      .values()
      .any(|v| v.repaint_delay < Duration::from_secs(5))
  }

  /// The viewport commands one frame sent while `act` ran in it, with the window reporting
  /// `fullscreen` as its state.
  fn commands(
    ctx: &Context,
    fullscreen: Option<bool>,
    act: impl FnOnce(&Context),
  ) -> Vec<ViewportCommand> {
    let mut info = ViewportInfo::default();
    info.fullscreen = fullscreen;
    let input = RawInput {
      viewports: std::iter::once((ViewportId::ROOT, info)).collect(),
      ..Default::default()
    };
    let mut act = Some(act);
    let mut output = ctx.run_ui(input, |ui| act.take().unwrap()(ui.ctx()));
    output.textures_delta.clear();
    let mut sent = output.viewport_output[&ViewportId::ROOT].commands.clone();
    sent.retain(|command| matches!(command, ViewportCommand::Fullscreen(_)));
    sent
  }

  #[test]
  fn entering_takes_the_window_fullscreen_and_leaving_gives_it_back() {
    let ctx = Context::default();
    let mut view = Fullscreen::default();
    let sent = commands(&ctx, Some(false), |ctx| view.enter(ctx));
    assert!(view.is_on());
    assert!(
      matches!(sent[..], [ViewportCommand::Fullscreen(true)]),
      "{sent:?}"
    );
    let sent = commands(&ctx, Some(true), |ctx| view.leave(ctx));
    assert!(!view.is_on());
    assert!(matches!(sent[..], [ViewportCommand::Fullscreen(false)]));
  }

  #[test]
  fn a_window_that_was_fullscreen_stays_so_when_the_view_ends() {
    let ctx = Context::default();
    let mut view = Fullscreen::default();
    let sent = commands(&ctx, Some(true), |ctx| view.enter(ctx));
    assert!(view.is_on());
    assert!(sent.is_empty(), "already fullscreen: nothing to ask");
    let sent = commands(&ctx, Some(true), |ctx| view.leave(ctx));
    assert!(!view.is_on());
    assert!(sent.is_empty(), "it was fullscreen before: leave it so");
  }

  #[test]
  fn the_controls_hide_after_the_mocks_idle_time_and_come_back_with_the_pointer() {
    assert!(!is_idle(10.0, 12.49));
    assert!(is_idle(10.0, 12.5));
    let ctx = Context::default();
    style::install(&ctx);
    let slot = VizSlot::default();
    let mut view = Fullscreen::default();
    view.enter(&ctx);
    let snapshot = playing(false);
    frame(&ctx, &mut view, &snapshot, &slot, 1.0, vec![]);
    assert!(!view.idle(), "the view opens with its controls");
    frame(&ctx, &mut view, &snapshot, &slot, 3.0, vec![]);
    assert!(!view.idle());
    frame(&ctx, &mut view, &snapshot, &slot, 3.6, vec![]);
    assert!(view.idle());
    // The pointer moves: the controls are back.
    frame(
      &ctx,
      &mut view,
      &snapshot,
      &slot,
      4.0,
      vec![Event::PointerMoved(pos2(100.0, 100.0))],
    );
    assert!(!view.idle());
    frame(
      &ctx,
      &mut view,
      &snapshot,
      &slot,
      6.6,
      vec![Event::PointerButton {
        pos: pos2(100.0, 100.0),
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
      }],
    );
    assert!(!view.idle(), "a click wakes it too");
  }

  #[test]
  fn the_clock_reads_hours_and_minutes_with_the_long_date() {
    assert_eq!(
      clock_text(at(7, 5, 30, 0)),
      ("07:05".to_owned(), "Friday 27 November".to_owned())
    );
    assert_eq!(clock_text(at(23, 59, 59, 999)).0, "23:59");
    assert_eq!(clock_text(at(0, 0, 0, 0)).0, "00:00");
  }

  #[test]
  fn the_clock_asks_to_be_redrawn_when_the_next_minute_begins() {
    assert_eq!(until_next_minute(at(12, 34, 0, 0)), Duration::from_secs(60));
    assert_eq!(
      until_next_minute(at(12, 34, 56, 250)),
      Duration::from_millis(3750)
    );
    assert_eq!(
      until_next_minute(at(12, 34, 59, 999)),
      Duration::from_millis(1)
    );
  }

  #[test]
  fn the_view_says_it_is_watched_while_it_draws() {
    let ctx = Context::default();
    style::install(&ctx);
    let slot = VizSlot::default();
    let mut view = Fullscreen::default();
    view.enter(&ctx);
    assert!(!slot.watched(Instant::now()));
    frame(&ctx, &mut view, &playing(true), &slot, 1.0, vec![]);
    assert!(slot.watched(Instant::now()));
  }

  #[test]
  fn a_paused_settled_view_asks_for_no_repaint_but_the_clock_and_a_playing_one_does() {
    let ctx = Context::default();
    style::install(&ctx);
    let slot = VizSlot::default();
    let mut view = Fullscreen::default();
    view.enter(&ctx);
    let paused = playing(false);
    // Let the controls' fade, the colours and the levels settle, and the idle wake-up pass.
    let mut soon = true;
    for k in 0..400 {
      soon = frame(
        &ctx,
        &mut view,
        &paused,
        &slot,
        1.0 + f64::from(k) * 0.05,
        vec![],
      );
    }
    assert!(view.idle());
    assert!(!soon, "only the clock's minute wake-up is left");
    assert!(frame(&ctx, &mut view, &playing(true), &slot, 30.0, vec![]));
  }

  #[test]
  fn the_first_cover_is_there_at_once_and_a_new_one_fades_in_over_it() {
    let mut fade = CoverFade::default();
    fade.set(Some("a"), 5.0);
    assert!(!fade.fading(5.0));
    fade.set(Some("a"), 6.0);
    assert!(!fade.fading(6.0));
    fade.set(Some("b"), 7.0);
    assert!(fade.fading(7.1));
    assert_eq!(fade.from.as_deref(), Some("a"));
    assert!(!fade.fading(7.0 + COVER_FADE));
  }
}
