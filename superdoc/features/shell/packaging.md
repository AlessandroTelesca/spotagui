# Packaging — the installer layout, the desktop entry, the icon and `SPOTAGUI.md`

What sits in the repository root so the owner's installer tool can install spotagui and the window shows up (with its icon) in a desktop's application list. Files: `install.sh`, `spotagui.desktop`, `icon.png`, `icon.svg`, `SPOTAGUI.md` (all repo root), `packaging/upstream-install.sh`. The icon is wired into the window by `egui_ui/icon.rs`.

## How it works

- **Layout is dictated by the installer tool.** *Why:* the owner's tool (ritz-get) expects `install.sh`, the desktop entry and the two icon files at the repo root, per its program spec; upstream's own installer therefore moved to `packaging/upstream-install.sh` and the root `install.sh` is the spec's script (`--install` / `--remove`, builds only the `spotagui` bin with `--features spotagui`, copies it to `build/spotagui`, links `~/.local/bin/spotagui` to it). It links only the binary today: the desktop entry and the icon are not linked by it yet.
- **`spotagui.desktop`**: `Name=spotagui`, `Exec=spotagui` (the binary must be on `PATH`), `Icon=spotagui`, `Terminal=false`, `Type=Application`, `Categories=AudioVideo;Audio;Player;`, `StartupWMClass=spotagui`. Installed by copying it into `~/.local/share/applications/` (`SPOTAGUI.md` has the command).
- **The window's app id is `spotagui`** (`egui_ui/mod.rs`, `ViewportBuilder::with_app_id`), equal to the entry's base name and `StartupWMClass`. *Why this matters:* on Wayland the compositor and shell find the entry through the app id, so a changed app id needs the same change in the entry's file name and `StartupWMClass`.
- **The icon** is the owner's `icon.png` (1024 x 1024; `icon.svg` is the master). No agent draws, edits or resizes the files. `egui_ui/icon.rs` embeds the PNG (`include_bytes!`), decodes it and scales it to 256 x 256 in memory on a thread started in the creation closure, and sends it as `ViewportCommand::Icon`. *Why a command and not `with_icon`:* the builder needs the pixels before the window exists, which would put the decode on the first-frame path. This icon serves X11, Windows and macOS.
- **On Wayland the icon comes from the desktop entry**: the compositor looks up the app id `spotagui` as `spotagui.desktop`, and `Icon=spotagui` then names an icon-theme entry. For it to show, the entry must be in an applications folder and `icon.png` installed as `spotagui` (for example `~/.local/share/icons/hicolor/1024x1024/apps/spotagui.png`); nothing in the repo does either yet.
- **`SPOTAGUI.md`** is user-facing and short: what spotagui is, build and run, tests, the headless-compositor pointer, the shortcut overlay, what is missing compared to Spotify, how to pull upstream (conflicting files measured in [../../architecture/performance.md](../../architecture/performance.md)).
- **`--release` uses cargo's defaults**; upstream's old release settings (fat LTO, one codegen unit, `opt-level = "s"`, strip) live in `[profile.optimized]` (`Cargo.toml`), changed at the user's request so everyday builds are fast.

## Known limits

- The installer does not link the desktop entry or the icon, so on Wayland the icon shows only after a manual install.
- The entry's `Exec=spotagui` needs the binary on `PATH` (the installer's `~/.local/bin` link provides it).
- No workflow builds or packages the `spotagui` feature (see [../../architecture/building-and-testing.md](../../architecture/building-and-testing.md)); no AppImage, Flatpak or distro package.

## Related

[settings-and-remembered-state.md](settings-and-remembered-state.md), [offline-demo.md](offline-demo.md), [../../architecture/building-and-testing.md](../../architecture/building-and-testing.md), [../../architecture/performance.md](../../architecture/performance.md)
