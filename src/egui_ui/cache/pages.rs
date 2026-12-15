//! Page snapshots: the last published view of each page, one JSON file per page, so the next
//! start can show it at once (marked stale) until the engine publishes a fresh one.
//!
//! `pages.load::<View>(&PageKey::Playlist(id))` reads a page and `pages.store(&key, &view)` is
//! called where the view is published. `store` serialises on the caller's thread (cheap) and
//! hands the bytes to a writer thread that debounces per page, skips a write when the content did
//! not change, and writes everything still pending on drop.
//!
//! The collection pages (a playlist, an album, an artist, a show, the liked songs) are many and
//! big, so they live in a folder of their own, `collections/`, with their own size cap: opening
//! a hundred playlists evicts the oldest of them, never Home, the Library or the playback.

use super::disk::DiskLru;
use super::fnv1a;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Bump when a saved view changes shape in a way old files cannot be read as.
pub const PAGE_VERSION: u32 = 1;
/// A page is written at most this often.
pub const DEBOUNCE: Duration = Duration::from_secs(1);

/// Which page a snapshot belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[allow(dead_code)] // the pages that are not built yet
pub enum PageKey {
  Playback,
  Queue,
  History,
  Home,
  Library,
  Search,
  /// The four covers of each playlist without a picture of its own.
  Mosaics,
  /// When each playlist was last played or opened here.
  Recents,
  /// Which tracks each of the user's playlists holds, as hashes.
  Membership,
  /// The sound features Smart DJ fetched.
  Features,
  /// The tracks Smart DJ found Spotify has no analysis for (kept apart so an older
  /// `features.json` still loads).
  FeaturesMissing,
  /// The finished Smart DJ orders, one per playlist or album.
  DjOrders,
  Playlist(String),
  Album(String),
  Artist(String),
  Podcast(String),
  Liked,
}

/// The folder (inside the pages folder) the collection pages are saved in.
const COLLECTIONS: &str = "collections";

impl PageKey {
  /// The pages that live in the collections folder.
  fn is_collection(&self) -> bool {
    matches!(
      self,
      PageKey::Playlist(_)
        | PageKey::Album(_)
        | PageKey::Artist(_)
        | PageKey::Podcast(_)
        | PageKey::Liked
    )
  }

  /// A safe file name: fixed for singletons, a hash of the id for the others.
  fn file_name(&self) -> String {
    let with_id = |kind: &str, id: &str| format!("{kind}-{:016x}.json", fnv1a(id.as_bytes()));
    match self {
      PageKey::Podcast(id) => with_id("podcast", id),
      PageKey::Liked => "liked.json".into(),
      PageKey::Playback => "playback.json".into(),
      PageKey::Queue => "queue.json".into(),
      PageKey::History => "history.json".into(),
      PageKey::Home => "home.json".into(),
      PageKey::Library => "library.json".into(),
      PageKey::Search => "search.json".into(),
      PageKey::Mosaics => "mosaics.json".into(),
      PageKey::Recents => "recents.json".into(),
      PageKey::Membership => "membership.json".into(),
      PageKey::Features => "features.json".into(),
      PageKey::FeaturesMissing => "features-missing.json".into(),
      PageKey::DjOrders => "djorders.json".into(),
      PageKey::Playlist(id) => with_id("playlist", id),
      PageKey::Album(id) => with_id("album", id),
      PageKey::Artist(id) => with_id("artist", id),
    }
  }
}

#[derive(Serialize)]
struct EnvelopeOut<'a, T> {
  v: u32,
  data: &'a T,
}

#[derive(Deserialize)]
struct EnvelopeIn {
  v: u32,
  data: serde_json::Value,
}

enum Msg {
  Put(String, Vec<u8>),
  Flush(Sender<()>),
}

struct Writer {
  tx: Option<Sender<Msg>>,
  thread: Option<JoinHandle<()>>,
}

/// The two folders: the singleton pages, and the collection pages with a cap of their own.
struct Folders {
  pages: Arc<DiskLru>,
  collections: Arc<DiskLru>,
}

impl Folders {
  fn of(&self, key: &PageKey) -> &Arc<DiskLru> {
    if key.is_collection() {
      &self.collections
    } else {
      &self.pages
    }
  }

  /// The folder a file name belongs to (the writer only has the name).
  fn of_file(&self, name: &str) -> &Arc<DiskLru> {
    let collection = ["playlist-", "album-", "artist-", "podcast-", "liked."]
      .iter()
      .any(|prefix| name.starts_with(prefix));
    if collection {
      &self.collections
    } else {
      &self.pages
    }
  }
}

/// The page folder. Reading needs no thread; the writer starts with the first `store`.
pub struct Pages {
  folders: Option<Arc<Folders>>,
  debounce: Duration,
  writer: OnceLock<Writer>,
}

