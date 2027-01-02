# A style builds its input blocks; Phantom wires them

A building block that takes input (a button, a highlight) is a slot a style fills
([ADR 0004](0004-themes-override-building-blocks.md)), and the style builds the whole element:
its size, its shape, what it draws past its edges. A Persona 5 button is a slanted paper slab
that swells and tilts; a small Phantom button and a small Phantom Thieves button needn't be the
same size. Phantom keeps the behaviour, and hands it over in one piece.

**What the slot gets.** The block's data (for a button: its key, label, whether it's primary, its
kind and size, its shortcut hint) and its **flags**, what it's doing now as the wiring last saw
it: hovered, pressed, focused, disabled, the default button. Pressed is the same from the pointer
and the keyboard: down while a pointer press is held on it, or while Space (Return, for the default
button) is held with the focus on it; and any press with no pointer held on it (a key, Return on
the default button from elsewhere, an assistive press) shows as pressed for 0.12 s at least, even
one that turns the control off as it lands (Add, taking the field's link), which lets the key go. The slot is called each time the
view is built, so a change of flag shows at once; what the style does with it (snap, ease,
wobble) is its own business.

**The wiring.** With the data comes the block's `Wiring`: the key tests and scripts find it by,
the press (by pointer, Space, and Return for the default button), focus (a Tab stop, first in the
Tab order), the press on a dim control that says why it's off, accessibility, and the handlers
that keep the flags.
- By default Phantom attaches it to the whole element the slot returns, so a style that doesn't
  care writes nothing.
- `wiring.attach(part)` puts it on an inner part instead, so what overflows the part (a slab's
  copies sliding out behind it) takes no clicks or hover.
- `wiring.attach_with(part, Attach { key, press, hover, pressed })` turns off any part of it, each
  the same way, for a style that handles it itself:
  - `key`: the style keys an element of its own around the part, with `wiring.key()`;
  - `press`: the style puts `wiring.press()` (the press, or while the control is off the press that
    says why) where it wants it; Space presses the focused part's press, so a style that leaves the
    part without one presses on Space itself;
  - `hover`, `pressed`: the flag stays false.

**Words that act for a button.** Content beside a button can be its label (`Button::build_in_label`),
as an HTML `<label>` is. The label is then the control: it takes the pointer, press, focus and key,
and its name is what's written in it. The part the style attached is only read out. The slot draws
from its flags as always and isn't told, so a style that lights a button by its own hover must draw
from the flags for the words to light it; every style does for a tiny one. The status bar's notice
is built this way and has no slot: a mark, a sentence and a tiny button (`Size::Tiny`) of the kind
its worst notice has, with › after its label. The size alone decides the shape: Phantom's is the label in a pill with ›
beside it, Phantom Thieves' a plate holding both. Phantom's lights up and takes the focus ring on the
button's own area only, whether the pointer is on the button or on its words.

**What isn't the style's to decide.** A table row's own button (`Size::InRow`) and a press in a line of text
(`Size::Inline`) are no Tab stops: the wiring sees to it, however the slot attaches it. The room round a row's button is
the kit's as well.

**A place says how big it is.** Where the screen keeps a place of a fixed size, the slot is told it, and no style
repeats the number: a row's button (`Size::InRow([w, h])`), a chip (`HalfPicture::side`), a list's picture
(`PictureData::side`), how far in a popover's tail is (`Float::Popover { tail }`). The other way round, where the size is
the style's and the screen lays out round it, the screen measures what the style drew (the status bar's mark).

**A list's row and a control are two lengths.** `Spacing::row` is how tall a list's or the files' row is, which a
style may make taller (Persona 3 Reload: 30 points, 26.5 of white under 3.5 of room for the bar's edge); the list's
least height, five rows, and the details pane's sizes count it. `Spacing::control` is how tall the segments in a row of
settings are, the line that names a theme sheet's halves and, 4 points less, a Rename field in a list's row: 28 in every
style, whatever its rows are. A dropdown is a button, as tall as the style makes one.

**What's heard is the kit's.** A style only draws: the kit puts the screen's words on what a slot returns and hides from
a screen reader everything else in it, so nothing a slot draws loses, changes or doubles them.

**What an element is found by is the kit's.** The kit keys what a slot returns (the scrim, a mark, a picture).
A slot that keeps state between frames is given a key for it
(`ScrimData::key`, `MarkData::key`, `PictureData::key`).

**What goes on is in the kit's words.** A progress bar's slot is told one of ten things any app's progress does
(`Doing`: running, moving, checking, sharing, queued, waiting, paused, done, unknown, failed) and how far it is
(`Bar`: a fraction, no telling, or nothing to measure yet). Phantom's fourteen statuses are mapped to them once
(`gui/src/views/progress.rs`). Several share one, so the slot gets the status's own word too (`ProgressData::words`): a style
that shows a change of status (Phantom Thieves' shutter) goes by the word, and shows one from Missing files to Destination
unavailable, both failed.

**One wiring per kit part.** Each kind of control, a part of the UI kit, has a wiring of its own,
and a slot gets only its part's: a button's slot can't reach a field's change, because the compiler
refuses it, and a test needn't. Every part's wiring has the same core:
- the key, the focus (Tab stop, first in the Tab order, the default button), and the flags
  (hovered, pressed, focused, off);
- `attach`, `attach_with` and `reach`;
- the hand-over to a kit component that has handlers of its own.

Each part adds only what's its alone: the button its press; the toggle its value and a toggle
that carries the new one; the field its text, its change carrying the new text, and its submit;
the highlight whether it's chosen, and its select, open and menu. In the code a
part's wiring is `Wiring<P>`, the core once for every part `P`, and what's a part's alone on its
own `impl` (`ButtonWiring` is `Wiring<Press>`): a core struct inside each part's wiring would need
every core method forwarded, or a `Deref` standing for inheritance.

**The area that takes the pointer is the idle shape and the shape shown now.** A control whose
shape changes with its state (a slab that swells and tilts on hover and shrinks on a press) takes
the pointer wherever it is at rest and wherever it's drawn now: people aim at what they see, and a
shape change must never move the area out from under a pointer that was in it, or the control
flickers (the hover goes, the slab shrinks back under the pointer, the hover comes back). So the
wiring stays on an element with the idle shape, which never moves, and `wiring.reach(el)` makes a
drawn element inside it take the pointer for the control too: over it the control is hovered, and a
press on it is the control's. Phantom Thieves reaches its slab as the hover poses it (swollen,
tilted), which holds the smaller pressed slab inside it; what's drawn (the copies, the shadow, the
letters) takes none.

**Focus is the style's.** The wiring turns Rune's default ring off: a style shows focus its own
way, from the `focused` flag, and gets no ring unless it draws one. Phantom's own button draws
its ring 2.5 points out, as before; Phantom Thieves holds a cyan copy under its slab. Most styles
other than Phantom would draw their own, so a ring by default would be the one most turn off.

**Local state.** `ui.local::<T>(key)` gives a block state of any type, per element key in the
window it's drawn in: made on first use, dropped once the window's view no longer builds the
element. A style may as well keep its own state by closing over it. A helper on it,
`ui.spring(key, name, target, spring)`, returns a value gliding to its target on a spring
(stiffness and bounce: ω and ζ), on the window's clock, and keeps frames coming until it settles;
`ui.clock()` is that clock, for a block drawn from time itself (a shape whose corners drift), and
reading it draws another frame, so a block reads it only while it moves.
That's how [ADR 0010](0010-component-state-as-eased-amounts.md)'s eased amounts are drawn now: a
helper a style may use, no longer a store every themed block goes through. Local state is view
state: it never reaches the model or `gui.json`.

