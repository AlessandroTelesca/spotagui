//! Preferences: the mock's right-hand sheet (`.sheet#prefs`, opened by the gear button and the
//! "Open preferences" command, closed by its X or Escape). It lays the settings out in the mock's
//! sections: Playback (the Soloist setup with the engine and its quality), Cache, Appearance and
//! Keys, plus the integrations the engine has switches for. Every control writes at once through
//! the same commands the rest of the window uses; nothing here reads or holds engine state, it
//! draws what the snapshot's views say.

pub mod audio;
pub mod colour;
mod dropdown;

use super::keys::Cmd;
use super::link::Command;
use super::model::{RowValue, SettingRow, Snapshot};
use super::nav::Page;
use super::pages::{lyrics_sync, lyrics_timing};
use super::settings::{Colouring, VizSmoothing, VizStyle};
use super::shell::BAR_HEIGHT;
use super::soloist;
use super::style::{self, Palette};
use super::theme::Resolved;
use super::widgets::prefs::{self, Note, Pill, Tone};
use super::widgets::{Icon, IconButton, Slide, Slider, Tone as ButtonTone};
use crate::core::action::{Action, SettingInput};
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, pos2, vec2, Area, Color32, Context, Frame, Id, LayerId, Margin, Order, PointerButton,
  Popup, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
};

/// `.sheet`: `width:min(440px,100%)`, padding 20 24 28, sliding in over 0.28 s.
const WIDTH: f32 = 440.0;
const PAD_X: f32 = 24.0;
const PAD_TOP: f32 = 20.0;
const PAD_BOTTOM: f32 = 28.0;
const SLIDE_SECONDS: f32 = 0.28;

/// What the sheet remembers between frames.
#[derive(Default)]
pub struct State {
  pub open: bool,
  /// What is typed into the Soloist key field; dropped when the sheet closes.
  pub soloist: soloist::State,
  /// No engine: the cache sizes are made up instead of measured.
  pub demo: bool,
  /// spotagui's own caches: where they are and their caps. Set once at start.
  pub own: audio::Own,
  probe: audio::Probe,
  /// The sheet's scroll goes back to the top on the next frame (it was just opened).
  to_top: bool,
  /// A click that began beside the sheet while a list was open or the key field was edited:
  /// it belongs to them, so its release does not close the sheet.
  press_blocked: bool,
  press_down: bool,
}

impl State {
  /// Opens the sheet and measures the cache folders (off this thread) for its Cache section.
  pub fn open(&mut self, ctx: &Context) {
    if self.open {
      return;
    }
    self.open = true;
    self.to_top = true;
    if self.demo {
      self.probe.set(audio::Sizes {
        librespot: Some(1_288_490_189),
        soloist: Some(1_610_612_736),
        covers: Some(190_840_832),
        pages: Some(14_680_064),
      });
    } else {
      self.probe.start(ctx, audio::Folders::engine(&self.own));
    }
    ctx.request_repaint();
  }

  /// Closes the sheet; a key typed into the Soloist field does not outlive it.
  pub fn close(&mut self, ctx: &Context) {
    self.open = false;
    self.soloist = soloist::State::default();
    ctx.request_repaint();
  }

  pub fn toggle(&mut self, ctx: &Context) {
    if self.open {
      self.close(ctx);
    } else {
      self.open(ctx);
    }
  }

  /// The Soloist key field is being edited, so Escape must only leave the field.
  pub fn editing(&self) -> bool {
    self.open && self.soloist.editing()
  }
}

/// What the sheet reads besides the snapshot: spotagui's own settings and the open page (its
/// cover is one of the colouring's sources).
pub struct Env<'a> {
  pub colouring: Colouring,
  pub lyrics_offset_ms: i64,
  pub viz_style: VizStyle,
  pub smoothing: VizSmoothing,
  pub page: &'a Page,
  /// The Library lists folders first.
  pub folders_first: bool,
  /// Which sources the theme had a palette for this frame.
  pub resolved: Resolved,
}

