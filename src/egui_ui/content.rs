//! The content area: the pages with their top strip once the engine runs; before that (and while
//! boot asks a question) the connection state, whatever boot is saying or asking (the Spotify
//! pairing link, a yes/no question) and the engine's status line. The Soloist setup panel
//! replaces whichever is showing.

use super::cache::Covers;
use super::engine_choice;
use super::link::Command;
use super::model::{ConnectionView, OnboardingView, Phase, PlaybackEngine, Snapshot, StatusView};
use super::pages;
use super::soloist;
use super::style::{self, Palette};
use super::widgets::prefs::{self, Pill};
use super::widgets::{Icon, IconButton, Tone};
use crate::core::action::Action;
use eframe::egui::{Frame, Id, Key, Margin, RichText, ScrollArea, Ui};
use std::time::Instant;

/// What the content area remembers between frames.
#[derive(Default)]
pub struct State {
  /// The Soloist setup panel replaces the page.
  pub soloist_open: bool,
  pub soloist: soloist::State,
  /// The panel has opened by itself in this run (it does so once, and the user can close it).
  pub auto_opened: bool,
  /// The open page and the history behind it.
  pub pages: pages::State,
}

/// The margin of the screens that are not pages (the setup panel, the boot screen).
fn padded<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
  Frame::new()
    .inner_margin(Margin::symmetric(24, 4))
    .show(ui, add)
    .inner
}

#[allow(clippy::too_many_arguments)]
pub fn show(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  covers: &Covers,
  palette: &Palette,
  lyrics: &pages::LyricsEnv,
  viz: &pages::VizEnv,
  at: Instant,
) -> Vec<Command> {
  if *view.phase == Phase::Running
    && engine_choice::open_panel_now(&view.settings, state.auto_opened)
  {
    state.auto_opened = true;
    state.soloist_open = true;
  }
  if state.soloist_open {
    return padded(ui, |ui| soloist_page(ui, view, state, palette));
  }
  if *view.phase != Phase::Running || view.onboarding.pending.is_some() {
    return padded(ui, |ui| boot_page(ui, view, state, palette));
  }
  let mut commands = Vec::new();
  let mut soloist_open = state.soloist_open;
  let outcome = pages::show(
    ui,
    view,
    &mut state.pages,
    covers,
    palette,
    lyrics,
    viz,
    at,
    &mut |ui| {
      padded(ui, |ui| {
        show_soloist_notices(ui, &view.status, &mut soloist_open, palette, &mut commands);
        status(ui, palette, &view.status);
      });
    },
  );
  state.soloist_open = soloist_open || outcome.open_engine;
  commands.extend(outcome.commands);
  commands
}

/// Before the engine runs: what it is doing, and what boot asks.
fn boot_page(ui: &mut Ui, view: &Snapshot, state: &mut State, palette: &Palette) -> Vec<Command> {
  let mut commands = Vec::new();
  ScrollArea::vertical()
    .auto_shrink([false, false])
    .show(ui, |ui| {
      ui.vertical(|ui| {
        ui.label(
          RichText::new(connection_text(&view.phase, &view.connection)).font(style::serif(32.0)),
        );
        if view.stale.any() {
          quiet(ui, palette, "Last session");
        }
        let device = view
          .playback
          .device
          .as_deref()
          .filter(|_| *view.phase == Phase::Running);
        let setup_link = *view.phase == Phase::Running && view.settings.has_soloist;
        if device.is_some() || setup_link {
          // One line: where it plays, then the way to the engine's page.
          ui.horizontal(|ui| {
            if let Some(device) = device {
              quiet(ui, palette, &device_line(device, view.playback.engine));
            }
            if setup_link {
              // A quiet link, not a button: the setup is a page of its own.
              if ui
                .link(RichText::new("Playback engine…").font(style::regular(13.0)))
                .clicked()
              {
                state.soloist_open = true;
              }
            }
          });
        }
        if let Phase::Refused(text) | Phase::Failed(text) = &*view.phase {
          ui.add_space(8.0);
          ui.label(RichText::new(text).color(palette.text_2));
        }
        onboarding(ui, &view.onboarding, palette, &mut commands);
        if *view.phase == Phase::Running {
          show_soloist_notices(
            ui,
            &view.status,
            &mut state.soloist_open,
            palette,
            &mut commands,
          );
        }
        status(ui, palette, &view.status);
      });
    });
  commands
}

