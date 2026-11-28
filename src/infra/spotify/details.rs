//! Everything Spotify's track and album metadata says about one track, for a window's "Info"
//! section: `GET tracks/{id}/details` (our own path, answered here) returns a serialized
//! [`TrackDetails`] without the audio part. Also the audio-features probe.
//!
//! Why raw protobuf and not `get_one::<Track>`: the parsed `Track`/`Album` drop the date
//! precision (a missing month reads as January) and the engine's JSON shapes drop the label,
//! copyrights, languages and files. One extended-metadata read each for the track and its album;
//! the app keeps the answer in its own 32-entry cache, so nothing here is cached.

use super::router::{api_error, retry_read, upstream_error};
use super::session::SpotifySession;
use crate::core::track_details::{
  format_bitrate_kbps, AlbumDetails, ArtistCredit, AudioFormat, CopyrightLine, TrackDetails,
};
use librespot_core::error::ErrorKind;
use librespot_core::SpotifyId;
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata::artist_with_role::ArtistRole;
use librespot_protocol::metadata::{
  Album as ProtoAlbum, Artist as ProtoArtist, Date as ProtoDate, Track as ProtoTrack,
};
use protobuf::{EnumOrUnknown, Message};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

/// One entity of one extension kind, parsed as `M`; `None` when Spotify does not know it.
async fn raw<M: Message>(
  session: &SpotifySession,
  uri: &str,
  kind: ExtensionKind,
) -> anyhow::Result<Option<M>> {
  let request = BatchedEntityRequest {
    entity_request: vec![EntityRequest {
      entity_uri: uri.to_string(),
      query: vec![ExtensionQuery {
        extension_kind: EnumOrUnknown::new(kind),
        ..Default::default()
      }],
      ..Default::default()
    }],
    ..Default::default()
  };
  let spclient = session.session().spclient();
  let response = retry_read(|| spclient.get_extended_metadata(request.clone()))
    .await
    .map_err(upstream_error)?;
  for array in response.extended_metadata {
    for data in array.extension_data {
      if let Some(any) = data.extension_data.as_ref() {
        if let Ok(message) = M::parse_from_bytes(&any.value) {
          return Ok(Some(message));
        }
      }
    }
  }
  Ok(None)
}

fn uri_of(kind: &str, gid: &[u8]) -> Option<String> {
  SpotifyId::from_raw(gid)
    .ok()
    .map(|id| format!("spotify:{kind}:{}", id.to_base62()))
}

fn non_empty(text: &str) -> Option<String> {
  let text = text.trim();
  (!text.is_empty()).then(|| text.to_string())
}

/// `(YYYY[-MM[-DD]], precision)` of a metadata date; `None` for year 0 / absent.
pub(crate) fn date_text(date: &ProtoDate) -> Option<(String, &'static str)> {
  let year = date.year();
  if year <= 0 {
    return None;
  }
  if date.has_month() && date.has_day() && date.month() > 0 && date.day() > 0 {
    Some((
      format!("{year:04}-{:02}-{:02}", date.month(), date.day()),
      "day",
    ))
  } else if date.has_month() && date.month() > 0 {
    Some((format!("{year:04}-{:02}", date.month()), "month"))
  } else {
    Some((format!("{year:04}"), "year"))
  }
}

fn role_name(role: ArtistRole) -> &'static str {
  match role {
    ArtistRole::ARTIST_ROLE_MAIN_ARTIST => "main",
    ArtistRole::ARTIST_ROLE_FEATURED_ARTIST => "featured",
    ArtistRole::ARTIST_ROLE_REMIXER => "remixer",
    ArtistRole::ARTIST_ROLE_ACTOR => "actor",
    ArtistRole::ARTIST_ROLE_COMPOSER => "composer",
    ArtistRole::ARTIST_ROLE_CONDUCTOR => "conductor",
    ArtistRole::ARTIST_ROLE_ORCHESTRA => "orchestra",
    ArtistRole::ARTIST_ROLE_UNKNOWN => "unknown",
  }
}

