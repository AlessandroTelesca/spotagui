//! The visualizer's numbers, with no `egui` and no engine in them: the calm smoothing of the
//! band levels, the three bands the glow listens to (the old calm ones and the quick, un-mirrored
//! ones of the Reactive glow style), the capture's wanting rules, the one slot the engine thread
//! leaves its latest frame in, and a synthetic level source for `--offline`.
//! The constants are the mock's (`audioStep`, `drawGlow`); the QML's values they came from are
//! in `shell.qml` lines 483-492 and 534-572.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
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
/// The Reactive glow's bands follow the un-mirrored spectrum with this one stage (seconds): 90 %
/// of a step in 0.115 s, which with the analyzer's lighter filter is a rise in about 0.1 s and a
/// fall in about 0.3 s, what the reference implementation's 90 ms animation on top of its
/// analyzer gives.
pub const GLOW_BAND_TAU: f32 = 0.05;
/// The Reactive glow's points follow their target with this one (a tenth of [`POINT_TAU`]).
pub const POINT_TAU_REACTIVE: f32 = 0.03;
/// The analyzer's noise reduction (cava's smoothing: 1 is the most, lower is quicker) while the
/// Reactive glow is on screen: the reference implementation's. The standard is 0.77.
pub const REACTIVE_NOISE_REDUCTION: f64 = 0.35;
/// The Reactive glow never divides the levels by more than this: the analyzer already levels
/// the input, so the third stage ([`Gain`]) only keeps a quiet device from showing nothing.
pub const REACTIVE_GAIN_CAP: f32 = 1.5;
/// How far a loud bin lifts its neighbours in the Reactive fold: a bin `d` places away is lifted
/// to at least `bin / 1.5^d` (the reference analyzer's `monstercat = 1.5`).
const SPREAD: f32 = 1.5;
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

