use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::cavacore::{
  max_bars_per_channel, Cava, CavaBuilder, Channels, DEFAULT_NOISE_REDUCTION, MAX_SAMPLE_RATE,
};

/// cavacore was written for 16-bit-scale samples (cava's own f32 input path
/// multiplies by USHRT_MAX); cpal/PipeWire deliver f32 in [-1, 1], so scale up
/// before the f64 cast or autosens ramps against a mis-scaled noise floor.
const SAMPLE_SCALE: f64 = 32768.0;

/// Cap on cavacore's autosens gain. Uncapped autosens (cava's behavior)
/// normalizes ANY input level to full-scale bars given a few seconds; the cap
/// (~+15 dB of boost) still evens out track-to-track loudness but keeps
/// genuinely quiet audio rendering short bars instead of climbing to 100%.
const MAX_AUTOSENS_GAIN: f64 = 6.0;

/// Whether new analyzers level their input before cava (a frontend asks for it once at start:
/// spotagui's visualizer must not follow the volume; the terminal's keeps cava's own behaviour).
static NORMALISE_INPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes analyzers created from now on level their input (see [`Normaliser`]).
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn normalise_input(on: bool) {
  NORMALISE_INPUT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The noise reduction (cava's smoothing: lower is quicker) analyzers use, as `f64` bits; 0 means
/// [`DEFAULT_NOISE_REDUCTION`], which is what the terminal always gets.
static NOISE_REDUCTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Asks the running and new analyzers for a lighter (or, with `None`, the standard) smoothing of
/// their bars. spotagui's Reactive glow sets it while it is on screen; it takes effect at the
/// analyzer's next `process`, so a switch needs no restart of the capture.
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn set_noise_reduction(value: Option<f64>) {
  let bits = value.map_or(0, |value| value.clamp(0.15, 1.0).to_bits());
  NOISE_REDUCTION.store(bits, std::sync::atomic::Ordering::Relaxed);
}

fn wanted_noise_reduction() -> f64 {
  noise_reduction_of(NOISE_REDUCTION.load(std::sync::atomic::Ordering::Relaxed))
}

fn noise_reduction_of(bits: u64) -> f64 {
  match bits {
    0 => DEFAULT_NOISE_REDUCTION,
    bits => f64::from_bits(bits),
  }
}

/// The loudest sample and the gain of the last block pushed, as `f32` bits: a window's
/// diagnostics read them (`SPOTAGUI_TRACE_VIZ`); nothing else does.
static LAST_PEAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LAST_GAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The loudest sample of the last block the analyzer took in and the gain levelling applied to it
/// (1.0 when levelling is off).
#[cfg_attr(not(feature = "spotagui"), allow(dead_code))]
pub fn input_probe() -> (f32, f32) {
  use std::sync::atomic::Ordering::Relaxed;
  (
    f32::from_bits(LAST_PEAK.load(Relaxed)),
    f32::from_bits(LAST_GAIN.load(Relaxed)),
  )
}

/// The level the input is brought to: a loud track's peaks are about this (half of full scale).
const NORM_TARGET: f32 = 0.5;
/// A recent peak under this counts as the device's own noise (about -70 dB): the boost stops
/// growing there, and digital silence (exactly 0) stays 0 whatever the gain.
const NORM_FLOOR: f32 = 3e-4;
/// The peak is the loudest sample of this many seconds.
const NORM_WINDOW: f32 = 1.5;
/// The gain climbs back (after a volume drop or a quiet passage) with this time constant.
const NORM_RELEASE: f32 = 0.15;

/// Takes the volume out of the input before cava sees it. The capture hears the sound after the
/// player's volume (and the system's), so at a low volume every sample is small and cava's
/// autosens, capped at [`MAX_AUTOSENS_GAIN`], cannot make up for it: the bars sit nearly still.
/// This scales each block so the loudest sample of the last [`NORM_WINDOW`] seconds is
/// [`NORM_TARGET`]: the same music gives the same bars at 1 % and at 100 %. It never boosts above
/// what [`NORM_FLOOR`] allows, and it ducks at once when the sound gets louder (never
/// overdriving cava), but climbs slowly, so a volume change settles in about two seconds.
#[derive(Debug, Default)]
struct Normaliser {
  /// (seconds, loudest sample) of each recent block, oldest first.
  window: VecDeque<(f32, f32)>,
  span: f32,
  gain: Option<f32>,
}

impl Normaliser {
  /// The gain for a block of `seconds` whose loudest sample is `peak`.
  fn gain_for(&mut self, peak: f32, seconds: f32) -> f32 {
    self.window.push_back((seconds, peak));
    self.span += seconds;
    while self.window.len() > 1 && self.span - self.window[0].0 >= NORM_WINDOW {
      self.span -= self.window[0].0;
      self.window.pop_front();
    }
    let loudest = self.window.iter().map(|block| block.1).fold(0.0, f32::max);
    let want = NORM_TARGET / loudest.max(NORM_FLOOR);
    let gain = match self.gain {
      None => want,
      // Louder: down at once. Quieter: back up slowly.
      Some(gain) if want <= gain => want,
      Some(gain) => gain + (want - gain) * (1.0 - (-seconds / NORM_RELEASE).exp()),
    };
    self.gain = Some(gain);
    gain
  }
}

/// Spectrum data for visualization
#[derive(Clone, Debug, Default)]
pub struct SpectrumData {
  /// Normalized bars (0.0-1.0) in cava's default stereo display order: left
  /// channel reversed on the left half (treble at the outer edge, bass at the
  /// center), right channel forward on the right half.
  pub bands: Vec<f32>,
  /// The newest stretch of the capture as a mono mix from -1 to 1, oldest
  /// first, thinned to `WAVE_POINTS`: what the terminal's oscilloscope-style
  /// visualizers trace.
  pub wave: Vec<f32>,
  /// How many capture frames came in so far: unchanged means no new audio.
  #[cfg_attr(not(feature = "gui"), allow(dead_code))]
  pub written: u64,
}

/// Points in `SpectrumData::wave`, and the stretch of audio they cover.
const WAVE_POINTS: usize = 480;
const WAVE_SECONDS: f32 = 0.05;

/// The newest samples of the capture as a mono mix from -1 to 1, oldest first,
/// for a frontend that runs its own analysis.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct RecentAudio {
  pub samples: Vec<f32>,
  pub sample_rate: u32,
  /// How many frames came in so far: unchanged means no new audio.
  pub written: u64,
}

/// Audio analyzer wrapping the vendored cavacore engine: log-spaced per-bar
/// cutoffs over bass/mid/treble FFTs, integral smoothing, gravity fall-off and
/// autosens (one persistent gain, fast duck / slow recovery). Runs in stereo
/// and mirrors the two channels like cava's default display.
pub struct AudioAnalyzer {
  cava: Cava,
  sample_rate: u32,
  /// Bars per audio channel; the display shows twice this, mirrored.
  bars_per_channel: usize,
  /// Interleaved stereo 16-bit-scale samples awaiting the next `process()`.
  pending: Vec<f64>,
  /// Raw engine output: [left 0..bpc][right bpc..2bpc], each bass to treble.
  output: Box<[f64]>,
  spectrum: SpectrumData,
  /// The newest tenth of a second as a mono mix, read by `recent_audio`.
  recent: VecDeque<f32>,
  written: u64,
  /// Levels the input before cava when a frontend asked for it (see [`normalise_input`]).
  normaliser: Option<Normaliser>,
  /// The noise reduction `cava` runs with now (see [`set_noise_reduction`]).
  noise_reduction: f64,
}

impl AudioAnalyzer {
  pub fn new(sample_rate: u32, display_bars: usize) -> Self {
    let sample_rate = clamp_sample_rate(sample_rate);
    Self::with_plan(
      sample_rate,
      clamp_bars_per_channel(sample_rate, display_bars / 2),
    )
  }

  /// Build the cavacore plan, the buffers it sizes, and an empty capture ring:
  /// a new sample rate starts from the same state a fresh analyzer does.
  fn with_plan(sample_rate: u32, bars_per_channel: usize) -> Self {
    let cava = build_cava(sample_rate, bars_per_channel);
    let output = cava.make_output();

    Self {
      spectrum: SpectrumData {
        bands: vec![0.0; output.len()],
        ..SpectrumData::default()
      },
      pending: Vec::new(),
      output,
      cava,
      sample_rate,
      bars_per_channel,
      recent: VecDeque::with_capacity(recent_len(sample_rate)),
      written: 0,
      normaliser: NORMALISE_INPUT
        .load(std::sync::atomic::Ordering::Relaxed)
        .then(Normaliser::default),
      noise_reduction: DEFAULT_NOISE_REDUCTION,
    }
  }

  /// A new cavacore plan for a new display bar count (a resize or a style
  /// switch), as cava does on resize. The capture ring is not the plan's and stays.
  pub fn set_bars(&mut self, display_bars: usize) {
    let bars_per_channel = clamp_bars_per_channel(self.sample_rate, display_bars / 2);
    if bars_per_channel != self.bars_per_channel {
      self.cava = build_cava(self.sample_rate, bars_per_channel);
      self.output = self.cava.make_output();
      self.spectrum.bands = vec![0.0; self.output.len()];
      self.pending.clear();
      self.bars_per_channel = bars_per_channel;
      self.noise_reduction = DEFAULT_NOISE_REDUCTION;
    }
  }

  /// Adopt the rate the audio server actually negotiated. Only the PipeWire
  /// backend renegotiates after construction, so cpal builds never call this.
  #[allow(dead_code)]
  pub fn set_sample_rate(&mut self, sample_rate: u32) {
    let sample_rate = clamp_sample_rate(sample_rate);
    if sample_rate != self.sample_rate {
      let bars_per_channel = clamp_bars_per_channel(sample_rate, self.bars_per_channel);
      *self = Self::with_plan(sample_rate, bars_per_channel);
    }
  }

  /// Push interleaved capture frames. Owning the channel rule here keeps both
  /// capture backends from restating it: channels 0/1 pass through to cava's
  /// stereo pipeline, a mono device duplicates. Deinterleaving and the 16-bit
  /// scaling happen in one pass into `pending`, so callers on the audio
  /// thread need no temporary buffer.
  pub fn push_frames(&mut self, data: &[f32], channels: usize) {
    let channels = channels.max(1);
    let gain = match &mut self.normaliser {
      Some(normaliser) if data.len() >= channels => {
        let peak = data
          .chunks_exact(channels)
          .map(|frame| {
            frame[0]
              .abs()
              .max(if channels > 1 { frame[1].abs() } else { 0.0 })
          })
          .fold(0.0, f32::max);
        let seconds = (data.len() / channels) as f32 / self.sample_rate as f32;
        f64::from(normaliser.gain_for(peak, seconds))
      }
      _ => 1.0,
    };
    for frame in data.chunks_exact(channels) {
      let left = frame[0];
      let right = if channels > 1 { frame[1] } else { left };
      self.pending.push(f64::from(left) * SAMPLE_SCALE * gain);
      self.pending.push(f64::from(right) * SAMPLE_SCALE * gain);
      self.recent.push_back((left + right) / 2.0);
      self.written += 1;
    }
    let excess = self
      .recent
      .len()
      .saturating_sub(recent_len(self.sample_rate));
    self.recent.drain(..excess);

    // Keep only the newest samples, matching cavacore's own sliding window, so
    // a stalled UI cannot grow the backlog. Whole frames in means the cap (an
    // even number) stays channel-aligned.
    let max_pending = self.cava.input_len();
    if self.pending.len() > max_pending {
      let excess = self.pending.len() - max_pending;
      self.pending.drain(..excess);
    }
  }

  /// Process buffered samples and update spectrum
  pub fn process(&mut self) -> SpectrumData {
    self.process_at(wanted_noise_reduction())
  }

  /// [`process`](AudioAnalyzer::process) with `wanted` as the noise reduction.
  fn process_at(&mut self, wanted: f64) -> SpectrumData {
    // Zero new samples still executes: cavacore keeps applying gravity and the
    // integral filter to the stale window, which is what animates bars falling
    // after pause instead of freezing them.
    if wanted != self.noise_reduction {
      self.cava.set_noise_reduction(wanted);
      self.noise_reduction = wanted;
    }
    self.cava.execute(&self.pending, &mut self.output);
    self.pending.clear();

    mirror_stereo_bands(&self.output, &mut self.spectrum.bands);
    thin_wave(&self.recent, self.sample_rate, &mut self.spectrum.wave);
    self.spectrum.written = self.written;

    self.spectrum.clone()
  }

  #[cfg_attr(not(feature = "gui"), allow(dead_code))]
  pub fn recent(&self) -> RecentAudio {
    RecentAudio {
      samples: self.recent.iter().copied().collect(),
      sample_rate: self.sample_rate,
      written: self.written,
    }
  }
}

/// The newest `WAVE_SECONDS` of `recent`, thinned to `WAVE_POINTS` evenly
/// spaced samples, oldest first.
fn thin_wave(recent: &VecDeque<f32>, sample_rate: u32, wave: &mut Vec<f32>) {
  wave.clear();
  let span = ((sample_rate as f32 * WAVE_SECONDS) as usize).min(recent.len());
  if span == 0 {
    return;
  }
  let start = recent.len() - span;
  let points = WAVE_POINTS.min(span);
  wave.extend((0..points).map(|i| recent[start + i * span / points]));
}

fn recent_len(sample_rate: u32) -> usize {
  sample_rate as usize / 10
}

/// cava.c's default stereo display order (its `p.stereo` mirroring loop with
/// `reverse = 0`): display position n < bars/2 shows the left channel at index
/// bars/2 - n - 1 (reversed), position n >= bars/2 shows the right channel at
/// index n - bars/2 (forward). Bass meets in the middle.
fn mirror_stereo_bands(output: &[f64], bands: &mut [f32]) {
  let bars_per_channel = output.len() / 2;
  for n in 0..bars_per_channel {
    bands[n] = output[bars_per_channel - n - 1].clamp(0.0, 1.0) as f32;
    bands[bars_per_channel + n] = output[bars_per_channel + n].clamp(0.0, 1.0) as f32;
  }
}

/// Floor 4 (not 1): build_cava caps `freq_end` at Nyquist but never below 2,
/// so any admitted rate must keep Nyquist >= 2 or the builder's sanity check
/// rejects the range and the expect below panics.
fn clamp_sample_rate(sample_rate: u32) -> u32 {
  sample_rate.clamp(4, MAX_SAMPLE_RATE)
}

fn clamp_bars_per_channel(sample_rate: u32, bars_per_channel: usize) -> usize {
  bars_per_channel.clamp(1, max_bars_per_channel(sample_rate))
}

fn build_cava(sample_rate: u32, bars_per_channel: usize) -> Cava {
  // cava's default range, with the top capped at Nyquist for low-rate devices
  // (and the start kept under the top for absurdly low ones).
  let freq_end = 10_000.min(sample_rate / 2);
  let freq_start = 50.min(freq_end - 1).max(1);

  CavaBuilder::default()
    .bars_per_channel(bars_per_channel)
    .sample_rate(sample_rate)
    .audio_channels(Channels::Stereo)
    .enable_autosens(true)
    .max_sens(MAX_AUTOSENS_GAIN)
    .noise_reduction(DEFAULT_NOISE_REDUCTION)
    .frequency_range(freq_start..freq_end)
    .build()
    .expect("cavacore build with pre-clamped parameters")
}

/// Thread-safe wrapper for AudioAnalyzer
pub type SharedAnalyzer = Arc<Mutex<AudioAnalyzer>>;

pub fn create_shared_analyzer(sample_rate: u32, display_bars: usize) -> SharedAnalyzer {
  Arc::new(Mutex::new(AudioAnalyzer::new(sample_rate, display_bars)))
}

/// Resize to `desired_bars` and read the next frame of spectrum data. Both
/// capture backends share this so the "resize before you read" ordering is
/// stated once.
pub fn spectrum_for(analyzer: &SharedAnalyzer, desired_bars: usize) -> Option<SpectrumData> {
  let mut analyzer = analyzer.lock().ok()?;
  analyzer.set_bars(desired_bars);
  Some(analyzer.process())
}

/// The newest tenth of a second, without running cava.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn recent_audio(analyzer: &SharedAnalyzer) -> Option<RecentAudio> {
  Some(analyzer.lock().ok()?.recent())
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Music-like input: a few partials with a beat, `amplitude` times full scale.
  fn music(second: usize, frames: usize, rate: u32, amplitude: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    for n in 0..frames {
      let t = (second * frames + n) as f32 / rate as f32;
      let beat = 0.6 + 0.4 * (t * 8.0).sin().abs();
      let s = beat
        * (0.5 * (t * 110.0 * std::f32::consts::TAU).sin()
          + 0.3 * (t * 440.0 * std::f32::consts::TAU).sin()
          + 0.2 * (t * 2500.0 * std::f32::consts::TAU).sin());
      out.push(s * amplitude);
      out.push(s * amplitude);
    }
    out
  }

  /// The loudest bar after `seconds` of the same music at `amplitude`, read every 33 ms.
  fn loudest_after(analyzer: &mut AudioAnalyzer, seconds: f32, amplitude: f32, from: f32) -> f32 {
    let rate = 48_000u32;
    let step = rate as usize / 30;
    let mut last = 0.0;
    let frames = (seconds * 30.0) as usize;
    for n in 0..frames {
      let t0 = (from * 30.0) as usize + n;
      analyzer.push_frames(&music(t0, step, rate, amplitude), 2);
      let bands = analyzer.process().bands;
      last = bands.iter().copied().fold(0.0, f32::max);
    }
    last
  }

  #[test]
  fn levelled_input_gives_the_same_bars_at_1_5_30_and_100_percent() {
    let mut results = Vec::new();
    for amplitude in [1.0, 0.3, 0.05, 0.01] {
      let mut analyzer = AudioAnalyzer::new(48_000, 24);
      analyzer.normaliser = Some(Normaliser::default());
      results.push(loudest_after(&mut analyzer, 8.0, amplitude, 0.0));
    }
    let top = results.iter().copied().fold(0.0, f32::max);
    let bottom = results.iter().copied().fold(f32::MAX, f32::min);
    assert!(
      bottom > 0.2,
      "the quietest still draws tall bars: {results:?}"
    );
    assert!(bottom / top > 0.8, "{results:?}");
  }

  #[test]
  fn without_levelling_a_quiet_signal_stays_low() {
    let mut loud = AudioAnalyzer::new(48_000, 24);
    let mut quiet = AudioAnalyzer::new(48_000, 24);
    let loud = loudest_after(&mut loud, 8.0, 1.0, 0.0);
    let quiet = loudest_after(&mut quiet, 8.0, 0.01, 0.0);
    assert!(
      quiet < loud * 0.5,
      "cava's own autosens cannot make up 40 dB: {quiet} {loud}"
    );
  }

  #[test]
  fn a_volume_drop_settles_within_about_two_seconds_with_levelling() {
    let mut analyzer = AudioAnalyzer::new(48_000, 24);
    analyzer.normaliser = Some(Normaliser::default());
    let before = loudest_after(&mut analyzer, 6.0, 0.5, 0.0);
    let after = loudest_after(&mut analyzer, 3.0, 0.02, 6.0);
    assert!(after / before > 0.7, "{before} -> {after}");
  }

  #[test]
  fn digital_silence_stays_flat_with_levelling() {
    let mut analyzer = AudioAnalyzer::new(48_000, 24);
    analyzer.normaliser = Some(Normaliser::default());
    for _ in 0..60 {
      analyzer.push_frames(&vec![0.0; 1600 * 2], 2);
      let bands = analyzer.process().bands;
      assert!(bands.iter().all(|band| *band == 0.0), "{bands:?}");
    }
  }

  #[test]
  fn the_normaliser_ducks_at_once_when_the_sound_gets_louder_and_climbs_back_slowly() {
    let mut normaliser = Normaliser::default();
    let quiet = normaliser.gain_for(0.005, 0.02);
    assert!((quiet - 100.0).abs() < 1.0);
    let loud = normaliser.gain_for(0.5, 0.02);
    assert!((loud - 1.0).abs() < 0.01, "ducks within the block: {loud}");
    // Quiet again: the loud block is in the window for 1.5 s, then the gain climbs.
    let mut gain = loud;
    for _ in 0..60 {
      gain = normaliser.gain_for(0.005, 0.02);
    }
    assert!(gain < 2.0, "still held by the loud block: {gain}");
    for _ in 0..100 {
      gain = normaliser.gain_for(0.005, 0.02);
    }
    assert!(
      gain > 80.0,
      "back near 100 after the window and the climb: {gain}"
    );
  }

  #[test]
  fn push_scales_samples_to_16_bit_range() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[1.0, -0.5], 2);
    assert_eq!(analyzer.pending, vec![32_768.0, -16_384.0]);
  }

  #[test]
  fn a_new_band_count_keeps_the_recent_audio_and_its_count() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[0.5, 0.5, -0.25, -0.25], 2);

    analyzer.set_bars(40);

    let recent = analyzer.recent();
    assert_eq!(recent.written, 2);
    assert_eq!(recent.samples, vec![0.5, -0.25]);
    assert!(analyzer.pending.is_empty());
  }

  #[test]
  fn mono_capture_frames_are_duplicated_to_both_channels() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[1.0, -0.5], 1);
    assert_eq!(
      analyzer.pending,
      vec![32_768.0, 32_768.0, -16_384.0, -16_384.0]
    );
  }

  #[test]
  fn extra_capture_channels_are_dropped_after_the_stereo_pair() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    // One 5.1 frame: only front left/right reach the engine.
    analyzer.push_frames(&[1.0, -1.0, 0.5, 0.25, 0.125, 0.0625], 6);
    assert_eq!(analyzer.pending, vec![32_768.0, -32_768.0]);
  }

  #[test]
  fn pending_backlog_keeps_the_newest_samples() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    let max_pending = analyzer.cava.input_len();
    analyzer.push_frames(&vec![0.0; max_pending], 2);
    analyzer.push_frames(&[1.0, 1.0], 2);

    assert_eq!(analyzer.pending.len(), max_pending);
    assert_eq!(analyzer.pending.last(), Some(&32_768.0));
  }

  #[test]
  fn process_drains_pending_and_reports_requested_bars() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[0.25; 512], 2);

    let spectrum = analyzer.process();

    assert!(analyzer.pending.is_empty());
    assert_eq!(spectrum.bands.len(), 12);
  }

  #[test]
  fn set_bars_rebuilds_the_plan_for_the_new_count() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.set_bars(40);
    assert_eq!(analyzer.process().bands.len(), 40);
  }

  #[test]
  fn bands_are_mirrored_like_cavas_stereo_display() {
    // Engine output: [left: 0.1, 0.2, 0.3][right: 0.4, 0.5, 0.6].
    let mut bands = vec![0.0f32; 6];
    mirror_stereo_bands(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], &mut bands);

    // Left half reversed (treble at the outer edge), right half forward.
    assert_eq!(bands, vec![0.3, 0.2, 0.1, 0.4, 0.5, 0.6]);
  }

  #[test]
  fn bars_are_clamped_to_what_the_sample_rate_supports() {
    // 8 kHz -> treble buffer 128 -> at most 65 bars per channel.
    let analyzer = AudioAnalyzer::new(8_000, 512);
    assert_eq!(analyzer.bars_per_channel, 65);
    assert_eq!(analyzer.spectrum.bands.len(), 130);
  }

  #[test]
  fn degenerate_sample_rates_never_panic_the_builder() {
    for rate in [0, 1, 2, 3, 4, 7_999] {
      let mut analyzer = AudioAnalyzer::new(rate, 12);
      analyzer.set_sample_rate(5);
      let _ = analyzer.process();
    }
  }

  #[test]
  fn recent_audio_is_a_mono_mix_oldest_first_with_a_count_of_frames() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[1.0, 0.0, -0.5, -0.5], 2);
    analyzer.push_frames(&[0.25, 0.25], 2);

    let recent = analyzer.recent();

    assert_eq!(recent.samples, vec![0.5, -0.5, 0.25]);
    assert_eq!(recent.sample_rate, 48_000);
    assert_eq!(recent.written, 3);
  }

  #[test]
  fn the_wave_is_the_newest_stretch_thinned_and_oldest_first() {
    let recent: VecDeque<f32> = (0..10_000).map(|i| i as f32).collect();
    let mut wave = Vec::new();
    thin_wave(&recent, 48_000, &mut wave);
    // 50 ms at 48 kHz is 2400 samples, thinned to 480 points.
    assert_eq!(wave.len(), WAVE_POINTS);
    assert_eq!(wave[0], 7_600.0);
    assert!(wave.windows(2).all(|p| p[1] > p[0]));
    assert!(*wave.last().unwrap() <= 9_999.0);

    thin_wave(&VecDeque::new(), 48_000, &mut wave);
    assert!(wave.is_empty());
  }

  #[test]
  fn recent_audio_keeps_only_the_newest_tenth_of_a_second() {
    let mut analyzer = AudioAnalyzer::new(8_000, 12);
    analyzer.push_frames(&vec![1.0; 2 * 900], 2);
    analyzer.push_frames(&[0.25, 0.25], 2);

    let recent = analyzer.recent();

    assert_eq!(recent.samples.len(), 800);
    assert_eq!(recent.samples.last(), Some(&0.25));
  }

  #[test]
  fn sample_rate_change_rebuilds_without_panicking() {
    let mut analyzer = AudioAnalyzer::new(48_000, 12);
    analyzer.push_frames(&[0.5; 256], 2);
    analyzer.set_sample_rate(44_100);

    let spectrum = analyzer.process();
    assert_eq!(spectrum.bands.len(), 12);
  }

  /// A pure tone as interleaved stereo: `frames` samples from sample `from`.
  fn tone(freq: f32, from: usize, frames: usize, rate: u32, amplitude: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    for n in from..from + frames {
      let s = amplitude * (n as f32 / rate as f32 * freq * std::f32::consts::TAU).sin();
      out.push(s);
      out.push(s);
    }
    out
  }

  /// The loudest bar's index after one second of a `freq` tone in a 48-bar analyzer.
  fn loudest_bar(freq: f32) -> (usize, Vec<f32>) {
    let rate = 48_000u32;
    let step = rate as usize / 30;
    let mut analyzer = AudioAnalyzer::new(rate, 48);
    let mut bands = Vec::new();
    for n in 0..30 {
      analyzer.push_frames(&tone(freq, n * step, step, rate, 0.5), 2);
      bands = analyzer.process().bands;
    }
    let top = bands
      .iter()
      .enumerate()
      .max_by(|a, b| a.1.total_cmp(b.1))
      .map(|(i, _)| i)
      .unwrap();
    (top, bands)
  }

  #[test]
  fn the_displayed_bars_list_the_lowest_in_the_middle_and_the_highest_at_both_ends() {
    // The order the window's Reactive glow un-mirrors (`egui_ui/viz.rs:fold_spectrum`): a bass
    // tone lights the two middle bars, a treble tone the outer ones.
    let (bass, bands) = loudest_bar(70.0);
    assert_eq!(bands.len(), 48);
    assert!(
      (22..=25).contains(&bass),
      "a 70 Hz tone lit bar {bass}: {bands:?}"
    );
    let (treble, bands) = loudest_bar(6000.0);
    assert!(
      treble <= 8 || treble >= 39,
      "a 6 kHz tone lit bar {treble}: {bands:?}"
    );
    let mirror = |i: usize| 47 - i;
    assert!(
      (bands[treble] - bands[mirror(treble)]).abs() < 0.05,
      "both channels agree on a mono tone"
    );
  }

  /// Frames (of 33 ms) the loudest bar takes to rise to 90 % of its level after a 70 Hz tone
  /// comes on, and to fall to 10 % after it goes off, with `noise_reduction`. Cava's autosens is
  /// warmed up first (a tone, a second of silence), so the numbers are those of music already
  /// playing, not of a cold start.
  fn bass_response(noise_reduction: f64) -> (usize, usize) {
    let rate = 48_000u32;
    let step = rate as usize / 30;
    let mut analyzer = AudioAnalyzer::new(rate, 48);
    let mut at = 0;
    let mut play = |analyzer: &mut AudioAnalyzer, frames: usize, on: bool| -> Vec<f32> {
      (0..frames)
        .map(|_| {
          let block = if on {
            tone(70.0, at * step, step, rate, 0.5)
          } else {
            vec![0.0; step * 2]
          };
          at += 1;
          analyzer.push_frames(&block, 2);
          analyzer
            .process_at(noise_reduction)
            .bands
            .iter()
            .copied()
            .fold(0.0, f32::max)
        })
        .collect()
    };
    play(&mut analyzer, 90, true);
    play(&mut analyzer, 30, false);
    let on = play(&mut analyzer, 40, true);
    let plateau = on[8..20].iter().copied().fold(0.0, f32::max);
    let rise = on.iter().position(|l| *l >= 0.9 * plateau).unwrap() + 1;
    let held = *on.last().unwrap();
    let off = play(&mut analyzer, 40, false);
    let fall = off.iter().position(|l| *l <= 0.1 * held).unwrap_or(40) + 1;
    (rise, fall)
  }

  #[test]
  fn a_lighter_noise_reduction_makes_the_bars_fall_faster_and_rise_no_slower() {
    let (rise_default, fall_default) = bass_response(DEFAULT_NOISE_REDUCTION);
    let (rise_light, fall_light) = bass_response(0.35);
    println!(
      "analyzer bass response (frames of 33 ms, autosens warm): noise reduction 0.77 rises in {rise_default} and falls in {fall_default}; 0.35 rises in {rise_light} and falls in {fall_light}"
    );
    assert!(
      rise_light <= rise_default + 1,
      "{rise_light} {rise_default}"
    );
    assert!(fall_light < fall_default, "{fall_light} {fall_default}");
  }

  #[test]
  fn the_requested_noise_reduction_defaults_to_the_standard_one() {
    assert_eq!(noise_reduction_of(0), DEFAULT_NOISE_REDUCTION);
    assert_eq!(noise_reduction_of(0.35_f64.to_bits()), 0.35);
  }
}