fn album_type_name(album: &ProtoAlbum) -> Option<String> {
  use librespot_protocol::metadata::album::Type;
  match album.type_.and_then(|t| t.enum_value().ok()) {
    Some(Type::ALBUM) => Some("album".into()),
    Some(Type::SINGLE) => Some("single".into()),
    Some(Type::COMPILATION) => Some("compilation".into()),
    Some(Type::EP) => Some("ep".into()),
    Some(Type::AUDIOBOOK) => Some("audiobook".into()),
    Some(Type::PODCAST) => Some("podcast".into()),
    None => non_empty(album.type_str()),
  }
}

fn artist_credits(track: &ProtoTrack) -> Vec<ArtistCredit> {
  let with_role: Vec<ArtistCredit> = track
    .artist_with_role
    .iter()
    .map(|artist| ArtistCredit {
      name: artist.artist_name().to_string(),
      uri: uri_of("artist", artist.artist_gid()),
      role: Some(
        role_name(
          artist
            .role
            .and_then(|role| role.enum_value().ok())
            .unwrap_or(ArtistRole::ARTIST_ROLE_UNKNOWN),
        )
        .to_string(),
      ),
    })
    .collect();
  if !with_role.is_empty() {
    return with_role;
  }
  track
    .artist
    .iter()
    .map(|artist: &ProtoArtist| ArtistCredit {
      name: artist.name().to_string(),
      uri: uri_of("artist", artist.gid()),
      role: None,
    })
    .collect()
}

fn copyright_lines(album: &ProtoAlbum) -> Vec<CopyrightLine> {
  use librespot_protocol::metadata::copyright::Type;
  album
    .copyright
    .iter()
    .map(|line| CopyrightLine {
      kind: match line.type_.and_then(|t| t.enum_value().ok()) {
        Some(Type::P) => "P".into(),
        Some(Type::C) => "C".into(),
        None => String::new(),
      },
      text: line.text().to_string(),
    })
    .filter(|line| !line.text.is_empty())
    .collect()
}

fn audio_formats(track: &ProtoTrack) -> Vec<AudioFormat> {
  let mut formats: Vec<AudioFormat> = Vec::new();
  for file in &track.file {
    let Some(format) = file.format.and_then(|f| f.enum_value().ok()) else {
      continue;
    };
    let name = format!("{format:?}");
    if !formats.iter().any(|held| held.format == name) {
      formats.push(AudioFormat {
        bitrate_kbps: format_bitrate_kbps(&name),
        format: name,
      });
    }
  }
  formats.sort_by(|a, b| {
    b.bitrate_kbps
      .cmp(&a.bitrate_kbps)
      .then(a.format.cmp(&b.format))
  });
  formats
}

