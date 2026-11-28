//! The context menu of a track row, in Spotify's order: Add to playlist, Like, Add to queue, the
//! removals, then Go to artist, Go to album and Share. [`entries`] decides what the menu lists
//! for a row and where it is; [`run`] says what an entry sends. Both are plain functions, tested
//! without a window; `draw` paints the list with egui's own popup and submenu machinery.
//!
//! What has nothing behind it is not listed: Hide in this album, Exclude from your taste
//! profile, Start a Jam, Sleep timer, View credits, and Go to song radio (the engine can seed
//! radio from a track, but only the terminal frontend has a page that shows the result).

mod draw;

pub use draw::{is_open, popup_style, row as menu_row, show, Env, WIDTH as MENU_WIDTH};

use crate::core::action::Action;
use crate::core::plugin_api::{EpisodeInfo, TrackInfo};
use crate::egui_ui::link::Command;
use crate::egui_ui::model::{Card, CardKind, TrackRow};
use crate::egui_ui::widgets::{middle_click_command, Icon};

/// What the menu is for: the row's item, and whether it is among the liked songs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subject {
  pub uri: Option<String>,
  pub title: String,
  /// The track itself; an episode has none.
  pub track: Option<TrackInfo>,
  pub liked: bool,
}

impl Subject {
  pub fn of_track(track: &TrackInfo, liked: bool) -> Subject {
    Subject {
      uri: track.uri.clone(),
      title: track.name.clone(),
      track: Some(track.clone()),
      liked,
    }
  }

  pub fn of_episode(episode: &EpisodeInfo) -> Subject {
    Subject {
      uri: episode.uri.clone(),
      title: episode.name.clone(),
      track: None,
      liked: false,
    }
  }

  /// A queue or history row: a track, or an episode when the row carries none.
  pub fn of_row(row: &TrackRow, liked: bool) -> Subject {
    Subject {
      uri: row.uri.clone(),
      title: row.title.clone(),
      track: row.track.clone(),
      liked,
    }
  }

  /// A Spotify track: it may go to a playlist and to the liked songs.
  fn is_spotify_track(&self) -> bool {
    self
      .uri
      .as_deref()
      .is_some_and(|uri| uri.starts_with("spotify:track:"))
  }

  /// The artists a page can be opened for: those that carry an id.
  fn artists(&self) -> Vec<Artist> {
    let Some(track) = &self.track else {
      return Vec::new();
    };
    track
      .artist_refs
      .iter()
      .filter_map(|artist| {
        Some(Artist {
          id: artist.id.clone().filter(|id| !id.is_empty())?,
          name: artist.name.clone(),
        })
      })
      .collect()
  }

  /// The album's id and name, when the track knows its album.
  fn album(&self) -> Option<(String, String)> {
    let track = self.track.as_ref()?;
    let id = track.album_id.clone().filter(|id| !id.is_empty())?;
    Some((id, track.album.clone()))
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Artist {
  pub id: String,
  pub name: String,
}

/// Where the row is listed.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
  /// A playlist's page: its URI, whether its tracks may be removed, and the row's position in it.
  Playlist {
    uri: String,
    editable: bool,
    position: Option<usize>,
  },
  /// An album's page, by its id.
  Album(String),
  Liked,
  /// An artist's page (the top tracks).
  Artist,
  /// A show's page.
  Show,
  /// The queue: the row's position, and whether the app queued it (only those can be removed).
  Queue {
    position: usize,
    removable: bool,
  },
  History,
  /// A search result.
  Search,
  /// The playing track's own cover or title (no list around it).
  Playing,
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
  /// A submenu of the playlists the track may go to.
  AddToPlaylist,
  Like {
    liked: bool,
  },
  AddToQueue,
  RemoveFromPlaylist,
  RemoveFromQueue,
  /// One artist is a plain line, several a submenu.
  GoToArtist(Vec<Artist>),
  GoToAlbum {
    id: String,
    title: String,
  },
  /// The track's cover, shown big.
  ShowCover {
    url: String,
    title: String,
  },
  /// A submenu holding "Copy song link" (or episode); the link it copies.
  Share {
    url: String,
    what: &'static str,
  },
}

impl Entry {
  pub fn label(&self) -> &'static str {
    match self {
      Entry::AddToPlaylist => "Add to playlist",
      Entry::Like { liked: false } => "Add to Liked Songs",
      Entry::Like { liked: true } => "Remove from Liked Songs",
      Entry::AddToQueue => "Add to queue",
      Entry::RemoveFromPlaylist => "Remove from this playlist",
      Entry::RemoveFromQueue => "Remove from queue",
      Entry::GoToArtist(_) => "Go to artist",
      Entry::GoToAlbum { .. } => "Go to album",
      Entry::ShowCover { .. } => "Show cover",
      Entry::Share { .. } => "Share",
    }
  }

