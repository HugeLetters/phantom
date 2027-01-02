# Persona 5 themes: the spec

What each element of Phantom's two Persona 5 themes looks like and how it moves, as settled on
PR #128 (issue #11):
- **Persona 5: Phantom Thieves**, the red, black and white theme after the game's menus;
- **Persona 5: Jose's shop**, the blue and yellow theme after the shop in the game.

In this text they're Phantom Thieves and Jose's shop.

This text is the reference for both, with the stills and clips in [reference/](reference/).
The sketches that drew the designs are at the git tag `persona5-sketches`.

Sizes are in points, at a 960 × 600 window: the toolbar is 34 high, a list row 36, the
status bar 26, the window padding 12. Times are in seconds.

## Shared by both themes

### State as eased amounts

Every interactive element is drawn from a few amounts, 0–1, each easing on its own spring toward
what the current state wants. It is never drawn per state. Any change of state then animates
from wherever the element is, and no transition is written for a pair of states.

| element | amounts | springs (ω rad/s, ζ) |
|---|---|---|
| button | hovered, pressed, disabled | hover in 17, 0.62 (a slight overshoot); hover out 16, 1; press 24, 1; disabled 13, 1 |
| list row | hovered (pressed counts), selected | hover 22, 1; selecting 20, 0.55 (overshoots); deselecting 30, 1 |

- **Never swap drawings:** an element keeps the same parts at every state, faded or moved by the
  amounts. Swapping one drawing for another shows as a cross-fade, a double image.
- **Never blend through low contrast:** where text and its ground swap colors (red letters on
  paper becoming paper letters on red), the change moves as a wipe across the element, each side
  in its own colors.
  - **Exception, a list row's progress number:** the number and its block change at once, in the frame
    the row is selected or deselected (the user, 2026-12-24). A wipe there would tie the row's
    highlight to the progress bar's insides.

### Progress

- **The pill shows the report.** The percentage shows the client's latest number, unsmoothed.
  Where there's none it shows "??" (never "—"). Each theme colours it its own way:

  | number | Phantom Thieves | Jose's shop |
  |---|---|---|
  | normal status | black | the row's text colour |
  | unknown ("??": fetching, waiting for drive, unchecked) | grey | grey |
  | error (always "??") | red | red |
  | any status, on a selected row | off-white | the row's text colour; errors stay red |
