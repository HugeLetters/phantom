# Design pass: gallery and views (#87, #33)

Stage 1: stills of every view of Phantom at master `c8b335805`, both themes (light/dark), at 100%, at the window's minimum size, and 50% / 200% zoom for each view's key scenes; the actions inventory; the open items from #87 and #33 sorted by view. No product change.

[inventory.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/inventory.md): every action and where it lives.

| # | View | Index |
|---|---|---|
| 1 | Main window | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/main-window/index.md) |
| 2 | Details pane | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/details-pane/index.md) |
| 3 | Menus and command palette | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/menus-and-palette/index.md) |
| 4 | Notices and status bar | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/notices-and-status-bar/index.md) |
| 5 | Add | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/add/index.md) |
| 6 | Rename | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/rename/index.md) |
| 7 | Move, Place and clash dialogs | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/move-and-clash/index.md) |
| 8 | Files that don't match | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/files-dont-match/index.md) |
| 9 | Settings: General and Network | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/settings-general-network/index.md) |
| 10 | Settings: Appearance, Look Presets and editor sheet | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/settings-appearance/index.md) |
| 11 | Settings: App icon sheet and Customize | [index.md](https://raw.githubusercontent.com/HugeLetters/phantom/pr-artifacts/design-pass/settings-app-icon/index.md) |

## How the stills were made

- Build: `PHANTOM_HEAVY_WHERE=mac scripts/heavy.sh 3000 cargo build -p gui` (debug, `headless` on), in a worktree off origin/master (so the App icons are read from `design/icons/app` of that tree).
- Each still: `phantom-gui [--window settings] --snap OUT.png --scene NAME --size WxH --scale 2 --theme light|dark --at 1.5`, with `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR` in a fresh temp dir; headless, no window opened, in-memory service.
- Zoom: `{"zoom": 50|200}` in the temp data dir's `gui.json` (what ⌘− / ⌘+ keep). 200% is shot at 2× the minimum window, since a smaller one shows less than 200% (GLOSSARY: Zoom).
- Notice popovers: the scene has no popover of its own, so a `--script` taps the bar's `notice-open` and one frame after it is kept (`--out dir --start 1.0 --frames 1`).
- Scenes are the app's own (`gui/src/scenes.rs`); a few need a script to show a state (hover tips, a menu opened by pointer) and aren't in the gallery. Scenes of Linux's window band (`band-linux*`) and the sRGB-screen picker variants are left out.
- Not drawable headless: the native macOS menu bar (the ☰ stills show the same menus in the window) and the system folder picker.
- PNGs are quantised with pngquant (75–100) to keep the branch small.