  pub fn icon(&self) -> Icon {
    match self {
      Entry::AddToPlaylist => Icon::Plus,
      Entry::Like { liked: false } => Icon::Heart,
      Entry::Like { liked: true } => Icon::HeartFilled,
      Entry::AddToQueue => Icon::AddToQueue,
      Entry::RemoveFromPlaylist => Icon::Minus,
      Entry::RemoveFromQueue => Icon::Close,
      Entry::GoToArtist(_) => Icon::Users,
      Entry::GoToAlbum { .. } => Icon::Folder,
      Entry::ShowCover { .. } => Icon::Expand,
      Entry::Share { .. } => Icon::Share,
    }
  }

  /// The groups the menu's dividers separate: what changes the library, then where to go.
  pub fn group(&self) -> u8 {
    match self {
      Entry::GoToArtist(_)
      | Entry::GoToAlbum { .. }
      | Entry::ShowCover { .. }
      | Entry::Share { .. } => 1,
      _ => 0,
    }
  }

  /// A line that opens a submenu instead of acting.
  pub fn has_submenu(&self) -> bool {
    match self {
      Entry::AddToPlaylist | Entry::Share { .. } => true,
      Entry::GoToArtist(artists) => artists.len() > 1,
      _ => false,
    }
  }
}

/// The link Spotify gives for a track or an episode; none for a local file or another source.
pub fn share_link(uri: &str) -> Option<(String, &'static str)> {
  let mut parts = uri.split(':');
  let (kind, what) = match (parts.next()?, parts.next()?) {
    ("spotify", "track") => ("track", "song"),
    ("spotify", "episode") => ("episode", "episode"),
    _ => return None,
  };
  let id = parts.next()?;
  let valid =
    !id.is_empty() && parts.next().is_none() && id.chars().all(|c| c.is_ascii_alphanumeric());
  valid.then(|| (format!("https://open.spotify.com/{kind}/{id}"), what))
}

/// The lines the menu lists for `subject` at `place`, in Spotify's order.
pub fn entries(subject: &Subject, place: &Place) -> Vec<Entry> {
  let mut list = Vec::new();
  let track = subject.is_spotify_track();
  if track {
    list.push(Entry::AddToPlaylist);
    list.push(Entry::Like {
      liked: subject.liked,
    });
  }
  if subject.uri.is_some() {
    list.push(Entry::AddToQueue);
  }
  if track
    && matches!(
      place,
      Place::Playlist {
        editable: true,
        position: Some(_),
        ..
      }
    )
  {
    list.push(Entry::RemoveFromPlaylist);
  }
  if matches!(
    place,
    Place::Queue {
      removable: true,
      ..
    }
  ) && subject.uri.is_some()
  {
    list.push(Entry::RemoveFromQueue);
  }
  let artists = subject.artists();
  if !artists.is_empty() {
    list.push(Entry::GoToArtist(artists));
  }
  if let Some((id, title)) = subject.album() {
    // On the album's own page there is nowhere to go.
    if !matches!(place, Place::Album(own) if *own == id) {
      list.push(Entry::GoToAlbum { id, title });
    }
  }
  if let Some(url) = subject
    .track
    .as_ref()
    .and_then(|track| track.image_url.clone())
    .filter(|url| !url.is_empty())
  {
    list.push(Entry::ShowCover {
      url,
      title: subject.title.clone(),
    });
  }
  if let Some((url, what)) = subject.uri.as_deref().and_then(share_link) {
    list.push(Entry::Share { url, what });
  }
  list
}

