//! The synthetic cover of a playlist that has no picture of its own: the covers of its first
//! four tracks in a 2x2 square, as Spotify makes it. The cover key is `mosaic:` plus the four
//! cover URLs, so the key itself says what to compose, it changes when a cover does, and nothing
//! has to be registered anywhere. [`Fetcher`](super::covers::Fetcher) resolves such a key like a
//! download: it fetches the four covers through the normal cover path, composes them and stores
//! the result on disk under the key; from then on it is an ordinary cover (textures, palette,
//! backdrop). [`Mosaics`] remembers which four covers a playlist got, so a restart shows the
//! mosaic without the playlist's tracks.

use super::pages::{PageKey, Pages};
use image::{imageops, DynamicImage, ImageEncoder, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The edge of one quadrant in pixels; the mosaic is twice this.
pub const TILE: u32 = 320;
const PREFIX: &str = "mosaic:";
const JPEG_QUALITY: u8 = 88;
/// At most this many playlists are remembered; the one least recently set goes first.
pub const KEEP: usize = 500;

/// The cover key of the mosaic of these four covers (top left, top right, bottom left, bottom
/// right).
pub fn key(urls: &[String; 4]) -> String {
  format!("{PREFIX}{}", urls.join("|"))
}

/// The four cover URLs a mosaic key names, or `None` when `key` is no mosaic key.
pub fn sources(key: &str) -> Option<[String; 4]> {
  let parts: Vec<&str> = key.strip_prefix(PREFIX)?.split('|').collect();
  let parts: [&str; 4] = parts.try_into().ok()?;
  parts
    .iter()
    .all(|url| !url.is_empty())
    .then(|| parts.map(str::to_owned))
}

/// What the first tracks' covers make: the first four distinct ones as they come, or fewer
/// than four: the first alone over the whole square (the same URL four times). `complete` says
/// no more tracks will come; while it is false, fewer than four covers make nothing yet. `None`
/// for no cover at all.
pub fn pick<'a>(covers: impl Iterator<Item = &'a str>, complete: bool) -> Option<[String; 4]> {
  let mut found: Vec<&str> = Vec::new();
  for url in covers.filter(|url| !url.is_empty()) {
    if !found.contains(&url) {
      found.push(url);
      if found.len() == 4 {
        return Some([found[0], found[1], found[2], found[3]].map(str::to_owned));
      }
    }
  }
  let first = found.first().filter(|_| complete)?;
  Some([(); 4].map(|()| (*first).to_owned()))
}

/// What a lookup that saw only the first tracks of a longer playlist makes when `pick` waits for
/// more: two or three distinct covers alternate over the square, so a card is not left empty.
/// `None` for fewer than two (one cover alone may be the first of many).
pub fn pick_partial<'a>(covers: impl Iterator<Item = &'a str>) -> Option<[String; 4]> {
  let mut found: Vec<&str> = Vec::new();
  for url in covers.filter(|url| !url.is_empty()) {
    if !found.contains(&url) {
      found.push(url);
    }
  }
  (found.len() >= 2).then(|| [0, 1, 2, 3].map(|at| found[at % found.len()].to_owned()))
}

/// The square picture of the four sources' bytes (in the key's order), as JPEG. Four equal
/// sources make one picture over the whole square instead of four copies.
pub fn compose(tiles: &[&[u8]; 4]) -> Result<Vec<u8>, String> {
  let decode = |bytes: &[u8]| image::load_from_memory(bytes).map_err(|e| e.to_string());
  let mut out = RgbImage::new(TILE * 2, TILE * 2);
  if tiles.iter().all(|bytes| *bytes == tiles[0]) {
    imageops::replace(&mut out, &fill(&decode(tiles[0])?, TILE * 2), 0, 0);
  } else {
    for (n, bytes) in tiles.iter().enumerate() {
      let tile = fill(&decode(bytes)?, TILE);
      let (x, y) = (
        (n as i64 % 2) * i64::from(TILE),
        (n as i64 / 2) * i64::from(TILE),
      );
      imageops::replace(&mut out, &tile, x, y);
    }
  }
  let mut bytes = Vec::new();
  image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
    .write_image(
      out.as_raw(),
      out.width(),
      out.height(),
      image::ExtendedColorType::Rgb8,
    )
    .map_err(|e| e.to_string())?;
  Ok(bytes)
}

/// A square of `edge`, the picture scaled to cover it and cut in the middle.
fn fill(image: &DynamicImage, edge: u32) -> RgbImage {
  image
    .resize_to_fill(edge, edge, imageops::FilterType::Triangle)
    .to_rgb8()
}

/// Whether a playlist's own picture is one the window can show. A URL the cover cache would
/// refuse (a host outside Spotify's image domains) counts as none, so the mosaic shows instead of
/// an empty tile.
pub fn has_picture(own: Option<&str>) -> bool {
  own.is_some_and(|own| {
    !own.is_empty() && (own.starts_with(PREFIX) || super::covers::fetchable(own))
  })
}

