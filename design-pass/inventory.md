# Phantom: every user action and where it's offered

Read from the code at master `c8b335805` (2026-12-12), not from the UI. Replaces `design-review/inventory.md` (master `8da3bda`).
Sources: `gui/src/commands.rs` (every command declared once), `menu_bar.rs` (the menu bar as data, also ☰ off the Mac),
`views/toolbar.rs`, `views/row_menu.rs`, `views/file_menu.rs`, `views/columns_menu.rs`, `views/palette.rs`, `shortcuts.rs`, `views/status_bar.rs`, `views/clash.rs`,
`views/settings/`, `cli/src/main.rs`.

What changed since the design review: commands are declared once and offered by what is shown (ADR 0013), so a name or key can't differ between places
by accident; the menu bar now has File, Torrent and View; Pause/Resume is a toggle on each row and Space; ⌘P opens a command palette; zoom
(⌘+ ⌘− ⌘0, 50–200%) is in the View menu, the palette and Settings ▸ Appearance; the columns menu is on the list header.

Stills: [index](index.md), one folder per view.

## Where actions live (surfaces)

| Surface | What it offers | Reads |
|---|---|---|
| **Toolbar** (top of the main window) | link field (Return adds), **Add**, **Add file…** (⇧⌘A in its tooltip); off the Mac the band also has ☰ (the menu bar's menus) | `InApp::AddFile`, the field |
| **Row** (each torrent) | a pause/resume toggle button at its left; double-click opens; selection by click, ⇧-click, ⇧-arrows | `row_toggle`, `OnTorrents::Open` |
| **Row menu** (right-click a torrent) | Pause/Resume, Check, Cancel check*, Cancel move*, Open, Reveal in Finder, Move to ▸ (default folder, recent, Other…), Rename…, Copy magnet link, Remove torrent (keep files), Delete torrent (files to the Trash) | `OnTorrents` |
| **File menu** (right-click a file in the pane) | Open, Reveal, Priority (High, Normal, Low, Off, ✓ on current), Rename…, Move to folder…, Move to Trash | `OnFiles` |
| **Columns menu** (right-click the list header) | ✓ per column (at least one stays) | `views/columns_menu.rs` |
| **Menu bar** (native on macOS; ☰ elsewhere) | see below | `menu_bar.rs` |
| **Command palette** (⌘P, both windows) | the selected torrents' commands, the selected files' commands, the app's (Add file…, Undo, zoom), then Settings entries and places; in Settings, the sheet's commands (Done, Cancel, Restore Defaults, Split/Join) | `commands.rs`, [design/command-palette.md](https://github.com/HugeLetters/phantom/blob/master/design/command-palette.md) |
| **Status bar** | connection state, the newest notice line (Undo chip, count badge, ›), Hard to reach ›, totals | `views/status_bar.rs` |
| **Notices popover** | ‹ n of m ›, Dismiss all, × per notice, the notice's buttons (Undo ⌘Z, Try again, Open settings, Reveal in Finder, Move to…) | `overlay.rs` |
| **Dialogs** | clash (Cancel, Rename…, Replace, Use existing; Show in list), Place (folder list, New Folder…, Cancel, Move), Replace? (Cancel, Replace), Open n? (Cancel, Open) | `views/clash.rs`, `folders.rs`, `replace.rs`, `open_many.rs` |
| **Settings window** (⌘,) | General, Network, Appearance tabs; Look sheet, App icon sheet, Customize, Save as… | `views/settings/` |

\* only while it applies (a check or a move under way); the menu bar and ☰ leave it out, the row menu and palette too.

## Menu bar (macOS native: not drawable headless; the ☰ stills are the same item trees drawn in the window)

| Menu | Items (key) |
|---|---|
| **Phantom** | About Phantom, Settings… (⌘,), Services, Hide Phantom (⌘H), Quit Phantom (⌘Q) (macOS's own items; only Settings… is Phantom's) |
| **File** | Add file… (⇧⌘A), Close Window (⌘W) |
| **Edit** | Undo (retitled to name the change, ⌘Z), Redo (⇧⌘Z, fields only), Cut, Copy / Copy Magnet Link (⌘C), Paste / Paste and Add (⌘V), Select All (⌘A) |
| **Torrent** | Open (⌘O, Return), Reveal in Finder (⇧⌘O), Pause or Resume (Space), Check, Cancel Check*, Cancel Move*, Move To…, Rename…, Remove (⌫), Delete (⌘⌫); greyed with a tip when it can't apply |
| **View** | Columns ▸, Sort By ▸, Actual Size (⌘0), Zoom In (⌘+), Zoom Out (⌘−), Command Palette… (⌘P) |
| **Window** | Minimize (⌘M), Zoom, Phantom (the main window), Settings while it's open |
| **Help** | empty |

Menu bar titles are title case (`title_case`): "Move To…", "Copy Magnet Link"; everywhere else "Move to…", "Copy magnet link".

## Torrent actions

| Verb | Toolbar / row | Row menu | Menu bar | Palette | Shortcut | CLI |
|---|---|---|---|---|---|---|
| Add (magnet, URL, hash) | field + Add | | | | Return in field; ⌘V in the list ("Paste and Add") | `add SOURCE [--paused] [--destination]` |
| Add file… | Add file… | | File | ✓ | ⇧⌘A | `add FILE` |
| Pause / Resume | row toggle | ✓ | Torrent | ✓ | Space (list) | `pause`, `resume` |
| Check / Cancel check | | ✓ | Torrent | ✓ | | `check`, `cancel-check` |
| Cancel move | | ✓ | Torrent | ✓ | | `cancel-move` |
| Open | double-click | ✓ | Torrent | ✓ | ⌘O, Return | |
| Reveal in Finder | | ✓ | Torrent | ✓ | ⇧⌘O | |
| Move to… | | ✓ (▸ folders) | Torrent | ✓ (+ "Move to <folder>") | | `move` |
| Rename… | | ✓ | Torrent | ✓ | | `rename` |
| Copy magnet link | | ✓ | Edit ▸ Copy | ✓ | ⌘C | `magnet` |
| Remove (keep files) | | ✓ | Torrent | ✓ | ⌫ | `remove` |
| Delete (files to Trash) | | ✓ | Torrent | ✓ | ⌘⌫ | `delete` |
| Undo | Undo chip in the notice line and popover | | Edit | ✓ | ⌘Z | `undo`, `settings undo` |
| Zoom in / out / actual size | | | View | ✓ | ⌘+ (⌘=), ⌘−, ⌘0 | |
| Command palette | | | View | | ⌘P | |
| Sort | column headers | | View ▸ Sort By | | | |
| Show / hide columns | | | View ▸ Columns | | | |

## File actions (pane's Files list)

Open (⌘O, Return) · Reveal (⇧⌘O) · Priority High/Normal/Low/Off (menu; the Priority cell cycles) · Rename… · Move to folder… · Move to Trash (⌘⌫ with the list focused) — all in the file menu and the palette. CLI: `files`, `priority`.

## Notices and status bar

| Verb | Where | Key |
|---|---|---|
| Open the notice list | click the bar's notice line | |
| Step between notices | ‹ › | ← → inside |
| Dismiss one / all | × / Dismiss all | |
| Close | click outside | Escape (first) |
| Notice buttons | Undo, Try again, Open settings, Reveal in Finder, Move to…, Show folder, Check, Restart | |
| Hard to reach: why | click "Hard to reach ›" | |

## Other

- Add's error note: click Add while off, or Return with a bad link; closes on click elsewhere / Escape.
- Inline Rename: from Rename…; field in the details-pane title; Return commits, Escape cancels.
- Clash dialog: Cancel / Rename… / Replace / Use existing (Move), Show in list (another torrent's files); Escape = Cancel.
- Settings: ⌘W / Escape close (sheet first); ⌘P palette; Zoom row with − / + / Actual Size.
- Window: ⌘W closes (keeps downloading), ⌘M minimizes, ⌘Q quits the app (the service keeps going; `stop` stops it).

## Duplicates and gaps (candidates for the pass)

- Pause/Resume: row toggle, Space, row menu, Torrent menu, palette. Check, Move, Rename, Remove, Delete: no toolbar button (a mouse-only user needs right-click or the menu bar).
- The same command is spelled by place: "Move to" / "Move To…" / "Move to…"; "Remove torrent (keep files)" in the row menu vs "Remove" in the Torrent menu and palette.
- Undo: notice chip, popover button, Edit ▸ Undo, ⌘Z, palette.
- Look Presets, App icon, Customize: Settings only (the palette lists them as places); no CLI.
- Open and Reveal have no CLI command.
