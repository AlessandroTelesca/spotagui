# Packaging — the desktop entry, the icon decision and `SPOTAGUI.md`

What ships next to the binary so the window shows up in a desktop's application list and the owner has a short, user-facing page. Files: `packaging/spotagui.desktop`, `SPOTAGUI.md` (repo root). No code is involved.

## How it works

- **`packaging/spotagui.desktop`** is a freedesktop desktop entry: `Name=spotagui`, `Exec=spotagui` (the binary must be on the user's `PATH`), `Icon=spotagui`, `Terminal=false`, `Type=Application`, `Categories=AudioVideo;Audio;Player;`. It is installed by copying it into the user's applications folder (`~/.local/share/applications/`); `SPOTAGUI.md` has the command. Checked with `desktop-file-validate` (no output, exit 0).
- **The window's app id is `spotagui`** (`egui_ui/mod.rs`, `ViewportBuilder::with_app_id`), and the entry sets `StartupWMClass=spotagui` to match. *Why this matters:* on Wayland the compositor and the shell find the entry through the app id, so a changed app id in code needs the same change in the entry's file name and `StartupWMClass`. The window also sets an empty `IconData::default()` with the comment that the compositor takes the icon from the app id's desktop entry.
- **No icon exists yet, on purpose** (decision D29 of the plan: no agent draws, edits or resizes an icon; the owner's `icon.png` in the repo root is the master). Until it is there the toolkit's default shows. `Icon=spotagui` names an icon theme entry, so it resolves only after the owner's `icon.png` is installed as `spotagui` into an icon folder (for example `~/.local/share/icons/hicolor/<size>x<size>/apps/spotagui.png`); wiring the file into the window and into the install steps is a follow-up, not done.
- **`SPOTAGUI.md`** is user-facing and short: what spotagui is, build and run, the test command, the headless-compositor pointer, the shortcut help overlay, what is missing compared to Spotify, and how to pull upstream (which files may conflict, measured in [../../architecture/performance.md](../../architecture/performance.md)).
- **The release profile is upstream's** (`Cargo.toml` `[profile.release]`: `codegen-units = 1`, `lto = true`, `opt-level = "s"`, `strip = true`). It is not edited, because every edit in `Cargo.toml` is a future merge conflict with upstream; the measured size and speed are in [../../architecture/performance.md](../../architecture/performance.md).

## Known limits

- No icon file, so `Icon=spotagui` resolves to nothing and the default icon shows.
- The entry's `Exec=spotagui` needs the binary on the `PATH`; nothing in the repo installs it there.
- No workflow builds or packages the `spotagui` feature (see [../../architecture/building-and-testing.md](../../architecture/building-and-testing.md)); there is no AppImage, Flatpak or distro package.

## Related

[settings-and-remembered-state.md](settings-and-remembered-state.md), [offline-demo.md](offline-demo.md), [../../architecture/building-and-testing.md](../../architecture/building-and-testing.md), [../../architecture/performance.md](../../architecture/performance.md)
