# Card menu

The right-click menu of every cover card (Home, Library, search, the left column's Playlists rows). Code: `src/egui_ui/pages/card_menu.rs`.

- **Lines by kind** (`card_menu::entries`, pure): Play, Shuffle play (not for a podcast), Save to your library / Remove from library (album, show), Follow / Unfollow (artist), Copy link, and for a playlist the library holds "Move to folder". A playlist the library holds lists no remove line of its own: its Rename / Edit description / Delete (or Remove from library) rows come from `playlist_manage::items` below. A folder card has no menu. "Open image" ends the menu when the card has a picture.
- **What a line sends** (`card_menu::commands`): `PlayContext`; Shuffle play is `SetShuffle(true)` then `PlayContext`; save / follow use the existing `SaveAlbum`, `FollowArtist`, `SaveShow`, `FollowPlaylist` and their undo actions. Copy link uses `core::share_link`.
- **Move to folder** expands the folder list inside the same menu (the top level, then every folder depth-first, indented) and sends `Call::MoveLibraryItem` (`App::move_library_item`, UNVERIFIED on the wire). `edit::move_node` applies the move to the window's own library view at once; the engine's refetch settles it.
- **Why commands are parked:** a card cannot return commands, so the menu pushes them to `widgets::pending` (egui memory) and the shell takes them once a frame (`State::track_info`). *Why inline folders, not a popup submenu:* the menu is one egui popup of custom rows; a nested popup would need its own close handling against the outside-click rule.
- The playlist page's "..." menu also lists "Follow" for a playlist the library does not hold.
- Not built: "Go to song radio / artist radio": the engine's answer lands in the terminal's recommendations table and the window has no page for it. Albums and playlists have no "Add to queue" or "Play next" on a card (not cheap: a card has no tracks loaded; the collection page's More popup has both): the queue actions take tracks, and a card has none loaded.

Tests: `card_menu.rs` (lines per kind and state, labels, shuffle-play commands, folder list and move command), `edit.rs` (`move_node`).
