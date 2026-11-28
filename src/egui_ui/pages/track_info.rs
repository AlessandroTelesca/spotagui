//! The "Track info" dialog: everything Spotify says about one track, from the track context menu.
//! A menu row only *asks* ([`ask`]); one [`Dialog`] in the shell shows it, asks the engine for
//! the details and fills in as the answers land (`InfoView`, published by `Publisher`).
//!
//! The rows are built by pure functions ([`release_block`], [`audio_block`], [`credits_block`])
//! so the rules are tested without a window: a row whose value is absent is left out, never shown
//! as "unknown"; a block that failed or came back empty says "Not available" once; Spotify has no
//! writer or producer credits, so no such row is ever invented (a credit shows a role only when
//! the engine names one).

use crate::core::smart_order::camelot;
use crate::core::track_details::{AudioFormat, AudioStatus, TrackDetails};
use crate::egui_ui::cache::Covers;
use crate::egui_ui::cache::Size;
use crate::egui_ui::link::{Call, Command};
use crate::egui_ui::model::{Card, CardKind, Snapshot};
use crate::egui_ui::style::{self, Palette};
use crate::egui_ui::widgets::cover;
use eframe::egui::epaint::Shadow;
use eframe::egui::{
  self, vec2, Align2, Color32, Context, CursorIcon, Frame, Id, Label, Margin, Modal, RichText,
  ScrollArea, Sense, Stroke, Ui,
};

/// The card's width and the label column's.
const WIDTH: f32 = 470.0;
const LABEL_W: f32 = 104.0;

// ---------------------------------------------------------------- pure formatting

const MONTHS: [&str; 12] = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

const NOTES: [&str; 12] = [
  "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
];

/// "A minor", "C major"; a key with no mode reads as the bare note.
pub fn key_name(key: u8, mode: Option<u8>) -> Option<String> {
  let note = NOTES.get(usize::from(key))?;
  Some(match mode {
    Some(1) => format!("{note} major"),
    Some(0) => format!("{note} minor"),
    _ => (*note).to_owned(),
  })
}

/// The Camelot code of a key ("8A" is A minor, "8B" C major).
pub fn camelot_code(key: u8, mode: Option<u8>) -> String {
  let (number, major) = camelot(key, mode);
  format!("{number}{}", if major { 'B' } else { 'A' })
}

/// A release date as precise as Spotify says: `2019`, `March 2019`, `12 March 2019`. The date's
/// own length decides when the precision is missing; text that is no date is kept as it is.
pub fn release_text(date: &str, precision: Option<&str>) -> String {
  let parts: Vec<&str> = date.split('-').collect();
  let year = parts
    .first()
    .filter(|y| y.len() == 4 && y.parse::<u32>().is_ok());
  let month = parts
    .get(1)
    .and_then(|m| m.parse::<usize>().ok())
    .filter(|m| (1..=12).contains(m))
    .map(|m| MONTHS[m - 1]);
  let day = parts.get(2).and_then(|d| d.parse::<u32>().ok());
  let want = precision.unwrap_or(match parts.len() {
    1 => "year",
    2 => "month",
    _ => "day",
  });
  match (year, month, day, want) {
    (Some(y), Some(m), Some(d), "day") => format!("{d} {m} {y}"),
    (Some(y), Some(m), _, "day" | "month") => format!("{m} {y}"),
    (Some(y), _, _, _) => (*y).to_owned(),
    _ => date.to_owned(),
  }
}

/// `3:07` for 187 s.
pub fn clock(ms: u64) -> String {
  let seconds = (ms + 500) / 1000;
  format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// "Album", "Single", "EP"...
pub fn kind_label(album_type: &str) -> String {
  match album_type {
    "ep" | "EP" => "EP".to_owned(),
    other => {
      let mut chars = other.chars();
      chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
    }
  }
}

/// "Ogg Vorbis 320 kbit/s", "MP3 256 kbit/s", "FLAC".
pub fn format_label(format: &AudioFormat) -> String {
  let name = format.format.as_str();
  let family = if name.starts_with("OGG_VORBIS") {
    "Ogg Vorbis"
  } else if name.starts_with("MP3") {
    "MP3"
  } else if name.starts_with("AAC") {
    "AAC"
  } else if name.starts_with("FLAC") {
    "FLAC"
  } else {
    return name.replace('_', " ");
  };
  match format.bitrate_kbps {
    Some(kbps) => format!("{family} {kbps} kbit/s"),
    None => family.to_owned(),
  }
}

/// The role of a credit as it is written ("featured" is "Featured artist").
pub fn role_label(role: &str) -> String {
  match role {
    "main" => "Main artist".to_owned(),
    "featured" => "Featured artist".to_owned(),
    other => kind_label(other),
  }
}

/// What a row's value is.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
  Text(String),
  Lines(Vec<String>),
  /// A click copies this.
  Copy(String),
  /// 0 to 100, drawn as a small bar and the number.
  Bar(u32),
  /// A click opens the page of this card.
  Link(String, Card),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
  pub label: &'static str,
  pub value: Value,
}