/// The details of the track metadata and its album, without the audio part.
pub(crate) fn build_details(
  uri: &str,
  track: &ProtoTrack,
  album: Option<&ProtoAlbum>,
) -> TrackDetails {
  let track_album = track.album.as_ref();
  let full = album.or(track_album);
  let (release_date, release_date_precision) = full
    .and_then(|album| album.date.as_ref())
    .and_then(date_text)
    .or_else(|| {
      track_album
        .and_then(|album| album.date.as_ref())
        .and_then(date_text)
    })
    .map_or((None, None), |(date, precision)| {
      (Some(date), Some(precision.to_string()))
    });
  let label = full
    .and_then(|album| non_empty(album.label()))
    .or_else(|| track_album.and_then(|album| non_empty(album.label())));
  let copyrights = full
    .map(copyright_lines)
    .filter(|lines| !lines.is_empty())
    .or_else(|| track_album.map(copyright_lines))
    .unwrap_or_default();
  let total_tracks = album.map(|album| {
    album
      .disc
      .iter()
      .map(|disc| disc.track.len() as u32)
      .sum::<u32>()
  });
  let isrc = track
    .external_id
    .iter()
    .find(|id| id.type_().eq_ignore_ascii_case("isrc"))
    .and_then(|id| non_empty(id.id()));
  let original = non_empty(track.original_title());
  let title = non_empty(track.name());
  TrackDetails {
    uri: uri.to_string(),
    original_title: original.filter(|original| Some(original) != title.as_ref()),
    title,
    version_title: non_empty(track.version_title()),
    artists: artist_credits(track),
    album: full.map(|album| AlbumDetails {
      name: album.name().to_string(),
      uri: track_album
        .and_then(|a| uri_of("album", a.gid()))
        .or_else(|| uri_of("album", album.gid())),
      album_type: album_type_name(album),
      total_tracks: total_tracks.filter(|total| *total > 0),
      label: label.clone(),
      popularity: album.popularity.filter(|p| *p > 0).map(|p| p as u32),
    }),
    disc_number: track.disc_number.filter(|n| *n > 0).map(|n| n as u32),
    track_number: track.number.filter(|n| *n > 0).map(|n| n as u32),
    duration_ms: track.duration.filter(|d| *d > 0).map(|d| d as u64),
    explicit: track.explicit,
    content_ratings: track
      .content_rating
      .iter()
      .map(|rating| format!("{}: {}", rating.country(), rating.tag.join(", ")))
      .collect(),
    popularity: track.popularity.map(|p| p.max(0) as u32),
    isrc,
    label,
    copyrights,
    release_date,
    release_date_precision,
    languages: track.language_of_performance.to_vec(),
    has_lyrics: track.has_lyrics,
    audio_formats: audio_formats(track),
    has_preview: Some(!track.preview.is_empty()),
    tags: track.tags.to_vec(),
    audio: None,
    audio_status: Default::default(),
    metadata_status: Default::default(),
  }
}

/// `GET tracks/{id}/details`.
pub async fn track_details(session: &SpotifySession, id: &str) -> anyhow::Result<Value> {
  let track_id = SpotifyId::from_base62(id)
    .map_err(|_| api_error(StatusCode::BAD_REQUEST, "Invalid track id"))?;
  let uri = format!("spotify:track:{}", track_id.to_base62());
  let track = raw::<ProtoTrack>(session, &uri, ExtensionKind::TRACK_V4)
    .await?
    .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Not found"))?;
  // The album is a second read; the track's own album stub is the fallback when it fails.
  let album = match track.album.as_ref().and_then(|a| uri_of("album", a.gid())) {
    Some(album_uri) => raw::<ProtoAlbum>(session, &album_uri, ExtensionKind::ALBUM_V4)
      .await
      .unwrap_or(None),
    None => None,
  };
  Ok(serde_json::to_value(build_details(
    &uri,
    &track,
    album.as_ref(),
  ))?)
}