/// What a frame of the sheet asked for.
#[derive(Default)]
pub struct Out {
  pub commands: Vec<Command>,
  /// Commands of the window itself (the cheat sheet).
  pub asked: Vec<Cmd>,
  /// The X was clicked.
  pub close: bool,
}

/// `SetSetting` with a switch's new value: the engine writes `config.yml` itself.
pub fn set_bool(id: &str, on: bool) -> Command {
  Command::act(Action::SetSetting {
    id: id.to_owned(),
    value: SettingInput::Bool(on),
  })
}

/// The command for the lyrics offset after a step of `delta_ms`.
pub fn offset_step(offset_ms: i64, delta_ms: i64) -> Command {
  Command::LyricsOffset(lyrics_timing::nudged(offset_ms, delta_ms))
}

/// The visualizer segment's raw values.
const BARS: &str = "bars";
const GLOW: &str = "glow";

fn viz_value(style: VizStyle) -> &'static str {
  match style {
    VizStyle::Bars => BARS,
    VizStyle::Glow => GLOW,
  }
}

/// The command for a picked visualizer segment.
pub fn viz_command(raw: &str) -> Command {
  Command::VizStyle(if raw == GLOW {
    VizStyle::Glow
  } else {
    VizStyle::Bars
  })
}

/// The colouring's sources as the theme decided on them this frame (`resolved`: which had a
/// palette), with the names the views carry: the opened page, the playing playlist or album, and
/// the playing track.
pub fn facts<'a>(view: &'a Snapshot, page: &'a Page, resolved: Resolved) -> colour::Facts<'a> {
  let kind = match page {
    Page::Playlist(_) => "playlist",
    Page::Album(_) => "album",
    Page::Artist(_) => "artist",
    Page::Podcast(_) => "podcast",
    _ => "page",
  };
  let playback = &view.playback;
  let context = playback.context_label.as_ref().map_or(
    colour::Named {
      kind: "playlist",
      name: "",
    },
    |(kind, name)| colour::Named { kind, name },
  );
  colour::Facts {
    opened: page
      .target()
      .filter(|_| resolved.opened)
      .map(|target| colour::Named {
        kind,
        name: &target.title,
      }),
    context: resolved.context.then_some(context),
    track: playback
      .item
      .as_ref()
      .filter(|_| resolved.track)
      .map(|item| colour::Named {
        kind: "track",
        name: &item.title,
      }),
  }
}

/// Draws the sheet over the window while it is open or sliding out.
pub fn show(
  ctx: &Context,
  view: &Snapshot,
  state: &mut State,
  palette: &Palette,
  env: &Env,
) -> Out {
  let mut out = Out::default();
  let t = ctx.animate_bool_with_time_and_easing(
    Id::unique("prefs-slide"),
    state.open,
    SLIDE_SECONDS,
    egui::emath::easing::cubic_in_out,
  );
  if t <= 0.0 && !state.open {
    return out;
  }
  let screen = ctx.content_rect();
  if state.open && outside_click(ctx, screen, state) {
    out.close = true;
  }
  let width = WIDTH.min(screen.width());
  // The sheet fills the area above the bottom bar (`.sheet` sits in the mock's stage).
  let height = screen.height() - BAR_HEIGHT;
  // `transform: translateX(105%)` to `none`.
  let x = screen.right() - width + (1.0 - t) * width * 1.05;
  let frame = Frame::new().fill(palette.popup).shadow(Shadow {
    offset: [-30, 0],
    blur: 60,
    spread: 0,
    color: Color32::from_black_alpha(0xaa),
  });
  let sheet_id = Id::unique("prefs-sheet");
  Area::new(sheet_id)
    .order(Order::Middle)
    .fixed_pos(pos2(x, screen.top()))
    .constrain(false)
    .show(ctx, |ui| {
      let shown = frame.show(ui, |ui| {
        ui.set_width(width);
        ui.set_min_height(height);
        // The padding is inside the scrolling part, so the scroll bar sits at the sheet's edge.
        let mut scroll = ScrollArea::vertical()
          .id_salt("prefs-scroll")
          .max_height(height)
          .auto_shrink([false, false]);
        if std::mem::take(&mut state.to_top) {
          scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| {
          let padding = Margin {
            left: PAD_X as i8,
            right: PAD_X as i8,
            top: PAD_TOP as i8,
            bottom: PAD_BOTTOM as i8,
          };
          Frame::new().inner_margin(padding).show(ui, |ui| {
            ui.set_width(width - 2.0 * PAD_X);
            content(ui, view, state, palette, env, &mut out);
          });
        });
      });
      let rect = shown.response.rect;
      ui.painter().vline(
        rect.left() + 0.5,
        rect.y_range(),
        Stroke::new(1.0, palette.hairline),
      );
    });
  // Clicking the scrim must not lift it over the sheet.
  ctx.move_to_top(LayerId::new(Order::Middle, sheet_id));
  out
}

