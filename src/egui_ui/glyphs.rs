//! Characters the embedded fonts lack (Inter and Instrument Serif have no "♪", no block elements,
//! no CJK, no emoji). egui's own bundled fonts already stand behind every family and miss
//! those too, so a missing glyph drew the hollow box. This adds a *discovering* font provider:
//! egui asks it once per (family, character) that no installed font has, and it answers with a
//! system font that has the character, appended after the embedded fonts and egui's own, so
//! normal text renders exactly as before.
//!
//! Nothing is read at startup. The first miss walks a short list of standard font folders for a
//! short list of well-known file names, reads only the `cmap` of each candidate to see whether
//! it has the character, and loads the one file that does. A file that is not there is skipped
//! silently; with none installed the box stays, as it did. Colour emoji fonts (bitmap or colour
//! outlines) are not in the list: egui draws monochrome outlines only.

use eframe::egui::{
  Context, FallbackRequest, FontData, FontInsert, FontPriority, FontProvider, InsertFontFamily,
};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Well-known file names, in the order they are tried: symbols and music first, then a wide
/// Latin/symbol face, a monochrome emoji face, then the scripts (CJK, and a few more).
const CANDIDATES: &[&str] = &[
  "NotoSansSymbols2-Regular.ttf",
  "NotoSansSymbols-Regular.ttf",
  "NotoMusic-Regular.ttf",
  "NotoSansMath-Regular.ttf",
  "DejaVuSans.ttf",
  "NotoEmoji-Regular.ttf",
  "seguisym.ttf",
  "Apple Symbols.ttf",
  "NotoSansCJK-Regular.ttc",
  "NotoSansCJKjp-Regular.otf",
  "NotoSansCJKsc-Regular.otf",
  "NotoSansCJKkr-Regular.otf",
  "NotoSansJP-Regular.otf",
  "wqy-microhei.ttc",
  "wqy-zenhei.ttc",
  "DroidSansFallbackFull.ttf",
  "DroidSansFallback.ttf",
  "msyh.ttc",
  "YuGothR.ttc",
  "malgun.ttf",
  "PingFang.ttc",
  "Hiragino Sans GB.ttc",
  "Arial Unicode.ttf",
  "NotoSans-Regular.ttf",
  "NotoSansArabic-Regular.ttf",
  "NotoSansHebrew-Regular.ttf",
  "NotoSansThai-Regular.ttf",
  "NotoSansDevanagari-Regular.ttf",
];

/// How deep below a font folder the walk looks (`/usr/share/fonts/truetype/dejavu/` is 2).
const WALK_DEPTH: usize = 4;

/// Installs the provider. Cheap: it only stores the folder list; nothing is read until a
/// character is missing.
pub fn install(ctx: &Context) {
  ctx.add_font_provider(Arc::new(SystemFallback::new(standard_folders())));
}

/// The folders system fonts live in on this platform, user folders included.
fn standard_folders() -> Vec<PathBuf> {
  let home = std::env::var_os("HOME").map(PathBuf::from);
  let mut folders: Vec<PathBuf> = Vec::new();
  if cfg!(target_os = "macos") {
    folders.extend(
      [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
      ]
      .map(PathBuf::from),
    );
    folders.extend(home.iter().map(|home| home.join("Library/Fonts")));
  } else if cfg!(windows) {
    let root =
      std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    folders.push(root.join("Fonts"));
  } else {
    folders.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
      folders.push(PathBuf::from(data).join("fonts"));
    } else if let Some(home) = &home {
      folders.push(home.join(".local/share/fonts"));
    }
    folders.extend(home.iter().map(|home| home.join(".fonts")));
  }
  folders
}

/// Looks for the characters no installed font has in the system's fonts.
pub struct SystemFallback {
  folders: Vec<PathBuf>,
  /// The candidates that exist, in `CANDIDATES` order; found on the first miss.
  found: OnceLock<Vec<PathBuf>>,
  /// Each found file's `cmap` table (read once), `None` when it could not be read.
  tables: Mutex<HashMap<PathBuf, Option<Arc<Vec<u8>>>>>,
}

impl SystemFallback {
  pub fn new(folders: Vec<PathBuf>) -> Self {
    SystemFallback {
      folders,
      found: OnceLock::new(),
      tables: Mutex::new(HashMap::new()),
    }
  }

  fn files(&self) -> &[PathBuf] {
    self
      .found
      .get_or_init(|| find_files(&self.folders, CANDIDATES))
  }

  fn table(&self, path: &Path) -> Option<Arc<Vec<u8>>> {
    let mut tables = self.tables.lock().unwrap_or_else(PoisonError::into_inner);
    tables
      .entry(path.to_path_buf())
      .or_insert_with(|| read_cmap(path).map(Arc::new))
      .clone()
  }
}

