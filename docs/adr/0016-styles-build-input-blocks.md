# A style builds its input blocks; Phantom wires them

A building block that takes input (a button, a torrent list row) is a slot a style fills
([ADR 0004](0004-themes-override-building-blocks.md)), and the style builds the whole element:
its size, its shape, what it draws past its edges. A Persona 5 button is a slanted paper slab
that swells and tilts; a small Phantom button and a small Phantom Thieves button needn't be the
same size. Phantom keeps the behaviour, and hands it over in one piece.

**What the slot gets.** The block's data (for a button: its key, label, whether it's primary, its
kind and size, its shortcut hint) and its **flags**, what it's doing now as the wiring last saw
it: hovered, pressed, focused, disabled, the default button. Pressed is the same from the pointer
and the keyboard: down while a pointer press is held on it, or while Space (Return, for the default
button) is held with the focus on it; a press that comes with no hold of its own (Return on the
default button from elsewhere, an assistive press) shows as pressed for 0.12 s. The slot is called each time the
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
(stiffness and bounce: ω and ζ), on the window's clock, and keeps frames coming until it settles.
That's how [ADR 0010](0010-component-state-as-eased-amounts.md)'s eased amounts are drawn now: a
helper a style may use, no longer a store every themed block goes through. Local state is view
state: it never reaches the model or `gui.json`.

**Commands stay Phantom's.** A block slot draws and places what Phantom does; it never changes
what a press does or which commands are offered
([ADR 0013](0013-commands-declared-once-offered-by-what-is-shown.md)). A style that needs other
behaviour needs a screen of its own (a view slot): a later decision, made when a style needs it.

Slots still resolve whole through style → parent → Phantom, so a block never mixes two styles'
geometry.

**The room around a block is the style's sizes.** A block that draws past its box (a slab swelling
and tilting on hover) needs room around it, and the screens keep the sizes they lay out with in the
style's `Spacing` ([ADR 0004](0004-themes-override-building-blocks.md)'s tokens). A style that
needs a taller band sets its `toolbar` height there, as Phantom Thieves does (54 points, Phantom's
40): no new seam. The window buttons stay centred in whatever height it sets.

## A list row

A torrent list row is the second block through the same seam, and the list keeps more of it than
a button keeps of a button.

**What the row slot gets.** `Fn(&Ui, &RowData, cells: El, &RowWiring) -> El`. The data is the
row's key (the torrent's id), its place in the list, the size the list lays it out at, whether the
list selects several, and its flags: hovered (a press held on it counts), selected, and focused,
the list's cursor (the row the keys move from, and the one the Menu key opens a menu for). The
cells are the row as the list lays it out: each column's cell at its width, keyed by the
torrent. The table draws no fill, tint or outline on them (`Ui::row_table`); the look is the
slot's. Phantom's own slot puts back the table's: the selected fill, the tint under the pointer,
the 1-point outline round the cursor while the list selects several.

**The cells are the part, and the list's.** The list owns what a row does to the selection, and
puts it on the cells: a click selects, ⌘ and ⇧ with a click add or extend, a double-click opens,
and the keys (arrows, ⌘A, Return) live on the list, which holds the focus, not on a row. A style
can't turn these off or move them: rune-kit's table keeps the click's selection rules to itself,
and a row in a list is the row's place, not a shape. So the area that takes the pointer is
always the row's place in the list. A style draws in and around the cells and may lay out what's
inside them (padding), but never moves them (an offset, a turn, a scale): the hit area can't
leave a pointer behind, whatever the row's look does as it's hovered or selected, and the
pointer at a row's very ends stays on it.

**The wiring is the menu and the hover.** By default Phantom attaches both to all the slot
returns; `wiring.attach_with(part, RowAttach { menu, hover })` turns either off:
- `menu`: the row's menu on a right-click, and on the Menu key while the row is the cursor. Off,
  the style puts `wiring.menu()` where it wants it;
- `hover`: the hovered flag. Off, it stays false; Phantom still hears the pointer for what it does
  with it (the row's toggle shows stronger).

A row has no `reach`: what a style draws past its cells takes no pointer. A drag of rows (out to
the Finder, or to reorder) doesn't exist yet; when it comes, it's a part of the wiring with an
opt-out, as the menu is.

**Focus is the style's**, as a button's: the list's cursor is the focused flag, and each style
draws it its own way. Phantom's outline shows only while several can be selected, as rune-kit's
did; Phantom Thieves points a cyan shard at the row.

**Drawings that keep moving.** A row's look may change with time, not only with its state (Phantom
Thieves' sliver whose corners never rest). `ui.clock()` gives the window's clock and keeps frames
coming while the row draws from it, so a style pays for such motion only while it shows it.

## Considered options

- **Face slots** (Phantom builds the element, the style paints inside it): one code path for every
  style's wiring, but it fixes the element's box, so it lies about a style's shape and size.
- **Decorations** (Phantom's block stays, a style adds layers and a tilt): can't replace a label
  (ransom letters), and mixes two styles' geometry, which ADR 0004 rules out.
- **A sealed token only `attach` makes, so forgetting the wiring won't compile:** with the default
  attach there's nothing to forget.
- **The focus ring in the wiring, a style turning it off:** nearly every style but Phantom would
  turn it off.
- **Rows: the selection in the wiring, on a part the style picks**, as a button's press is. The
  click's selection rules (⇧ extends from the anchor, ⌘ toggles) are rune-kit's table's own and
  out of reach, and a style moving the row's hit area would only buy the flicker the button's rule
  exists to stop.
- **Rows: the cells handed as columns, the slot laying them out.** The header and the column
  grips are laid out by the same widths; a style that laid out its own cells would part them.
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
- **Rows are tested for every style too:** every row takes a click at its left end, its middle and
  its right end and is selected alone, a ⇧-click on another selects the rows between, and a
  right-click opens the menu of the selection it's in; with the pointer just inside either end, at
  the top, the middle and the bottom, it stays hovered, frame after frame, and after the click
  that selects it; and a selected row with the cursor on it draws otherwise than without.
- **Phantom's own row goes through its slot**, the table's look moved into it; its stills don't
  change.
- **Phantom's own button goes through its slot** as rune-kit's button with its ring; its stills
  don't change.
- **The pressed flag** comes from a passive press observer and the hover handler, since a drag
  handler would swallow a press that moves, and from a key preview and the key's release, since
  `on_key` would make every button a Tab stop that takes the focus on a click. Rune itself shows
  no press for the keyboard: it presses on the key going down and has no pressed state for it
  (its own `press_fill` follows the pointer only), so the wiring keeps one.