/// How a block stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
  Loading,
  Ready,
  /// Nothing came: the block says "Not available".
  Missing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
  pub title: &'static str,
  pub rows: Vec<Row>,
  pub state: State,
  /// More rows may still arrive (the audio analysis is under way).
  pub more_coming: bool,
}

fn text(label: &'static str, value: impl Into<String>) -> Row {
  Row {
    label,
    value: Value::Text(value.into()),
  }
}

fn state_of(status: AudioStatus, rows: &[Row]) -> State {
  match (status, rows.is_empty()) {
    (_, false) => State::Ready,
    (AudioStatus::Loading, true) => State::Loading,
    (_, true) => State::Missing,
  }
}

/// The record label: the track's own, else its album's.
fn label_of(d: &TrackDetails) -> Option<&str> {
  d.label
    .as_deref()
    .or_else(|| d.album.as_ref().and_then(|album| album.label.as_deref()))
    .filter(|label| !label.is_empty())
}

/// The copyright lines, each with its © or ℗ mark (not doubled when the text carries it).
fn rights_lines(d: &TrackDetails) -> Vec<String> {
  d.copyrights
    .iter()
    .filter(|line| !line.text.trim().is_empty())
    .map(|line| {
      let mark = if line.kind == "P" { '℗' } else { '©' };
      let body = line.text.trim();
      if body.starts_with(mark) {
        body.to_owned()
      } else {
        format!("{mark} {body}")
      }
    })
    .collect()
}

/// The lines under an album's track table, from the details of one of its tracks: the release
/// date and the label on one line, then the copyright lines. Empty until the details are in.
pub fn album_footer(d: &TrackDetails) -> Vec<String> {
  let mut head = Vec::new();
  if let Some(date) = d.release_date.as_deref().filter(|date| !date.is_empty()) {
    head.push(release_text(date, d.release_date_precision.as_deref()));
  }
  if let Some(label) = label_of(d) {
    head.push(label.to_owned());
  }
  let mut lines = Vec::new();
  if !head.is_empty() {
    lines.push(head.join(" · "));
  }
  lines.extend(rights_lines(d));
  lines
}

/// The Release group: where the track sits and who holds the rights.
pub fn release_block(d: &TrackDetails) -> Block {
  let mut rows = Vec::new();
  if let Some(album) = d.album.as_ref().filter(|album| !album.name.is_empty()) {
    rows.push(Row {
      label: "Album",
      value: match &album.uri {
        Some(uri) => Value::Link(
          album.name.clone(),
          Card {
            kind: CardKind::Album,
            uri: uri.clone(),
            name: album.name.clone(),
            sub: String::new(),
            image_url: None,
            pinned: false,
          },
        ),
        None => Value::Text(album.name.clone()),
      },
    });
    if let Some(kind) = album.album_type.as_deref().filter(|kind| !kind.is_empty()) {
      rows.push(text("Type", kind_label(kind)));
    }
  }
  if let Some(number) = d.track_number {
    let total = d.album.as_ref().and_then(|album| album.total_tracks);
    rows.push(text(
      "Track",
      match total {
        Some(total) if total >= number => format!("{number} of {total}"),
        _ => number.to_string(),
      },
    ));
  }
  if let Some(disc) = d.disc_number.filter(|disc| *disc > 1) {
    rows.push(text("Disc", disc.to_string()));
  }
  if let Some(date) = d.release_date.as_deref().filter(|date| !date.is_empty()) {
    rows.push(text(
      "Released",
      release_text(date, d.release_date_precision.as_deref()),
    ));
  }
  if let Some(label) = label_of(d) {
    rows.push(text("Label", label));
  }
  let lines = rights_lines(d);
  if !lines.is_empty() {
    rows.push(Row {
      label: "Rights",
      value: Value::Lines(lines),
    });
  }
  if let Some(isrc) = d.isrc.as_deref().filter(|isrc| !isrc.is_empty()) {
    rows.push(Row {
      label: "ISRC",
      value: Value::Copy(isrc.to_owned()),
    });
  }
  if !d.languages.is_empty() {
    rows.push(text(
      "Language",
      d.languages
        .iter()
        .map(|code| code.to_uppercase())
        .collect::<Vec<_>>()
        .join(", "),
    ));
  }
  if let Some(explicit) = d.explicit {
    rows.push(text("Explicit", if explicit { "Yes" } else { "No" }));
  }
  if !d.content_ratings.is_empty() {
    rows.push(Row {
      label: "Ratings",
      value: Value::Lines(d.content_ratings.clone()),
    });
  }
  if let Some(popularity) = d.popularity {
    rows.push(Row {
      label: "Popularity",
      value: Value::Bar(popularity.min(100)),
    });
  }
  Block {
    title: "Release",
    state: state_of(d.metadata_status, &rows),
    more_coming: d.metadata_status == AudioStatus::Loading && !rows.is_empty(),
    rows,
  }
}

