# Command palette: settings and every screen's controls (#434)

Design only, for review. Today ⌘P (#33) lists the commands for the selection: the selected
torrents', the selected files', then the app's. This adds Settings and its controls, so that
"Tone" or "Keep awake" is a few keys away from the main window. ⌘P stays the shortcut: it's
the palette's already, and ⌘, still opens Settings.

## An entry

Each row of the palette is an **entry**:

```rust
struct Entry {
    name: String,            // "Corners", "Pause", "Appearance"
    keywords: &'static [&'static str], // "radius", "rounded": matched, never shown
    place: Option<String>,   // where it lives, muted after the name: "Appearance ▸ Edit… ▸ Details"
    kind: Kind,
}
enum Kind {
    Action(Command),         // today's commands: Pause, Move to…, Add file…, Undo …
    Setting(SettingRef),     // a service setting or a style setting; its value shows on the right
    Place(Place),            // Settings, a tab (General, Network, Appearance), the theme sheet (Edit…)
}
```

## Finding

- Typing splits into words, each matching the name (as today), a keyword or the section (a word's
  start); every word must match. Name matches rank over keyword matches (`palette::matching`).
  Among equal matches, more typed words that begin the name rank first ("the": Themes), before more
  whole words ("the" in "files to the Trash"). Then the name of fewer words ranks first ("info": Show
  Info), and names of as many keep the order they're listed in with nothing typed.
- Today's groups stay (the torrent's name, "2 files", "Phantom"), plus **Settings**. While typing,
  the group with the best match comes first, so "tone" puts Settings on top; with nothing typed,
  the order is today's.
- With nothing typed, **Recent** comes first: the last 3 settings or places picked. Actions
  don't go into Recent: the selection already lists them.