impl FontProvider for SystemFallback {
  fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
    let wanted = request.cluster.chars().next()?;
    for path in self.files() {
      let Some(table) = self.table(path) else {
        continue;
      };
      if !cmap_covers(&table, wanted) {
        continue;
      }
      // Only the file that has the character is read whole (a CJK collection is some 20 MB).
      let Ok(bytes) = std::fs::read(path) else {
        continue;
      };
      let name = format!(
        "system-{}",
        path
          .file_stem()
          .and_then(|s| s.to_str())
          .unwrap_or("fallback")
      );
      return Some(FontInsert::new(
        &name,
        FontData::from_owned(bytes),
        vec![InsertFontFamily {
          family: request.family.clone(),
          priority: FontPriority::Lowest,
        }],
      ));
    }
    None
  }
}

/// The first existing file of each wanted name (compared without case) under `folders`, in
/// the order of `names`. Unreadable folders and missing names are skipped.
pub fn find_files(folders: &[PathBuf], names: &[&str]) -> Vec<PathBuf> {
  let mut seen: HashMap<String, PathBuf> = HashMap::new();
  for folder in folders {
    walk(folder, WALK_DEPTH, names, &mut seen);
  }
  names
    .iter()
    .filter_map(|name| seen.remove(&name.to_lowercase()))
    .collect()
}

fn walk(folder: &Path, depth: usize, names: &[&str], seen: &mut HashMap<String, PathBuf>) {
  let Ok(entries) = std::fs::read_dir(folder) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    let Ok(kind) = entry.file_type() else {
      continue;
    };
    if kind.is_dir() {
      if depth > 0 {
        walk(&path, depth - 1, names, seen);
      }
      continue;
    }
    let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
      continue;
    };
    let lower = file.to_lowercase();
    if names.iter().any(|name| name.to_lowercase() == lower) {
      seen.entry(lower).or_insert(path);
    }
  }
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
  Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
  Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Largest `cmap` table read: the biggest real ones are some 100 KB.
const CMAP_LIMIT: u32 = 2 << 20;

/// The `cmap` table of the first face of a `.ttf`, `.otf` or `.ttc`: only the table directory
/// and the table are read, not the glyphs.
fn read_cmap(path: &Path) -> Option<Vec<u8>> {
  let mut file = File::open(path).ok()?;
  let mut head = [0u8; 16];
  file.read_exact(&mut head).ok()?;
  let mut face = 0;
  if &head[..4] == b"ttcf" {
    face = u64::from(be32(&head, 12)?);
    file.seek(SeekFrom::Start(face)).ok()?;
    file.read_exact(&mut head).ok()?;
  }
  let tables = usize::from(be16(&head, 4)?);
  let mut directory = vec![0u8; tables * 16];
  file.seek(SeekFrom::Start(face + 12)).ok()?;
  file.read_exact(&mut directory).ok()?;
  let (records, _) = directory.as_chunks::<16>();
  let record = records.iter().find(|r| &r[..4] == b"cmap")?;
  let (offset, length) = (be32(record, 8)?, be32(record, 12)?);
  if length > CMAP_LIMIT {
    return None;
  }
  let mut table = vec![0u8; length as usize];
  file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
  file.read_exact(&mut table).ok()?;
  Some(table)
}

/// Whether a `cmap` table maps `c` to a glyph: its Unicode subtables of format 4 (the basic
/// plane) and 12 (all planes), which every font in the list uses.
pub fn cmap_covers(table: &[u8], c: char) -> bool {
  let c = u32::from(c);
  let Some(count) = be16(table, 2) else {
    return false;
  };
  (0..usize::from(count)).any(|i| {
    let record = 4 + i * 8;
    let (platform, encoding) = (be16(table, record), be16(table, record + 2));
    let unicode = matches!(
      (platform, encoding),
      (Some(0), _) | (Some(3), Some(1)) | (Some(3), Some(10))
    );
    unicode
      && be32(table, record + 4)
        .and_then(|offset| subtable_covers(table, offset as usize, c))
        .unwrap_or(false)
  })
}

