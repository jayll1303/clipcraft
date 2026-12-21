# ClipCraft Windows MVP

Status: in progress · Repo: `D:\Side Hustle\clipcraft` (own git) · Source idea: research report `plans/reports/261217-1038-research-artcraft-clipboard.md` in the WindowsClipboardMods repo

## Outcome

A standalone Rust + egui clipboard manager for creative work that keeps the
Win+V Panel Tweaks UX (search, pin, labels, Alt+1–9 quick paste) and adds image
and colour history, built so it can later join ArtCraft.

## Constraints

- Follow craft-libs conventions: edition 2024, egui/eframe 0.37,
  `unsafe_code = "forbid"`, the same clippy denials, MIT OR Apache-2.0.
- Local-only data. Honour clipboard exclusion markers
  (`ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory = 0`). Capture can be paused. Unpinned history
  is pruned by count, age and image bytes.
- Build output stays on D: (user decision, 2026-12-17).

## Non-goals for this phase

SVG preview, collections, smart paste formats, cross-app integration with
VectorCraft/PhotoCraft, macOS/Linux capture, ArtCraft RFC. Non-Windows builds
compile with a polling fallback but are not tested.

## Phases

| Phase | Content | Status |
|---|---|---|
| 1 | Workspace: `clipcraft-core`, `-storage`, `-platform`, `-ui`, `apps/clipcraft` | done |
| 2 | Core: entry model, colour parsing (HEX/RGB/HSL), search filter, retention | done |
| 3 | Storage: SQLite history, dedupe by hash, pin/label/delete, pruning | done |
| 4 | Platform: clipboard watcher with exclusion markers, paste (set + Ctrl+V), global hotkey | done |
| 5 | UI: search, tabs (All/Pinned/Images/Colors/Text), thumbnails, swatches, keyboard-first, tray | done |
| 6 | Verify: 24 unit tests and clippy pass; capture and exclusion checked on Windows; UI, hotkey and paste await a manual check | in progress |

## Acceptance criteria

- Copying text, an image and a colour string adds three entries with the right
  kind; copying the same content again moves it to the top instead of duplicating.
- Content marked excluded by a password manager is not stored.
- Ctrl+Alt+V (Ctrl+Shift+V is plain-text paste in Chrome and VS Code) opens the window with the search box focused; typing filters
  case-insensitively over text and label; Alt+1–9 or Enter pastes into the
  previously focused app.
- Pin, label and delete persist across restarts; pinned entries are never pruned.
- Unit tests cover colour parsing, filtering, retention and storage.

## Follow-up

PdfCraft #7764 bugfix runs in its own session after this prototype.
