//! Soloist as the default engine, as decisions: whether to ask before the built-in player starts,
//! what each answer changes, when the setup panel opens by itself, and when the panel warns about
//! librespot. All pure functions over scalars; `runtime/egui.rs` and the window call them.

use super::model::{Pairing, SettingsView};

/// The engine row's id.
pub const ENGINE_ROW: &str = super::soloist::ENGINE;

/// The engine row's value for Soloist and librespot (the engine's option names).
pub const SOLOIST: &str = "Soloist";
pub const LIBRESPOT: &str = "librespot";

/// Why Soloist and what it needs, in one sentence: the startup question and the panel's warning
/// say the same thing.
pub const WARNING: &str = "Spotify refuses audio keys to the built-in player for some accounts, \
                           so tracks get skipped without playing.";

pub const QUESTION_TITLE: &str = "Use Soloist for playback?";
pub const QUESTION_BODY: &str = "Spotify refuses audio keys to the built-in player for some \
  accounts: with it, tracks get skipped without playing. Soloist is Spotify's own player and \
  needs a short one-time setup (download, API key, pairing).";
pub const USE_SOLOIST: &str = "Use Soloist";
pub const KEEP_BUILT_IN: &str = "Keep the built-in player";

/// What the startup decision looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupFacts {
  /// The config names librespot.
  pub engine_is_librespot: bool,
  /// Soloist is compiled in and Spotify ships a build for this system.
  pub soloist_available: bool,
  /// Native streaming is on and a Spotify session exists, so an engine would start.
  pub streaming_on: bool,
  /// The user already told spotagui to keep librespot.
  pub keep_librespot: bool,
}

/// Whether to hold the startup and ask before librespot could start.
pub fn should_ask(facts: StartupFacts) -> bool {
  facts.engine_is_librespot
    && facts.soloist_available
    && facts.streaming_on
    && !facts.keep_librespot
}

/// The two answers of the startup question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
  UseSoloist,
  KeepBuiltIn,
}

/// What an answer changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
  /// The engine setting becomes Soloist (written the engine's own way).
  pub engine_becomes_soloist: bool,
  /// `keep_librespot` is stored in spotagui's settings.
  pub store_keep_librespot: bool,
  /// The window opens on the setup panel.
  pub open_panel: bool,
  /// The built-in player may start in this run.
  pub librespot_may_start: bool,
}

pub fn effect(answer: Answer) -> Effect {
  match answer {
    Answer::UseSoloist => Effect {
      engine_becomes_soloist: true,
      store_keep_librespot: false,
      open_panel: true,
      librespot_may_start: false,
    },
    Answer::KeepBuiltIn => Effect {
      engine_becomes_soloist: false,
      store_keep_librespot: true,
      open_panel: false,
      librespot_may_start: true,
    },
  }
}

/// Whether the engine row of the panel names the given engine.
fn engine_value(settings: &SettingsView) -> Option<&str> {
  match &settings.row(super::soloist::ENGINE)?.value {
    super::model::RowValue::Choice { value, .. } => Some(value.as_str()),
    _ => None,
  }
}

/// Whether the setup panel should open by itself now: the engine is Soloist and something is
/// still missing (the player, the key, or the pairing), and it has not opened in this run yet.
pub fn open_panel_now(settings: &SettingsView, already_opened: bool) -> bool {
  settings.has_soloist
    && !already_opened
    && engine_value(settings) == Some(SOLOIST)
    && setup_missing(settings.installed, key_ready(settings), settings.pairing)
}

fn key_ready(settings: &SettingsView) -> bool {
  settings.key_from_env
    || matches!(
      settings.row(super::soloist::KEY).map(|row| &row.value),
      Some(super::model::RowValue::Secret { set: true })
    )
}

/// Something blocks Soloist: no player, no key, or it waits to be paired.
pub fn setup_missing(installed: bool, key_ready: bool, pairing: Pairing) -> bool {
  !installed || !key_ready || pairing == Pairing::Waiting
}

/// The warning under the engine row: only when the row names librespot.
pub fn librespot_warning(settings: &SettingsView) -> Option<&'static str> {
  (engine_value(settings) == Some(LIBRESPOT)).then_some(WARNING)
}

