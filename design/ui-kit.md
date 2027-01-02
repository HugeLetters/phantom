# Phantom's UI kit (#87, #1012)

The small set of parts every screen is built from. A style draws each part once, and a screen is
a composition of parts: it lays parts out and gives them their data, and draws nothing of its own.

Today's code and the Persona 5 designs were made screen by screen and component by component, so the
same element is drawn, and designed, several times. The hovered or selected row is the clearest
case: it's drawn eight ways in Phantom, and the Persona 5 designs give it a different look in the
list, the menus and the tabs. This doc lists what exists ([inventory](#1-inventory)), groups it
into parts by role ([the kit](#2-the-kit)), lists the duplication ([duplication](#3-duplication)),
maps the work in flight onto the parts ([in-flight work](#4-in-flight-work-on-the-kit)), and
proposes how a style implements the kit and in what order design goes from here
([proposal](#5-proposal)).

Words: a **style** draws parts in **slots**, with **flags** and **wiring**
([GUI glossary](../gui/GLOSSARY.md), [ADR 0016 in #1304](https://github.com/HugeLetters/phantom/pull/1304)).
A **kit part** is one entry of the kit below. "Kit" alone would clash with rune-kit, whose `Kit`
holds the tokens and whose components (`Menu`, `Select`, `Table`…) Phantom wraps today; this doc
always says "kit part" for ours and "rune-kit" for theirs.

Surveyed at `origin/master` 1bbc8b1c8 (icon buttons since moved onto the Button, #1012), with the open PRs #1304, #1319–#1322 and the Persona 5
entries on the design desk.

## 1. Inventory

Every visual element of today's app, by screen, with the code that draws it. Paths under `views/`
and `style/` are in `gui/src/`. Where that's a slot's part in `kit/src/`, the kit holds its data and wiring, and
Phantom's drawing is the file of the part's name in `style/phantom/` (a text field's is `field.rs`).

### Main window

| Element | Drawn by | Notes |
|---|---|---|
| Window ground | `kit/src/lib.rs` `page` | `k.c.page`, edge to edge under the transparent titlebar |
| Band (toolbar) | `views/toolbar.rs`; its free room is a row that drags the window | link field, Add, Add file…, ☰ off the Mac |
| Link field | `kit/src/text_field.rs` (rune-kit `TextInput` + sheen + 1 pt outline inside on focus) | placeholder shortened to fit |
| Add (primary), Add file… | `kit/src/button.rs` (rune-kit `Button`, ring 2.5 pt out) | Add's "why it's off" is a note |
| Add's note | `kit/src/popover.rs` `note` → `refusal` | tooltip surface with the error icon |
| ☰ main menu button | `ui.button` with `Icon::Menu` (`views/main_menu.rs`) | Phantom: rune-kit `IconButton` |
| Main menu | `kit/src/menu.rs` `pull_down`: Phantom's own rows; slots `backdrop` (`Float::Menu`) and `highlight` (`lit_by_focus`) | submenus |
| Torrent list | `kit/src/table.rs` `table` (rune-kit `Table`, `TableStyle`) | rows' hover and selection are rune-kit's |
| Column header, sort mark | rune-kit `Table`; each title: slot `Blocks::column_title` (`kit/src/table.rs`), the mark an icon of the style's | Phantom: the title tinted on hover, `grip_active` while pressed or dragged |
| Cells: text, figures | `kit/src/text.rs` `Text` (Status, Value), `in_cell` | `Tone` picks the ink |
| Status with ⚠ | `kit/src/table.rs` `warned_text`; its sign: slot `Blocks::mark` (`kit/src/mark.rs`), 14 pt | short of space |
| Status with a reason | `views/table.rs` `explained` | Rune's help tooltip |
| Progress bar | slot `Blocks::progress_bar` (`kit/src/progress.rs`), from `views/progress.rs` | each status is one of the kit's ten (`Doing`) |
| Row toggle (▶ / ❚❚) | `kit/src/table.rs` `row_toggle`: the Button, `in_row` | Phantom: own hover and press colors |
| Row menu, file menu, columns menu | `kit/src/menu.rs` `context_menu(_subs)`, as the main menu | a greyed item's row takes the press that says why |
| Divider (list / details) | slot `Blocks::divider` (`kit/src/divider.rs`) | a grip |
| Details pane | `kit/src/lib.rs` `panel`; `views/details.rs` | |
| Name, renamed in place | `kit/src/text.rs` `Ui::text` (Title); slot `Blocks::field` (`kit/src/text_field.rs`) | a file's folder is the field's `prefix`; Phantom's in a row: accent line under the text |
| Files · Info tabs | slot `Blocks::segments`, tabs (`kit/src/segments.rs`) | underline in the accent |
| Files list | `kit/src/table.rs` `table` | as the torrent list |
| Info lines, paths | `kit/src/text.rs` (Detail, Value); `views/paths.rs` `path` | |
| Empty list, unavailable | `kit/src/empty.rs` `empty_state`, `unavailable_state` | the empty list's shortcuts: Keys among the sentence's words |
| Status bar | `views/status_bar.rs`: `mark` slot, Text (Name, Value) | |
| Newest notice | `views/status_bar.rs` `notices`: `notice_mark`, a sentence and a button, the words its label (`Button::build_in_label`) | the button: `.tiny().warning()`/`.error()`, `.icon_after(Icon::Into)`, the count its label. Phantom: the count in a pill, › beside it, under the pointer or a press the pill's tint stronger and › brighter, with no fill. Phantom Thieves: a plate |
| Notices popover | `kit/src/notice.rs` `notice_panel`: raised, tail, scrolls | |
| Notice mark, line, list | `kit/src/notice.rs` `notice_mark`; `views/notices.rs` `title`, `listing` | |
| ×, ‹, › | `ui.button` with an icon, muted, small (`views/status_bar.rs`) | Phantom: rune-kit `IconButton` |
| Undo, Show log, Try again | `kit/src/button.rs`, `.small()` | |
| Help tooltips (`.help`) | `kit/src/popover.rs` `help_look`: Rune draws them, or `kit/src/hover_tip.rs` in a look that draws its own (`Backdrop::draws_tips`) | |
| Explained tooltips | `kit/src/popover.rs` `explained`, `tooltip_below` | |

### Overlays over the main window

| Element | Drawn by | Notes |
|---|---|---|
| Command palette | `kit/src/palette.rs` `palette` | own panel; rows highlighted in `palette_selected` |
| Palette's field | `views/palette.rs` via `text_field` | |
| Palette headings, rows, values, places and keys | `kit/src/palette.rs` | the Text part: `Heading`, `Text`, a quiet `Value`, a small `Detail`, `Key` |
| Dialogs: clash, replace, open many | `kit/src/dialog.rs` `dialog`, `Choices`, `checkbox` | panel, scrim, × |
| × of a dialog | `kit/src/dialog.rs`: rune-kit `IconButton` with `k.glyph.close` | not the style's `Icon::Close` |
| Dialog text | `kit/src/text.rs` (Detail); `kit/src/dialog.rs` `dialog_names` | |
| Folder browser | `views/folders.rs` in a `dialog` | rows drawn in the view: `selected_fill`, `c.hover` |
| New Folder's field | `views/folders.rs` via `text_field` | |
| Refusals | `kit/src/popover.rs` `refusal`, `tooltip_under` | error icon + text |

### Settings window and its sheets

| Element | Drawn by | Notes |
|---|---|---|
| Window page | `kit/src/sheet.rs` `window_page`; its end under the tabs: slot `Blocks::page_cut` (`kit/src/page_cut.rs`) | `layer_01`; ends in a straight line |
| Tabs (General, Appearance…) | slot `Blocks::segments`, tabs (`kit/src/segments.rs`) | Phantom: rune-kit `SegmentedControl` |
| Cards of rows | `kit/src/sheet.rs` `card`, `joined_card`, `card_with_headers` | between rows the look's line or room (`Spacing::card_rows`); no room in a `joined_card`, whose rows are one list |
| Setting row and its notes | `kit/src/sheet.rs` `setting_row(_in, _under)`, `setting_note` | refused note in `danger.fg` |
| Section title (folds) | `kit/src/sheet.rs` `section_title` | one that folds is a Highlight (`Shape::Heading`) round its chevron and words alone, so its focus is the style's; its chevrons are the style's icons (`Folded`, `Unfolded`) |
| Group header | `kit/src/sheet.rs` `group_header`, `group_title` | the Text part: a small `Heading` |
| Switch | `kit/src/sheet.rs` `switch`, `sheet_switch` (rune-kit `Switch`) | |
| Segmented choice | slot `Blocks::segments` (`kit/src/segments.rs`, `choice`) | indicator slides on `motion.control` |
| Dropdown | `kit/src/sheet.rs` `dropdown`: the Button with `opens` (Phantom: rune-kit `Select`'s trigger) | its list is a menu |
| Color swatch | `kit/src/color_picker.rs` `color_swatch`: a headless Button round the Picture | Phantom rings one set by hand in the accent |
| Color popup | `kit/src/color_picker.rs`; its square and bar: slot `Blocks::picker` | sliders, hex field |
| Hex / OKLCH switch | `kit/src/color_picker.rs` `space_switch`: slot `Blocks::segments`, small | Phantom Thieves: its switch |
| Path (default folder) | `views/paths.rs` | folder or drive glyph |
| Look Preset rows, half chips | `kit/src/sheet.rs` `theme_row`, `kit/src/chip.rs` `half_chip`: the Button with a `picture` | in use (`selected`): Phantom puts a check in its corner |
| Editor sheet, App icon sheet | `kit/src/sheet.rs` `over_sheet` | the Surface's panel, the window's scrim |
| Halves (Light / Dark columns) | `kit/src/sheet.rs` `halves_*`, `half_heading` | |
| Join / Split | `kit/src/sheet.rs` `join_toggle` (small button) | |
| App icon list rows, + Add image… | `kit/src/sheet.rs` `list_row`, `list_add` | own hover, press and "lit" fill |
| App icon pictures | `kit/src/picture.rs` `picture` | a pair's halves split on the diagonal; beside the setting, with ☀ and ☾ |
| Icon chips | `kit/src/chip.rs` `icon_chip`: the Button with a `picture` | |

### Across the app

| Element | Drawn by |
|---|---|
| Icons (36) | `kit/src/icon.rs` `Icon`, slot `Blocks::icons` (each icon on its own) |
| rune-kit glyphs used directly | `k.glyph.close` (dialog ×), `Select` chevron |
| Focus rings | `kit/src/lib.rs` `ringed` (2 pt, 2.5 out), and per block: see [§3](#3-duplication) |
| How what scrolls ends: a fade, or a hard cut under the look's line (`Backdrop::cuts_scroll`) | `kit/src/scroll_fade.rs` `Ui::scroll_ends` |
| Motion | `k.motion.overlay` (dialog, palette, sheet), `k.motion.control` (choice indicator), rune-kit's own (menu, popovers, `Select`, `Switch`), Rune's color tween, `group_opacity` reveal (an App icon's ×) |

Outside the kit, as [ADR 0004](../docs/adr/0004-themes-override-building-blocks.md) already
says: the menu bar, the folder picker, the Dock icon and an App icon's own art.

## 2. The kit

Eighteen kit parts in seven groups, and a set of motion primitives. Each takes **variants as
parameters**, a small set per part, so things that look different but have one role are one part
(a primary and a secondary button are one Button with an emphasis). A style draws a part once and
reads the variant.

| # | Kit part | Variants (parameters) | States (flags) | Where it's used | Slot today |
|---|---|---|---|---|---|
| 1 | **Ground** | window: main, settings · panel: list, details, the status bar at the foot · card · row: a card's, joined to the others (first, last) · heading: among a theme's editor's rows · list header | — | both windows' backgrounds, under the band too · panel: the list, the details pane, the status bar · card, row, heading: Settings' · list header: under both lists' column titles | `backdrop` ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-backdrop)); where Settings' page ends under its tabs: `page_cut` ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-page-cut)) |
| 2 | **Surface** | level: float, modal, tip · tail: none, anchored (how far in) · size: small, regular, wide | opening, open, closing | float: menus, notices popover, dropdown lists · modal (over the window's one scrim): dialogs, sheets, palette · tip: help, explained and refusal tooltips | `surface`: dialogs and sheets ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-surface)); what floats is a `backdrop` (`Backing::Float`): the notices, the color picker, the menus, Phantom's own tooltips and refusals |
| 3 | **Highlight** | shape: row, item, tab, segment, heading (a section's title that folds) · several (the list selects several) · in a grid, or its place for one more · lit by the focus | hovered, selected, focused (the cursor), in use, off (no pressed: a highlight shows no press) | row: torrent list, files list, folder browser, App icon list · item: menus, palette, dropdown lists · tab: details tabs, settings tabs · segment: segmented choices · heading: the theme editor's "Every color" | #1320 `highlight` ([mapping](#highlight-mapped-1320)) |
| 4 | **Button** | emphasis: primary, secondary, quiet, destructive, warning, error · content: label, icon, picture (with its chip's side), or none of the Button's look (headless: round a preview, which is all there is to see) · size: regular, small, tiny (a count), in-row (its box; no Tab stop), inline (text in a line; no Tab stop) · width: fit, fill · after the label: a shortcut's keys or an icon · default · asks first (and whether it's asking now: then it's destructive, with its other label) · in a label: words beside it that hover and press it, which its slot isn't told | hovered, pressed, focused, off (with why), selected (a picture in use) | Add, Add file…, dialogs' and sheets' buttons, notice actions, Undo, Join/Split, ☰, ×, ‹, ›, the row toggle, the newest notice's count and ›, look chips, icon chips, color swatches (headless, round the Picture) | #1304 `button` |
| 5 | **Field** | frame: boxed, in place, bare · width · type: body, heading | focused, refused, empty (placeholder), off | link field, Rename in place (name), Rename… in a clash, New Folder, Move's name, palette search, settings' text and port fields, hex field, Save as… | #1321 `field` |
| 6 | **Toggle** | kind: switch, checkbox | on, hovered, pressed, focused, off | settings' switches, sheet switches, clash's checkbox | #1322 `toggle` |
| 7 | **Segments** | use: tabs, choice · fit: fit, fill | (per segment, through Highlight) focused | details tabs, settings tabs, segmented choices, Hex/OKLCH | `segments`, headless ([mapping](#segments-mapped-1320-1552)) |
| 8 | **Progress bar** | doing: running, moving, checking, sharing, queued, waiting, paused, done, unknown, failed · value: a fraction, no telling, nothing to measure yet | changing status (by its word) | torrent list, files list, details | `progress_bar` |
| 9 | **Mark** | shape: dot, glyph (✓ ⚠ ⛔ ⓘ) · tone · size | hovered (says why) | status dot, notice marks, ⚠ in the list, a refusal's error icon, setting notes | `mark`: the status dot, ⚠ after a status or before a line, and notice marks, from its shape, tone and whether it's live |
| 10 | **Rule** | kind: hairline, grip · on: ground, card, float | grip: hovered, dragging | tab bar's rule, card hairlines, popover and palette rules, a menu's separators, the divider | the divider: `divider` ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-divider)); every line between two groups (a menu's, a card's rows', a sheet's, the notices', a theme's halves'): `backdrop` (`Backing::Rule`); the line that cuts what scrolls: `backdrop` (`Backing::Cut`) |
| 11 | **Bar** | place: band (top), status bar (bottom), sheet header · side (free room) | — | toolbar band, status bar, settings' tab band | — |
| 12 | **Focus mark** | shape: the control's box, or a shape the slot hands it | focused | every control that takes Tab: buttons, fields, toggles, segments, chips, rows' cursor where a list selects several | — (focus is each slot's in ADR 0016) |
| 13 | **Text** | kind: title, heading, message, column, name, text, detail, value, status, key · size: small, regular, large · figures: free, equal, column · cut · tone: error, warning, off · quiet | — | every text a screen sets: [kinds](#text-what-it-is-not-how-it-looks); what's left off: [§3 text](#text) | `text` |
| 14 | **Icons** | the `Icon` list · size · tone | — | every glyph; rune-kit's glyphs move here | `icons` |
| 15 | **Speed** | tint: in, out, none while nothing goes that way · key: whose it is | — | the torrent list's Down and Up columns | `text` (`Role::Value`, tinted) |
| 16 | **Picture** | shows: one icon (and the Appearance it's of, where of one alone), a pair as one picture, none yet (the place for one more), a flat color · side: the list's place for it, or none (small, beside a value) | active (its row is hovered, has the keyboard or is chosen; one pressed itself: hovered) · one pressed itself: pressed, focused, what it opens showing · a color: by hand, Dark's | the App icon list, the App icon's row in Settings, Edit App icon, color swatches | `picture` ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-picture)) |
| 17 | **Keys** | a shortcut · on: the ground, off | — | menus, the command palette's rows; the empty list's hint; tooltips that list keys (the palette's magnifier, Add file…), in a look that draws its own tooltips; in Phantom's, Rune draws them | `text` (`Role::Key`, the shortcut whole) |
| 18 | **Scroll bar** | — | shown while there's more than fits | menus taller than their window, submenus and dropdown lists too (`Ui::scroll_bar`, `kit/src/scroll_bar.rs`); a look's thumb is painted under what scrolls, a lit row too | the thumb: `backdrop` (`Backing::ScrollThumb`), its width `Backdrop::scroll_thumb`; a look with none has rune-kit's bar. Where it lies, its length, the drag and the paging are the kit's and Rune's |
| — | **Motion primitives** | appear and leave (per Surface level), highlight move, press, value change, status change, list add and remove, reveal on hover | — | every part reads them; see [§5](#motion-primitives) | — (`k.motion`) |

### Grounds: what a part sits on

`ui` carries the ground it draws on (`kit/src/ground.rs`), and a part takes none as a parameter:

| `Ground` | What makes it |
|---|---|
| `Main` | the window itself: under the toolbar, Settings' tabs and headings |
| `Panel` | `ui.panel`: the list and the details pane, empty or not, and the status bar · `ui.card`: Settings' rows · a half of a theme's editor |
| `Secondary` | a dialog, a sheet |
| `Raised` | a popover, a menu, the command palette |
| `Slip` | a tooltip, a refusal, the command palette's search row |
| `Chosen` | a selected row, a list's chosen item |

- Whatever makes a ground hands its content its own `ui`: `ui.dialog(asks, |ui| …)`. Build the content
  with that one, not the window's.
- `ui.on(ground)` is that `ui`. A screen calls it only to say what a part it builds elsewhere really
  sits on (a table's cells on a selected row), never to pick a look.
- The status bar is a `Panel`. A style whose bar is of another color than its panels gives its inks there in `Grounds::foot`.
- A style gives the tokens of each ground in `Built::grounds`. A part that draws otherwise on one asks
  `ui.ground()`, never what color is under it.

`tests::grounds` holds every text and icon in the headless scenes to it, so a new surface needs a scene.
The Ground part of the table above draws the backgrounds of the first two, in a style's `backdrop` slot. So a style can tell
a heading straight on the window (Settings') from one on a float (the palette's).

### Text: what it is, not how it looks

A screen says what a text is, how large, how it's cut and in what tone, never a font or a color
(`kit/src/text.rs`):

```rust
ui.text(Role::Title, name).cut(Cut::Middle).room(room).build()
```

| `Role` | What it is | Where |
|---|---|---|
| `Title` | what all of the dialog, the sheet or the panel it's on is about; the ground says which | every Surface in Phantom's frame; the details pane's name |
| `Heading` | a section's title, over it; small: a group's inside a section | Settings' sections, the App icon's Pairs and Icons, the theme editor's sections and its groups ("Text", "Surfaces"), the palette's groups |
| `Message` | the one thing an area with nothing in it has to say; large: it fills the window's list | the empty and the unavailable list (large); the details pane's "No files yet" |
| `Column` | a list's column's title; quiet but for the one the list is sorted by | the torrent list, the Files list (`Ui::table`) |
| `Name` | a torrent's, an App icon's, the folder shown, the app's state | the torrent list, the App icon list, torrents to open, the folder browser's path bar, the status bar's "Connected" |
| `Text` | the plain text of a list or a form; large: a setting's name | the Files list, the folder browser's rows, files to open, settings' rows, tooltips, a color picker's warnings |
| `Detail` | what goes with something else; small: with an item of a dense list (the palette's places) | paths (`paths::path`), notes under settings, explanations in dialogs, captions, the Info tab, errors |
| `Value` | a figure | sizes, peers, ETA, priority, zoom, item counts, the totals, a notice's place |
| `Status` | what a torrent or a file is doing | the Status column; a file's "Too big", "Missing", "Doesn't match" |
| `Key` | a shortcut, whole, as the platform writes it; a style that draws its keys apart splits it with `keys_of` | menus, the palette's rows, a tooltip that lists keys |

A kit part's own texts (buttons, tabs, segments, checkbox lines, menus' labels, text fields and
placeholders, the progress number) are that part's.

A `Value`'s figures are `Free` (as any letters), `Equal` (`.figures()`: a number that changes) or
`Column` (`.column()`: numbers in a table's column; monospace in Phantom).

- **A style's slot** (`TextSlot`) sets a text from that and `ui.ground()`, and isn't told the screen. It
  draws (`draw`), measures (`measure`), and gives the face and ink of the text's plain form (`plain`),
  which a field opened over it types in.
- **Measuring is the part's.** A screen that lays out by a text's size asks `.width()`, `.height()` or
  `.is_cut()` of the same text it draws, never `rune::text::measure` with a font.
- **The part cuts** (`Cut`: at the end, in the middle, a path by whole segments), by the slot's own measure,
  to the `room` the screen gives; a slot gets what's left to show. With no room given the slot leaves the
  cut to Rune, in the text's box.
- **A value's figures and units can be told apart** (`with_units`: "756.0", " MiB"), and `Ui::in_parts` sets each in a face
  and ink of its own on one line, for a style that draws them so, as Phantom Thieves and Persona 3 Reload do.
- **A title is in the strong ink** (`text_strong`), and what's under it in the plain one (`text_base`): a notice's line over
  what it lists. Phantom and Phantom Thieves set both the same.
- **Capitals are a style's look for a kind** (Phantom Thieves' `Status`). A screen passes the text as
  it's written, and a screen reader hears it so, whole, however it's drawn or cut.
- **`.plain()`** is a text being typed over (Rename).
- A kind that's quieter than another (`Detail`) is so in the style's look for it; Phantom doesn't quiet it
  on a chosen row.
- **Off and quiet are said apart.** The tone `Muted` is a text that's off (a file's priority `Off`, a renamed
  file's folder, which can't be typed over). `.quiet()` is one beside what matters (the zoom, an item count, an
  ETA, an ordinary status); a `Detail` is so by its kind. Phantom draws both in Muted text.
- **A row that's off says so once.** What's in it is built with `ui.off(true)`, a flag beside the ground, since a
  row can be both chosen and off. Phantom's parts don't read it: only the word `Off` is grey there. Phantom
  Thieves greys the name, the size, the bar and its number.
- **A text that wraps with no room given** (a note under a setting, a warning) is wrapped by Rune in its
  box. A style that sets letters in different faces (Phantom Thieves' ransom letters) wraps those itself.

Not on the part ([§3](#text)) are the texts that fit no kind and those the part can't draw.

### Compositions, not parts

These are built from kit parts and need no slot of their own:

| Composition | Built from |
|---|---|
| Torrent list, files list | Highlight (row) + Text + Progress bar + Mark + Button (in-row toggle) + list header |
| List header | Ground (list header) + Text (column) + Icons (sort) + Rule (grip) |
| Menu (row, file, columns, main) | Surface (float) + Highlight (item) + Text (label, value, key) + Icons + Rule |
| Dropdown | Button (secondary, chevron) + the menu above |
| Command palette | Ground (`Backing::Float`, `Backing::Search`) + Field + Highlight (item) + Text (group, key) |
| Dialog | Surface (modal) + Text (title) + Button (× quiet icon; the choices) |
| Folder browser | Dialog + Highlight (row) + Field |
| Notices popover | Surface (float, anchored tail) + Mark + Text + Button |
| Newest notice in the status bar | Mark + Text + Button (tiny, of the worst's kind, › after its label), all in its label |
| Tooltip, note, refusal | Surface (tip) + Text + Mark (refusal: error) |
| Setting row | Text (text, detail) + a control + Mark for its note |
| Path | Text (detail) + Icons (folder, drive) |
| Empty state, unavailable | Text (message, detail) + Button |
| Look Preset row, halves | Text + Button (chips) + Rule |
| Color popup | Surface (float) + Field + Segments + two sliders (Phantom's only, see below) |

### Icon content

An icon-only button is the Button with `icon` (`ui.button(key, "").icon(Icon::Close)`), said for a
screen reader with `accessible`; its emphasis says how strong it rests. A sign a button writes as text
(× on an added App icon, zoom − +) keeps its label and names the icon too, so a style can draw either.

### Merged by variant

- **Buttons:** primary, secondary, text (`ghost`, `borderless`, `muted`), small, icon (☰, ×, ‹, ›),
  the row toggle, the notices' count and the chips are one Button: emphasis, content, size.
- **Surfaces:** menu, notices popover, dropdown list, dialog, sheet, palette and tooltip are one Surface: level, tail, size. The scrim under modal
  surfaces is the window's, one for all of them ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#the-layer-of-modals)).
- **Highlights:** list row, file row, folder row, App icon row, menu item, palette row, dropdown
  item, tab and segment are one Highlight: its shape.
- **Marks:** status dot, ✓ ⚠ ⛔ ⓘ and the refusal's icon are one Mark: shape and tone.
- **Fields:** link, rename in place, port, hex, New Folder, search are one Field: frame and width.
- **Tabs and segmented controls** are one Segments part: use (tabs or a choice). Settings' tabs are
  already a segmented control.
- **Notices, tooltips and popovers** are one Surface: the notices popover is `float` with a tail, a
  tooltip `tip`.

### Kept apart, and why

- **Toggle and Button:** they share wiring and flags (#1322 reuses the button's), but a toggle
  carries a value it shows at rest, and screen readers hear a checked state.
- **Highlight and Focus mark:** the highlight says which row is hovered or chosen; the focus mark
  says where the keys go. In a list that selects one, they are the same row, and the Highlight's
  `focused` flag draws it. Anywhere else they can both show at once.
- **Setting row and Highlight row:** a setting row is never hovered or selected; it's a layout of a
  label, a control and notes.
- **Progress bar and Mark:** the bar has a value and changes with it; a mark is a fixed sign.
- **Ground and Surface:** the ground is where a style puts its art (Phantom Thieves' halftone, Jose's
  sky with its moons), and the kit lays it out in the page: a window, a panel, a card, a row. A
  surface is over the page, and its style places its pieces.
- **The color popup's sliders** have no other use. They stay Phantom's and every style falls back
  to them.

## 3. Duplication

Where today's code draws one part in several ways. Most of these are why a Persona 5 part built for
one screen doesn't reach the others.

### Highlight: eight drawings, six colors

| Where | How | Color |
|---|---|---|
| Torrent list, files list | rune-kit `Table` | `TableStyle.selected`, rune-kit's hover |
| Folder browser | `views/folders.rs:247`, by hand in the view | `selected_fill`, `c.hover` |
| Palette | `kit/src/palette.rs:163` | `palette_selected`, its own token |
| Menus | rune-kit `Menu` | `surface_raised_hover` |
| Dropdown list | rune-kit `Select` | rune-kit's own |
| App icon list | `kit/src/sheet.rs` `list_row` | `tile_fill`, `tile_hover`, accent "lit" |
| Segmented choices | `kit/src/segments.rs`, rune-kit `SegmentedControl` | an indicator; `hover` + `pressed_over_hover` |
| Details tabs | `gui/src/style/phantom/segments.rs` | accent underline |

"In use" on a look chip and "set by hand" on a swatch are one check in the corner (`gui/src/style/phantom/chip.rs`): a ring
means the keyboard's focus alone (#1503).

### Focus: seven ways

| Ring | Where |
|---|---|
| 2 pt, 2.5 out | buttons, glyph buttons (`kit/src/lib.rs` `ringed`) |
| 2 pt, 2 out | + Add image… |
| 2 pt, 1 out | segments, chips, swatches, sliders, section titles that fold (`Shape::Heading`), App icon rows |
| 1 pt inside the edge | text fields (`kit/src/text_field.rs:114`) |
| an accent line under the text | a field in a row (`kit/src/text_field.rs` `in_row`) |
| none, the cursor's outline | lists (`no_focus_ring`; #1320 draws a 1 pt outline when several are selected) |
| rune-kit's own | switch, checkbox, dropdown, menu items |

### Controls

- **Two segmented controls** in Phantom: rune-kit `SegmentedControl` (Settings' tabs, which takes no
  Tab order) and the kit's `segments::choice`.
- **Two kinds of tabs** in Phantom: the details pane's underline and Settings' segmented control, one
  slot (`segments`).
- **`ghost()` and `borderless()`** set the same rune-kit variant (`kit/src/button.rs`).
- **Two ×:** a dialog's is its Surface's: in Phantom a rune-kit `IconButton` with `k.glyph.close`, regular
  size, in Phantom Thieves the rim's white corner; the notices'
  is the Button with `Icon::Close`, small. A style's `Icon::Close` never reaches the dialog.
- **Buttons drawn by hand** with their own hover and press: tiles (`hover`, `pressed_over_hover`), App icon rows (`tile_hover`). Phantom's in-row Button
  has a fourth recipe (`c.hover`, `c.pressed`).

### Surfaces

| Surface | Fill | Edge | Shadow | Corner | Scrim |
|---|---|---|---|---|---|
| Dialog | `dialog_fill` / `dialog_wash` | `dialog_edge` | rune-kit raised | lg | `c.scrim` |
| Sheet | `layer_01` | ring in `border_base` | none | md | `c.scrim` |
| Palette | `layer_01` | `border_on_page` | `elevation.overlay` | lg | none (catches presses) |
| Notices popover | `raised_fill` | `raised_edge` | `elevation.overlay` | lg | none |
| Menu, dropdown list | rune-kit `surface_raised` | rune-kit | rune-kit | rune-kit | none |
| Note, refusal | rune-kit raised | `border_on_page` | rune-kit | md | none |
| Help tooltip | `raised_fill` | `tooltip_edge` | `elevation.md` | md | — |
| Panel | `bg_base` | none | none | md | — |
| Card | `bg_base` | `border_on_page` | none | md | — |

The three modal surfaces (dialog, sheet, palette) differ in fill, edge, shadow and corner; the two
tooltips (Rune's help and Phantom's note) differ in edge and shadow.

### Marks and tones

- The error red is `tone_color(Error)` (`danger.icon`) everywhere but a refused setting's note,
  which is `danger.fg` (`kit/src/sheet.rs` `setting_row_in`).
- Four marks, four sizes: status dot 7 pt, notice mark 16, ⚠ in a cell 14, refusal's icon in its
  line.

### Rules

`border_weak` (tab bar, card hairlines, divider grip), `border_muted` (palette, popover and menu
rules), and a mix of both looks' `border_base` across a theme's editor's halves. The style draws
those between groups as `Backing::Rule`.

### Text

The [Text part](#text-what-it-is-not-how-it-looks)'s kinds cover what screens set. Not on it:

| Text | Why |
|---|---|
| A refusal under a theme editor's row | the danger foreground ink; the part's error tone is the danger icon's |
| A [`Sentence`](../gui/src/views/sentences.rs): notices' lines, the unavailable list's hint, an unreachable path's line | the names and paths in it are cut apart |
| The notices' count | a Button's label |
| The title Phantom Thieves' own Surface draws | the style's own |

A shortcut's face differs by part: `small_medium` dimmed in menus, `small_medium` in `text_faint` in the
palette, `text_xsmall` at `HINT_INK` in a button.

The App icon list's names are cut by Rune in their box. The part can't take that over with Phantom's
picture unchanged: where the two cut in the middle, Rune keeps the extra letter at the start and
`shorten_middle` at the end. Phantom Thieves' ransom names are cut by Rune too: the letters after the
boxed one are one rich text, which gives way in its box.

### Icons

Two glyphs bypass the style's icons: the dialog's × and the dropdown's chevron. rune-kit draws them from the style's tokens
(`glyph.close`, `glyph.chevron_down`, `glyph.chevron_up`), so a style redraws them there, as Jose's shop does with its own icons.

The sort mark is two icons, `SortAscending` and `SortDescending`: `ui.table` hands them to rune-kit's table in place of
its own chevrons, in the same 14-point box, so a style's mark moves no title. Phantom's are the kit's.
A column is never narrower than its header: the title in the look's own letters, the cell's padding and, where it sorts, the
mark, all inside the column (`Ui::titled`, which `Ui::table` applies to every column). It's the least a drag leaves it, and a
column's width too where that's more than its own.

A sign among words (↓ ↑ → › ▸ ☀ ☾ ◐) is an icon, never a letter (`kit/src/signs.rs`, #1434): `ui.signed` draws a
line with its signs as the look's icons, `signed_size` measures it, and `ui.sign` is one alone. The words
keep the letter for screen readers, the CLI and Copy. A `Value`, a `Sentence`, the palette's rows, and a menu
item go through it. Tooltips and the system's menus take letters only.

### Motion

Only modal surfaces share a timing (`motion.overlay`). Menus, popovers, dropdown lists, the switch and
rune-kit's segmented control move as rune-kit moves them; a segmented choice's indicator alone uses
`motion.control`. A row added is there at once; one removed
fades out where it was, then its gap closes, as Rune has it. A style can have both come from the right and go
back there instead (`Built::row_motion`), as Phantom Thieves does.

## 4. In-flight work on the kit

### Which PR and which design defines which part

| Kit part | Code (PRs, `blocks.rs`) | Design (desk) |
|---|---|---|
| Ground | `backdrop` slot | SPEC: ground and window (both styles) |
| Surface | — | dialog `7608d4f8` (round 2 `1abb1d5e`), menu panel `abdb5816`, popover `866a207c`, tooltip `e91c773f` |
| Highlight | #1320 `highlight`: every Phantom use but settings tabs, menus since #1012 ([mapping](#highlight-mapped-1320)) | row `774a1711`, menu hover row `abdb5816`, tabs `b77e16b5` |
| Button | #1304 `button`; #1319 rune-kit hand-out | `2287c94d`, `762e3d0a` (focus 1a–1f, text buttons 3a–3f), `5b287655` |
| Field | #1321 `field` | `e02e41f2`; off: `36ef2689`, `45bca106` |
| Toggle | #1322 `toggle` | `d24f21ad` |
| Segments | `segments` slot | tabs `b77e16b5`; a choice of two in Phantom Thieves is its switch: `a8162383` |
| Progress bar | `progress_bar` slot | `03bc628c`, `3af0ae86`, `746a62a8`; SPEC |
| Mark | `mark` slot | ⚠ `2f682739`; SPEC (status bar, footer) |
| Rule, Bar | — | SPEC (toolbar, status bar) |
| Focus mark | each slot draws its own (ADR 0016) | button 1a–1f, field, toggle, tabs, row's cyan shard |
| Text | `text` slot: nine kinds | SPEC: type, per style |
| Icons | `icons` slot | the folder icon, noted on #1012 |
| Motion | `ui.local`, `ui.spring`, `ui.clock` (#1304), `ui.turning` (a background's loop), `ui.with_exit` (a way out), whose numbers a drawing binds to or reads (`Amount`), `ui.spare` (how much of a frame's time is to spare, for what gives way), `ui.canvas_on_beat` (what a style's own canvas loops, on the same beat); ADR 0010 | each entry's own open, close and hover motion |

What ADR 0016 brings becomes the kit's shared machinery, not a part: slots, flags, wiring, local
state, `reach`, the rune-kit hand-out (#1319). Of `blocks.rs`: `progress_bar` and `mark` are
parts 8 and 9; `tab` became Highlight's `tab` shape (#1320); `tab_bar` became `segments` (#1552); `band` and `keys`
are gone (#1552); `field_focus` folded into Field (#1413), which draws a row's frame on `Ground::Chosen`; `icons` stays.

### Highlight, mapped (#1320)

Every Phantom use of a highlight goes through `ui.highlight(key, shape)` and the look's
`highlight` slot, which goes by the shape, what it sits on and what kind of a list it's in, never the screen
([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)). Phantom's own draws
each use as before the kit, with the unifications the user chose (`742bb9fb`):
- one hover, eased in and out, on every row, item and segment: `Colors::row_hover`, the window's
  Hover in Light and Text at 5% in Dark (the palette's item under the pointer too);
- one chosen fill: the palette's highlighted item in the lists' selected fill;
- a segment's pick slides, on the Hex switch too;
- the App icon rows keep their tiles.

| Use | Code | Shape · ground |
|---|---|---|
| Torrent list | `views/table.rs` | row · Panel, several |
| Files list | `views/details.rs` | row · Panel, several |
| Folder browser | `views/folders.rs` | row · Secondary |
| App icon list | `kit/src/sheet.rs` `list_row` | row · Secondary, in a grid, in use; its last, vacant |
| Command palette | `kit/src/palette.rs` | item · Raised |
| Menus, a dropdown's list | `kit/src/menu.rs` | item · Raised, lit by the focus, in use |
| Details tabs | `gui/src/style/phantom/segments.rs` (was the `tab` slot) | tab · Panel |
| Segmented choice | `kit/src/segments.rs` `choice`, its indicator too | segment · Panel, slides |
| Hex's sRGB / P3 | `kit/src/segments.rs` `choice`, small | segment · Raised, slides |

Settings' tabs are the segments slot's (below).

A highlight shows **no press** in any style: the `pressed` flag is gone (`b78475dc`). What sits on a
chosen highlight takes the style's ink there ([`Chosen`](#grounds-what-a-part-sits-on)): Phantom
sets none, Phantom Thieves paper on its red band.

**What's in a highlight knows what it's doing.** Any part built in one, of any shape, can ask its `Ui` (`Ui::within`): the flags
are those the highlight slot gets, and all off outside one. The kit hands them down: `build` to its content, and `Ui::rows`,
which makes a table's rows and cells from one description of the row, to the cells. A style can so set a selected row's words in
another ink where the keys are, or a name under the pointer. No screen passes them.

A list's mark (a style's selection bar) slides from row to row where the style says so (`Blocks::slides`), and the screen
says only `nth(list, index)`; the kit moves it and draws a passed row's content twice, divided at the mark's edge
([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)).

A highlight may draw past its list's edges, where a look leaves room there (`Spacing::list_bleed`). Phantom Thieves
leaves 5 points, over its panel's black, for the right end of a table's red band alone: the last column's text lies
whole on it, and the band keeps inside its panel (the user, `f0072e7c`). With room, every list reaches that
far past its edges, and Phantom's lists are laid out and clipped as before:
- the torrent list and the Files list (tables) reach past their panel, an empty column each side, and
  the panel no longer clips; the room is part of each row, which tells its slot how much it has
  (`HighlightData::bleed`). A table's column is at least its cells' padding wide (20 points), so
  the room column is that wide (`Ui::table_room`), past the window's edge where the room is
  narrower, and the drawing reaches no further than the room (`HighlightData::room`). A look whose rows
  step (`Spacing::row_step`) has that much more in the right one, for them to step into, and each row tells its slot
  (`HighlightData::end_room`). `Ui::table` adds
  both columns, to the header and the rows alike, so a title lies over its column;
- the palette, the folder browser and a conflict's files (`Ui::list_room`) widen their scrolling list past its
  parent, their rows padded in as far so they stay put; the room is outside the rows, which tell their slot
  (`HighlightData::room`), so the pointer there is on none. On a dialog the room is a length of its own (`Spacing::dialog_bleed`, by
  `Ui::list_reach`): 12 points in Phantom Thieves, which keeps at least that much grey round its body.

Phantom Thieves' keyboard mark is a cyan shard pointing at the row or the item (the user,
`61155e8c`); on a tab or a segment, a thin cyan sliver along its foot (the user, `4db16bef` for tabs,
`2f6e5a27` for both).

### Segments, mapped (#1320, #1552)

Tabs and a choice of a value are one headless part with one slot (ADR 0016, *Segments*): the screen
gives `ui.segments(key, label, words, selected)`, `.tabs()` for tabs, and `.on_pick`; the
`SegmentsWiring` puts each segment's key, role, focus and pick on what the style draws, and the
look's `segments` slot draws the whole row, so a style can slide one slab between the segments.

| Use | Code | On, and drawn in Phantom |
|---|---|---|
| Settings' pages, tabs | `views/settings.rs` | the window: rune-kit's `SegmentedControl`, handed the picks |
| Details pane's Files and Info, tabs | `views/details.rs` | a panel: each a Highlight's tab, an accent line, a hairline |
| Settings' choices | `views/settings.rs` | the kit's `segments::choice`: each a Highlight's segment, the pick an indicator |
| The color popup's sRGB and P3 | `kit/src/color_picker.rs` | the same, small: as tall as the field |

Phantom Thieves draws each tab as a Highlight's tab: the tab picked wipes its red slab in from the
left as the one left wipes its own out, its label in paper (the user chose the wipe over one sliding
slab, `fc196a2b`). A choice of exactly two is its switch, one control (`SegmentsWiring::one`); of
three or more, the kit's drawing, lit by its Highlight.

### Where the designs disagree on one part

**Highlight, Phantom Thieves:**
- list row hover: red shard, zigzag, 8 pt step-in (`774a1711`);
- menu hover: the red band with its wedge (`abdb5816` option 1), which is the list's *selected* look, and is drawn by it (#1012);
- tab hover: a zigzag; tab selected: the red slab (`b77e16b5`).

**Highlight, Jose's shop:**
- list row hover: the flag at 25% (SPEC);
- menu hover: the full lemon flag wiping in (`abdb5816` option 1); the user's answer asks it to
  match the list's: "same way to highlight a hovered/focused row";
- tab selected: the swaying flag (`b77e16b5`).

**Focus mark, Phantom Thieves:** four looks for one thing. A cyan shard on the list's cursor
(`774a1711`), a cyan rectangle on tabs (`b77e16b5`), a cyan copy under a field, toggle or button
(`e02e41f2`, `d24f21ad`, `762e3d0a` 1a), and a cyan cut outline on the dialog's default button
(`7608d4f8`, which is `762e3d0a` 1d). Jose's shop has a lemon glow (proposed) and a lemon
rectangle (tabs).

**Surface:** Phantom Thieves' dialog is two grey slabs in an off-white rim, the title on a white bar and
the × in the rim's corner ([SPEC](persona5/SPEC.md), Dialog; rounds 1–10 from `7608d4f8`); the menu, popover and tooltip recommend the black torn sheet (`7608d4f8` option
1's). Jose's shop's dialog is a glass board with a cream rim; its menu, popover and tooltip are the
list's lemon-rimmed glass, and the user calls the plain navy "boring" in the menu entry.

**Motion:** appear takes 0.38 s (dialog), 0.28 (popover), 0.22 (menu), 0.16 (tooltip); leave 0.22,
0.12, 0.1, 0.12. Each was picked per entry, not as one scale.

**Marks:** one sign used for different meanings. Jose's crescent is Paused (SPEC), a ⚠ option
(`2f682739` 2) and a Moving option (`03bc628c` 2, which the entry flags). Phantom Thieves' red
burst is a Done option, a ⚠ option and a status change option. Cyan is both Moving and focus in
Phantom Thieves.

**Button, text role:** `762e3d0a` recommends letters at rest with the slab on hover (3b), while the
dialog and popover renders draw Cancel and Show in Files as full slabs.

## 5. Proposal

### The kit knows nothing of Phantom

Decided (the user, 2026-12-27, [#1552](https://github.com/HugeLetters/phantom/issues/1552)): the kit
is a package of its own, the workspace's crate [`kit`](../kit/src/lib.rs), and Phantom Thieves is another, `thieves`, on
top, so that an app other than Phantom can use them. So the kit must not know Phantom: none of its crates, screens, paths or sentences, and no
style's name. What it needs, Phantom hands in as plain data: a tooltip's words short and whole (`Said`), a button's words as
an element, and, as a window is set up, how to tell whether the app is in front and how the system is powered
(`Locals::follow_front`, `follow_power`), and when its frames came to the screen (`follow_spare`). A style draws with the kit and Rune alone; what a style is, is the kit's
too (`kit::style`). What only Phantom asks of one (its App icon, a screen laid out anew) isn't: it's
`AppStyle`, in `gui/src/style/mod.rs`, which gui implements for each style.
Phantom's own drawings are a style like any other, in `gui/src/style/phantom/`, a file per part.
The compiler holds the kit to it, and `scripts/check-style-seam.sh` the styles and the names, with no exceptions.

### How a style implements the kit

1. **One slot per kit part**, the style's or its parent's as a whole. A whole style builds on kit's neutral basis
   (tokens, lengths, and the plain mark) and takes nothing from the parent it's handed; the parent,
   the app's own look, is for a style that is only partly drawn, whose slot may draw some of its cases as the parent
   does. A style in a crate of its own must be whole, and depends on `kit` and Rune only. What belongs to the app and
   not the look (a mascot as the status mark, the App icon's colors) the app's adapter for that style puts in its slot
   ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md#what-a-style-builds-on)). `Blocks` has one
   field per part in §2; a slot takes the part's data (its variants), its flags, and its wiring or
   editor ([ADR 0016](https://github.com/HugeLetters/phantom/pull/1304)).
2. **A slot reads the variant.** A style that wants a primary button to differ draws it from
   `emphasis`; it never gets a second slot for it. New variants are added to the part, for every
   style, when a screen needs one, as an icon is today.
3. **Compositions draw through the parts.** Phantom's menu, palette, dialog and lists call
   `ui.highlight`, `ui.surface`, `ui.button`… and nothing else. A style that draws only Highlight
   then changes every list, menu, tab and segment at once, while Phantom still lays them out.
4. **What that changes in ADR 0004:** "a block never mixes two styles' geometry" holds per part, not
   per screen. A Phantom menu drawn with Phantom Thieves' Surface and Highlight is the point. An
   amendment says so.
5. **Focus is one part a slot calls.** Each control slot calls `ui.focus_mark(shape)` with its own
   outline, so a style draws focus once; a slot may still draw its own where its shape needs it
   (ADR 0016 keeps that freedom). Highlight's `focused` flag (the cursor) is drawn to match.
6. **Parts inside a highlight get its flags.** Text, a Progress bar or an in-row Button inside a
   selected row are told so (`on a highlight`), so a style can turn the name's ink, as Jose's black
   name on the lemon flag and Phantom Thieves' inverted letter need. `row_toggle`'s `strong` is the
   first case of this today; `blocks.rs`'s note on "selection as a progress input" is the second.

### Motion primitives

Each part's slot moves as it likes (ADR 0010, `ui.spring`), but the timings are named once per style
and read by every part:

| Primitive | Read by |
|---|---|
| appear, leave (per Surface level: tip, float, modal) | Surface |
| highlight move (hover in and out, select, deselect) | Highlight, Segments |
| press | Button, Toggle, Highlight |
| value change | Toggle, Segments' indicator |
| status change | Progress bar, Mark |
| list add and remove | lists (none today) |
| reveal on hover | an App icon row's ×, the in-row toggle |

Then a style's open and close times form one scale, not one per entry.

### Order of design work

1. **Kit parts first, each designed once per style** with all its variants on one sheet: the
   Highlight in its four shapes, the Surface at its five levels, the Focus mark on a button, a field,
   a segment and a row.
2. **Then screens, checked as compositions:** the main window, a dialog, the palette, a menu over the
   list, Settings, rendered from the parts. A screen that looks wrong is fixed in a part or a variant,
   not on the screen.
3. **Order of parts**, the most shared first: Highlight, Surface, Focus mark; then Button, Field,
   Toggle (in flight); then Segments, Mark, Progress bar; then Text roles, Rule, Bar, Ground.

### Desk threads to fold

| Fold into | Threads |
|---|---|
| **Highlight** | row `774a1711`, the menu's hover row in `abdb5816`, tabs `b77e16b5` |
| **Surface** | dialog `7608d4f8` / `1abb1d5e`, the menu panel in `abdb5816`, popover `866a207c`, tooltip `e91c773f` |
| **Focus mark** | button focus 1a–1f in `762e3d0a`, field `e02e41f2`'s focus, toggle `d24f21ad`'s focus, tabs' focus |
| **Mark** | ⚠ `2f682739`, with the signs of `03bc628c` and `3af0ae86` checked against it |

The rest stay as they are: Button (`762e3d0a`, `5b287655`), Toggle (`d24f21ad` A/B), Progress bar
(`03bc628c`, `3af0ae86`, `746a62a8`).

### How far to go

- **A. The kit doc only.** This doc steers design; code changes come part by part as P5 needs them.
  Cheapest. The palette, folder browser, menus and Settings stay Phantom-drawn inside a P5 style until
  someone builds their slot.
- **B. The kit, then Phantom's own screens moved onto it, before more P5 work.** Every screen goes
  through the sixteen parts, with Phantom's look kept or unified (a desk question per unification:
  one highlight color, one focus ring, one modal surface). The menus, dropdown list, segmented control
  and tables stop using rune-kit's own drawing, which is the large part. P5 waits weeks.
- **C. The kit now; each part's refactor done when its P5 part is built** (recommended). The PR that
  builds a part's P5 slot moves *every* Phantom use of that part onto it: the Highlight PR takes the
  torrent and files lists, the folder browser, the palette, the App icon list, menu items and tabs.
  Phantom's stills stay the same, or the PR lists what it unifies. #1320 becomes that Highlight PR
  (its `row` slot gains the `shape` variant) before it merges. P5 keeps moving, and nothing is
  refactored that no style draws yet.
