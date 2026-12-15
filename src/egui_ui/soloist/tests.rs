use super::*;
use crate::core::app::App;
use crate::egui_ui::model::{ChoiceOption, RowButton};
use crate::egui_ui::publish::{pairing_of, setting_row, settings_view, soloist_texts};
use eframe::egui::{Context, Pos2, Rect};
use std::sync::Arc;

const SECRET: &str = "sekrit-key-123-do-not-show";

fn app_with_saved_key(dir: &std::path::Path) -> App {
  let mut app = App::default();
  app.user_config.path_to_config = Some(crate::core::user_config::UserConfigPaths {
    config_file_path: dir.join("config.yml"),
  });
  std::fs::write(
    dir.join("soloist_credentials.yml"),
    format!("api_key: {SECRET}\n"),
  )
  .unwrap();
  app
}

fn texts_of(view: &SettingsView) -> String {
  format!("{view:?}{}", serde_json::to_string(view).unwrap())
}

#[test]
fn the_settings_view_is_built_from_the_schema_with_options_value_and_availability() {
  let mut app = App::default();
  let view = settings_view(&app);
  assert!(view.has_soloist);
  // The at-login row is there only where a systemd user manager runs.
  let ids: Vec<_> = view
    .rows
    .iter()
    .map(|row| row.id.as_str())
    .filter(|id| *id != AT_LOGIN)
    .collect();
  assert_eq!(ids, vec![ENGINE, PATH, KEY, QUALITY, BITRATE]);
  let engine = view.row(ENGINE).unwrap();
  assert_eq!(engine.name, "Playback Engine");
  assert!(matches!(&engine.value, RowValue::Choice { value, options }
    if value == "librespot" && options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>() == ["librespot", "Soloist"]));
  let quality = view.row(QUALITY).unwrap();
  match &quality.value {
    RowValue::Choice { value, options } => {
      assert_eq!(value, "Lossless");
      let labels: Vec<_> = options.iter().map(|o| o.label.as_str()).collect();
      assert_eq!(labels, ["Normal", "High", "Very high", "Lossless"]);
    }
    other => panic!("quality is {other:?}"),
  }
  let bitrate = view.row(BITRATE).unwrap();
  assert!(matches!(&bitrate.value, RowValue::Choice { options, .. } if options.len() == 3));
  // Every Soloist row needs a Spotify session: off with the engine's hint until there is one.
  // (The at-login row needs none.)
  assert!(view
    .rows
    .iter()
    .filter(|row| row.id != AT_LOGIN)
    .all(|row| !row.enabled && row.hint.is_some()));
  assert_eq!(
    view.row(PATH).unwrap().button.as_ref().unwrap().label,
    "Download from Spotify"
  );
  app.spotify_connected = true;
  let view = settings_view(&app);
  assert!(view
    .rows
    .iter()
    .all(|row| row.enabled && row.hint.is_none()));
}

#[test]
fn the_api_key_never_reaches_a_published_view_its_debug_output_or_its_json() {
  let dir = tempfile::tempdir().unwrap();
  let mut app = app_with_saved_key(dir.path());
  // The engine does hold the key: its own row carries it.
  assert_eq!(app.saved_soloist_key(), SECRET);
  app.spotify_connected = true;
  let view = settings_view(&app);
  assert_eq!(view.row(KEY).unwrap().value, RowValue::Secret { set: true });
  let everything = texts_of(&view);
  assert!(!everything.contains(SECRET), "the key leaked: {everything}");
  assert!(!everything.contains("sekrit"));
  // A snapshot carries the view as an `Arc`; the page cache would store the playback view only.
  let snapshot = Snapshot {
    settings: Arc::new(view),
    ..Snapshot::default()
  };
  assert!(!texts_of(&snapshot.settings).contains(SECRET));
}

#[test]
fn a_secret_row_becomes_set_or_not_set_and_a_blank_key_counts_as_not_set() {
  use crate::core::app::{SettingItem, SettingValue};
  let item = |value: &str| SettingItem {
    id: KEY.into(),
    name: "Key".into(),
    description: String::new(),
    value: SettingValue::Secret(value.into()),
  };
  let row = |value: &str| setting_row(&item(value), |_, o| o.to_owned(), None, None);
  assert_eq!(row(SECRET).value, RowValue::Secret { set: true });
  assert_eq!(row("  ").value, RowValue::Secret { set: false });
  assert_eq!(row("").value, RowValue::Secret { set: false });
  assert!(!format!("{:?}", row(SECRET)).contains(SECRET));
}

#[test]
fn the_pairing_state_follows_waiting_then_logged_in_then_running() {
  assert_eq!(pairing_of(true, false, true), Pairing::Waiting);
  assert_eq!(pairing_of(true, true, true), Pairing::Waiting);
  assert_eq!(pairing_of(false, true, true), Pairing::Paired);
  assert_eq!(pairing_of(false, false, true), Pairing::Starting);
  assert_eq!(pairing_of(false, false, false), Pairing::Off);
}

#[test]
fn the_pairing_steps_name_this_apps_device_in_the_engines_words() {
  let texts = soloist_texts(crate::core::i18n::Language::En.strings(), "my-box");
  assert_eq!(texts.pair_steps.len(), 2);
  assert!(texts.pair_steps[1].contains("'my-box'"));
  assert_eq!(texts.steps.len(), 3);
  assert!(texts.body.contains("Soloist"));
}

