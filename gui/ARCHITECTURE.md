# gui

The app: windows, a model with no drawing, views, styles, themes, commands and Undo's list, over a seam to
the service with a socket and an in-memory fake. Words follow [GLOSSARY.md](GLOSSARY.md); the rules
(wording, layout, platforms, sheets, palette): [GUIDELINES.md](GUIDELINES.md); how to add a command
or a setting: [RECIPES.md](RECIPES.md). Each module's interface is documented at the top of its own
file.

```mermaid
flowchart TD
  main["main: wiring, which service; scenes.rs: the demo scenes (headless)"]
  windows["windows: main + Settings, Link"]
  model["model: Phantom (state, no drawing)"]
  views["views: drawing, with the kit crate's parts"]
  style["style: styles, themes, looks"]
  commands["commands: every command, declared once"]
  changes["changes: Undo's list"]
  bar["bar, pane, menu, overlay: GUI machines"]
  service["service: Socket or Memory (the fake)"]
  platform["platform: macOS / Linux"]
  main --> windows --> model
  model --> service
  model --> changes
  model --> bar
  views --> model
  views --> style
  views --> commands
  main --> platform
```

## The seam to the service (`service/`)

The GUI's seam to the service: a trait with a socket implementation (one connection thread owns the connection and subscribes on it, nothing polls; commands are messages to it) and an in-memory fake for tests and headless runs: an actor without a thread, whose mailbox the app clock drains, running each torrent's shared lifecycle against a pretend librqbit and disk, and streaming snapshots at the service's pace on that clock (`proto::SNAPSHOTS_EVERY`: a change at most every 100 ms, the settings and a new subscription at once).

`gui` imports `lifecycle`, `undo` and `settings_changes` for the fake, which runs the torrent, Undo
and settings machines, so the GUI can't drift from the engine's rules. The fake, the demo scenes
(`scenes.rs`) and the headless flags (`--snap`, `--tree`, `--script`) are the feature `headless`
(#778): on by default, for development, tests and CI; what users install is built without it
(`--no-default-features`, `scripts/package-*.sh`), where those flags say "not in this build" and exit.

## The model (`model.rs`, `model/`)

The main window's state, `Phantom` (the service connection, the list, the undo list), and what actions do to it. No drawing, and nothing from `views` but the `Screen` it holds for them.

`model/settings.rs`: the Settings window's state (its sheet, with at most one sheet over it, `Over`: a theme's editor, the App icon's or its Customize, opening one ending the other first, the App icon, the saved themes, the App icon: its choice and the images added, kept in `gui.json` as `app_icon` and `app_icon_images`) and what its controls do; each service setting declared once in `SERVICE` (its name, tab, control: a folder, a switch, or a field with what it shows and how its text reads as a change, and the palette's keywords), which the screen, the palette and the sheet's state all read, what a change does left to `settings_changes`;

`model/settings/service.rs`: the `SERVICE` table and the switches, a field's text read as a change, a change asked and its answer shown (the sending is the main window's, `model::send_setting`, which has the service).

`model/settings/app_icon.rs`: the App icon, its loader and render queue, its sheet's chips and pairs.

`model/settings/editor.rs`: the theme editor's rows, themes, color fields and `ColorPicker`, Restore Defaults.

