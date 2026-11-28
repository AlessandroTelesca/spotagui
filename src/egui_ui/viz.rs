//! The visualizer's numbers, with no `egui` and no engine in them: the calm smoothing of the
//! band levels, the three bands the glow listens to, the capture's wanting rules, the one slot
//! the engine thread leaves its latest frame in, and a synthetic level source for `--offline`.
//! The constants are the mock's (`audioStep`, `drawGlow`); the QML's values they came from are
//! in `shell.qml` lines 483-492 and 534-572.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The bars cava is asked for (the mock's `NB`).
pub const BARS: usize = 48;

/// A bar rises towards its target with this time constant (seconds): the mock's `tau` when the
/// target is above the bar.
const ATTACK: f32 = 0.1;
/// A bar falls with this one while music plays, and with the shorter one when it is paused.
const DECAY_PLAYING: f32 = 0.5;
const DECAY_PAUSED: f32 = 0.33;
/// The three band averages follow the bars with this one (the mock's `.27`).
const BAND_TAU: f32 = 0.27;
/// The glow's tints follow the palette with this one (the mock's `.65`: about two seconds to settle).
pub const TINT_TAU: f32 = 0.65;
/// The glow's points follow their target intensity and colour weights with this one.
pub const POINT_TAU: f32 = 0.3;
/// The tints go once round the screen in this many seconds when it is quiet.
const ROTATION_SECONDS: f32 = 40.0;
/// How much faster they go when it is loud: `1 + RUSH * loud`, with `loud` at most [`LOUD_MAX`].
const RUSH: f32 = 1.5;
/// The loudness the rotation and the glow see: the mean of the bands, times this (the mock's `1.5`).
pub const LOUD_GAIN: f32 = 1.5;
/// A frame longer than this is taken as this long (the mock's `min(.1, …)`).
pub const MAX_STEP: f32 = 0.1;
/// The bars at rest: the mock's idle look, `.03 + .01 sin(i * .7)`.
fn idle_target(i: usize) -> f32 {
  0.03 + 0.01 * (i as f32 * 0.7).sin()
}

/// The smallest time constant used: `Off` (scale 0) must not divide by zero.
const MIN_TAU: f32 = 1e-3;

/// How far a value at `current` gets towards `target` in `dt` seconds with time constant `tau`.
/// Exact for a steady target, so the result does not depend on the frame rate.
pub fn approach(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
  current + (target - current) * (1.0 - (-dt / tau.max(MIN_TAU)).exp())
}

/// The mean of each third of `bars`: with 24 bars 0-7, 8-15 and 16-23 (bass, mids, highs), with
/// the mock's 48 bars 0-15, 16-31 and 32-47. Each is kept between 0 and 1.
pub fn fold_bands(bars: &[f32]) -> [f32; 3] {
  let third = bars.len() / 3;
  if third == 0 {
    return [0.0; 3];
  }
  std::array::from_fn(|k| {
    let part = &bars[k * third..(k + 1) * third];
    (part.iter().map(|v| v.clamp(0.0, 1.0)).sum::<f32>() / third as f32).clamp(0.0, 1.0)
  })
}

/// The loudness the glow and the rotation use, from the three smoothed bands: 0 to [`LOUD_GAIN`].
pub fn loudness(bands: &[f32; 3]) -> f32 {
  (bands.iter().sum::<f32>() * LOUD_GAIN / 3.0).clamp(0.0, LOUD_GAIN)
}

/// Degrees per second the tints go round: once in 40 s, up to 2.5 times as fast when loud.
pub fn rotation_speed(bands: &[f32; 3]) -> f32 {
  360.0 * (1.0 + RUSH * loudness(bands)) / ROTATION_SECONDS
}

/// The smoothed levels: the bars, their three bands and the tints' angle.
#[derive(Debug, Clone, PartialEq)]
pub struct Levels {
  pub bars: [f32; BARS],
  pub bands: [f32; 3],
  /// Where the tints are on their way round, in degrees (0 to 360).
  pub phi: f32,
}

impl Default for Levels {
  fn default() -> Self {
    Levels {
      bars: std::array::from_fn(idle_target),
      bands: [0.03; 3],
      phi: 0.0,
    }
  }
}

impl Levels {
  /// The idle look the bars take when nothing plays or nothing is heard.
  pub fn idle_targets() -> [f32; BARS] {
    std::array::from_fn(idle_target)
  }

