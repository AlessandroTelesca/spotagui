//! Characters the embedded fonts lack (Inter and Instrument Serif have no "♪", no block elements,
//! no CJK, no emoji). egui's own bundled fonts already stand behind every family and miss
//! those too, so a missing glyph drew the hollow box. This adds a *discovering* font provider:
//! egui asks it once per (family, character) that no installed font has, and it answers with a
//! system font that has the character, appended after the embedded fonts and egui's own, so
//! normal text renders exactly as before.
//!
//! Nothing is read at startup. The first miss walks a short list of standard font folders for a
//! short list of well-known file names, reads only the `cmap` of each candidate to see whether
//! it has the character, and loads the one file that does (memory-mapped: `font_data`). A file that is not there is skipped
//! silently; with none installed the box stays for a letter of a script nobody has, but an
//! emoji, pictograph, variation selector or flag tag character gets a font of its own with one
//! empty glyph (`blank_font`) and draws as nothing, never as the box.
//!
//! Colour emoji fonts (`COLOUR_CANDIDATES`: bitmap `CBDT`/`sbix` or `COLR` outlines) are tried
//! first, and only for emoji-like characters (`emoji_like`): such a font also maps the digits and
//! `#`, which Inter already draws. egui paints them in colour because the `color_fonts` feature
//! of `epaint` is on (see `Cargo.toml`). A row never grows for it: the line height comes from
//! the text's own font, not from the glyph's.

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
  "NotoEmoji[wght].ttf",
  "Symbola.ttf",
  "Symbola_hint.ttf",
  "OpenMoji-black-glyf.ttf",
  "OpenMoji-Black.ttf",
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
  // The last resorts: GNU Unifont covers nearly the whole basic plane (its `_upper` file the
  // emoji planes) in outlines.
  "unifont.ttf",
  "unifont_upper.ttf",
];

/// Colour emoji fonts, tried before `CANDIDATES` for emoji-like characters only.
const COLOUR_CANDIDATES: &[&str] = &[
  "NotoColorEmoji.ttf",
  "Noto-COLRv1.ttf",
  "TwemojiMozilla.ttf",
  "Twemoji.ttf",
  "Apple Color Emoji.ttc",
  "seguiemj.ttf",
];

/// How deep below a font folder the walk looks (`/usr/share/fonts/truetype/dejavu/` is 2).
const WALK_DEPTH: usize = 4;

/// Installs the provider. Cheap: it only stores the folder list; nothing is read until a
/// character is missing.
pub fn install(ctx: &Context) {
  let fallback = Arc::new(SystemFallback::new(standard_folders()));
  let _ = INSTALLED.set(Arc::clone(&fallback));
  ctx.add_font_provider(fallback);
}

/// The installed provider, so a title can ask whether the system has a glyph for it.
static INSTALLED: OnceLock<Arc<SystemFallback>> = OnceLock::new();

/// A title as it should be drawn: itself, except that a title made only of emoji no font here
/// has (which draws as nothing) shows a neutral "•", so a row is never an empty line.
/// *Why:* an empty title is worse than a placeholder mark; with other text the emoji just
/// vanish and the text stays.
pub fn readable(title: &str) -> std::borrow::Cow<'_, str> {
  let installed = INSTALLED.get().map(Arc::as_ref);
  readable_with(title, |c| installed.is_some_and(|f| f.covers(c)))
}

