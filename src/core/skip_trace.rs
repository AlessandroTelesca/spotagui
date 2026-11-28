//! `SPOTAGUI_TRACE_SKIP=<file>`: while it is set, one line is appended to the file for every
//! next, previous or advance the engine issues and for every track change Soloist reports, so a
//! "one extra song was skipped" can be read off: one click should show one `app` line, one `soloist
//! sends` line and one `soloist reports` line. A line is `<unix ms> <origin> [<last 4 characters
//! of the uri>]`; no names, no ids beyond those four characters.
//!
//! The variable is read once. Nothing here can fail a caller: a file that cannot be written is
//! skipped.

use std::io::Write;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The environment variable that switches the trace on.
pub const ENV: &str = "SPOTAGUI_TRACE_SKIP";

fn target() -> Option<&'static std::path::PathBuf> {
  static TARGET: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
  TARGET
    .get_or_init(|| std::env::var_os(ENV).map(std::path::PathBuf::from))
    .as_ref()
}

/// The last four characters of a uri (what the trace may show of it).
fn tail(uri: &str) -> &str {
  let start = uri
    .char_indices()
    .rev()
    .nth(3)
    .map_or(0, |(index, _)| index);
  &uri[start..]
}

/// One trace line for `origin` (and the item, when there is one), without the timestamp.
fn line(origin: &str, uri: Option<&str>) -> String {
  match uri {
    Some(uri) => format!("{origin} ...{}", tail(uri)),
    None => origin.to_string(),
  }
}

/// Writes a line when the trace is on; costs one cached lookup otherwise.
pub fn note(origin: &str, uri: Option<&str>) {
  let Some(path) = target() else {
    return;
  };
  let ms = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map_or(0, |d| d.as_millis());
  if let Ok(mut file) = std::fs::OpenOptions::new()
    .create(true)
    .append(true)
    .open(path)
  {
    let _ = writeln!(file, "{ms} {}", line(origin, uri));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_uri_shows_only_its_last_four_characters() {
    assert_eq!(tail("spotify:track:abcdefgh"), "efgh");
    assert_eq!(tail("ab"), "ab");
    assert_eq!(tail(""), "");
  }

  #[test]
  fn a_line_names_the_origin_and_at_most_the_uri_tail() {
    assert_eq!(line("app next", None), "app next");
    assert_eq!(
      line("soloist reports", Some("spotify:track:0123456789")),
      "soloist reports ...6789"
    );
    assert!(!line("x", Some("spotify:track:0123456789")).contains("spotify"));
  }
}