  /// One frame of `dt` seconds towards `targets` (clamped to 0..1). Rises are quick, falls calm;
  /// `smoothing` (`VizSmoothing::scale`, 1 = the mock's look) scales every time constant.
  pub fn step(&mut self, targets: &[f32; BARS], playing: bool, dt: f32, smoothing: f32) {
    let dt = dt.clamp(0.0, MAX_STEP);
    let k = smoothing.max(0.0);
    let decay = k * if playing { DECAY_PLAYING } else { DECAY_PAUSED };
    for (bar, target) in self.bars.iter_mut().zip(targets) {
      let target = target.clamp(0.0, 1.0);
      let tau = if target > *bar { ATTACK * k } else { decay };
      *bar = approach(*bar, target, dt, tau).clamp(0.0, 1.0);
    }
    let raw = fold_bands(&self.bars);
    for (band, raw) in self.bands.iter_mut().zip(raw) {
      *band = approach(*band, raw, dt, BAND_TAU * k);
    }
    self.phi = (self.phi + rotation_speed(&self.bands) * dt) % 360.0;
  }

  /// Nothing moves any more at `targets`: every bar and band is within a hair of its target.
  pub fn settled(&self, targets: &[f32; BARS]) -> bool {
    const HAIR: f32 = 0.002;
    self
      .bars
      .iter()
      .zip(targets)
      .all(|(bar, target)| (bar - target).abs() < HAIR)
      && self
        .bands
        .iter()
        .zip(fold_bands(targets))
        .all(|(band, target)| (band - target).abs() < HAIR)
  }
}

/// The automatic gain's peak follows a louder frame with this time constant (seconds).
const GAIN_ATTACK: f32 = 0.3;
/// ... and forgets it with this one: quiet passages inside a song stay quieter than loud ones.
const GAIN_RELEASE: f32 = 3.0;
/// ... and with this one for [`QUICK_FOR`] seconds after the player's volume changed, so a
/// volume drop is not waited out at the slow release.
const GAIN_RELEASE_QUICK: f32 = 0.4;
const QUICK_FOR: f32 = 2.5;
/// A running peak under this is the capture's own noise floor (digital silence reads exactly 0;
/// a quiet device hiss is a few thousandths): the gain stops growing there, so the most it ever
/// applies is `1 / (2 * GAIN_FLOOR)` (250 times, 48 dB) once the peak is past twice the floor. That
/// covers a system volume near 1 %.
const GAIN_FLOOR: f32 = 1.0 / 500.0;

/// Makes the displayed levels independent of the volume. The capture hears the sound after the
/// player's volume (and, on PipeWire, very likely after the sink's volume too), so at a low volume
/// every level is small. This follows the loudest recent bar (`peak`: quick up, slow down) and
/// divides it out, so the loudest recent bar reaches the top whatever the volume. At full level
/// the gain is 1. It holds no volume curve: it only measures what arrives, so it is right for
/// any curve of the app's slider and for the system volume, which this window cannot read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gain {
  peak: f32,
  volume: Option<u8>,
  /// Seconds left of the quick release after the player's volume moved.
  quick: f32,
}

impl Gain {
  /// The gain now (at least 1; 1 while the capture only hears its noise floor, easing up to the
  /// full `1 / peak` as the peak rises from the floor to twice the floor).
  pub fn gain(&self) -> f32 {
    let full = 1.0 / self.peak.max(GAIN_FLOOR);
    let heard = (self.peak / GAIN_FLOOR - 1.0).clamp(0.0, 1.0);
    1.0 + (full - 1.0) * heard
  }

  /// The player's volume as the page knows it. A change only opens the quick release (a drop is
  /// followed within a second or so); nothing is guessed about how the player's volume maps to
  /// loudness (librespot's is logarithmic, Soloist's is its own).
  pub fn note_volume(&mut self, percent: u8) {
    if self.volume.is_some_and(|old| old != percent) {
      self.quick = QUICK_FOR;
    }
    self.volume = Some(percent);
  }

  /// One frame of real levels, `dt` seconds after the last: the levels at the current gain,
  /// clamped to 0..1. Anything not finite counts as 0.
  pub fn apply(&mut self, frame: &[f32; BARS], dt: f32) -> [f32; BARS] {
    let dt = dt.clamp(0.0, MAX_STEP);
    let clean = |v: f32| {
      if v.is_finite() {
        v.clamp(0.0, 1.0)
      } else {
        0.0
      }
    };
    let loudest = frame.iter().copied().map(clean).fold(0.0, f32::max);
    self.quick = (self.quick - dt).max(0.0);
    if self.peak == 0.0 {
      self.peak = loudest;
    } else if loudest > self.peak {
      self.peak = approach(self.peak, loudest, dt, GAIN_ATTACK);
    } else {
      let release = if self.quick > 0.0 {
        GAIN_RELEASE_QUICK
      } else {
        GAIN_RELEASE
      };
      self.peak = approach(self.peak, loudest, dt, release);
    }
    let gain = self.gain();
    frame.map(|v| (clean(v) * gain).clamp(0.0, 1.0))
  }
}