/// The playing-device line, with the engine when this app's own device plays.
pub fn device_line(device: &str, engine: Option<PlaybackEngine>) -> String {
  match engine {
    Some(engine) => format!("Playing on {device} · {}", engine.name()),
    None => format!("Playing on {device}"),
  }
}

/// The setup page: a close control and Escape (unless a text field is being edited) lead back.
fn soloist_page(
  ui: &mut Ui,
  view: &Snapshot,
  state: &mut State,
  palette: &Palette,
) -> Vec<Command> {
  let mut close = !state.soloist.editing() && ui.input(|input| input.key_pressed(Key::Escape));
  ui.horizontal(|ui| {
    let button = IconButton::new(Icon::Close, 34.0, 20.0, Tone::Plain)
      .show(ui, palette, Id::unique("soloist-close"))
      .on_hover_text("Close (Esc)");
    close |= button.clicked();
    ui.label(
      RichText::new("Close")
        .font(style::regular(13.0))
        .color(palette.text_2),
    );
  });
  if close {
    state.soloist_open = false;
    // The typed key does not outlive the page.
    state.soloist = soloist::State::default();
    return Vec::new();
  }
  let mut commands = Vec::new();
  ScrollArea::vertical()
    .auto_shrink([false, false])
    .show(ui, |ui| {
      commands = soloist::show(ui, view, palette, &mut state.soloist);
    });
  commands
}

/// A quiet notice about Soloist, the one action its Dismiss button sends, and whether it offers
/// to open the setup page.
#[derive(Debug, PartialEq)]
pub struct Notice {
  pub text: String,
  pub dismiss: Action,
  pub set_up: bool,
}

/// The Soloist notices the engine has raised. The offer's "Set up Soloist" opens this window's
/// own setup page (the engine's `AnswerSoloistOffer { set_up: true }` would only navigate a
/// settings route this window has not got), so the only answer sent is the one that closes it.
pub fn soloist_notices(status: &StatusView) -> Vec<Notice> {
  let mut notices = Vec::new();
  if status.soloist_offer {
    notices.push(Notice {
      text: "Spotify refuses audio keys for this account. Soloist, Spotify's own player, can \
             play it, or pick another device."
        .to_owned(),
      dismiss: Action::AnswerSoloistOffer { set_up: false },
      set_up: true,
    });
  }
  if let Some(device) = &status.soloist_pairing {
    notices.push(Notice {
      text: format!(
        "Soloist is waiting to be paired. Open Spotify once and pick the device “{device}”."
      ),
      dismiss: Action::DismissSoloistPairing,
      set_up: false,
    });
  }
  notices
}

fn show_soloist_notices(
  ui: &mut Ui,
  status: &StatusView,
  soloist_open: &mut bool,
  palette: &Palette,
  commands: &mut Vec<Command>,
) {
  for notice in soloist_notices(status) {
    ui.add_space(16.0);
    prefs::card(ui, palette, |ui| {
      ui.label(
        RichText::new(&notice.text)
          .font(style::regular(13.0))
          .color(palette.text_2),
      );
      ui.add_space(10.0);
      ui.horizontal(|ui| {
        if notice.set_up
          && prefs::pill_button(ui, palette, "Set up Soloist", true, Pill::Primary).clicked()
        {
          *soloist_open = true;
        }
        if prefs::pill_button(ui, palette, "Dismiss", true, Pill::Quiet).clicked() {
          commands.push(Command::act(notice.dismiss.clone()));
        }
      });
    });
  }
}

/// The headline: what the engine is doing.
pub fn connection_text(phase: &Phase, connection: &ConnectionView) -> String {
  match phase {
    Phase::Connecting => "Connecting…".to_owned(),
    Phase::Refused(_) => "Already running".to_owned(),
    Phase::Failed(_) => "Could not start".to_owned(),
    Phase::Running => match (&connection.user, connection.spotify_connected) {
      (Some(user), _) => format!("Connected as {user}"),
      (None, true) => "Connected".to_owned(),
      (None, false) => "Not connected to Spotify".to_owned(),
    },
  }
}

fn quiet(ui: &mut Ui, palette: &Palette, text: &str) {
  ui.label(
    RichText::new(text)
      .font(style::regular(13.0))
      .color(palette.text_2),
  );
}

