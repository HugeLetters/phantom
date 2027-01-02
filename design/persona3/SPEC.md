# Persona 3 Reload's styles: the spec

What each element of Phantom's two Persona 3 styles (#12) looks like, how it moves and why, as the app draws it
(`gui/src/style/reload/`). They're built part by part: what isn't built yet is [listed at the end](#not-built-yet), and
is drawn as Phantom draws it, in these colors.

- **Persona 3: Full Moon**, blue, under water;
- **Persona 3: Dark Hour**, green, under a green moon.

In this text they're Full Moon and Dark Hour. The two share every shape, face and motion; they differ in color, in what's behind
their windows, and in what a dialog and the details pane open with. Sizes are in points, times in seconds.

When this text and the app disagree, one of them is wrong: ask which.

## What all of it goes by

- **Flat.** No volume, no gloss, no glow. A shape is one color; depth is a second flat shape behind the first.
- **It leans.** Titles, status words, bars, the bars' ends and what sweeps across the window all lean to the right.
- **White and one edge.** What's chosen is white with the edge of another shape behind it: red-pink (`#ff1450`) in Full Moon,
  moon yellow (`#ffe600`) in Dark Hour. Neither says that something is wrong: an error is in a red of its own.
- **Quiet where it's used seldom.** Menus, a dragged column, the grip: Phantom's simple shapes, in the style's own light.
- **Motion is for what a person does.** Only the scenery and the [shutter](#the-shutter) move on their own. A press, a key and
  Escape work from the first frame of any of it.
- **Reduce Motion:** everything is there, or gone, at once, but for a closing dialog's short fade, and the scenery is one still
  picture. Behind another app, and while the look [saves power](#motion-and-power-saving), what never stops stands still.

## Settings

| Setting | Values | |
|---|---|---|
| Tone | Light, **Dark** | whether the panels are light or dark. No color picked turns it over |
| Primary color | a color | the hue of everything but errors and warnings |
| Secondary color | a color | the edge behind what's chosen, and what comes out from under a control. Follows the primary one until it's set |
| Water (Full Moon) | **Smooth**, Fast, Slow | how the water moves, while it does |
| Motion | **Follow Reduce Motion**, On, Off | whether anything moves |
| Power saving | **On battery**, Always, Never | when what never stops stands still |

### Motion and Power saving

Phantom Thieves' own two settings (the kit's `Motion::SETTING` and `PowerSaving::SETTING`): the same names, values, defaults and
meaning ([Motion](../persona5/SPEC.md#motion), [Power saving](../persona5/SPEC.md#power-saving)). What either says stands still,
stands still.

**Motion:** On moves although the system reduces motion, Off lands everything at once although it doesn't, and *Reduce Motion* in
this text goes by it. There's no value in between.

| | On, or Follow | Off, or Follow while the system reduces motion | while Power saving saves |
|---|---|---|---|
| the scenery | moves | the still picture that was approved, the same whatever Water says | stands where it is |
| the shutter | plays | titles stay filled, "?" and "!" outlined | the one that has begun ends, then none begins; a dialog's first still plays |
| a dialog's foam or feathers, its closing circles | play | it's there at once, and fades in 0.15 s as it closes | play |
| the pane's splash, its title bar, how it's eaten away | play | there and gone at once | play |
| the wipe of the open notice and the palette, its edge and its circles | play | there and gone at once | play |
| rows that come and go | go sideways | there and gone at once | go sideways |
| hover, press, outline, switch, tick, the white part of a choice | glide | there at once | glide |

**Power saving:** it begins and ends without a jump. The scenery goes on from the picture it stood at, and a shutter whose time
came meanwhile is left out rather than begun in its middle. A dialog's first shutter belongs to its opening, which a person set
off, so it plays; those after it don't. Behind another app the scenery stands and titles are filled at once, whatever is set.
### How a picked color becomes the others

Every color is a row of one table (`shades.rs`), with what it's for and its value in each look and tone. With nothing picked the
table is what's drawn.

A picked color changes the hue of a shade and, if it's a weak color, its strength. **The shade's light stays**, so every contrast
stays too. Light shades lean to the lighter hue beside the picked one, as cyan is beside blue, and dark ones to the darker
(`rule.rs`).

- Small text has at least 4.5:1 on what's really behind it, and a sign, an edge or a bar at least 3:1, whatever is picked.
- What went wrong, needs attention or goes to the Trash keeps its hue.
- Where a pick can't be drawn as it is, Settings says so under its swatch: "Too dark for a row's buttons: they're lighter."

## Type

Four faces, all under the Open Font License and built into the app
([fonts/README.md](../../gui/src/style/reload/fonts/README.md)):

| Face | For |
|---|---|
| Inter Tight Black Italic | titles, the name over the details, a window's biggest words, the app's state |
| the same, leaning 18° | status words |
| Alegreya Sans Bold | names, and everything that's read |
| Jost Italic | numbers |
| Sofia Sans Condensed Italic | units, buttons, tabs |

- **Capitals** are only drawn: what's stored, copied and read aloud keeps its casing. In capitals are the name over the details
  (28), a section's title in Settings (40), an empty window's message (60, less where there's no room; 28 in a part of a window)
  and the app's state in the status bar (16.5).
- **Units are small.** "756.0 MiB" is a figure at 15.5 and a quieter unit at 13. A time's letters are set the same way.
- Letters a face doesn't have come from the system's fonts.

### The shutter

The one effect on lettering. Slanted stripes run through a filled title and leave it outlined; then one slanted edge fills it
again. 1.04 s of stripes, 0.5 s outlined, 0.27 s to fill. The longer the text, the more stripes: four to eight.

- **What shutters:** the name over the details, a section's title, an empty window's message, a dialog's large title, and a
  dialog's "?" or "!" (which rests outlined and is filled for a moment).
- **What doesn't:** the app's state and anything small. It's often on screen, so it stands still.
- Each once in 5 s, whatever it says and however long it is. The round is cut in slots of 2.5 s shared by the window, so an
  empty pane's message never goes with the name over it. Under a dialog the
  page's letters stand still. Between shutters nothing is drawn.

## The window

### What's behind it

One picture, worked out on the graphics chip (`full_moon/`, `dark_hour/`). It goes round in 512 s without a seam, and it moves
only in the window in front.

- **Full Moon:** the moon seen from under water. It's large, calm and flat, at the upper right; the water stirs its edge and tears
  loose flecks off it below. The surface at the top is patches of three flat blues. Flat bubbles climb and shards of glass hang in
  the water. It moves in 20 small steps a second; with Fast and Slow in about 7, which can
  be seen, as a drawn picture's are.
- **Dark Hour:** a green moon over still water, with stars, thin clouds, and black feathers on the wind. 15 pictures a second.
- **While frames come late** it draws fewer pictures, down to 2.5 a second, as every style's background does (ADR 0016), and goes
  back to its own pace soon after an opening, or within some seconds if they came late for long. It never stands or jumps: only its
  steps are coarser.
- **Under the list** the same picture is held under a limit of light (by day, over one), so text reads anywhere on it. In Full Moon
  the dark begins at a waterline that waves just under the toolbar.
- **The moon has one size** in every window with room for it, 396 points across, so windows side by side show the same one. It shrinks
  only in a window narrower than 576 points or lower than 630.
- Without a graphics chip the window is one plain dark color.

### Where things lie

- **The list** lies open on the scenery, with no panel. Its rows run to the window's sides.
- **The details pane** is nearly opaque (93 %), a thin bright strip along its top: 1.5 thick at the left and 6 at the right.
- **Settings' cards** are 80 % opaque, in a hairline.

## The list

- **Rows** are 30 tall: 26.5 of white bar under 3.5 of room, in which the bar's edge shows. The palette's are the same.
- **Under the pointer:** the look's light from the left, strongest under the name, faint to the row's end. The name turns white.
- **Selected:** a plain dark strip.
- **The row the keys move from:** a slanted piece of light at its left end.
- **Selected and the keys':** a white bar with the colored edge behind it. In a list that selects several it has the piece of light
  too; in one that selects one at a time it doesn't, as the selected row is always the keys'.
- **The bar slides** to its new row, its colored edge a little behind. Where it passes, a row has the bar's inks above the
  edge of the white and its own under it, so the cyan name is on the red edge for a few frames. From further than two rows
  it sets off two rows away; to a row not on screen before, and under Reduce Motion, it's there at once.
- **A torrent added** comes in 36 from the right in 0.14, its room there at once. **One removed** goes the same way in 0.07, then
  the rows close up at once: a gap that closed slower would lay the row over the next.

### Column titles

- The one the list is **sorted by** has a flat triangle behind its word, which points the way it sorts, and the small arrow.
- **Under the pointer, pressed, dragged:** Phantom's soft box in the look's light, stronger with each (15, 23, 31 %).
- No lines between them. The files' titles in the details pane are drawn the same way.

### Status and progress

- **A status** is a leaning word, its left edge in line with its column's title. All of them are in one quiet color, whatever
  goes on: the bar beside it says that. What went wrong is pink, and what's short of space yellow with its triangle after the
  word. On the white bar every word is in the row's dark ink, these too, and on the dark strip the quiet ones are as clear as
  the row's other texts.
- **The bar** is a flat leaning gauge, dark, in a thin line. Coming down it's the look's light color, and the same while
  it waits to move; stopped it's gray, all there it's the look's blue or green. One that failed is red and cut in two. Nothing in
  it moves.
- **Its number** is beside it, in Jost at 500.

## The details pane

- **The name** lies on a short white bar that comes in from the window's side, its end slanted, the colored edge behind it.
  Renaming happens over it, in the style's field.
- **It opens** with a splash, 0.53 s in all: 8 drawings, 15 a second. In Full Moon a wave comes from the left and reaches out over
  the list; in Dark Hour a gust of small black feathers with a flat green light behind it. The list's rows stay until the splash
  covers them. The foam and the feathers are new each time; how far the front has come, and when, is always the same.
- **Then** the title bar slides in (0.26 s, its edge a little later), and the bright strip shoots out from under its end.
- It's played each time the pane opens, not for another torrent in an open pane, and not as the window opens.
- **It closes** in place, eaten away by two circles in 0.33 s while the bar and the strip pull back. A press meanwhile goes to the
  row that shows there.
- **The grip** is Phantom's small rounded bar in the look's light, brighter under the pointer (55, 75, 95 %). It's in the window's
  middle, or, where a long name reaches it, in the middle of what's free beside the name.

## Dialogs and sheets

- **The panel** is flat with a thin edge, a slab of the look's strongest color across its top left corner and a smaller one across
  its bottom right. The slabs' sides are straight.
- **What it's for** is told by the screen (`ModalKind`), never guessed from its buttons:
  - one that **asks** has a big outlined "?" hanging off its corner, over room nothing else needs;
  - one that **puts something in the Trash** has a "!" there, and its lower corner is brick;
  - one of neither kind, and a sheet, has a large title in capitals.
- **Full Moon's opening:** the dialog falls into the water, hits at 0.13 s, dips and comes back up level. Foam bursts round it,
  floats up in lumps, opens to clear bubbles and is gone by about 1.2 s. The foam is new each time and keeps off the buttons and
  the words.
- **Dark Hour's opening:** a flock of black feathers dives to the panel's middle, swings round it and flies out, and uncovers the
  panel through the gap it leaves. Gone by 0.7 s. The feathers are new each time; the flock's way and the gap stay the same.
- **Closing:** two circles with bright rims eat it away in 0.24 s, and the dimming goes with it. Under it the window is live from
  the first frame.
- A dialog that asks its next question doesn't open again.

## Controls

Every one has the same body: **a flat pill** in a thin edge. What it's doing shows round it, never in it, so its words never lose
contrast.

| | |
|---|---|
| under the pointer | a flat copy in the secondary color comes out at the upper right, 3 points (0.12 s out, 0.15 s back) |
| pressed | the pill moves up onto its copy, its words with it. Dropdowns, switches and checkboxes show no press |
| with the keyboard | a thin white outline 2 points off it |
| disabled | drained of color, no edge |

- **Button:** dark by night; the default one white. One that puts something in the Trash is brick with a big "!" that breaks out
  of its top. One with only an icon is round.
- **Tiny button** (the status bar's notice): the bare arrow alone; the count, once there are several, in a small pill: yellow
  while a warning waits, red while an error does.
- **Dropdown:** a dark pill with a chevron; white with the chevron turned up while its list is open.
- **Switch:** says ON and OFF, a white part over the one it's on; the part is greyer while it's off.
- **Checkbox:** fills white from its middle, then the tick is drawn.
- **Tabs and segments:** one dark pill with all the words in it, and a white part that slides under the one picked in 0.16 s. The
  words turn dark as it passes. The keyboard's outline is round the whole pill.
- **Field:** a dark pill, the outline round it while it's typed in. What was refused has a wavy red line under it and a sign at the
  field's end.

## Icons and signs

- **Icons** are solid shapes that lean 12°, with the sign cut through them. Play, ×, chevrons, the sun and the moon stand upright:
  leaning, they looked fallen over.
- **The status dot** has a shape for each state, so it reads without color: a disc when all is well, a ring while it's at it, a
  triangle for a warning, a "!" for an error.

## Shortcut keys

Each key of a shortcut is in a **thin ring of its own with nothing inside**: in menus, the palette, tooltips and buttons (Undo).

- **Ring:** 17 points high (16 in a button), its line 0.75 points and never under one pixel, 2 points from the next. A sign's or a
  letter's ring is round; a word's ("Return", "Ctrl") is long, the word's width and 12 points more. A tooltip's box is
  sized for the keys as words: where that leaves too little, words' rings draw in, and keys with no word among them are
  set smaller (Add file's ⇧⌘A, about 15 points).
- **Letters:** Alegreya Sans Bold, upright, 12.2 points (12 in a button), capitals centered on the ring's middle.
- **Signs:** the style's own for ⌘ ⇧ ⌫ ⌦ ⌥ ⌃ ↩ and the arrows, in a line as heavy as a small capital's; the face lacks most of
  them.
- **One ink** for ring, letters and signs: white on dark grounds, dark on white ones. An off item's row dims them with its words.
- **Where they end:** on the menu's right line with the tip of a submenu's arrow.

The sentence under "No torrents" keeps plain letters.

## What floats

Menus, the palette, dropdowns' lists and tooltips are **square** panels in a thin edge over a dark shadow; they aren't slabbed like
the dialogs, so a small window never looks like one that needs an answer.

- **A lit row in a menu** is in the slabs' color and keeps its ink. The white bar is for lists.
- **The palette's** highlighted row is the list's white bar.
- **The open notice** has the dialogs' two slabs, smaller (170 and 118 points long, as steep), and a leaning point down to the
  bar. The top slab ends where a sign or the count lies wholly on it.
- **The notice and the palette open** uncovered from their left by a leaning bright edge, and close as a dialog does, by two
  circles, each in 0.15 s and cut to its outline. Typing and clicks don't wait for either. Menus, lists and tooltips fade, as in
  Phantom: they're opened too often for more.
- **A menu taller than its window** has a plain upright white bar at its right, 4 points wide, with no track. It lies over a lit
  row.

## The Settings window

Its page is cut by a plain edge under the tabs, as in Phantom.

- **Boxes** are square with a thin edge, as menus and dialogs are.
- **Sun, moon and both,** beside a saved theme and an App icon, are round buttons, white when in use. A saved theme's has the
  theme's own page and ink in its middle; *both* is split down the middle, each half in its side's colors.
- **A color's swatch** is round: the color, whole, in a frame that's white once it's set by hand or its picker is open.
- **With the keyboard** these small ones have a tight white ring right outside them.
- **The color picker:** a ring marks the color on the square, and a small white triangle left of the bar points at the height
  picked on it.

## The App icons on Follow theme

Full Moon's own icon is *Full Moon* and Dark Hour's is *Dark Hour*, each in both halves ([design/icons](../icons/README.md#pairs-and-theme-icons)).

**The six Persona 3 icons** have a Primary color, which follows the theme until it's set (the user, 2026-12-30: as Persona 5's do;
`gui/src/style/icon/persona3.rs`). Every blue or green of a drawing goes by [the windows' rule](#how-a-picked-color-becomes-the-others): it
takes the picked hue and keeps its own light, so the moon stands out from the sky, and the figure from both, whatever is
picked. That also means a dark red and a bright red make the same icon. Yellow alone is lighter on the two bright grounds (Memento Mori,
Sea of Souls), where it would be mustard. The Tone changes nothing in them.

- With nothing picked, Full Moon has the three blue icons as they were drawn, and Dark Hour the three green ones. In the other
  style they take its color, as Persona 5's do: the Dark Hour icon is blue in Full Moon, and the Full Moon icon green in Dark Hour.
  *Original* keeps an icon in its own.
- A style that gives them no color (Phantom, Phantom Thieves) leaves them as drawn.

**Phantom's ghost**, with its Tile on Follow theme, goes by the Tone and the picked color:

| Tone | tile | ghost | eyes |
|---|---|---|---|
| Dark | the panels' dark blue or green | the light under the pointer: cyan, light green | the scenery's veil |
| Light | the light under the pointer: azure, leaf green | the ink | the panels' white |

So by night it's lit, as the Dark Hour icons' edges are, and by day it's dark on a bright ground, as Memento Mori's figure is.

## Not built yet

- the triangle and the box of column titles in the Files list: only the torrent list hands its titles to a style (phantom#1787).