- An entry may have **trigger words**: it's listed only once one of them is typed (below), but for
  Recent, which lists what was last picked either way. Every torrent but the one selected alone is a
  group after all the others, its name the trigger (#1669).
- Settings match more strictly than commands: each letter starts a word or follows the one before
  it. Otherwise "tone" also finds "Stop seeding after" (see the still).

## What picking does

| Kind | Return |
|---|---|
| Action | runs it (today) |
| Place | opens Settings there; Edit… opens the theme sheet on the current theme |
| Setting, on/off (Keep awake, UPnP) | flips it now; the status bar says "Keep awake: On", with Undo |
| Themes | lists the saved themes in the palette; Return applies one |

Themes' choices end with **Show in Settings**, which opens the Settings window at the themes.

A change from the palette is the same **Settings change** as the one in Settings: one undo step,
the same status bar wording, and Settings shows it live if it's open. If the theme sheet is open
on a saved theme, a style setting from the palette still changes the current theme; the
sheet's preview is unchanged.

## Previewing a theme

- A theme in Themes' choices is previewed in both windows once its row was the picked or pointed-at one for 1.5 s
  (`PREVIEW_AFTER`). Moving on starts the wait again, and what's shown stays until it's over (#1816).
- Opening the list previews nothing, however long its first row is highlighted: nobody picked it yet. ↑, ↓, typing or the
  pointer moving onto a row starts the wait.
- Return applies at once. Escape, leaving the list and closing the palette put the look back at once.
- The pointer counts once it moves over a row: one that comes under it while it rests (the list opens there, is scrolled, or
  another look has other rows there) starts no wait, so one theme doesn't preview the next. From then on the pointer's row goes
  before the highlighted one. Off the list, what's shown stays until a key is pressed.
- In another look the rows may be taller. The list stays about where it was scrolled, and the picked row whole in view if it
  was.

## Keyboard

- ↑ ↓ move (wrapping round), Return picks. ⌘Return does nothing.
- Escape goes back one level: from a setting's choices to the list, with the typed text back;
  from the list, closes.
- ⇧Return runs an action, an on/off flip or a Choice's option like Return, but the palette stays
  open with its field empty and the list back at the top level (Recent first), so the next command
  can be typed at once. Its notice (with Undo) still shows, and ⌘Z takes each run back, newest
  first. A pick that opens something (a place, Rename…, a setting's choices, Show in Settings)
  leaves the palette as Return does.
- Tab does nothing new: the focus stays in the field, as today.
- In the choices, typing filters them ("ro" → Round).

## VoiceOver

- The field is labelled "Commands and settings". Each row reads its name, value and place:
  "Corners, Small, Appearance, Edit…, Details". A Choice setting adds "has choices".
- Entering a setting's choices says "Corners, 3 choices", and the current one is a selected
  option. Group headings stay headings, as today.
- The status bar's notice after a change is announced, as notices are today.

## Where entries come from

Nothing is a hand-kept list in the palette. Each source declares its entries once, and both the
palette and its screen read the same declaration:

```
gui/src/commands.rs        # Actions: each declared once (Decl), with its scope and when
kit/src/style/setting.rs   # Theme settings: Setting { key, label, kind, section } + keywords
gui/src/model/settings.rs  # Service settings: one table { key, label, tab, control } replacing
                           #   the Switch / Row / tab_of matches; the Settings view draws from it
gui/src/model/palette.rs   # gathers them (the registry); Places from Tab::ALL and the sheets
```

A theme's own settings have no rows: the palette takes you to the theme's editor.

## What's listed at once, and in Settings (#434, question 4; #1685)

⌘P in Settings opens the same palette, from the same registry. A window gives the palette only a
`Host` (its context, its commands, how acting is done there); the entries, their filtering,
ranking, keys and picking are one body of code.

The user's rule (2026-12-29, #1685):

- **Listed at once:** what acts on what's selected or current, or on the app as a whole. The app's
  commands work from Settings too. Themes and the current theme's editor are current things.
- **Listed once a trigger word is typed:** one of a set (a tab of the details, a page, a priority,
  another torrent, a saved theme), an on or off setting, a button of the page or sheet in front. Any one
  of an entry's triggers is enough. A torrent's and a saved theme's is its name, matched anywhere in it;
  the others' are their name and keywords, matched from a word's start. A trigger forgives no typos.
- **Not listed:** controls inside an editor. ⌘P takes you to the editor.

| Where | At once | Only after typing |
|---|---|---|
| Main window, the selected torrent | its commands | the details' tabs not in sight; other torrents by name |
| Main window, the selected file | its commands | its priorities |
| Main window and Settings, the app | Add file…, Undo, Dismiss all, Sort by…, Torrent list columns…, Zoom In, Zoom Out, Actual Size, Themes, Edit… (the current theme's), App icon… | |
| Main window | Settings… | |
| Main window and Settings | | General, Network, Appearance; Keep awake, UPnP; Edit ‹saved theme›… |
| Settings | | Save as…, Edit App icon… (Appearance) |
| A theme's or the App icon's sheet | the app's commands that don't close it | Done, Cancel, Restore Defaults, Add image… |

```rust
struct Scope { windows: &[Which], sheets: &[Sheet], triggered_by_name: bool }   // on every entry, as data
enum Sheet { Closed, Theme, AppIcon, Customize }                    // what's open over Settings
// a command's Decl also has when: Option<fn(&Context, C) -> bool>; offer() grades Hidden | Disabled | Enabled
fn entries(host) -> Vec<Entry>   // registry(host) in its scope here, commands Enabled (#486)
```

An entry that would replace a sheet (a theme's editor drops its changes on closing) has only
`Sheet::Closed` in its scope, so neither window offers it while one's open: the main window reads
what's open over Settings from what Settings tells it. Themes' choices have no
Show in Settings there, as showing the themes would close the sheet. Sort by… and Torrent list columns… take the focus to the main window.

`gui/src/tests/palette_places.rs` names everything each place lists, at once and once typed.

Return acts in every window. With nothing typed: Recent, then this window's context (the tab shown, under its name),
then everything else. A flip in Settings has no notice (there's no status bar there): the control
shows it, and ⌘Z takes it back.

## Out of scope

- Typing a value in the palette (port, speed limits, a color's hex): Settings has the field.
- A saved theme's Delete, and the App icon's choices.
- Changing a style's own declarations, other than adding keywords.

## Open questions

1. **A theme setting whose halves differ (Tone is Light in ☀ and Dark in ☾ by default): what
   does the palette change?** *Recommendation:* one entry per half while the row is split
   ("Tone ☀ Light", "Tone ☾ Dark") and one entry for both while it's joined, as the theme sheet
   shows it. The prototype sets both halves, which turns a split Tone into one value.
2. **Should an on/off setting flip at once on Return, or list On and Off first?**
   *Recommendation:* flip at once, with a notice that has Undo. It takes one key, and ⌘Z takes it
   back.
3. **Should Recent survive quitting?** *Recommendation:* no, keep it in memory only. Keeping it
   would add a value to `gui.json` for little gain.
4. **Should ⌘P work in the Settings window too?** Yes, with the same list less the selection's
   commands: it helps reach a color deep in Every color. Built in a follow-up (see above).

## Prototype (branch `434-palette-design`, not for merge)

The stills and GIFs come from a throwaway change marked `PROTOTYPE (#434)` in
`gui/src/model/palette.rs`, `gui/src/views/palette.rs` and `kit/src/palette.rs`. These parts
are faked:

- Recent is a fixed list (Corners, Keep awake, Tone).
- Keep awake never reaches the service: it's a flag in the palette, with a notice that has no
  Undo. UPnP always reads On.
- A theme change from the palette sets both halves and isn't an undo step.
- The service settings' names are typed in the palette, not read from a shared table.
- Show in Settings makes the control first in Tab order (the existing undo path), and the GIF
  presses Tab to show the focus ring. The real version would focus the control directly.
- The ranking change, the stricter settings matching and keywords aren't built, and there are no
  tests.