fn onboarding(ui: &mut Ui, view: &OnboardingView, palette: &Palette, commands: &mut Vec<Command>) {
  if view.transcript.is_empty() && view.pending.is_none() {
    return;
  }
  ui.add_space(16.0);
  for line in view.transcript.lines() {
    transcript_line(ui, palette, line);
  }
  if let Some(question) = &view.pending {
    ui.add_space(12.0);
    if let Some((yes, no)) = &question.labels {
      // The same block and buttons as the Soloist notices.
      prefs::card(ui, palette, |ui| {
        ui.label(
          RichText::new(&question.title)
            .font(style::semibold(16.0))
            .color(palette.text),
        );
        ui.add_space(4.0);
        ui.label(
          RichText::new(&question.body)
            .font(style::regular(13.0))
            .color(palette.text_2),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
          if prefs::pill_button(ui, palette, yes, true, Pill::Primary).clicked() {
            commands.push(Command::Answer {
              seq: question.seq,
              yes: true,
            });
          }
          if prefs::pill_button(ui, palette, no, true, Pill::Quiet).clicked() {
            commands.push(Command::Answer {
              seq: question.seq,
              yes: false,
            });
          }
        });
      });
      return;
    }
    ui.label(RichText::new(&question.title).font(style::semibold(16.0)));
    ui.label(RichText::new(&question.body).color(palette.text_2));
    ui.add_space(4.0);
    ui.label(RichText::new(&question.question).font(style::medium(14.0)));
    ui.horizontal(|ui| {
      if ui.button("Yes").clicked() {
        commands.push(Command::Answer {
          seq: question.seq,
          yes: true,
        });
      }
      if ui.button("No").clicked() {
        commands.push(Command::Answer {
          seq: question.seq,
          yes: false,
        });
      }
    });
  }
}

/// One transcript line; a web address in it is a link to the browser, and the text stays selectable.
fn transcript_line(ui: &mut Ui, palette: &Palette, line: &str) {
  ui.horizontal_wrapped(|ui| {
    ui.spacing_mut().item_spacing.x = 0.0;
    for part in split_links(line) {
      match part {
        Part::Text(text) => {
          ui.label(RichText::new(text).color(palette.text_2));
        }
        Part::Link(url) => {
          let response = ui.link(url).on_hover_text("Open in the browser");
          if response.clicked() {
            if let Err(e) = open::that_detached(url) {
              log::warn!("could not open {url}: {e}");
            }
          }
          response.context_menu(|ui| {
            if ui.button("Copy link").clicked() {
              ui.ctx().copy_text(url.to_owned());
              ui.close();
            }
          });
        }
      }
    }
  });
}