#[derive(Serialize, Deserialize)]
struct Remembered {
  uri: String,
  covers: [String; 4],
}

/// Which four covers each opened playlist without a picture of its own got, in the order they
/// were set (the oldest first), saved as the `mosaics` page.
#[derive(Default)]
pub struct Mosaics {
  entries: Vec<Remembered>,
  by_uri: HashMap<String, usize>,
}

impl Mosaics {
  /// What the last session saved; a missing or damaged file gives an empty map.
  pub fn load(pages: &Pages) -> Mosaics {
    let saved: Vec<Remembered> = pages.load(&PageKey::Mosaics).unwrap_or_default();
    let mut mosaics = Mosaics::default();
    for entry in saved.into_iter().take(KEEP) {
      mosaics.set(entry.uri, entry.covers);
    }
    mosaics
  }

  pub fn save(&self, pages: &Pages) {
    pages.store(&PageKey::Mosaics, &self.entries);
  }

  /// The cover key of the playlist's mosaic.
  pub fn cover_of(&self, uri: &str) -> Option<String> {
    self.by_uri.get(uri).map(|n| key(&self.entries[*n].covers))
  }

  /// The picture to show for a playlist: its own when it has one, else its mosaic.
  pub fn dress(&self, uri: &str, own: Option<&str>) -> Option<String> {
    match own {
      Some(own) if has_picture(Some(own)) => Some(own.to_owned()),
      _ => self.cover_of(uri),
    }
  }

  /// Remembers the covers of a playlist; true when that changed something.
  pub fn set(&mut self, uri: String, covers: [String; 4]) -> bool {
    if let Some(n) = self.by_uri.get(&uri) {
      if self.entries[*n].covers == covers {
        return false;
      }
    }
    self.entries.retain(|entry| entry.uri != uri);
    self.entries.push(Remembered { uri, covers });
    if self.entries.len() > KEEP {
      self.entries.remove(0);
    }
    self.by_uri = self
      .entries
      .iter()
      .enumerate()
      .map(|(n, entry)| (entry.uri.clone(), n))
      .collect();
    true
  }

  /// The playlist has a picture of its own after all: forget its mosaic.
  pub fn forget(&mut self, uri: &str) -> bool {
    let had = self.by_uri.contains_key(uri);
    if had {
      self.entries.retain(|entry| entry.uri != uri);
      self.by_uri = self
        .entries
        .iter()
        .enumerate()
        .map(|(n, entry)| (entry.uri.clone(), n))
        .collect();
    }
    had
  }

  #[cfg(test)]
  pub fn len(&self) -> usize {
    self.entries.len()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::Duration;

  /// A solid colour as PNG bytes, in a non-square shape to prove the centre crop.
  pub fn solid(rgb: [u8; 3], w: u32, h: u32) -> Vec<u8> {
    let mut png = Vec::new();
    let img = RgbImage::from_pixel(w, h, image::Rgb(rgb));
    DynamicImage::ImageRgb8(img)
      .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
      .unwrap();
    png
  }

  fn four(names: [&str; 4]) -> [String; 4] {
    names.map(|n| format!("https://i.scdn.co/image/{n}"))
  }

  #[test]
  fn the_key_names_its_four_covers_and_changes_when_one_does() {
    let covers = four(["a", "b", "c", "d"]);
    let k = key(&covers);
    assert_eq!(sources(&k), Some(covers.clone()));
    assert_eq!(key(&covers), k, "stable for the same covers");
    assert_ne!(key(&four(["a", "b", "c", "e"])), k);
    assert_eq!(sources("https://i.scdn.co/image/a"), None);
    assert_eq!(sources("mosaic:a|b|c"), None);
    assert_eq!(sources("mosaic:a||c|d"), None);
  }

  #[test]
  fn the_first_four_distinct_covers_in_order_make_the_square() {
    let got = pick(["a", "a", "", "b", "a", "c", "d", "e"].into_iter(), false);
    assert_eq!(got, Some(["a", "b", "c", "d"].map(str::to_owned)));
  }

  #[test]
  fn fewer_than_four_distinct_covers_make_the_first_alone_once_the_list_is_complete() {
    let some = ["a", "b", "a"];
    assert_eq!(
      pick(some.into_iter(), false),
      None,
      "more tracks may follow"
    );
    assert_eq!(
      pick(some.into_iter(), true),
      Some(["a", "a", "a", "a"].map(str::to_owned))
    );
    assert_eq!(pick(["", ""].into_iter(), true), None);
    assert_eq!(pick(std::iter::empty(), true), None);
  }

  #[test]
  fn a_partial_lookup_alternates_two_or_three_covers_and_waits_with_one() {
    assert_eq!(
      pick_partial(["a", "b", "a"].into_iter()),
      Some(["a", "b", "a", "b"].map(str::to_owned))
    );
    assert_eq!(
      pick_partial(["a", "b", "", "c"].into_iter()),
      Some(["a", "b", "c", "a"].map(str::to_owned))
    );
    assert_eq!(pick_partial(["a", "a"].into_iter()), None);
    assert_eq!(pick_partial(std::iter::empty()), None);
  }

  #[test]
  fn composing_four_covers_gives_a_square_with_each_in_its_quadrant() {
    let red = solid([250, 0, 0], 300, 200);
    let green = solid([0, 250, 0], 100, 400);
    let blue = solid([0, 0, 250], 640, 640);
    let white = solid([250, 250, 250], 50, 50);
    let bytes = compose(&[&red, &green, &blue, &white]).unwrap();
    let out = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!((out.width(), out.height()), (640, 640));
    let near = |x: u32, y: u32, want: [u8; 3]| {
      let px = out.get_pixel(x, y).0;
      assert!(
        px.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12),
        "({x},{y}) is {px:?}, wanted {want:?}"
      );
    };
    near(100, 100, [250, 0, 0]);
    near(500, 100, [0, 250, 0]);
    near(100, 500, [0, 0, 250]);
    near(500, 500, [250, 250, 250]);
  }