- **One block width for every row:** the measured width of "100%" in the number's face, plus 5
  points each side (and the Phantom Thieves block's 5-point slant). It isn't a fixed number, so a
  wider face can't overflow it. The bar stays 86 points long: a wider block widens the column, it
  doesn't shorten the bar.
- **The bar follows the reports smoothly:**
  - **Speed:** it estimates the speed as the median of the last three steps.
  - **Target:** it carries on at that speed for at most one report interval past the last report.
  - **Following:** it follows that target on a critically damped spring (ω 6), so a big jump or
    drop closes in about half a second by itself.
  - **Bound:** it never moves against the latest report's direction; when it gets ahead, it waits.
- **Any status, any value:** every status's bar works as a general bar from 0 to 100. At 0 a bar
  shows its smallest stub. Fetching is the exception: at 0 it means "no value yet", with "??" and
  no fill.

#### Which bar a status takes

Six designs; no status has a bar of its own, but Done in Phantom Thieves
([its finish line](#progress-bars), the user, 2026-12-27). Elsewhere a full Done takes Downloading's,
standing still. A bar standing still is the same drawing with its animation stopped.

**The bar follows the status shown, nothing else** (the user, 2026-12-30): a paused torrent that shows Waiting to move
has Waiting to move's bar.

| bar | running | standing still |
|---|---|---|
| Downloading | Downloading, Moving (what's copied) | Done (not full), Waiting to move |
| Seeding | Seeding | |
| Checking | Checking | |
| Paused | | Paused |
| Fetching | Fetching info, Waiting for drive | Unchecked |
| Error | Error, Missing files, Files don't match, Destination unavailable | |

In Phantom Thieves a file that's all there while its torrent still downloads takes the Seeding bar.

The four errors have no number, and each theme draws their bar where its design looks best: Phantom
Thieves at 0 (the smallest stub), Jose's shop full, its stripes cut by the round end. On a selected
row every bar and number block is drawn as the theme draws any selected one; no status is an
exception.

#### A bar changing status

0.32 s, starting in the frame the status changes. The status word switches in that frame. The number
switches when the new bar shows. Neither has an effect of its own.

- **Phantom Thieves:** a shutter on the bar only: the old bar closes to a line (0.16 s), the new
  one opens from it (0.16 s), evenly. The number switches at the line. A change to Done has no
  shutter ([Progress bars](#progress-bars)). The open shutter is just the
  bar and its shadow, not the row's height, so it moves from its first frame.
- **Jose's shop:** a crossfade on one track, which stays as it is: the old fill fades out (1 − k²)
  while the new one fades in (1 − (1 − k)²), so the two never thin out half way. The number
  switches as it starts.

### The list

- **On open** the list is simply there: no cascade.
- **A torrent added** slides its row in while the rows below make room (0.25 s).
- **A torrent removed** slides its row out (0.3 s), then the rows below close the gap (0.25 s).
- **Scrolling:** in Phantom Thieves no fade: its panels (2026-12-25 and 26) cut the rows along their uneven rim.
  So does what scrolls in a dialog, a sheet or the notices (2026-12-28, `cut` in `thieves/src/backdrop.rs`): it
  ends at an off-white line that climbs to the right, 1.6 thick at one end and 3.8 at the other, a little past the rows on both
  sides. It's there only while 7 points or more are hidden past it, at once as the tabs' line is. A menu's rows are cut by the panel's own rim, and it has a [scroll bar](#floating).
  Jose's shop still has the first design's, over the last 30 points at the list's top and bottom.
- **Multi-select:** each selected row gets its own band, the same as a single selection.

### Not yet designed

- The footer's connection states beyond Jose's shop's moon.

## Persona 5: Phantom Thieves

### Ground and window

Settled on the desk (2026-12-25) and drawn by the app (`thieves/src/backdrop.rs`); the sketch's
starburst, its cut window corners and the torn sheet round the list are gone. Colours are in
[Colors](#colors).

- **Poster:** behind each window: a dark red wall with two broad cuts a shade deeper, an off-white shard
  down the middle with a thin strip of it to its left, and a black shard at the right, covered in
  dark stars, the only part that moves.
- **Stars** (`thieves/src/stars.rs`): many, overlapping, each a small solid star inside nested outlines
  that end at its neighbours' edges.
  - **Brightness:** four greys hard to tell apart; next to no neighbours share one.
  - **Motion:** the outlines travel out from the star's middle, in half of the stars in to it, for ever. One takes
    5.93 s to reach the next one's place, half the game's speed, and they're drawn 15 times a second.
  - **Still:** in a window that isn't the active one, is hidden or covered whole, and while the theme
    [saves power](#power-saving), they stop where they are and go on from there. Under Reduce Motion they're the still picture, each
    star solid in its middle.
  - **Resized,** the window uncovers stars and moves none: they're counted from its top right corner.
  - **Drawn only where they show:** in the gaps between the panes, the status bar and the window's sides. For half a
    second after one of those moves, they're drawn under it too, so no gap opens black.
- **No text straight on it.** A heading there (Settings') lies on a slanted off-white plate over a black shadow,
  a line ("Reading the settings…") on a black plate.
- **Panels** (the list, the details pane): black [paper](#paper) at raggedness 1.6, in an off-white rim over a thin
  black line, 6.5 to 9 points of the poster left at the window's sides. The list's top edge falls to the right, away
  from the toolbar's buttons. The two are torn from one sheet: the details' top is the other side of the list's foot,
  so the gap is as wide all along. Rows are cut along the bent foot, whose rim lies over them.
- **Status bar:** a black band out to the window's sides and foot, its rim one unbroken line that falls gently
  from left to right, with no step (the user, 2026-12-28).
- **Settings' rows:** a black plate each in the same rim, cut on the slant, a little different for each.
- **A list's rows** (Settings ▸ Appearance: Current theme, the saved themes and Save as…'s line) have no plates of
  their own (the user, 2026-12-31: "all rows as equals"). They lie on one black field, each as far in as the others
  and as tall, their columns in line. Its sides lean as a plate's and step back at every row, so they're toothed; the
  rim runs round the outside only, and the list's grey line (`#333333`) lies between two rows. Other rows (General,
  Network), cards of one row and the theme editor keep a plate each. So do Edit App icon's. With the theme in both
  halves a plate runs across them.
- **Settings' tabs:** a black plate each, stepping up and down in one off-white edge, with no line between two.
  The one shown is red. On a panel (Files and Info) tabs have no plate and no line under them.
- **Settings scrolled:** rows go under the tabs and are cut along a slanted edge that comes out of the tabs to both sides
  of the window (`thieves/src/page_cut.rs`). It falls away on the left (0.022, 8 points at most) and
  climbs on the right (0.072, 25 at most). Above it the rows are erased, at every scroll position, and the window's
  own poster shows, its stars with it: at rest nothing reaches it, so it isn't seen.
- **The line along it:** off-white, 3.2 thick, with a hard black shadow 2 to the right and 3.4 below. At the top of the page
  there's none. Once the page is scrolled 7 points the whole line is there, and under 5 it's gone, both at once: no movement
  (the user, 2026-12-26: "lets try line appearing immediately").
- **The details pane's name:** black ransom letters on a slanted off-white plate, which reaches past them and
  takes no room.

### Names

A setting of the theme (the user, #1514): how a torrent's name, the details pane's name, the App icon's name and the
folder's in the folder browser are set.

- **Ransom** (the default): [ransom letters](#type).
- **Inverted only:** the plain face, with the one inverted letter ransom letters have, so switching doesn't move it.
- **Plain:** the plain face, with no cut-out letter.

Widths, cuts and "…" go by what's drawn. Titles, column headings, buttons and the status bar's "Connected" keep their
letters whatever it says.

### Motion

A setting of the theme (#1514), the same as Phantom's own: **Follow Reduce Motion** (the default), **On** or **Off**.
On moves although the system reduces motion, Off lands everything at once although it doesn't, and every *Reduce
Motion* in this spec goes by it.

### Power saving

A setting of the theme (the user, #1439): **On battery** (the default), **Always** or **Never**. It's separate from
Motion: what either says stands still, stands still.

- **On battery** saves while the charger isn't connected, or while the system's own power saving is on (Low Power Mode,
  the Power Saver profile). It switches over as soon as that changes. A system that says neither never saves.
- **Never** goes on moving in Low Power Mode too.
- **While it saves,** what never stops stands still: the stars, the star of a torrent short of space, a bar's stripes and arrows, the slivers on a selected
  row, a button's drift under the pointer, the hatch behind a dialog. A bar is at its last number, with no glide.
- **Behind another app** (the user, 2026-12-26), whatever the setting says, the same stands where it is, and goes on
  from there once Phantom is in front. It's the app that counts, not which of its windows has the keys. Numbers and
  bars still follow the torrent, with no glide.
- **Short reactions** keep moving: a hover, a press, a dialog opening, a bar changing status.

### Paper

One sheet for the panes, the command palette and the notices (the user's pick, 2026-12-25;
`thieves/src/paper.rs`). Dialogs and Settings' sheets aren't paper:
they're [slabs](#dialog).

- **Edge:** straight sides that wander, a bend about every 36 points, in an even off-white rim of 3 points.
- **Raggedness,** its one number, is how deep the bends are: at 1 an edge wanders over 1.4 points, whatever the
  sheet's size. Notices 1, the palette and the panes 1.6.
- **Resized,** it uncovers bends and moves none: they're counted from the end that stays put, the list's from its top
  left, the details' up from the foot.

### Floating

What floats over the page (`thieves/src/float.rs`; numbers from the approved sketch).

- **Menu** (`abdb5816` option 1), a submenu and a dropdown's list too: a straight black panel, its top left and
  bottom right corners cut by 10 points, in a 2.5-point off-white rim, over a black shadow at 70%, 7 right and 6 down.
  6 points of room over the first row and under the last; a separator is a thin off-white line at 30%, 10 points in from the
  sides and slanted by about 2.
  - **The lit row**, the one with the focus, whether a key or the pointer moved it there, wears the list's selected band
    (`p5-popups-r1`), all of it: its point 16 points out of the panel's left edge, its end about 12 out of the right. So does
    a row whose submenu is open. The band's sliver stands still here.
  - Ticks and submenu arrows are red, off-white on the band. A greyed item is grey all over, with no strike.
  - **Shortcuts** are a [button's](#buttons) red chips, a key each, a quarter larger: 75% of the text beside them. On the band
    they're black, on a greyed item grey (the user, 2026-12-20).
  - **Scroll bar** (the user's pick of two, 2026-12-28), while the menu is taller than its window: an off-white slip of paper
    6 points wide with its ends on the slant, no track, inside the panel 3 points from its edge and under the lit row, whose band covers it. At least
    24 long. The rows leave it 6 points. It takes the pointer 14 points in from the edge.
  - It grows out of its top left corner in 0.22 s; a submenu slides 14 points out over its item in 0.14, from the item's side:
    one with no room on the right opens to the left and slides leftward. Both fade away in 0.12, a submenu sliding back.

- **Popover** (`866a207c` option 1): the [paper](#paper) at raggedness 1, over a hard black shadow 8 right and 7 down.
  The notices' has a tail to the bar, 32 points wide and 18 long, in the same rim, its tip over the mark of the bar's notice, and grows up from it; the color
  picker's has none.
- **Slip** (`a8304e36`, with no pointer), under a control for a tooltip, every `.help` too, or a refusal: off-white, torn every 9 points
  by up to 1.4, tilted 0.03 rad up to the right, over a hard black shadow 3 off. Black text; a refusal's error sign is
  the only thing red on it. Its words wrap at 340 points, a `.help`'s
  where the window ends; one wider than 400 lies flatter, so its end rises no more than 12.
  - **Signs** in Phantom's own words (`▸`, `☀`, `☾`) are its icons, as in the rest of its sentences (#1597).
  - **Keys** a tooltip lists are a menu's red chips (the user, 2026-12-27), 6 points after
    their line's words: the command palette's magnifier (a line per key) and Add file…, whose "(⇧⌘A)" they replace.
    A screen reader hears the words, the same as in Phantom.
- **Coming:** the popover pops out of its tail from 0.6 of its size in 0.28 s, past it and back; the slip drops 6
  points and turns from 0.09 rad in 0.26 s. Both fade in over 0.06 s.
- **Going:** both fade in 0.12 s, the popover shrinking by 6 %. What was scrolled in one (a menu and the palette too) stays
  where it was as it goes. With Reduce Motion they come and go at once.

### Command palette

The [paper](#paper) at raggedness 1.6, under a tilted search bar (the user's pick, `488f6fb8`, option 2 of round 3;
`thieves/src/float.rs`):

- **Search bar:** the [text field's](#text-field) slab, 36 points tall and 17 wider than the sheet each side, tilted
  0.012 rad up to the right with its text, over the focused field's cyan copy. It has no field in it: the slab is the
  field. Text at 15.5 points in the rows' face.
- **Sheet:** its top edge is behind the bar, and its hard shadow, 9 right and 8 down, lets a fifth of the page through.
- **Headings** on off-white strips 23 points tall, cut on a slant, as the lists' column titles, each in a line as tall as
  a row.
- **Rows** as the torrent list's selected one: the red band with its wedge, past the row's ends into the sheet's room.
  Names 14 points, places 12, all off-white: grey means Off. Shortcuts are a [menu's](#floating) chips.
- **Coming:** the bar slides 46 points in from the left in 0.13 s, past its place and back; the sheet drops from behind
  it in 0.17 s, 0.02 s later. Nothing of the sheet shows over the bar.
- **Going:** the sheet goes back up in 0.09 s, the bar 30 points to the left in 0.11 s. With Reduce Motion both come
  and go at once.

### Divider

The gap between the list and the details pane (the user's pick, 2026-12-25; `thieves/src/divider.rs`):

- **At rest** it shows the poster, nothing else.
- **Under the pointer,** anywhere a press would start the drag: a slanted black plate in the gap's middle, in an
  off-white rim, with an arrow up and one down, and the button's cyan and red copies behind it. It fades in and
  out on a spring of 24 rad/s without overshoot, and turns round from where it is.
- **Dragged,** the plate is red, and stays wherever the pointer goes. The arrow of a way it can't go further is dim.
- **Reduce Motion:** it's there or not, at once.

### Details pane

It slaps in (the user, 2026-12-26; `gui/src/views/pane_motion.rs`). The pane and the divider move as one piece,
and the list's foot rides on them.

- **Coming:** up from the status bar, leaning about its lower left corner by up to 0.045 rad. It straightens as it
  rises and lands a little past its place (a spring of 27 rad/s, damping 0.78).
- **Going:** down under the window's foot, leaning again as it goes, faster and with no overshoot (34, 1).
- **The list:** the selected row stays in sight: the rows go up with the foot where it would cover that row.
- **At once:** under Reduce Motion, and for another torrent while the pane is open.

### Colors

Seven main colors; every other color is worked out from one of them (`thieves/src/palette.rs`). Only the primary can be
changed, in the theme's **Primary color** setting (the user, #1690). Wherever this spec says red, it means the primary, and the
reds it gives by value are what they come to with the default. But what's wrong or takes something away is the default's red
whatever the primary (the user, #1690): a green Delete warns of nothing.

| main color | value |
|---|---|
| primary | `#e60012`, or what's set |
| black | `#0b0b0b` |
| paper | `#f4f2ec` |
| dialogs' grey | `#424242` |
| cyan | `#3fe0f0` |
| pink | `#ff5ec4` |
| warning yellow | `#ffd400` |

| shade | with the default |
|---|---|
| **of the primary:** deep red | `#a8000c` |
| poster red, its shade | `#8a0009`, `#720007` |
| **of paper:** poster off-white | `#e4e1da` |
| star lines, four | `#33302f`, `#383534`, `#3e3b39`, `#44403f` |
| **of the default red, whatever the primary:** error text on black, on a dialog, on paper | `#ff4a55`, `#ff9aa0`, `#dc0011` |
| destructive slab, its hatch, the hatch pressed | `#c8000f`, `#8a0a12`, `#e3c4bf` |

- **A shade** keeps its place beside its main color, in OKLab: the same share of the way to white or to black, the same
  proportion of its strength, and the same turn in hue. With the default it's the value above, exactly.
- **Ink on the primary** is paper, or black where paper has under 3.2:1. A row's letters and a shortcut's are white in place
  of paper.
- **The primary as letters or a mark** keeps 4:1 with the black or the paper it's on: where it doesn't,
  it gets lighter on black until it does, and darker on paper until it has 6:1. Error text keeps 4.5:1.
- **Near black,** the chosen row's band gets lighter until it shows on the black (1.6:1) and on a
  dialog's grey. The poster keeps a least lightness, its shadows darker than its wall. The setting's swatch shows the color as it was set.
- **Unchanged by the primary,** as their meaning is fixed: the cyan and the pink of the speeds, the warning yellow, and
  the red of what's wrong or takes something away: error text and signs, a failed bar, a refused field's copy, the status
  bar's lost ghost, and Delete and Replace with their hatch, copy and shortcut chip. The strike over what's off is no
  warning, and follows the primary.

### Type

- **Ransom lettering** for dialog titles, buttons, column and section headings, an empty area's message, and names (torrents,
  App icons, the folder shown: as [Names](#names) says) and the connection state. The first letter is large in Besley, some vowels
  are small in Besley, a few letters take another face, and one letter (never the first) is set
  inverted in a box. The rest is Nunito Bold in names and Jost Heavy in titles and headings. The
  letters are picked from the whole text, so a name looks the same cut or whole, on every launch.
  Besley has no Cyrillic, so Jost stands in; Japanese takes only the box; right-to-left text is plain.
  The message of an area that fills the list is 36 points, so that the longest (*An older Phantom service won't stop*) is as large
  as the others in a usual window; smaller where one line of it has no room, 56 points in from each side of the window.
- **A heading's plate:** straight on the window, a dialog or a sheet a heading is black on a slanted off-white plate over a
  black shadow (Settings' Themes, the App icon sheet's Pairs and Icons). On a panel it's off-white with no plate.
- **Plain** (Nunito Bold): paths, tabs, files, folders, setting names, checkbox lines, and any text
  being typed over.
- **Status:** slanted heavy capitals (Jost). An error is red.
- **Figures:** slanted heavy Jost, tabular, with a small upright unit.
- **Colour:** full off-white, and white on the red selected row. Grey means Off only.
- **Faces:** the three the app bundles (`thieves/src/fonts`): Besley Black, Nunito Bold
  and Jost Heavy.

### Buttons

- **Rest:**
  - **Primary (Add):** a paper slab with red letters.
  - **Secondary:** a black slab with paper letters.
  - **Both:** cut on the slant, over a black shadow. The letters keep 2.5 points clear of the slanted sides, hovered too: where a
    label is too wide for its slab's slant, that side leans less.
- **Hover:**
  - **Face:** the slab morphs into a living slab whose corners drift, 4 points in from the box.
    It keeps its own colors.
  - **Copies:** cyan and red copies slide out from behind it.
  - **Pose:** it swells to 106.4% and tilts 1.8 to 5 degrees, fresh each activation.
  - **Shadow:** fades out.
- **Press:** a red slab wipes in from the right over the face, the letters turning paper on its
  side of the wipe. The button shrinks to 92%. Release wipes it back out to the right.
- **Reduce Motion:** nothing moves: the hover, the press and the focus are there at once, a text button's and a
  dropdown's too.
- **Disabled:** the idle look greyed out and struck through in red: the face, rim, shadow and
  ransom letters turn the off grey, and a deep red stroke (`#a8000c`, 3.6 points, no edge) runs over them on
  the slant, past the slab's ends. Changed from the deep red face under a hatch by the user's
  pick (desk 2fe194ec).
- **Off grey:** one for every control that's off: each colour's lightness pulled toward mid-grey
  and its hue gone but for a slight lean to red (paper comes out `rgb(174, 172, 172)`). The lean
  keeps it from looking green beside the red strike (desk 45bca106).
- **Text only (Show all, Dismiss all):** just the ransom letters, in the text colour or its muted
  one, with no slab.
  - **Hover:** red letters over the list's red zigzag, which thickens while pressed.
  - **Focus:** a cyan tape cut on the slant under the letters.
  - **Disabled:** the letters at half strength under a deep red strike (`#a8000c`, 2 points).
  - **On the style's red**, hover and disabled change colours, nothing else:
    - **Hover:** light letters turn black, dark ones paper, and the zigzag with them. The shortcut
      hint's chips turn black.
    - **Disabled:** solid pale grey letters (`#d1cfca`) under a black strike, the hint's chips in
      the off grey of black.
- **Inline (a folder in Move to Folder…'s path):** plain small text, as the line it's in, not ransom
  letters: they'd move the line. At rest it's in the muted text colour.
  - **Hover:** the letters take the full off-white, as the current folder's name, over the text-only
    button's red zigzag. They don't turn red.
  - **Press:** the same, with the zigzag thicker.

- **Destructive (Replace, and a saved theme's Delete while it asks for the second press):** a brighter deep red slab (`#c8000f`) under a hatch (`#8a0a12`) that runs
  a little past its edges, with no rim and no shadow. Its letters are paper, the boxed one deep red
  on paper. Hovered, its copies are paper and red; pressed, it wipes to paper with deep red letters
  (desk 8d7cc379).

- **Tiny (the status bar's count of notices):** a plate: a small button's slab, its face 16 points high and leaning at rest,
  its label in the heavy slanted figures. White with black, whatever its emphasis.
  - **Hover, press and focus:** a small button's.
- **An icon after the label** (the notice's ›), in any size.
- **Warning and error:** a warning is the warning yellow with black, an error white with the deep red. Any slab may be.

- **Icon buttons** (☰, a row's Pause and Resume, a notice's ‹ › ×, the × on an added app icon,
  Show in Files, zoom − +), after the user's pick (desk 7e92397a):
  - **Rest:** only the icon. Zoom − + keep the slab, as a text button does.
  - **Hover, press and focus:** the text button's slab, black under paper, grows out from behind
    the icon.
  - **Disabled:** the icon greys under a deep red strike (`#a8000c`), with no edge; on the style's
    red, a black one.
  - **Box:** Phantom's, but 28 points wide for the small ones, so the slab stays off the words
    beside it.

### Switch and checkbox

`thieves/src/toggle.rs`; the switch's drawing is in
[`two_words.rs`](../../thieves/src/two_words.rs). Both are cut on the slant over a black shadow.

- **Switch,** the one on the game's settings screen: a bar 76 × 14 in a black and paper rim. The chosen word, ON at
  the left end or OFF at the right, is big (24 points), black, in heavy narrow Jost, askew and breaking out of the
  bar. The other end has a black wedge: a sliver at rest; under the pointer or with the keyboard it widens and shows
  the other word, small, in paper. The bar and the big word's rim are paper for ON, grey (`#c4c1ba`) for OFF.
  - **Flipped:** the new word grows big at its end and the old one shrinks away, as the wedges trade places. Going
    on overshoots, going off doesn't.
- **A choice of two short values** (sRGB or P3, the user, 2026-12-25) is the switch with its own two words, both
  paper as ON is. The bar widens for longer words.
- **Checkbox:** a paper box, 19 × 18 with its black rim, cut loose as a button's slab is, each its own way. Its
  label is in Nunito Bold, and the whole line takes the pointer. Ticked, red wipes across the box from the left,
  with a paper tick.
- **Hover:** as a button's: cyan and red copies slide out from behind, the shadow fades, and it swells (the switch
  by 6%, the checkbox by 8%) and tilts, fresh each time.
- **Press:** it shrinks to 92%. **Focus:** a cyan copy under its lower right, and a slight swell.
- **Disabled:** neither a hover nor a press changes it.
  - **Switch:** bar and wedges grey, the word dark grey in a light grey rim, and a deep red strike (`#a8000c`,
    5 points) through both, rising to the right past both ends.
  - **Checkbox:** a grey box, a darker grey wipe if ticked, a muted label. No strike.
- **Reduce Motion:** every change above is there at once, on the switch and the checkbox alike.

### Dropdown

A button that opens a list (the user's picks, 2026-12-24 and 26;
[`dropdown.rs`](../../thieves/src/dropdown.rs)). Its list is a [menu](#floating).

- **Rest:** the secondary button's black slab, 26 points tall, with the value in the slanted figures' face and a
  chevron torn in two after it. A value with no room is cut with "…".
- **Hover, press, focus, disabled:** a [button's](#buttons), but that a press shrinks it to 95% only, and one wider
  than 110 points turns less the wider it is, so its ends stay off its neighbours.
- **Open:** it stays pressed, red, at its own size, its copies out, and the chevron points up.

### Chips

☀ Light, ◐ both and ☾ Dark, beside each theme and under each App icon, after the approved pictures
(`p5-text-r5`). A chip is a small card, cut and tilted its own way for good, over a black shadow, in an
off-white rim.

- **Colours at rest:**
  - **An App icon's:** ☀ and ◐ black on paper, ☾ paper on black, whatever the current theme.
  - **A theme's:** that theme's own page and text, so the card says whether each half is light or dark.
    ◐ lies on the Light half's page, its filled half in the Dark half's page; where the two are too
    close to tell apart (both halves dark), in the ink.
- **Hover:** cyan and red copies slide out and it swells to 110% and tilts, as a button does.
- **Press:** the button's red wipe; it shrinks to 92%.
- **Focus:** a cyan copy in place of the shadow, down and to the right. Hovered too, both copies are cyan.
- **In use:** a red card with a white sign, in a second frame (off-white, black, off-white), so it's
  larger. Hover and focus add their copies to it, and it swells to 102%. A press does nothing, and shows
  nothing. A theme's own colours don't show while it's in use.
- **An App icon's row** gets no mark of its own while only Light or Dark shows its icon: the chip says it (the user,
  2026-12-28). With both, the row is the red band.
- **On the style's red (the App icon in use):** the outer frame is black, and so is the red copy.
- **Room:** the app's chips stand 32 points apart, the approved picture's 40. So the card is 92% of that
  picture's and the frame reaches 4 points out, not 5: three in use never touch, and ☾ never reaches Edit….

### Icons

Solid shapes cut from paper (the user, desk 075e3cdc, 2026-12-25): straight cuts, no two edges
parallel, strokes thicker at one end, one sign an icon, cut through so the ground shows in it. The
error's alone is painted: the style's red, its "!" white, the same wherever it is.
Warning and Error are the notices' star, and the sun, moon and half disc are the approved chips'.
An icon takes the colour the screen gives it: off, muted and toned ones too. The app draws them in
`thieves/src/icons.rs`.

A sign among words is an icon too (#1434), at the text's size and in its ink: ↓ ↑ → as heavy as the
figures, one small wedge for › and ▸, and the chips' ☀ ☾ ◐. Punctuation (· … –) and the letters of a key
(⌘ ⇧) are text. The sort mark, a submenu's arrow and a folding section's are the
[dropdown](#dropdown)'s torn chevron (the user, 2026-12-27).

### Text field

- **Rest:** a paper slab cut on the slant with a black rim over a black shadow, black text, grey
  placeholder.
- **Focused:** a cyan copy takes the shadow's place.
- **Refused:** a red copy slides out at the upper left, and the whole field shakes sideways once.
- **Disabled:** a pale, plain slab in the off grey with no hatch, its thin rim and its shadow the
  off grey of black, as a button's that's off; the text and placeholder grey; one thin deep red strike
  over them on a slight slant, a little past the slab's ends.
- **Reduce Motion:** the refused copy is there and gone at once and nothing shakes; focus and off still fade their
  colours.
- **Over a name** (Rename): the same field, its letters where the name's were. In a file's row it's
  smaller and level, inside the red band, and the file's folder stands in it before the name, in the
  placeholder's grey.

### List

- **Rows:** step right at random per row (7 points, never close to the row above): the torrent list, the Files list, and a
  dialog's lists (Move to Folder…, a conflict's files), where what's at a row's right end stays in line. On a dialog a
  row's words start 14 points in, before its step, in line with the title's, and what marks the row (the band, the
  zigzag, the shards) reaches 12 points past its left end and 9.5 past its right, on the dialog's grey. The App
  icon list is a grid, and keeps its columns: nothing steps there, and a row starts 22 points in at rest too, so the
  shard and the band's point show clear of the picture.
- **Lines:** one thin grey line (`#333333`) between two rows of the torrent list and the Files list, which
  stays put as rows step and lies under every band.
- **Hover:** a red shard points at the row, a red zigzag runs under it, and the row steps in 8
  points. All fade with the hover.
- **Press:** no look of its own: the row stays hovered (the user, 2026-12-20).
- **Keyboard:** a cyan shard points at the row with the focus (the user, 2026-12-21), shaped as the hover's and
  under it.
- **Selection:**
  - **Band:** a red band with a wedge inside the row's left edge and its right end 3 points past the row's, on the
    panel's black, so the last column's text lies whole on it. It's cut fresh for each selection: its sides lean
    3.2 to 8 points, it turns 0.2 to 0.55 degrees (less in a row wider than 960 points, so its ends rise no further), and the wedge's point sits up to 2 points in and
    up to 2.5 above or below the middle. A segment's slab leans 2.4 to 5.6 points.
    It slams in from the left with an overshoot and, deselected, draws back to the left. Over the
    last third of its width it fades out, its sliver with it, so no thin strip is left to see. A segment's
    slab does too.
  - **Sliver:** a cyan sliver under its right part stretches with the band, so it comes and goes
    with it.
  - **Name:** one letter of the selected name is inverted.
- **Reduce Motion:** every highlight, on a segment too, is there and gone at once, with no spring, and
  the sliver stands still.
- **Pills:** percentages in slanted paper pills; on the selection, deep red with a cyan sliver and
  off-white text. The text colours are in [Progress](#progress).
- **Column titles:** black ransom letters on one off-white band across the list, cut on the slant, which falls a
  little to the right. The sort mark is the [dropdown](#dropdown)'s chevron torn in two, at the same size, black as the
  titles: up for the smallest first, down for the largest. A column is as wide as its title
  and that mark at least. A title at its column's end moves over the padding before it for the mark,
  so there the mark takes nearly no room. What wider titles add comes out of Name. A cell has 8 points either side.
- **A title under the pointer and dragged** (`thieves/src/column_title.rs`; the user, 2026-12-28). Every
  table's titles look alike under the pointer (the user, 2026-12-30); only the torrent list's columns move.
  - **Under the pointer,** a red zigzag under the title's words, 1.9 points thick, 3 while pressed.
  - **Dragged,** the title is a red slab cut on the slant, over its column, with off-white letters and its sort
    mark, a cyan sliver behind its right end. It wipes in from the left with a small overshoot.
  - **Its column moving,** the slab glides to the new place, over the titles it passes. It doesn't follow the
    pointer.
  - **Let go,** it draws back to the left while it lands.
  - **Reduce Motion:** it's there, at its place, and gone at once.
- **Speeds:** black figures, unit and all, on a slanted plate 18 points tall, cyan (`#4fe3e3`) for down, magenta
  (`#ff5ec4`) for up. Each is cut a little its own way, by its torrent and its direction, and stays so whatever its figure
  does; it doesn't move (the user, 2026-12-27). A dash has none, nor a speed on the red band or in the status bar's
  totals.
- **Off:** a file that isn't downloaded is grey all along its row: the name, the size, the word, the bar as Paused
  draws it (its shadow `#9a9792`, its blocks `#646464`) and the number's pill, on the red band too. What's wrong
  with it stays red. So is "38.0 MiB Off" beside the torrent's size.
- **Short of disk space** (`thieves/src/warning.rs`, #1511): the status word is yellow (`#ffd400`), white on the red
  band as every word there. After it, the notices' star in the same yellow, on the red band too, about 20 points across, with
  a black "!".
  - **Motion:** the star turns, once in 7.85 s, 30 pictures a second, and the "!" stands upright. It stands still as what
    never stops does ([Power saving](#power-saving)).
  - **The other warning signs** (a folder that can't be reached, a notice) stand still, cut out of one colour.
- **Every warning is that yellow** (the user, 2026-12-28): a setting's note, a notice's mark, the plate of the notices' count.
  Only where it can't be read is it another: white on the red band, black on an off-white slip. Errors stay red.
- **Rows added and removed** ([clip](reference/phantom-thieves-row-added.mp4), [clip](reference/phantom-thieves-row-removed.mp4)):
  - **Added:** slams in from the right with an overshoot (0.38 s), from 900 points away, or the list's width in a wider window.
    The rows below make room as in [The list](#the-list), and the row shows no more of itself than that room.
  - **Removed:** slides out to the right, slowly at first (0.3 s), then its gap closes. It takes no press and no key: the
    list, its selection and its keys are the new ones at once.
  - **Several at once** move together, in the time of one.
  - **Added again while it slides out, or removed while it slams in:** it turns round where it is.
  - **Scrolled down,** what comes or goes out of sight above moves nothing in sight. In a list at its top, the first row in sight stays too, so one
    added above it is out of sight, as in every look.
  - **What counts:** a torrent added or removed, an undone Remove too. Not the app's start, a new connection to the
    service, a sort, a scroll or another theme.
  - **Reduce Motion:** neither slam nor slide.

### Tabs

- **Picked:** the tab is slapped on as a slanted red card of its own, a little larger than the row and askew, at rest too,
  while the one left lies down (the user, 2027-01-02, "the slap" of three; it replaces the wipe). It covers no word
  beside it, and a wide tab's card is no further askew than a narrow one's. How tabs lie on their ground is in
  [Ground and window](#ground-and-window).
- **Hover:** a short red zigzag under a word that isn't picked. Held down, the zigzag is thicker and the word draws back.
- **Keyboard:** a cyan copy of the card behind it.
- **Reduce Motion:** the card is there, askew, and gone at once.

### Segments

The list's highlight in another shape (`thieves/src/highlight.rs`).

- **Picked:** a red slanted slab. In a choice of three or more it slides from segment to segment.
- **Hover:** a short red zigzag under a label that isn't picked.
- **Press:** no look of its own: it stays hovered.
- **Keyboard:** a thin cyan sliver along the foot, slanting up a little to the right (the user, 2026-12-22).

### Progress bars

The track is black, level at the top and bottom with leaning sides, and its patterns run straight.
A paper shadow sits 2.5 points down and right: red for an unselected error, paper for a selected one,
none while seeding. Every fill
runs past the end at 100 and is cut flush by the track's edge, so 100 lines up with the shadow.

| status | fill |
|---|---|
| Downloading | a red arrowhead with paper stripes racing through it (26 pt/s); never drawn smaller than at 15%, so a stripe always shows |
| Seeding | paper with red chevrons marching out (10 pt/s); a chevron at the fill's end is cut by it |
| Checking | paper halftone, the dots growing towards the front, a red slit scanning across; a slanted front edge |
| Paused | frozen grey blocks (`#9a9a9a`) |
| Fetching | a paper shard sliding to and fro over the whole bar; with progress, a pale paper fill (55%) under it |
| Error | a torn red edge with a bolt just past it, the bar twitching now and then; near the end the edge stops 20 points short and the bolt itself stretches right until the red fills the bar |
| Done | no track and no fill: the finish line below |

**Done ends in a finish line** (the user, 2026-12-27, version C of round 4): the whole bar is white, with no
track and no shadow, and three rows of chequers, squares of 4 points, lie against its right end, leaning
with it. The dark squares are black, and red on a selected row. A wider or narrower column stretches the
white alone. Only the status Done has it, on a torrent or a file that's all there; an Off file keeps its
grey bar. To a screen reader it's the full bar.

- **At rest** it stands still, and a row that's already Done when first shown is simply so.
- **The change to Done (0.42 s):** the white bar comes from the left, fast and then slowing, over the old one;
  the chequers show as it reaches them. The new number shows at once. Under Reduce Motion the bar is
  simply there. A change from Done is the shutter's.

### Dialog

Settled on the desk over rounds 1–10 (#1012).

- **Scrim:** a black tint with drifting charcoal hatch lines, swept in from the left.
- **Panel:** two offset slabs of one grey (`#424242`) that read as one stepped shape, the content
  lying across both.
  - **Shape:** picked at random at each opening, within the bounds of `CLOSE` (`thieves/src/slabs.rs`): 20 of grey
    round the content (12 at least), steps of 16–32, edges rising to the right by 1–4.8°, sides
    leaning 3–7°. Content that grows stretches the same shape.
- **Rim:** one uneven off-white rim round the pair, with no black band (desk 435b9118). Each side runs
  from thin (1.5–2.5) at one end to thick (4.5–7.5) at the other, picked with the shape. It's drawn
  from the slabs in each frame, so it opens and closes with them, and it narrows where the window
  has no room.
- **Title:** ransom letters on Jost Heavy 23, black, on an off-white bar slanted by 1.6°, at most two lines; a file's
  name is cut in the middle. Where even 16 characters of the name don't fit, it's set at 20, then 17.
- **×:** the rim widens into the upper slab's top right corner, about 37 by 34, with a black × in it
  at the slab's own tilt. 32 by 32 takes the click. Under the pointer the corner turns red inside its
  off-white edge and the × off-white. A Settings sheet has none: it has Done.
- **Body:** Nunito Bold 13.
- **Opening (0.2 s):** slabs, title, text and buttons grow from 55% as one object, overshoot by
  about 5% and settle. The content shows while it's still growing.
- **Closing (0.13 s):** the same object shrinks to 60% as it fades: the content is gone by 0.055, then the
  slabs turn back over each other. The scrim sweeps back out by 0.2.
- **Low windows (under 480 high):** the gaps round the body tighten from 22 and 18 to 8 and 6.
- **Rejected:** the × beside the title's bar, on the bar, in the slab's corner with no off-white, or on
  a black slab of its own past the corner; a red file name, torn scraps, a bar running past the slab's edge, heavier body text,
  zigzag edges, two different greys; round the slabs, a black shadow, the buttons' frame, a red copy
  or a black band.

### App icon pictures

Photo cards (desk, rounds 4 and 5 of the texts; `thieves/src/picture.rs`):

- **Card:** the icon in an uneven off-white frame, about 41 by 45, over a black shadow 3.2 down and right. It's
  turned 2 to 6.5 degrees either way, always the same for an icon. A shipped icon shows its square drawing, which fills the
  frame: the round corners and the margin are the Dock's (#1684). The frame lies over the picture, so the picture's edge
  is always the frame's.
- **An added image** is whole inside the frame, on black where it's see-through or another shape: one with round corners
  of its own shows black in them.
- **A pair:** one whole card at rest, light at the top left. Under the pointer, with the keyboard or chosen, it parts along the
  diagonal: each half slides 2.8 along the cut, stands 0.55 off it and has a white edge of 1.35 there. It
  opens with a small bounce and closes with none. Reduce Motion: it's apart, or whole, at once.
- **In Settings:** the light one and the dark one at 0.92, leaning toward each other (10 and 7.5 degrees), each with a small paper tag
  over its lower right corner, ☀ on paper and ☾ on black. The row grows to hold them. One icon in both has no tag.
- **Add image…:** the list's last tile is a card with no photo (the user, 2026-12-28): the frame and its shadow, the
  sheet's grey showing through, and an off-white plus with a shadow of its own. Under the pointer or with the keyboard
  the plus turns a quarter with a small bounce and grows from 25 points to 29; it goes back with none. Reduce Motion:
  at once. No press of its own, and no red. The words are plain letters at 14.5, as tall as the icons' names.
- **In Edit App icon** (2026-12-28): the same two cards as large as the sheet has room for (64 points), leaning the same, with no
  tag, since Light and Dark stand over them.

### Color swatches

A color setting's swatch is a photo card too, drawn by the same part as the icons (the user, 2026-12-28;
`thieves/src/picture.rs`):

- **Card:** 0.68 of an icon's, its window about as big as Phantom's swatch, the color flat in it inside a thin black
  line, so white and the paper's off-white show too. It leans as the icon over it does, the light one's right and the
  dark one's left.
- **Set by hand:** a pencil on a small black tag at its lower right corner.
- **Under the pointer** the cyan and red copies; **with the keyboard** a cyan copy; **while its picker is open** the
  copies and a red frame, as a pressed button's. Reduce Motion: at once.
- **The whole card takes the press.**

### Color picker

The square and the bar are Phantom's, the same size and colors (`thieves/src/picker.rs`, the user,
2026-12-28):

- **Frames:** each field in an uneven off-white paper frame with a black line inside.
- **The picked color:** four white shards round the point in the square, one each side of the bar at its level, each
  with a black outline. Near the square's edge they're cut at it, so in a corner two show.
- **With the keyboard** a cyan copy behind the field's frame.
- **Where it opens:** beside its swatch, clear of the whole card, its copies and tag included. In a window too narrow
  and too short to hold it beside, below or above, it takes the window's middle, over the swatch, as in Phantom.

### The App icon on Follow theme

Phantom Thieves' own icon is the designed pair *Phantom Thief* (decided 2026-12-29; #1702): deep reds in Dark,
the brighter red in Light ([design/icons](../icons/README.md#pairs-and-theme-icons)).

### The Persona 5 App icons' Primary color

The seven Persona 5 icons ([design/icons](../icons/README.md#picks)) take the theme's primary on Follow theme, which is their default
(the user, 2026-12-29; #1701): each red is as far from it as it is from `#e60012`, so the icons in deep reds stay deep. Black,
white and the greys stay. In a style that gives them no color they keep their own red.

### The Phantom ghost on Follow theme

With the Phantom ghost picked as the App icon and its color on Follow theme, Phantom Thieves colors each half's icon
(decided 2026-12-27; #1484), though its look is the same in both. Every tile has the gradient Phantom's icon
gives a dark tile.

| | tile | ghost | eyes |
|---|---|---|---|
| Light | the primary | off-white | black |
| Dark | black | the primary | off-white |

Where off-white doesn't read on the primary, the Light ghost is black with off-white eyes, and the Dark one's eyes are black.

### Status bar

The ghost mask sits by "Connected" on a black strip, with the totals on the right.

In the app the ghost says the state too (`gui/src/style/thieves/ghost.rs`): whole while connected, leaning away from a
yellow star it holds while peers can't connect, only its outline while connecting or starting, red with its sheet torn
once the service is lost. A change takes about half a second; then it stands still.

**The notice** (the user, 2026-12-28) is the mark, the words and a tiny button that has
[› after it](#buttons), with how many there are from two notices up, in the worst one's colors. The words are the
button's label: pointing at them hovers it and a press on them presses it. In a small window they give way and the button
stays whole. A new notice's button is beside its words at once: it doesn't glide there. Its hover stays clear of the line over the bar, which falls to the right; where the notice ends at the
window's right side, the two just meet.

## Persona 5: Jose's shop

### Ground

- **Sky:**
  - **Base:** deep blue bands.
  - **Nebula:** a generated texture (domain-warped fractal noise with dark dust lanes and bright
    filaments, in the sky's blues) at 55%. It cross-fades between two seeds over 90 s, over soft
    metaball clouds. A new session takes a new seed.
- **One size** (the user, 2026-12-31: "perhaps draw a bigger texture in advance and just do a fill on bg"): the sky, stars and
  comets are drawn as for a full-screen window, 1,440 by 904 points, and never stretched. A window shows the top right part,
  where the nebulae are, so a resize only uncovers more. A larger window shows it larger, both ways alike.
- **Stars:** 2,400 soft stars, most faint, twinkling slowly; a few bright ones in wide halos.
- **Comets:** six arcs sweeping from the lower left.
- **The heap:** 140 lemon moons and stars drifting right along the window's own foot at 21 pt/s, as large in any window.
  - **Placement:** evenly spaced, each in its own shade within half the spread.
  - **Glow:** a tight, faint glow.
  - **Glints:** 90 white glints twinkling among them, any of which flashes a four-point sparkle
    every 6–10 s.

### Colors

| token | value |
|---|---|
| lemon | `#fbf25a` |
| lemon glow | `#efe02a` |
| pale lemon | `#fbf7a6` |
| sizes and secondary text | `#f3eeb6` |
| cream (tape, footer) | `#fff6c8` |
| deep navy (glass) | `#020a2c` |
| navy | `#0b1f5c` |
| seeding cyan | `#7fe3ff` |
| error | `#ff5a6a` |
| logo green core | `#e6f8d4` |

### Type

Drawn in SF Compact Rounded, which can't be bundled. The app has Open Runde Bold, set 7% smaller, since its letters are wider. The
column headings are hand-set capitals, each letter a little up or down and turned.

Text over the night has a dark edge, so it reads where a bright moon is behind it. Text on the flag, the lemon strip and tape
has none.

**The title of an area that fills the list** (no torrents, no service) is the [details title](#details-title-1) larger: black on the same two
sheets of cut paper, 29 points as a dialog's question is, smaller where one line of it has no room, 80 points in from each side of the window.

### Toolbar

- **Paste field:** a strip of torn tape in cream (`#fff6c8`) at 93%, soft shadow, navy hint text.
- **Buttons:** a board, title case. It's the same on a card, a sheet, a dialog and what floats, its word at 14 points at most there. An
  icon alone (Zoom's − and +) is on one too.
  - **Primary (Add):** a cream rim (3.2 points) round deep-navy glass at 58%.
  - **Secondary (the rest):** the glass alone; the rim comes in with the hover.
  - **Hover:** a lemon sheet morphs in over the board, its corners wandering. The glass fades out,
    the rim turns black where it crosses the sheet, the label goes black, and the board lifts and
    swells to 106%.
  - **Press:** the board shrinks to 94% and presses in.
  - **Keyboard focus:** a cyan comet with a white star of four points runs round the board in place of its rim, once every 2 s. The
    board keeps its size.
    - **Coming and going:** the comet lays its ring in one lap as the focus comes, and draws it in as the focus leaves.
    - **Under the pointer:** the lemon sheet leans half as much and is laid over the comet, 5 points smaller all round, with the sky in
      the gap between. There's no black: the comet is where the rim was.
    - **Destructive:** no comet. A hot blue line follows the outline of the fire, brightest in its middle, with a blue glow, at rest
      too, where the board inside it turns a deeper blue and the small red comet stays under the word. The fire itself keeps its
      colors (the user, 2026-12-31): red still says that something is taken away and orange that it's pressed, and blue, the hottest
      a flame burns, adds only the focus. The line touches the fire: a gap of night would read as a black outline.
    - **Pressed:** the gap closes a little and the star flares.
    - **Reduce Motion:** the ring is there at once and the star waits at the top right corner.
  - **Destructive:** a falling star. At rest a secondary board with a small red comet burning under the word. Pointed at, the
    button is the comet, on fire, the word black; held down, the fire is orange. One that asks first is a plain board until it's
    pressed, and then the fire spreads over its lemon sheet from the left. The word keeps its place, and the flames stay within the gap
    to the button's neighbor. Its comet and flames move on the sky's beat, and stand still under Reduce Motion.
- **Dropdown:** the secondary board with a lemon end on a slant, which holds a dark triangle. Under the pointer the lemon sheet comes in and
  the end is black, its triangle lemon. While its list is open it stays lit, the triangle pointing up.
- **Disabled:** the board, primary or secondary, at 45%, its word at 60%, so that it reads over the heap.
- **The field focused:** a lemon glow and a lemon edge. **Refused:** it shakes, with no red on it: the note under it says why. **Off:** at 45%.
- No logo: today's toolbar has no room for one.

### Icons

Cut from the shop's own petals and moons (the user, 2026-12-31). Each icon is one solid shape with its sign cut through, so the ground shows in it,
and takes the color the screen gives it (`gui/src/style/jose/icons.rs`).

- **Lines** are petals or strips of the shop's flag: ×, +, −, ☰, Pause, a bin's slits.
- **Rounds** are moons: Undo's arrow, the magnifier's rim, the moon on a folder. Done is a flower, Light a daisy.
- **Sheets** are receipts, torn at the foot: Check, Cancel check, Add file….
- **Arrows** are comets, their tails thinner than their heads.
- **Stars** are Error's sign and small lights: beside Dark's moon, over Info's i, on a drive, in Actual Size. Never on a file or a folder, where one
  would read as a favorite.
- **Light and dark together** is three of the daisy's petals beside half a moon: at 12 points more petals run together.
- **Warning** is the rounded triangle of a torrent short of space.
- **A dialog's ×** and **a dropdown's arrow** are the same icons.

### Tabs

A glowing lemon line under the tab shown, a pale star at its end. Another tab picked, the line slides there and the star turns. A
tab has no press of its own.

### Switch

The shop's door sign, hung from a nail on two cords.

- **Off:** a near-black board with a cream rim, askew, reading OFF.
- **On:** a lemon board, straight, reading ON, glowing.
- **Turning:** round its upright middle line, as an Open sign turns: it narrows to its edge, which shows its thickness and flashes, and
  widens as the other side, so no word is mirrored. It goes a little past and comes back, and sways on its cords as it settles. A press
  halfway turns it back from where it is.
- **Hover:** it swells and glows. **Press:** it sinks. **Off (unchangeable):** faint.
- **Reduce Motion:** the other side is there at once.

### Checkbox

A cream-rimmed box, a hair askew; in dialogs only. Ticked, a lemon star sticker with a tick is stuck on it, turning as it lands, and the
box gives way under it. Its words are cream, lemon under the pointer, and wrap where the line is short. Hover, press, off and Reduce
Motion as the switch.

### One of a few

The words share a track of dark glass; the chosen one lies on the list's lemon flag, a streak of light past its word.

- **Picked:** the flag is whipped over on springs, in about 0.4 s: the leading end leaps, the cloth stretches behind with a wave
  running through it, and the swallowtail cracks as it catches up. A press halfway turns it round from where it is.
- **Words:** dark on the lemon and cream off it, divided at its edge as it goes.
- **Hover:** a faint lemon pane behind the word, the word turns lemon, and the flag leans toward it.
- **Reduce Motion:** the flag is on the picked word at once, and doesn't lean.

### List

- **Card:** fading smoke (about 78% at the bottom) with a lemon rim.
- **Header:** a lemon strip, torn at both ends.
  - **A title under the pointer:** a navy line runs out under it, a star at its end. **Pressed:** the line is thicker and the star turns.
  - **Sorted by:** a soft navy triangle, which turns over as the way does.
  - **Dragged:** the title is on a slip of cream tape that glides with its column, and lies down when let go.
- **Rows:** sizes in pale lemon; percentages as bare numbers. Each row rests up to 7 points in, no two neighbors at nearly the
  same place. A pale line at 16% lies under each.
- **Speeds:** slanted figures on a near-black plate, underlined in their own color: cyan down, cream up.
- **Short of space:** the word and a rounded triangle in lemon; both navy on the selection, the "!" lemon.
- **Selection:** an opaque lemon flag with a swallowtail at the left and swaying edges, glowing.
  - **Inset:** the row's text moves in 8 points.
  - **Name:** plain black.
  - **The keyboard's row, of several selected:** a lemon star in the swallowtail.
  - **Pale sliver:** a pale-lemon sliver sits under its right part.
- **Hover:** the selection's own flag at a quarter strength, without the sliver; it stays through
  the press.
- **Select:** the flag fades in over the hover flag.
- **Deselect:** the flag fades out. The name returns to its pale ink once the flag is half gone.
- **Rows added:** fade in with a short drift (28 points) ([clip](reference/jose-shop-row-added.mp4),
  [clip of a removal](reference/jose-shop-row-removed.mp4)).

### Progress bars

A rounded, glowing track: navy with a pale-lemon rim; on the selection, pale cream with a navy
rim. The number is the row's text colour there, or the error red (`#ff5a6a`) as elsewhere. Lemon marks
would vanish on the cream track, so on the selection Downloading draws its stars in navy, and
Paused and Fetching keep the navy track, with its pale rim and lemon marks.

| status | fill |
|---|---|
| Downloading | lemon with small stars |
| Seeding | cyan (`#7fe3ff`) with stars rising through it |
| Checking | pale lemon with small stars growing along it, a brighter wave passing; a star grows in as the fill reaches it |
| Paused | dim lemon crescents, each growing in as the fill reaches it, the first whole from 0 on; tiny z's rising from every other moon |
| Fetching | small stars along the track lighting one after another; with progress, a soft lemon fill (40%) under them with a gentler glow |
| Error | red (`#ff5a6a`) with navy hazard stripes; every 2.5 s the bar twitches up and down for about 0.1 s |

### Menus

A torrent's menu, a file's, the main menu, submenus and dropdown lists are one block.

- **Glass:** what's behind is blurred by 4 points under `#1b2f8f` at 45%, with a second, darker smoke (`#020a2c`, 60%) behind each
  item's words that thins out past them. Stars twinkle in it, fainter behind the words. These numbers are the user's to choose
  (`design-pass-desk/jose-r2`: a, of a, b and c).
- **Rim:** a lemon line with a lemon glow. The menu's shadow is only round it: under the glass it would darken it.
- **Corner:** a lemon crescent holds the foot's right corner from behind, with two slowly turning stars. A submenu has none.
- **The lit item:** the list's flag stretches in from the left. Its words are black up to the flag's end and cream past it, and step
  7 points right. An item whose submenu is open keeps the flag at a quarter strength.
- **Keys:** each on a near-black plate underlined in lemon.
- **Groups:** a pale line.
- **Off:** dim, as every look dims it, and never lit.
- **Too tall for the window:** it scrolls, with a thin pale lemon thumb inside the pane.
- **Opening:** it grows from its top left corner with a small overshoot and fades in over 0.09 s; it leaves by a 0.12 s fade.
- **Reduce Motion:** it's there at once, and its stars and flag stand still.

### Details title

The torrent's name in black on cut lemon paper, the highlights' yellow (the user, 2026-12-31), over a second, cream sheet (`#fffbe0`), the two sheets a
little askew and the words level. A long name is cut in its middle, the paper as wide as what shows. Renaming
puts the name on the field's tape instead: torn and askew as the paste field's, lit lemon with the keyboard, the letters the title's in black.

### Dialog

Every dialog the app opens, and every sheet of Settings, is one of the shop's signs (`design-pass-desk/jose-r2`, a; sheets: the user,
2026-12-31).

- **Sign:** the menus' glass, with the same numbers, in a cream rim with a lemon glow. The window behind is dimmed by 45%.
- **Moon:** a gold crescent over the sign, which hangs from it on two cords, a star at each end of them. In a low window the moon
  shrinks, and then it's gone.
- **Title:** black on a lemon sheet that cuts through the rim on a slant, over a peach one; the rim is black where the lemon is
  behind it. A name the question starts with is on a small line of its own over the rest; a long name is cut in its middle.
- **A sheet of Settings:** as wide as its rows ask, up to 24 points from the window's sides, its title on one line of 24 points and no ×. Its
  rows and headings lie on the glass, with no card or band; only where a theme's halves are two styles is the shop's half a card. Its moon has the room under the window's title band. The lemon sheet's left end
  stays 3 points inside the window however it waves.
- **Coming and going:** it swings on its moon as it's hung, and drops and fades as it goes.
- **While open:** the two sheets wave slowly and the stars bob, each at its own pace. The words and buttons stay still.
- **Reduce Motion:** it's there at once and nothing on it moves.

### Settings

- **Cards:** the lists' lemon rim, over a mild tint of the same smoke (38%), so the night shows through (the user, 2026-12-31). What's behind
  shows no brighter than `#9696c8`, each channel by itself: that dims the heap to what words read on, and leaves the night as it is.
- **Contrast:** over the brightest behind a card a small text is at least 4.5:1 to it, and what's off 3:1, by the text's color
  (`#c0c4d2` for what's off) and never by a thicker tint.
- **Section titles:** lemon, at 15.5 points. Over a card, straight on the night, each letter is a little up or down and turned, as a column's
  title, on a dark strip with a swallowtail, so a moon under it never meets its letters.
- **A title that folds:** a small lemon arrow before it. Pointed at, a lemon line runs out under its word, a star at its end.
- **Fields:** the paste field's torn tape, its right end in line with the switches'. 24 points high in the color picker, 28 elsewhere.
- **Chips (☀ ☾ ◐):** a small moon of the look it stands for, its sign in that look's ink, in a cream ring. Pointed at, the ring is lemon and
  glows. **In use:** a lemon star in front of the lower right corner, with a gap cut round it, so it's told from a white moon as well as
  from a black one.
- **The same star** marks a color set by hand, and, pinned on its upper right corner, the App icon in use.
- **Swatches:** a full moon of the color, flat, in a cream ring; lemon and glowing while pointed at or its picker is open.
- **App icons' tiles:** panes of blue glass with a faint edge, lit under the pointer; the one in use has a glowing lemon edge.

### Footer

- **Flag:** a cream frosted flag (`#fff6c8`, 78%) with a gentle sway.
- **Moon:** the connection state: full when connected, half when something is off, waxing from new to full over 2.5 s while connecting and dropping
  straight to new (0.52 s) when the connection drops.

### Tooltips

- **Plate:** near black, slanted, so that the words read over the night, a moon or the lemon row.
- **Comet:** a lemon trail with a thin cyan one beside it flies under the words, turns up round the plate's end and stops as a
  star. The star swells a little as it arrives, settles, and rests.
- **The same way everywhere:** left to right. The star rests close to the plate's end, so it stays in the window at the right edge.
- **Keys:** each on a small plate, as in a menu, a lighter blue here.
- **Leaving:** the whole tooltip fades. With Reduce Motion it's there at once, the star at its end.

### Notices' popover and color picker

- **Plate:** a menu's glass and thin rim, with smoke behind the words.
- **Comet:** the rim itself. It leaves the notice as the popover's tail, runs up the left side and along the top, wide enough
  to cover the edge and corners, and stops at the top right corner as a star that swells once and rests. The color picker has
  no tail: its comet starts at the bottom left.
- **Color picker:** its square and bar are in cream rims cut by hand. On both the picked color is a disc of that color in a cream ring, a dark
  line on either side of it, so it shows on any color.

### Command palette

- **Panel:** a menu's glass, rim and glow, with smoke thick behind the words and thinner to the right. It comes as a menu does.
- **Search:** a strip of torn tape in cream, a lemon line under what's typed.
- **Headings:** hand-set capitals on torn lemon labels. A long torrent's name is set straight and cut in the middle.
- **Chosen row:** the list's lemon flag, reaching past the glass's sides.
- **Stars:** the shop's floating stars (`stars.rs`, a dialog's too) over its top right and heaped on its bottom right corner,
  drifting each at its own pace, and a crescent hangs on its side. With Reduce Motion they stand still.