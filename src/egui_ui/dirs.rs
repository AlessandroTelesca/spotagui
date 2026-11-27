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

/// `<base>/spotatui` becomes `<base>/spotagui`.
fn sibling(spotatui_dir: &Path) -> Option<PathBuf> {
  Some(spotatui_dir.parent()?.join(APP_DIR))
}

#[cfg(test)]
mod tests {
  use super::*;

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
