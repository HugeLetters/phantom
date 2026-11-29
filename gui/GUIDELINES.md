# GUI guidelines

How the app must look and read. What its words mean is in [GLOSSARY.md](GLOSSARY.md). A rule names
what enforces it; where the code differs from a ruling, the line says so. When the user corrects the
GUI's wording or behaviour, the PR that applies it adds the rule here.

## Wording

- **What happens, not why.** The window says what happens, never why Phantom is designed that way.
  A dialog asks its question in its title and names what each choice does in that choice's
  tooltip. A notice does the same: a Remove says no word of its files.
- **"…" asks first.** It ends a command's label only when the command needs more input before
  acting (Edit…, Save as…, Add…, Move to…), never one that acts at once (Apply, Delete). Enforced:
  `an_ellipsis_ends_only_a_command_that_asks_first` in `gui/src/commands.rs`.
- **US spelling:** "color", "gray", "behavior".
- **Case:** menu titles in title case; buttons and the window's own menus in sentence case.
- **Undo titles keep "Change …":** a setting's is "Undo Port Change" (`display::undo_change`); a
  Look Preset's names the act ("Undo Apply Evening", `display::undo_named`). Titles are built in
  `menu_title` (`gui/src/changes/mod.rs`).
- **Words come from `client::display`**, one place for every line the GUI and the CLI share.
- **A connection state that won't change by itself says so plainly and offers the one action that
  moves it; never a progress word ("Restarting…") with no end.** A service that won't go ends in
  "Another Phantom is still running" with Try again. Enforced:
  `a_wrong_connection_offers_its_button_after_its_words` in `gui/src/tests/notices.rs` (the words
  and their button) and `a_service_that_wont_go_is_told_to_quit_then_stuck` in
  `client/src/machine/tests.rs` (the link gets there, and stops).

## Layout

- **A name or label is shown whole somewhere you can reach.** Where it's the only place the text
  appears, it's never cut or shortened: it wraps, and a path or a link wraps whole on a line of
  its own. Enforced: `gui/src/tests/settings/fit.rs` (Settings and the Look sheet, at every width,
  both Tones), `notice_actions.rs` (paths and reasons in the notice list), `moving.rs` (a clash's
  path), `tooltips.rs`. A compact view may cut with "…" when the full text is one step away: a
  table cell has its tooltip (`ui/table.rs`), the palette's labels theirs (`ui/palette.rs`), a
  dropdown's trigger its open menu.
- **A notice's line fits whole in the status bar** at the 640 pt minimum width; the totals give
  way first (`views/status_bar.rs`). Anything from outside (paths, names, errors) goes in the list.
- **Settings rows** put their controls after the label; where they don't fit, the row is compact,
  then stacked. A segmented control never cuts: too long even stacked, it becomes a dropdown, which
  never stacks (`tests/settings/fit.rs`).
- **A tooltip is neutral**, the same in Light and Dark, never the error color (`ui/popover.rs`).

## Platforms

Off macOS the app says what that platform says (`shortcuts.rs`, `client::display::reveal`):

| macOS | elsewhere |
|-------|-----------|
| ⌘ | Ctrl |
| Remove: ⌫ | Remove: Delete |
| Delete: ⌘⌫ | Delete: Ctrl+Delete (Backspace is only text's) |
| Reveal in Finder | Show in Files |

## Sheets and windows

- **One sheet over Settings at a time**; opening one ends the open one (#567, #568). Not yet
  enforced on master: #567 (open) makes it one state, `Over`, with a test for it, and #568 asks
  whether Save as… ends too.
- **The Look sheet** (a Look Preset's editor) and **Customize** (the App icon's): **only Done
  keeps** their changes (the Look sheet's as one undo step). Every other way they end discards, as
  Cancel does and leaving no step for ⌘Z: Cancel, Esc, ⌘W, closing Settings, ⌘Q (`gui.json` keeps
  the look from before; the next launch shows it) and going elsewhere (a tab or App icon… from the
  palette, another sheet or preset opening). Restore Defaults is a footer button
  (`tests/settings/restore.rs`).
  Pinned by `tests/settings/saves.rs`: `cmd_w_with_the_look_sheet_open_discards_its_changes`,
  `quitting_with_the_look_sheet_open_keeps_nothing`,
  `the_look_sheet_leaves_one_undo_step_on_done_and_none_otherwise`,
  `going_elsewhere_with_the_look_sheet_open_discards_its_changes`,
  `the_customize_sheet_keeps_on_done_only` and
  `going_elsewhere_with_the_customize_sheet_open_discards_its_changes`; the generated model in
  `tests/settings.rs` reaches ⌘W and the palette's places (`Step::PaletteTab`, `PaletteAppIcon`).
- **⌘W closes the front-most thing**: a sheet over Settings first (discarding, except the App
  icon's), then, pressed again, Settings. Pinned by `a_second_cmd_w_closes_settings_after_the_look_sheet`.
- **The App icon's sheet** keeps its picks when closed by Esc or ⌘W, as one undo step
  (`changes/session.rs`).

## Palette

- **Every command is declared once**, in `gui/src/commands.rs`; the menu bar, the menus, the palette,
  tooltips and keys read that declaration.
- **Recent comes first** when nothing is typed (`RECENT` in `model/palette.rs`).
  *The code differs:* Recent holds 3 entries, not 10.
- **Ten rows show at a time** (`VISIBLE_ROWS` in `ui/palette.rs`); the rest scroll.
  *The code differs:* ten is the panel's height, not a cap on the entries.