/// Whether a command is the engine row going back to librespot (which stores `keep_librespot`).
pub fn is_switch_to_librespot(id: &str, value: &str) -> bool {
  id == super::soloist::ENGINE && value == LIBRESPOT
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::egui_ui::model::{ChoiceOption, RowValue, SettingRow};

  fn facts(librespot: bool, available: bool, streaming: bool, keep: bool) -> StartupFacts {
    StartupFacts {
      engine_is_librespot: librespot,
      soloist_available: available,
      streaming_on: streaming,
      keep_librespot: keep,
    }
  }

  #[test]
  fn the_question_is_asked_only_for_librespot_with_soloist_available_streaming_on_and_no_keep() {
    for librespot in [false, true] {
      for available in [false, true] {
        for streaming in [false, true] {
          for keep in [false, true] {
            let expected = librespot && available && streaming && !keep;
            assert_eq!(
              should_ask(facts(librespot, available, streaming, keep)),
              expected,
              "{librespot} {available} {streaming} {keep}"
            );
          }
        }
      }
    }
  }

  #[test]
  fn using_soloist_changes_the_engine_opens_the_panel_and_never_lets_librespot_start() {
    let effect = effect(Answer::UseSoloist);
    assert!(effect.engine_becomes_soloist);
    assert!(effect.open_panel);
    assert!(!effect.librespot_may_start);
    assert!(!effect.store_keep_librespot);
  }

  #[test]
  fn keeping_the_built_in_player_stores_the_flag_and_changes_no_engine() {
    let effect = effect(Answer::KeepBuiltIn);
    assert!(effect.store_keep_librespot);
    assert!(effect.librespot_may_start);
    assert!(!effect.engine_becomes_soloist);
    assert!(!effect.open_panel);
  }

  fn view(engine: &str, installed: bool, key: bool, pairing: Pairing) -> SettingsView {
    let row = |id: &str, value: RowValue| SettingRow {
      id: id.to_owned(),
      name: String::new(),
      description: String::new(),
      value,
      button: None,
      enabled: true,
      hint: None,
    };
    SettingsView {
      rows: vec![
        row(
          crate::egui_ui::soloist::ENGINE,
          RowValue::Choice {
            value: engine.to_owned(),
            options: vec![ChoiceOption {
              value: SOLOIST.into(),
              label: SOLOIST.into(),
            }],
          },
        ),
        row(crate::egui_ui::soloist::KEY, RowValue::Secret { set: key }),
      ],
      has_soloist: true,
      installed,
      pairing,
      ..SettingsView::default()
    }
  }

  #[test]
  fn the_panel_opens_for_soloist_when_the_player_the_key_or_the_pairing_is_missing() {
    assert!(open_panel_now(
      &view(SOLOIST, false, true, Pairing::Paired),
      false
    ));
    assert!(open_panel_now(
      &view(SOLOIST, true, false, Pairing::Paired),
      false
    ));
    assert!(open_panel_now(
      &view(SOLOIST, true, true, Pairing::Waiting),
      false
    ));
  }

  #[test]
  fn the_panel_stays_closed_when_soloist_is_ready_or_the_engine_is_librespot() {
    assert!(!open_panel_now(
      &view(SOLOIST, true, true, Pairing::Paired),
      false
    ));
    assert!(!open_panel_now(
      &view(SOLOIST, true, true, Pairing::Starting),
      false
    ));
    assert!(!open_panel_now(
      &view(SOLOIST, true, true, Pairing::Off),
      false
    ));
    assert!(!open_panel_now(
      &view(LIBRESPOT, false, false, Pairing::Off),
      false
    ));
  }

  #[test]
  fn the_panel_opens_once_per_run() {
    let missing = view(SOLOIST, false, false, Pairing::Off);
    assert!(open_panel_now(&missing, false));
    assert!(!open_panel_now(&missing, true));
  }

  #[test]
  fn a_key_from_the_environment_counts_as_a_key() {
    let mut settings = view(SOLOIST, true, false, Pairing::Paired);
    settings.key_from_env = true;
    assert!(!open_panel_now(&settings, false));
  }

  #[test]
  fn the_panel_without_soloist_never_opens() {
    let mut settings = view(SOLOIST, false, false, Pairing::Off);
    settings.has_soloist = false;
    assert!(!open_panel_now(&settings, false));
  }

  #[test]
  fn the_librespot_warning_shows_only_while_the_row_names_librespot() {
    assert!(librespot_warning(&view(LIBRESPOT, true, true, Pairing::Off)).is_some());
    assert!(librespot_warning(&view(SOLOIST, true, true, Pairing::Off)).is_none());
    assert!(librespot_warning(&SettingsView::default()).is_none());
  }

  #[test]
  fn only_the_engine_row_set_to_librespot_counts_as_the_switch_back() {
    assert!(is_switch_to_librespot(
      crate::egui_ui::soloist::ENGINE,
      LIBRESPOT
    ));
    assert!(!is_switch_to_librespot(
      crate::egui_ui::soloist::ENGINE,
      SOLOIST
    ));
    assert!(!is_switch_to_librespot(
      crate::egui_ui::soloist::QUALITY,
      LIBRESPOT
    ));
  }
}