**Commands stay Phantom's.** A block slot draws and places what Phantom does; it never changes
what a press does or which commands are offered
([ADR 0013](0013-commands-declared-once-offered-by-what-is-shown.md)). A style that needs other
behaviour needs a screen of its own (a view slot): a later decision, made when a style needs it.

**A toggle carries a value, and the value is Phantom's.** A switch or a checkbox is a block like
the button, with one thing more: whether it's on. Phantom keeps the value and the command that
flips it; the slot gets the value in the block's data (`checked`) and draws from it, and the wiring
says it to assistive technology (the role, switch or checkbox, and checked). A press, by pointer,
Space or (on a switch) Return, runs the toggle's command, which flips the value in Phantom's state;
the next build hands the slot the new value. The slot never flips anything and keeps no value of its
own: what it keeps in local state is how it moves (a knob gliding toward where `checked` puts it),
so a value that changes for another reason (an undo, the service refusing it) draws the same way as
one that came from a press. The rest is the button's: the flags, the wiring, the area that takes the
pointer, focus as the style draws it. A kit control a style builds the toggle from works the same
way: the toggle's wiring hands it the value (`checked`) and `on_toggle`, which carries the new
value, and a value the toggle already has changes nothing.

A toggle can be disabled like a button: `Toggle::disabled`, then `flags.disabled`, no press, no hover,
and the slot draws it. Phantom disables none yet. Phantom's own switch and checkbox fade to half, as
its buttons and fields do (the checkbox's label with it). Phantom Thieves' checkbox goes grey (its
box grey for paper, its red wipe a darker grey, its label muted). Its switch goes grey too (the bar
and wedges grey, the word dark grey in a light grey rim) with a fat deep red strike through it,
rising to the right (the user's pick, desk 7f224815).

A slot is still a style's or its parent's as a whole, so a block never mixes two styles' geometry.

**The room around a block is the style's sizes.** A block that draws past its box (a slab swelling
and tilting on hover) needs room around it, and the screens keep the sizes they lay out with in the
style's `Spacing` ([ADR 0004](0004-themes-override-building-blocks.md)'s tokens). A style that
needs a taller band sets its `toolbar` height there, as Phantom Thieves does (50 points, Phantom's
40): no new seam. The window buttons stay centred in whatever height it sets. The room between the toolbar and
the list is one more (`under_toolbar`: Phantom 0, Phantom Thieves 4), so a style moves its controls away from the
list's panel and the list stays. So is the room past a
list's edges, where a highlight may draw (`list_bleed`: Phantom 0, Phantom Thieves 5, for the right end of a
selected row's band; on a dialog `dialog_bleed`: 0, and 12): where it's 0, every list lays out and clips as before it existed.

**A text field: the style frames Rune's editing, and never takes it over.** A boxed single-line
field's slot gets the field's data (its key, placeholder, prefix, the height the screen gave it) and flags
(focused, refused, empty, off), its wiring (`FieldWiring`) and an `Editor`: Rune's text editing with
Phantom's handlers on it (`on_edit`, submit, keys, change), which it places once, boxed in
rune-kit's box or plain inside a frame of its own. Phantom keys what the slot returns. A field has
no hovered flag until a style needs one.

**Where the text sits is the style's length.** A style sets `field_text` in its `Spacing`: how far
the field's text sits in from either end (Phantom 8 points, Phantom Thieves 12, its slab's). The
`Editor` puts the text there, boxed or plain, so a style draws its frame inside its own box and
the whole box takes a press. A screen that opens a field over a text (Rename, over the pane's name
or a file's) lays out with the same length: the field reaches `field_text` left of the text, so
the text stays where it was in every style.

**What stands before the text is the field's prefix.** A file renamed in its row keeps its folder
(`Making of/`) in front of its name, inside the field: `FieldData::prefix`, empty for every other
field. The slot draws it in a grey of its own (`Editor::plain_after`); it's no part of the value or
the selection. Where it's too long it's cut, and the text keeps room to type in. A field in a row is
on `Ground::Chosen`, which a style may draw otherwise: Phantom's has no box there, only the row's
fill and an accent line, and Phantom Thieves' slab is smaller, inside the red band.

**The room around the field is the style's too.** A style sets `field_margin` in its `Spacing`:
how far its frame draws past the field's box on each side (its rim, its shadow, a refused copy,
the shake), Phantom none, Phantom Thieves 10, 8, 11 and 9 points (left, top, right, bottom). A
screen that sets a field where something else is close keeps that room clear, so the frame fits
where it's placed: Rename keeps it in the pane's header, around the name, before the size and over
the path's line, and the header is that much roomier in that style, the name shown or edited (the
model lays out the pane with it). The text inset is the field's padding; the margin is the room
around it. A field set in open room needs nothing. `button_margin` is the same round a button in a list that
clips it, as the reveal buttons of the conflict dialog are.

**Off is a flag the style draws.** A field that's off (Add's link field with no service to add to)
is told so, and Phantom makes what the slot returns inert: it takes no focus, typing or press. The
look is the style's, as a button's off look is: Phantom's is the field at half its opacity, as the
screen drew it before; Phantom Thieves' is its button's off look on the slab.

| the style may | the style may not |
|---|---|
| draw the frame, the focus, the refused and the off looks, past the box if it likes | move the text from where `field_text` and the middle of its height put it, so nothing moves as a field opens or closes (a refusal's shake aside) |
| say where the text sits (`field_text`), and the room its frame takes around the box (`field_margin`) | draw past `field_margin` |
| shake the whole field briefly as it's refused (the frame, the text, the caret and the selection, as one), back where it was within a moment, and not at all while the window reduces motion (`Ui::reduced_motion`) | shake the text apart from its frame: the letters would slide inside a still slab |
| set the text's font, unless the screen set one to match a text the field stands in for (Rename's heading) | change the caret's behaviour, selection, IME, typing, undo, the keys, or what the value is |
| set the text's and the caret's color, and the selection's | change how the text reads: transform it (upper case, ransom letters), hide or replace characters |
| draw the placeholder (it gets the text and `empty`), inert, one line | change the field's height when the screen sets one |
| keep local state and springs, as any block | draw the refusal's note: the screen draws it, the one shared look (the error icon before the text), which becomes the kit's Tooltip part |

Refused shows as the style likes but never as a red outline: the note says why. The rest of
the field's look is the style's, as any block's. A style that wants a field that behaves
otherwise (a search field that completes) needs a screen of its own, as with commands above.

The field's wiring is for a style that builds the field from a kit component of its own: it
holds the text (`value`), and hands out `on_change`, carrying the new text, which Phantom puts in
its state and follows with the field's own change, and `on_submit`, Return's. Phantom attaches
nothing to a field: the editor takes the focus and the keys. Every rule in this table still holds.

## When a slot is added