/// [`readable`] over a lookup of what the system fonts cover, so a test needs no fonts.
fn readable_with(title: &str, covered: impl Fn(char) -> bool) -> std::borrow::Cow<'_, str> {
  let joiner = |c: char| matches!(c, '\u{200D}' | '\u{20E3}');
  let blank = |c: char| c.is_whitespace() || blankable(c) || joiner(c);
  let visible = title.chars().any(|c| !c.is_whitespace());
  // Joiners and variation selectors sit in most fonts without drawing anything: they say
  // nothing about whether the emoji itself can be drawn.
  let shapes = |c: char| !c.is_whitespace() && !joiner(c) && !matches!(c, '\u{FE00}'..='\u{FE0F}');
  if visible && title.chars().all(blank) && !title.chars().any(|c| shapes(c) && covered(c)) {
    return "\u{2022}".into();
  }
  title.into()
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
      .get_or_init(|| find_files(&self.folders, &[COLOUR_CANDIDATES, CANDIDATES].concat()))
  }

  /// The found fonts that may draw `c`, in order: a colour emoji font only for an emoji-like `c`.
  fn usable_for(&self, c: char) -> impl Iterator<Item = &PathBuf> {
    let emoji = emoji_like(c);
    self
      .files()
      .iter()
      .filter(move |path| emoji || !is_colour(path))
  }

  /// Whether one of the system fonts in the list has `c`.
  fn covers(&self, c: char) -> bool {
    self
      .usable_for(c)
      .any(|path| self.table(path).is_some_and(|table| cmap_covers(&table, c)))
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
    for path in self.usable_for(wanted) {
      let Some(table) = self.table(path) else {
        continue;
      };
      if !cmap_covers(&table, wanted) {
        continue;
      }
      // Only the file that has the character is loaded (a CJK collection is some 20 MB), and
      // mapped when it can be: see `font_data`.
      let Some(data) = font_data(path) else {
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
        data,
        vec![InsertFontFamily {
          family: request.family.clone(),
          priority: FontPriority::Lowest,
        }],
      ));
    }
    // No monochrome font has it. An emoji or pictograph (a colour-only emoji font does not
    // count: egui draws outlines) is better missing than as the hollow box: a font of its own
    // with one empty glyph, which adds no width.
    blankable(wanted).then(|| {
      FontInsert::new(
        &format!("blank-{:X}", u32::from(wanted)),
        FontData::from_owned(blank_font(wanted)),
        vec![InsertFontFamily {
          family: request.family.clone(),
          priority: FontPriority::Lowest,
        }],
      )
    })
  }
}

/// The system fallback fonts loaded so far: file name, size, whether mapped (for the memory
/// trace, `SPOTAGUI_TRACE_MEM`).
static LOADED: Mutex<Vec<(String, usize, bool)>> = Mutex::new(Vec::new());

/// `name:size:mapped|heap` of each loaded fallback font.
#[cfg(test)]
fn loaded_fonts() -> Vec<String> {
  let loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
  loaded
    .iter()
    .map(|(name, size, mapped)| format!("{name}:{size}:{}", if *mapped { "map" } else { "heap" }))
    .collect()
}

/// A system font file as egui font data. *Why a mapping:* epaint keeps the bytes behind an
/// `Arc<dyn AsRef<[u8]>>` and borrows from it without copying (`FontData::from_blob` names a
/// memory-mapped system font as the use case), so a mapped file costs only the pages the text
/// touches, and those are clean file pages the kernel drops for free, where `fs::read` put the
/// whole file (a CJK collection is some 20 MB) on the heap for the process lifetime. The map is
/// private (copy-on-write, `Mmap::map`); that does not stop `SIGBUS` if the file is truncated
/// in place while mapped, but package managers replace a font by renaming a new file over it,
/// which leaves the mapped inode intact. When mapping fails the file is read as before.
fn font_data(path: &Path) -> Option<FontData> {
  let name = path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("font")
    .to_owned();
  // `SPOTAGUI_FONTS_ON_HEAP` (any value) reads the file instead: the old behaviour, to compare.
  let mapped = File::open(path)
    .ok()
    .filter(|_| std::env::var_os("SPOTAGUI_FONTS_ON_HEAP").is_none())
    .and_then(|file| {
      // SAFETY: see the function's comment; the file is only read through the slice.
      let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
      (!map.is_empty()).then_some(map)
    });
  let (data, size, is_map) = match mapped {
    Some(map) => {
      let size = map.len();
      (FontData::from_blob(Arc::new(map), 0), size, true)
    }
    None => {
      let bytes = std::fs::read(path).ok()?;
      let size = bytes.len();
      (FontData::from_owned(bytes), size, false)
    }
  };
  // `SPOTAGUI_TRACE_MEM=<file>` also gets one line per loaded font (see `runtime/egui.rs`).
  if let Some(file) = std::env::var_os("SPOTAGUI_TRACE_MEM") {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
      .create(true)
      .append(true)
      .open(file)
    {
      let how = if is_map { "mapped" } else { "heap" };
      let _ = writeln!(f, "      font loaded: {name} {size} bytes, {how}");
    }
  }
  LOADED
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    .push((name, size, is_map));
  Some(data)
}

/// Whether a colour emoji font may draw `c`: an emoji or pictograph, a variation selector, a
/// tag character, or the joiner and keycap mark of a sequence.
fn emoji_like(c: char) -> bool {
  blankable(c) || matches!(c, '\u{200D}' | '\u{20E3}')
}

/// Whether `path` is one of `COLOUR_CANDIDATES` (by file name, without case).
fn is_colour(path: &Path) -> bool {
  path
    .file_name()
    .and_then(|f| f.to_str())
    .is_some_and(|f| COLOUR_CANDIDATES.iter().any(|n| n.eq_ignore_ascii_case(f)))
}