impl Pages {
  /// `dir` is the pages folder, `cap` the size cap in bytes of each of its two folders.
  pub fn open(dir: PathBuf, cap: u64, debounce: Duration) -> Pages {
    let collections = DiskLru::new(dir.join(COLLECTIONS), cap);
    Pages {
      folders: Some(Arc::new(Folders {
        pages: Arc::new(DiskLru::new(dir, cap)),
        collections: Arc::new(collections),
      })),
      debounce,
      writer: OnceLock::new(),
    }
  }

  /// No folder: loads find nothing and stores are dropped.
  pub fn disabled() -> Pages {
    Pages {
      folders: None,
      debounce: DEBOUNCE,
      writer: OnceLock::new(),
    }
  }

  /// The saved value, or `None` when there is none. A file with another version or content that
  /// does not parse is deleted and counts as none.
  pub fn load<T: DeserializeOwned>(&self, key: &PageKey) -> Option<T> {
    let lru = self.folders.as_ref()?.of(key);
    let name = key.file_name();
    let bytes = lru.get(&name)?;
    let parsed = serde_json::from_slice::<EnvelopeIn>(&bytes)
      .ok()
      .filter(|envelope| envelope.v == PAGE_VERSION)
      .and_then(|envelope| serde_json::from_value(envelope.data).ok());
    if parsed.is_none() {
      log::info!("[cache] dropping unreadable page snapshot {name}");
      lru.remove(&name);
    }
    parsed
  }

  /// Hands the value to the writer. Never blocks on the disk.
  pub fn store<T: Serialize>(&self, key: &PageKey, value: &T) {
    let Some(folders) = &self.folders else { return };
    let envelope = EnvelopeOut {
      v: PAGE_VERSION,
      data: value,
    };
    let Ok(bytes) = serde_json::to_vec(&envelope) else {
      return;
    };
    let writer = self
      .writer
      .get_or_init(|| spawn_writer(Arc::clone(folders), self.debounce));
    if let Some(tx) = &writer.tx {
      let _ = tx.send(Msg::Put(key.file_name(), bytes));
    }
  }

  /// Deletes a page's saved snapshot (a deleted playlist must not come back at the next start).
  /// What is still waiting in the writer goes to the disk first, so it cannot be written after.
  pub fn remove(&self, key: &PageKey) {
    let Some(folders) = &self.folders else { return };
    self.flush();
    folders.of(key).remove(&key.file_name());
  }

  /// Writes everything pending now (bounded wait).
  pub fn flush(&self) {
    let Some(Writer { tx: Some(tx), .. }) = self.writer.get() else {
      return;
    };
    let (ack_tx, ack) = channel();
    if tx.send(Msg::Flush(ack_tx)).is_ok() {
      let _ = ack.recv_timeout(Duration::from_secs(3));
    }
  }
}

impl Drop for Pages {
  /// The writer finishes what is pending, then stops.
  fn drop(&mut self) {
    if let Some(mut writer) = self.writer.take() {
      drop(writer.tx.take());
      if let Some(thread) = writer.thread.take() {
        let _ = thread.join();
      }
    }
  }
}

fn spawn_writer(lru: Arc<Folders>, debounce: Duration) -> Writer {
  let (tx, rx) = channel();
  let thread = std::thread::Builder::new()
    .name("spotagui-pages".into())
    .spawn(move || {
      lru.pages.scan();
      lru.collections.scan();
      let lru = &*lru;
      let mut pending: HashMap<String, Vec<u8>> = HashMap::new();
      let mut written: HashMap<String, (u64, Instant)> = HashMap::new();
      loop {
        let next_due = pending
          .keys()
          .filter_map(|name| written.get(name).map(|(_, at)| *at + debounce))
          .min();
        let received = match next_due {
          Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
          None if pending.is_empty() => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
          None => Err(RecvTimeoutError::Timeout),
        };
        let mut everything = false;
        let mut ack = None;
        match received {
          Ok(Msg::Put(name, bytes)) => {
            pending.insert(name, bytes);
          }
          Ok(Msg::Flush(sender)) => {
            everything = true;
            ack = Some(sender);
          }
          Err(RecvTimeoutError::Timeout) => {}
          Err(RecvTimeoutError::Disconnected) => {
            write_pending(lru, &mut pending, &mut written, debounce, true);
            return;
          }
        }
        write_pending(lru, &mut pending, &mut written, debounce, everything);
        if let Some(sender) = ack {
          let _ = sender.send(());
        }
      }
    })
    .ok();
  Writer {
    tx: thread.is_some().then_some(tx),
    thread,
  }
}