/// A window-sized layer under the sheet and over the window: a click that lands on it is a click
/// beside the sheet, and the pages under it never see it. True when that click should close the
/// sheet. It does not while a dropdown list was open at the start of the frame (the click is the
/// list's own to close) or while the Soloist key field is being edited (the first click only
/// leaves the field, as Escape does, so a typed key is not thrown away by a stray click). A press
/// that began on the sheet (a slider drag) never counts: a click needs its press on the scrim.
fn outside_click(ctx: &Context, screen: Rect, state: &mut State) -> bool {
  let busy = Popup::is_any_open(ctx) || state.editing();
  let scrim = Area::new(Id::unique("prefs-scrim"))
    .order(Order::Middle)
    .fixed_pos(screen.min)
    .constrain(false)
    .show(ctx, |ui| ui.allocate_rect(screen, Sense::click()));
  // The state of the list and the field at the press: the press itself closes the list and takes
  // the focus out of the field, before the release is seen.
  if scrim.inner.is_pointer_button_down_on() && !state.press_down {
    state.press_blocked = busy;
  }
  state.press_down = scrim.inner.is_pointer_button_down_on();
  scrim.inner.clicked_by(PointerButton::Primary) && !state.press_blocked
}

fn content(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  palette: &Palette,
  env: &Env,
  out: &mut Out,
) {
  // `h2`, and the X at the sheet's corner (`.closex`: right 14, top 14, 34 square).
  let sheet = ui.max_rect();
  let corner = Rect::from_min_size(
    pos2(
      sheet.right() + PAD_X - 14.0 - 34.0,
      sheet.top() - PAD_TOP + 14.0,
    ),
    vec2(34.0, 34.0),
  );
  ui.label(
    RichText::new("Preferences")
      .font(style::serif(30.8))
      .color(palette.text),
  );
  // A child of its own: it must not widen the column it hangs over.
  let mut corner_ui = ui.new_child(egui::UiBuilder::new().max_rect(corner));
  let close = IconButton::new(Icon::Close, 34.0, 20.0, ButtonTone::Plain)
    .show(&mut corner_ui, palette, Id::unique("prefs-close"))
    .on_hover_text("Close preferences (Esc)");
  out.close |= close.clicked();
  ui.add_space(6.0);
  prefs::heading(ui, palette, "Playback");
  out
    .commands
    .extend(soloist::show(ui, view, palette, &mut state.soloist));
  if !view.settings.has_soloist {
    // No Soloist build for this system: the built-in player's bitrate is the only quality.
    soloist::quality_section(ui, palette, &view.settings, &mut out.commands);
  }
  prefs::heading(ui, palette, "Audio");
  max_volume_row(ui, palette, &mut out.commands);
  if let Some(row) = &view.prefs.normalize_volume {
    switch_row(ui, palette, row, &[], &mut out.commands);
  }
  prefs::heading(ui, palette, "Cache");
  cache_rows(ui, view, state, palette, &mut out.commands);
  prefs::heading(ui, palette, "Appearance");
  colour_rows(ui, view, palette, env, &mut out.commands);
  viz_row(ui, palette, env, &mut out.commands);
  smoothing_row(ui, palette, env, &mut out.commands);
  lyrics_row(ui, palette, env, &mut out.commands);
  scroll_row(ui, palette, &mut out.commands);
  folders_row(ui, palette, env, &mut out.commands);
  if view.prefs.song_count.is_some() || view.prefs.discord.is_some() {
    prefs::heading(ui, palette, "Sharing");
    for row in [&view.prefs.song_count, &view.prefs.discord]
      .into_iter()
      .flatten()
    {
      switch_row(ui, palette, row, &[], &mut out.commands);
    }
  }
  prefs::heading(ui, palette, "Keys");
  let width = prefs::pill_width(ui, "Show cheat sheet");
  prefs::row(
    ui,
    palette,
    "Keyboard shortcuts",
    "spotagui defaults",
    &[],
    width,
    |ui| {
      if prefs::pill_button(ui, palette, "Show cheat sheet", true, Pill::Quiet).clicked() {
        out.asked.push(Cmd::Cheat);
      }
    },
  );
}