`model/settings/themes.rs`: a saved theme applied (both halves, or one), a theme, the current theme's or a saved one's (`Target`), edited in the one theme sheet (on a saved one both windows show it meanwhile through `Looks`' preview; on the current theme its edits are the real settings), saved, replaced and deleted, each a change ⌘Z takes back whole. A disk short of space has no notice: its place is the rows it affects (`views/space.rs`, #209).

`model/picker.rs`: the folder picker's queue as a machine (#321): adds refused for want of a destination, asked about one at a time, first in first out.

`model/moving.rs`: Move to… (#24), one machine (`moving/machine.rs`, #788: the folder picker, the clash check, the dialogs, and the Moves waiting their turn, first in, first out): the Move sent, a clash answered in its dialog (`views/clash.rs`, drawn with `ui.dialog`; one clashing file at a time, the answers sent together by file index (#1332: `Round`); its choices explain themselves in Phantom's tooltip once the pointer rests on them; against another torrent's files it offers Show in list, which skips that torrent and selects the other, Cancel, and Rename… of the whole torrent), a failure told; a name the service finds taken asks again about that file.

`model/opening.rs`: Open and Reveal (#307, #126): which items a command hands the system (the selected torrents' locations, a torrent's files; a Reveal of what isn't there shows its folder), the dialog that asks before more than 10 are opened, which are streamed to a player (`Opening`), and how a failure is worded, one notice for all. No system call: that is `platform::Desktop`'s.

`model/recent.rs`: the last 5 folders Moves were sent into, newest first, kept in `gui.json`, which Move to ▸ and the palette offer.

`model/renaming.rs`: Rename… (#331): the field in the details pane's header, the name parsed as one a file can have (`proto::FileName`), the Rename sent.

`model/placing.rs`: Move to Folder… and a file's Rename… (#358): the field in a file's row, the folder browser over the torrent's folders (`views/folders.rs`: the folder it's in, a path bar, its folders as rows) with New Folder…, what the app knows can't be done before sending (`proto::layout`), the Place sent through Move's machine, whose clash dialog asks about each clashing file (#1332), the answer sent with the Place again.

`model/layout.rs`: the main window's layout rules as plain functions of its size (#33): which of the list's columns fit (in the person's order, hiding from the right end, never cut, never all), where a dragged column lands, how tall the details pane is (its content, up to its share, the room a short list leaves or the divider's height), and the columns' order, those hidden, the pane's height and tab kept in `gui.json`.

## Windows (`windows.rs`)

The two windows (#257), the main one and Settings, each with its own state, as Rune gives each window: a `Link` posts to the other what runs there, in order, before its next frame (a change made in Settings reaches the undo list; an answer reaches Settings); a `Window` brings one to the front or closes it; the looks are `Shared`, so a Tone change redraws both.

## Overlays (`overlay.rs`)

One overlay at a time: the status bar's notices popover, the menus, the clash dialog of a Move, the dialog of an Open of many, Move to Folder…'s browser and the command palette. Opening one closes the others, but the clash dialog, which it only hides till the others close; a clash dialog that comes closes the popover, a menu or the palette, and waits behind the open dialog.

## Notices (`notice.rs`, `bar/`)

`Notice`, a short line, a severity (a failure is an Error) and optionally names, a reason and buttons for the list, whose actions show their shortcut and, while off, say why when pressed (a Remove or Delete's Undo).

The status bar's notices: told once (an add, the settings reset, every failure: a batch is one error notice, its list as the view), each with a ×; conditions have no notice, they're shown where they belong while they hold (the machine's doc says how one with no such place would be kept); its `machine` decides them, what a click on the bar does, and whether their popover is open (Escape goes to it first). The bar shows the newest notice's line, its Undo if it's an action's, a pill with the count from two notices up, and ›; a click on it always opens a popover above it showing one notice at a time (a top row with ‹ › or ← → and Dismiss all when there are several, then the notice with its × on its own line), newest first, stopping at the ends; what's shown follows the notice, so one told elsewhere never moves it, and when it goes the next older one is shown. The popover is modal (focus in it while open, back after); it scrolls when the window is short. An Error is told like any notice and never opens the popover: it shows in the bar in the error color, and a click opens it. Told notices, errors included, are kept up to `MAX_TOLD` (50), the oldest dropped; a notice told while the popover is open leaves it on the one you're reading, and only the count grows; Dismiss all clears every one and closes it; ← → step with the focus inside, and × leaves the focus on ×.

## The details pane (`pane/`)

The details pane as a machine (Empty, Waiting, Showing, Switching): it draws only from one snapshot, and keeps the shown torrent, live, until the selected one's details come.

## Undo's list (`changes/`)

Undo (#221, #255): one list of the changes the app knows, in the order it learned of them (its own settings changes as they're made, another client's as the service lists them, and every Remove, Delete or Move to Trash: the app's own as it sends them, another client's as the snapshots' undo stack lists it), and which one ⌘Z takes, in the main window or in Settings, which hands its ⌘Z to the main window's list (`machine`), and what Edit ▸ Undo names: an app setting's (`gui.json`) it undoes itself from what it kept; a service setting's it asks the service to undo, which takes its own newest; a torrent action's it asks the service to undo, which takes the top of its stack. A setting's undo opens Settings at it, in front, and Settings shows it. The service never holds the app's settings.

## Commands (`commands.rs`)

Every command the app offers, each declared once (#33, #486): a `Decl` with its name, icon, keys, synonyms, `scope` (the windows and sheets it can appear in, as data), `when` (whether it can be done there: a part of the screen shown offering it, `Mounted`, then the selection and the service's actions) and `run`; graded per `Context` as `Offer::{Hidden, Disabled, Enabled}`. Four kinds: on the selected torrents, on the selected files, in the app, on Settings' Theme sheet. The row menu, the file menu, the command palette, the menu bar, the empty list, the tooltips and the keys (`shortcuts.rs`) read from it; a new command touches this file alone. `menu_bar.rs`: the menu bar as data, built from it and the app's state, and what a pick does. `model/palette.rs`: the command palette (⌘P) as a machine, and what it lists for its text, fuzzily.

## Drawing (`views/`, and the crate `kit`)

Screens: what's shown and which actions exist, drawn through `ui` (the crate [`kit`](../kit/src/lib.rs), by that name here); `Screen` (`Phantom::screen`): what only they keep between frames (the row under the pointer, the list's height and columns as drawn, the open submenus, where the focus is), which the model never reads, and the model calls nothing in them. `row_menu` and `file_menu`: the context menus of the selected torrents and files, from the command list; `palette`: the command palette, a style's screen slot (`Screens::palette`); `toolbar`: the band, laid out from the `Ends` alone, its two ends swapping with the window buttons' side; `main_menu`: the main menu (☰) off the Mac, the menu bar's menus from `menu_bar::build`, opened by a click, Alt or F10.

`kit`, the building blocks every screen draws with, from a look's tokens (a rune-kit `Kit`); `sheet`: a window's page, a card of rows, the Themes' rows and their chips (`half_chip`: a glyph over the half it stands for, no style name), the theme sheet (two columns, ☀ and ☾, drawn each in its half's look) and the App icon's sheet (Pairs, Icons, the added images); `blocks`: those a style can draw itself (icons, the progress bar, the mark, the button, the toggle: a switch or a checkbox, its value Phantom's), closures it builds from its theme half's settings, each resolved whole ([ADR 0004](../docs/adr/0004-themes-override-building-blocks.md)); `button`: a button's data; `text`: what a text is (`Role`), its size, cut and tone, which a style's slot draws and measures; `wiring`: what makes a block a control (key, press, Tab stop, accessibility, the flags), attached by the slot to all it returns or to a part ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)); `local`: an element's local state per window, and the spring helper on it.

## Styles and themes (`style/`, `settings.rs`)

Styles and themes ([ADR 0011](../docs/adr/0011-look-presets.md) and its amendment): the kit's `Style` trait (`kit::style`: given its settings and the look it builds on, a style builds a whole one, tokens and blocks), `AppStyle` (what only this app asks of a style: its App icon, the colors it gives App icons, a screen laid out anew), `icon` (the App icons with settings: what one declares and how a style colors it; `ghost`, `persona3`, `persona5`), `ThemeHalf::build` (hands every style Phantom to build on), `kit::style::setting` (typed descriptors: toggle, choice, color; values by key, a bad one reset and named), `theme` (the current `Theme` in `gui.json`, and `Looks`: the two resolved looks, a change rebuilding only its half, shared by both windows, and a preview shown over them while a saved theme's sheet is open, never kept), `saved` (the saved themes in `gui.json`, each repaired as the current one, named by its name in the reset notice; only Settings holds them), `phantom/` (the default style: Tone, its blocks, a file each, its icons), `standin` (a second style for the editor's two lists, compiled only into debug builds, never a release or a test build), `thieves/` (Persona 5: Phantom Thieves, begun: the app's adapter for the crate [`thieves`](../thieves/src/lib.rs), which puts Phantom's ghost into it and gives the App icons its colors; listed in every build, and in tests only through `begun()`, which the per-style tests also run), `reload/` (Persona 3: Full Moon and Persona 3: Dark Hour, begun too: one `Reload` given its look, its colors in one table, its sceneries shaders; [SPEC](../design/persona3/SPEC.md)). `gui/src/settings.rs`: `gui.json`, repaired at startup; `settings/file.rs`, the one place that reads a key of it and changes one afterwards (the App icon, the icon written, the theme), re-reading and writing it whole each time.

## Platform (`platform/`)

macOS integration: magnet links, files opened from Finder, `Desktop` (what the app asks of the desktop: open or reveal a path, find a player and play a file in it, look at the disk, open the privacy settings; `SystemDesktop` for each system, `Shown` for tests and headless runs; the rules over it are `model/opening.rs`'s), Open (an unfinished video to a player by URL, once the service has given one: `Opening`; `player.rs`'s `Native` is the system's part, its default app and handing it the URL: IINA or an app whose Info.plist declares `http` through AppKit, `player/appkit.rs`; on Linux the default app of the FreeDesktop specs, if it declares `http`, run by its `Exec`, `player/freedesktop.rs`; Windows has none) and Reveal in Finder, the App icon (choice and manifest resolved purely; AppKit sets the Dock and bundle icons; an Edit… drawing is drawn at each size and written to the bundle by a thread of its own), the menu bar (`menu_bar.rs` shows what `gui/src/menu_bar.rs` builds: Rune's custom items, and through `menu_bar/appkit.rs` the standard Edit items' wording and greying, keys shown only while their menu is open, and Help), the Settings window's size and place kept from one run to the next (AppKit's frame autosave). Linux: the app id and one GUI per data dir (`instance.rs`), and the Menu entry the GUI writes at launch (`desktop_entry.rs`). `band.rs`: the band seam, `WindowFrame`, one adapter per OS (the Mac's transparent titlebar; Linux's `App::titlebar`, GNOME's window buttons; Windows' a marked gap): the frame Rune gives the main window, where the window buttons are, whether the band has the main menu.

## Machines in the GUI

Reach for a state machine first, in the GUI too: the status bar's notices and the details pane are
machines that `decide` each event sent them, so how they're shown can change while delivery stays
the same.

## Tests

Tests in `tests/` go through `model` and the views against the fake service; `tests/generated.rs`
runs the GUI over generated sequences against a reference model (`PROPTEST_CASES` runs more).