/// A 0..1 value as a percentage ("72 %").
fn percent(value: f32) -> String {
  format!("{:.0} %", (value.clamp(0.0, 1.0) * 100.0).round())
}

/// The Audio group: length, formats and lyrics from the metadata, then what the analysis found.
pub fn audio_block(d: &TrackDetails) -> Block {
  let mut rows = Vec::new();
  if let Some(ms) = d.duration_ms.filter(|ms| *ms > 0) {
    rows.push(text("Duration", clock(ms)));
  }
  if let Some(features) = d.audio.as_ref().map(|audio| &audio.features) {
    if let Some(tempo) = features.tempo.filter(|tempo| *tempo > 0.0) {
      rows.push(text("Tempo", format!("{} BPM", tempo.round() as u32)));
    }
    if let Some(key) = features.key {
      if let Some(name) = key_name(key, features.mode) {
        rows.push(text(
          "Key",
          format!("{name} · {}", camelot_code(key, features.mode)),
        ));
      }
    }
    if let Some(signature) = features.time_signature {
      rows.push(text("Time signature", format!("{signature}/4")));
    }
    if let Some(loudness) = features.loudness {
      rows.push(text("Loudness", format!("{loudness:.1} dB")));
    }
    if let Some(value) = features.energy {
      rows.push(text("Energy", percent(value)));
    }
    if let Some(value) = features.valence {
      rows.push(text("Valence", percent(value)));
    }
    if let Some(value) = features.danceability {
      rows.push(text("Danceability", percent(value)));
    }
  }
  if !d.audio_formats.is_empty() {
    rows.push(Row {
      label: "Formats",
      value: Value::Lines(d.audio_formats.iter().map(format_label).collect()),
    });
  }
  if let Some(lyrics) = d.has_lyrics {
    rows.push(text("Lyrics", if lyrics { "Yes" } else { "No" }));
  }
  let loading = d.audio_status == AudioStatus::Loading || d.metadata_status == AudioStatus::Loading;
  Block {
    title: "Audio",
    state: state_of(
      if loading {
        AudioStatus::Loading
      } else {
        AudioStatus::Ready
      },
      &rows,
    ),
    more_coming: loading && !rows.is_empty(),
    rows,
  }
}

/// The credits: one row per artist whose role the engine names, the artist as a link when it has
/// a page. Empty (no block) for a track whose artists carry no role.
pub fn credits_block(d: &TrackDetails) -> Option<Block> {
  let rows: Vec<Row> = d
    .artists
    .iter()
    .filter_map(|credit| {
      let role = credit.role.as_deref().filter(|role| !role.is_empty())?;
      Some(Row {
        label: "",
        value: match &credit.uri {
          Some(uri) => Value::Link(
            format!("{} · {}", credit.name, role_label(role)),
            Card {
              kind: CardKind::Artist,
              uri: uri.clone(),
              name: credit.name.clone(),
              sub: "Artist".to_owned(),
              image_url: None,
              pinned: false,
            },
          ),
          None => Value::Text(format!("{} · {}", credit.name, role_label(role))),
        },
      })
    })
    .collect();
  (!rows.is_empty()).then_some(Block {
    title: "Credits",
    state: State::Ready,
    more_coming: false,
    rows,
  })
}