/// Set once the audio-features endpoint answered "not there" (or "not allowed"): later calls fail
/// at once instead of asking again for every track.
static AUDIO_FEATURES_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Whether the audio-features endpoint may still be asked (it is not after Spotify said it does
/// not exist).
pub fn audio_features_available() -> bool {
  !AUDIO_FEATURES_UNAVAILABLE.load(Ordering::Relaxed)
}

/// `GET audio-features/{id}`: the Web API's audio-features JSON (`energy`, `valence`,
/// `danceability`, `tempo`, `key`, `mode`, `loudness`, `time_signature` ...) if Spotify's internal
/// `audio-attributes/v1/audio-features/{id}` exists. UNVERIFIED: no reference to that endpoint was
/// found and no live call was possible; the public Web API's version of it is closed to new apps.
/// A 404/403/400-like answer switches it off for the session (`AUDIO_FEATURES_UNAVAILABLE`).
pub async fn audio_features(session: &SpotifySession, id: &str) -> anyhow::Result<Value> {
  if AUDIO_FEATURES_UNAVAILABLE.load(Ordering::Relaxed) {
    return Err(api_error(
      StatusCode::NOT_IMPLEMENTED,
      "audio features are not available",
    ));
  }
  let track = SpotifyId::from_base62(id)
    .map_err(|_| api_error(StatusCode::BAD_REQUEST, "Invalid track id"))?;
  let endpoint = format!("/audio-attributes/v1/audio-features/{}", track.to_base62());
  let spclient = session.session().spclient();
  match retry_read(|| spclient.request_as_json(&Method::GET, &endpoint, None, None)).await {
    Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
    Err(error) => {
      if matches!(
        error.kind,
        ErrorKind::NotFound
          | ErrorKind::PermissionDenied
          | ErrorKind::InvalidArgument
          | ErrorKind::Unimplemented
      ) {
        log::info!("audio-features endpoint is not available: {error}");
        AUDIO_FEATURES_UNAVAILABLE.store(true, Ordering::Relaxed);
      }
      Err(upstream_error(error))
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use librespot_protocol::metadata::{ArtistWithRole, ExternalId};

  fn date(year: i32, month: Option<i32>, day: Option<i32>) -> ProtoDate {
    let mut date = ProtoDate::new();
    date.set_year(year);
    if let Some(month) = month {
      date.set_month(month);
    }
    if let Some(day) = day {
      date.set_day(day);
    }
    date
  }

  #[test]
  fn the_date_text_keeps_the_precision_spotify_gave() {
    assert_eq!(
      date_text(&date(2001, Some(3), Some(12))),
      Some(("2001-03-12".into(), "day"))
    );
    assert_eq!(
      date_text(&date(2001, Some(3), None)),
      Some(("2001-03".into(), "month"))
    );
    assert_eq!(
      date_text(&date(2001, None, None)),
      Some(("2001".into(), "year"))
    );
    assert_eq!(date_text(&date(0, None, None)), None);
  }

  #[test]
  fn details_collect_the_fields_of_a_small_track() {
    let mut track = ProtoTrack::new();
    track.set_name("One More Time".into());
    track.set_version_title("Radio Edit".into());
    track.set_number(1);
    track.set_disc_number(1);
    track.set_duration(320_000);
    track.set_popularity(77);
    track.set_explicit(false);
    track.set_has_lyrics(true);
    track.language_of_performance.push("en".into());
    let mut isrc = ExternalId::new();
    isrc.set_type("isrc".into());
    isrc.set_id("FRZ039800212".into());
    track.external_id.push(isrc);
    let mut credit = ArtistWithRole::new();
    credit.set_artist_name("Daft Punk".into());
    credit.set_role(ArtistRole::ARTIST_ROLE_MAIN_ARTIST.into());
    track.artist_with_role.push(credit);

    let mut album = ProtoAlbum::new();
    album.set_name("Discovery".into());
    album.set_label("Virgin".into());
    album.date = Some(date(2001, Some(3), Some(12))).into();

    let details = build_details("spotify:track:x", &track, Some(&album));
    assert_eq!(details.title.as_deref(), Some("One More Time"));
    assert_eq!(details.version_title.as_deref(), Some("Radio Edit"));
    assert_eq!(details.isrc.as_deref(), Some("FRZ039800212"));
    assert_eq!(details.label.as_deref(), Some("Virgin"));
    assert_eq!(details.release_date.as_deref(), Some("2001-03-12"));
    assert_eq!(details.release_date_precision.as_deref(), Some("day"));
    assert_eq!(details.artists[0].role.as_deref(), Some("main"));
    assert_eq!(details.popularity, Some(77));
    assert_eq!(details.duration_ms, Some(320_000));
    assert_eq!(details.languages, vec!["en".to_string()]);
    assert_eq!(details.has_lyrics, Some(true));
    assert_eq!(details.has_preview, Some(false));
    assert_eq!(
      details.album.as_ref().map(|a| a.name.as_str()),
      Some("Discovery")
    );
  }
}
