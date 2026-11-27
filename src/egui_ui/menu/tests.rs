use super::*;
use crate::core::plugin_api::ArtistRef;
use crate::egui_ui::demo;

fn track(artists: &[(&str, &str)], album_id: Option<&str>) -> TrackInfo {
  let mut track = demo::track("Song", "Someone", 7);
  track.uri = Some("spotify:track:abc123".into());
  track.album = "The Album".into();
  track.album_id = album_id.map(str::to_owned);
  track.artists = artists.iter().map(|(_, name)| (*name).to_owned()).collect();
  track.artist_refs = artists
    .iter()
    .map(|(id, name)| ArtistRef {
      id: (!id.is_empty()).then(|| (*id).to_owned()),
      name: (*name).to_owned(),
    })
    .collect();
  track
}

fn subject(artists: &[(&str, &str)], album_id: Option<&str>, liked: bool) -> Subject {
  Subject::of_track(&track(artists, album_id), liked)
}

fn playlist(editable: bool, position: Option<usize>) -> Place {
  Place::Playlist {
    uri: "spotify:playlist:p".into(),
    editable,
    position,
  }
}

fn labels(list: &[Entry]) -> Vec<&'static str> {
  list.iter().map(Entry::label).collect()
}

fn episode() -> Subject {
  Subject::of_episode(&EpisodeInfo {
    id: Some("e".into()),
    uri: Some("spotify:episode:ep9".into()),
    name: "An episode".into(),
    duration_ms: 1,
    show_name: "A show".into(),
    description: String::new(),
    release_date: String::new(),
    is_playable: true,
    resume_point: None,
    image_url: None,
  })
}

fn only(commands: Vec<Command>) -> Action {
  match commands.as_slice() {
    [Command::Act(action)] => (**action).clone(),
    other => panic!("expected one action, got {other:?}"),
  }
}

#[test]
fn a_row_of_an_editable_playlist_offers_the_removal_after_the_queue_in_spotifys_order() {
  let list = entries(
    &subject(&[("a1", "Oku")], Some("alb"), false),
    &playlist(true, Some(4)),
  );
  assert_eq!(
    labels(&list),
    [
      "Add to playlist",
      "Add to Liked Songs",
      "Add to queue",
      "Remove from this playlist",
      "Go to artist",
      "Go to album",
      "Share"
    ]
  );
  // Two groups: what changes the library, then where to go.
  assert_eq!(
    list.iter().map(Entry::group).collect::<Vec<_>>(),
    [0, 0, 0, 0, 1, 1, 1]
  );
}

#[test]
fn a_row_of_a_playlist_that_cannot_be_edited_has_no_removal() {
  let subject = subject(&[("a1", "Oku")], None, false);
  for place in [playlist(false, Some(4)), playlist(true, None), Place::Liked] {
    assert!(
      !labels(&entries(&subject, &place)).contains(&"Remove from this playlist"),
      "{place:?}"
    );
  }
}

#[test]
fn an_albums_row_has_no_go_to_album_on_that_albums_own_page_only() {
  let subject = subject(&[("a1", "Oku")], Some("alb"), false);
  let own = labels(&entries(&subject, &Place::Album("alb".into())));
  assert!(!own.contains(&"Go to album"));
  assert!(own.contains(&"Go to artist"));
  let elsewhere = labels(&entries(&subject, &Place::Album("other".into())));
  assert!(elsewhere.contains(&"Go to album"));
}

#[test]
fn a_row_without_an_album_target_or_artist_ids_hides_those_lines() {
  let list = entries(&subject(&[("", "Oku")], None, false), &Place::Liked);
  assert_eq!(
    labels(&list),
    [
      "Add to playlist",
      "Add to Liked Songs",
      "Add to queue",
      "Share"
    ]
  );
}

#[test]
fn the_liked_line_follows_the_tracks_liked_state() {
  let list = |liked| entries(&subject(&[], None, liked), &Place::Liked);
  assert_eq!(list(false)[1], Entry::Like { liked: false });
  assert_eq!(list(true)[1], Entry::Like { liked: true });
  assert_eq!(list(true)[1].label(), "Remove from Liked Songs");
}

#[test]
fn a_queue_row_offers_its_removal_only_when_the_app_queued_it() {
  let subject = subject(&[], None, false);
  let at = |removable| Place::Queue {
    position: 2,
    removable,
  };
  assert!(labels(&entries(&subject, &at(true))).contains(&"Remove from queue"));
  assert!(!labels(&entries(&subject, &at(false))).contains(&"Remove from queue"));
}

#[test]
fn a_history_row_has_no_removal_at_all() {
  let list = labels(&entries(
    &subject(&[("a1", "Oku")], Some("alb"), true),
    &Place::History,
  ));
  assert_eq!(
    list,
    [
      "Add to playlist",
      "Remove from Liked Songs",
      "Add to queue",
      "Go to artist",
      "Go to album",
      "Share"
    ]
  );
}

#[test]
fn an_episode_offers_the_queue_and_its_own_link_and_nothing_for_playlists_or_likes() {
  let list = entries(&episode(), &Place::Show);
  assert_eq!(labels(&list), ["Add to queue", "Share"]);
  assert_eq!(
    list[1],
    Entry::Share {
      url: "https://open.spotify.com/episode/ep9".into(),
      what: "episode"
    }
  );
}