/// What a synthetic source plays (`SPOTAGUI_OFFLINE_VIZ`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synthetic {
  /// A slow beat with a falling spectrum, like the mock's fake audio.
  Beat,
  /// Nothing is heard.
  Silence,
  /// Everything near the top.
  Loud,
}

impl Synthetic {
  pub fn parse(text: &str) -> Option<Synthetic> {
    match text.trim() {
      "beat" | "1" | "" => Some(Synthetic::Beat),
      "silence" => Some(Synthetic::Silence),
      "loud" => Some(Synthetic::Loud),
      _ => None,
    }
  }

  /// The targets at `t` seconds: the mock's `targetStep` (76 bpm, a kick, a hat, a slow sweep, a
  /// little noise, then the neighbour smoothing and its monstercat falloff), deterministic.
  pub fn targets(self, t: f64) -> [f32; BARS] {
    match self {
      Synthetic::Silence => Levels::idle_targets(),
      Synthetic::Loud => {
        std::array::from_fn(|i| 0.8 + 0.15 * ((t as f32) * 1.3 + i as f32 * 0.4).sin())
      }
      Synthetic::Beat => beat(t),
    }
  }
}

fn noise(x: f32) -> f32 {
  let hash = |k: f32| {
    let s = (k * 127.1 + 311.7).sin() * 43758.547;
    s - s.floor()
  };
  let (i, f) = (x.floor(), x - x.floor());
  let u = f * f * (3.0 - 2.0 * f);
  hash(i) * (1.0 - u) + hash(i + 1.0) * u
}

fn beat(t: f64) -> [f32; BARS] {
  let t = t as f32;
  let f = 76.0 / 60.0;
  let ts = (t * f).rem_euclid(1.0) / f;
  let hs = ((t * f * 2.0).rem_euclid(1.0)) / (2.0 * f);
  let kick = (1.0 - (-ts / 0.05).exp()) * (-ts / 0.3).exp() * 1.7;
  let hat = (1.0 - (-hs / 0.03).exp()) * (-hs / 0.12).exp();
  let raw: [f32; BARS] = std::array::from_fn(|i| {
    let x = i as f32 / (BARS - 1) as f32;
    let shape = 0.12 + 0.62 * (-x * 2.3).exp();
    let sweep = 0.5 + 0.5 * (t * 0.37 + i as f32 * 0.33).sin();
    let bass = (-x * 5.0).exp();
    (shape * (0.5 + 0.3 * sweep)
      + kick * bass * 0.5
      + 0.13 * noise(t * 1.1 + i as f32 * 13.7) * (1.0 - x * 0.4)
      + hat * x * 0.07)
      .clamp(0.0, 1.0)
  });
  let smooth: [f32; BARS] = std::array::from_fn(|i| {
    0.25 * raw[i.saturating_sub(1)] + 0.5 * raw[i] + 0.25 * raw[(i + 1).min(BARS - 1)]
  });
  std::array::from_fn(|i| {
    (0..BARS)
      .map(|j| smooth[j] / 1.5_f32.powi((i as i32 - j as i32).abs()))
      .fold(smooth[i], f32::max)
  })
}

/// The capture is not asked for longer than this after the page was last on screen or the sound
/// last played, so a short pause does not close and reopen the device.
pub const LINGER: Duration = Duration::from_secs(5);
/// A capture that has not opened this long into the sound is called unavailable (the driver keeps
/// trying quietly; the page says so).
pub const OPEN_LIMIT: Duration = Duration::from_secs(6);
/// The window counts as watching the page this long after the page last drew a frame.
const WATCH_FRESH: Duration = Duration::from_millis(1500);

/// What the capture is doing, as the page can say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
  /// Not asked for, or still opening.
  Idle,
  /// Open: levels are coming.
  Open,
  /// Not supported here, or it did not open.
  Unavailable,
}

/// The engine thread's rules for the capture: it runs while the page was seen and sound was
/// playing, within the linger, and nothing else.
#[derive(Debug, Default)]
pub struct Feed {
  shown_at: Option<Instant>,
  sounded_at: Option<Instant>,
  /// When the capture began to be wanted without being open yet.
  waiting_since: Option<Instant>,
  capturing: bool,
  /// The page was on screen at the last note.
  watched: bool,
}

impl Feed {
  /// Takes in what is true now. `watched`: the page is on screen. `sounding`: this process plays
  /// at a volume above zero (the capture hears the whole computer, so it is only worth showing
  /// then). `capturing`: the driver's capture is open.
  pub fn note(&mut self, watched: bool, sounding: bool, capturing: bool, now: Instant) {
    if watched {
      self.shown_at = Some(now);
    }
    if sounding {
      self.sounded_at = Some(now);
    }
    self.capturing = capturing;
    self.watched = watched;
    if capturing || !self.wants_capture(true, now) {
      self.waiting_since = None;
    } else {
      self.waiting_since.get_or_insert(now);
    }
  }

