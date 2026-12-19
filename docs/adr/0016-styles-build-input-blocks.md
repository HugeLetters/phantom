# A style builds its input blocks; Phantom wires them

A building block that takes input (a button today; a list row next) is a slot a style fills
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

**A text field: the style frames Rune's editing, and never takes it over.** A boxed single-line
field's slot gets the field's data (its key, placeholder, the height the screen gave it) and flags
(focused, refused, empty) and, in place of a wiring, an `Editor`: Rune's text editing with
Phantom's handlers on it (`on_edit`, submit, keys, change), which it places once, boxed in
rune-kit's box or plain inside a frame of its own. Phantom keys what the slot returns.

| the style may | the style may not |
|---|---|
| draw the frame, the focus and the refused look, past the box if it likes | move the text: it starts 8 points in from the field's left and sits in the middle of its height, in every style, so a field opened over a text (Rename) leaves it where it was, and nothing moves as a field opens, closes or is refused |
| set the text's font, unless the screen set one to match a text the field stands in for (Rename's heading) | change the caret's behaviour, selection, IME, typing, undo, the keys, or what the value is |
| set the text's and the caret's color, and the selection's | change how the text reads: transform it (upper case, ransom letters), hide or replace characters |
| draw the placeholder (it gets the text and `empty`), inert, one line | change the field's height when the screen sets one |
| keep local state and springs, as any block | draw the refusal's note: the screen draws it, the one shared look (the error icon before the text) |

Refused shows as the style likes but never as a red outline: the note says why. The rest of
the field's look is the style's, as any block's. A style that wants a field that behaves
otherwise (a search field that completes) needs a screen of its own, as with commands above.

Kit components take Phantom's handlers handed out in place of `attach` (`wiring.on_press()`,
`wiring.on_change()`, the value and the state). A field already works that way: the `Editor` is its
hand-out, the handlers and the value built into Rune's editing. A style that builds rune-kit's
text input itself would take them from the `Editor` instead of placing it whole, and every rule in
this table still holds.

## Considered options

- **Face slots** (Phantom builds the element, the style paints inside it): one code path for every
  style's wiring, but it fixes the element's box, so it lies about a style's shape and size.
- **Decorations** (Phantom's block stays, a style adds layers and a tilt): can't replace a label
  (ransom letters), and mixes two styles' geometry, which ADR 0004 rules out.
- **A sealed token only `attach` makes, so forgetting the wiring won't compile:** with the default
  attach there's nothing to forget.
- **The focus ring in the wiring, a style turning it off:** nearly every style but Phantom would
  turn it off.
- **A field's slot builds the editor from the value and Phantom's handlers:** each style would
  rebuild what IME, the caret and selection need, and could get it wrong in a way only that style
  shows; the `Editor` keeps the editing in one place and lets a style change only how it looks.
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
- **Phantom's own button goes through its slot** as rune-kit's button with its ring; its stills
  don't change.
- **The pressed flag** comes from a passive press observer and the hover handler, since a drag
  handler would swallow a press that moves, and from a key preview and the key's release, since
  `on_key` would make every button a Tab stop that takes the focus on a click. Rune itself shows
  no press for the keyboard: it presses on the key going down and has no pressed state for it
  (its own `press_fill` follows the pointer only), so the wiring keeps one.
