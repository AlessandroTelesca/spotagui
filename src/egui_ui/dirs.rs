//! Where spotagui keeps its own files (decision D25): settings in `<config home>/spotagui`,
//! caches in `<cache home>/spotagui`, as siblings of spotatui's folders. The base comes from
//! `core::paths`, so an XDG override or a relocated home is respected, and nothing here ever
//! writes into spotatui's own folders.

use crate::core::paths;
use std::path::{Path, PathBuf};

const APP_DIR: &str = "spotagui";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
  pub config: PathBuf,
  pub cache: PathBuf,
}

impl Dirs {
  /// The two folders, or `None` when there is no home to put them in.
  pub fn resolve() -> Option<Dirs> {
    Some(Dirs {
      config: sibling(&paths::app_config_dir()?)?,
      cache: sibling(&paths::app_cache_dir()?)?,
    })
  }

  /// Creates both folders with private permissions.
  pub fn create(&self) -> anyhow::Result<()> {
    paths::ensure_private_dir(&self.config)?;
    paths::ensure_private_dir(&self.cache)
  }
}

/// Where a saved picture goes: `$XDG_DOWNLOAD_DIR` when it is an absolute path, else the user's
/// download folder from `user-dirs.dirs`, else `~/Downloads`. `None` without a home.
pub fn downloads_dir() -> Option<PathBuf> {
  downloads_dir_from(
    std::env::var_os("XDG_DOWNLOAD_DIR").map(PathBuf::from),
    dirs::download_dir(),
    dirs::home_dir(),
  )
}

/// The choice behind [`downloads_dir`], over its inputs so a test needs no environment.
fn downloads_dir_from(
  env: Option<PathBuf>,
  user_dirs: Option<PathBuf>,
  home: Option<PathBuf>,
) -> Option<PathBuf> {
  env
    .filter(|dir| dir.is_absolute())
    .or(user_dirs)
    .or_else(|| home.map(|home| home.join("Downloads")))
}

/// `<base>/spotatui` becomes `<base>/spotagui`.
fn sibling(spotatui_dir: &Path) -> Option<PathBuf> {
  Some(spotatui_dir.parent()?.join(APP_DIR))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_downloads_folder_is_the_override_then_the_users_own_then_home_downloads() {
    let some = |p: &str| Some(PathBuf::from(p));
    assert_eq!(
      downloads_dir_from(some("/data/dl"), some("/home/u/Dl"), some("/home/u")),
      some("/data/dl")
    );
    // A relative override is no folder to trust.
    assert_eq!(
      downloads_dir_from(some("dl"), some("/home/u/Dl"), some("/home/u")),
      some("/home/u/Dl")
    );
    assert_eq!(
      downloads_dir_from(None, None, some("/home/u")),
      some("/home/u/Downloads")
    );
    assert_eq!(downloads_dir_from(None, None, None), None);
  }

  #[test]
  fn spotagui_folders_sit_next_to_spotatuis_never_inside_them() {
    assert_eq!(
      sibling(Path::new("/home/u/.config/spotatui")),
      Some(PathBuf::from("/home/u/.config/spotagui"))
    );
  }

  #[test]
  fn resolved_folders_differ_from_spotatuis_and_can_be_created() {
    let dirs = Dirs::resolve().expect("tests resolve under a private root");
    assert_ne!(Some(dirs.config.clone()), paths::app_config_dir());
    assert_ne!(Some(dirs.cache.clone()), paths::app_cache_dir());
    dirs.create().unwrap();
    assert!(dirs.config.is_dir() && dirs.cache.is_dir());
  }
}
