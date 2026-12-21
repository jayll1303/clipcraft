# Port Win+V and Win+V Panel Tweaks features to ClipCraft

Status: in review · Branch: `jayll1303/port-clipboard-mods` · Inventory:
[feature-inventory.md](feature-inventory.md)

## Outcome

ClipCraft offers every Win+V and Win+V Panel Tweaks feature that a standalone
app can offer, and the inventory says why the rest stays out.

## Constraints

- Existing crate layout and conventions; `unsafe_code = "forbid"`.
- Theme work is out of scope (owned separately).
- History files from earlier versions keep working (in-place migration).

## Delivered

| Area | Crates |
|---|---|
| Settings file (`settings`, `key = value`) and the ⋯ › Settings menu | core, ui, app |
| Formatted text kept, "Paste as text" | core, storage, platform, ui, app |
| Label masking with Show original, 160-character labels | core, storage, ui |
| Text lines per row, fit window height to N items | ui |
| Content size, remembered window size | ui, app |
| Quick-paste on/off, Ctrl+F | ui |
| Pinned-tab shortcut (`CLIPCRAFT_PINNED_HOTKEY`) | app |
| Opt-in for Chrome/Edge copies marked not for history | platform, app |

## Acceptance criteria

- Inventory covers every original and mod feature with a status.
- Each ported feature has unit tests where the crate has a test pattern.
- `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` pass.
- Live check on Windows: formatted text captured with its HTML; wrapped rows
  and fit height render; the pinned shortcut opens the Pinned tab.

## Open

- Live check of an Edge InPrivate or Chrome Incognito copy with the opt-in on.