#[test]
fn one_artist_is_a_plain_line_and_several_are_a_submenu() {
  let one = entries(&subject(&[("a1", "Oku")], None, false), &Place::Liked);
  let several = entries(
    &subject(&[("a1", "Aurelia Voss"), ("a2", "Kenji Mori")], None, false),
    &Place::Liked,
  );
  let go = |list: &[Entry]| {
    list
      .iter()
      .find(|e| matches!(e, Entry::GoToArtist(_)))
      .cloned()
  };
  assert!(!go(&one).unwrap().has_submenu());
  let several = go(&several).unwrap();
  assert!(several.has_submenu());
  let Entry::GoToArtist(artists) = several else {
    unreachable!()
  };
  assert_eq!(artists.len(), 2);
}

#[test]
fn share_links_are_built_from_the_uri_and_skipped_for_local_and_other_sources() {
  assert_eq!(
    share_link("spotify:track:abc123"),
    Some(("https://open.spotify.com/track/abc123".into(), "song"))
  );
  assert_eq!(
    share_link("spotify:episode:ep9"),
    Some(("https://open.spotify.com/episode/ep9".into(), "episode"))
  );
  for other in [
    "spotify:local:Artist:Album:Title:120",
    "youtube:video:xyz",
    "subsonic:track:1",
    "spotify:track:",
    "spotify:track:a:b",
    "spotify:album:abc",
    "",
  ] {
    assert_eq!(share_link(other), None, "{other}");
  }
}

#[test]
fn adding_to_a_playlist_names_the_playlist_and_the_track() {
  let s = subject(&[], None, false);
  let out = run(
    &Act::AddTo("spotify:playlist:other".into()),
    &s,
    &Place::Liked,
  );
  assert_eq!(
    only(out.commands),
    Action::AddTrackToPlaylist {
      playlist: "spotify:playlist:other".into(),
      track: "spotify:track:abc123".into()
    }
  );
}

#[test]
fn a_new_playlist_is_named_after_the_track_and_holds_it() {
  let out = run(&Act::NewPlaylist, &subject(&[], None, false), &Place::Liked);
  assert_eq!(
    only(out.commands),
    Action::CreatePlaylist {
      name: "Song".into(),
      track_uris: vec!["spotify:track:abc123".into()]
    }
  );
}

#[test]
fn liking_toggles_the_save_for_the_tracks_uri_either_way() {
  for liked in [false, true] {
    let out = run(&Act::Like, &subject(&[], None, liked), &Place::Liked);
    assert_eq!(
      only(out.commands),
      Action::ToggleSaveTrack("spotify:track:abc123".into())
    );
  }
}

#[test]
fn queueing_sends_the_whole_track_and_an_episode_by_its_uri() {
  let s = subject(&[], None, false);
  let out = run(&Act::Queue, &s, &Place::Liked);
  assert_eq!(
    only(out.commands),
    Action::QueueTrack(s.track.clone().unwrap())
  );
  let out = run(&Act::Queue, &episode(), &Place::Show);
  assert_eq!(
    only(out.commands),
    Action::AddToQueue("spotify:episode:ep9".into())
  );
}

#[test]
fn removing_sends_the_playlist_the_track_and_its_position() {
  let s = subject(&[], None, false);
  let out = run(&Act::RemoveFromPlaylist, &s, &playlist(true, Some(4)));
  assert_eq!(
    only(out.commands),
    Action::RemoveTrackFromPlaylist {
      playlist: "spotify:playlist:p".into(),
      track: "spotify:track:abc123".into(),
      position: 4
    }
  );
  // An uneditable playlist never sends it, whatever asks.
  assert!(run(&Act::RemoveFromPlaylist, &s, &playlist(false, Some(4)))
    .commands
    .is_empty());
}

#[test]
fn removing_from_the_queue_names_the_uri_and_the_rows_position() {
  let s = subject(&[], None, false);
  let place = Place::Queue {
    position: 3,
    removable: true,
  };
  assert_eq!(
    only(run(&Act::RemoveFromQueue, &s, &place).commands),
    Action::RemoveFromQueue {
      uri: "spotify:track:abc123".into(),
      position: 3
    }
  );
}

#[test]
fn going_to_an_artist_or_the_album_opens_the_page_of_that_one() {
  let s = subject(
    &[("a1", "Aurelia Voss"), ("a2", "Kenji Mori")],
    Some("alb"),
    false,
  );
  let second = run(&Act::Artist(1), &s, &Place::Liked).open.unwrap();
  assert_eq!(
    (second.kind, second.uri.as_str(), second.name.as_str()),
    (CardKind::Artist, "spotify:artist:a2", "Kenji Mori")
  );
  assert_eq!(second.id(), "a2");
  let album = run(&Act::Album, &s, &Place::Liked).open.unwrap();
  assert_eq!(
    (album.kind, album.id(), album.name.as_str()),
    (CardKind::Album, "alb", "The Album")
  );
  assert!(run(&Act::Artist(5), &s, &Place::Liked).open.is_none());
}

#[test]
fn copying_the_link_hands_over_the_exact_address_and_sends_nothing() {
  let out = run(&Act::CopyLink, &subject(&[], None, false), &Place::Liked);
  assert_eq!(
    out.copy.as_deref(),
    Some("https://open.spotify.com/track/abc123")
  );
  assert!(out.commands.is_empty() && out.open.is_none());
  let out = run(&Act::CopyLink, &episode(), &Place::Show);
  assert_eq!(
    out.copy.as_deref(),
    Some("https://open.spotify.com/episode/ep9")
  );
}