(The user, 2026-12-28, #1552.)

A new slot is allowed only when two looks have to build different elements for the same thing, and no existing slot could do it if told one more fact about what the thing *means* (its tone, that it's chosen, that it's happening now). Slots, kinds and flags are named for what a thing is, never for the screen it's on.

The kit never decides how a thing looks: it says what the thing is, and the style draws it, even a line between two groups.

## What a style builds on

A whole style builds on kit's neutral basis (tokens, lengths, and the plain mark) and takes nothing from the parent it's handed. The parent, the app's own look, is for a style that is only partly drawn. A style in a crate of its own must be whole, and depends on `kit` and Rune only.

What belongs to the app and not the look, such as a mascot as the status mark or the App icon's colors, the app's adapter for that style puts in its slot.

`Style::build(settings, parent) -> Built` returns a whole look. `parent` is a function, `fn(dark: bool) -> Built`,
that gives the look the style builds on, light or dark as the style asks:

```rust
fn build(&self, settings: &Values, parent: Parent) -> Built {
    let parent = parent(true);
    Built {
        blocks: Blocks {
            button: Rc::new(button::slab),                        // its own
            mark: warning::block(pal, parent.blocks.mark.clone()), // its own, some cases its parent's
            ..parent.blocks                                       // the rest its parent's
        },
        ..parent
    }
}
```

- **The app hands the parent in**, in one place (`ThemeHalf::build`), and in Phantom it's Phantom at its defaults
  (`phantom::built`). So a style names no other, and the same style stands on another app's look.
- **"Draw this one as my parent does"** is a call of the parent's slot, which the style's slot keeps. It gets the same
  `Ui`: its tokens, texts and icons are the look's own. A dash a partial style leaves to its parent is set in that style's type.
- **It can't loop.** A parent is built before the slot that keeps it, so it can't reach that slot.
- **Local state** is the window's, by key and type, whoever's slot asks for it. If a slot and its parent's glide something of
  the same key and name (`ui.spring`), it's one spring. What the view stops drawing is dropped, so a slot
  that goes from its own drawing to its parent's starts that one afresh.
- **A style that extends one it knows** calls that one's `build` with the parent it was given. There's no list of
  parents to walk: a chain is one function calling another.

**What only this app asks of a style isn't in `Style` or `Built`,** which are the kit's (`kit/src/style/`, #1552): which App icon
goes with it, the icons it draws from settings, the ghost's colors, and a screen it lays out itself. gui asks those through a
trait of its own, `AppStyle`, in `gui/src/style/mod.rs`, whose answers do for a style that has none of them.

## Kit components

A style may build a control out of a UI-kit component that has handlers of its own: rune-kit's
`Switch::new(checked).on_toggle_tx(..)`, its button, checkbox, text input. Besides `attach`, the
wiring hands its parts out for it (the user's decision B), each part's handlers from its own wiring:
- a button's `wiring.on_press::<S>()` is the press as a closure for the kit's `on_press`; a
  toggle's and a field's wirings hand out theirs, carrying the new value. `S` is the window's state;
  a mismatch panics at build, as a handler of the wrong state does in Rune.
- `wiring.flags()` is readable for the kit's builder: `disabled`, and the block's data carries
  `checked`, `value`. Hover, pressed and focused are the kit's to draw, so they stay false.
- `wiring.hand_over(el)` puts the finished element in place: it takes the control's key, its Tab
  stop, first focus and default button. The kit supplies its role, name, focus and press.
- The style turns attach off by never calling it: taking a part (`on_press`, or another part's
  handler, `hand_over`) is the hand-out, and Phantom then attaches nothing. A control is wired one way: both
  attached and handed out would give it two press handlers (a press runs twice) and two focus owners,
  so the second call **panics**, as does a part handed out twice or an element not put in place.
- A style mixes: one control from the kit, another plain, Phantom Thieves keeps `attach`. A disabled
  control does nothing; the press that says why it's off is attach's alone.

**Rejected, A: wrapping the kit's element in the wiring** (`attach(kit_element)`). The kit's element
owns the focus and the keyboard: it's the focusable element, with Space, Return and the focus ring
already on it, and a second focusable wrapper would be a second Tab stop and a second press. A text
input is worse: it owns its keys (typing, selection, Return), and a wrapper that presses on Space
would take the space out of what's typed. The kit also draws its own hover, press and focus, so the
flags the wrapper tracks would only duplicate them. Handing the parts to the kit keeps one owner for
each of them.

The per-style tests run for a test-only style built from rune-kit's button: a mouse press and
Space each run the command once, focus is drawn, a disabled control does nothing.

## The Highlight

The Highlight is the kit part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 3) every row,
item, tab and segment Phantom draws goes through: how it shows it's under the pointer, chosen,
the cursor, in use or off. A style that draws it changes every list, item, tab and segment
at once, while Phantom still lays them out.

**What the slot gets.** `Fn(&Ui, &HighlightData, content: El, &HighlightWiring) -> El`:
- the variants: the **shape** (row, item, tab, segment), what it's **on** (the ground, or a surface
  over the window), whether its list selects **several**, its **index** among its siblings, and for
  a segmented control whose selection **slides**, whether this is the sliding **indicator**, and `passing` (below);
- the flags: hovered (a press held on it counts), selected, focused (the list's cursor, or the
  keyboard focus on a segment, a tab or a tile), the only one its list picks, which the keys move (`sole`: the folder
  browser's row, the palette's), in use (an App icon some appearance shows), off.
  There's no pressed: a highlight shows no press of its own, in any style (the user, `b78475dc`:
  "not every state has to be telegraphed"), as Phantom's never did;
- the content as the screen laid it out: a row's cells at their widths, a palette item, a tab's
  label, a segment. It's the part that takes the pointer: a style draws in and around it and may pad
  inside it. It may also move a row's content inside the row's place (Phantom Thieves' step), if the
  place itself stays, takes the pointer everywhere, its very ends included, and is the box a screen
  reader gets. The place never moves (an offset, a turn, a scale), whatever its look does.

**Who uses it.**

| Shape | On | Where |
|---|---|---|
| row | ground | the torrent list, the Files list |
| row | float | the folder browser, the App icon list |
| item | float | the command palette, a menu's rows (so a dropdown's list too) |
| tab | ground | the details pane's Files and Info, Settings' pages in a style that draws them itself |
| segment | ground | Settings' segmented choices (the selection an indicator sliding between them) |
| segment | float | the color popup's sRGB and P3 |

A menu's rows are lit by the focus, which the pointer moves (`HighlightBuilder::lit_by_focus`), so `hovered` is never set.
The lit row is `selected`: it has the focus, and a key moved it there or the pointer is on it. The row whose submenu is open
is `selected` and `in_use`. A look that leaves out the wiring's `hover`, as Phantom's does, has Rune draw the light itself, with
no frame of the view; then the light never sets `selected`.