/// A row with the engine's name and description, its hint when it is off, `extra` notes and the
/// switch at the right.
fn switch_row(
  ui: &mut Ui,
  palette: &Palette,
  row: &SettingRow,
  extra: &[Note],
  commands: &mut Vec<Command>,
) {
  let on = matches!(row.value, RowValue::Bool(true));
  let mut notes: Vec<Note> = row
    .hint
    .iter()
    .map(|hint| Note::new(hint.clone(), Tone::Quiet))
    .collect();
  notes.extend(extra.iter().cloned());
  prefs::row(
    ui,
    palette,
    &row.name,
    &row.description,
    &notes,
    40.0,
    |ui| {
      if let Some(next) = prefs::switch(
        ui,
        palette,
        on,
        row.enabled,
        Id::unique(("prefs-switch", &row.id)),
      ) {
        commands.push(set_bool(&row.id, next));
      }
    },
  );
}

/// The audio cache of the engine in use. librespot has a switch (off by default, read at the next
/// start) and no size limit; Soloist has a cache that is always on with a fixed 2 GB cap. Neither
/// gets a Clear button: a player is using the folder.
fn cache_rows(
  ui: &mut Ui,
  view: &Snapshot,
  state: &State,
  palette: &Palette,
  commands: &mut Vec<Command>,
) {
  let sizes = state.probe.sizes();
  // The mock's two rows for spotagui's own folders; both are read-only (a LRU with a cap).
  for (name, detail, size, cap) in [
    (
      "Covers",
      "Album art, kept on disk",
      sizes.covers,
      state.own.cover_mb,
    ),
    (
      "Library data",
      "Playlists and tracks, refreshed in the background",
      sizes.pages,
      state.own.page_mb,
    ),
  ] {
    let note = Note::new(audio::own_note(size, cap), Tone::Quiet);
    prefs::row(ui, palette, name, detail, &[note], 0.0, |_| {});
  }
  if soloist::engine_is_soloist(&view.settings) {
    let note = Note::new(audio::soloist_note(sizes.soloist), Tone::Quiet);
    prefs::row(
      ui,
      palette,
      "Audio cache",
      "Soloist keeps the songs it plays in its own cache folder. It is always on.",
      &[note],
      0.0,
      |_| {},
    );
  } else if let Some(row) = &view.prefs.audio_cache {
    let note = Note::new(audio::librespot_note(sizes.librespot), Tone::Quiet);
    switch_row(ui, palette, row, &[note], commands);
  }
}