// ---------------------------------------------------------------- the dialog

/// What a menu row knows about the track when it asks (the details come later).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Request {
  pub uri: String,
  pub title: String,
  pub artists: String,
  pub image_url: Option<String>,
}

fn request_id() -> Id {
  Id::unique("track-info-request")
}

/// A menu row asks for the dialog.
pub fn ask(ctx: &Context, request: Request) {
  ctx.data_mut(|data| data.insert_temp(request_id(), request));
  ctx.request_repaint();
}

/// What the dialog did in a frame.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
  pub commands: Vec<Command>,
  /// An artist or album was chosen: the shell opens its page (the dialog closes).
  pub open: Option<Card>,
}

/// The dialog on screen, if any.
#[derive(Default)]
pub struct Dialog {
  open: Option<Request>,
}

impl Dialog {
  pub fn is_open(&self) -> bool {
    self.open.is_some()
  }

  /// Takes a pending request and draws the dialog for one frame.
  pub fn show(
    &mut self,
    ctx: &Context,
    palette: &Palette,
    view: &Snapshot,
    covers: &Covers,
  ) -> Done {
    let mut done = Done::default();
    let asked: Option<Request> = ctx.data_mut(|data| {
      let asked = data.get_temp(request_id());
      data.remove::<Request>(request_id());
      asked
    });
    if let Some(asked) = asked {
      done.commands.push(Command::Call(Call::TrackDetails {
        uri: asked.uri.clone(),
      }));
      self.open = Some(asked);
    }
    let Some(request) = self.open.clone() else {
      return done;
    };
    let details = view
      .info
      .details_of(&request.uri)
      .cloned()
      .unwrap_or_else(|| TrackDetails {
        uri: request.uri.clone(),
        ..TrackDetails::default()
      });
    let frame = Frame::new()
      .fill(palette.popup)
      .stroke(Stroke::new(1.0, palette.hairline))
      .corner_radius(18.0)
      .inner_margin(Margin::symmetric(24, 22))
      .shadow(Shadow {
        offset: [0, 40],
        blur: 80,
        spread: 0,
        color: Color32::BLACK,
      });
    let body_height = (ctx.content_rect().height() - 300.0).clamp(160.0, 470.0);
    let mut chosen = None;
    let modal = Modal::new(Id::unique("track-info-dialog"))
      .backdrop_color(Color32::from_black_alpha(0xa6))
      .frame(frame)
      .show(ctx, |ui| {
        ui.set_width(WIDTH - 50.0);
        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
        header(ui, palette, covers, &request, &details, &mut chosen);
        ui.add_space(14.0);
        ScrollArea::vertical()
          .max_height(body_height)
          .min_scrolled_height(body_height)
          .auto_shrink([false, false])
          .show(ui, |ui| {
            let mut blocks = vec![release_block(&details), audio_block(&details)];
            blocks.extend(credits_block(&details));
            for block in &blocks {
              show_block(ui, palette, block, &mut chosen);
            }
          });
      });
    if modal.should_close() {
      self.open = None;
    }
    if let Some(card) = chosen {
      self.open = None;
      done.open = Some(card);
    }
    done
  }
}

/// A clickable text that underlines under the pointer.
fn link(ui: &mut Ui, palette: &Palette, label: &str, font: egui::FontId) -> egui::Response {
  let response = ui.add(
    Label::new(RichText::new(label).font(font.clone()).color(palette.text))
      .sense(Sense::click())
      .selectable(false),
  );
  if response.hovered() {
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    ui.painter().hline(
      response.rect.x_range(),
      response.rect.bottom() - 2.0,
      Stroke::new(1.0, palette.text),
    );
  }
  response
}