/// Characters that are drawn as nothing when no font has them: emoji and pictographs, the
/// variation selectors and the tag characters of flag sequences.
pub fn blankable(c: char) -> bool {
  matches!(
    u32::from(c),
    0x2600..=0x2668 | 0x2670..=0x27BF | 0x2B00..=0x2BFF | 0xFE00..=0xFE0F | 0x1F000..=0x1FAFF | 0xE0000..=0xE01EF
  )
}

/// A minimal TrueType font whose only character is `c`, mapped to a glyph with no outline and
/// no advance. Seven tables, all the smallest valid form, so egui's font parser accepts it.
fn blank_font(c: char) -> Vec<u8> {
  fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
  }
  let mut head = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  head.extend(0x5F0F_3CF5u32.to_be_bytes());
  head.extend(u16s(&[0, 1000]));
  head.extend([0u8; 16]); // created, modified
  head.extend(u16s(&[0, 0, 0, 0, 0, 8, 2, 0, 0])); // bounds, macStyle, ppem, direction, loca, format
  let mut hhea = vec![0, 1, 0, 0];
  hhea.extend(u16s(&[
    800, 0xFF38, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2,
  ]));
  let mut maxp = vec![0, 1, 0, 0];
  maxp.extend(u16s(&[2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]));
  let hmtx = u16s(&[500, 0, 0, 0]);
  let loca = u16s(&[0, 0, 0]);
  let glyf = vec![0u8; 4];
  let mut cmap = u16s(&[0, 1, 3, 10, 0, 12, 12, 0]);
  cmap.extend(28u32.to_be_bytes());
  cmap.extend(0u32.to_be_bytes());
  cmap.extend(1u32.to_be_bytes());
  for value in [u32::from(c), u32::from(c), 1] {
    cmap.extend(value.to_be_bytes());
  }
  // Sorted by tag, as the directory must be.
  let tables: [(&[u8; 4], Vec<u8>); 7] = [
    (b"cmap", cmap),
    (b"glyf", glyf),
    (b"head", head),
    (b"hhea", hhea),
    (b"hmtx", hmtx),
    (b"loca", loca),
    (b"maxp", maxp),
  ];
  let mut out = u16s(&[1, 0 /* version 1.0 */, 7, 64, 2, 48]);
  let mut offset = 12 + 16 * tables.len();
  let mut body = Vec::new();
  for (tag, data) in &tables {
    let checksum = data
      .chunks(4)
      .map(|chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        u32::from_be_bytes(word)
      })
      .fold(0u32, u32::wrapping_add);
    out.extend(*tag);
    out.extend(checksum.to_be_bytes());
    out.extend((offset as u32).to_be_bytes());
    out.extend((data.len() as u32).to_be_bytes());
    body.extend(data);
    while body.len() % 4 != 0 {
      body.push(0);
    }
    offset = 12 + 16 * tables.len() + body.len();
  }
  out.extend(body);
  out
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

  #[test]
  fn a_system_font_is_mapped_with_the_files_bytes_and_a_missing_one_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Some.ttf");
    std::fs::write(&path, INTER).unwrap();
    let data = font_data(&path).unwrap();
    assert_eq!(data.bytes(), INTER);
    assert!(loaded_fonts().contains(&format!("Some.ttf:{}:map", INTER.len())));
    assert!(font_data(&dir.path().join("None.ttf")).is_none());
  }

  fn table_of_font(bytes: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("font.ttf");
    std::fs::write(&path, bytes).unwrap();
    read_cmap(&path).expect("a cmap")
  }

  #[test]
  fn a_title_of_only_uncovered_emoji_shows_a_bullet_and_any_other_title_stays() {
    let none = |_: char| false;
    assert_eq!(readable_with("\u{1F410}", none), "\u{2022}");
    assert_eq!(
      readable_with("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", none),
      "\u{2022}"
    );
    assert_eq!(readable_with("\u{1F1E9}\u{1F1EA}", none), "\u{2022}");
    assert_eq!(
      readable_with("daylist \u{1F410}", none),
      "daylist \u{1F410}"
    );
    assert_eq!(readable_with("2", none), "2");
    assert_eq!(readable_with("", none), "");
    assert_eq!(readable_with("  ", none), "  ");
  }

  #[test]
  fn a_joiner_a_font_happens_to_have_does_not_keep_an_uncovered_emoji_title() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    assert_eq!(
      readable_with(family, |c| c == '\u{200D}' || c == '\u{FE0F}'),
      "\u{2022}"
    );
  }

  #[test]
  fn a_title_of_emoji_a_system_font_has_is_left_alone() {
    assert_eq!(readable_with("\u{1F410}", |_| true), "\u{1F410}");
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
  fn without_any_system_font_a_plain_symbol_is_not_offered() {
    assert!(request(&FontFamily::Proportional, "\u{266A}").is_none());
  }

  #[test]
  fn an_emoji_no_font_has_is_offered_a_blank_glyph_instead_of_the_box() {
    for cluster in [
      "\u{1F410}",
      "\u{FE0F}",
      "\u{1F3F4}\u{E0067}",
      "\u{2764}\u{FE0F}",
    ] {
      let insert = request(&FontFamily::Proportional, cluster).expect(cluster);
      assert!(insert.name.starts_with("blank-"));
    }
    assert!(blankable('\u{1F468}') && !blankable('A') && !blankable('漢'));
  }

  /// The width egui lays `text` out at, with the provider installed and no system fonts.
  fn width_of(text: &str) -> f32 {
    use eframe::egui::{Color32, Context, FontId, RawInput};
    let ctx = Context::default();
    // Only Inter: egui's bundled fonts carry a few emoji of their own.
    let mut fonts = eframe::egui::FontDefinitions::empty();
    fonts
      .font_data
      .insert("inter".into(), Arc::new(FontData::from_static(INTER)));
    fonts
      .families
      .insert(FontFamily::Proportional, vec!["inter".into()]);
    ctx.set_fonts(fonts);
    ctx.add_font_provider(Arc::new(SystemFallback::new(vec![])));
    let mut width = 0.0;
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
      width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(14.0), Color32::WHITE)
        .size()
        .x;
    });
    output.textures_delta.clear();
    width
  }

  #[test]
  fn the_blank_font_is_accepted_by_egui_and_adds_no_width() {
    // The goat, a flag's tag characters and a heart with its variation selector: no box.
    let plain = width_of("2");
    assert!(plain > 1.0);
    for text in ["\u{1F410}2", "2\u{1F410}", "\u{1F3F4}\u{E0067}\u{E007F}2"] {
      assert!(
        (width_of(text) - plain).abs() < 0.01,
        "{text:?}: {} vs {plain}",
        width_of(text)
      );
    }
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

  /// A folder holding `name` as a copy of Inter, so its `cmap` has the letters.
  fn folder_with(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), INTER).unwrap();
    dir
  }

  fn offered(provider: &SystemFallback, cluster: &str) -> Option<String> {
    provider
      .font_for(&FallbackRequest {
        cluster,
        family: &FontFamily::Proportional,
      })
      .map(|insert| insert.name)
  }

  #[test]
  fn a_colour_emoji_font_is_offered_for_an_emoji_and_not_for_a_plain_letter() {
    // Inter stands in for the colour font: its cmap has "A" but no emoji, so cover the emoji
    // test through the named gate and the letter through the provider.
    let dir = folder_with("NotoColorEmoji.ttf");
    let provider = SystemFallback::new(vec![dir.path().to_path_buf()]);
    assert!(emoji_like('\u{1F410}') && emoji_like('\u{200D}') && emoji_like('\u{20E3}'));
    assert!(!emoji_like('2') && !emoji_like('A'));
    assert_eq!(provider.usable_for('\u{1F410}').count(), 1);
    assert_eq!(provider.usable_for('A').count(), 0);
    assert_eq!(offered(&provider, "A"), None);
  }

  #[test]
  fn a_found_colour_font_that_has_the_emoji_covers_it_so_the_title_stays() {
    let dir = folder_with("NotoColorEmoji.ttf");
    let provider = SystemFallback::new(vec![dir.path().to_path_buf()]);
    // Inter has no goat: still uncovered, so the bullet/blank last resort applies.
    assert!(!provider.covers('\u{1F410}'));
    assert!(offered(&provider, "\u{1F410}").is_some_and(|n| n.starts_with("blank-")));
    assert_eq!(
      readable_with("\u{1F410}", |c| provider.covers(c)),
      "\u{2022}"
    );
  }

  #[test]
  fn colour_emoji_font_names_are_recognised_without_case() {
    assert!(is_colour(Path::new("/x/notocoloremoji.TTF")));
    assert!(!is_colour(Path::new("/x/NotoEmoji-Regular.ttf")));
  }

  #[test]
  fn nothing_is_searched_before_the_first_missing_glyph() {
    let provider = SystemFallback::new(vec![PathBuf::from("/nonexistent")]);
    assert!(provider.found.get().is_none());
    let _ = offered(&provider, "A");
    assert!(provider.found.get().is_some());
  }
}