  /// Whether the driver's capture should be open.
  pub fn wants_capture(&self, available: bool, now: Instant) -> bool {
    let recent =
      |at: Option<Instant>| at.is_some_and(|at| now.saturating_duration_since(at) < LINGER);
    available && recent(self.shown_at) && recent(self.sounded_at)
  }

  /// Whether frames should be read now: the capture is open and the page is still on screen.
  pub fn streaming(&self, available: bool, now: Instant) -> bool {
    self.capturing && self.watched && self.wants_capture(available, now)
  }

  pub fn status(&self, available: bool, now: Instant) -> Capture {
    if !available {
      return Capture::Unavailable;
    }
    if self.capturing {
      return Capture::Open;
    }
    match self.waiting_since {
      Some(since) if now.saturating_duration_since(since) >= OPEN_LIMIT => Capture::Unavailable,
      _ => Capture::Idle,
    }
  }
}

/// The meeting point of the window and the engine thread for visualizer data: the page says it
/// is on screen, the engine leaves its newest frame. Lock-free for the flag, one tiny mutex for
/// the frame; neither side waits for the other.
pub struct VizSlot {
  base: Instant,
  /// Milliseconds since `base` (plus one) when the page last drew; 0 while it is not shown.
  watched: AtomicU64,
  frame: Mutex<Option<(Instant, [f32; BARS])>>,
  capture: AtomicU8,
}

impl Default for VizSlot {
  fn default() -> Self {
    VizSlot {
      base: Instant::now(),
      watched: AtomicU64::new(0),
      frame: Mutex::new(None),
      capture: AtomicU8::new(0),
    }
  }
}

impl VizSlot {
  /// The window drew the visualizer page just now.
  pub fn watch(&self, now: Instant) {
    let ms = now.saturating_duration_since(self.base).as_millis() as u64 + 1;
    self.watched.store(ms, Ordering::Relaxed);
  }

  /// The window drew something else.
  pub fn unwatch(&self) {
    self.watched.store(0, Ordering::Relaxed);
  }

  /// The engine's side: the page drew within the last moment.
  pub fn watched(&self, now: Instant) -> bool {
    let at = self.watched.load(Ordering::Relaxed);
    at != 0
      && now.saturating_duration_since(self.base) < Duration::from_millis(at - 1) + WATCH_FRESH
  }

  /// The engine leaves its newest levels (any count; the first [`BARS`] are kept).
  pub fn publish(&self, bars: &[f32], now: Instant) {
    let mut frame = [0.0; BARS];
    for (slot, bar) in frame.iter_mut().zip(bars) {
      *slot = bar.clamp(0.0, 1.0);
    }
    *self.frame.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, frame));
  }

  /// The newest levels and when they were left, if any.
  pub fn latest(&self) -> Option<(Instant, [f32; BARS])> {
    *self.frame.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Forgets the levels (the capture closed).
  pub fn clear(&self) {
    *self.frame.lock().unwrap_or_else(PoisonError::into_inner) = None;
  }

  pub fn set_capture(&self, status: Capture) {
    self.capture.store(status as u8, Ordering::Relaxed);
  }

  pub fn capture(&self) -> Capture {
    match self.capture.load(Ordering::Relaxed) {
      1 => Capture::Open,
      2 => Capture::Unavailable,
      _ => Capture::Idle,
    }
  }
}

/// Levels older than this are not heard any more: the capture stopped bringing frames.
pub const STALE: Duration = Duration::from_millis(600);

/// The input the golden tests feed (self-contained, so a change to the synthetic source cannot
/// move it): a lively spectrum at 30 Hz, a fall to the idle look, then a paused player.
#[cfg(test)]
pub(crate) mod golden {
  use super::*;