/// What the user chose.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
  /// A playlist, by URI.
  AddTo(String),
  /// A new playlist named after the track, holding it.
  NewPlaylist,
  Like,
  Queue,
  RemoveFromPlaylist,
  RemoveFromQueue,
  /// The artist at this index of the entry's list.
  Artist(usize),
  Album,
  CopyLink,
  ShowCover,
}

/// What a choice does: commands for the engine, a page to open, a text for the clipboard.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
  pub commands: Vec<Command>,
  /// The page to open, as the card that stands for it.
  pub open: Option<Card>,
  pub copy: Option<String>,
  /// A picture to show big: its URL and the name a download gets.
  pub show: Option<(String, String)>,
}

/// The command that queues the row: the native queue takes a whole track, a bare URI goes to
/// the Spotify queue.
fn queue_command(subject: &Subject) -> Option<Command> {
  middle_click_command(&TrackRow {
    uri: subject.uri.clone(),
    track: subject.track.clone(),
    ..TrackRow::default()
  })
}

/// What `act` sends for `subject` at `place`.
pub fn run(act: &Act, subject: &Subject, place: &Place) -> Outcome {
  let mut out = Outcome::default();
  let uri = subject.uri.clone();
  match act {
    Act::AddTo(playlist) => {
      out.commands.extend(uri.map(|track| {
        Command::act(Action::AddTrackToPlaylist {
          playlist: playlist.clone(),
          track,
        })
      }));
    }
    Act::NewPlaylist => {
      out.commands.extend(uri.map(|track| {
        Command::act(Action::CreatePlaylist {
          name: crate::egui_ui::pages::name_dialog::clean(&subject.title)
            .unwrap_or_else(|| subject.title.clone()),
          track_uris: vec![track],
        })
      }));
    }
    Act::Like => {
      out
        .commands
        .extend(uri.map(|track| Command::act(Action::ToggleSaveTrack(track))));
    }
    Act::Queue => out.commands.extend(queue_command(subject)),
    Act::RemoveFromPlaylist => {
      if let (
        Some(track),
        Place::Playlist {
          uri: playlist,
          editable: true,
          position: Some(position),
        },
      ) = (uri, place)
      {
        out
          .commands
          .push(Command::act(Action::RemoveTrackFromPlaylist {
            playlist: playlist.clone(),
            track,
            position: *position,
          }));
      }
    }
    Act::RemoveFromQueue => {
      if let (Some(uri), Place::Queue { position, .. }) = (uri, place) {
        out.commands.push(Command::act(Action::RemoveFromQueue {
          uri,
          position: *position,
        }));
      }
    }
    Act::Artist(at) => {
      out.open = subject.artists().get(*at).map(|artist| Card {
        kind: CardKind::Artist,
        uri: format!("spotify:artist:{}", artist.id),
        name: artist.name.clone(),
        sub: "Artist".to_owned(),
        image_url: None,
        pinned: false,
      });
    }
    Act::Album => {
      out.open = subject.album().map(|(id, title)| Card {
        kind: CardKind::Album,
        uri: format!("spotify:album:{id}"),
        name: title,
        sub: subject
          .track
          .as_ref()
          .map(|track| track.artists.join(", "))
          .unwrap_or_default(),
        image_url: subject
          .track
          .as_ref()
          .and_then(|track| track.image_url.clone()),
        pinned: false,
      });
    }
    Act::ShowCover => {
      out.show = subject
        .track
        .as_ref()
        .and_then(|track| track.image_url.clone())
        .map(|url| (url, subject.title.clone()));
    }
    Act::CopyLink => {
      out.copy = subject
        .uri
        .as_deref()
        .and_then(share_link)
        .map(|(url, _)| url)
    }
  }
  out
}

#[cfg(test)]
mod tests;