/// Writes the pages that are due (all of them with `everything`), skipping unchanged content.
fn write_pending(
  folders: &Folders,
  pending: &mut HashMap<String, Vec<u8>>,
  written: &mut HashMap<String, (u64, Instant)>,
  debounce: Duration,
  everything: bool,
) {
  let now = Instant::now();
  let due: Vec<String> = pending
    .keys()
    .filter(|name| {
      everything
        || written
          .get(*name)
          .is_none_or(|(_, at)| now >= *at + debounce)
    })
    .cloned()
    .collect();
  for name in due {
    let Some(bytes) = pending.remove(&name) else {
      continue;
    };
    let hash = fnv1a(&bytes);
    if written.get(&name).is_some_and(|(last, _)| *last == hash) {
      continue;
    }
    match folders.of_file(&name).put(&name, &bytes) {
      Ok(()) => {
        written.insert(name, (hash, now));
      }
      Err(e) => log::warn!("[cache] could not write {name}: {e}"),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  struct View {
    title: String,
  }

  fn view(title: &str) -> View {
    View {
      title: title.into(),
    }
  }

  fn open(dir: &std::path::Path, debounce: Duration) -> Pages {
    Pages::open(dir.to_path_buf(), 1 << 20, debounce)
  }

  #[test]
  fn a_page_snapshot_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let first = open(dir.path(), Duration::from_millis(10));
    first.store(&PageKey::Playlist("abc".into()), &view("mix"));
    first.store(&PageKey::Playback, &view("song"));
    drop(first);
    let second = open(dir.path(), DEBOUNCE);
    assert_eq!(
      second.load(&PageKey::Playlist("abc".into())),
      Some(view("mix"))
    );
    assert_eq!(second.load(&PageKey::Playback), Some(view("song")));
    assert_eq!(second.load::<View>(&PageKey::Queue), None);
  }

  #[test]
  fn a_snapshot_with_a_wrong_version_or_broken_content_is_ignored_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let pages = open(dir.path(), DEBOUNCE);
    let wrong = dir.path().join("playback.json");
    std::fs::write(&wrong, br#"{"v":999,"data":{"title":"x"}}"#).unwrap();
    assert_eq!(pages.load::<View>(&PageKey::Playback), None);
    assert!(!wrong.exists());
    let broken = dir.path().join("queue.json");
    std::fs::write(&broken, b"{not json").unwrap();
    assert_eq!(pages.load::<View>(&PageKey::Queue), None);
    assert!(!broken.exists());
    let wrong_shape = dir.path().join("home.json");
    std::fs::write(&wrong_shape, br#"{"v":1,"data":{"other":1}}"#).unwrap();
    assert_eq!(pages.load::<View>(&PageKey::Home), None);
    assert!(!wrong_shape.exists());
  }

  #[test]
  fn the_debounced_writer_writes_the_latest_value_and_flushes_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let pages = open(dir.path(), Duration::from_secs(60));
    pages.store(&PageKey::Playback, &view("one"));
    // The first write of a page goes out at once.
    let file = dir.path().join("playback.json");
    let began = Instant::now();
    while !file.exists() && began.elapsed() < Duration::from_secs(5) {
      std::thread::sleep(Duration::from_millis(5));
    }
    assert!(file.exists());
    pages.store(&PageKey::Playback, &view("two"));
    pages.store(&PageKey::Playback, &view("three"));
    std::thread::sleep(Duration::from_millis(100));
    let reader = open(dir.path(), DEBOUNCE);
    assert_eq!(
      reader.load(&PageKey::Playback),
      Some(view("one")),
      "debounced"
    );
    drop(pages);
    assert_eq!(
      reader.load(&PageKey::Playback),
      Some(view("three")),
      "flushed"
    );
  }

  #[test]
  fn an_unchanged_page_is_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let pages = open(dir.path(), Duration::from_millis(1));
    pages.store(&PageKey::Playback, &view("same"));
    pages.flush();
    let file = dir.path().join("playback.json");
    let past = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
      .write(true)
      .open(&file)
      .unwrap()
      .set_modified(past)
      .unwrap();
    pages.store(&PageKey::Playback, &view("same"));
    pages.flush();
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), past);
  }

  #[test]
  fn the_collection_pages_are_bounded_and_never_push_the_singleton_pages_out() {
    let dir = tempfile::tempdir().unwrap();
    // Room for about three of the ~600 byte collection pages.
    let pages = Pages::open(dir.path().to_path_buf(), 2_000, Duration::from_millis(1));
    pages.store(&PageKey::Library, &view("library"));
    pages.flush();
    let big = |n: usize| view(&format!("{n}{}", "x".repeat(580)));
    for n in 0..12 {
      pages.store(&PageKey::Playlist(format!("spotify:playlist:{n}")), &big(n));
      pages.flush();
      std::thread::sleep(Duration::from_millis(5));
    }
    let size: u64 = std::fs::read_dir(dir.path().join(COLLECTIONS))
      .unwrap()
      .flatten()
      .map(|entry| entry.metadata().unwrap().len())
      .sum();
    assert!(size <= 2_000, "{size} bytes of collection pages");
    assert_eq!(pages.load::<View>(&PageKey::Library), Some(view("library")));
    let newest = PageKey::Playlist("spotify:playlist:11".into());
    assert_eq!(pages.load::<View>(&newest), Some(big(11)));
    let oldest = PageKey::Playlist("spotify:playlist:0".into());
    assert_eq!(pages.load::<View>(&oldest), None);
  }

  #[test]
  fn a_disabled_cache_loads_nothing_and_stores_nothing() {
    let pages = Pages::disabled();
    pages.store(&PageKey::Playback, &view("x"));
    assert_eq!(pages.load::<View>(&PageKey::Playback), None);
  }
}