**The room round a row is told, never worked out from whose row it is** (#1552):
- `room` is how far past its box a style may draw. A menu's rows end at the menu's edge, so theirs
  (`Spacing::menu_bleed`) is out over it, and the menu says so (`over_edge`): a list with as much room of its own
  between its rows and its edge isn't one.
- `end_room` is how much is empty at the right end of a table's row, in the header too (`Spacing::row_step`): a style
  may move the content right by as much with nothing leaving the list. It's 0 where the content reaches the end, as on
  a dialog. How many rows the list selects says nothing of it.

Settings' tabs are the segments slot's ([below](#segments)).

- `vacant` is the place in a grid for one more, which adds it ("+ Add image…"). `lit_by_focus` is a row whose light
  follows the keyboard focus, which the pointer moves (a menu's).

**Phantom's own slot** draws each screen as it was drawn before the kit, by what every slot is told: a row on a panel is a
table's, one with no `index` a grid's, one that's off only to read, an item `lit_by_focus` a menu's. No slot is
told which screen it is (it was, by a `Place` and a `TabsPlace` only Phantom's was to read, until #1552). Unifying Phantom's look is
the user's call, a question each. Chosen so far (`742bb9fb`): one hover color, eased, on every row, item and segment;
one selected fill, the palette's too; the chosen segment slides; the App icon rows keep their tiles.

**A mark that slides.** A style says in `Blocks::slides` what the mark of a list goes from row to row on, a spring for each
of its parts; none, and it's on its new row at once (Phantom, Phantom Thieves). A screen says only which list a row is in
and which one it is there (`HighlightBuilder::nth`), rows with a heading between them being two lists'; the kit keeps
where the mark is, and no view is built while it moves. While it's on its way over a row, the slot gets the row without
it (`flags`, content) and `HighlightData::passing`: the row's content built again, as it is on the mark, which
`Passing::over` draws in a window that moves with the mark. So each thing on the row has its own colors on both sides of
the mark's edge, with no part marked and nothing for a style to recolor. At rest there's one copy. The second takes no
pointer and no focus, and a screen reader doesn't hear it. For it a row that slides is built with `build_sliding`, a
table's cells are made again by `Ui::rows`, given the table's columns, and a cell is an `El`. The kit, not the style, turns
off Rune's color fade for a row's words in the frame the mark comes to it, goes, or sets off towards it (the row is then
drawn as selected before the mark is there). A mark further than two rows from its
new row sets off two rows away; to a row that isn't built it's there at once, as it is under Reduce Motion.

**The wiring.** `HighlightWiring` is `Wiring<Highlight>`: the core, plus what's the Highlight's
alone: whether it's chosen, the press that picks it, the double-click that opens it, its menu,
and the handlers that keep its flags. The content keeps the screen's key, role and focus (a
segment's Tab stop, a list's cursor), so the core's own key and focus are off.
- By default Phantom attaches it to all the slot returns.
- `wiring.attach_highlight(part, HighlightAttach { select, open, menu, hover })` puts it on
  a part and turns any of it off; the style then puts `wiring.on_select()`, `on_open()` or
  `on_menu()` where it wants them, or leaves the flag false. With `hover` off no view is built for the pointer: Phantom's
  rows are so, and Rune paints their hover, and the icon of a torrent's toggle by it (`El::group_color`). Nothing in a row is a
  region of its own (`El::retained`) while it rests: Rune then adds and drops rows with no view built as the list scrolls.
- `wiring.moves_on_hover(&moving, change)` has the pointer move what the style keeps on springs (`Ui::moves`) itself, with
  no view built (#1768). `hovered` stays true to the pointer in a view built for anything else, and the style says the same
  from it there. What moves is drawn at rest too as it can set off at any time, from `Live` values or on a canvas; one with
  a `LiveRev` of its own is painted again only as its own row moves. Nothing in the content may go by the flag.
- A list's selection stays the list's: a click, ⌘ and ⇧ with a click, a double-click, the keys
  (arrows, ⌘A, Return) are rune-kit's table's own and live on the list, not on a row; a row's
  wiring is its menu and its flags.

**Focus is the style's**, as a button's: Phantom's outline round the cursor shows only while the
list selects several, as rune-kit's did; Phantom Thieves points a cyan shard at a row or an item,
and under a tab or a segment runs a cyan sliver along the foot (the user chose the shard for rows, `61155e8c`, and
the sliver for tabs, `4db16bef`, and for tabs and segments both, `2f6e5a27`).

**What sits on it takes the style's ink.** A style has its own tokens, text included (the user,
`131fadb7`): `Grounds::chosen` is the ink of everything on a chosen highlight, which hands its content
a `ui` whose every text and icon ink is it ([grounds](../../design/ui-kit.md#grounds-what-a-part-sits-on)). Whatever is built
in a highlight of any shape can ask its `Ui` what the highlight is doing (`Ui::within`), by the flags the highlight slot gets:
the kit hands them down, to a table's cells too (`Ui::rows`), and outside a highlight they're all off. `Grounds::chosen` is given
that `Ui`, so a style may have another ink on the row the keys are on. Phantom
sets none, so its rows keep their inks on its blue; Phantom Thieves sets paper on its red band.

## Segments

Segments are the kit part for several in a row, one of them chosen: tabs, or a choice of a value (the user's design,
`131fadb7`; one slot for both, #1552). It's headless: a screen gives `ui.segments(key, label, words, selected)`,
with `.tabs()` for tabs, and what a pick does; the look's `segments` slot draws it whole, so a style can move what's
between the segments (a slab sliding from one to the next), which a Highlight each can't. Phantom Thieves tried that
slide on its tabs and went back to a wipe per tab (the user, `fc196a2b`).

**What the slot gets** ([`SegmentsSlot`](../../kit/src/segments.rs)):

- `draw`, `Fn(&Ui, &SegmentsData, lead: Option<El>, &SegmentsWiring) -> El`: the control's key and name, its
  segments (each its key and words), the one chosen, whether they're `tabs`, whether it's `small` (as tall as a field
  beside it), and `lead`, what the screen puts in the
  row before them (the details pane's one-line header), drawn as is. Where it lies is the `ui`'s ground.
- `width`, `Fn(&Ui, words, small) -> f32`: how wide a choice of these words is, so a row knows when it no longer fits and
  is a dropdown. The kit can't measure what's drawn: Rune's measure knows no equal columns.

**The wiring** (`SegmentsWiring`) carries the behaviour, Phantom's in every style: `segment(i, el)` puts segment
`i`'s key, role (`tab`, or `radio`), name, whether it's chosen and its focus on what the style draws for it (Tab
reaches the chosen one; the arrows pick the one beside it, wrapping); `ordered(i, el)` puts the chosen one first in
the Tab order where the screen asks; `pick(i)` is the press that picks it, for the element that takes the click (a
Highlight's select, so a segment still hovers as a Highlight does); `group(row)` makes the row holding them the tab
list or the radio group; `focused()` is the tab with the keyboard focus, for the style's focus mark (Phantom Thieves:
a cyan sliver along the tab's foot); a choice's segments are Highlights, which hear it themselves. A style that draws
the row as rune-kit's `SegmentedControl` hands it the picks (`segmented`) and puts it in place (`hand_over`); the
control keeps its own keys.

**A choice of two as one control** (`one(draw)`): a style that draws both values as one, as Phantom Thieves does with
its switch (the user's decision, desk `a8162383`; [`two_words.rs`](../../thieves/src/two_words.rs)), gets a wiring
for the whole:

- **It stays a choice.** It puts two radios in a named group, unseen under what the slot draws: a screen reader hears
  two named options, Tab reaches the one chosen and the arrows pick the other, as in every segmented choice.
- **The pointer and Space take it as one control,** as they do a switch: a press anywhere on it, or of Space, picks the
  other value, and the focus goes there with it. The flags are the whole control's, so the focus moving between its
  options changes nothing the slot draws.

**The kit's neutral drawing** of a choice (`kit::segments::choice`, and `choice_width`) is one framed row of equal
columns, each a Highlight's segment, the selection an indicator sliding between them. A slot calls it: Phantom's for
every choice, Phantom Thieves' for three or more, where its Highlight lights it.

**The two looks.** Phantom: a choice is the neutral drawing; tabs straight on the window (Settings' pages) are rune-kit's
`SegmentedControl`, and on a panel (the details pane) labels over an accent line, each a Highlight's tab. Phantom
Thieves: tabs are Highlights, on plates on the window; a choice of two is its switch.

**Who uses it:** Settings' pages and its choices, the details pane's Files and Info, and the color popup's sRGB and P3
(small). The `either` slot, for a choice of two, is gone (#1552): it was a choice with two segments.

**Drawings that keep moving.** A highlight's look may change with time, not only with its state
(Phantom Thieves' sliver whose corners never rest). A drawing that never rests is drawn as it's
painted, through `ui.canvas_on_clock`, so the view isn't built for it: the sliver is. Reading
`ui.clock()` in a block builds the view on every frame, so it's for motion that ends. A background's loop, which
answers nobody and tells of no torrent, is drawn by `ui.turning`: a few pictures a second, only in the window
that's in front, and none while the style saves power (Phantom Thieves' stars). It hands out how far round the loop is as an
`Amount` (`kit/src/amount.rs`), which a drawing either binds to or reads:

- **Bound** (`at.live(…)`), a shader's number follows it, and a picture builds nothing. The stars and both Persona 3
  sceneries are bound.
- **Read** (`at.get()`), what's drawn is built again for each picture, alone, with no view built. That's for a drawing whose
  shapes or elements are others in each: Jose's sky and the flag at its foot, and Phantom Thieves' warning star.

Each picture is kept until the next, so a frame drawn for something else only copies it.

**While the machine is busy** (#1825) what never stops gives way, in every style and with no style knowing of it. The window knows
one number, how much of a frame's time is to spare (`kit/src/spare.rs`, `Spare`): all of it, halved with each frame that comes late to
the screen, and doubled again after 0.3 s without one, or up to 2 s if they've been coming late for that long. What's drawn may
ask for its share by what it is (`ui.spare(Gives::Endless)`). `ui.turning` and `ui.canvas_on_beat` do: their pictures come twice
as far apart each time it's halved, down to 2.5 a second. Something else that's to give way gets its own name in `Gives`, and
there its own part of the same number.

**Saving power** (#1439). `ui.still()` says when what never stops stands still: under Reduce Motion, and while the
style saves power (`Built::power_saving`, against what `gui/src/platform/power.rs` hears from the system). A drawing
with no end asks it; one that answers the person and ends asks `ui.reduced_motion()`. A style with neither a setting
nor endless motion leaves it at its default.

**The details pane's way in and out.** A style says it in values (`Built::pane_motion`: `enter` and `leave`, each a `Pace`, a
time or a spring, how far it `lean`s on the way, and how far it reaches
`under` the status bar's edge); it doesn't draw it. Phantom's is 0.18 s both ways; Phantom Thieves' is a
spring in, a stiffer one out, a lean, and 26 points under the bar's torn top. `gui/src/views/pane_motion.rs` moves the pane, the divider and the list's foot as one piece,
through `Ui::moves`: the view is built as it sets off and once it has landed (`Moves::LANDS`), not on the way.

**A torrent's row coming and going.** In values too (`Built::row_motion`): how far to the right it comes from, how long it takes in and
out, how far past its place it goes, and how long the rows below take to make room. None leaves it to Rune, as in Phantom.
The list is laid out as it is now from the first frame; `gui/src/views/row_motion.rs` moves only where its rows are drawn, the
same way as the pane, and draws one that left as a picture over the list. What came and went is the difference between two
snapshots of one connection (`Listed`), so a sort, a scroll or a reconnect can't set it off.

**A style's faces** (`Style::fonts`) are font files built into the app. The two windows hand every style's to Rune's text
engine before their first frame (`style::add_fonts`), headless runs too, so no window names a style to have them. A style
with none sets its text in the faces Rune and the system have.

**Springs without the view.** A highlight's springs are stepped by the window's poll (`Ui::moves`), and
what they move is drawn at paint or laid out again by Rune, so a hover builds the view once and not for
each of its frames (100 torrents: 21.0 → 3.5 ms a frame), or not at all where the pointer moves them (`moves_on_hover`). A padding can't be laid out that way, so a row
that steps is an element of its own, its place, with the content between two spacers whose widths move.
The price: three more elements for each row, and a table says how many rows it has (`out_of`), so that the kit puts
each row's place in the list on its cells: the list would number the outer element.

## The Surface

The Surface is the kit part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 2) that something
drawn over the window sits in: the frame, not what's in it. The user's choice (`c829966e`, 1 A): the
style gets the pieces and places them, as the segments' does, since a style that only drew behind a
finished dialog couldn't move its title.

**What the slot gets.** Three things, each a function of the look:
- **draw**, `Fn(&Ui, &SurfaceData, SurfaceParts, &SurfaceWiring) -> Vec<El>`: the surface's key, its
  level (a dialog's or a sheet's), the window, the title's words and which of them are a file's name (what a
  style cuts when the title is too long), the width its content asks for if it does (a sheet's), whether it
  `closes` by a × of its own, the body and the buttons as the screen built them, and the padding at the
  body's sides (`body_pad`: a sheet's body clips what it scrolls, so it's wider than its content), and what
  the modal is for (below). It returns the frame's elements, never the scrim;
- **scrim**, `Fn(&Ui, &ScrimData) -> El`: what covers the window under every modal
  ([below](#the-layer-of-modals)), and how far along its leaving is;
- **room**, `Fn(&Ui, &SurfaceData) -> Room`: how wide the body is, and how much of the window's height
  the frame takes, so a list is sized before the frame is drawn. The style works it out with the code
  that draws the frame, not from a number written beside it (the user: "ideally should be
  derivable"), and a test holds the two together.

The colors and fonts of what sits on it are the look's `Grounds::secondary`, in the `ui` the surface
hands the screen to build its body and buttons with. Phantom sets none.

**The wiring** (`SurfaceWiring`) carries the behaviour, Phantom's in every style: `panel(el)` puts the
key, the role, the focus kept inside, Escape and the dialog's keys on the element that holds it all;
`close(draw)` builds the × from its flags with its press on it, or nothing for a sheet, which has
Done; `reach(el)` makes a piece drawn past the panel's box take the pointer as the panel does.

**A destructive button** is an emphasis of the Button (`ui.button(..).destructive()`): one whose press
takes something of the person's away: a file to the Trash, a saved theme. Phantom draws it as a secondary one,
except while it asks (`asks_first`: the first press turns it destructive and red, the second acts).

**What it's for** (`SurfaceData::kind`, `Option<ModalKind>`) is said by the screen that opens it: a
question, or one whose own action puts something in the Trash. A style may mark it, as Persona 3 Reload
does with its "?" and "!"; every other style ignores it. A style doesn't work it out from the buttons.

**A picture as the content** (`ui.button(..).picture(..)`, the ☀ ☾ ◐ chips): `ButtonData.picture` says what
it shows, a theme's halves in their own colors or the two appearances alone, and `ButtonData.selected` whether
that is in use. The style draws all of it, the in-use mark too; a press is wired all the same.

**Closing is the style's**, through the exit below: a style's surface says how many seconds its exit
takes, and `SurfaceData::gone` how far along it is. Phantom's says none, and leaves as it did.

**Who uses it:** the main window's four dialogs, and Settings' three sheets. What floats beside something
is the [Backdrop](#the-backdrop)'s.

## The Backdrop

The Backdrop is the slot of the Ground part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 1): the
background of a window, of a panel on it (the list, the details pane, the status bar), of Settings' cards and of each of their
rows, of a heading among a theme's editor's rows (`Backing::Heading`), of the line of a list's column titles, and of every line between two groups (`Backing::Rule`): a menu's, those between a card's rows, the one where a sheet's body or
the notices scroll under what stays, and those across a theme's editor's halves. `Fn(&Ui, &BackdropData, El) -> El`: the slot gets the element as the kit laid it out, with its content,
and draws behind and around it. It takes no wiring.

- It never moves or resizes the element, unless it's a float (below), but may turn a line between two groups (`Backing::Rule`); a
  menu's has the room of the style's `Spacing::menu_rule`. What it draws past the edges (a rim, a
  shadow) takes no layout room and no pointer.
- A panel whose list draws past its edges says so (`bleeds`), and the slot doesn't clip it.
- A panel says where it lies (`PanelPlace`): above the divider, below it, or at the window's foot. A style may cut the
  facing edges of the two at the divider to match (Phantom Thieves' are one tear) or keep still the end that stays put
  in a resize.
- The slot may draw over the content at an edge that cuts it: Phantom Thieves' panes have a bent foot, whose rim lies over the
  rows. The kit cuts the rows straight at the box, so such an edge wanders into the box and never out of it.
- What's in a panel or a card is built for `Ground::Panel`, and what's straight on the window for
  `Ground::Main`, so a style can treat the two apart without knowing the screen.
- An element's background is drawn after those of all that's in it, a window's after every other on its page. So it may go by
  what they left in the window's local state: Phantom Thieves' stars aren't drawn where a pane covers them.
- A panel at the foot (the status bar) reaches the window's sides and foot, its content's margins in it, and what's in it
  is built for `Ground::Panel`.
- Settings' tabs are straight on the window and have no backdrop. A style draws its tabs in the `segments` slot:
  one that gives them plates there does it by the ground, `Main`, not by the screen. A strip of their own was rejected (the user, 2026-12-25): Phantom's window isn't split
  into a header and a body.

The room between backgrounds is the style's `Spacing`: the window's `margin`, the `divider` (which the model
lays the pane out with), `foot` over the status bar, `page_top` over Settings' first heading or row, and `card_rows`, what's
between a card's rows: a line, which the style draws, or room and no line. A length says no more than the room it names: where
it once drew or left out something too, or changed how rows lie, that's a value of its own (#1552).

**One separator.** The kit says where a line is and never how it looks. A style tells one line from another by its ground, as it
does everything: between rows on a panel, on a dialog, in a float. Where a line crosses a theme's editor's halves, each
half's look draws its own part, and is told the look of the other (`BackdropData::beside`), so that two halves of one style can
agree on a color that reads on both. One look in both halves has that look's own card, told the same.

**Rows that are one list.** A card whose rows are one list (the themes' card: the current theme, then the saved ones)
is a `ui.joined_card`, not a `ui.card`, so the view says which it is and a style never guesses it.

- Its rows are `Backing::Joined { first, last }`; every row of a plain card is `Backing::Row`.
- A style that sets a card's rows apart by room (`CardRows::Gap`, Phantom Thieves') leaves none in it, so its rows touch
  and can be drawn as one shape (the toothed field). One with a line between rows (`CardRows::Hairline`) draws it as any
  card.
- A row's place changes as one comes or goes, so a slot that keeps a row's drawing keeps it by its place too.

A heading in a theme's editor is a background of its own too, the whole line of it, in either half its look's: Phantom,
Phantom Thieves and Persona 3 have a band of the window's color there, Jose's shop nothing, its sheet's glass being one.

Phantom's own slot fills them as before; a row, a panel at the foot and a list's header have nothing of
their own there.

The line of a list's column titles is a background of its own (`Header`, as wide as its panel) and not a ground: the
titles are a kind of text ([`Column`](../../design/ui-kit.md#text-what-it-is-not-how-it-looks)), so a style knows
what to set on it from that alone. The hairlines under the titles and between them are the table's, in the color the style
says (`Backdrop::table_lines`), clear where its own band does without them. A style that ends what scrolls in a dialog, a sheet or a popover hard
rather than fading it says that too (`Backdrop::cuts_scroll`), and draws each edge (`Backing::Cut`); when there's more past one
is the kit's to know. The headers' presses, their sort mark and what a screen reader hears stay the
table's.

**What floats** is a background too: the notices popover, the color picker, the command palette, the menus with their
submenus and the notes under a control (`Backing::Float`), drawn through `ui.floats` (`kit/src/float.rs`). Phantom keeps the content, the place, what
closes it and the focus; the style draws only what's behind it.

- For a float the slot may turn, scale, shift and fade the element with its content. Its place, and where Rune
  flips it, stay those of the box as laid out.
- **Its closing is the style's**, through the [exit](#exits): `Backdrop::exit` says how many seconds it takes, and
  `BackdropData::gone` how far along it is. Phantom's says none, and keeps Rune's fade.
- **The command palette** is two pieces to a style: its search row, on a background of its own (`Backing::Search`) that
  may turn with the field in it, and its rows. `PaletteParts::of` takes the float's element apart, for a style that moves
  the two apart. How big they are and where they lie is `Spacing::palette`.
- What leaves is the content as last built, where it last was, even if its anchor has gone. It has no scrim, no
  modal and nothing to press, and a place of its own in the tree, so Rune gives the focus back at once.
- A float is its key and its anchor: one control's tooltip leaves as its neighbour's comes. One over a dialog
  leaves over that dialog, or with it if the dialog goes too.
- **A `.help` tooltip is Rune's to time and place** in every look: when it comes and goes, what covers it, its box in
  the window. Phantom leaves the drawing to Rune too. A look that draws them itself says so (`Backdrop::draws_tips`,
  apart from its exit) and has Rune draw it in nothing
  (`ui.help_look`), and after each frame the window hands Rune's open tooltip to its root (`kit/src/hover_tip.rs`), which
  floats the same words in the same box: no screen does anything for it. Rune says only the words, so a key in one
  is a word too, not a keycap. Rune's headless runs (`--snap`, `--script`) have no such moment after a frame, so
  they show none in such a look; `HeadlessStepper` and the tests call `drawn` themselves.

**A scroll bar is the kit's part** (`Ui::scroll_bar`; a menu taller than its window has one). Scrolling, dragging, paging and
the thumb's place and length are Rune's and the kit's. A look that draws its own says how wide its thumb is
(`Backdrop::scroll_thumb`) and draws it (`Backing::ScrollThumb`) inside the box's right side, where what scrolls leaves it
that much room. The thumb is painted under what scrolls, so a row's highlight covers it; the pointer still reaches the bar
there. A look that says nothing has rune-kit's bar.

## The Divider

The Divider is a slot of the Rule part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 10): the gap
between the list and the details pane, which a drag moves. `Fn(&Ui, &DividerData, El) -> El`: the slot gets the
gap with its height, cursor, drag and hover on it, and draws in it. It takes no wiring.

- **`hovered` is exactly where a press starts the drag,** since both are the gap's own. What the slot adds takes
  no pointer.
- **`dragging` lasts from the press until it's let go or cancelled,** wherever the pointer is, out of the
  window too.
- **`up` and `down`** say whether it can go further that way, from the pane's own limits, so a style can show one.

Phantom's slot is its grey bar, the same whatever the flags. Phantom Thieves shows
nothing but under the pointer and in a drag (the user, 2026-12-25).

## The column title

The column title is a slot: each title in any table's header. `Fn(&Ui, &TitleData, El) -> El`: the slot gets the
title, the end it's set at, its sort, whether its column is being moved, its place's width and left edge, and the
place, with the cursor, hover, press and drag on it. `TitleData::hovered` and `pressed` say what the pointer does; the
view is built for the pointer only where a style asks. It takes no wiring, what it adds takes no pointer, and none
of it is heard: a screen reader hears the header's title and sort from the table.

Every title sorts. A table turns on more by what it passes in `Titles`: a drag that moves a column, and a handle of
its own on a column's edge. The torrent list passes both, the file list neither. A style isn't told which table it
draws. Phantom's slot tints the title's background under the pointer, more strongly while pressed or dragged.

## The page cut

A style may end Settings' page under the tabs in a shape of its own. The page cut is a slot of the Ground part
([design/ui-kit.md](../../design/ui-kit.md) §2, part 1), `Fn(&Ui, &PageCutData) -> Vec<El>`, with the two numbers of
its threshold. With one, the page scrolls up to the window's top, behind the tabs, and the slot erases the rows past
its edge and draws over them, under the tabs. Phantom has none: its page ends in a straight line under the tabs' band, as before.

- **The cut never moves** (the user, 2026-12-25: "the cutoff is basically always there, just invisible"). It
  depends on the window's size, the tabs' box and where the first row rests (`PageCutData::tabs`, `rests`), never on
  the scroll. Only what's drawn along it comes and goes.
- **The slot is told `past`, not the offset:** whether the page is scrolled past the threshold, which has some slack. The
  view is built once as that changes, so scrolling still builds nothing.
- **The background is drawn once** (the stars on Phantom Thieves' poster move). The slot doesn't paint it again
  over the rows; it erases them (`PageCutData::erases`), in a layer the kit puts the page in, so the background shows
  as it is, whatever moves on it. A second drawing of the poster would need the same clock and another run of its shader.
- **What's cut away is the window's.** The slot covers it with boxes it hands to `PageCutData::above`: a press there
  drags the window, nothing under them is hovered or pressed, and the wheel scrolls the page. Everything below takes its own
  clicks, in what is the tabs' band too.
- **The keyboard brings the whole row into view,** clear of the cut, not only the control that takes the focus.

## The Picture

The Picture ([design/ui-kit.md](../../design/ui-kit.md) §2, part 16) draws the App icon's pictures (the user,
2026-12-26): `Fn(&Ui, &PictureData) -> El`. It takes no wiring: its row takes the input, or a button round it.

- **`shows` says what, never where:** one icon, a designed pair as one picture, the place for one more, or a flat color.
  Two icons side by side are two pictures. One that's of one Appearance alone says which: beside a setting's value, or
  where it's edited, under a heading that says which.
  `side` is how big the list's or the sheet's place for it is; none beside a setting's value.
- **`active` is its row's:** under the pointer, with the keyboard or chosen (a swatch's: its button's, under the pointer). A row's content is told by
  `HighlightBuilder::build_with`, which hands it the highlight's flags, so a part in a row can move with it.
- **The size is the style's** beside a setting: the row grows with it. In the list a picture has a place as tall as
  the row's content, and may draw a little past it.
- **An icon is two things** (the user, 2026-12-29, #1684): its drawing, a full square with its colors to every edge, and the
  form a system gives it, on the Mac round corners and a margin. `Art::image` is the icon as the system shows it, which
  Phantom's look previews; `Art::drawing` is the square itself, for a style that frames it. Both come from one SVG
  (`gui/src/style/icon/square.rs` takes the form off). It's rendered when a style asks for it, and kept as long as the style
  keeps it: a look that never asks pays nothing. A person's own file has no drawing.
  Windows and GNOME cut no icon to a shape: each brings its own, on a see-through ground
  ([Windows](https://learn.microsoft.com/en-us/windows/apps/design/iconography/app-icon-design),
  [GNOME](https://developer.gnome.org/hig/guidelines/app-icons.html)). Linux shows the Mac's form today.

The Picture also draws a color swatch (`Pictured::Color`). A swatch is pressed itself, so a **headless button** is round
it (`Button::headless`): the button slot isn't asked, the content is all there is to see, and Phantom's behaviour goes on
it. The picture is told what the button is doing (`active`, `pressed`, `focused`, `open`). Any preview can be made
pressable so. `Blocks::picker` draws a color picker field's frame, marks and focus, and `Spacing::picker_apart`
says how far the popup stands off its swatch.

Phantom's slot draws the same whatever is being done to a picture. Phantom Thieves cuts each picture out of its icon once,
into pixels already turned. An element turned with an image in it costs Rune a layer: 17 for the 17 cards on the
sheet, against none.

## The layer of modals

A dialog that took another's place used to bring a scrim of its own while the first one's left, so the
window lightened, or darkened twice, for a moment. A scrim belongs to the window, not to a dialog: one
place (`kit/src/layer.rs`) puts in order what floats over a window's page, in both windows and for a
sheet over a sheet.

- **One scrim.** It comes with the first modal, under all of them, stays as it is while they change, and
  leaves with the last. It waits 0.05 s before it leaves, so a modal that opens a frame or two after
  another closed finds it untouched.
- **The order:** the page's own popovers and menus, the scrim, the modals leaving, the modals open, then
  what's anchored in the topmost. Focus and Escape go to the topmost modal, which is Rune's rule for the
  last one drawn.
- **What's anchored in a modal is one object with it.** A popup, a menu or a tooltip pushed after a modal
  hangs on it: it's drawn at the modal's scale and opacity, and leaves with it. A style scales its modal by
  `El::scale`, which an anchored overlay takes from its anchor; a matrix it doesn't take, and the popup
  drifts from its control as the sheet opens. The style says how opaque the content is by
  `wiring.shows(&opacity)`, a `Live` value.
- **No registration.** A modal is on the layer because it's drawn through `ui.surface`. Popovers and menus
  over the page keep their own places; they can come onto the layer the same way once one needs it.

## Exits

By the time something closes, the model has let go of it: the view no longer draws it, and no style
is asked to. `ui.with_exit(key, seconds, draw)` (`kit/src/exit.rs`) gives any part drawn over the page
an exit of its own (the user: "a generic util for exit animations so we can make any custom exit
animation"). While the view calls it, it draws what `draw` returns for a `gone` of 0. Once the view stops, the
window's root draws `draw(gone)`, `gone` running up to 1 on the window's clock, and then drops it.

`gone` is an `Amount`, as a background's loop is. An opacity, an offset, a turn or a scale is bound to it
(`gone.live(…)`), and a shape painted from the clock reads what's bound. Then the view is built as the part
sets off and once it's gone, and not on the way. A part that reads it (`gone.get()`) has the view built for each frame: Persona 3's
circles are cut into its dialogs, its palette, its notice and its details pane (`cutout_circles`), which Rune binds to
nothing. `gone.rests()` says that it's neither leaving nor coming back.

- **It's a picture.** `draw` holds the elements as they were last built, so nothing shows later data. It's
  inert and hidden from a screen reader, under whatever opens next; keys, clicks and the focus are the
  window's already.
- **It's the window's local state.** The model and its messages don't know of it: to the app it closed at
  once, whatever closed it, a click, a key or the service's answer.
- **Shown again on its way out,** it comes back from where it is. With Reduce Motion it goes at once.
- **A part that doesn't use it** costs nothing. A row, which leaves from inside a list, needs its list
  to say where it's drawn meanwhile; that's for the part that first wants it.

## Considered options

- **Face slots** (Phantom builds the element, the style paints inside it): one code path for every
  style's wiring, but it fixes the element's box, so it lies about a style's shape and size.
- **Decorations** (Phantom's block stays, a style adds layers and a tilt): can't replace a label
  (ransom letters), and mixes two styles' geometry, which ADR 0004 rules out.
- **`ui.parent()`, this `Ui` with the parent's blocks:** the parent's slot would set its texts and icons in the
  parent's blocks too, so Phantom Thieves' dash would turn to Phantom's type. The `Ui` would also have to carry a
  second set of blocks, and which style is drawing.
- **The slot handed its parent's slot as an argument:** every slot of every style would take one more argument, for the two
  that use it.
- **Each style naming its parent** (`Style::parent`, as it was): a style in a package of its own would need
  Phantom's. It also took two types (what a style draws, and every block resolved) and a walk along the chain to
  join them.
- **A sealed token only `attach` makes, so forgetting the wiring won't compile:** with the default
  attach there's nothing to forget.
- **The focus ring in the wiring, a style turning it off:** nearly every style but Phantom would
  turn it off.
- **A list's selection in the Highlight's wiring, on a part the style picks**, as a button's press is. The
  click's selection rules (⇧ extends from the anchor, ⌘ toggles) are rune-kit's table's own and
  out of reach, and a style moving the row's hit area would only buy the flicker the button's rule
  exists to stop.
- **Rune's own exits for a style's closing** (`El::transition`; built first, for the dialog): presets, so
  the slabs couldn't turn nor the text go first, and they play only for what the window's input
  caused, so a dialog the service's answer closed vanished. The user took the drawn one (`2bce5354`).
- **A scrim per modal, the second one's drawn at once when there's a first:** each modal has to know what
  else is open, and the hatch still jumps as one's drawing takes over from the other's.
- **A popup that waits for its sheet to settle:** a press while the sheet opens would seem to do nothing, and
  closing would still part them.
- **Rows: the cells handed as columns, the slot laying them out.** The header is laid out by the
  same widths; a style that laid out its own cells would part them.
- **A field's slot builds the editor from the value and Phantom's handlers:** each style would
  rebuild what IME, the caret and selection need, and could get it wrong in a way only that style
  shows; the `Editor` keeps the editing in one place and lets a style change only how it looks.
- **One text inset for every style** (8 points, the first build): a frame that wants its text
  further in had to draw past the field's box, and that sliver took no press (Phantom Thieves' slab
  reached 4 points out). A style draws its own frame, so it says its own inset (the user's B).
- **A lighter frame where a field opens in place** (Rename: Phantom Thieves' slab with no shadow
  over the pane's name), so the frame fits the room the screen has: every tight place would get a
  look of its own. The style says the room its frame takes, and the screen keeps it (the user's
  choice).
- **Only the frame shaking on a refusal, the text still** (built in round 3, so the letters don't
  jump as they're read): side by side, the user kept the whole field shaking, as first built.
- **The screen dimming a field that's off** (Add's, at half its opacity, from outside the slot):
  every style showed a faded copy of its field rather than an off look of its own, while buttons
  draw theirs (the user's B).
- **A field's look of refused as a ring in Phantom's error color:** the user ruled out a red
  outline on any refused field; the note, with its error icon, says it.
- **A store of eased amounts Phantom keeps for every block:** a style that draws from flags alone,
  or eases its own way, pays for it anyway; the spring helper on local state gives the same.

## Consequences

- **What Rune gives for the shape that takes the pointer** (`gui/src/tests/shaped.rs` holds each):
  - a turned (`rotate`), leaned (`slant`), scaled or skewed element is hit by its drawn shape, not
    its upright box; a polygon painted on a canvas is hit by its element's box, so a style puts the
    wiring on an element leaned or turned as its shape is (Phantom Thieves' slab: a `slant` as its
    cut leans, within 2 points of the painted corners);
  - there's no custom hit area: an element is hit by its own box, through its transforms. An empty
    element with a handler is an invisible hit area, and `inert` makes a subtree take nothing;
  - a child drawn past its parent doesn't widen the parent's area for a press, and a child shrunk
    or leaned inside it doesn't narrow it. A child that takes the pointer (any hover handler) does
    hover its parent where it overflows, but a press there needs a handler of its own: that's what
    `reach` adds;
  - Rune keeps the hover on a pressed element while the press is held, and finds what's under the
    pointer again only when it moves, so a flicker shows with a hand on the mouse, not a still
    pointer: the tests move it a twentieth of a point each frame.
- **A style can put the wiring in the wrong place** (on a sliver, under a decoration that takes the
  pointer, on a shape that moves), or turn off the key or the press and not put them back, and only
  that style would show it. Tests run for every style and every style begun: every wired control
  takes a press at its part's middle and either side of it, and from Space while focused; with the
  pointer just inside either end of its idle shape, near the corners and at the middle, it stays
  hovered and then pressed, frame after frame, and the press lands; and it draws itself
  differently when focused, since a style that forgot focus would draw nothing. They count a press
  by the control's own press running, whichever element took it, so a style that turned off the
  press and put it elsewhere passes, and one that dropped it fails; they find the control's key on
  the part or around it.
- **Highlights are tested for every style too,** in each shape on what it sits on: with the
  pointer just inside its content's ends, at the top, the middle and the bottom, it's hovered, and
  stays so through a press, frame after frame; the press picks it; picked, it stays
  hovered and its content stays at its place; picked, hovered or the cursor, it draws otherwise
  than at rest. The torrent list's rows take a click at either end and the middle and are selected
  alone, a ⇧-click selects the rows between, and a right-click opens the menu of the selection.
  A tab bar, in every style, on a panel and on the window, picks a tab on a click, and from
  the keys: Tab reaches the tab shown, the arrows pick the one beside it.
- **Phantom's own highlights go through its slot**, each screen's look moved into it; its stills
  and scripted frames don't change, byte for byte.
- **Phantom's own button goes through its slot** as rune-kit's button with its ring (a tiny one is its own pill and ›); its stills
  don't change.
- **The pressed flag** comes from a passive press observer and the hover handler, since a drag
  handler would swallow a press that moves, and from a key preview and the key's release, since
  `on_key` would make every button a Tab stop that takes the focus on a click. Rune itself shows
  no press for the keyboard: it presses on the key going down and has no pressed state for it
  (its own `press_fill` follows the pointer only), so the wiring keeps one.
