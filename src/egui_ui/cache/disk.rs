//! A folder of files with a size cap and least-recently-used eviction. The recency stamp is the
//! file's modification time, touched on a read at most once a day. One scan at startup (run it
//! off the UI thread) builds an in-memory index; after that the total is kept up to date by the
//! writes and no fetch rescans the folder.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// A read refreshes the stamp only when it is older than this.
const TOUCH_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// Temp files older than this are leftovers of a crash.
const STALE_TEMP: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Entry {
  len: u64,
  stamp: SystemTime,
}

#[derive(Default)]
struct State {
  index: HashMap<String, Entry>,
  total: u64,
}

pub struct DiskLru {
  dir: PathBuf,
  cap: u64,
  state: Mutex<State>,
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl DiskLru {
  /// `cap` is in bytes. The folder is created (privately) if it is missing.
  pub fn new(dir: PathBuf, cap: u64) -> Self {
    if let Err(e) = crate::core::paths::ensure_private_dir(&dir) {
      log::warn!("[cache] {e:#}");
    }
    DiskLru {
      dir,
      cap,
      state: Mutex::default(),
    }
  }

  fn state(&self) -> std::sync::MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Reads the folder once: builds the index, drops old temp files, trims to the cap.
  pub fn scan(&self) {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&self.dir) {
      for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
          continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let stamp = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if name.starts_with('.') {
          if SystemTime::now()
            .duration_since(stamp)
            .is_ok_and(|age| age > STALE_TEMP)
          {
            let _ = std::fs::remove_file(entry.path());
          }
          continue;
        }
        found.push((
          name,
          Entry {
            len: meta.len(),
            stamp,
          },
        ));
      }
    }
    let mut state = self.state();
    for (name, entry) in found {
      state.index.entry(name).or_insert(entry);
    }
    state.total = state.index.values().map(|e| e.len).sum();
    self.evict(&mut state);
  }

  /// The bytes of `name`, and a refreshed recency stamp when the old one is a day old.
  pub fn get(&self, name: &str) -> Option<Vec<u8>> {
    let path = self.dir.join(name);
    let mut file = std::fs::OpenOptions::new()
      .read(true)
      .write(true)
      .open(&path)
      .or_else(|_| std::fs::File::open(&path))
      .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let now = SystemTime::now();
    let mut state = self.state();
    let known = state.index.get(name).map(|e| e.stamp);
    let stamp = known.or_else(|| file.metadata().ok()?.modified().ok());
    if stamp.is_some_and(|s| now.duration_since(s).is_ok_and(|age| age > TOUCH_AFTER)) {
      let _ = file.set_modified(now);
      if let Some(entry) = state.index.get_mut(name) {
        entry.stamp = now;
      }
    }
    Some(bytes)
  }

  /// Writes `bytes` atomically (temp file, then rename) and trims the folder to the cap.
  pub fn put(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    debug_assert!(!name.contains(['/', '\\']) && !name.starts_with('.'));
    let tmp = self.dir.join(format!(
      ".{}.{}.tmp",
      std::process::id(),
      TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = std::fs::File::create(&tmp)
      .and_then(|mut file| file.write_all(bytes))
      .and_then(|()| std::fs::rename(&tmp, self.dir.join(name)));
    if let Err(e) = written {
      let _ = std::fs::remove_file(&tmp);
      return Err(e);
    }
    let mut state = self.state();
    let entry = Entry {
      len: bytes.len() as u64,
      stamp: SystemTime::now(),
    };
    if let Some(old) = state.index.insert(name.to_owned(), entry) {
      state.total -= old.len;
    }
    state.total += entry.len;
    self.evict(&mut state);
    Ok(())
  }

  pub fn remove(&self, name: &str) {
    let _ = std::fs::remove_file(self.dir.join(name));
    let mut state = self.state();
    if let Some(old) = state.index.remove(name) {
      state.total -= old.len;
    }
  }

  /// Over the cap: delete the oldest files until the total is under 90% of it.
  fn evict(&self, state: &mut State) {
    if state.total <= self.cap {
      return;
    }
    let target = self.cap / 10 * 9;
    let mut by_age: Vec<(SystemTime, String)> = state
      .index
      .iter()
      .map(|(name, entry)| (entry.stamp, name.clone()))
      .collect();
    by_age.sort();
    for (_, name) in by_age {
      if state.total <= target {
        break;
      }
      let _ = std::fs::remove_file(self.dir.join(&name));
      if let Some(old) = state.index.remove(&name) {
        state.total -= old.len;
      }
    }
  }

  #[cfg(test)]
  pub fn total(&self) -> u64 {
    self.state().total
  }

  /// Backdates a file's recency stamp (tests).
  #[cfg(test)]
  pub fn set_stamp(&self, name: &str, stamp: SystemTime) {
    if let Ok(file) = std::fs::OpenOptions::new()
      .write(true)
      .open(self.dir.join(name))
    {
      let _ = file.set_modified(stamp);
    }
    if let Some(entry) = self.state().index.get_mut(name) {
      entry.stamp = stamp;
    }
  }

  #[cfg(test)]
  pub fn dir(&self) -> &std::path::Path {
    &self.dir
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn ago(secs: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(secs)
  }

  fn on_disk(lru: &DiskLru) -> u64 {
    std::fs::read_dir(lru.dir())
      .unwrap()
      .flatten()
      .map(|e| e.metadata().unwrap().len())
      .sum()
  }

  #[test]
  fn the_folder_never_stays_above_its_cap_and_the_oldest_files_go_first() {
    let dir = tempfile::tempdir().unwrap();
    let lru = DiskLru::new(dir.path().to_path_buf(), 1000);
    for i in 0..9 {
      lru.put(&format!("f{i}"), &[0; 100]).unwrap();
      lru.set_stamp(&format!("f{i}"), ago(1000 - i * 10));
    }
    assert_eq!(lru.total(), 900);
    // One more pushes the total to 1000 (at the cap, kept); two more exceed it.
    lru.put("f9", &[0; 100]).unwrap();
    lru.put("f10", &[0; 100]).unwrap();
    assert!(lru.total() <= 900, "trimmed to 90%: {}", lru.total());
    assert_eq!(on_disk(&lru), lru.total());
    assert!(lru.get("f0").is_none() && lru.get("f1").is_none());
    assert!(lru.get("f10").is_some() && lru.get("f9").is_some());
  }

  #[test]
  fn a_scan_rebuilds_the_total_and_trims_a_folder_that_is_over_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    {
      let big = DiskLru::new(dir.path().to_path_buf(), 10_000);
      for i in 0..10 {
        big.put(&format!("f{i}"), &[0; 100]).unwrap();
        big.set_stamp(&format!("f{i}"), ago(1000 - i * 10));
      }
    }
    let small = DiskLru::new(dir.path().to_path_buf(), 500);
    small.scan();
    assert!(small.total() <= 450);
    assert!(small.get("f0").is_none());
    assert!(small.get("f9").is_some());
  }

  #[test]
  fn a_read_touches_a_day_old_file_but_leaves_a_fresh_one_alone() {
    let dir = tempfile::tempdir().unwrap();
    let lru = DiskLru::new(dir.path().to_path_buf(), 1000);
    lru.put("old", b"x").unwrap();
    lru.put("new", b"x").unwrap();
    lru.set_stamp("old", ago(3 * 24 * 3600));
    let fresh = ago(60);
    lru.set_stamp("new", fresh);
    assert!(lru.get("old").is_some() && lru.get("new").is_some());
    let mtime = |name: &str| {
      std::fs::metadata(lru.dir().join(name))
        .unwrap()
        .modified()
        .unwrap()
    };
    assert!(mtime("old") > ago(60));
    assert!(mtime("new") <= fresh + Duration::from_secs(1));
  }

  #[test]
  fn an_old_temp_file_is_swept_by_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let lru = DiskLru::new(dir.path().to_path_buf(), 1000);
    let temp = dir.path().join(".1.1.tmp");
    std::fs::write(&temp, b"half").unwrap();
    std::fs::File::options()
      .write(true)
      .open(&temp)
      .unwrap()
      .set_modified(ago(3600))
      .unwrap();
    lru.scan();
    assert!(!temp.exists());
  }
}
