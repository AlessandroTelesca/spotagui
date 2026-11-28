//! Saving a picture the big image view shows: the largest size Spotify's image host offers for
//! a cover URL, a file name made from the picture's name, and a write that never overwrites a
//! file that is already there.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The longest name stem kept (a file name has 255 bytes; room is left for the suffix).
const STEM_MAX: usize = 80;

/// Spotify's album covers come in `…b273` (640), `…1e02` (300) and `…4851` (64) forms of one
/// hash; `…82c1` is the same picture at the size it was uploaded. Any other URL is returned as
/// it is: the caller falls back to the URL it was given when this one cannot be fetched.
pub fn largest_url(url: &str) -> String {
  const FORMS: [&str; 3] = ["b273", "1e02", "4851"];
  let Some(rest) = url.strip_prefix("https://i.scdn.co/image/ab67616d0000") else {
    return url.to_owned();
  };
  match FORMS.iter().find(|form| rest.starts_with(**form)) {
    Some(form) => format!(
      "https://i.scdn.co/image/ab67616d000082c1{}",
      &rest[form.len()..]
    ),
    None => url.to_owned(),
  }
}

/// A file name stem from a picture's name: no path separators or characters a file system
/// refuses, no leading dots or spaces, at most [`STEM_MAX`] characters; "cover" for nothing left.
pub fn file_stem(name: &str) -> String {
  let cleaned: String = name
    .chars()
    .map(|c| {
      if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
        ' '
      } else {
        c
      }
    })
    .collect();
  let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
  let stem: String = words
    .trim_matches(|c| c == '.' || c == ' ')
    .chars()
    .take(STEM_MAX)
    .collect();
  let stem = stem.trim_end_matches(['.', ' ']).to_owned();
  if stem.is_empty() {
    "cover".to_owned()
  } else {
    stem
  }
}

/// The extension of a picture, from its first bytes: JPEG unless it says PNG, WebP or GIF.
pub fn extension_of(bytes: &[u8]) -> &'static str {
  if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
    "png"
  } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
    "webp"
  } else if bytes.starts_with(b"GIF8") {
    "gif"
  } else {
    "jpg"
  }
}

/// Writes `bytes` to `dir/<stem>.<ext>`, or to `<stem>-1.<ext>`, `-2` and so on when that exists.
/// A file is created only where none exists (an exclusive create, so two saves at once cannot
/// pick the same name); nothing is ever overwritten. Returns the path written.
pub fn save_unique(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
  std::fs::create_dir_all(dir)?;
  let (stem, ext) = (file_stem(name), extension_of(bytes));
  for n in 0u32..10_000 {
    let file = if n == 0 {
      format!("{stem}.{ext}")
    } else {
      format!("{stem}-{n}.{ext}")
    };
    let path = dir.join(file);
    match OpenOptions::new().write(true).create_new(true).open(&path) {
      Ok(mut out) => {
        out.write_all(bytes)?;
        return Ok(path);
      }
      Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
      Err(e) => return Err(e),
    }
  }
  Err(std::io::Error::new(
    std::io::ErrorKind::AlreadyExists,
    "too many files of that name",
  ))
}

#[cfg(test)]
mod tests {
  use super::*;

  const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0];

  #[test]
  fn an_album_cover_url_asks_for_the_original_size_and_others_stay() {
    assert_eq!(
      largest_url("https://i.scdn.co/image/ab67616d0000b27329011f20"),
      "https://i.scdn.co/image/ab67616d000082c129011f20"
    );
    assert_eq!(
      largest_url("https://i.scdn.co/image/ab67616d00001e02aa"),
      "https://i.scdn.co/image/ab67616d000082c1aa"
    );
    for same in [
      "https://i.scdn.co/image/ab67706c0000da84abc",
      "https://example.com/image/ab67616d0000b273abc",
      "mosaic:a|b|c|d",
    ] {
      assert_eq!(largest_url(same), same);
    }
  }

  #[test]
  fn a_name_becomes_a_safe_file_stem() {
    assert_eq!(file_stem("Late Shift"), "Late Shift");
    assert_eq!(file_stem("AC/DC: Back <in> Black?"), "AC DC Back in Black");
    assert_eq!(file_stem("  ..hidden.. "), "hidden");
    assert_eq!(file_stem(""), "cover");
    assert_eq!(file_stem("///"), "cover");
    assert_eq!(file_stem(&"x".repeat(300)).chars().count(), STEM_MAX);
    assert_eq!(file_stem("Rainy Arcade ☔"), "Rainy Arcade ☔");
  }

  #[test]
  fn the_extension_follows_the_pictures_bytes() {
    assert_eq!(extension_of(JPEG), "jpg");
    assert_eq!(extension_of(&[0x89, b'P', b'N', b'G', 0, 0]), "png");
    assert_eq!(extension_of(b"RIFF\0\0\0\0WEBPVP8 "), "webp");
    assert_eq!(extension_of(b"nothing known"), "jpg");
  }

  #[test]
  fn a_save_never_overwrites_and_numbers_the_name_instead() {
    let dir = tempfile::tempdir().unwrap();
    let first = save_unique(dir.path(), "Night", JPEG).unwrap();
    let second = save_unique(dir.path(), "Night", &[0xFF, 0xD8, 0xFF, 1]).unwrap();
    let third = save_unique(dir.path(), "Night", &[0xFF, 0xD8, 0xFF, 2]).unwrap();
    assert_eq!(first.file_name().unwrap(), "Night.jpg");
    assert_eq!(second.file_name().unwrap(), "Night-1.jpg");
    assert_eq!(third.file_name().unwrap(), "Night-2.jpg");
    assert_eq!(
      std::fs::read(&first).unwrap(),
      JPEG,
      "the first is untouched"
    );
    assert_eq!(std::fs::read(&third).unwrap(), [0xFF, 0xD8, 0xFF, 2]);
    // Another kind of picture has its own extension, so its own free name.
    let png = save_unique(dir.path(), "Night", &[0x89, b'P', b'N', b'G']).unwrap();
    assert_eq!(png.file_name().unwrap(), "Night.png");
  }

  #[test]
  fn a_save_makes_the_folder_and_fails_cleanly_where_it_cannot() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("a/b");
    assert!(save_unique(&nested, "x", JPEG).unwrap().is_file());
    // A file in the way of the folder.
    let blocked = dir.path().join("a/b/x.jpg");
    assert!(save_unique(&blocked, "y", JPEG).is_err());
  }
}
