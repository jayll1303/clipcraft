# Win+V and Win+V Panel Tweaks: feature inventory for ClipCraft

22/12/2026 · Branch `jayll1303/port-clipboard-mods`

This lists every feature of the Windows clipboard panel (Win+V) that the
WindowsClipboardMods collection builds on, every feature the mods add, and
where each one stands in ClipCraft.

Status values: **already** (ClipCraft had it before this branch), **ported**
(added on this branch), **not portable** (with the reason), **excluded** (owned
by other work).

## Sources read

All paths are in `D:/Side Hustle/WindowsClipboardMods`; nothing there was
edited.

| Source | Version | What it holds |
|---|---|---|
| `mods/winv-panel-tweaks.wh.cpp` on `release/winv-1.5.x` and `codex/winv-panel-tweaks-1.5.0` (also the uncommitted state of `main`) | 1.5.0 | Readme, settings and code referenced below as `wpt:<line>` |
| Same file on `main` (committed) | 1.4.0 | Search and Alt+1–9 quick-paste |
| Same file on `feat/theme-concept-parity` | 1.5.0 + themes | Nine themes, theme settings, `docs/clipboard-themes.md` |
| Same file on `feat/pinned-clipboard-preview`, worktrees `pinned-clipboard-preview` and `pinned-preview-review-fixes` | 1.3.0 | Pinned labels |
| Same file on `update-winv-panel-tweaks-1.2.0` | 1.2.0 | Private browser copies, item size |
| `mods/winv-xaml-dump.wh.cpp` | 0.7 | Debug helper |
| `plans/journals/*.md`, `plans/reports/research-261015-1454-winv-panel-internals.md` | | Changelog and panel internals |

## Windows clipboard panel (Win+V)

| Feature | ClipCraft | Notes |
|---|---|---|
| History of copied text and images | already | SQLite history; Windows keeps 25 items, ClipCraft 500 unpinned, 30 days, 256 MB of images |
| Formatted text (HTML) kept and pasted with its formatting | **ported** | `html` column (schema version 2, migrated in place); `Captured::Rich` |
| "Paste as text" | **ported** | Entry menu and Shift+Enter, shown for formatted entries |
| "See more" on long text | **ported** | Text lines setting wraps rows up to 100 lines; Studio preview and tooltip already showed more |
| Pin; pinned items survive Clear all and restarts | already | |
| Delete one item | already | Ctrl+Del or the entry menu |
| Clear all | already | "Clear unpinned items" in the ⋯ menu |
| Paste with click or Enter into the previous app | already | Also waits for modifier keys to be released |
| Keyboard navigation (arrows, Enter, Esc) | already | |
| Turn clipboard history on or off | already | Pause capture, from the window or tray |
| Honour "keep out of history" markers | already | `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0` |
| Image thumbnails | already | |
| Light or dark panel | excluded | Theme work (ClipCraft has nine themes) |
| Open with Win+V | ported (opt-in) | Settings › Open ClipCraft with Win+V takes Win+V with a keyboard hook while ClipCraft runs; off by default, Ctrl+Alt+V (`CLIPCRAFT_HOTKEY`) always works |
| Open at the text caret | not portable for now | Reading the caret needs Win32 calls the workspace's `unsafe_code = "forbid"` rule rules out; ClipCraft opens at the pointer |
| Sync across devices | not portable | Microsoft account cloud service |
| Emoji, GIF, Kaomoji, Symbols tabs | not portable | Not clipboard history; GIF search needs Microsoft's online service |
| Suggested actions | not portable | Windows feature, since retired |

## Win+V Panel Tweaks (`winv-panel-tweaks.wh.cpp`)

