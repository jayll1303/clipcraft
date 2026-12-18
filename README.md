# ClipCraft

A local clipboard manager for creative work: text, colours (HEX, RGB, HSL) and
images, pasted back from a keyboard-first window. Written in Rust with egui.

[![CI](https://github.com/jayll1303/clipcraft/actions/workflows/ci.yml/badge.svg)](https://github.com/jayll1303/clipcraft/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/jayll1303/clipcraft?include_prereleases)](https://github.com/jayll1303/clipcraft/releases)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange)](https://www.rust-lang.org)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

> **Status: early prototype.** Windows is the tested platform. The API and the
> data format may still change between versions.

## Features

- Captures text, colours (`#FF6842`, `rgb(...)`, `hsl(...)`) and images from the
  system clipboard, with duplicate copies collapsed into one entry.
- Search-as-you-type, an All / Pinned tab, pinning, labels and deletion.
- Quick paste with `Alt+1`–`Alt+9`, or `Enter` on the selected entry.
- Nine themes that change both the look and the layout: list, preview, card
  grid and shelf.
- Tray icon, global shortcut and single-instance handling: launching it again
  shows the running window.
- Respects the private markers set by password managers, and capture can be
  paused from the window or the tray.
- History stays in one local SQLite file. Unpinned entries expire after 30
  days, past 500 entries or past 256 MB of images.

Planned: collections and smart lists, paste stack, colour-format
transformations, snippets and backup/export.

## Download

Grab the latest Windows build from
[Releases](https://github.com/jayll1303/clipcraft/releases): either the
`clipcraft-*-windows-x64.zip` archive or `clipcraft.exe` directly.

## Run from source

Requires Rust 1.95 or newer.

```powershell
cargo run -p clipcraft              # window opens
cargo run -p clipcraft -- --hidden  # starts in the tray
cargo build --release -p clipcraft  # target/release/clipcraft.exe
```

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Ctrl+Alt+V` | Show or hide the window (set `CLIPCRAFT_HOTKEY`, e.g. `ctrl+shift+KeyV`) |
| Type | Search text and labels |
| `↑` `↓` (`←` `→` in card themes), `Enter` | Select, paste |
| `Alt+1`–`9` | Paste that entry |
| `Ctrl+P` / `F2` / `Ctrl+Del` | Pin / label / delete |
| `Ctrl+Tab` | Switch between All and Pinned |
| `Esc` | Clear search, then hide |

The window opens next to the pointer, moves by any empty part and resizes from
the bottom-right corner.

## Themes

Nine themes change both the look and the layout: Command (default), Compact,
Liquid Glass, OLED and Terminal are lists; Studio adds a large preview with a
Paste button; Neo-brutalism and Paper show two columns of cards; Shelf shows a
row of tall cards. Pick one from the tray menu, the window's ⋯ menu or a
right-click on an empty part of the window. The choice is kept in a `theme` file
next to the history.

Closing the window hides it; quit from the tray menu.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `CLIPCRAFT_DATA_DIR` | `%APPDATA%\ClipCraft\ClipCraft` | Where the SQLite database and the `theme` file live |
| `CLIPCRAFT_HOTKEY` | `Ctrl+Alt+V` | Global shortcut, in the `global-hotkey` syntax (`ctrl+shift+KeyV`) |

## Privacy

History stays in one SQLite file on this machine. Content marked by password
managers (`ExcludeClipboardContentFromMonitorProcessing`,
`Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`) is never stored.
Nothing is sent over the network.

## Architecture

| Crate | Role |
|---|---|
| `clipcraft-core` | Entry model, colour parsing, search, retention |
| `clipcraft-storage` | SQLite history, dedupe, thumbnails |
| `clipcraft-platform` | Clipboard watching and writing, Ctrl+V keystroke |
| `clipcraft-ui` | egui history panel |
| `apps/clipcraft` | Window, global shortcut, tray |

## Development

Conventions follow ArtCraft's craft-libs: edition 2024, egui 0.37,
`unsafe_code = "forbid"`. CI runs on Windows:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Contributing

Issues and pull requests are welcome. Please run the two checks above before
opening a PR, and keep changes consistent with the existing crate layout.

## License

MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