fn status(ui: &mut Ui, palette: &Palette, status: &StatusView) {
  if status.message.is_none() && status.api_error.is_empty() {
    return;
  }
  ui.add_space(16.0);
  if let Some(message) = &status.message {
    let color = if status.is_error {
      palette.error
    } else {
      palette.text_2
    };
    ui.label(
      RichText::new(message)
        .font(style::regular(13.0))
        .color(color),
    );
  }
  if !status.api_error.is_empty() && status.message.as_deref() != Some(status.api_error.as_str()) {
    ui.label(
      RichText::new(&status.api_error)
        .font(style::regular(13.0))
        .color(palette.error),
    );
  }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Part<'a> {
  Text(&'a str),
  Link(&'a str),
}

/// Splits `line` into plain text and the `http(s)://` addresses in it. An address ends at
/// whitespace, and sentence punctuation after it stays text.
pub fn split_links(line: &str) -> Vec<Part<'_>> {
  let mut parts = Vec::new();
  let mut rest = line;
  while let Some(start) = ["https://", "http://"]
    .iter()
    .filter_map(|scheme| rest.find(scheme))
    .min()
  {
    if start > 0 {
      parts.push(Part::Text(&rest[..start]));
    }
    let tail = &rest[start..];
    let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
    let address = tail[..end].trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '"', '\'']);
    parts.push(Part::Link(address));
    rest = &tail[address.len()..];
  }
  if !rest.is_empty() {
    parts.push(Part::Text(rest));
  }
  parts
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::viz::VizSlot;

  #[test]
  fn an_address_in_a_pairing_line_becomes_a_link_between_two_texts() {
    assert_eq!(
      split_links(
        "Log in to Spotify: open https://example.org/pair?x=1 and confirm the code AB-CD."
      ),
      vec![
        Part::Text("Log in to Spotify: open "),
        Part::Link("https://example.org/pair?x=1"),
        Part::Text(" and confirm the code AB-CD."),
      ]
    );
  }

  #[test]
  fn punctuation_after_an_address_is_not_part_of_it() {
    assert_eq!(
      split_links("see https://example.org."),
      vec![
        Part::Text("see "),
        Part::Link("https://example.org"),
        Part::Text(".")
      ]
    );
  }

  #[test]
  fn a_line_without_an_address_is_one_text() {
    assert_eq!(split_links("Testing… OK"), vec![Part::Text("Testing… OK")]);
    assert_eq!(split_links(""), Vec::<Part>::new());
  }

  #[test]
  fn two_addresses_in_one_line_are_two_links() {
    let parts = split_links("http://a.example https://b.example");
    assert_eq!(
      parts,
      vec![
        Part::Link("http://a.example"),
        Part::Text(" "),
        Part::Link("https://b.example"),
      ]
    );
  }

  #[test]
  fn the_device_line_names_the_engine_when_this_apps_own_device_plays() {
    assert_eq!(
      device_line("spotagui", Some(PlaybackEngine::Soloist)),
      "Playing on spotagui · Soloist"
    );
    assert_eq!(
      device_line("spotagui", Some(PlaybackEngine::Librespot)),
      "Playing on spotagui · librespot"
    );
    assert_eq!(device_line("Phone", None), "Playing on Phone");
  }

  #[test]
  fn the_offer_notice_offers_the_setup_page_and_its_dismiss_answers_no() {
    assert!(soloist_notices(&StatusView::default()).is_empty());
    let notices = soloist_notices(&StatusView {
      soloist_offer: true,
      ..StatusView::default()
    });
    assert_eq!(notices.len(), 1);
    assert!(!notices[0].text.contains("spotatui"));
    assert!(notices[0].set_up);
    assert_eq!(
      notices[0].dismiss,
      Action::AnswerSoloistOffer { set_up: false }
    );
  }

  #[test]
  fn the_pairing_notice_names_the_device_and_dismisses_the_guide() {
    let notices = soloist_notices(&StatusView {
      soloist_pairing: Some("spotagui".into()),
      ..StatusView::default()
    });
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("“spotagui”"));
    assert_eq!(notices[0].dismiss, Action::DismissSoloistPairing);
    assert!(!notices[0].set_up);
  }

  fn run_page(state: &mut State, events: Vec<eframe::egui::Event>) {
    use eframe::egui::{Context, Pos2, Rect};
    let ctx = Context::default();
    style::install(&ctx);
    let input = eframe::egui::RawInput {
      screen_rect: Some(Rect::from_min_size(
        Pos2::ZERO,
        eframe::egui::vec2(800.0, 600.0),
      )),
      events,
      ..Default::default()
    };
    let view = Snapshot::default();
    let mut output = ctx.run_ui(input, |ui| {
      show(
        ui,
        &view,
        state,
        &Covers::off(),
        &Palette::NEUTRAL,
        &pages::LyricsEnv {
          track: None,
          offset_ms: 0,
        },
        &pages::VizEnv {
          slot: &VizSlot::default(),
          style: crate::egui_ui::settings::VizStyle::Bars,
          synthetic: None,
        },
        Instant::now(),
      );
    });
    output.textures_delta.clear();
  }

  fn escape() -> eframe::egui::Event {
    eframe::egui::Event::Key {
      key: Key::Escape,
      physical_key: Some(Key::Escape),
      pressed: true,
      repeat: false,
      modifiers: eframe::egui::Modifiers::NONE,
    }
  }

  #[test]
  fn escape_closes_the_soloist_page_and_drops_a_typed_key_but_not_while_the_key_field_is_edited() {
    let mut state = State {
      soloist_open: true,
      soloist: soloist::State::typed("half-typed"),
      auto_opened: true,
      ..State::default()
    };
    run_page(&mut state, vec![escape()]);
    assert!(!state.soloist_open);
    assert!(
      state.soloist.is_empty(),
      "the typed key must not outlive the page"
    );
    // While the field has the focus, Escape only leaves the field.
    let mut state = State {
      soloist_open: true,
      soloist: soloist::State::editing_with("x"),
      auto_opened: true,
      ..State::default()
    };
    run_page(&mut state, vec![escape()]);
    assert!(state.soloist_open);
  }

  #[test]
  fn the_headline_follows_the_phase_and_the_user() {
    let user = ConnectionView {
      spotify_connected: true,
      user: Some("Mo".into()),
    };
    assert_eq!(
      connection_text(&Phase::Connecting, &ConnectionView::default()),
      "Connecting…"
    );
    assert_eq!(connection_text(&Phase::Running, &user), "Connected as Mo");
    assert_eq!(
      connection_text(&Phase::Running, &ConnectionView::default()),
      "Not connected to Spotify"
    );
    assert_eq!(
      connection_text(&Phase::Refused("x".into()), &user),
      "Already running"
    );
  }
}
