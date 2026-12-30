# Theme tokens survey (#417)

> **Words (#87):** written before the rename: "theme" here is what is now a **Style**, and "Look" or "Theme Look" a theme's **half** ([ADR 0011's amendment](../docs/adr/0011-look-presets.md#amendment-new-names)).

Survey before the Phantom theme gets settings for Colours, Corners, Density and Motion. Facts come from `gui/src/ui`, `gui/src/views`, `gui/src/style` and rune-kit (rev 5986ab7, `crates/rune-kit/src/tokens/{kit,neutral}.rs`, `crates/rune-core/src/tok.rs`). Contrast ratios and derived values were computed (OKLab → sRGB, blended in sRGB as Rune does by default).

## 0. How tokens work today

- The token struct is rune-kit's `Kit`, **owned by rune, not Phantom**: `Kit::neutral(dark)` is Phantom's whole palette (`gui/src/style/phantom/mod.rs:42`). Phantom's only setting is `tone` (Light/Dark).
- `Kit` has: `c` (Palette, about 95 colour fields), `elevation` (shadow layers), `ty` (12 text styles), `radius` (xs..xl), `motion` (3 springs), `glyph`, and flags (`dark`, `blend_over`, `ring`, `invalid_text`, `forced`).
- There is **no spacing token** in `Kit`. Spacing and sizes are literals and local `const`s in the blocks and screens.
- `Kit::neutral` builds nearly all of the palette from 16 values in `tok::theme(dark)` plus one accent plus a `state(hue)` function for the four status roles.
- Blocks get `k` through `Ui`; screens never touch it (ADR 0004). Rune-kit components (Button, TextInput, Checkbox, Menu, Progress, IconButton, Table, scroll bar, popover) read many more palette fields inside rune. Those reads are invisible to a grep of Phantom and are marked "kit" below.

## 1. Token inventory

Counts are read sites in `gui/src/ui` and `gui/src/views` (not tests). "kit" = also read inside rune-kit components Phantom uses.

### 1.1 Colours used by Phantom's own code

Light / Dark values are the sRGB hex on a card (`bg_base`). `T` = `text_base`.

| Token | For | Uses | Where | Light | Dark |
|---|---|---|---|---|---|
| `page` | window background | 8 | `Ui::page`, sheet, notice, views/settings | `#f0f1f4` (oklch .958 .004 265) | `#121314` (.185) |
| `bg_base` | card / panel surface | 10 | `Ui::panel`, popover, sheet, table | `#ffffff` | `#1c1d20` (.232) |
| `layer_01` | sheet/dialog/palette surface | 5 | sheet, palette, dialog | = `page` | = `page` |
| `layer_03` | picture placeholder (dark half) | 1 | sheet | `T`@.24 (control_off) | white@.085 |
| `layer_04` | picture placeholder, unset tile | 4 | sheet | white | `#4e5053` (.43) |
| `text_base` | main text | 23 | everywhere | `#1a1c1f` (.225 .006 265) | `#eff0f2` (.955) |
| `text_muted` | secondary text, captions | 18 | `Ui::caption`, tone Muted | `#606369` (.5 .01 265) | `#a2a5aa` (.72) |
| `text_faint` | placeholders, palette hints | 4 | text_field, palette | muted@.8 → `#808287` | muted@.8 → `#878a8e` |
| `text_accent` | active tab mark, selection tint | 3 | tabs, table | = accent | = accent |
| `icon_base` | icons | 2 | palette | = text | = text |
| `border_weak` | hairlines, grip, panel edge | 10 | popover, sheet, table, palette | `T`-ish black@.13 (`#dedede` on card) | white@.055 |
| `border_base` | chip edge | 4 | sheet | black@.10 | white@.05 |
| `border_strong` | tile ring, field ring | 3 | sheet | = `border_weak` | = `border_weak` |
| `border_muted` | palette rule, table ring | 2 | palette, table | = `border_weak` | = `border_weak` |
| `border_focus` | focus ring | 9 | button ring, fields, sheet | = accent | = accent |
| `hover` | hover overlay | 10 | table, rows, menus | `T`-ish@.07 | white@.016 |
| `pressed` | press overlay | 4 | rows, sheet | @.12 | white@.03 |
| `scrim` | dim behind modals | 3 | dialog, sheet | black@.3 | black@.3 |
| `std_border` | notice/dialog edge | 2 | notice, dialog | = `border_base` | = `border_base` |
| `surface_raised` | notice fill (Light) | 1 | notice | = card | = card |
| `bg_button_neutral` | table button fill | 1 | table | = card | = card |
| `bg_accent` | accent chip in settings | 1 | views/settings:457 | `#2f7fe3` (.6 .17 256) | `#4392f7` (.66) |
| `success.icon` | tone Good | 1 | status | `#00792f` (.5 .15 150) | `#5dc879` (.75) |
| `warning.icon` | tone Warning | 1 | status | `#8e5500` (.5 .15 80) | `#dfa11a` |
| `danger.icon` / `.fg` | tone Error, error text | 1 / 2 | status, notice | `#a83634` (.5 .15 25) | `#ff847d` |
| `danger.bg` | error notice fill | 1 | notice | `#ffe5e1` (.95 .04 25) | `#402624` (.3) |

Palette is 16 raw values plus accent and hues; almost every field above is an alias of those.

### 1.2 Colours only rune-kit components read (kit)

Phantom cannot see these; a theme must still set them.

| Group | Tokens | Read by |
|---|---|---|
| Button | `bg_button_neutral`, `bg_contrast`, `bg_icon_button_contrast`, `text_contrast`, `submit_fg/icon/hover/highlight`, `contrast_hover/pressed`, `icon_muted/faint`, `layer_02` | Button, IconButton |
| Fields | `text_weak/strong`, `layer_01..03`, `border_focus`, `border_strong`, `danger`, `std_icon` | TextInput |
| Checkbox | `surface_hover/weak/disabled`, `std_text/icon/border`, `border_hover/disabled/weak` | Checkbox |
| Menu | `surface_raised(_hover)`, `text_faint/weak`, `std_icon`, `border_muted/base` | Menu |
| Progress | `surface_base`, `border_active`, `border_weak` | Progress |
| Scroll bar | `border_strong/muted/base`, `layer_02`, `surface_hover` | scroll bar |
| Tooltip | `surface_float`, `text_strong`, `layer_01/03` | overlay |
| Status roles | `success/warning/danger/info`, each `.bg .fg .border .icon` | Phantom (tones), kit fields |

### 1.3 Colours not used anywhere (set by `Kit::neutral`, nobody reads)

`bg_deep`, `bg_inverse`, `text_inverse`, `text_invert_strong`, `icon_inverse/contrast/accent/weaker`, `depth_top/bottom`, `knob`, `knob_on` (Switch is unused), `surface_weak` outside Checkbox, `info` (no Phantom Tone uses it), `white`/`black` beyond `light()`. About 40 of the ~95 palette fields. A theme's "show every colour" list should hide the ones no component draws.

### 1.4 Colours computed on the spot (should become tokens)

| Where | Expression | What it is |
|---|---|---|
| `ui/mod.rs:132`, used `popover.rs:71`, `palette.rs:122`, `sheet.rs:370`, `notice.rs:197`, `dialog.rs:68,71` | `opaque_over(border_weak, page)` | a hairline made opaque so it doesn't tint the fill under it. Should be a token `border_on_page`. |
| `notice.rs:67` | `alpha(ink, .12 / .18)` | notice tint by tone |
| `notice.rs:197` | `alpha(std_border, .6 dark / .4 light)` | notice edge |
| `notice.rs:232` | `page` in Dark, `surface_raised` in Light | notice fill |
| `dialog.rs:66,69,70` | Dark: `alpha(text,.06)` panel, `alpha(text,.18)` edge. Light: `layer_01` fill, `alpha(std_border,.5)` | dialog surface and edge |
| `table.rs:59` | `alpha(text_accent, .16)` | selected row tint |
| `sheet.rs:545,649` | `alpha(text_base, .04)` | quiet tile fill |
| `sheet.rs:768` | `pressed_over(hover, pressed)` | press overlay that replaces hover |
| `sheet.rs:517` | `k.c.layer_04 = k.c.border_strong` | local override of a token |
| `progress.rs:20` | `bar.c.border_weak = TRANSPARENT` | local override: kit track ring off |
| `text_field.rs:106` | `gradient(light(.06), light(.02))` | field sheen |
| `button.rs:139` | `ink.alpha(.6)` | hint inside a button |
| `tabs.rs:22`, `ui/mod.rs:103`, `notice.rs:206` | `Color::TRANSPARENT` | fine, not a design colour |
| `kit.selection()` | `text_accent`@.3 | text selection |

Eleven of these exist because **Dark and Light need different recipes** (`if k.dark`): `notice.rs:197,232`, `dialog.rs:66,69,70`. That is a theme decision hidden in a block.

### 1.5 Corners (`k.radius`: xs 2, sm 4, md 6, lg 8, xl 10 for both Tones)

| Token | Uses | Where |
|---|---|---|
| `xs` | 0 | unused by Phantom |
| `sm` | 10 | text field (`text_field:136`), chips, swatch, table grip (`table:60`), notice (`notice:44`), tile |
| `md` | 9 | `Ui::panel`, popover, sheet cards, tiles |
| `lg` | 1 | notice surface (`notice:222`) |
| `xl` | 0 | unused |

Hard-coded radii: `palette.rs:93` 4, `palette.rs:120` 8, `notice.rs:65` 8, `dialog.rs:66` 8 (Dark only), `sheet.rs:114,126,152` 6, `tabs.rs:22` 1, `ui/mod.rs:86` 2 (divider grip), `status.rs:67` 3.5 (dot), `table.rs:107` `sm - 1` (derived). Kit components take radii from `k.radius` inside rune.

### 1.6 Type (`k.ty`)

| Token | Value | Uses | Where |
|---|---|---|---|
| `text_small` | 13/19.5 | 20 | captions, table, details, settings |
| `ui_medium` | 13/20, 500 | 6 | titles, buttons |
| `small_medium` | 11/12, 500 | 6 | palette headings, hints |
| `ui_compact` | 13/16 | 5 | fields, palette |
| `text_xsmall` | 12/18 | 5 | details |
| `ui` | 13/20 | 4 | body |
| `text_small_medium` | 13/19.5, 500 | 3 | headers |
| `text_xsmall_medium` | 12/18, 500 | 1 | |
| `body_medium` | 14/21, 500 | 1 | |
| `small`, `body`, `mono` | | 0 | not read by Phantom's own code (kit components may) |

Same in Light and Dark. Font family is the system sans. No hard-coded point sizes in `ui`/`views` apart from icon sizes (`palette.rs` 14/16, `menu.rs:53` 14). A Density setting could scale these only if line heights become tokens.

### 1.7 Shadows (`k.elevation`)

Only `overlay` is read by Phantom (`notice.rs:222`, `palette.rs:127`). The kit reads `button_neutral`, `raised`, `floating`, `md`, `elements`, `knob` inside its components. Colours come from `tok::theme`: `shadow` (Light `T`@.16, Dark black@.42), `shadow_soft` (.07 / .28), `edge` (.2 / .3), `knob_shadow`. Rings are `card_border`. `box_shadow` literals: `table.rs:106` (ring in `border_muted`), `sheet.rs:116` (ring in `border_strong`).

### 1.8 Motion (`k.motion`)

| Token | Value | Uses | Where |
|---|---|---|---|
| `overlay` | SNAP 0.25 s | 4 | palette, dialog, sheet scrim and layer |
| `control` | SNAP 0.25 s | 1 | sheet:117 |
| `disclosure` | SETTLE 0.3 s | 0 | unused in Phantom |

All three are the same for Light and Dark. Springs are eased amounts per ADR 0010. Not tokens: `opacity` 0.5 for disabled (`table.rs:15`, kit uses its own 0.5), group opacity 0→1 on hover (`sheet.rs:533`). I found no reduced-motion code in Phantom; **Reduce Motion is whatever Rune does itself** (`rune::motion_gate`, not read for this survey).

### 1.9 Spacing and sizes (no tokens at all)

| Kind | Count | Values |
|---|---|---|
| `.gap(n)` | 61 | 8 ×16, 6 ×9, 12 ×9, 4 ×8, 2 ×6, 10 ×3, 5, 14, 18 and named consts |
| `.padding(n)` | 11 | 16 ×4, 4 ×2, named |
| `.px/.py` | 29 | mixed |
| named `const … : f32` | ~70 | `ui`: `PANEL_PADDING` 10, `MARGIN` 12 (views/mod.rs:100), `EDGE` 8/12, `BAND` 40 (toolbar), `TABS` 28, `TABS_PAD` 10, `SHEET_MARGIN` 20, `TILE_*`, `HEADER_INSET` 10, `SIDES_GAP` 16 … |

The scale is nearly 2/4/6/8/10/12/16: a 4-point grid with 6 and 10 as exceptions. Fixed row heights (`h(32.0)` palette row, `BAND` 40, `TABS` 28, `SAVE_AS_HEIGHT` 32) set density too. Kit components set their own control heights (`ControlSize`), which Phantom cannot change today.

## 2. Colours: eight bases and rules

### 2.1 Proposed bases

| Base | Today, Light | Today, Dark |
|---|---|---|
| `background` | `#f0f1f4` | `#121314` |
| `surface` | `#ffffff` | `#1c1d20` |
| `text` | `#1a1c1f` | `#eff0f2` |
| `accent` | `#2f7fe3` | `#4392f7` |
| `border` | black@.10 → `#e5e5e5` on surface | white@.05 → `#28292b` |
| `danger` | oklch .5 .15 25 | .75 .15 25 |
| `warning` | .5 .15 80 | .75 .15 80 |
| `success` | .5 .15 150 | .75 .15 150 |

`info` becomes optional (nobody uses it). Pickable colours are stored as `#rrggbb`, so a base is a plain RGB.

### 2.2 Derivation rules and how close they are

ΔE is OKLab distance ×100 on the surface, after blending. Under about 2 is not visible; under about 1 is the same colour.

| Token | Rule | Light fit | Dark fit |
|---|---|---|---|
| `text_muted` | mix(text, surface, 0.67) | t = .69, ΔE 0.7 | t = .64, ΔE 0.5 |
| `text_faint` | muted@.8 (already so today) | exact | exact |
| `hover` | text@α, α = 0.07 / 0.017 | ΔE 0.0 | ΔE 0.0 |
| `pressed` | text@α, α = 0.12 / 0.03 | ΔE 0.0 | ΔE 0.0 |
| `layer_02` (track) | text@α, α = 0.13 / 0.05 | ΔE 0.0 | ΔE 0.0 |
| `layer_03` (off) | text@α, α = 0.24 / 0.09 | ΔE 0.1 | ΔE 0.0 |
| `border_base` | text@α, α = 0.10 (today) | exact | .05 (today); rule .054 |
| `border_weak/muted/strong` | border@ ×1.3 (today all three are the separator, black@.13 / white@.055) | ΔE 0.1 | ΔE 0.0 |
| `border_focus`, `bg_accent`, `text_accent`, `icon_accent` | = accent | exact | exact |
| `scrim` | black@.3 | exact | exact |
| `page`/`layer_01` | = background | exact | exact |
| `bg_base`, `surface_raised`, `bg_button_neutral` | = surface | exact | exact |
| `<state>.fg` and `.icon` | = the base colour | exact | exact |
| `<state>.bg` | mix(base, surface, 0.12 L / 0.13 D) | ΔE 1.5–2.6 | ΔE 1.4–2.0 |
| `<state>.border` | mix(base, surface, 0.31) | ΔE 3.2–4.1 | ΔE 2.0–2.8 |
| `layer_04` | Light: white; Dark: mix(text, surface, .16) | needs a special case | close |

Findings:

- The alpha rules cost nothing: the neutral palette is already "text colour at an alpha". The numbers differ by Tone, so the rule is `alpha × tone factor`, with Dark about one quarter of Light for overlays (`.07` vs `.017`), half for borders. One Tone factor per family (overlay, border, track) is enough.
- State `bg` and `border` are off by up to ΔE 4: barely visible, and a mix is simpler than today's separate L/C/h recipes. Danger's hue also moves with the base, which today's code does not allow.
- `border_weak`, `border_muted` and `border_strong` are the same colour today. "Stronger/weaker borders" in #417 is a new step, not a derivation of what exists. Decide the factors (for example 0.7 / 1 / 1.6), and `border_strong` gets visibly stronger than today's.
- The Light/Dark difference lives in the *base* values (L .96 vs .185). A user who picks one background for both Tones breaks the rule; settings are per Appearance (ADR 0011) so each half has its own bases.
- `accent` has a different lightness per Tone (.6 and .66). If a user picks one hex, `text_accent` on dark surfaces needs lifting; do that in the rule (clamp L), not by hand.

### 2.3 Pairs whose contrast must be checked (WCAG 2.x, today's values)

| Pair | Light | Dark | Note |
|---|---|---|---|
| text / page | 15.1 | 16.4 | |
| text / surface | 17.1 | 14.7 | |
| text_muted / surface | 6.0 | 6.8 | |
| text_muted / page | 5.3 | 7.5 | |
| text_muted / hover | 5.2 | 6.5 | |
| text_muted / layer_02 (track) | 4.6 | 5.9 | close to the limit in Light |
| text_muted / selected row (accent@.16) | 5.0 | 5.4 | |
| text / selected row | 14.1 | 11.7 | |
| **text_faint / surface** | **3.8** | 4.8 | placeholders and hints **fail 4.5 in Light** |
| text_faint / page | 3.5 | 5.2 | |
| accent / surface (`text_accent`, focus ring) | **4.0** | 5.4 | below 4.5; the ring needs 3.0, passes |
| surface on accent (text on an accent fill) | **4.0** | 5.4 | white text on a blue button |
| success.fg / surface | 5.5 | 8.0 | |
| warning.fg / surface | 6.1 | 7.4 | |
| danger.fg / surface | 6.5 | 7.1 | |
| success.fg / success.bg | 4.9 | 6.4 | |
| warning.fg / warning.bg | 5.2 | 6.1 | |
| danger.fg / danger.bg | 5.4 | 5.9 | |
| border / surface (non-text, needs 3.0 for controls) | 1.3 | 1.4 | hairlines only, fine, but a field's edge relies on it |

Two real gaps today: faint text in Light, and white-on-accent (and accent-as-text) in Light. A picked accent would need a check for **both** directions (text on it, and it as text). Rule suggestion: check text_muted ≥ 4.5 and text_faint ≥ 3 (placeholders are decoration in WCAG's sense only if there is a label), state fg ≥ 4.5 on surface, accent ≥ 3 for edges and focus, and "on accent" text chosen black or white by the better ratio.

## 3. Corners, Density, Motion

### Corners (square / small / round)

Drives `k.radius` (xs..xl). A scale factor or three tables. Needs first:
- Replace the 11 literals above (4, 8, 8, 8, 6, 6, 6, 1, 2, 3.5, `sm - 1`) with tokens. Pills (dot 3.5, tab mark 1, divider grip 2) should be `full`, not numbers.
- `kit` components follow `k.radius` already (the kit reads it), so Button and Field change with it. The Progress track and checkbox shape need a look.
- Add `radius.none` and `radius.full` (square would map `xs..xl` to 0; `full` must stay round).
- Decide whether the notice's tail and `clip_rounded` panels cope with 0.

### Density (compact / comfortable)

No token exists. Needs first:
- A **spacing scale** (`space.1..6`: 2, 4, 6, 8, 12, 16) and tokens for the 8 or so fixed heights: row, field, toolbar `BAND` 40, `TABS` 28, palette row 32, `SAVE_AS_HEIGHT` 32, `HEADER` etc. About 70 consts and 100+ `.gap/.padding/.px/.py` call sites move.
- A way to scale the kit's own control sizes (`ControlSize`), which rune picks per component; Phantom passes `Small` in two places only.
- Optionally `ty` line heights (`text_small` 19.5 → 18): fonts stay, lines tighten.
- `views/*` consts are not building blocks, but ADR 0004 says screens only describe layout. Screens use named consts now, so they would need to read the `Ui` for spacing. That is a larger change than colours.
- Window and sheet widths (`WIDTH` 520, `MIN_WIDTH` 240/280/440) stay constants; they are not density.

### Motion (on/off)

Drives `k.motion` (overlay, control, disclosure): "off" = `INSTANT` (0.1 s) or zero-duration. Needs first:
- Phantom must know it: where does Rune's Reduce Motion enter? Check `rune::motion_gate`. "Motion on top of Reduce Motion" means off if either says off.
- Motion in blocks that is not a token: eased hover amounts (ADR 0010, in `blocks.rs`), `group_opacity(0.0, 1.0)` at `sheet.rs:533`, fades in `notice.rs` (`FADE` 16 is a length). These need to read one `motion` token each.
- `disclosure` is set but unused; keep it for the details pane.

## 4. What a theme setting can express today

`Kind` (`gui/src/style/setting.rs`): `Toggle(bool)`, `Choice(id from a fixed list)`, `Colour(Rgb)` (opaque `#rrggbb`). Values are per setting, per Look, per Appearance, stored by key in `gui.json`; unknown keys are dropped, wrong kinds reset with a notice. The generic sheet draws each (`views/settings.rs:429` for Colour: a hex field and swatch).

| Need for #417 | Today | Missing |
|---|---|---|
| Corners square/small/round | `Choice` | nothing |
| Density compact/comfortable | `Choice` | nothing in settings; tokens (§3) |
| Motion on/off | `Toggle` | nothing in settings; Reduce Motion link |
| 8 base colours | 8 `Colour` settings | works, but no **grouping** in the sheet (one flat list) |
| A derived colour that follows its base **until set by hand** | no | an **optional colour**: `Colour` with a "follows" state, i.e. `Option<Rgb>` (None = derived). Needs a new value variant, stored as absent or `null`, a "reset to follow" control, and the JSON reader to accept it |
| "Show every colour" list | no | a collapsible group of ~50 optional colours, generated from the token list, not hand-typed as 50 `Setting`s. `Setting` is `&'static [Setting]`, so it needs a way to declare a **group** or a generated list |
| Alpha | `Rgb` has none | translucent tokens (hover, borders) cannot be picked; they follow rules only. A pick for them means a colour *or* an alpha, and Phantom needs to decide whether to allow it |
| Contrast warning next to a picker | no | a validation hook on a setting, showing a hint and a ratio |
| Change one colour for both Tones | each Appearance has its own set | works as today (ADR 0011: one set of fields when both halves use the same theme) |
| Setting depends on another (base colour changes derived ones) | no | `Theme::build` already receives all `Values`, so derivation fits there; only the UI needs to show "followed" colours' current value |

So **one new kind (an optional colour) and a way to declare a group of settings** cover #417. The rest is `Choice`/`Toggle`.

Also: `Kind` stores a static default per setting, but a base's default differs per Tone (page `#f0f1f4` vs `#121314`). A theme's `Look` already has the Tone, but the default is a single `Rgb`. A colour setting needs a default **per Tone**, or its default is derived (None).

## 5. What this means for Persona 5 and tokenization in general

- Persona 5 doesn't recolour: it draws its own shapes in code (ADR 0009) with its own blocks. It needs **tokens** for what the screens read (text, surface, border, hover…), and little else. The colour rules here would cover its UI chrome (red/black/white). The art (stars, halftone) doesn't come from tokens and stays code.
- A theme that overrides blocks still draws them from the same `k`; a Persona 5 `Built.tokens` is just another `Kit`. If Phantom's own derivation becomes a **function from 8 bases → `Kit`**, Persona 5 can call it with its eight colours, then override the few fields it wants. That is the main payoff of tokenizing.
- Persona 3 Reload does so: its [`tokens.rs`](../gui/src/style/reload/tokens.rs) works out the whole `Kit` from the few colors of its look, by Phantom's own rules (a test compares the two), and everything it draws itself has its color from one table ([`shades.rs`](../gui/src/style/reload/shades.rs)).
- **`Kit` is rune's.** Adding a spacing/density/radius-`full` field means a change in rune (the repo's rev is pinned and is an `anomalyco` fork) or a Phantom struct beside the `Kit` (`Ui { k, tokens }`). I'd keep a small `Phantom` token struct (spacing, heights, corner tweaks, motion on/off) next to `Kit` and leave `Kit` alone, because rune-kit's components can't read it anyway.
- Cleanup before settings: (1) lift the 12 computed colours in §1.4 into the palette; (2) remove `if k.dark` from blocks; (3) replace literal radii and the `gap`/`padding` literals; (4) stop depending on about 40 unused kit fields. Each is independent and makes the Phantom theme's settings shorter.
- Each Tone is a different *recipe*, not a mirror (alphas, `layer_04`, notice fill). Expect per-Tone factors in any derivation; do not promise "one rule fits both" to the user.

## 6. Order I'd work in

1. Spec the base→palette function and check it reproduces today's `Kit::neutral` within ΔE 2 (tests, both Tones).
2. Add the optional-colour kind and a group of settings.
3. Corners (small change: tokens exist, literals to replace).
4. Motion (one place to read Reduce Motion).
5. Density last: needs a spacing scale and screen changes.
