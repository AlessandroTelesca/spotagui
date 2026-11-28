//! The user's volume and the engine's: the maximum-volume setting maps the slider's 0..100 onto
//! 0..cap of the engine's volume. Pure functions, no `egui` and no engine in them, shared by the
//! bar (what it shows) and the runtime (what the engine is sent).
//!
//! Where the cap is applied: every control in the window sends the slider's own value
//! (`Action::SetVolume(user)`), and the runtime turns that into the engine's value on its way in
//! ([`capped`]), so the bar, the wheel, the keys, the small layout and the device popup cannot
//! disagree. The bar shows [`user_volume`] of what the engine reports.

use crate::core::action::Action;
use std::sync::atomic::{AtomicU8, Ordering};

/// The lowest maximum volume Preferences offers, in percent.
pub const MIN_CAP: u8 = 10;

/// The cap as the window uses it right now; the settings handle keeps it current.
static CAP: AtomicU8 = AtomicU8::new(100);

/// The maximum volume in percent, 10 to 100.
pub fn cap() -> u8 {
  CAP.load(Ordering::Relaxed)
}

pub(super) fn set_cap(percent: u8) {
  CAP.store(percent.clamp(MIN_CAP, 100), Ordering::Relaxed);
}

/// The engine's volume for the user's slider position `user` (0 to 100) when the slider's top is
/// `cap` percent of the engine's: `user * cap / 100`, rounded. At cap 100 it is `user`.
pub fn engine_volume(user: u8, cap: u8) -> u8 {
  let cap = u32::from(cap.clamp(MIN_CAP, 100));
  ((u32::from(user.min(100)) * cap + 50) / 100) as u8
}

/// The slider position (0 to 100) that shows the engine's volume `engine` under `cap`: the
/// inverse of [`engine_volume`], and 100 for a volume above the cap (set by another client).
pub fn user_volume(engine: u8, cap: u8) -> u8 {
  let cap = u32::from(cap.clamp(MIN_CAP, 100));
  ((u32::from(engine.min(100)) * 100 + cap / 2) / cap).min(100) as u8
}

/// What the engine is sent for `action` under `cap`, given the engine's volume `engine` and the
/// step of the volume keys. Only the three volume actions change, and none at cap 100.
pub fn capped(action: Action, engine: u8, step: u8, cap: u8) -> Action {
  if cap >= 100 {
    return action;
  }
  let user = user_volume(engine, cap);
  match action {
    Action::SetVolume(user) => Action::SetVolume(engine_volume(user, cap)),
    Action::VolumeUp => Action::SetVolume(engine_volume(user.saturating_add(step).min(100), cap)),
    Action::VolumeDown => Action::SetVolume(engine_volume(user.saturating_sub(step), cap)),
    other => other,
  }
}

/// What the runtime has told the engine and MPRIS about the volume, so each is told once.
#[derive(Debug, Default)]
pub struct Watch {
  cap: Option<u8>,
  mpris: Option<u8>,
}

impl Watch {
  /// The cap changed since the last call: the engine volume to send now so the slider keeps its
  /// position under the new cap. Nothing on the first call (there is no old cap to keep).
  pub fn resend(&mut self, engine: u8, cap: u8) -> Option<u8> {
    let old = self.cap.replace(cap)?;
    (old != cap).then(|| engine_volume(user_volume(engine, old), cap))
  }

  /// The volume to publish on MPRIS now, if it differs from the last one published. It is the
  /// engine's own 0..100, because `playerctl volume X` is written back as the engine's volume
  /// by the engine's MPRIS handler, so a read and a write mean the same thing.
  pub fn mpris(&mut self, engine: u8) -> Option<u8> {
    (self.mpris.replace(engine) != Some(engine)).then_some(engine)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_slider_position_maps_onto_zero_to_the_maximum_volume_and_back() {
    assert_eq!(engine_volume(100, 40), 40);
    assert_eq!(engine_volume(50, 40), 20);
    assert_eq!(engine_volume(0, 40), 0);
    assert_eq!(engine_volume(77, 100), 77);
    assert_eq!(user_volume(40, 40), 100);
    assert_eq!(user_volume(20, 40), 50);
    // Set from outside above the cap: shows full.
    assert_eq!(user_volume(90, 40), 100);
    assert_eq!(user_volume(100, 10), 100);
    // The ends and an out-of-range cap clamp.
    assert_eq!(engine_volume(200, 40), 40);
    assert_eq!(engine_volume(100, 0), 10);
    assert_eq!(engine_volume(100, 250), 100);
    // A round trip settles: the engine value read back and sent again does not drift.
    for cap in [10, 25, 40, 70, 100] {
      for user in 0..=100u8 {
        let engine = engine_volume(user, cap);
        assert_eq!(
          engine_volume(user_volume(engine, cap), cap),
          engine,
          "{user}@{cap}"
        );
      }
    }
    for user in 0..=100u8 {
      assert_eq!(user_volume(engine_volume(user, 100), 100), user);
    }
  }

  #[test]
  fn at_cap_100_every_action_goes_through_unchanged() {
    for action in [
      Action::SetVolume(37),
      Action::VolumeUp,
      Action::VolumeDown,
      Action::NextTrack,
    ] {
      assert_eq!(capped(action.clone(), 50, 10, 100), action);
    }
  }

  #[test]
  fn under_a_cap_the_slider_value_and_the_volume_keys_become_engine_volumes() {
    // Slider at the top with a cap of 40: the engine gets 40.
    assert_eq!(
      capped(Action::SetVolume(100), 0, 10, 40),
      Action::SetVolume(40)
    );
    // The engine is at 20 (the slider's 50 %): a key step is 10 slider points, so 60 % = 24.
    assert_eq!(capped(Action::VolumeUp, 20, 10, 40), Action::SetVolume(24));
    assert_eq!(
      capped(Action::VolumeDown, 20, 10, 40),
      Action::SetVolume(16)
    );
    // At the top and at the bottom they stay there.
    assert_eq!(capped(Action::VolumeUp, 40, 10, 40), Action::SetVolume(40));
    assert_eq!(capped(Action::VolumeDown, 0, 10, 40), Action::SetVolume(0));
    // An engine volume set above the cap from outside counts as 100 %.
    assert_eq!(capped(Action::VolumeUp, 90, 10, 40), Action::SetVolume(40));
    assert_eq!(
      capped(Action::VolumeDown, 90, 10, 40),
      Action::SetVolume(36)
    );
    // Other actions are not touched.
    assert_eq!(capped(Action::NextTrack, 20, 10, 40), Action::NextTrack);
  }

  #[test]
  fn changing_the_cap_resends_the_volume_that_keeps_the_slider_where_it_was() {
    let mut watch = Watch::default();
    // The first look only learns the cap.
    assert_eq!(watch.resend(50, 100), None);
    assert_eq!(watch.resend(50, 100), None);
    // 50 % of the engine at cap 100 is the slider's 50 %: at cap 40 that is 20.
    assert_eq!(watch.resend(50, 40), Some(20));
    assert_eq!(watch.resend(20, 40), None);
    // Back to 100: the slider's 50 % is 50 again.
    assert_eq!(watch.resend(20, 100), Some(50));
  }

  #[test]
  fn mpris_is_told_the_engine_volume_once_per_change() {
    let mut watch = Watch::default();
    assert_eq!(watch.mpris(100), Some(100));
    assert_eq!(watch.mpris(100), None);
    assert_eq!(watch.mpris(35), Some(35));
    assert_eq!(watch.mpris(35), None);
  }
}
