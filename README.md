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
  system clipboard, with duplicate copies collapsed into one entry. Formatted
  text keeps its formatting and can also be pasted as plain text.
- Pastes a copied colour as HEX, RGB or HSL from the entry's menu, whichever
  way it was copied; see [Colour formats](#colour-formats).
- Offers [actions that fit an entry](#smart-actions): links without tracking or as
  Markdown, formatted or minified JSON, images saved as PNG.
- Groups entries in [collections](#collections) that clean-up never empties, and
  exports their colours as CSS variables or for Tailwind.
- Collects several entries in a [paste stack](#paste-stack) and pastes them one
  by one without reopening the window.
- Search-as-you-type, tabs for All, Pinned and a collection, pinning, labels and
  deletion. A label hides the entry's content until you choose Show original.
- [Finds images by the text in them](#text-in-images), Vietnamese included, read on
  your computer.
- Quick paste with `Alt+1`–`Alt+9`, or `Enter` on the selected entry.
- The Win+V Panel Tweaks settings: text lines per entry, fitting the window
  to a number of entries, content size, quick-paste on or off, and Chrome/Edge
  private copies (off by default).
- Nine themes that change both the look and the layout: list, preview, card
  grid and shelf.
- Tray icon and single-instance handling: launching it again shows the running
  window. It can start hidden with Windows (off by default).
- Shortcuts that work in any app and [can be changed](#changing-shortcuts) in
  Settings, and Win+V if you turn it on.
- Respects the private markers set by password managers, and capture can be
  paused from the window or the tray.
- History stays in one local SQLite file. Unpinned entries expire after 30
  days, past 500 entries or past 256 MB of images, unless they are in a
  collection.
- [Backs up](#backup-and-restore) the history and the settings to one file, and
  says what restoring it changes before it does.

See [the feature inventory](plans/261222-0248-port-clipboard-mods/feature-inventory.md)
for what came over from Win+V and Win+V Panel Tweaks and what did not.

Planned: smart lists.

## Download

Grab the latest Windows build from
[Releases](https://github.com/jayll1303/clipcraft/releases): either the
`clipcraft-*-windows-x64.zip` archive or `clipcraft.exe` directly. There is no
installer: run `clipcraft.exe` from any folder.

- `clipcraft.exe` is not code-signed, so Windows may warn you the first time you
  run it.
- To update, quit ClipCraft from its tray menu and replace `clipcraft.exe`. Your
  history and settings are kept.

## Run from source

Requires Rust 1.95 or newer, CMake and a C++ compiler (both come with Visual
Studio's "Desktop development with C++"). The first build downloads the sources of
Tesseract and Leptonica and compiles them, which takes a few minutes.

```powershell
cargo run -p clipcraft              # window opens
cargo run -p clipcraft -- --hidden  # starts in the tray
cargo build --release -p clipcraft  # target/release/clipcraft.exe
```

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Ctrl+Alt+V` | Show or hide the window; [can be changed](#changing-shortcuts) |
| `Ctrl+Alt+Shift+V` | Show the window on the Pinned tab; [can be changed](#changing-shortcuts) |
| `Win+V` | Show or hide the window, once Settings › Open ClipCraft with Win+V is on |
| Type, `Ctrl+F` | Search text, labels and the text in images |
| `↑` `↓` (`←` `→` in card themes), `Enter` | Select, paste |
| `Shift+Enter` | Paste formatted text as plain text |
| `Alt+1`–`9` | Paste that entry |
| `Ctrl+Enter` | Add to the paste stack, or take out |
| `Ctrl+Alt+N` | In any app, while a stack is active: paste its next entry; [can be changed](#changing-shortcuts) |
| `Ctrl+Shift+Enter` | Cancel the paste stack |
| `Ctrl+Plus` / `Ctrl+Minus` / `Ctrl+0` | Content size |
| `Ctrl+P` / `F2` / `Ctrl+Del` | Pin / label / delete |
| `Ctrl+Tab` | Switch between All, Pinned and the collection shown last |
| `Esc` | Clear search, then hide |

The window opens next to the pointer, moves by any empty part and resizes from
the bottom-right corner.

### Changing shortcuts

The window's ⋯ menu › Settings lists the three shortcuts that work in any app.
Click one and press the new keys: it works at once and is kept in the `settings`
file. `Esc` cancels, and **Reset to …** goes back to the default.

- **Keys.** A letter, a digit, F1–F24, an arrow, Space, Insert, Delete, Home,
  End, PageUp or PageDown, with Ctrl, Alt, Shift or Win. Digits are those above
  the letters: ClipCraft refuses those of the number pad.
- **Refused.** ClipCraft says why and keeps the previous shortcut if the new one
  is used by Windows, another app or ClipCraft itself, or would take a key that
  apps need, such as `Ctrl+C`, `Shift+Insert`, a plain letter, `Alt+Left` or
  `Ctrl+Shift` with an arrow.
- **Allowed, at a price.** The new shortcut stops doing what it did in other
  apps. `Alt+Space` no longer opens a window's menu. On keyboard layouts with
  AltGr, that key is `Ctrl+Alt`: `Ctrl+Alt+E` then no longer types `€`.
- **Variables win.** While `CLIPCRAFT_HOTKEY` or `CLIPCRAFT_PINNED_HOTKEY` is set,
  it is used instead of the setting. Settings shows its shortcut greyed out with
  the variable's name. Remove the variable and restart ClipCraft to use the
  setting again.

## Colour formats

A colour's menu (right-click, or ⋯ on the row) offers **Paste as HEX**, **Paste
as RGB** and **Paste as HSL**. `Enter`, a click and `Alt+1`–`9` still paste the
text as it was copied, and the history keeps that text whichever format you
choose.

| Format | Opaque | With alpha |
|---|---|---|
| HEX | `#FF6842` | `#FF684280` |
| RGB | `rgb(255, 104, 66)` | `rgba(255, 104, 66, 0.5)` |
| HSL | `hsl(12, 100%, 63%)` | `hsla(12, 100%, 63%, 0.5)` |

- **Case.** Hex digits are upper case, function names lower case.
- **Alpha.** Every format carries it. HEX adds two digits; RGB and HSL write 0
  to 1 with two decimals, or three where two would change the value (`1/255` is
  `0.004`, not `0`).
- **Rounding.** Colours are read at 8 bits per channel, alpha included. HSL uses
  whole numbers, or one decimal where whole numbers would give a different
  colour (`#FF0001` is `hsl(359.8, 100%, 50%)`), so every format reads back as
  the same 8-bit colour.

## Smart actions

An entry's menu (right-click, or ⋯ on the row) adds the actions that fit what it
holds. They run on your computer, without the network, and never change the
entry. Those that paste also leave the result on the clipboard.

| Entry | Action | Result |
|---|---|---|
| Link | **Paste without tracking** | The link without parameters such as `utm_source`, `fbclid` and `gclid`; shown only if it has any |
| Link | **Paste as Markdown link** | `[egui.rs](https://egui.rs)` |
| JSON object or array | **Paste formatted JSON** | One value per line, indented by two spaces |
| JSON object or array | **Paste minified JSON** | No spaces between the parts |
| Image | **Save as PNG…** | A file with the pixels that were copied |

- **Links.** The other parameters, their order and the part after `#` stay as
  copied. The Markdown link shows the address, as the page's title is not known
  without visiting the site.
- **JSON.** Only the space between the parts changes. Long numbers, repeated keys
  and the order of keys stay. Text that is not valid JSON does not offer this.

## Text in images

Type words you remember from a screenshot and search finds it, usually a second or
so after you copied it. The image itself does not change.

- **On your computer.** The text is read by [Tesseract](https://github.com/tesseract-ocr/tesseract),
  which is part of `clipcraft.exe`. Nothing is downloaded or sent.
- **Languages.** Vietnamese and English. Accents and case do not matter: `hoa don`
  finds "Hoá đơn". Small, blurred or handwritten text may be misread, and images above
  20 megapixels are not read.
- **In the background.** Images are read one at a time, and copying does not wait
  for it.
- **Private copies** are never read, not even those kept by "Keep Chrome and Edge
  copies marked not for history". An image once copied as private stays unread.
- **Older images,** copied before ClipCraft could read them, are not read, as it did
  not note which were private. Copy one again to have it read.
- **Turning it off.** Untick **Find images by the text in them** in Settings. Text
  already read stays searchable until its image is deleted; images copied meanwhile
  are read if you turn it on again.

The text is kept in the history file next to the image, and in
[backups](#backup-and-restore).

## Collections

A collection groups entries that belong together: a project's colours, images
and texts you reuse.

- **Fill it.** An entry's menu › **Collections** lists them with a tick on those
  that hold the entry; choose one to add or remove it, or **New collection…**. An
  entry can be in several.
- **Open it.** The tab with a folder shows one collection, in the order you added
  its entries. Click it for the menu to show another, rename or delete it. Search
  and pasting work as in the other tabs.
- **Text to reuse.** Give a text entry a label (`F2`) and put it in a collection.
- **Clean-up.** Entries in a collection stay, however old or large, and do not
  count towards the limits; **Clear unpinned items** keeps them too. The menu shows
  the collection's size. Deleting an entry yourself removes it everywhere.
- **Deleting a collection** keeps its entries in the history. The limits apply to
  them again, so the next clean-up may remove old ones that are not pinned.

The menu copies the collection's colours, in order, to the clipboard:

| Item | Result |
|---|---|
| **Copy as CSS variables** | `:root { --brand: #FF6842; }` |
| **Copy as Tailwind v4 theme** | `@theme { --color-brand: #FF6842; }` |
| **Copy as Tailwind v3 config** | `theme: { extend: { colors: { 'brand': { DEFAULT: '#FF6842' } } } }` |

The Tailwind v3 text holds only the colours. Merge its `theme.extend.colors` into
your `tailwind.config.js`; do not replace the file, or its `content` is lost and
Tailwind generates no classes.

A colour is named after its label, in plain letters and digits: "Đỏ đậm" becomes
`do-dam`. Without a label it is `color-` and its place among the colours. A name
used twice gets a number. In Tailwind, a colour called "Red" becomes `bg-red` and
leaves `bg-red-500` and the other reds as they are. Only a label that names one of
Tailwind's colours exactly, such as "White" or "Red 500", replaces that colour.

## Paste stack

1. Select an entry and press `Ctrl+Enter`, or choose **Add to stack** in its
   menu. That starts a stack. Add more the same way or with `Ctrl+click`, or
   close the window and keep copying: new copies join the end.
2. In the target app, press `Ctrl+Alt+N` once for each entry. They are pasted in
   the order they were added, as they were copied.

- **Order.** Each queued entry shows its position; 1 is pasted next. A bar above
  the entries shows how many are left and which is next. Its shortcut button
  also pastes the next entry.
- **Ending.** The stack ends after its last entry. The bar's × or
  `Ctrl+Shift+Enter` cancels it. The entries stay in the history.
- **Deleting** a queued entry takes it out of the stack; the ones after it move
  up. An entry is in the stack at most once.
- **Quitting** drops the stack. It is not saved.
- **Shortcuts.** `Ctrl+V` is never taken over. `Ctrl+Alt+N` is taken only while a
  stack is active, and Windows gives it back if the app crashes. If another app
  has it, `Ctrl+Alt+Shift+N` is used, and the bar shows which one works. A
  shortcut you chose in Settings has no such second choice. If none is free, the
  button says **Paste next**. Pasting waits until the shortcut's
  keys are released, and extra presses are pasted one after the other.

Without a stack every key and click does what it did before, `Ctrl+click`
included. Like every paste, it does not reach apps running as administrator.

## Themes

Nine themes change both the look and the layout: Command (default), Compact,
Liquid Glass, OLED and Terminal are lists; Studio adds a large preview with a
Paste button; Neo-brutalism and Paper show two columns of cards; Shelf shows a
row of tall cards. Pick one from the tray menu, the window's ⋯ menu or a
right-click on an empty part of the window. The choice is kept in a `theme` file
next to the history.

| Command | Compact | Liquid Glass |
|:---:|:---:|:---:|
| <img src="docs/themes/command.png" width="260" alt="Command theme: a dark list with key hints along the bottom"> | <img src="docs/themes/compact.png" width="260" alt="Compact theme: a light list with thin rows"> | <img src="docs/themes/liquid-glass.png" width="260" alt="Liquid Glass theme: a pale list of rounded, translucent rows"> |
| **OLED** | **Terminal** | **Paper** |
| <img src="docs/themes/oled.png" width="260" alt="OLED theme: a black list with a white selected row"> | <img src="docs/themes/terminal.png" width="260" alt="Terminal theme: green text on black in a double frame"> | <img src="docs/themes/paper.png" width="260" alt="Paper theme: two columns of cards with handwritten notes"> |

| Studio | Neo-brutalism |
|:---:|:---:|
| <img src="docs/themes/studio.png" width="460" alt="Studio theme: a list beside a large preview with a Paste button"> | <img src="docs/themes/neo-brutalism.png" width="300" alt="Neo-brutalism theme: two columns of bright cards with hard shadows"> |

<p align="center"><img src="docs/themes/shelf.png" width="760" alt="Shelf theme: a row of tall cards"><br><b>Shelf</b></p>

The pictures are drawn without opening a window, from made-up entries. After a
change to a theme, draw them again on Windows, which has the fonts:
`cargo run --release -p clipcraft-ui --example theme-pictures -- docs/themes`.

Closing the window hides it; quit from the tray menu. The window's ⋯ menu ends
with the version, which is also in the file properties of `clipcraft.exe`.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `CLIPCRAFT_DATA_DIR` | `%APPDATA%\ClipCraft\ClipCraft\data` | Where the SQLite database and the `theme` and `settings` files live |
| `CLIPCRAFT_HOTKEY` | not set | Shortcut that opens the window, in the `global-hotkey` syntax (`ctrl+shift+KeyV`); wins over the setting |
| `CLIPCRAFT_PINNED_HOTKEY` | not set | Shortcut that opens the Pinned tab; wins over the setting, and empty turns it off |

The window's ⋯ menu › Settings changes the rest, saved at once in the
`settings` file (Start with Windows is kept by Windows instead):

| Setting | Default | Effect |
|---|---|---|
| Open ClipCraft with Win+V | off | Win+V opens ClipCraft instead of Windows' clipboard panel; see below |
| Start with Windows | off | Starts ClipCraft hidden in the tray when you sign in; see below |
| Quick-paste with Alt+1 to Alt+9 | on | Off hides the hints and the shortcuts |
| Keep Chrome and Edge copies marked not for history | off | Keeps Incognito and InPrivate copies; password-manager exclusions still apply |
| Find images by the text in them | on | Reads the text in copied images; see [Text in images](#text-in-images) |
| Open the window | `Ctrl+Alt+V` | Its shortcut; see [Changing shortcuts](#changing-shortcuts) |
| Open the Pinned tab | `Ctrl+Alt+Shift+V` | Its shortcut |
| Paste the next stack entry | `Ctrl+Alt+N` | Its shortcut, taken only while a stack is active |
| Text lines, at least / at most | 1 / 1 | Lines each text entry reserves and wraps to in list themes |
| Visible items, at least / at most | 1 / 0 | Above 0, list themes fit the window's height to that many entries, then scroll |
| Content size | 100 % | Scales everything in the window |

The window's size is kept too; switching theme starts from the theme's size.

**Win+V.** Windows keeps Win+V for itself, so ClipCraft takes it with a
low-level keyboard hook while the setting is on: V pressed with the Windows key
never reaches Windows, and ClipCraft opens when the Windows key goes up.
Win+Shift+V and other combinations still go to Windows, and Win+Alt+V of Win+V
Panel Tweaks still opens Windows' panel on its pinned items. In case
Windows dropped the hook on an overloaded computer, ClipCraft installs it again
when it has seen no key for ten seconds. Nothing in Windows is
changed and no administrator rights are needed: Windows' own panel comes back
as soon as the setting is off or ClipCraft quits or crashes. Windows does not
pass keys to the hook while an app running as administrator has focus, so
Win+V opens Windows' panel there.

**Start with Windows.** This adds one value, `jayll1303.ClipCraft`, to
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, for your
account only and without administrator rights. Turning it off removes that value
and nothing else. Settings shows what Windows will really do:

- If you turned ClipCraft off in Task Manager › Startup apps, Settings says so.
  ClipCraft does not undo that; turn it on again in Task Manager.
- If the value names another path, because `clipcraft.exe` was moved or another
  copy was turned on, Settings shows that path. Tick the setting to start the
  copy that is running.
- If `clipcraft.exe` was moved or deleted while ClipCraft runs, Settings says
  that Windows will not find it. Open ClipCraft from its new place, then tick
  the setting.

Turn the setting off before you delete ClipCraft. Windows ignores a value whose
program is gone, but keeps it in the list.

## Backup and restore

The window's ⋯ menu › **Back up to a file…** saves the whole history (text with
its formatting, colours, images, pins, labels and collections) and the settings,
theme and shortcuts included, to one `.clipcraft` file. The file is **not encrypted**:
anyone who can open it can read what you copied. It is an ordinary SQLite
database, so other programs can read the exported entries too.

**Restore a backup…** first shows what would change: how many entries are added,
pinned, labelled or put in a collection, and every setting with its old and new
value. Nothing changes until you choose **Restore**; `Esc` cancels.

- **Your history.** Entries are added to it. None are deleted, unpinned or taken
  out of a collection. Collections with the same name are joined. Where an entry
  has another label in the backup, the backup's label replaces yours.
- **Limits.** Pinned entries and those in a collection always come back. Others
  come back, newest first, while the history has room for them; the rest are left
  out, and the page says how many. Entries last used more than 15 days ago count as used 15 days ago, so
  they are not removed at once for being old. When the history fills up later,
  restored entries you have not used since go before your own.
- **Settings.** All are replaced by the backup's, except the window's size. A
  shortcut that another app has keeps its previous keys, and ClipCraft says so.
  **Start with Windows** is not in the backup: Windows keeps it for each computer.
- **Refused.** Files that are not backups, are damaged or come from a newer
  ClipCraft are refused, and nothing changes. Every entry is checked first, which
  takes a while with many images.

## Privacy

History stays in one SQLite file on this machine. Content marked by password
managers (`ExcludeClipboardContentFromMonitorProcessing`,
`Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`) is never stored.
The one exception is opt-in: with "Keep Chrome and Edge copies marked not for
history" on, a Chrome or Edge copy whose only mark is
`CanIncludeInClipboardHistory = 0` is kept, but text in such an image is not read. Labels hide what an entry holds on
screen; they do not encrypt it, and neither does a [backup](#backup-and-restore). Nothing is sent over the network.

## Architecture

| Crate | Role |
|---|---|
| `clipcraft-core` | Entry model, colour parsing, link and JSON actions, palettes, search, retention |
| `clipcraft-storage` | SQLite history, dedupe, thumbnails, backups |
| `clipcraft-ocr` | Reading the text in images with Tesseract |
| `clipcraft-platform` | Clipboard watching and writing, Ctrl+V keystroke, Start with Windows |
| `clipcraft-win-v` | Win+V takeover through a keyboard hook |
| `clipcraft-ui` | egui history panel |
| `apps/clipcraft` | Window, global shortcut, tray |

## Development

Conventions follow ArtCraft's craft-libs: edition 2024, egui 0.37,
`unsafe_code = "forbid"` everywhere except in `clipcraft-win-v`. CI runs on Windows:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Contributing

Issues and pull requests are welcome. Please run the two checks above before
opening a PR, and keep changes consistent with the existing crate layout.

## License

MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). `clipcraft.exe` also contains Tesseract, its
Vietnamese model and Leptonica; see [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
