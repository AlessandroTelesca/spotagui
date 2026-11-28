//! `SPOTAGUI_TRACE_VIZ=<file>`: while it is set, one line a second is appended to the file with
//! what the visualizer was handed and what it drew, to find why bars shrink with the volume.
//! Unset, [`Trace::note`] returns at once: nothing is read, allocated or written.

use super::viz::BARS;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The variable that names the file.
pub const ENV: &str = "SPOTAGUI_TRACE_VIZ";

fn path() -> Option<&'static PathBuf> {
  static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
  PATH
    .get_or_init(|| std::env::var_os(ENV).map(PathBuf::from))
    .as_ref()
}

/// What one second of frames came to.
#[derive(Debug, Default)]
pub struct Trace {
  since: Option<f64>,
  frames: u32,
  raw_peak: f32,
  raw_mean: f32,
  out_peak: f32,
}

/// What a frame knew besides the levels.
pub struct Frame<'a> {
  /// Which scene drew: `page` or `fullscreen`.
  pub scene: &'a str,
  /// The levels came from a capture (not the idle look or a synthetic source).
  pub real: bool,
  /// The window's own gain on them.
  pub gain: f32,
  /// The player's volume the engine reports (percent).
  pub volume: u8,
}

impl Trace {
  /// Takes in one frame at `time` (seconds): the levels the engine handed over (`raw`, before any
  /// processing here) and what the scene drew from them (`out`).
  pub fn note(&mut self, time: f64, raw: &[f32; BARS], out: &[f32; BARS], frame: &Frame) {
    if path().is_none() {
      return;
    }
    self.frames += 1;
    self.raw_peak = self.raw_peak.max(raw.iter().copied().fold(0.0, f32::max));
    self.raw_mean += raw.iter().sum::<f32>() / BARS as f32;
    self.out_peak = self.out_peak.max(out.iter().copied().fold(0.0, f32::max));
    let since = *self.since.get_or_insert(time);
    if time - since < 1.0 {
      return;
    }
    let line = self.line(frame);
    *self = Trace {
      since: Some(time),
      ..Trace::default()
    };
    if let Some(path) = path() {
      let wrote = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| writeln!(file, "{line}"));
      if let Err(e) = wrote {
        log::warn!("{ENV}: cannot write {}: {e}", path.display());
      }
    }
  }

  /// The line for the second that ended: peaks and means of the engine's levels, the window's
  /// gain, the peak drawn, the app volume, the capture's own input peak and the engine's
  /// levelling gain.
  fn line(&self, frame: &Frame) -> String {
    let (input_peak, input_gain) = crate::infra::audio::input_probe();
    let frames = self.frames.max(1) as f32;
    format!(
      "t={} scene={} real={} frames={} raw_peak={:.5} raw_mean={:.5} window_gain={:.2} out_peak={:.3} app_volume={} input_peak={:.5} input_gain={:.2}",
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |age| age.as_secs()),
      frame.scene,
      frame.real,
      self.frames,
      self.raw_peak,
      self.raw_mean / frames,
      frame.gain,
      self.out_peak,
      frame.volume,
      input_peak,
      input_gain,
    )
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_line_names_every_number_the_report_needs() {
    let mut trace = Trace::default();
    trace.frames = 2;
    trace.raw_peak = 0.02;
    trace.raw_mean = 0.02;
    trace.out_peak = 0.9;
    let line = trace.line(&Frame {
      scene: "page",
      real: true,
      gain: 45.0,
      volume: 7,
    });
    for key in [
      "scene=page",
      "real=true",
      "frames=2",
      "raw_peak=0.02000",
      "raw_mean=0.01000",
      "window_gain=45.00",
      "out_peak=0.900",
      "app_volume=7",
      "input_peak=",
      "input_gain=",
    ] {
      assert!(line.contains(key), "{key} missing from {line}");
    }
  }
}
