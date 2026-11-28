//! The user's volume and the engine's. The maximum-volume setting ("cap") is applied in one of
//! two ways, per playback engine ([`uses_internal_gain`]):
//!
//! - **Internally** (librespot and the decoded sources): the engine volume IS the slider, so
//!   Spotify Connect, MPRIS and `playerctl` see 100 % at the top, and the cap becomes an output
//!   gain inside the player ([`cap_gain`], pushed to `infra::player::gain` and the decoded
//!   sources' sink). [`cap`] is then 100 and the mapping below is the identity.
//! - **On Soloist's audio stream** (Soloist has no gain setting): the cap lowers the volume of
//!   Soloist's own sink-input (`infra::soloist::stream_gain`), and the mapping is the identity too.
//! - **By scaling the volume** (Soloist, when no stream control is found): the slider's 0..100
//!   maps onto 0..cap of the engine volume.
//!
//! Pure functions, no `egui` and no engine in them apart from the two gain setters, shared by the
//! bar (what it shows) and the runtime (what the engine is sent).
//!
//! In the scaled case every control in the window sends the slider's own value
//! (`Action::SetVolume(user)`), and the runtime turns that into the engine's value on its way in
//! ([`capped`]), so the bar, the wheel, the keys, the small layout and the device popup cannot
//! disagree. The bar shows [`user_volume`] of what the engine reports.

use crate::core::action::Action;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// The lowest maximum volume Preferences offers, in percent.
pub const MIN_CAP: u8 = 10;

/// The user's maximum volume (the setting); the settings handle keeps it current.
static CAP: AtomicU8 = AtomicU8::new(100);

/// Whether the cap is applied inside the player (the output gain) rather than by scaling the
/// volume the engine is sent. True unless the playback engine is Soloist.
static INTERNAL: AtomicBool = AtomicBool::new(true);

/// The cap the slider mapping uses right now: 100 while the player applies the cap internally
/// (the slider and the engine volume are then the same number), the user's cap otherwise.
pub fn cap() -> u8 {
  if INTERNAL.load(Ordering::Relaxed) {
    100
  } else {
    user_cap()
  }
}

/// The maximum volume the user chose, 10 to 100, whichever way it is applied.
pub fn user_cap() -> u8 {
  CAP.load(Ordering::Relaxed)
}

pub(super) fn set_cap(percent: u8) {
  CAP.store(percent.clamp(MIN_CAP, 100), Ordering::Relaxed);
  push_gain();
}

/// Tells which playback engine is selected; called every tick, cheap. Why Soloist differs:
/// its volume is a number inside its own process (`set_volume` over its socket) and it has no
/// gain setting, so the cap can only be applied by scaling the volume it is sent.
pub fn set_soloist(soloist: bool) {
  let internal = uses_internal_gain(soloist);
  if INTERNAL.swap(internal, Ordering::Relaxed) != internal {
    push_gain();
  }
}

/// How the cap is applied, for the Preferences row's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
  /// Inside the player (librespot, the decoded sources).
  Gain,
  /// Soloist: the volume of its audio stream (`infra::soloist::stream_gain`).
  Stream,
  /// Soloist, no stream control found: the slider is scaled onto 0..cap of the engine volume.
  Scaled,
}

/// The method for the Preferences text. While the stream is not confirmed yet it still reads
/// `Stream` (that is the method wanted); only [`internal_for`] says what the volume does.
pub fn method(soloist: bool) -> Method {
  use crate::infra::soloist::stream_gain::Status;
  match (soloist, stream_status()) {
    (false, _) => Method::Gain,
    (true, Status::Stream | Status::Pending) => Method::Stream,
    (true, Status::Unavailable) => Method::Scaled,
  }
}

/// Whether the engine volume is the slider itself (the cap applied elsewhere). Pure. Under
/// Soloist only once the stream's volume has been set and confirmed: until then (start of
/// playback, a restarted Soloist, a lost stream) the volume stays scaled onto the cap, which is
/// already safe. *Why:* Soloist plays at the engine volume from its first sample, and the stream
/// only exists (and can be attenuated) after that, so the slider's full value would be a loud
/// burst. Order: the stream is lowered first, the engine volume rises after the confirmation
/// (`sync_volume` reads this after the controller took the result); on loss this turns false
/// first and the volume is lowered.
pub fn internal_for(soloist: bool, status: crate::infra::soloist::stream_gain::Status) -> bool {
  !soloist || status == crate::infra::soloist::stream_gain::Status::Stream
}

fn stream_status() -> crate::infra::soloist::stream_gain::Status {
  crate::infra::soloist::stream_gain::status()
}

