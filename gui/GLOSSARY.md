# GUI

The words of the Phantom app's own look and messages: its styles, the themes made from them and the App
icon, and the Notices in its status bar. Global words are in the [root glossary](../GLOSSARY.md); the rules for how the UI looks and reads are in [GUIDELINES.md](GUIDELINES.md).

## Themes

**Style**:
A collection of elements that defines how the app looks, with the settings it declares: Phantom (the
default), Persona 5: Phantom Thieves, Persona 5: Jose's shop, Persona 3: Full Moon (blue) or
Persona 3: Dark Hour (green). For short they are Phantom Thieves, Jose's shop, Full Moon and Dark
Hour; the last two together are Persona 3 Reload's. A **Theme** is made from a style and its settings.
_Avoid_: skin, design, palette; theme (that's a Theme, below); All-Out (for Phantom Thieves); Jose palette (for Jose's shop)

**Slot**:
A building block a style may build its own way (a panel, a row, a button), else its parent's
as a whole. A slot for a block that takes input gets the block's data,
its **flags** (hovered, pressed, focused, disabled, the default button) and its wiring, and
returns an element of its own size and shape
([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)). A list row's slot gets the row's
cells as the list laid them out, and its flags are hovered, selected and focused (the list's cursor).
_Avoid_: face, skin, override (for the slot itself)

**Wiring**:
What makes a block a control, which Phantom keeps and a slot attaches: its key, its press (pointer,
Space, Return for the default button and a switch), its Tab stop, accessibility (a toggle's value too), and the handlers that keep its
flags. Attached to the whole element unless the slot attaches it to a part; the slot may turn off
any of it and do that part itself. Focus isn't drawn by
the wiring: each style shows it its own way from the focused flag. One per kit part (a button's,
a toggle's, a field's, a highlight's): the same core in each, plus what's the part's alone. A
highlight's adds whether it's chosen, the press that picks it, Open and its menu; a list's
selection rules and keys stay the list's. Segments' wiring puts each one's key, focus and pick on
what the slot draws for it, which makes them headless: the slot draws the whole row.
_Avoid_: behaviour, handlers, hit area

**Toggle**:
A switch or a checkbox: a block a style draws from Phantom's value (`checked`) and the flags, whose
press asks Phantom to flip the value; the slot never flips it
([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)). A switch sets a setting at once; a
checkbox is a choice a dialog applies with its answer.
_Avoid_: check, toggle button

**Segments**:
Several in a row, one of them chosen: tabs, or a segmented choice of a value. One kit part and one
slot for both ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)).
_Avoid_: tab bar (for a choice), button group

**Choice of two**:
Segments that are a choice of exactly two values (the hex's `sRGB | P3`), which a style may draw as one
control (Phantom Thieves: its switch with other words). It's no toggle: neither value is off, and a
screen reader hears two named options ([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)).
_Avoid_: binary toggle, switch (for the choice)

**Dropdown**:
The control that shows the chosen value with a chevron (`Phantom ⌄`) and opens a list of the values
under it, such as Settings' Style. The list is a menu.
_Avoid_: pop-up button, pop-up, popup

**Editor**:
A text field's editing, which Phantom builds and a field's slot places: Rune's text, typing, caret,
selection and IME with Phantom's handlers on it. A style may set its font and colors and draw the
frame, focus, refused and off looks around it and say where its text starts, never its behaviour
([ADR 0016](../docs/adr/0016-styles-build-input-blocks.md)). A field's wiring, in effect.
_Avoid_: input, text box (for the editor alone)

**Local state**:
What a block keeps between frames for one element in one window (a spring's position, an
activation's seed), made on first use and dropped once the window no longer draws the element.
View state: never stored.
_Avoid_: component state, animation state

**Zoom**:
How large every window draws, as a browser's page zoom does: 50, 75, 90, 100, 110, 125, 150, 175 or
200%, one for both windows and every style, kept apart from any theme (it's no Style setting).
⌘+ (also ⌘=), ⌘− and ⌘0 (**Actual Size**) in either window, View's items of the same names and
Settings' Appearance tab change it; the items are greyed at 50% and 200%, Actual Size at 100%.
Everything zooms together: sheets, popovers, menus and the command palette. A zoomed window has
that much less room in its own points (at 200% a window behaves like one half its size), so a
window **shows** no more of the zoom than leaves its view at least its minimum size (640×320
for the main window, 480×320 for Settings): at its minimum it shows 100%, and a larger window
shows it in full. The zoom kept never changes with the window.
_Avoid_: text size, scale (the display's), magnification

**Style setting**:
A value a style declares and the user can change, like Phantom's Tone or a style's animations on or
off. Any style setting can be set differently for the Light and the Dark Appearance. Phantom's own
are in the sheet's sections **Details** (Corners, Motion) and Colors.
_Avoid_: theme setting, option, variant

**Power saving**:
A setting of Phantom Thieves, Full Moon and Dark Hour: when motion that never stops (the scenery behind a window, a bar's
stripes, a button's drift, a title's shutter) stands still. On battery, Always or Never. Whatever it says, that motion also stands
while Phantom isn't the app in front. The system's own is named as the system names it: Low Power Mode,
Power Saver.
_Avoid_: battery mode, eco mode

**Shutter**:
Persona 3 Reload's one effect on lettering: slanted stripes leave a title outlined, and one edge fills it again. A title
_shutters_ ([SPEC](../design/persona3/SPEC.md#the-shutter)). Phantom Thieves' progress bar has a shutter of its own, which closes and
opens as its status changes.
_Avoid_: wipe (that's how a pane or a dialog closes), stripes, blinds

**Base color**:
One of the eight colors of Phantom's Colors setting (Background, Surface, Text, Accent, Border,
Danger, Warning, Success). Every other color follows one of them.
_Avoid_: primary color, seed

**Hex space**:
Which color space the hex in a color picker's field (`#rrggbb`, always hex) is in, said by the small `sRGB | P3`
switch beside it, shown only on a wide-color screen (on an sRGB screen everything is sRGB). A pick of a
color only P3 has flips it to P3, one sRGB holds shows sRGB; a hex typed is read in the switch's
space (sRGB to begin with, so a web hex means what it does on the web); flipping it by hand reads
the typed text in the other space, so the color changes and the text doesn't. A color that's Original or
Follow isn't set by a flip: it stays so, with no step of Undo, its hex written in the new space, until a hex is typed or a
color picked (a hex then is read in the space the switch shows); closing the popup untouched leaves it so.
_Avoid_: color mode, profile

**Follows**:
What a color does until it's set by hand: it's worked out from its base color by a rule, or, for a
base color, it's the style's own. Follow <Base> (or Reset, on a base color) makes it follow again.
A color set by hand is stored; one that follows isn't.
_Avoid_: derived (in the app's text), linked, inherits

**Appearance**:
Light or Dark, as the system sets it. Every style can be shown in either; a style says nothing about
it. The Settings tab named Appearance holds the themes and the App icon; in the app's text,
Appearance alone means Light or Dark.
_Avoid_: mode, dark mode, color scheme, side

**Theme**:
A named pair of halves: the style and settings the Light Appearance shows and the ones the Dark
Appearance shows. Often both halves are the same. One half of a theme can be copied into the current
theme without the other.
_Avoid_: look, look preset, preset, profile

**Theme half**:
A theme's **Light half** or **Dark half**: a style with its settings, as one Appearance shows it:
"Full Moon with its water Fast".
_Avoid_: theme look, skin, configured theme

**Saved theme**:
A theme kept by name, in the Appearance tab's Themes, a row each, in columns shared with
the current theme's: a **half chip** for both halves (◐), for Light (☀) and for Dark (☾), Edit… and Delete
(as wide as Save as…). A press on a chip **applies** that
(◐: both halves) to the current theme. A chip whose half is the current theme's, value for value, is
**in use** (◐: both are); nothing is remembered of where a half came from. Edit… opens it in the
**theme sheet** over Settings; while the sheet is open both windows show it (never kept), and closing
it shows the current theme again. The sheet's body is split down the middle, the left half ☀ Light drawn
entirely in the theme's Light half and the right half ☾ Dark entirely in its Dark one (a **joined**
row, one control for both, left-aligned in the left column where a split row's ☀ control is; a
**split** row, one per column; its Join or Split button turns one into the other, and only while one
style is in both halves; with a style in each half the columns are two lists, each with its own Style
dropdown first, nothing joined). A row's controls sit in one column after the label; where they don't fit whole
there the row is **compact** (the control right after the label's text, the halves alike), and where
not even that, **stacked**: a line of their own under it, both halves together, the Join or Split
staying on the label's line. Too long even stacked, a segmented control is a dropdown (Layout in [GUIDELINES.md](GUIDELINES.md)). **Only Done keeps** what changed, as one undo
step ("Edit of Night"); every other way the sheet ends (Cancel, Escape, ⌘W, closing Settings, ⌘Q, going
elsewhere: a place picked from the palette, another sheet opening) puts the theme back as it was
when the sheet opened and leaves no step. Customize follows the same rule. Inside the sheet ⌘Z steps
back one change at a time. Save as… keeps the current theme under a name; a name one has asks
whether to replace it. A name is never blank, and no two saved ones share one.
_Avoid_: saved look preset, profile, favourite; pick, load (for Apply)

**Current theme**:
The working copy that defines how the app looks now. It is
the first row of the Themes: its ☀ and ☾ chips show its halves and open its Edit…, and it has Edit… and
Save as…, no Apply, Delete or ◐. Its Edit… opens the same theme sheet as a saved theme's, whose
edits are the real settings, Done keeping them as one undo step and Cancel putting them back. Applying a saved theme, or a half of one,
copies it in; tweaking changes only the current one, and the saved one stays until it's replaced
(Save as… under its name).
_Avoid_: active look, active look preset, current look, current preset

**Half chip**:
A small square button for a theme's half (☀ Light, ☾ Dark) or both (◐, `circle.lefthalf.filled`),
drawn as the half it stands for: its glyph in that half's text color on its page (◐: split along
the diagonal from bottom-left to top-right, the Light's page top-left and the Dark's bottom-right;
its glyph is one ring on the same diagonal, the top-left half an arc in the Light's text color,
the bottom-right half an arc in the Dark's, nothing along the seam, for every theme alike). It carries no style name; its hover says what a press does ("Apply Evening's
Light to the current theme"). In use, it has a small check in its bottom right corner, in that half's accent; a ring means the keyboard is on it. That is Phantom's look; Phantom Thieves
draws it as a paper card ([SPEC: Chips](../design/persona5/SPEC.md#chips)).
The App icon's sheet has the same chips under each icon, ☀ on a light page and ☾ on a dark one. Like the theme sheet, the sheet is an **undo session**: ⌘Z in it takes back this visit's picks one at a time and it stays open; with none left ⌘Z does nothing; closing it makes the visit one undo step ("App icon: Dark Hour → Memento Mori").
_Avoid_: look chip, swatch, badge, pill

**App icon**:
The icon Phantom shows in the Dock, Finder and launchers (on Linux, the dock and the app grid,
through the menu entry's icon). It is not part of a theme. Either it
follows the current theme, or it's one icon always, or a light icon and a dark icon that swap with
the Appearance; any icon from any style can be picked for either half (its ☀ or ☾ chip), or for both (its ◐ chip, or a press anywhere else on its row), and so can
an image a person adds, or either half can follow the theme alone (Follow theme's ☀ or ☾). On a Mac the Dock keeps showing it on a pinned tile once Phantom has quit: the app keeps both halves' pictures (one, for one icon) in its preferences and a Dock tile plugin in the bundle (the `docktile` crate) shows the half of the Appearance it watches (#71). Following
the theme is the default; a half whose image is gone (removed, or moved on disk) follows it. An added image, of any size, must decode as an image (not just have an image extension); otherwise it's refused with a line under the list and never becomes a row. Added images are read off the main thread and kept scaled to 1024 px on the long side: until one is read, a half naming it shows the theme's icon and its row's picture is a placeholder. Follow theme's row shows the theme's icon for the window's Appearance. A chip
is in use as the Themes' are: ◐ while both halves are that icon, else ☀ under the Light
half's and ☾ under the Dark half's.

**Designed pair**:
A dark icon and a light icon made to go together, with a short name of its own ("Memento Mori"):
its row in the App icon's sheet's Pairs (as tall and wide as an icon's, with no chips, on the same grid), its two icons
split on the diagonal, picks both, and is in use while both halves are its icons, when the ☀ chip
under its Light icon and the ☾ chip under its Dark one are in use too; any two icons can also be picked one per half.
_Avoid_: icon set, icon variant

**Icon settings**:
The settings an App icon has of its own (the ghost's **Tile**, the color of the tile behind it; in each of Persona 5's seven, a **Primary color**, which every red
of a drawing is a shade of; in each of Persona 3's six too, its blues or greens), a Light and a Dark value each, kept outside any theme, as the App icon is. **Edit…** on
the App icon's row (the current theme's Edit… changes the theme's settings, as this the icon's; **Choose…** picks the icon) opens them while the icon shown has any. A color one is **Original** (the icon's
own colors: the shipped picture; the ghost's default), **Follow theme** (the colors the style of the theme's half that shows gives that icon; Persona 5's and Persona 3's default. Where that style gives none it's off, with why, and comes to Original. Phantom Thieves gives Persona 5's icons its primary color, Full Moon and Dark Hour give Persona 3's theirs, and Phantom gives them nothing. All give the ghost a tile, a ghost and eyes: Full Moon's and Dark Hour's a lit ghost on a dark tile in the Tone Dark, a dark one on a bright tile in Light. Phantom Thieves' differ by half, a red tile in Light and a red ghost on black in Dark. Phantom's are neutral: the tile is its Background, the ghost its Text and the eyes the tile's color (cut out of the ghost), never its Accent, so an untouched Phantom theme is a light tile with a dark ghost in Light and the
reverse in Dark) or set by hand in the color picker, the style colors' own (P3 on a wide-color screen, with its `sRGB | P3` switch for the hex: **Hex space**). A tile past sRGB is drawn as Display P3: the Dock gets a Display P3-tagged image, Finder one at each size from 16 to 512 pt at 1× and 2× (given one size, macOS stores a P3 image as sRGB below 1024 px), and the previews are drawn wide. The Dock and Finder show them
as kept: Customize's picks reach them on Done. Finder's is written to the app bundle off the main thread, one write at a time, the newest winning, and remembered by a hash of the drawing: a changed color writes it again, an unchanged one doesn't. As with a picked icon, Finder keeps the Light or Dark half from launch or the last icon change (a Light/Dark flip rewrites nothing), shows the stock icon after an install until Phantom's next launch, and going back to the stock icon removes only Phantom's own.
Customize is laid out as the theme sheet is: a ☀ Light and a ☾ Dark column, a row for each setting, **joined**
(one swatch for both halves) or **split** (one each), with the editor's Join or Split button, only while the same icon is in
both halves; with another in each, every row is split and has none, and each column sets its own half's icon, its cell empty where that icon has no such setting. A row starts joined where its two colors are the
same as they show, split where they differ (the editor's rule: not stored, and a color set in one column keeps its row
split, as does Split). Join copies Light's color into Dark where they differ. Join and Split are discarded unless Done keeps them, like any other change.
Customize's footer has **Restore Defaults**, as the theme sheet's: every setting back to its default, in both halves (one button) or, with another icon in each half, a pull-down of Light, Dark and Both; greyed where there's nothing to restore; one step of Undo, kept by Done, dropped by Cancel; also in the command palette over the sheet. The icon chosen and the images added aren't settings of it, and stay.
_Avoid_: icon theme, tint preset

## Notices

**Notice**:
A short line in the status bar about something that happened: an add, the settings reset, a
failure. It stays until it's dismissed with ×, or all of them with Dismiss all. A
condition, something that holds while it's the case (a disk short of space, a drive that isn't
connected, a default folder that can't be reached), is no notice: it has a natural place in the
window and is shown there while it holds, from the latest update, so there's nothing to dismiss.
The notice list is only for what has no such place.
A notice's **line** (in the status bar) holds only words Phantom writes, short and known in advance:
"Added the torrent", "Can't open the file", "Download limit undone" (a setting's name is Phantom's).
A line fits the bar whole (Layout in [GUIDELINES.md](GUIDELINES.md)). A reason, however long, is the list's ("Couldn't add the
torrent"; "The folder it was going into was moved, renamed or deleted while it waited" under it).
Anything from outside goes in the **list** behind it: file paths, file names, torrent names (and
names a user gave a Look Preset), errors from macOS or a peer, a change as "old → new" ("10 MB/s →
2 MB/s"; the setting's name stays in the line), the settings a reset reset ("Invalid settings were reset"). A
**path or a link** has a line of its own in the list, cut in the middle with "…" when it's longer than the popover's width (a path by its segments: its first and last stay longest; the whole of it on the hover);
one that a sentence has to name is a piece of that **sentence** (below); a failed magnet add shows the link's name (`dn=`) if it has one, else the
link so. A **reason** is short words under the name that never repeat the line ("The new
destination's disk is full", not "Not moved: …"), with the path under it ("Something is already
at"). A notice whose path is on disk has **Reveal in
Finder** (the torrent list kept aside, a part not saved, files a refused Delete's undo left in
place); a failed Open of a file that isn't there has **Show folder** while its folder is. A
warning or error offers what the person would do next, when Phantom can do it: at most three buttons,
the likeliest first, named by what happens, in sentence case. **Try again** (a failed add, Move,
Delete, Pause or Resume, an undo the connection failed, a setting the service couldn't change or undo) runs the same command as before, on the failed torrents only, so every
safety rule, refusal and clash dialog applies again (a setting's undo offers it only while its change is the newest of the service's, which is the one an undo takes); an add goes again into the folder
chosen for it; pressing it takes its notice away, so it runs once, and the focus rests in the list, on no
other notice's button. A Delete the drive's missing Trash refused also has **Remove** (the torrent leaves, its files stay). A failed Move also has **Move to…** (the torrents left), and a failed Rename **Rename…**: these two
keep their notice, with its buttons, until the Move or Rename is sent (cancelling the folder picker, the
clash dialog or the name field, or leaving the name as it was, sends nothing), then it goes; a Move of
several sent in part takes it away too; one picker opens at a time; a failed Open of a file that isn't on
disk has **Check** after Show folder. A button that no longer applies is not shown: its torrent is
gone (a torrent removed and added again is another, as is one whose id a new torrent list gave out
again), its command already went through, or the
service says it can't run now. A receipt has none. The bar shows the newest notice's line in its own color (a receipt
is never amber), then
a tiny button: the **pill**, the count of every notice in the kind of the worst severity among them (a
count, not a place: no "1/7"; it shows from two notices), then ›. The words are its label: a click
on them presses it, and pointing at them lights the button, not them. It always opens the list, at the newest, even for a lone notice; only × (or Dismiss all)
dismisses. The list shows one notice at a time: with several, a top row (‹ 2 of 3 › and Dismiss
all) over a hairline, with none for a lone notice; then the notice, its mark (✓ done, ⓘ nothing was done ("Already in the list"), ⚠, ⛔), its line
and × on its own line, the names, why, and its buttons, the first the default. The popover is as wide as the widest notice in the list needs, the same
on every page (it changes when a notice arrives or leaves): a path counts for its real width, and at 480 pt (or 70 % of the window, whichever is less) it is cut in the middle; never under 320 pt (less in a window under 460 pt), which fits the pager and Dismiss all. The bar has no Undo: "Undo ⌘Z" is in the list, and ⌘Z does it anywhere.
The connection's words beside it are short and fixed too ("Connecting…", "Disconnected",
"The Phantom service isn't answering", "An old app version is still running", "Phantom was updated"), with no ›, red while the dot is, as an
error notice's line is ("Phantom was updated" is a warning: amber dot, normal words). While the connection is wrong the list's area says so in its place (never
"No torrents": the app doesn't know what the service holds), with why or what to do, and a button (Show log; **Restart
service**, for a service that doesn't answer as the app starts ("Restart it to use the app as normal") or an older one
that wouldn't go ("Close it to use the app as normal"), which ends that process by force and starts a new one: never
done without it, and a service that answers again connects by itself; none once ending it failed, for whatever reason
("Failed to close it. Please restart your computer", the reason in `service.log`), and the app goes on by itself if it
goes or answers; Restart, which starts the app again once this one has quit); the toolbar is off and the totals empty. The totals
are the speeds alone (↓ and ↑), none with no torrents.
_Avoid_: alert, message (the thing is a notice; its button says Dismiss all), live notice

**Hard to reach**:
The status bar's word, in "Connected"'s place beside an amber dot, worded "Peers can't connect" (the condition keeps its name here), while peers on the internet likely can't connect
(**Reachable** in the [root glossary](../GLOSSARY.md)). A condition, not a notice: nothing dismisses it, and it's
gone once it no longer holds. Not a button: no ›, no popover. Its hover says the likely cause and what to
do; Settings ▸ Network has the whole, a card above the settings that mend it, with a button where
Phantom can open the place (System Settings, for Local Network). Reachable, or not known yet, the window says nothing.
_Avoid_: offline, unreachable, firewalled

**Sentence**:
Words of Phantom's with paths and torrents' names in them, each a **piece** of its own down to the screen, as a
`span` is in a web page: "Folder ~/Downloads/…/Album doesn't exist". A notice's line, a reason, a refusal and a warning are sentences.
A path in one is cut to the line's room and shows the whole of itself on its own hover; the CLI prints the
sentence whole. A plain string is a sentence of one piece.
_Avoid_: rich text, formatted message

**Timed notice**:
A notice that leaves by itself once the notice list (the bar's popover) has been closed long enough:
a **receipt** (Added the torrent, Already in the list, an undo's "Back in the list" or "Renamed back", a setting undone, "Copied the
magnet link") 5 s after, an **action's notice** (Removed, Deleted, Moved to the Trash, Renamed, with its
Undo button) 1 minute after. Its clock runs only while the list is closed: opening the list stops
it, closing gives every timed notice in it its full time again, and one told while the list is open
starts no clock until it closes. It leaves whether or not it's the one the bar shows, as a dismissal
would. Warnings, errors, the settings-reset, and torrent-list-set-aside notices and a partly failed undo are until dismissed. A
notice's length is its `Lasts`.
_Avoid_: toast, transient notice, auto-dismiss

**Error notice**:
A notice of severity Error, "Couldn't undo the change" (or "Couldn't undo the Delete", with the
names in the list) among them, for a setting as for a torrent: where errors with no better place show: the adds made outside the window
(files dropped on it or opened from Finder, a magnet clicked in a browser), Add file…, the folder
picker and failed commands. In the status bar in the error color, the pill red, explained in the
popover a click opens (an error never opens it by itself), and dismissed with ×; a batch of adds stays one notice ("Couldn't add 2 of
5", each failure under it as its view). What the service refuses is a notice, the field's own add
too ("No peers have this torrent"). What's known before anything is sent stays on the control: a
**tooltip**.

**Tooltip**:
Why something can't be done, known before anything is sent, on the control clicked: a disabled
button's (Resume with nothing paused), Add's with text that isn't a link, a name the Rename field
can't take (under the field, until the next keystroke), a blank theme name Save as… was given (under its field too, which keeps the focus; it also goes once the focus leaves the field or the pointer comes onto it, as it covers the first theme's ☀ ☾ ◐), a greyed item of the row menu, ☰ or the file menu
(on a press, as a greyed button's; the Mac's menu bar can't, AppKit giving a greyed item no click: it keeps its hover tip). One shape, a raised surface with a single hairline (Layout in [GUIDELINES.md](GUIDELINES.md)). A
hover's explanation (what a clash's choice does, once the pointer rests on it for 0.5 s) is one too. It's Phantom's own block (`kit/src/popover.rs`), not the system's tooltip, so it looks the same everywhere.
A tooltip about text that isn't allowed (Add's link, a name in Rename, Move, New Folder, a file's Rename…, Save as…) is the same block with a small error icon before its text; its text stays the text color and its field gets no error outline.
_Avoid_: error note, red bubble, alert

## Commands

**Command palette**:
A panel over the window (⌘P) listing **entries**: the commands available for the selection, each
with its icon and key (those for the selected torrents, then for the files selected in the details
pane, then the app's own: Add file…, Undo named after what it takes back, Sort by…, Torrent list columns… and the
zoom), and **places** of Settings: Settings…, each tab, the App icon, Themes, the editor of the current
theme and of each saved one, and the two on/off settings (Keep awake, UPnP), which flip at once. No row
for a control inside an editor or a typed value: Settings is one jump away. A choice among several
(Move to… a folder, Sort by… a column) is one row that opens a **second step**, its choices in place of the list;
Escape, or Backspace with nothing typed, goes back. A folder is never a row of the first step, and no
command is ranked by hand: the order is the natural one and recency. Each group is under a muted heading naming what it acts on (the torrent's or
file's name, "3 torrents", "2 files", "Phantom", "Settings"); a heading shows only while one of
its entries matches. Typing filters by words: every word typed must match the entry's name (a command by its letters
in order, a setting more strictly), or its **keywords** (single words people type, never shown, and
not always ours: Delete has "remove" and Remove "delete") or its section ("torrent", "file", the
place of a setting), the last two by a word's start. Name matches rank first, then words that begin
the name, then whole words over prefixes, then names of fewer words; names of as many keep the order
they have with nothing typed; the group with the best match first; ↑ ↓ move. The list is ten lines' height, a
heading being one (as tall as a row), or the whole lines a low window has room for, and shows no scroll bar.
Return runs a command, flips an on/off setting (the status bar tells so, with Undo), or lists a Choice
setting's options (Escape goes back a level, from the list it closes), Themes' ending with
**Show in Settings**; ⇧Return runs without closing the palette. A command that asks for more starts its usual flow (Rename… the header's name
field, Move to… the folder picker). With nothing typed, **Recent**, the last 3 settings or places
picked (kept in memory only), comes first.
Some entries have **trigger words**: such an entry is listed once one of them is typed, so never with
nothing typed (Recent apart); one with none is always listed. Those with them are what's one of a set
(a tab of the details, a page, a priority, a saved theme, another torrent), an on or off setting, and a
button of the page or sheet in front; the rest act on what's selected or current or on the app. The
triggers are the entry's name and keywords, matched from a word's start, and any one of them is enough
("off" lists Priority: Off), none forgiving a typo. Each torrent but the one selected alone is a group of
its own that way, its name the trigger, matched anywhere in it: "pause deb" lists Pause under Debian,
"deb" all of its commands.
_Avoid_: launcher, quick open, command bar

**Copy ▸**:
The row menu's and the file menu's submenu of copies (#87), the palette's a command each. A torrent's:
**Name**, **Path**, **Info hash**, **Magnet link** and, only once it was renamed, **Original name**;
a selected file's: **Name**, **Path** (on disk), and, only for a placed file, **Original name** and
**Original path** (its name and path inside the torrent as published). Each copies the whole value,
never what a cell or the header cut with "…", a line for each selected torrent or file that has one,
and the status bar says what was copied ("Copied the info hash", "Copied 3 paths"). The torrent list's
⌘C stays Copy Magnet Link; with the Files list focused it is Copy File Path (a line each), also as Edit ▸
Copy words it. In the palette they're worded for what they act on: "Copy info hash", "Copy file path".
_Avoid_: share, export

**Menu bar**:
macOS's, at the top of the screen: Phantom, File, Edit, Torrent, View, Window, Help. What doesn't
apply is greyed there; Redo and Cut are left out instead when no field has the focus. The
right-click menus and the palette leave out what doesn't apply, but the right-click menus grey a
torrent's commands while an Undo puts it back (#468). Copy copies the selected torrents' magnet links, a line each, and Paste
adds what's pasted (Copy Magnet Link, or Copy Magnet Links with several selected; Paste and Add),
in a field the text. Copy magnet link acts on all selected, so Copy ▸ in the row menu, the palette, Edit ▸ Copy
and ⌘C all offer and word it alike, from its one declaration.

**Case in menus**: One name per command (its declaration in `commands.rs`), cased by where it's shown: title
case in the menu bar and the main menu ☰ ("Move To…", "Remove (Keep Files)"), sentence case in the
row menu, the palette and dialogs ("Move to…", "Remove (keep files)"). The Torrent menu lists the
row menu's items in the row menu's order.

**Band**:
The strip across the top of the main window, the same on every OS: the window buttons, the toolbar
(the link field, Add, Add file…) and, off the Mac, the main menu, with no title bar of the system's
above it. Its free room moves the window. What the OS puts at its two ends is the band seam's
(`platform::band`, `WindowFrame`: one adapter per OS). The ends swap with the window buttons' side;
the field, Add and Add file… keep their order. Not the details pane's *header* (the name's lines) or
the list's column *header*, which keep that word.
_Avoid_: header (for the band), title bar, toolbar (for the whole band), header bar

**Window buttons**:
The window's own close, minimize and maximize: the traffic lights on the Mac, Rune's GNOME-style ones on Linux where the compositor leaves the frame to the client (else the system's own, above the band, and the band has none). They
sit where the OS puts them, in its order (GNOME's `button-layout`: by default close alone at the
right), in every style; a style may restyle them, never move them.
_Avoid_: traffic lights (for every OS), caption buttons, decorations

**Main menu**:
The ☰ button in the band off the Mac, at the end away from the window buttons, and its menu: the
menu bar's menus (File, Edit, Torrent, View, Window) as its submenus, then Settings… and Quit
Phantom, with the menu bar's items, keys and greying, built from the same declaration. A tap of Alt
or F10 opens it.
_Avoid_: hamburger, app menu, primary menu

**Columns menu**:
The menu on a right-click of the list's column header: it hides and shows the columns (all but the
last one showing), as View ▸ Columns does. Not the main menu.
_Avoid_: header menu, main menu (for this)

**Menu entry**:
Linux's way into Phantom from the app grid and the dock: `io.github.hugeletters.phantom.desktop`
in `~/.local/share/applications`, named after the app id the windows report, and its icon in the
hicolor theme: the default App icon's SVG, or, while another is chosen or the default customized,
that one drawn into PNGs (256 and 512 px), for the half the Appearance shows. Each picture has an
icon name of its own, the app id and a hash of the picture (`io.github.hugeletters.phantom-1a2b3c4d`),
which the entry's `Icon=` names: GNOME Shell takes a new name a few seconds after the entry changes,
but never reads a name's files again. The GUI writes them at each launch (not a headless one, nor
one on another data dir) unless they're already as it would write them, so they point at wherever
it last ran from, and the icon again whenever the App icon or the Appearance changes; the pictures
before are removed once the icon has been still for 15 s. `scripts/install-linux.sh` has it write
them too.
_Avoid_: launcher, shortcut

**Restoring**:
The Status column's word for a torrent an undo has been putting back for half a second (#468): a
quick put-back never shows it. The app times it from when it first sees the torrent being put back,
until it's back or the undo is refused; the service lists no such status. Not for an undo waiting
behind a Move of the torrent, which shows Moving. The greyed toggle's tip says "Coming back from an
Undo".

**Focused torrent**:
The selected torrent the keyboard is on. Space in the list, and Torrent ▸ Pause or Resume, go by
it (so with running and paused torrents selected, the menus show Space beside only one of the two): the one its row's button shows decides, ❚❚ pauses every selected torrent, ▶ resumes every one (an Error shows ▶: Space retries it).
_Avoid_: current torrent, active torrent

**Show all N** (#1332):
The button in a clash dialog and Resume's Replace dialog that unfolds a list of every file asked about: the one asked about now
marked, the answers so far beside those answered. Only to read; folded by default, and it stays unfolded for the next file.
_Avoid_: details, expand