| Feature | Source | ClipCraft | Notes |
|---|---|---|---|
| Panel width (%) | `wpt:190`, `wpt:409` | **ported** | The window is resizable; its size is now kept in `settings` and restored at start. A theme change starts from the theme's size |
| Panel height (%) (1.4.0, replaced in 1.5.0) | 1.4.0 settings | **ported** | Same as above |
| Maximum and minimum visible items: fit the height to the first N items after search or Pinned filtering | `wpt:194`, `wpt:411` | **ported** | List and Studio themes; card themes keep the user's size. Clamped to the screen |
| Minimum and maximum text lines per preview | `wpt:200`, `wpt:414` | **ported** | List rows wrap and reserve lines; colours and images stay one line |
| Scale content with the panel | `wpt:416` | **ported** | "Content size" scales the whole window; Ctrl+Plus, Ctrl+Minus and Ctrl+0 change it and it is saved |
| Clipboard item size (%) | `wpt:211`, `wpt:343` | **ported** | Same "Content size" setting, 50–200 %. egui scales the window as a whole, so item width scales too |
| Include Chrome/Edge copies excluded from local history | `wpt:217`, `wpt:2894` | **ported** | Off by default. The mod rewrites the marker inside the browser; ClipCraft reads the clipboard, so it keeps a copy whose only exclusion is `CanIncludeInClipboardHistory = 0` and that carries Chromium's own formats. Explicit exclusions still win |
| Hide Recent, Emoji, GIF, Kaomoji, Symbols tabs | `wpt:223`, `wpt:304` | not portable | ClipCraft has no such tabs |
| Pinned button: show only pinned items | `wpt:233` | already | The Pinned tab |
| Pinned view shortcut (Win+Alt+V) | `wpt:233`, `wpt:2962` | **ported** | `CLIPCRAFT_PINNED_HOTKEY`, default Ctrl+Alt+Shift+V because the mod keeps Win+Alt+V; empty turns it off. Ctrl+Alt+V still opens All |
| Labels on pinned items | `wpt:100`–`wpt:120` | already | ClipCraft labels any entry, not only pinned text |
| Label masks the preview; eye icon shows the original | `wpt:103`, `wpt:1715` | **ported** | Rows, cards, tooltip and Studio preview show the label; "Show original" / "Show label" in the entry menu; masks return when the window opens again |
| 160-character labels | `wpt:1528`, `wpt:2229` | **ported** | Editor limit and storage cut |
| 256 labels in mod storage | `wpt:2227` | not applicable | Labels live in the SQLite history, without a count limit |
| Labels cleared on unpin or delete | readme | already | Deleting removes the row; ClipCraft keeps labels on unpinned entries on purpose |
| Search box: type to filter, case-insensitive, also in Pinned | `wpt:247` | already | Always on; matches every word |
| Search covers label and the masked original | readme | already | |
| Enter pastes the first match, Down moves into results | readme | already | |
| Esc clears the search, then closes | readme | already | |
| Ctrl+F (or `/`) back to search | readme | **ported** | Ctrl+F; `/` is left to the search box, which always has focus |
| Alt+1–9 quick-paste with badges, top row or keypad, paste on Alt release | `wpt:253` | already | egui maps keypad digits to the same keys |
| Turn quick-paste off | `wpt:253` | **ported** | Hides the hints and the shortcuts |
| Escape on key release, drop a pending paste when its row goes | 1.4.0 journal | already | Pending paste waits for modifiers; a deleted entry is skipped |

## Theme branch (`feat/theme-concept-parity`)

| Feature | ClipCraft | Notes |
|---|---|---|
| Nine themes with list, grid, shelf and preview layouts | excluded | Theme work; ClipCraft `main` already has the nine themes |
| Theme settings per preset (layout, material, accent, density, corners, animation) | excluded | Theme work |
| Type icons and colour swatches | excluded | Theme work; ClipCraft already shows them |
| File name of a copied file, site of a copied image | excluded | Shown by the theme layer of the mod |
| Entry menu in place, arrow keys in the menu | excluded | Theme work |

## Win+V XAML Tree Dump (`winv-xaml-dump.wh.cpp`)

Not portable and not needed: it dumps TextInputHost.exe's XAML trees to
`%TEMP%` to help write the mod. ClipCraft draws its own window.