/// The three bands of the Reactive glow: true bass, mids and highs, from the capture's bars.
///
/// The capture lists its bars in the display order of cava's stereo mode: bar 0 is the left
/// channel's highest bin, bar `n - 1` its lowest, bar `n` the right channel's lowest and the last
/// bar its highest (`n` = half the bars; `infra/audio/analyzer.rs:mirror_stereo_bands`), so bass is
/// in the middle and [`fold_bands`]' thirds are not frequency ranges. This takes the two channels'
/// mean per bin, `spec[k] = (bars[n - 1 - k] + bars[n + k]) / 2` with `k = 0` the lowest, lets
/// loud bins lift their neighbours ([`SPREAD`]) and returns the mean of the lowest, middle and
/// highest third of the bins, each between 0 and 1.
pub fn fold_spectrum(bars: &[f32]) -> [f32; 3] {
  let n = bars.len() / 2;
  if n < 3 {
    return [0.0; 3];
  }
  let at = |i: usize| bars[i].clamp(0.0, 1.0);
  let mut spec: Vec<f32> = (0..n).map(|k| (at(n - 1 - k) + at(n + k)) / 2.0).collect();
  let own = spec.clone();
  for (i, bin) in spec.iter_mut().enumerate() {
    for (j, other) in own.iter().enumerate() {
      *bin = bin.max(other / SPREAD.powi(i.abs_diff(j) as i32));
    }
  }
  let third = n / 3;
  std::array::from_fn(|k| {
    (spec[k * third..(k + 1) * third].iter().sum::<f32>() / third as f32).clamp(0.0, 1.0)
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
  /// The Reactive glow's bands ([`fold_spectrum`] of the levels, one short smoother). Only
  /// [`Levels::step_reactive`] moves them.
  pub glow_bands: [f32; 3],
  /// Where the tints are on their way round, in degrees (0 to 360).
  pub phi: f32,
}

impl Default for Levels {
  fn default() -> Self {
    Levels {
      bars: std::array::from_fn(idle_target),
      bands: [0.03; 3],
      glow_bands: [0.03; 3],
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
    let dt = self.follow(targets, playing, dt, smoothing);
    self.phi = (self.phi + rotation_speed(&self.bands) * dt) % 360.0;
  }

  /// The same frame for the Reactive glow: the bars and the calm bands move as in [`step`] (the
  /// Bars style and the lyric stack read them), the glow's own bands follow the targets before
  /// any of that, and the tints' rotation follows those.
  ///
  /// [`step`]: Levels::step
  pub fn step_reactive(&mut self, targets: &[f32; BARS], playing: bool, dt: f32, smoothing: f32) {
    let dt = self.follow(targets, playing, dt, smoothing);
    let tau = GLOW_BAND_TAU * smoothing.max(0.0);
    for (band, want) in self.glow_bands.iter_mut().zip(fold_spectrum(targets)) {
      *band = approach(*band, want, dt, tau).clamp(0.0, 1.0);
    }
    self.phi = (self.phi + rotation_speed(&self.glow_bands) * dt) % 360.0;
  }

  /// The bars and the calm bands one frame on; returns the frame's length, cut to [`MAX_STEP`].
  fn follow(&mut self, targets: &[f32; BARS], playing: bool, dt: f32, smoothing: f32) -> f32 {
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
    dt
  }

  /// The Reactive glow's bands are within a hair of their target.
  pub fn glow_settled(&self, targets: &[f32; BARS]) -> bool {
    self
      .glow_bands
      .iter()
      .zip(fold_spectrum(targets))
      .all(|(band, target)| (band - target).abs() < 0.002)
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
    self.apply_capped(frame, dt, f32::INFINITY)
  }

  /// [`apply`](Gain::apply) with the gain used on the frame held to at most `cap` (the peak
  /// tracking is the same either way).
  pub fn apply_capped(&mut self, frame: &[f32; BARS], dt: f32, cap: f32) -> [f32; BARS] {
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
    let gain = self.gain().min(cap);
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

  /// The targets at `t` seconds, in the capture's display order (the lowest bins in the middle,
  /// see [`fold_spectrum`]): the mock's `targetStep` (76 bpm, a kick, a hat, a slow sweep, a
  /// little noise, then the neighbour smoothing and its monstercat falloff), deterministic.
  pub fn targets(self, t: f64) -> [f32; BARS] {
    match self {
      Synthetic::Silence => Levels::idle_targets(),
      Synthetic::Loud => mirrored(std::array::from_fn(|k| {
        0.8 + 0.15 * ((t as f32) * 1.3 + k as f32 * 0.4).sin()
      })),
      Synthetic::Beat => mirrored(beat(t)),
    }
  }
}

/// Bins per channel.
const HALF: usize = BARS / 2;

/// One channel's bins (lowest first) in the capture's display order: the left channel reversed,
/// then the right (both the same here).
fn mirrored(half: [f32; HALF]) -> [f32; BARS] {
  std::array::from_fn(|i| {
    if i < HALF {
      half[HALF - 1 - i]
    } else {
      half[i - HALF]
    }
  })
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

fn beat(t: f64) -> [f32; HALF] {
  let t = t as f32;
  let f = 76.0 / 60.0;
  let ts = (t * f).rem_euclid(1.0) / f;
  let hs = ((t * f * 2.0).rem_euclid(1.0)) / (2.0 * f);
  let kick = (1.0 - (-ts / 0.05).exp()) * (-ts / 0.3).exp() * 1.7;
  let hat = (1.0 - (-hs / 0.03).exp()) * (-hs / 0.12).exp();
  let raw: [f32; HALF] = std::array::from_fn(|i| {
    let x = i as f32 / (HALF - 1) as f32;
    let shape = 0.12 + 0.62 * (-x * 2.3).exp();
    let sweep = 0.5 + 0.5 * (t * 0.37 + i as f32 * 0.33).sin();
    let bass = (-x * 5.0).exp();
    (shape * (0.5 + 0.3 * sweep)
      + kick * bass * 0.5
      + 0.13 * noise(t * 1.1 + i as f32 * 13.7) * (1.0 - x * 0.4)
      + hat * x * 0.07)
      .clamp(0.0, 1.0)
  });
  let smooth: [f32; HALF] = std::array::from_fn(|i| {
    0.25 * raw[i.saturating_sub(1)] + 0.5 * raw[i] + 0.25 * raw[(i + 1).min(HALF - 1)]
  });
  std::array::from_fn(|i| {
    (0..HALF)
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
  /// The page drew the Reactive glow at its last frame (it wants the analyzer's lighter filter).
  reactive: AtomicBool,
}

impl Default for VizSlot {
  fn default() -> Self {
    VizSlot {
      base: Instant::now(),
      watched: AtomicU64::new(0),
      frame: Mutex::new(None),
      capture: AtomicU8::new(0),
      reactive: AtomicBool::new(false),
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

  /// What the page drew: whether it was the Reactive glow (set at every frame of the scene).
  pub fn set_reactive(&self, on: bool) {
    self.reactive.store(on, Ordering::Relaxed);
  }

  /// The engine's side: the page is on screen showing the Reactive glow, which wants the
  /// analyzer's lighter filter (the Bars and the Smooth glow keep the standard one).
  pub fn wants_fast_filter(&self, now: Instant) -> bool {
    self.reactive.load(Ordering::Relaxed) && self.watched(now)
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
    // In the capture's display order: the lowest bins in the middle, the same on both sides.
    let beat = Synthetic::Beat.targets(0.5);
    assert!(beat[HALF - 1] > beat[0] && beat[HALF] > beat[BARS - 1]);
    assert_eq!(beat[HALF - 1], beat[HALF]);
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

  /// A frame in the capture's display order with the lowest `bins` bins of each channel at
  /// `level` and the rest silent.
  fn low_bins(bins: usize, level: f32) -> [f32; BARS] {
    let mut frame = [0.0; BARS];
    for k in 0..bins {
      frame[HALF - 1 - k] = level;
      frame[HALF + k] = level;
    }
    frame
  }

  #[test]
  fn a_bass_only_frame_lights_the_bass_band_of_the_reactive_fold_and_not_the_old_thirds() {
    let frame = low_bins(4, 0.9);
    let [bass, mids, highs] = fold_spectrum(&frame);
    assert!(
      bass > 0.5 && mids < 0.2 && highs < 0.05,
      "{bass} {mids} {highs}"
    );
    // The same for a treble-only frame: the outer bars.
    let mut treble = [0.0; BARS];
    for k in 0..4 {
      treble[k] = 0.9;
      treble[BARS - 1 - k] = 0.9;
    }
    let [bass, mids, highs] = fold_spectrum(&treble);
    assert!(
      highs > 0.5 && mids < 0.2 && bass < 0.05,
      "{bass} {mids} {highs}"
    );
    // The old thirds of the display order call the bass "mids" (the Smooth glow keeps that).
    let old = fold_bands(&frame);
    assert!(old[1] > 0.0 && old[0] == 0.0 && old[2] == 0.0, "{old:?}");
    // The two channels are averaged: one loud side counts half.
    let mut one = [0.0; BARS];
    one[HALF - 1] = 1.0;
    assert!(fold_spectrum(&one)[0] > 0.05);
    assert!(fold_spectrum(&one)[0] < fold_spectrum(&low_bins(1, 1.0))[0]);
    assert_eq!(fold_spectrum(&[]), [0.0; 3]);
    assert_eq!(fold_spectrum(&[9.0; 2]), [0.0; 3]);
    assert_eq!(fold_spectrum(&[9.0; BARS]), [1.0; 3]);
    assert_eq!(fold_spectrum(&[-1.0; BARS]), [0.0; 3]);
  }

  #[test]
  fn the_synthetic_beat_is_bass_heavy_in_the_reactive_fold_like_real_music() {
    let [bass, _, highs] = fold_spectrum(&Synthetic::Beat.targets(0.5));
    assert!(bass > highs * 1.5, "{bass} {highs}");
  }

  /// Seconds for `read` to cover `fraction` of the way from where it starts to `to` once the
  /// targets are `to` everywhere, frames of `dt`; `None` if it never does within five seconds.
  fn seconds_to(
    mut levels: Levels,
    to: f32,
    fraction: f32,
    dt: f32,
    step: impl Fn(&mut Levels, &[f32; BARS], f32),
    read: impl Fn(&Levels) -> f32,
  ) -> Option<f32> {
    let from = read(&levels);
    let goal = from + (to - from) * fraction;
    let rising = to > from;
    for n in 1..=(5.0 / dt) as usize {
      step(&mut levels, &[to; BARS], dt);
      let now = read(&levels);
      if (rising && now >= goal) || (!rising && now <= goal) {
        return Some(n as f32 * dt);
      }
    }
    None
  }

  fn at_level(level: f32) -> Levels {
    Levels {
      bars: [level; BARS],
      bands: [level; 3],
      glow_bands: [level; 3],
      phi: 0.0,
    }
  }

  /// Rise to 90 % and fall to 10 % of the way, in seconds, for the Reactive glow band and the
  /// Smooth band, at `dt` and Medium smoothing.
  fn responses(dt: f32) -> [(f32, f32); 2] {
    let reactive = |from: f32, to: f32, fraction: f32| {
      seconds_to(
        at_level(from),
        to,
        fraction,
        dt,
        |l, t, dt| l.step_reactive(t, true, dt, 1.0),
        |l| l.glow_bands[0],
      )
      .unwrap()
    };
    let smooth = |from: f32, to: f32, fraction: f32| {
      seconds_to(
        at_level(from),
        to,
        fraction,
        dt,
        |l, t, dt| l.step(t, true, dt, 1.0),
        |l| l.bands[0],
      )
      .unwrap()
    };
    // Rises from 0.03 to 0.8, falls from 0.8 to 0.
    [
      (reactive(0.03, 0.8, 0.9), reactive(0.8, 0.0, 0.9)),
      (smooth(0.03, 0.8, 0.9), smooth(0.8, 0.0, 0.9)),
    ]
  }

  #[test]
  fn the_reactive_band_rises_to_90_percent_within_015_s_and_falls_to_10_percent_within_04_s() {
    for dt in [1.0 / 30.0, 1.0 / 60.0] {
      let [(reactive_up, reactive_down), (smooth_up, smooth_down)] = responses(dt);
      println!(
        "step response at {:.0} fps, Medium: Reactive band up {reactive_up:.3} s down {reactive_down:.3} s; Smooth band up {smooth_up:.3} s down {smooth_down:.3} s",
        1.0 / dt
      );
      assert!(reactive_up <= 0.15, "{reactive_up}");
      assert!(reactive_down <= 0.4, "{reactive_down}");
      // The calm band is the several-seconds look the Reactive style replaces.
      assert!(smooth_up > 3.0 * reactive_up && smooth_down > 3.0 * reactive_down);
    }
  }

  /// How far the glow weight of the bass tint at the point the bass is over moves, and how fast,
  /// with the tints held in place: a bass-only input from silence, then silence again.
  fn weight_times(reactive: bool, dt: f32) -> (f32, f32) {
    let distance =
      |a: &[f32; 3], b: &[f32; 3]| -> f32 { a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum() };
    use crate::egui_ui::pages::visualizer::glow::Points;
    let mut levels = Levels::default();
    let mut points = Points::default();
    let mut run = |levels: &mut Levels, frame: [f32; BARS], seconds: f32| -> Vec<[f32; 3]> {
      (0..(seconds / dt) as usize)
        .map(|_| {
          if reactive {
            levels.step_reactive(&frame, true, dt, 1.0);
            points.step_with(&levels.glow_bands, 0.0, dt, 1.0, POINT_TAU_REACTIVE);
          } else {
            levels.step(&frame, true, dt, 1.0);
            points.step(&levels.bands, 0.0, dt, 1.0);
          }
          points.weights_of(3)
        })
        .collect()
    };
    let rest = run(&mut levels, Levels::idle_targets(), 3.0);
    let start = *rest.last().unwrap();
    let up = run(&mut levels, low_bins(8, 0.9), 6.0);
    let top = *up.last().unwrap();
    let whole = distance(&top, &start);
    assert!(whole > 0.1, "the bass hit changes the colours: {whole}");
    let rise = up
      .iter()
      .position(|w| distance(w, &start) >= 0.9 * whole)
      .unwrap() as f32
      * dt;
    let down = run(&mut levels, Levels::idle_targets(), 6.0);
    let fall = down
      .iter()
      .position(|w| distance(w, &top) >= 0.9 * whole)
      .unwrap() as f32
      * dt;
    (rise, fall)
  }

  #[test]
  fn the_reactive_glow_follows_a_bass_hit_with_its_colour_weights_much_faster_than_the_smooth_one()
  {
    let dt = 1.0 / 60.0;
    let (reactive_up, reactive_down) = weight_times(true, dt);
    let (smooth_up, smooth_down) = weight_times(false, dt);
    println!(
      "bass colour weight at 60 fps: Reactive up {reactive_up:.3} s down {reactive_down:.3} s; Smooth up {smooth_up:.3} s down {smooth_down:.3} s"
    );
    assert!(
      reactive_up < 0.4 && reactive_down < 0.6,
      "{reactive_up} {reactive_down}"
    );
    assert!(smooth_up > 2.0 * reactive_up && smooth_down > 2.0 * reactive_down);
  }

  #[test]
  fn the_reactive_step_is_the_same_at_30_and_60_frames_per_second_and_off_follows_at_once() {
    let [(up30, down30), _] = responses(1.0 / 30.0);
    let [(up60, down60), _] = responses(1.0 / 60.0);
    assert!((up30 - up60).abs() < 0.04 && (down30 - down60).abs() < 0.04);
    let mut l = at_level(0.1);
    l.step_reactive(&[0.9; BARS], true, 0.033, 0.0);
    assert!((l.glow_bands[0] - 0.9).abs() < 1e-3);
    assert!(l.glow_settled(&[0.9; BARS]) && !l.glow_settled(&[0.2; BARS]));
  }

  #[test]
  fn the_reactive_step_leaves_the_bars_and_the_calm_bands_as_the_smooth_step_has_them() {
    let (mut a, mut b) = (Levels::default(), Levels::default());
    for n in 0..90 {
      let (targets, playing, dt) = golden::input(n);
      a.step(&targets, playing, dt, 1.0);
      b.step_reactive(&targets, playing, dt, 1.0);
      assert_eq!((a.bars, a.bands), (b.bars, b.bands), "frame {n}");
    }
  }

  /// The bass band's lowest and highest value over four seconds of a kick (0.6 on a 0.3 body
  /// every half second) through `gain`, when the input is `scale` times quieter than the kick's
  /// full scale: how much of the beat the glow still shows.
  fn kick_contrast(cap: f32, scale: f32) -> (f32, f32) {
    let mut gain = Gain::default();
    let mut levels = Levels::default();
    let (mut low, mut high) = (1.0_f32, 0.0_f32);
    for n in 0..120 {
      let kick = if n % 15 < 3 { 0.6 } else { 0.0 };
      let mut frame = low_bins(6, (0.3 + kick) * scale);
      frame[..HALF - 6].fill(0.05 * scale);
      frame[HALF + 6..].fill(0.05 * scale);
      let shown = gain.apply_capped(&frame, 1.0 / 30.0, cap);
      levels.step_reactive(&shown, true, 1.0 / 30.0, 1.0);
      if n >= 60 {
        low = low.min(levels.glow_bands[0]);
        high = high.max(levels.glow_bands[0]);
      }
    }
    (low, high)
  }

  #[test]
  fn capping_the_gain_keeps_the_beat_visible_in_a_loud_passage_and_a_quiet_one_still_shows() {
    let (uncapped_low, uncapped_high) = kick_contrast(f32::INFINITY, 1.0);
    let (capped_low, capped_high) = kick_contrast(REACTIVE_GAIN_CAP, 1.0);
    println!(
      "bass band over a kick, loud input: uncapped gain {uncapped_low:.3}..{uncapped_high:.3}, capped {capped_low:.3}..{capped_high:.3}"
    );
    let (quiet_low, quiet_high) = kick_contrast(REACTIVE_GAIN_CAP, 0.4);
    println!("capped, input at 0.4 of that: {quiet_low:.3}..{quiet_high:.3}");
    // The capped gain never flattens the beat more than the uncapped one.
    assert!(capped_high - capped_low >= uncapped_high - uncapped_low - 1e-4);
    // A quiet input is still lifted by the cap's factor, not left alone.
    assert!(quiet_high > 0.25, "{quiet_high}");
    // The cap never exceeds its value and `apply` is `apply_capped` without one.
    let mut a = Gain::default();
    let mut b = Gain::default();
    let frame = [0.2; BARS];
    for _ in 0..30 {
      assert_eq!(
        a.apply(&frame, 0.033),
        b.apply_capped(&frame, 0.033, f32::INFINITY)
      );
    }
    let capped = Gain::default().apply_capped(&frame, 0.033, 1.5);
    assert!((capped[0] - 0.3).abs() < 1e-6, "{}", capped[0]);
  }

  #[test]
  fn the_slot_says_the_reactive_glow_is_shown_only_while_it_is_watched() {
    let slot = VizSlot::default();
    let now = Instant::now();
    slot.set_reactive(true);
    assert!(!slot.wants_fast_filter(now), "not on screen");
    slot.watch(now);
    assert!(slot.wants_fast_filter(now));
    slot.set_reactive(false);
    assert!(!slot.wants_fast_filter(now));
    slot.set_reactive(true);
    slot.unwatch();
    assert!(!slot.wants_fast_filter(now));
  }

  #[test]
  fn approach_is_exact_for_a_steady_target() {
    let once = approach(0.0, 1.0, 0.2, 0.1);
    let twice = approach(approach(0.0, 1.0, 0.1, 0.1), 1.0, 0.1, 0.1);
    assert!((once - twice).abs() < 1e-6);
  }
}
