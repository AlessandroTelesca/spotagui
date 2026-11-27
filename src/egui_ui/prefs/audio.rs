//! The audio caches of the two engines, as Preferences says them.
//!
//! What the engine really has (read in the code, not assumed):
//! - librespot: an audio cache that is OFF by default (`streaming_audio_cache: false`,
//!   `core/user_config.rs`), switched by the config key `behavior.streaming_audio_cache` and read at
//!   the next start (`runtime/startup.rs` builds `StreamingConfig.audio_cache` from it). The folder
//!   is `<cache dir>/streaming_cache/audio` (`infra/player/streaming.rs`, `new_cache_only`) and
//!   `Cache::new(.., None)` gives it no size limit. There is no setting for a limit.
//! - Soloist: always on, in `<cache dir>/soloist`, started with a fixed cap of 2048 MB
//!   (`infra/soloist/process.rs`, `CACHE_MB`); no setting.
//!
//! So Preferences has a switch for librespot's cache and a read-only size line for both, and no
//! Clear button: both caches are in use by a running player, and the engine has no way to empty
//! them safely.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The cap Soloist is started with, in MB (`infra/soloist/process.rs`, private there).
pub const SOLOIST_CAP_MB: u64 = 2048;

/// The two cache folders, in the order the engine lays them out. `None` with no home folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
  pub librespot: Option<PathBuf>,
  pub soloist: Option<PathBuf>,
}

impl Folders {
  /// The folders the engine of this process uses (the shared `core::paths`).
  pub fn engine() -> Folders {
    Folders {
      librespot: crate::core::paths::app_cache_dir()
        .map(|dir| dir.join("streaming_cache").join("audio")),
      soloist: crate::core::paths::soloist_cache_dir(),
    }
  }
}

/// The folders' sizes in bytes, once measured. `None` until then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sizes {
  pub librespot: Option<u64>,
  pub soloist: Option<u64>,
}

/// The sizes, measured off the window's thread each time the page opens.
#[derive(Default)]
pub struct Probe {
  slot: Arc<Mutex<Sizes>>,
  /// Which measurement is the latest: an older one that finishes late is dropped.
  generation: Arc<Mutex<u64>>,
}

impl Probe {
  pub fn sizes(&self) -> Sizes {
    *self.slot.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Measures `folders` on a thread of its own and wakes the window when done.
  pub fn start(&self, ctx: &eframe::egui::Context, folders: Folders) {
    let generation = {
      let mut held = self
        .generation
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
      *held += 1;
      *held
    };
    let slot = Arc::clone(&self.slot);
    let latest = Arc::clone(&self.generation);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
      let sizes = Sizes {
        librespot: folders.librespot.as_deref().map(dir_size),
        soloist: folders.soloist.as_deref().map(dir_size),
      };
      if *latest.lock().unwrap_or_else(PoisonError::into_inner) == generation {
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = sizes;
        ctx.request_repaint();
      }
    });
  }

  /// Sets the sizes directly (the offline window, which has no folders worth measuring).
  pub fn set(&self, sizes: Sizes) {
    *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = sizes;
  }
}

/// The bytes under `path`, files only, never following a link. A folder that is not there is 0.
pub fn dir_size(path: &Path) -> u64 {
  let Ok(entries) = std::fs::read_dir(path) else {
    return 0;
  };
  entries
    .flatten()
    .map(|entry| match entry.file_type() {
      Ok(kind) if kind.is_dir() => dir_size(&entry.path()),
      Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |meta| meta.len()),
      _ => 0,
    })
    .sum()
}

/// `812 B`, `3.4 MB`, `1.2 GB`: decimal-looking units, one decimal from MB up.
pub fn human_size(bytes: u64) -> String {
  const KB: f64 = 1024.0;
  let value = bytes as f64;
  if bytes < 1024 {
    format!("{bytes} B")
  } else if value < KB * KB {
    format!("{:.0} KB", value / KB)
  } else if value < KB * KB * KB {
    format!("{:.1} MB", value / (KB * KB))
  } else {
    format!("{:.1} GB", value / (KB * KB * KB))
  }
}

/// The line about librespot's cache folder under the switch.
pub fn librespot_note(size: Option<u64>) -> String {
  match size {
    Some(bytes) => format!("Cache folder: {}. No size limit.", human_size(bytes)),
    None => "Cache folder: measuring\u{2026}".to_owned(),
  }
}

/// The line about Soloist's cache under its row.
pub fn soloist_note(size: Option<u64>) -> String {
  let cap = human_size(SOLOIST_CAP_MB << 20);
  match size {
    Some(bytes) => format!("Cache folder: {} of at most {cap}.", human_size(bytes)),
    None => format!("Cache folder: measuring\u{2026} (at most {cap})."),
  }
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
