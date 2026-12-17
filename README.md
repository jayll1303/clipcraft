# ClipCraft

A local clipboard manager for creative work, written in Rust with egui. It keeps
text, colours (HEX, RGB, HSL) and images, and pastes any of them back from a
keyboard-first window. Prototype; Windows is the tested platform.

## Run

```powershell
cargo run -p clipcraft            # window opens
cargo run -p clipcraft -- --hidden  # starts in the tray
```

| Key | Action |
|---|---|
| Ctrl+Alt+V | Show or hide the window (set `CLIPCRAFT_HOTKEY`, e.g. `ctrl+shift+KeyV`) |
| Type | Search text and labels |
| ↑ ↓ (← → in card themes), Enter | Select, paste |
| Alt+1–9 | Paste that entry |
| Ctrl+P / F2 / Ctrl+Del | Pin / label / delete |
| Ctrl+Tab | Switch between All and Pinned |
| Esc | Clear search, then hide |

The window opens next to the pointer, moves by any empty part and resizes from
the bottom-right corner.

Nine themes change both the look and the layout: Command (default), Compact,
Liquid Glass, OLED and Terminal are lists; Studio adds a large preview with a
Paste button; Neo-brutalism and Paper show two columns of cards; Shelf shows a
row of tall cards. Pick one from the tray menu, the window's ⋯ menu or a
right-click on an empty part of the window. The choice is kept in a `theme`
file next to the history. Closing it hides
it; quit from the tray menu. Launching ClipCraft again shows the running window
instead of starting a second copy.

## Privacy

History stays in one SQLite file on this machine (`%APPDATA%\ClipCraft\ClipCraft\data`,
or `CLIPCRAFT_DATA_DIR`). Content marked by password managers
(`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`,
`CanIncludeInClipboardHistory = 0`) is never stored. Capture can be paused from
the window or tray. Unpinned entries go after 30 days, past 500 entries, or past
256 MB of images.

## Layout

| Crate | Role |
|---|---|
| `clipcraft-core` | Entry model, colour parsing, search, retention |
| `clipcraft-storage` | SQLite history, dedupe, thumbnails |
| `clipcraft-platform` | Clipboard watching and writing, Ctrl+V keystroke |
| `clipcraft-ui` | egui history panel |
| `apps/clipcraft` | Window, global shortcut, tray |

Conventions follow ArtCraft's craft-libs: edition 2024, egui 0.37,
`unsafe_code = "forbid"`. Check with `cargo test --workspace` and
`cargo clippy --workspace --all-targets -- -D warnings`.

License: MIT OR Apache-2.0.