/// The colouring dropdown and, under it, where the colours come from right now.
fn colour_rows(
  ui: &mut Ui,
  view: &Snapshot,
  palette: &Palette,
  env: &Env,
  commands: &mut Vec<Command>,
) {
  let choices: Vec<dropdown::Choice> = colour::MODES
    .iter()
    .map(|(mode, name, detail)| dropdown::Choice {
      name,
      detail,
      selected: *mode == env.colouring,
    })
    .collect();
  let shown = colour::mode_name(env.colouring);
  let width = dropdown::button_width(ui, shown);
  prefs::row(ui, palette, "Dynamic colouring", "", &[], width, |ui| {
    if let Some(index) = dropdown::show(ui, palette, Id::unique("prefs-colouring"), shown, &choices)
    {
      commands.push(Command::Colour(colour::MODES[index].0));
    }
  });
  ui.add_space(6.0);
  ui.label(
    RichText::new(colour::status_line(
      env.colouring,
      &facts(view, env.page, env.resolved),
    ))
    .font(style::regular(12.0))
    .color(palette.text_2),
  );
}

fn viz_row(ui: &mut Ui, palette: &Palette, env: &Env, commands: &mut Vec<Command>) {
  let options = [
    (BARS.to_owned(), "Bars".to_owned()),
    (GLOW.to_owned(), "Glow".to_owned()),
  ];
  let width = prefs::segmented_width(ui, &options);
  prefs::row(ui, palette, "Default visualizer", "", &[], width, |ui| {
    let picked = prefs::segmented(
      ui,
      palette,
      &options,
      viz_value(env.viz_style),
      true,
      Id::unique("prefs-viz"),
    );
    if let Some(raw) = picked {
      commands.push(viz_command(&raw));
    }
  });
}

/// How calmly the visualizer follows the music: lower is more reactive.
fn smoothing_row(ui: &mut Ui, palette: &Palette, env: &Env, commands: &mut Vec<Command>) {
  let options = VizSmoothing::ALL.map(|each| (each.name().to_owned(), each.name().to_owned()));
  // Four segments are wider than the sheet leaves a row's control: their padding shrinks to the
  // room, so the control stays on the label's line like its neighbours.
  let room = prefs::control_room(ui.available_width());
  let width = prefs::segmented_width(ui, &options).min(room);
  prefs::row(
    ui,
    palette,
    "Visualizer smoothing",
    "Lower is more reactive, higher is calmer.",
    &[],
    width,
    |ui| {
      let picked = prefs::segmented_within(
        ui,
        palette,
        &options,
        env.smoothing.name(),
        true,
        Id::unique("prefs-smoothing"),
        room,
      );
      if let Some(raw) = picked {
        if let Some(each) = VizSmoothing::ALL
          .into_iter()
          .find(|each| each.name() == raw)
        {
          commands.push(Command::VizSmoothing(each));
        }
      }
    },
  );
}

/// A row with a percentage slider from `low` to `high` (whole percents) and its value at the
/// right. Dragging shows the value under the knob; letting go (or a click) makes `command`.
#[allow(clippy::too_many_arguments)]
fn percent_row(
  ui: &mut Ui,
  palette: &Palette,
  name: &str,
  description: &str,
  (low, high): (u32, u32),
  value: u32,
  id: &'static str,
  command: impl Fn(u32) -> Command,
  commands: &mut Vec<Command>,
) {
  const SLIDER: f32 = 150.0;
  const VALUE: f32 = 46.0;
  prefs::row(
    ui,
    palette,
    name,
    description,
    &[],
    SLIDER + VALUE + 8.0,
    |ui| {
      ui.spacing_mut().item_spacing.x = 8.0;
      let (text, _) = ui.allocate_exact_size(vec2(VALUE, 20.0), Sense::hover());
      let span = (high - low).max(1) as f32;
      let out = Slider {
        vertical: false,
        width: SLIDER,
        fraction: (value.clamp(low, high) - low) as f32 / span,
        enabled: true,
        knob_always: true,
      }
      .show(ui, palette, Id::unique(("prefs-percent", id)));
      let shown = match out.slide {
        Slide::Idle => value,
        Slide::Dragging(f) | Slide::Released(f) => low + (f * span).round() as u32,
      };
      ui.painter().text(
        text.right_center(),
        egui::Align2::RIGHT_CENTER,
        format!("{shown} %"),
        style::semibold(14.0),
        palette.text,
      );
      if let Slide::Released(_) = out.slide {
        commands.push(command(shown));
      }
    },
  );
}

