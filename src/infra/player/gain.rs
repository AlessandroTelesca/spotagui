//! An output gain on top of librespot's volume: a linear factor (0.0 to 1.0) that multiplies the
//! samples after the mixer's own volume. The mixer, Spotify Connect and MPRIS never see it, so
//! they keep reporting the slider's volume, and it can change while a track plays (the player
//! reads it for every packet).
//!
//! Why a wrapper around the mixer's `VolumeGetter` and not a second mixer: librespot's `Player`
//! multiplies each sample by `attenuation_factor()` of the getter it was built with, which is the
//! one hook that sits after the Connect volume and before the sink, on every audio backend.

use librespot_playback::mixer::VolumeGetter;
use std::sync::atomic::{AtomicU32, Ordering};

/// The gain as `f32` bits; 1.0 is no change.
static OUTPUT_GAIN: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// Sets the gain, clamped to 0.0..=1.0 (a NaN counts as 1.0).
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn set_output_gain(gain: f32) {
  let gain = if gain.is_nan() {
    1.0
  } else {
    gain.clamp(0.0, 1.0)
  };
  OUTPUT_GAIN.store(gain.to_bits(), Ordering::Relaxed);
}

/// The gain in force.
pub fn output_gain() -> f32 {
  f32::from_bits(OUTPUT_GAIN.load(Ordering::Relaxed))
}

/// The mixer's soft volume times [`output_gain`].
pub(super) struct GainVolume(pub Box<dyn VolumeGetter + Send>);

impl VolumeGetter for GainVolume {
  #[inline]
  fn attenuation_factor(&self) -> f64 {
    self.0.attenuation_factor() * f64::from(output_gain())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::Mutex;

  /// The gain is one process-wide value: tests that set it take turns.
  static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

  struct Half;
  impl VolumeGetter for Half {
    fn attenuation_factor(&self) -> f64 {
      0.5
    }
  }

  #[test]
  fn the_wrapped_volume_is_the_mixer_volume_times_the_gain_and_follows_a_change_at_once() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let volume = GainVolume(Box::new(Half));
    set_output_gain(1.0);
    assert_eq!(volume.attenuation_factor(), 0.5);
    set_output_gain(0.25);
    assert_eq!(volume.attenuation_factor(), 0.125);
    set_output_gain(1.0);
  }

  #[test]
  fn the_gain_is_clamped_and_a_nan_means_no_change() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    set_output_gain(7.0);
    assert_eq!(output_gain(), 1.0);
    set_output_gain(-1.0);
    assert_eq!(output_gain(), 0.0);
    set_output_gain(f32::NAN);
    assert_eq!(output_gain(), 1.0);
  }
}
