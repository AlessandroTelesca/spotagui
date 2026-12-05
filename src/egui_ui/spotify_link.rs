//! Spotify links as the omnibox reads them: `https://open.spotify.com/<kind>/<id>` (with or
//! without the scheme, an `intl-xx/` prefix, a `?si=` query or a fragment) and the URIs
//! `spotify:<kind>:<id>` and `spotify:user:<name>:playlist:<id>`. One pure function, no `egui`.
//! `spotify.link/...` short links are not read: they redirect, so resolving one needs a network
//! request the window does not make.

/// What a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
  Track,
  Album,
  Artist,
  Playlist,
  Show,
  Episode,
}

impl LinkKind {
  /// The word the dropdown row says ("Open album").
  pub fn word(self) -> &'static str {
    match self {
      LinkKind::Track => "track",
      LinkKind::Album => "album",
      LinkKind::Artist => "artist",
      LinkKind::Playlist => "playlist",
      LinkKind::Show => "show",
      LinkKind::Episode => "episode",
    }
  }

  fn from_word(word: &str) -> Option<LinkKind> {
    Some(match word {
      "track" => LinkKind::Track,
      "album" => LinkKind::Album,
      "artist" => LinkKind::Artist,
      "playlist" => LinkKind::Playlist,
      "show" => LinkKind::Show,
      "episode" => LinkKind::Episode,
      _ => return None,
    })
  }
}

/// A parsed link: the kind and the base62 id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
  pub kind: LinkKind,
  pub id: String,
}

impl Link {
  /// `spotify:<kind>:<id>`.
  pub fn uri(&self) -> String {
    format!("spotify:{}:{}", self.kind.word(), self.id)
  }
}

/// A Spotify id: 22 base62 characters.
fn is_id(id: &str) -> bool {
  id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn link(kind: &str, id: &str) -> Option<Link> {
  let kind = LinkKind::from_word(kind)?;
  is_id(id).then(|| Link {
    kind,
    id: id.to_owned(),
  })
}

/// The link `text` is, if it is only a link (surrounding blanks are ignored).
pub fn parse(text: &str) -> Option<Link> {
  let text = text.trim();
  if text.is_empty() || text.contains(char::is_whitespace) {
    return None;
  }
  if let Some(rest) = strip_prefix_ci(text, "spotify:") {
    let parts: Vec<&str> = rest.split(':').collect();
    return match parts.as_slice() {
      [kind, id] => link(kind, id),
      ["user", _, "playlist", id] => link("playlist", id),
      _ => None,
    };
  }
  let rest = ["https://", "http://"]
    .iter()
    .find_map(|scheme| strip_prefix_ci(text, scheme))
    .unwrap_or(text);
  let rest = strip_prefix_ci(rest, "open.spotify.com/")?;
  let path = rest.split(['?', '#']).next().unwrap_or(rest);
  let mut parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
  // `intl-de/` and the like.
  if parts
    .first()
    .is_some_and(|first| first.starts_with("intl-"))
  {
    parts.remove(0);
  }
  match parts.as_slice() {
    [kind, id] => link(kind, id),
    ["user", _, "playlist", id] => link("playlist", id),
    _ => None,
  }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
  let head = text.get(..prefix.len())?;
  head
    .eq_ignore_ascii_case(prefix)
    .then(|| &text[prefix.len()..])
}

#[cfg(test)]
mod tests {
  use super::*;

  const ID: &str = "4uLU6hMCjMI75M1A2tKUQC";

  fn is(text: &str, kind: LinkKind) {
    assert_eq!(
      parse(text),
      Some(Link {
        kind,
        id: ID.into()
      }),
      "{text}"
    );
  }

  #[test]
  fn a_web_link_of_every_kind_is_read_with_or_without_scheme_query_and_locale() {
    for (word, kind) in [
      ("track", LinkKind::Track),
      ("album", LinkKind::Album),
      ("artist", LinkKind::Artist),
      ("playlist", LinkKind::Playlist),
      ("show", LinkKind::Show),
      ("episode", LinkKind::Episode),
    ] {
      is(&format!("https://open.spotify.com/{word}/{ID}"), kind);
      is(&format!("http://open.spotify.com/{word}/{ID}"), kind);
      is(&format!("open.spotify.com/{word}/{ID}"), kind);
      is(
        &format!("https://open.spotify.com/{word}/{ID}?si=abc123"),
        kind,
      );
      is(
        &format!("https://open.spotify.com/{word}/{ID}/?si=a&x=1#top"),
        kind,
      );
      is(
        &format!("https://open.spotify.com/intl-de/{word}/{ID}"),
        kind,
      );
      is(&format!("  https://OPEN.spotify.com/{word}/{ID}\n"), kind);
    }
  }

  #[test]
  fn a_uri_is_read_including_the_old_user_playlist_form() {
    is(&format!("spotify:track:{ID}"), LinkKind::Track);
    is(&format!("spotify:episode:{ID}"), LinkKind::Episode);
    is(
      &format!("spotify:user:someone:playlist:{ID}"),
      LinkKind::Playlist,
    );
    is(
      &format!("https://open.spotify.com/user/someone/playlist/{ID}"),
      LinkKind::Playlist,
    );
  }

  #[test]
  fn text_that_is_not_one_link_is_refused() {
    for bad in [
      "",
      "daft punk",
      "https://open.spotify.com/",
      "https://open.spotify.com/track/short",
      "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQ!",
      "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQCX",
      "https://open.spotify.com/user/someone",
      "https://open.spotify.com/genre/4uLU6hMCjMI75M1A2tKUQC",
      "https://example.com/track/4uLU6hMCjMI75M1A2tKUQC",
      "https://open.spotify.com.evil.example/track/4uLU6hMCjMI75M1A2tKUQC",
      "spotify:track",
      "spotify:track:abc",
      "spotify:user:someone:collection",
      "spotify:genre:4uLU6hMCjMI75M1A2tKUQC",
      "https://spotify.link/AbCdEfGh",
      "see https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
    ] {
      assert_eq!(parse(bad), None, "{bad}");
    }
  }

  #[test]
  fn a_link_names_its_uri() {
    assert_eq!(
      parse(&format!("https://open.spotify.com/album/{ID}"))
        .unwrap()
        .uri(),
      format!("spotify:album:{ID}")
    );
  }
}
