# A style builds its input blocks; Phantom wires them

A building block that takes input (a button today; a list row next) is a slot a style fills
([ADR 0004](0004-themes-override-building-blocks.md)), and the style builds the whole element:
its size, its shape, what it draws past its edges. A Persona 5 button is a slanted paper slab
that swells and tilts; a small Phantom button and a small Phantom Thieves button needn't be the
same size. Phantom keeps the behaviour, and hands it over in one piece.

**What the slot gets.** The block's data (for a button: its key, label, whether it's primary, its
kind and size, its shortcut hint) and its **flags**, what it's doing now as the wiring last saw
it: hovered, pressed, focused, disabled, the default button. The slot is called each time the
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
- `wiring.attach_with(part, Attach { hover: false, .. })` turns off what it tracks for a flag the
  style handles itself. The key and the press always come with it.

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

## Considered options

- **Face slots** (Phantom builds the element, the style paints inside it): one code path for every
  style's wiring, but it fixes the element's box, so it lies about a style's shape and size.
- **Decorations** (Phantom's block stays, a style adds layers and a tilt): can't replace a label
  (ransom letters), and mixes two styles' geometry, which ADR 0004 rules out.
- **A sealed token only `attach` makes, so forgetting the wiring won't compile:** with the default
  attach there's nothing to forget.
- **The focus ring in the wiring, a style turning it off:** nearly every style but Phantom would
  turn it off.
- **A store of eased amounts Phantom keeps for every block:** a style that draws from flags alone,
  or eases its own way, pays for it anyway; the spring helper on local state gives the same.

## Consequences

- **Where a click lands follows the drawn shape, not the box:** Rune hit-tests a turned
  (`rotate`), leaned (`slant`), scaled or skewed element by its drawn shape. A polygon painted on a
  canvas takes clicks by its element's box, so a style puts the wiring on an element leaned or
  turned as its shape is (Phantom Thieves' slab: a `slant` as its cut leans, within 2 points of the
  painted corners). `gui/src/tests/shaped.rs` holds each of these.
- **A style can put the wiring in the wrong place** (on a sliver, under a decoration that takes the
  pointer), and only that style would show it. A test runs for every style and every style begun:
  every wired control takes a press at its part's middle and either side of it, and draws itself
  differently when focused, since a style that forgot focus would draw nothing.
- **Phantom's own button goes through its slot** as rune-kit's button with its ring; its stills
  don't change.
- **The pressed flag** comes from a passive press observer and the hover handler, since a drag
  handler would swallow a press that moves; a press from the keyboard runs without it.