/// The linear amplitude the Soloist stream should have for the user's cap.
pub fn stream_factor() -> f32 {
  cap_gain(user_cap())
}

/// The per-engine decision: librespot and the decoded sources apply the cap as an output gain,
/// and so does Soloist while its audio stream can be controlled; otherwise Soloist keeps the
/// scaled volume.
pub fn uses_internal_gain(soloist: bool) -> bool {
  internal_for(soloist, stream_status())
}

/// The linear output factor for a cap: librespot's own volume curve (`1000^(p/100 - 1)`, the
/// 60 dB logarithmic mapping both the native player and the decoded sources use) at `cap`
/// percent. *Why that curve:* the slider's top then sounds exactly like the old behaviour with
/// the engine volume at `cap` percent, so a 40 % cap is as loud as the old slider at 40.
pub fn cap_gain(cap: u8) -> f32 {
  match cap.clamp(MIN_CAP, 100) {
    100 => 1.0,
    cap => ((f64::from(cap) / 100.0 - 1.0) * 1000f64.ln()).exp() as f32,
  }
}

/// Hands the gain in force to the players (librespot's wrapper and the decoded sources' sink).
fn push_gain() {
  let gain = if INTERNAL.load(Ordering::Relaxed) {
    cap_gain(user_cap())
  } else {
    1.0
  };
  #[cfg(feature = "streaming")]
  crate::infra::player::gain::set_output_gain(gain);
  #[cfg(feature = "audio-decode")]
  crate::infra::audio::set_output_gain(gain);
  let _ = gain;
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
  /// position under the new cap. The first call counts the old cap as 100: the volume saved by
  /// a session that ended in stream mode is the slider's own, and Soloist (scaled until its
  /// stream is confirmed) must not start with it at a cap below 100.
  pub fn resend(&mut self, engine: u8, cap: u8) -> Option<u8> {
    let old = self.cap.replace(cap).unwrap_or(100);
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
  fn the_cap_gain_is_the_native_volume_curve_at_the_cap() {
    assert_eq!(cap_gain(100), 1.0);
    // 40 % on the 60 dB curve: 1000^(-0.6), the old slider at 40.
    assert!((cap_gain(40) - 0.015_849).abs() < 1e-5, "{}", cap_gain(40));
    // Out-of-range caps clamp to what Preferences offers.
    assert_eq!(cap_gain(200), 1.0);
    assert_eq!(cap_gain(0), cap_gain(MIN_CAP));
    // A lower cap is never louder.
    for cap in MIN_CAP..100 {
      assert!(cap_gain(cap) < cap_gain(cap + 1), "{cap}");
    }
  }

  #[test]
  fn soloist_scales_the_volume_until_its_stream_is_confirmed_and_again_after_a_loss() {
    use crate::infra::soloist::stream_gain::Status;
    // Not Soloist: always the player's own gain.
    for status in [Status::Pending, Status::Stream, Status::Unavailable] {
      assert!(internal_for(false, status));
    }
    // Soloist starts scaled, switches only on the confirmed apply, drops back on loss.
    assert!(!internal_for(true, Status::Pending));
    assert!(internal_for(true, Status::Stream));
    assert!(!internal_for(true, Status::Pending));
    assert!(!internal_for(true, Status::Unavailable));
    // The Preferences text names the wanted method while pending.
    assert_eq!(method(false), Method::Gain);
  }

  #[test]
  fn the_engine_volume_is_never_the_full_slider_before_the_stream_is_confirmed() {
    use crate::infra::soloist::stream_gain::Status;
    let user_cap = 40;
    for status in [Status::Pending, Status::Unavailable] {
      let cap = if internal_for(true, status) {
        100
      } else {
        user_cap
      };
      assert_eq!(
        capped(Action::SetVolume(100), 100, 10, cap),
        Action::SetVolume(40)
      );
    }
    // Cap 100: scaling is the identity, so there is no audible phase at all.
    assert_eq!(
      capped(Action::SetVolume(100), 100, 10, 100),
      Action::SetVolume(100)
    );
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
    // The first look at cap 100 only learns the cap.
    assert_eq!(watch.resend(50, 100), None);
    assert_eq!(watch.resend(50, 100), None);
    // 50 % of the engine at cap 100 is the slider's 50 %: at cap 40 that is 20.
    assert_eq!(watch.resend(50, 40), Some(20));
    assert_eq!(watch.resend(20, 40), None);
    // Back to 100: the slider's 50 % is 50 again.
    assert_eq!(watch.resend(20, 100), Some(50));
  }

  #[test]
  fn a_first_look_under_a_cap_scales_the_saved_slider_volume_down() {
    let mut watch = Watch::default();
    assert_eq!(watch.resend(100, 40), Some(40));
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
