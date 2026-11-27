use super::*;
use std::time::{Duration, Instant};

#[test]
fn a_folder_is_the_sum_of_its_files_at_any_depth_and_a_missing_one_is_empty() {
  let dir = tempfile::tempdir().unwrap();
  std::fs::write(dir.path().join("a"), vec![0u8; 100]).unwrap();
  std::fs::create_dir_all(dir.path().join("x/y")).unwrap();
  std::fs::write(dir.path().join("x/b"), vec![0u8; 20]).unwrap();
  std::fs::write(dir.path().join("x/y/c"), vec![0u8; 3]).unwrap();
  assert_eq!(dir_size(dir.path()), 123);
  assert_eq!(dir_size(&dir.path().join("nothing")), 0);
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
  let dir = tempfile::tempdir().unwrap();
  let outside = tempfile::tempdir().unwrap();
  std::fs::write(outside.path().join("big"), vec![0u8; 5000]).unwrap();
  std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
  assert_eq!(dir_size(dir.path()), 0);
}

#[test]
fn sizes_read_in_bytes_kilobytes_megabytes_and_gigabytes() {
  assert_eq!(human_size(0), "0 B");
  assert_eq!(human_size(812), "812 B");
  assert_eq!(human_size(2048), "2 KB");
  assert_eq!(human_size(3_565_158), "3.4 MB");
  assert_eq!(human_size(1_288_490_189), "1.2 GB");
}

#[test]
fn the_notes_say_what_the_engine_really_does_with_its_cache() {
  assert_eq!(
    librespot_note(Some(1_288_490_189)),
    "Cache size: 1.2 GB. No size limit."
  );
  assert_eq!(librespot_note(None), "Cache size: measuring\u{2026}");
  assert_eq!(
    soloist_note(Some(3_565_158)),
    "Cache size: 3.4 MB of at most 2.0 GB."
  );
}

#[test]
fn the_probe_measures_off_the_calling_thread_and_hands_the_sizes_over() {
  let dir = tempfile::tempdir().unwrap();
  std::fs::write(dir.path().join("a"), vec![0u8; 42]).unwrap();
  let probe = Probe::default();
  assert_eq!(probe.sizes(), Sizes::default());
  probe.start(
    &eframe::egui::Context::default(),
    Folders {
      librespot: Some(dir.path().to_path_buf()),
      pages: Some(dir.path().to_path_buf()),
      ..Folders::default()
    },
  );
  let began = Instant::now();
  while probe.sizes().librespot.is_none() && began.elapsed() < Duration::from_secs(5) {
    std::thread::sleep(Duration::from_millis(5));
  }
  assert_eq!(probe.sizes().librespot, Some(42));
  assert_eq!(probe.sizes().soloist, None);
  assert_eq!(probe.sizes().pages, Some(42));
  assert_eq!(probe.sizes().covers, None);
}

#[test]
fn the_engine_folders_sit_under_the_engines_cache_dir() {
  let folders = Folders::engine(&Own::default());
  let librespot = folders.librespot.unwrap();
  assert!(librespot.ends_with("streaming_cache/audio"));
  assert!(folders.soloist.unwrap().ends_with("soloist"));
}

#[test]
fn an_own_cache_line_names_its_size_and_the_cap_from_the_setting() {
  assert_eq!(cap_text(512), "512 MB");
  assert_eq!(cap_text(64), "64 MB");
  assert_eq!(cap_text(2048), "2 GB");
  assert_eq!(
    own_note(Some(190_840_832), 512),
    "Cache size: 182.0 MB of at most 512 MB."
  );
  assert_eq!(
    own_note(None, 64),
    "Cache size: measuring\u{2026} (at most 64 MB)."
  );
  let own = Own::new(Path::new("/c/spotagui"), 1, 2);
  assert_eq!(own.covers.as_deref(), Some(Path::new("/c/spotagui/covers")));
  assert_eq!(own.pages.as_deref(), Some(Path::new("/c/spotagui/pages")));
}