fn header(
  ui: &mut Ui,
  palette: &Palette,
  covers: &Covers,
  request: &Request,
  details: &TrackDetails,
  chosen: &mut Option<Card>,
) {
  let title = details
    .title
    .clone()
    .filter(|title| !title.is_empty())
    .unwrap_or_else(|| request.title.clone());
  ui.horizontal_top(|ui| {
    cover(
      ui,
      palette,
      covers,
      request.image_url.as_deref(),
      Size::Large,
      96.0,
      8.0,
      false,
    );
    ui.vertical(|ui| {
      ui.add(
        Label::new(
          RichText::new(title)
            .font(style::serif(24.0))
            .color(palette.text),
        )
        .wrap(),
      );
      if let Some(version) = details.version_title.as_deref().filter(|v| !v.is_empty()) {
        ui.add(
          Label::new(
            RichText::new(version)
              .font(style::regular(12.5))
              .color(palette.text_2),
          )
          .wrap(),
        );
      }
      ui.add_space(4.0);
      let artists: Vec<_> = details.artists.iter().collect();
      if artists.is_empty() {
        ui.add(
          Label::new(
            RichText::new(&request.artists)
              .font(style::medium(13.0))
              .color(palette.text_2),
          )
          .wrap(),
        );
      } else {
        ui.horizontal_wrapped(|ui| {
          ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
          for (n, artist) in artists.iter().enumerate() {
            if n > 0 {
              ui.label(
                RichText::new(", ")
                  .font(style::medium(13.0))
                  .color(palette.text_2),
              );
            }
            match &artist.uri {
              Some(uri) => {
                if link(ui, palette, &artist.name, style::medium(13.0)).clicked() {
                  *chosen = Some(Card {
                    kind: CardKind::Artist,
                    uri: uri.clone(),
                    name: artist.name.clone(),
                    sub: "Artist".to_owned(),
                    image_url: None,
                    pinned: false,
                  });
                }
              }
              None => {
                ui.label(
                  RichText::new(&artist.name)
                    .font(style::medium(13.0))
                    .color(palette.text_2),
                );
              }
            }
          }
        });
      }
    });
  });
}

fn show_block(ui: &mut Ui, palette: &Palette, block: &Block, chosen: &mut Option<Card>) {
  ui.add_space(12.0);
  ui.label(
    RichText::new(block.title.to_uppercase())
      .font(style::semibold(10.5))
      .color(palette.text_3),
  );
  ui.add_space(4.0);
  match block.state {
    State::Loading => {
      ui.label(
        RichText::new("Loading…")
          .font(style::regular(12.5))
          .color(palette.text_3),
      );
      ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(250));
    }
    State::Missing => {
      ui.label(
        RichText::new("Not available")
          .font(style::regular(12.5))
          .color(palette.text_3),
      );
    }
    State::Ready => {
      for row in &block.rows {
        show_row(ui, palette, row, chosen);
      }
      if block.more_coming {
        ui.label(
          RichText::new("Loading more…")
            .font(style::regular(11.5))
            .color(palette.text_3),
        );
      }
    }
  }
}