  #[test]
  fn one_cover_alone_fills_the_whole_square() {
    let red = solid([250, 0, 0], 300, 200);
    let out = image::load_from_memory(&compose(&[&red, &red, &red, &red]).unwrap())
      .unwrap()
      .to_rgb8();
    assert_eq!((out.width(), out.height()), (640, 640));
    for (x, y) in [(5, 5), (635, 5), (320, 320), (600, 600)] {
      assert!(out.get_pixel(x, y).0[0] > 230);
    }
  }

  #[test]
  fn a_source_that_is_no_image_fails_the_composition() {
    let red = solid([250, 0, 0], 10, 10);
    assert!(compose(&[&red, &red, b"not an image", &red]).is_err());
  }

  fn pages(dir: &std::path::Path) -> Pages {
    Pages::open(dir.to_path_buf(), 1 << 20, Duration::from_millis(1))
  }

  #[test]
  fn the_remembered_covers_survive_a_restart_and_stay_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let covers = four(["a", "b", "c", "d"]);
    {
      let pages = pages(dir.path());
      let mut mosaics = Mosaics::default();
      assert!(mosaics.set("spotify:playlist:p".into(), covers.clone()));
      assert!(
        !mosaics.set("spotify:playlist:p".into(), covers.clone()),
        "no change"
      );
      for n in 0..KEEP + 20 {
        mosaics.set(format!("spotify:playlist:{n}"), covers.clone());
      }
      assert_eq!(mosaics.len(), KEEP);
      assert_eq!(
        mosaics.cover_of("spotify:playlist:p"),
        None,
        "the oldest went"
      );
      mosaics.save(&pages);
      pages.flush();
    }
    let again = Mosaics::load(&pages(dir.path()));
    assert_eq!(again.len(), KEEP);
    let last = format!("spotify:playlist:{}", KEEP + 19);
    assert_eq!(again.cover_of(&last), Some(key(&covers)));
  }

  #[test]
  fn a_damaged_map_file_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let pages = pages(dir.path());
    pages.store(&PageKey::Mosaics, &"not a list");
    pages.flush();
    assert_eq!(Mosaics::load(&pages).len(), 0);
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(Mosaics::load(&self::pages(empty.path())).len(), 0);
  }

  #[test]
  fn a_playlist_with_a_picture_of_its_own_never_shows_a_mosaic() {
    let mut mosaics = Mosaics::default();
    mosaics.set("u".into(), four(["a", "b", "c", "d"]));
    let own = "https://i.scdn.co/image/own";
    assert_eq!(mosaics.dress("u", Some(own)), Some(own.into()));
    // A picture on a host the cover cache refuses is as blank as none.
    assert_eq!(
      mosaics.dress("u", Some("https://elsewhere.example/a.jpg")),
      mosaics.cover_of("u")
    );
    assert_eq!(
      mosaics.dress("u", None),
      Some(key(&four(["a", "b", "c", "d"])))
    );
    assert_eq!(mosaics.dress("u", Some("")), mosaics.cover_of("u"));
    assert_eq!(mosaics.dress("other", None), None);
  }

  #[test]
  fn a_playlist_that_got_a_picture_of_its_own_is_forgotten() {
    let mut mosaics = Mosaics::default();
    mosaics.set("u".into(), four(["a", "b", "c", "d"]));
    assert!(mosaics.forget("u"));
    assert!(!mosaics.forget("u"));
    assert_eq!(mosaics.cover_of("u"), None);
  }
}
