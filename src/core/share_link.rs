//! Share links: the `https://open.spotify.com/<type>/<id>` address of a Spotify uri.

/// The uri kinds that have an open.spotify.com page.
const KINDS: [&str; 7] = [
  "track", "album", "artist", "playlist", "show", "episode", "user",
];

/// `https://open.spotify.com/<type>/<id>` for a `spotify:<type>:<id>` uri (or the same with a
/// `spotify:user:<name>:playlist:<id>` legacy form); `None` for local files, other sources and
/// anything that is not a Spotify uri. A bare `https://open.spotify.com/...` link passes through
/// with its query string removed.
pub fn share_link(uri: &str) -> Option<String> {
  let uri = uri.trim();
  if let Some(rest) = uri
    .strip_prefix("https://open.spotify.com/")
    .or_else(|| uri.strip_prefix("http://open.spotify.com/"))
  {
    let path = rest.split(['?', '#']).next().unwrap_or("");
    return (!path.is_empty()).then(|| format!("https://open.spotify.com/{path}"));
  }
  let parts: Vec<&str> = uri.strip_prefix("spotify:")?.split(':').collect();
  let (kind, id) = match parts.as_slice() {
    // spotify:user:<name>:playlist:<id> (legacy playlist uri)
    ["user", _, "playlist", id] => ("playlist", *id),
    [kind, id] => (*kind, *id),
    _ => return None,
  };
  let valid_id = !id.is_empty()
    && id
      .chars()
      .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
  (KINDS.contains(&kind) && valid_id && kind != "local")
    .then(|| format!("https://open.spotify.com/{kind}/{id}"))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_track_uri_becomes_its_open_link() {
    assert_eq!(
      share_link("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(),
      Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC")
    );
    assert_eq!(
      share_link("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M").as_deref(),
      Some("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M")
    );
  }

  #[test]
  fn legacy_user_playlist_uris_and_links_are_handled() {
    assert_eq!(
      share_link("spotify:user:someone:playlist:abc123").as_deref(),
      Some("https://open.spotify.com/playlist/abc123")
    );
    assert_eq!(
      share_link("https://open.spotify.com/album/xyz?si=1").as_deref(),
      Some("https://open.spotify.com/album/xyz")
    );
  }

  #[test]
  fn local_files_and_other_sources_have_no_link() {
    assert_eq!(share_link("spotify:local:Artist:Album:Title:200"), None);
    assert_eq!(share_link("file:///music/a.flac"), None);
    assert_eq!(share_link("subsonic:track:1"), None);
    assert_eq!(share_link("spotify:track:"), None);
    assert_eq!(share_link("spotify:collection"), None);
    assert_eq!(share_link(""), None);
  }
}