/// The top of the volume slider: the slider's 100 % sends this share of the engine's volume.
fn max_volume_row(ui: &mut Ui, palette: &Palette, commands: &mut Vec<Command>) {
  percent_row(
    ui,
    palette,
    "Maximum volume",
    "The volume slider, the wheel and the volume keys reach at most this share of the player's volume.",
    (u32::from(super::volume::MIN_CAP), 100),
    u32::from(super::volume::user_cap()),
    "max-volume",
    |percent| Command::MaxVolume(percent as u8),
    commands,
  );
}

/// The Library's folders-first switch (its sort menu has the same one).
fn folders_row(ui: &mut Ui, palette: &Palette, env: &Env, commands: &mut Vec<Command>) {
  prefs::row(
    ui,
    palette,
    "Folders first",
    "The Library lists playlist folders before the playlists, whatever the sort.",
    &[],
    40.0,
    |ui| {
      if let Some(next) = prefs::switch(
        ui,
        palette,
        env.folders_first,
        true,
        Id::unique("prefs-folders-first"),
      ) {
        commands.push(Command::FoldersFirst(next));
      }
    },
  );
}

/// How far one wheel notch scrolls the pages.
fn scroll_row(ui: &mut Ui, palette: &Palette, commands: &mut Vec<Command>) {
  let range = super::settings::SCROLL_RANGE;
  percent_row(
    ui,
    palette,
    "Scroll speed",
    "How far a mouse wheel notch scrolls. A touchpad always follows the fingers.",
    (u32::from(*range.start()), u32::from(*range.end())),
    u32::from(super::settings::scroll_percent()),
    "scroll-speed",
    |percent| Command::ScrollSpeed(percent as u16),
    commands,
  );
}

/// The lyrics timing offset, as on the Lyrics page's sync menu: earlier, the value, later, Reset.
fn lyrics_row(ui: &mut Ui, palette: &Palette, env: &Env, commands: &mut Vec<Command>) {
  prefs::row(
    ui,
    palette,
    "Lyrics timing",
    "Shows the words later (+) or earlier (\u{2212}) than the song.",
    &[],
    170.0,
    |ui| {
      ui.spacing_mut().item_spacing.x = 2.0;
      if lyrics_sync::reset_link(ui, palette, env.lyrics_offset_ms != 0) {
        commands.push(Command::LyricsOffset(0));
      }
      let step = |ui: &mut Ui, icon: Icon, name: &'static str, hint: &str| {
        IconButton::new(icon, 28.0, 17.0, ButtonTone::Plain)
          .show(ui, palette, Id::unique(("prefs-offset", name)))
          .on_hover_text(hint)
          .clicked()
      };
      if step(ui, Icon::Plus, "later", "Lyrics later by half a second") {
        commands.push(offset_step(env.lyrics_offset_ms, lyrics_sync::STEP_MS));
      }
      let (value, _) = ui.allocate_exact_size(vec2(3.8 * 14.0, 28.0), Sense::hover());
      ui.painter().text(
        value.center(),
        egui::Align2::CENTER_CENTER,
        lyrics_timing::offset_text(env.lyrics_offset_ms),
        style::semibold(14.0),
        palette.text,
      );
      if step(
        ui,
        Icon::Minus,
        "earlier",
        "Lyrics earlier by half a second",
      ) {
        commands.push(offset_step(env.lyrics_offset_ms, -lyrics_sync::STEP_MS));
      }
    },
  );
}

#[cfg(test)]
mod tests;
