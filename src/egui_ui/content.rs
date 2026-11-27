//! The content area. For now it shows the connection state, the playing device, whatever boot
//! is saying or asking (the Spotify pairing link, a yes/no question), and the engine's status
//! line. Later steps replace its body with the pages; the entry point stays.

use super::link::Command;
use super::model::{ConnectionView, OnboardingView, Phase, PlaybackEngine, Snapshot, StatusView};
use super::style;
use crate::core::action::Action;
use eframe::egui::{RichText, ScrollArea, Ui};

pub fn show(ui: &mut Ui, view: &Snapshot) -> Vec<Command> {
  let mut commands = Vec::new();
  ScrollArea::vertical()
    .auto_shrink([false, false])
    .show(ui, |ui| {
      ui.vertical(|ui| {
        ui.label(
          RichText::new(connection_text(&view.phase, &view.connection)).font(style::serif(32.0)),
        );
        if view.stale.any() {
          quiet(ui, "Last session");
        }
        if let Some(device) = view
          .playback
          .device
          .as_deref()
          .filter(|_| *view.phase == Phase::Running)
        {
          quiet(ui, &device_line(device, view.playback.engine));
        }
        if let Phase::Refused(text) | Phase::Failed(text) = &*view.phase {
          ui.add_space(8.0);
          ui.label(RichText::new(text).color(style::TEXT_2));
        }
        onboarding(ui, &view.onboarding, &mut commands);
        if *view.phase == Phase::Running {
          show_soloist_notices(ui, &view.status, &mut commands);
        }
        status(ui, &view.status);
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

/// A quiet notice about Soloist and the one action its Dismiss button sends.
#[derive(Debug, PartialEq)]
pub struct Notice {
  pub text: String,
  pub dismiss: Action,
}

/// The Soloist notices the engine has raised. Setting Soloist up (download, API key) is done in
/// spotatui, and accepting the engine's offer only opens a settings screen this window has not
/// got, so the only answer offered is the one that closes it.
pub fn soloist_notices(status: &StatusView) -> Vec<Notice> {
  let mut notices = Vec::new();
  if status.soloist_offer {
    notices.push(Notice {
      text: "Spotify refuses audio keys for this account. Set up Soloist in spotatui's settings, \
             or pick another device."
        .to_owned(),
      dismiss: Action::AnswerSoloistOffer { set_up: false },
    });
  }
  if let Some(device) = &status.soloist_pairing {
    notices.push(Notice {
      text: format!(
        "Soloist is waiting to be paired. Open Spotify once and pick the device “{device}”."
      ),
      dismiss: Action::DismissSoloistPairing,
    });
  }
  notices
}

fn show_soloist_notices(ui: &mut Ui, status: &StatusView, commands: &mut Vec<Command>) {
  for notice in soloist_notices(status) {
    ui.add_space(16.0);
    ui.label(
      RichText::new(&notice.text)
        .font(style::regular(13.0))
        .color(style::TEXT_2),
    );
    if ui.button("Dismiss").clicked() {
      commands.push(Command::act(notice.dismiss));
    }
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

fn quiet(ui: &mut Ui, text: &str) {
  ui.label(
    RichText::new(text)
      .font(style::regular(13.0))
      .color(style::TEXT_2),
  );
}

fn onboarding(ui: &mut Ui, view: &OnboardingView, commands: &mut Vec<Command>) {
  if view.transcript.is_empty() && view.pending.is_none() {
    return;
  }
  ui.add_space(16.0);
  for line in view.transcript.lines() {
    transcript_line(ui, line);
  }
  if let Some(question) = &view.pending {
    ui.add_space(12.0);
    ui.label(RichText::new(&question.title).font(style::semibold(16.0)));
    ui.label(RichText::new(&question.body).color(style::TEXT_2));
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
fn transcript_line(ui: &mut Ui, line: &str) {
  ui.horizontal_wrapped(|ui| {
    ui.spacing_mut().item_spacing.x = 0.0;
    for part in split_links(line) {
      match part {
        Part::Text(text) => {
          ui.label(RichText::new(text).color(style::TEXT_2));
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

fn status(ui: &mut Ui, status: &StatusView) {
  if status.message.is_none() && status.api_error.is_empty() {
    return;
  }
  ui.add_space(16.0);
  if let Some(message) = &status.message {
    let color = if status.is_error {
      style::ERROR
    } else {
      style::TEXT_2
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
        .color(style::ERROR),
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
  fn the_offer_notice_appears_with_a_dismiss_that_answers_no_and_never_offers_setup() {
    assert!(soloist_notices(&StatusView::default()).is_empty());
    let notices = soloist_notices(&StatusView {
      soloist_offer: true,
      ..StatusView::default()
    });
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("Set up Soloist in spotatui"));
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