  pub(crate) fn input(n: usize) -> ([f32; BARS], bool, f32) {
    let dt = if n < 45 { 1.0 / 30.0 } else { 1.0 / 60.0 };
    let live = |n: usize| -> [f32; BARS] {
      std::array::from_fn(|i| {
        let x = i as f32 / (BARS - 1) as f32;
        let kick = if n % 15 < 3 { 0.6 } else { 0.0 };
        (0.45 * (-x * 1.5).exp()
          + 0.25 * (n as f32 * 0.31 + i as f32 * 0.7).sin().abs()
          + kick * (-x * 3.0).exp())
        .clamp(0.0, 1.0)
      })
    };
    if n < 60 {
      (live(n), true, dt)
    } else if n < 75 {
      (Levels::idle_targets(), true, dt)
    } else {
      (live(n), false, dt)
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn run(levels: &mut Levels, target: f32, playing: bool, seconds: f32, fps: f32) {
    let targets = [target; BARS];
    for _ in 0..(seconds * fps).round() as usize {
      levels.step(&targets, playing, 1.0 / fps, 1.0);
    }
  }

  #[test]
  fn a_bar_rises_towards_a_step_input_without_overshooting_it() {
    let mut levels = Levels::default();
    let targets = [0.8; BARS];
    let mut last = levels.bars[0];
    for _ in 0..120 {
      levels.step(&targets, true, 1.0 / 60.0, 1.0);
      assert!(levels.bars[0] >= last && levels.bars[0] <= 0.8 + 1e-6);
      last = levels.bars[0];
    }
    assert!(last > 0.79, "{last}");
    // The attack is quick: 95% in about three time constants.
    let mut quick = Levels::default();
    run(&mut quick, 0.8, true, 0.3, 60.0);
    assert!(quick.bars[0] > 0.7, "{}", quick.bars[0]);
  }

  #[test]
  fn a_loud_bar_decays_calmly_to_the_idle_look_on_silence_within_four_seconds() {
    let mut levels = Levels::default();
    run(&mut levels, 1.0, true, 2.0, 60.0);
    assert!(levels.bars[0] > 0.99);
    let idle = Levels::idle_targets();
    // Calm: after a quarter of a second it has not dropped below half.
    for _ in 0..15 {
      levels.step(&idle, true, 1.0 / 60.0, 1.0);
    }
    assert!(levels.bars[0] > 0.55, "falls slowly: {}", levels.bars[0]);
    for _ in 0..225 {
      levels.step(&idle, true, 1.0 / 60.0, 1.0);
    }
    assert!(levels.settled(&idle), "{:?}", levels.bars[0]);
    assert!(levels.bars[0] < 0.05);
  }

  #[test]
  fn a_paused_player_lets_the_bars_fall_faster_than_a_playing_one() {
    let (mut playing, mut paused) = (Levels::default(), Levels::default());
    run(&mut playing, 1.0, true, 2.0, 60.0);
    paused.clone_from(&playing);
    let zero = [0.0; BARS];
    for _ in 0..30 {
      playing.step(&zero, true, 1.0 / 60.0, 1.0);
      paused.step(&zero, false, 1.0 / 60.0, 1.0);
    }
    assert!(paused.bars[0] < playing.bars[0]);
  }

  #[test]
  fn smoothing_gives_the_same_result_at_30_and_60_frames_per_second() {
    let mut slow = Levels::default();
    let mut fast = Levels::default();
    // A rise, then a fall.
    run(&mut slow, 0.9, true, 0.5, 30.0);
    run(&mut fast, 0.9, true, 0.5, 60.0);
    run(&mut slow, 0.2, true, 0.7, 30.0);
    run(&mut fast, 0.2, true, 0.7, 60.0);
    for k in 0..BARS {
      assert!((slow.bars[k] - fast.bars[k]).abs() < 0.01, "bar {k}");
    }
    for k in 0..3 {
      assert!((slow.bands[k] - fast.bands[k]).abs() < 0.01, "band {k}");
    }
    assert!(
      (slow.phi - fast.phi).abs() < 2.0,
      "{} {}",
      slow.phi,
      fast.phi
    );
  }

  #[test]
  fn the_bars_fold_into_bass_mids_and_highs_by_thirds() {
    // 24 bars: 0-7, 8-15, 16-23.
    let mut bars = [0.0; 24];
    bars[..8].fill(0.9);
    bars[8..16].fill(0.5);
    bars[16..].fill(0.1);
    let bands = fold_bands(&bars);
    assert!(
      (bands[0] - 0.9).abs() < 1e-6
        && (bands[1] - 0.5).abs() < 1e-6
        && (bands[2] - 0.1).abs() < 1e-6
    );
    // One loud bar at the edge of the mids does not leak into the bass.
    let mut one = [0.0; 24];
    one[8] = 1.0;
    assert_eq!(fold_bands(&one), [0.0, 0.125, 0.0]);
    // The mock's 48 bars fold the same way.
    let mut many = [0.0; 48];
    many[32..].fill(1.0);
    assert_eq!(fold_bands(&many), [0.0, 0.0, 1.0]);
    assert_eq!(fold_bands(&[]), [0.0; 3]);
  }

  #[test]
  fn levels_stay_between_zero_and_one_whatever_comes_in() {
    let mut levels = Levels::default();
    let wild: [f32; BARS] = std::array::from_fn(|i| if i % 2 == 0 { 7.0 } else { -3.0 });
    for _ in 0..200 {
      levels.step(&wild, true, 0.016, 1.0);
      assert!(levels
        .bars
        .iter()
        .chain(&levels.bands)
        .all(|v| (0.0..=1.0).contains(v)));
    }
    assert_eq!(fold_bands(&[9.0, 9.0, 9.0]), [1.0, 1.0, 1.0]);
    assert_eq!(fold_bands(&[-1.0, -1.0, -1.0]), [0.0, 0.0, 0.0]);
  }

  #[test]
  fn the_rotation_is_once_in_forty_seconds_when_quiet_and_at_most_three_and_a_quarter_times_that_when_loud(
  ) {
    assert!((rotation_speed(&[0.0; 3]) - 9.0).abs() < 1e-4);
    let loudest = rotation_speed(&[1.0; 3]);
    assert!((loudest - 9.0 * 3.25).abs() < 1e-3, "{loudest}");
    // Even out-of-range bands cannot push it past the bound.
    assert!(rotation_speed(&[50.0; 3]) <= loudest + 1e-3);
    assert!(rotation_speed(&[0.5; 3]) > 9.0 && rotation_speed(&[0.5; 3]) < loudest);
  }

  #[test]
  fn the_angle_stays_within_one_turn_and_a_long_frame_is_cut_short() {
    let mut levels = Levels::default();
    for _ in 0..5000 {
      levels.step(&[1.0; BARS], true, 0.1, 1.0);
      assert!((0.0..360.0).contains(&levels.phi));
    }
    let mut a = Levels::default();
    let mut b = Levels::default();
    a.step(&[0.5; BARS], true, 5.0, 1.0);
    b.step(&[0.5; BARS], true, MAX_STEP, 1.0);
    assert_eq!(a, b);
  }

  #[test]
  fn the_synthetic_sources_are_deterministic_and_in_range() {
    for mode in [Synthetic::Beat, Synthetic::Silence, Synthetic::Loud] {
      for t in [0.0, 0.3, 1.7, 12.5] {
        let a = mode.targets(t);
        assert_eq!(a, mode.targets(t));
        assert!(a.iter().all(|v| (0.0..=1.0).contains(v)), "{mode:?} {t}");
      }
    }
    assert!(Synthetic::Beat.targets(0.5)[0] > Synthetic::Beat.targets(0.5)[BARS - 1]);
    assert_eq!(Synthetic::Silence.targets(3.0), Levels::idle_targets());
    assert_eq!(Synthetic::parse("beat"), Some(Synthetic::Beat));
    assert_eq!(Synthetic::parse("nope"), None);
  }

  #[test]
  fn the_capture_is_wanted_only_while_the_page_is_seen_and_sound_plays_within_the_linger() {
    let t0 = Instant::now();
    let mut feed = Feed::default();
    assert!(!feed.wants_capture(true, t0));
    feed.note(true, false, false, t0);
    assert!(!feed.wants_capture(true, t0), "a paused player needs none");
    feed.note(true, true, false, t0);
    assert!(feed.wants_capture(true, t0));
    assert!(!feed.wants_capture(false, t0), "not available here");
    // The page is left: it lingers, then closes.
    feed.note(false, true, true, t0 + LINGER / 2);
    assert!(feed.wants_capture(true, t0 + LINGER / 2));
    feed.note(false, true, true, t0 + LINGER);
    assert!(!feed.wants_capture(true, t0 + LINGER));
    // The sound stops while the page stays: the same.
    let mut paused = Feed::default();
    paused.note(true, true, true, t0);
    paused.note(true, false, true, t0 + LINGER / 2);
    assert!(paused.wants_capture(true, t0 + LINGER / 2));
    paused.note(true, false, true, t0 + LINGER + Duration::from_millis(1));
    assert!(!paused.wants_capture(true, t0 + LINGER + Duration::from_millis(1)));
  }

  #[test]
  fn a_capture_that_does_not_open_is_called_unavailable_after_a_while_and_recovers_when_it_opens() {
    let t0 = Instant::now();
    let mut feed = Feed::default();
    feed.note(true, true, false, t0);
    assert_eq!(feed.status(true, t0), Capture::Idle);
    feed.note(true, true, false, t0 + OPEN_LIMIT);
    assert_eq!(feed.status(true, t0 + OPEN_LIMIT), Capture::Unavailable);
    feed.note(true, true, true, t0 + OPEN_LIMIT);
    assert_eq!(feed.status(true, t0 + OPEN_LIMIT), Capture::Open);
    assert_eq!(feed.status(false, t0), Capture::Unavailable);
    assert!(feed.streaming(true, t0 + OPEN_LIMIT));
  }

  #[test]
  fn frames_are_read_only_while_the_page_is_shown_though_the_capture_lingers() {
    let t0 = Instant::now();
    let mut feed = Feed::default();
    feed.note(true, true, true, t0);
    assert!(feed.streaming(true, t0));
    feed.note(false, true, true, t0 + Duration::from_secs(1));
    assert!(feed.wants_capture(true, t0 + Duration::from_secs(1)));
    assert!(!feed.streaming(true, t0 + Duration::from_secs(1)));
  }

  #[test]
  fn the_slot_carries_the_watch_flag_and_the_latest_frame_between_threads() {
    let slot = VizSlot::default();
    let now = Instant::now();
    assert!(!slot.watched(now));
    slot.watch(now);
    assert!(slot.watched(now));
    assert!(!slot.watched(now + WATCH_FRESH + Duration::from_millis(50)));
    slot.unwatch();
    assert!(!slot.watched(now));
    assert!(slot.latest().is_none());
    slot.publish(&[0.5, 2.0, -1.0], now);
    let (at, frame) = slot.latest().unwrap();
    assert_eq!((at, frame[..4].to_vec()), (now, vec![0.5, 1.0, 0.0, 0.0]));
    slot.clear();
    assert!(slot.latest().is_none());
    slot.set_capture(Capture::Unavailable);
    assert_eq!(slot.capture(), Capture::Unavailable);
  }

  /// The levels a steady beat shows after `seconds` at playback volume `volume` (linear).
  fn shown_at(volume: f32, seconds: f32) -> [f32; BARS] {
    let mut gain = Gain::default();
    let mut shown = [0.0; BARS];
    let frames = (seconds * 30.0) as usize;
    for n in 0..frames {
      let frame = Synthetic::Beat.targets(n as f64 / 30.0).map(|v| v * volume);
      shown = gain.apply(&frame, 1.0 / 30.0);
    }
    shown
  }

  #[test]
  fn the_same_music_scaled_by_001_005_03_and_1_shows_nearly_the_same_levels() {
    let full = shown_at(1.0, 20.0);
    for volume in [0.01, 0.05, 0.3] {
      let quiet = shown_at(volume, 20.0);
      for (k, (a, b)) in full.iter().zip(&quiet).enumerate() {
        assert!((a - b).abs() < 0.2, "bar {k} at {volume}: {a} against {b}");
      }
      let mean = |bars: &[f32; BARS]| bars.iter().sum::<f32>() / BARS as f32;
      assert!((mean(&full) - mean(&quiet)).abs() < 0.08, "{volume}");
    }
  }

  #[test]
  fn silence_stays_flat_noise_is_not_blown_up_and_nothing_is_nan() {
    let mut gain = Gain::default();
    for _ in 0..100 {
      assert_eq!(gain.apply(&[0.0; BARS], 0.033), [0.0; BARS]);
    }
    let noise = gain.apply(&[0.001; BARS], 0.033);
    assert!(noise.iter().all(|v| *v <= 0.04), "{}", noise[0]);
    let wild: [f32; BARS] = std::array::from_fn(|i| match i % 4 {
      0 => f32::NAN,
      1 => f32::INFINITY,
      2 => f32::NEG_INFINITY,
      _ => -2.0,
    });
    let out = gain.apply(&wild, 0.033);
    assert!(out.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    assert!(gain.gain().is_finite());
    assert_eq!(Gain::default().apply(&[0.0; BARS], 0.0), [0.0; BARS]);
  }

  #[test]
  fn a_loud_passage_after_a_quiet_one_is_shown_louder_and_a_quiet_one_after_a_loud_one_quieter() {
    let mut gain = Gain::default();
    let dt = 1.0 / 30.0;
    for _ in 0..300 {
      gain.apply(&[0.3; BARS], dt);
    }
    let quiet_settled = gain.apply(&[0.3; BARS], dt)[0];
    assert!(
      quiet_settled > 0.95,
      "a steady quiet song fills the bars: {quiet_settled}"
    );
    // Loud arrives: it is at the top within a second, and clipped for no longer than that.
    for _ in 0..30 {
      gain.apply(&[0.9; BARS], dt);
    }
    let loud = gain.apply(&[0.9; BARS], dt)[0];
    assert!(loud > 0.95, "{loud}");
    // Back to quiet: it shows quieter than the loud part for several seconds.
    for _ in 0..30 {
      gain.apply(&[0.3; BARS], dt);
    }
    let after = gain.apply(&[0.3; BARS], dt)[0];
    assert!(after < 0.75 * loud, "{after}");
    for _ in 0..600 {
      gain.apply(&[0.3; BARS], dt);
    }
    assert!(
      gain.apply(&[0.3; BARS], dt)[0] > 0.9,
      "and fills again after a long while"
    );
  }

  #[test]
  fn a_volume_drop_is_followed_within_two_seconds_whatever_curve_the_player_has() {
    let mut gain = Gain::default();
    for _ in 0..300 {
      gain.apply(&[0.8; BARS], 1.0 / 30.0);
      gain.note_volume(100);
    }
    // The player's volume halves but the capture hears a tenth (a logarithmic curve): no
    // linear ratio is assumed, the quick release catches up.
    gain.note_volume(50);
    let mut shown = 0.0;
    for _ in 0..60 {
      shown = gain.apply(&[0.08; BARS], 1.0 / 30.0)[0];
    }
    assert!(shown > 0.9, "{shown}");
    assert_eq!(Gain::default().gain(), 1.0);
  }

  #[test]
  fn a_level_far_under_any_music_is_the_noise_floor_and_is_not_amplified() {
    let mut gain = Gain::default();
    for _ in 0..300 {
      gain.apply(&[0.0015; BARS], 1.0 / 30.0);
    }
    assert!(gain.apply(&[0.0015; BARS], 1.0 / 30.0)[0] < 0.01);
    assert!(gain.gain() <= 1.001);
  }

  #[test]
  fn full_level_music_is_not_changed_by_the_gain() {
    let mut gain = Gain::default();
    let frame = [1.0; BARS];
    assert_eq!(gain.apply(&frame, 0.033), frame);
    assert_eq!(gain.gain(), 1.0);
  }

  #[test]
  fn medium_smoothing_is_the_mocks_own_look_and_lower_smoothing_is_more_reactive() {
    use crate::egui_ui::settings::VizSmoothing;
    assert_eq!(VizSmoothing::default(), VizSmoothing::Medium);
    assert_eq!(VizSmoothing::Medium.scale(), 1.0);
    // Medium equals the mock's constants: one attack step is `approach` with ATTACK.
    let mut levels = Levels::default();
    let start = levels.bars[0];
    levels.step(&[0.8; BARS], true, 0.02, VizSmoothing::Medium.scale());
    assert!((levels.bars[0] - approach(start, 0.8, 0.02, ATTACK)).abs() < 1e-6);
    let scales = VizSmoothing::ALL.map(VizSmoothing::scale);
    assert!(scales.windows(2).all(|w| w[0] < w[1]), "{scales:?}");
    // After one frame up, and after one frame down, a lower setting is nearer the target.
    let rise: Vec<f32> = scales
      .iter()
      .map(|k| {
        let mut l = Levels::default();
        l.step(&[0.9; BARS], true, 0.03, *k);
        l.bars[0]
      })
      .collect();
    assert!(rise.windows(2).all(|w| w[0] > w[1]), "{rise:?}");
    let fall: Vec<f32> = scales
      .iter()
      .map(|k| {
        let mut l = Levels::default();
        l.bars = [0.9; BARS];
        l.step(&[0.1; BARS], true, 0.03, *k);
        l.bars[0]
      })
      .collect();
    assert!(fall.windows(2).all(|w| w[0] < w[1]), "{fall:?}");
    // Off follows at once, with no division by zero.
    assert!((rise[0] - 0.9).abs() < 1e-4 && (fall[0] - 0.1).abs() < 1e-4);
  }

  /// Pinned before the glow styles were added: the Smooth look is exactly this, bit for bit.
  #[test]
  fn smooth_levels_match_the_numbers_captured_before_the_glow_styles() {
    let want: [(usize, f32, f32, f32, [f32; 3], f32); 5] = [
      (
        10,
        0.64770603,
        0.43526232,
        0.29212475,
        [0.41120857, 0.27960458, 0.21124461],
        4.6977715,
      ),
      (
        30,
        0.805671,
        0.49485242,
        0.31658795,
        [0.6402254, 0.43143916, 0.32672775],
        16.312183,
      ),
      (
        59,
        0.76684093,
        0.4516608,
        0.2991023,
        [0.67991775, 0.44960198, 0.34144467],
        29.87956,
      ),
      (
        74,
        0.4769164,
        0.28964785,
        0.19713865,
        [0.56954855, 0.38142303, 0.29210448],
        34.443367,
      ),
      (
        89,
        0.66312116,
        0.40034223,
        0.25934663,
        [0.56925404, 0.3839667, 0.29025078],
        38.77283,
      ),
    ];
    let mut levels = Levels::default();
    for n in 0..90 {
      let (targets, playing, dt) = golden::input(n);
      levels.step(&targets, playing, dt, 1.0);
      if let Some(row) = want.iter().find(|row| row.0 == n) {
        let got = (
          levels.bars[0],
          levels.bars[20],
          levels.bars[47],
          levels.bands,
          levels.phi,
        );
        assert_eq!(got, (row.1, row.2, row.3, row.4, row.5), "frame {n}");
      }
    }
  }

  #[test]
  fn approach_is_exact_for_a_steady_target() {
    let once = approach(0.0, 1.0, 0.2, 0.1);
    let twice = approach(approach(0.0, 1.0, 0.1, 0.1), 1.0, 0.1, 0.1);
    assert!((once - twice).abs() < 1e-6);
  }
}