#[test]
fn an_engine_change_and_a_quality_change_each_send_one_set_setting_with_the_raw_option() {
  assert_eq!(
    choose(ENGINE, "Soloist"),
    Command::act(Action::SetSetting {
      id: "behavior.playback_engine".into(),
      value: SettingInput::Text("Soloist".into()),
    })
  );
  assert_eq!(
    choose(QUALITY, "Very high"),
    Command::act(Action::SetSetting {
      id: "behavior.soloist_audio_quality".into(),
      value: SettingInput::Text("Very high".into()),
    })
  );
  assert_eq!(
    choose(BITRATE, "160"),
    Command::act(Action::SetSetting {
      id: "behavior.streaming_bitrate".into(),
      value: SettingInput::Text("160".into()),
    })
  );
}

#[test]
fn the_download_and_get_a_key_buttons_press_the_rows_own_button() {
  assert_eq!(
    press(PATH),
    Command::act(Action::PressSettingButton {
      id: "behavior.soloist_path".into()
    })
  );
  assert_eq!(
    press(KEY),
    Command::act(Action::PressSettingButton {
      id: "behavior.soloist_api_key".into()
    })
  );
}

fn path_row(busy: bool, enabled: bool) -> SettingRow {
  SettingRow {
    id: PATH.into(),
    name: "Soloist Path".into(),
    description: String::new(),
    value: RowValue::Text(String::new()),
    button: Some(RowButton {
      label: "Download from Spotify".into(),
      busy,
    }),
    enabled,
    hint: None,
  }
}

#[test]
fn the_download_button_is_off_while_a_download_runs_and_while_the_row_is_unavailable() {
  assert!(download_enabled(&path_row(false, true)));
  assert!(!download_enabled(&path_row(true, true)));
  assert!(!download_enabled(&path_row(false, false)));
}

#[test]
fn saving_a_key_sends_it_trimmed_and_empties_the_field_clearing_sends_an_empty_key() {
  let mut state = State::typed("  abc123  ");
  assert_eq!(
    state.submit_key(),
    Some(Command::act(Action::SetSetting {
      id: KEY.into(),
      value: SettingInput::Text("abc123".into()),
    }))
  );
  assert!(state.is_empty(), "the typed key must not outlive Save");
  let mut state = State::typed("   ");
  assert_eq!(state.submit_key(), None);
  assert!(state.is_empty());
  let mut state = State::typed("half typed");
  assert_eq!(
    state.clear_key(),
    Command::act(Action::SetSetting {
      id: KEY.into(),
      value: SettingInput::Text(String::new()),
    })
  );
  assert!(state.is_empty());
  let row = path_row(false, true);
  assert!(save_enabled(&row, "x") && !save_enabled(&row, "  "));
}

#[test]
fn the_footer_names_the_playing_engine_and_says_nothing_when_none_plays() {
  assert_eq!(engine_status(None), None);
  assert_eq!(
    engine_status(Some(PlaybackEngine::Soloist)).as_deref(),
    Some("Playing with Soloist")
  );
}

#[test]
fn at_most_one_busy_ring_shows_a_download_wins_over_the_pairing_ring() {
  assert!(pairing_ring(Pairing::Starting, false));
  assert!(pairing_ring(Pairing::Waiting, false));
  assert!(!pairing_ring(Pairing::Starting, true));
  assert!(!pairing_ring(Pairing::Paired, false));
  assert!(!pairing_ring(Pairing::Off, false));
}

fn demo_view(flags: &str) -> Snapshot {
  let mut snapshot = Snapshot::default();
  snapshot.phase = Arc::new(Phase::Running);
  let value = format!("{flags}");
  let view = SettingsView {
    rows: vec![
      SettingRow {
        id: ENGINE.into(),
        name: "Playback Engine".into(),
        description: "What plays".into(),
        value: RowValue::Choice {
          value: "Soloist".into(),
          options: vec![
            ChoiceOption {
              value: "librespot".into(),
              label: "librespot".into(),
            },
            ChoiceOption {
              value: "Soloist".into(),
              label: "Soloist".into(),
            },
          ],
        },
        button: None,
        enabled: true,
        hint: None,
      },
      path_row(value.contains("busy"), true),
    ],
    has_soloist: true,
    pairing: Pairing::Waiting,
    device_name: "spotagui".into(),
    texts: soloist_texts(crate::core::i18n::Language::En.strings(), "spotagui"),
    ..SettingsView::default()
  };
  snapshot.settings = Arc::new(view);
  snapshot
}

fn run_panel(view: &Snapshot, width: f32, state: &mut State) -> (Vec<Command>, Rect) {
  let ctx = Context::default();
  crate::egui_ui::style::install(&ctx);
  let mut commands = Vec::new();
  let mut used = Rect::NOTHING;
  for _ in 0..2 {
    let input = eframe::egui::RawInput {
      screen_rect: Some(Rect::from_min_size(
        Pos2::ZERO,
        eframe::egui::vec2(width, 900.0),
      )),
      ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
      commands = show(ui, view, &Palette::NEUTRAL, state);
      used = ui.min_rect();
    });
    output.textures_delta.clear();
  }
  (commands, used)
}

#[test]
fn the_panel_draws_at_a_wide_and_a_narrow_width_without_a_command_until_something_is_pressed() {
  for width in [990.0, 420.0] {
    let (commands, used) = run_panel(&demo_view("busy"), width, &mut State::default());
    assert!(commands.is_empty());
    assert!(
      used.width() <= width + 0.5,
      "{width}: used {}",
      used.width()
    );
    assert!(used.height() > 200.0);
  }
}

#[test]
fn a_view_without_soloist_rows_says_why_instead_of_drawing_rows() {
  let mut snapshot = Snapshot::default();
  let (commands, used) = run_panel(&snapshot, 700.0, &mut State::default());
  assert!(commands.is_empty());
  assert!(used.height() < 200.0);
  snapshot.phase = Arc::new(Phase::Running);
  assert!(unavailable(&snapshot.phase).contains("not available"));
  assert!(unavailable(&Phase::Connecting).contains("Waiting"));
}