fn subtable_covers(table: &[u8], at: usize, c: u32) -> Option<bool> {
  match be16(table, at)? {
    4 => {
      if c > 0xFFFF {
        return Some(false);
      }
      let segments = usize::from(be16(table, at + 6)? / 2);
      let ends = at + 14;
      let starts = ends + segments * 2 + 2;
      let deltas = starts + segments * 2;
      let ranges = deltas + segments * 2;
      for s in 0..segments {
        let end = u32::from(be16(table, ends + s * 2)?);
        if c > end {
          continue;
        }
        let start = u32::from(be16(table, starts + s * 2)?);
        if c < start {
          return Some(false);
        }
        let delta = be16(table, deltas + s * 2)?;
        let range = be16(table, ranges + s * 2)?;
        let glyph = if range == 0 {
          (c as u16).wrapping_add(delta)
        } else {
          let at = ranges + s * 2 + usize::from(range) + (c - start) as usize * 2;
          match be16(table, at)? {
            0 => 0,
            glyph => glyph.wrapping_add(delta),
          }
        };
        return Some(glyph != 0);
      }
      Some(false)
    }
    12 => {
      let groups = be32(table, at + 12)? as usize;
      for g in 0..groups {
        let group = at + 16 + g * 12;
        let (start, end) = (be32(table, group)?, be32(table, group + 4)?);
        if (start..=end).contains(&c) {
          return Some(true);
        }
      }
      Some(false)
    }
    _ => Some(false),
  }
}

/// The family a request is for, for the tests below.
#[cfg(test)]
fn request(family: &eframe::egui::FontFamily, cluster: &str) -> Option<FontInsert> {
  let folders = vec![];
  SystemFallback::new(folders).font_for(&FallbackRequest { cluster, family })
}

#[cfg(test)]
mod tests {
  use super::*;
  use eframe::egui::FontFamily;

  const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
  const SERIF: &[u8] = include_bytes!("../../assets/fonts/InstrumentSerif-Regular.ttf");

  fn table_of_font(bytes: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("font.ttf");
    std::fs::write(&path, bytes).unwrap();
    read_cmap(&path).expect("a cmap")
  }

  #[test]
  fn the_cmap_reader_agrees_with_the_embedded_fonts_about_what_they_have() {
    let inter = table_of_font(INTER);
    let serif = table_of_font(SERIF);
    for table in [&inter, &serif] {
      assert!(cmap_covers(table, 'A'));
      assert!(cmap_covers(table, 'é'));
      assert!(!cmap_covers(table, '\u{258C}'));
      assert!(!cmap_covers(table, '漢'));
    }
    // Inter has the note, Instrument Serif (the lyrics) does not.
    assert!(cmap_covers(&inter, '\u{266A}'));
    assert!(!cmap_covers(&serif, '\u{266A}'));
  }

  /// A format 12 table with one group, behind one Unicode record.
  fn format12(start: u32, end: u32) -> Vec<u8> {
    let mut t = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12];
    t.extend([0, 12, 0, 0]);
    t.extend(28u32.to_be_bytes());
    t.extend([0; 4]);
    t.extend(1u32.to_be_bytes());
    for value in [start, end, 5] {
      t.extend(value.to_be_bytes());
    }
    t
  }

  #[test]
  fn a_format_12_group_covers_its_range_only() {
    let table = format12(0x2580, 0x259F);
    assert!(cmap_covers(&table, '\u{258C}'));
    assert!(!cmap_covers(&table, '\u{266A}'));
  }

  #[test]
  fn the_walk_finds_wanted_names_in_order_and_skips_missing_ones() {
    let dir = tempfile::tempdir().unwrap();
    let deep = dir.path().join("truetype/dejavu");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("DejaVuSans.ttf"), b"x").unwrap();
    std::fs::write(dir.path().join("notosanssymbols2-regular.TTF"), b"x").unwrap();
    std::fs::write(dir.path().join("Other.ttf"), b"x").unwrap();
    let names = [
      "NotoSansSymbols2-Regular.ttf",
      "NotMissing.ttf",
      "DejaVuSans.ttf",
    ];
    let found = find_files(
      &[dir.path().to_path_buf(), dir.path().join("nonexistent")],
      &names,
    );
    assert_eq!(found.len(), 2);
    assert!(found[0].ends_with("notosanssymbols2-regular.TTF"));
    assert!(found[1].ends_with("DejaVuSans.ttf"));
  }

  #[test]
  fn without_any_system_font_nothing_is_offered() {
    assert!(request(&FontFamily::Proportional, "\u{266A}").is_none());
  }

  #[test]
  fn a_found_font_is_offered_as_the_last_fallback_of_the_family_asked_for() {
    // A "system font": the embedded Inter, whose cmap has 'A'.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("DejaVuSans.ttf"), INTER).unwrap();
    let provider = SystemFallback::new(vec![dir.path().to_path_buf()]);
    for family in [FontFamily::Proportional, FontFamily::Name("serif".into())] {
      let insert = provider
        .font_for(&FallbackRequest {
          cluster: "A",
          family: &family,
        })
        .expect("offered");
      assert_eq!(insert.families.len(), 1);
      assert_eq!(insert.families[0].family, family);
      assert_eq!(insert.families[0].priority, FontPriority::Lowest);
    }
    // A character the file lacks is not offered from it.
    let none = provider.font_for(&FallbackRequest {
      cluster: "\u{258C}",
      family: &FontFamily::Proportional,
    });
    assert!(none.is_none());
  }
}