fn show_row(ui: &mut Ui, palette: &Palette, row: &Row, chosen: &mut Option<Card>) {
  ui.horizontal_top(|ui| {
    let (rect, _) = ui.allocate_exact_size(vec2(LABEL_W, 18.0), Sense::hover());
    if !row.label.is_empty() {
      ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        row.label,
        style::regular(12.0),
        palette.text_3,
      );
    }
    ui.vertical(|ui| {
      ui.set_max_width(ui.available_width());
      let font = style::regular(12.8);
      match &row.value {
        Value::Text(value) => {
          ui.add(Label::new(RichText::new(value).font(font).color(palette.text)).wrap());
        }
        Value::Lines(lines) => {
          for line in lines {
            ui.add(Label::new(RichText::new(line).font(font.clone()).color(palette.text)).wrap());
          }
        }
        Value::Copy(value) => {
          let copied_id = ui.scope_id().with(("copied", value));
          let at: Option<f64> = ui.data(|data| data.get_temp(copied_id));
          let now = ui.input(|input| input.time);
          let flashing = at.is_some_and(|at| now - at < 1.0);
          let shown = if flashing { "Copied" } else { value.as_str() };
          if link(ui, palette, shown, font)
            .on_hover_text("Click to copy")
            .clicked()
          {
            ui.ctx().copy_text(value.clone());
            ui.data_mut(|data| data.insert_temp(copied_id, now));
          }
          if flashing {
            ui.ctx()
              .request_repaint_after(std::time::Duration::from_millis(1100));
          }
        }
        Value::Bar(percent) => {
          ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(96.0, 18.0), Sense::hover());
            let bar = egui::Rect::from_center_size(rect.center(), vec2(96.0, 6.0));
            ui.painter().rect_filled(bar, 3.0, palette.track);
            let mut fill = bar;
            fill.set_width(bar.width() * *percent as f32 / 100.0);
            ui.painter().rect_filled(fill, 3.0, palette.accent);
            ui.label(
              RichText::new(percent.to_string())
                .font(font)
                .color(palette.text),
            );
          });
        }
        Value::Link(label, card) => {
          if link(ui, palette, label, font).clicked() {
            *chosen = Some(card.clone());
          }
        }
      }
    });
  });
  ui.add_space(5.0);
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::smart_order::TrackFeatures;
  use crate::core::track_details::{AlbumDetails, ArtistCredit, AudioSummary, CopyrightLine};

  fn loaded() -> TrackDetails {
    TrackDetails {
      uri: "spotify:track:t".into(),
      title: Some("Porch Light".into()),
      artists: vec![
        ArtistCredit {
          name: "Nia".into(),
          uri: Some("spotify:artist:a".into()),
          role: Some("main".into()),
        },
        ArtistCredit {
          name: "Tomas".into(),
          uri: None,
          role: Some("featured".into()),
        },
      ],
      album: Some(AlbumDetails {
        name: "Weather".into(),
        uri: Some("spotify:album:w".into()),
        album_type: Some("album".into()),
        total_tracks: Some(12),
        ..AlbumDetails::default()
      }),
      track_number: Some(3),
      disc_number: Some(1),
      duration_ms: Some(187_000),
      release_date: Some("2019-03-12".into()),
      release_date_precision: Some("day".into()),
      label: Some("Night Records".into()),
      copyrights: vec![
        CopyrightLine {
          kind: "C".into(),
          text: "2019 Night Records".into(),
        },
        CopyrightLine {
          kind: "P".into(),
          text: "℗ 2019 Night Records".into(),
        },
      ],
      isrc: Some("QZABC1900001".into()),
      languages: vec!["en".into()],
      explicit: Some(false),
      popularity: Some(64),
      audio_formats: vec![
        AudioFormat {
          format: "OGG_VORBIS_320".into(),
          bitrate_kbps: Some(320),
        },
        AudioFormat {
          format: "FLAC_FLAC".into(),
          bitrate_kbps: None,
        },
      ],
      has_lyrics: Some(true),
      audio: Some(AudioSummary {
        features: TrackFeatures {
          tempo: Some(123.6),
          key: Some(9),
          mode: Some(0),
          loudness: Some(-8.46),
          time_signature: Some(4),
          energy: None,
          valence: Some(0.5),
          danceability: None,
        },
        source: "audio-analysis".into(),
      }),
      audio_status: AudioStatus::Ready,
      metadata_status: AudioStatus::Ready,
      ..TrackDetails::default()
    }
  }

  fn labels(block: &Block) -> Vec<&str> {
    block.rows.iter().map(|row| row.label).collect()
  }

  #[test]
  fn keys_are_named_with_their_mode_and_the_camelot_code() {
    assert_eq!(key_name(9, Some(0)).as_deref(), Some("A minor"));
    assert_eq!(key_name(0, Some(1)).as_deref(), Some("C major"));
    assert_eq!(key_name(3, None).as_deref(), Some("E♭"));
    assert_eq!(key_name(12, Some(1)), None);
    assert_eq!(camelot_code(9, Some(0)), "8A");
    assert_eq!(camelot_code(0, Some(1)), "8B");
  }

  #[test]
  fn a_release_date_is_written_as_precisely_as_spotify_gave_it() {
    assert_eq!(release_text("2019-03-12", Some("day")), "12 March 2019");
    assert_eq!(release_text("2019-03", Some("month")), "March 2019");
    assert_eq!(release_text("2019", Some("year")), "2019");
    // A month-precise date that arrives with a day anyway stays at the month.
    assert_eq!(release_text("2019-03-01", Some("month")), "March 2019");
    // No precision given: the date's own length decides.
    assert_eq!(release_text("2019-03", None), "March 2019");
    assert_eq!(release_text("2019-03-12", None), "12 March 2019");
    assert_eq!(release_text("soon", None), "soon");
  }

  #[test]
  fn the_clock_and_the_format_names_read_plainly() {
    assert_eq!(clock(187_000), "3:07");
    assert_eq!(clock(59_600), "1:00");
    assert_eq!(
      format_label(&AudioFormat {
        format: "OGG_VORBIS_320".into(),
        bitrate_kbps: Some(320)
      }),
      "Ogg Vorbis 320 kbit/s"
    );
    assert_eq!(
      format_label(&AudioFormat {
        format: "FLAC_FLAC".into(),
        bitrate_kbps: None
      }),
      "FLAC"
    );
  }

  #[test]
  fn the_release_block_lists_what_is_known_and_leaves_out_what_is_not() {
    let block = release_block(&loaded());
    assert_eq!(
      labels(&block),
      [
        "Album",
        "Type",
        "Track",
        "Released",
        "Label",
        "Rights",
        "ISRC",
        "Language",
        "Explicit",
        "Popularity"
      ]
    );
    let track = block.rows.iter().find(|r| r.label == "Track").unwrap();
    assert_eq!(track.value, Value::Text("3 of 12".into()));
    let rights = block.rows.iter().find(|r| r.label == "Rights").unwrap();
    assert_eq!(
      rights.value,
      Value::Lines(vec![
        "© 2019 Night Records".into(),
        "℗ 2019 Night Records".into()
      ]),
      "a line that already carries its mark is not marked twice"
    );
    // Strip it down: only the title row's worth is left, nothing says unknown.
    let bare = TrackDetails {
      track_number: Some(1),
      metadata_status: AudioStatus::Ready,
      ..TrackDetails::default()
    };
    assert_eq!(labels(&release_block(&bare)), ["Track"]);
  }

  #[test]
  fn the_album_footer_joins_date_and_label_and_lists_the_rights_and_is_empty_without_details() {
    assert_eq!(
      album_footer(&loaded()),
      [
        "12 March 2019 · Night Records",
        "© 2019 Night Records",
        "℗ 2019 Night Records"
      ]
    );
    assert!(album_footer(&TrackDetails::default()).is_empty());
    let only_label = TrackDetails {
      label: Some("Label X".into()),
      ..TrackDetails::default()
    };
    assert_eq!(album_footer(&only_label), ["Label X"]);
  }

  #[test]
  fn a_second_disc_is_named_and_the_first_is_not() {
    let mut d = loaded();
    assert!(!labels(&release_block(&d)).contains(&"Disc"));
    d.disc_number = Some(2);
    assert!(labels(&release_block(&d)).contains(&"Disc"));
  }

  #[test]
  fn a_block_with_nothing_says_loading_while_it_is_asked_and_not_available_after() {
    let mut d = TrackDetails::default();
    d.metadata_status = AudioStatus::Loading;
    assert_eq!(release_block(&d).state, State::Loading);
    d.metadata_status = AudioStatus::Failed;
    assert_eq!(release_block(&d).state, State::Missing);
    d.metadata_status = AudioStatus::Missing;
    assert_eq!(release_block(&d).state, State::Missing);
    // The audio block is empty and settled too.
    d.audio_status = AudioStatus::Missing;
    assert_eq!(audio_block(&d).state, State::Missing);
  }

  #[test]
  fn the_audio_block_rounds_the_tempo_names_the_key_and_shows_mood_only_when_present() {
    let block = audio_block(&loaded());
    assert_eq!(
      labels(&block),
      [
        "Duration",
        "Tempo",
        "Key",
        "Time signature",
        "Loudness",
        "Valence",
        "Formats",
        "Lyrics"
      ]
    );
    let value = |label: &str| {
      block
        .rows
        .iter()
        .find(|r| r.label == label)
        .map(|r| r.value.clone())
    };
    assert_eq!(value("Tempo"), Some(Value::Text("124 BPM".into())));
    assert_eq!(value("Key"), Some(Value::Text("A minor · 8A".into())));
    assert_eq!(value("Loudness"), Some(Value::Text("-8.5 dB".into())));
    assert_eq!(value("Valence"), Some(Value::Text("50 %".into())));
    assert_eq!(value("Energy"), None);
  }

  #[test]
  fn credits_show_a_role_only_where_the_engine_names_one_and_never_invent_writers() {
    let block = credits_block(&loaded()).unwrap();
    assert_eq!(block.rows.len(), 2);
    assert!(matches!(&block.rows[0].value, Value::Link(text, _) if text == "Nia · Main artist"));
    assert!(matches!(&block.rows[1].value, Value::Text(text) if text == "Tomas · Featured artist"));
    let mut plain = loaded();
    for artist in &mut plain.artists {
      artist.role = None;
    }
    assert!(credits_block(&plain).is_none());
    assert!(!block.rows.iter().any(|row| matches!(&row.value,
      Value::Text(t) | Value::Link(t, _) if t.contains("Written") || t.contains("Producer"))));
  }
}
