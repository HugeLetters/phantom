# Phantom theme tokens: what the screens use, what drives them (#417)

> **Words (#87):** written before the rename: "theme" here is what is now a **Style**, and "Look" or "Theme Look" a theme's **half** ([ADR 0011's amendment](../adr/0011-look-presets.md#amendment-new-names)).

Step 1 of [#417](https://github.com/HugeLetters/phantom/issues/417), a survey. Nothing here is built. It reads the code at master 44eeca2c (`gui/src/style/`, `gui/src/ui/`, `gui/src/views/`, rune-kit's `Kit`).

**It supersedes the untracked `design/theme-tokens.md`** (from before #422, #424, #426, #427 and #440), whose measurements (contrast, ΔE of the 8-base rules, the Kit's palette) still hold, and which is not repeated here. Since it was written:

- **Corners** (#422), **Motion** (#424) and **Colors** with eight bases, "Every color" and the popup picker (#440) are built.
- **Spacing** is a Phantom-owned token struct (#427); **computed colors** are Phantom-owned tokens (#426).
- **Density** is not a setting: it was decided against and #428 closed (spacing tokens stay as groundwork).
- **P3 storage** (#470's first part, #1003) is merged; **#470 is open** (drawing and picking in P3).

## 1. How a token gets its value now

`Theme::build(&Values) -> Built` (`theme/mod.rs`). Phantom's `build` (`theme/phantom/mod.rs`):

```text
tokens = Kit::neutral(dark)               Tone choice
tokens.radius = radius(corners)           Corners choice
resolved = colors::apply(&mut tokens, v)  8 bases + 18 derived colors   -> Kit.c, Kit.elevation, Resolved
colors  = Colors::of(&tokens)             13 Phantom-only colors, from the FINAL kit
spacing = Spacing::phantom()              constant
motion  = motion(v)                       Follow / On / Off
```

Blocks read `Ui { k: Kit, colors: Colors, spacing: Spacing, motion }`; screens never touch it (ADR 0004). Two token owners: **rune-kit's `Kit`** (palette ~95 fields, `ty`, `radius`, `elevation`, `motion`, glyphs) and **Phantom's** `Colors` and `Spacing`. Rune-kit's own components (Button, TextInput, Checkbox, Menu, Progress, scroll bar, tooltip) read the `Kit` where Phantom's grep can't see it ("kit" below).

## 2. Token inventory

"Driver" is the setting that sets it today, or the one it would need.

### 2.1 Colors

| Token (Kit.c unless noted) | Used for | Phantom sets it | Driver |
|---|---|---|---|
| `page`, `layer_01`, `bg_deep` | window; sheet, dialog, palette | = Background | **Colors** → Background (`window`, `sheet` in "Every color") |
| `bg_base`, `bg_button_neutral`, `surface_raised(_base)`, `submit_fg/icon`, `text_contrast`, `*_inverse` | panels, cards, fields; ink on a filled button | = Surface | Colors → Surface (`panel`) |
| `text_base/strong`, `icon_base`, `std_text`, `bg_inverse`, `bg_contrast`, `surface_float` | main text; filled button; tooltip | = Text | Colors → Text |
| `text_muted`, `icon_muted`, `text_weak`, `std_icon` | captions, secondary | lerp(Text, Surface), Tone factor | Colors → `muted_text` |
| `text_faint`, `icon_faint` | placeholders, hints | muted@.8 / .7 | Colors → `faint_text` (follows muted) |
| `hover`, `surface_hover`, `pressed` | row and control overlays | Text@α, Tone factor | Colors → `hover`, `pressed` |
| `layer_02`, `surface_base/weak/disabled`, `layer_03` | tracks; "off" | Text@α | Colors → `track`, `off` |
| `layer_04` | unset tile | Surface (Light), Surface↔Text .274 (Dark) | Colors, **no own entry**; follows Text/Surface |
| `border_base`, `std_border`, `border_hover` | chip, notice, dialog edge | = Border (translucent ink) | Colors → Border |
| `border_weak/muted/disabled`, `border_strong` | hairlines, grip; rings | Border × 1.3 / 1.1 | Colors → `hairline`, `strong_border` |
| `bg_accent`, `text_accent`, `icon_accent`, `border_focus`, `border_active` | accent; selection; focus; progress | = Accent | Colors → Accent, `focus_ring` |
| `danger/warning/success` `.fg .icon` | status ink | = base | Colors → Danger, Warning, Success |
| same `.bg`, `.border` | notice fills and edges | OKLCH tint of the base off the Surface, Tone factor | Colors → `*_fill`, `*_edge` |
| `scrim` | dim behind modals | black@.3 | **none** (never needs one) |
| `info` state | nothing | Kit's | none, unused by Phantom |
| ~40 Kit fields no Phantom block or rune component Phantom uses reads (`depth_*`, `knob`, `bg_deep`, `info`…) | — | Kit's | not listed in "Every color" (correct) |
| **`Colors` (Phantom-owned):** `border_on_page`, `raised_edge`, `tooltip_edge`, `raised_fill`, `dialog_fill` (Light), `dialog_wash` (Dark), `dialog_edge`, `count_fill[5]`, `grip_active`, `tile_fill`, `pressed_over_hover`, `palette_selected`, `field_sheen` | popover/palette edge, notice, tooltip, dialog, count ovals, drag grip, tile, palette row, field | **`Colors::of(&Kit)`**: follows whatever the bases made, with fixed alphas (.6/.4 .3 .18/.5 .12/.18 .16 .04 .09 .06 / .02) and `if k.dark` | follows Colors indirectly; **not individually settable** |

Counts of read sites are in the older survey; the pattern hasn't changed (Text, Muted, Page, Surface, Border and Accent carry nearly all of them).

### 2.2 Corners (`Kit.radius`: xs sm md lg xl)

Phantom sets it in `radius(corners)`: Square = 0 ×5, Small = Kit's (2/4/6/8/10), Round = 4/7/10/14/18. **Driver: Corners** (a choice). Rune-kit's components follow it.

Used by Phantom: `sm` (text field, chip, swatch, picker square and bar, grip, tile), `md` (panel, popover, sheet cards, tiles), `lg` (notice surface, dialog); `xs`, `xl` unused by Phantom (the kit may read them).

### 2.3 Spacing (`Spacing`, Phantom-owned)

`s1..s7` = 2/4/6/8/10/12/16, plus 18 named sizes (margin, toolbar 40, row 28, table header 30, cell pad, palette row 28…). `Spacing::phantom()` is a constant. **Driver: none.** Density is decided against, so nothing writes it; `build` could return another `Spacing` for a different theme. Rune-kit's control sizes (`ControlSize`) are rune's.

### 2.4 Type (`Kit.ty`)

Nine styles read by Phantom (`text_small` 21 uses, `ui_medium` 8, `small_medium` 7, `ui_compact` 6, `text_small_medium` 5, `ui` 5, `text_xsmall` 4, `body_medium` 1, `text_xsmall_medium` 1), same in both Tones, system font. **Driver: none** (no setting asks for one).

### 2.5 Shadows (`Kit.elevation`)

Phantom reads `overlay` (palette, notice) and `md` (popover); rune reads the rest. Colors come from the Kit's Tone (shadow, soft, edge). Colors → Border rewrites only the shadow layers whose color equals `border_base` (the edge ring), so a shadow's own darkness is **not** reachable. Rings drawn by Phantom use `border_muted`, `border_strong`, `border_base` (table, sheet), so they follow Border.

### 2.6 Motion (`Kit.motion`)

Springs: `overlay` (palette, dialog, sheet scrim and layer: 4 uses), `control` (1), `disclosure` (0; unused in Phantom). Same in both Tones. **Driver: Motion** (Follow / On / Off) — it doesn't change a spring: `Ui::motion(cx)` tells Rune "reduced motion" for the window (Off = reduced, On = not, Follow = leave Rune's reading of the Mac's Reduce Motion). So Motion is a gate, not a tempo.

## 3. Problems

### 3.1 Set inline, not through the theme

1. **Radii that ignore Corners:** `notice.rs` count oval `radius(8.0)`; `customize.rs` icon tile `radius(14.0)`; icon pictures `PICTURE * 0.22` and `PREVIEW * 0.22` (the app icon's own squircle, arguably right to ignore Corners); `table.rs` `sm - 1`. Pills and circles (`tabs` mark 1, divider grip 2, status dot 3.5, picker marks 6 and 3, `DISC / 2`) should stay round; they are literals instead of a "full" radius. Square leaves the notice count rounded while everything else is square.
2. **Colors outside the palette:** `color_picker.rs` draws the picked-mark ring in `Color::WHITE` with a `BLACK@.45` shadow, and the button's hint is `ink.alpha(.6)` (`button.rs`). Fine for a picker (the mark must show on any color), but they don't follow a theme.
3. **Lengths that are not `Spacing`:** four `.px/.mx` literals (`notice.rs` 9, `table.rs` 1, `sheet.rs` 8) and sized literals: `sheet.rs` `h(28.0)` ×3 (equal to `row` but spelled out), `min_h(36.0)`, `min_h(44.0)`; `notice.rs` `h(16)`, `min_w(26)`; `dialog.rs` `size(20, 20)`; `palette.rs` 14 (icon). 77 `const …: f32` in `ui/` (palette widths, notice tail, picker, sheet chips…) are fixed dimensions of a block, not scale steps; a theme can't change them without overriding the block.
4. **Motion not in `motion`:** the disabled opacity (`DISABLED` 0.5, `table.rs`), the group fade (`group_opacity(0, 1)`, `sheet.rs`), and `model::settings::size::SETTLE` (a wake-after timer in `views/settings.rs`) are constants.
5. **Recipes by Tone in code, not settings:** `Colors::of` has `if k.dark` ×7 and `colors.rs` has `LIGHT`/`DARK` factors. That is the right home for it (a theme decides), but a person can't change a factor; a person can only replace a base or a derived color.

### 3.2 What a setting can't reach without a change of interface

| Wish | Why it can't |
|---|---|
| Set one of the 13 `Colors` by hand ("Every color" lists 18 derived colors; these 13 aren't in it) | They are computed from the *final* Kit after `apply`, and aren't `Setting`s. Settled: they stay derived only ([ADR 0004](../adr/0004-themes-override-building-blocks.md#settings-a-style-doesnt-have)). |
| `scrim`, `info` | not in the list; fine until a theme needs them. |
| A Tone-specific default for a **base** (Background #f0f1f4 vs #121314) | A `Kind::Color` holds `None` until set, and the theme's own default stands in. Works, but a setting can't *declare* its default for Settings to show. `Resolved` carries it. |
| Alpha in a picked color | `Rgb` has none; translucent tokens are picked "as seen on the Surface" and drawn as the matching ink. Settled; no change. |
| Contrast fixes in the defaults | Faint text in Light is 3.8:1 and unwarned *by design* (a default isn't warned about). The default can only change in `Kit::neutral` (rune) or by a Phantom override in `apply`. |
| A different **tempo** (Fast, Slow) | Motion is a gate on Rune's reduced-motion flag. Durations are `Kit.motion` springs, rune's. |
| Type size, shadows | Kit-owned, no setting. A shadow's color isn't derived from a base (§2.5). |
| Density | decided against; `Spacing` and the kit's `ControlSize` would both need a driver. |
| A theme other than Phantom changing a block's size constant (§3.1 item 3) | override the block (ADR 0004). |

## 4. The interface between Settings and the tokens

### 4.1 Today

```text
Settings (generic sheet)                    Theme
  writes  Values { of: &[Setting], values }   build(&Values) -> Built
          key -> Value::Toggle(bool)                tokens:  Kit      (palette, radius, ty, elevation, motion)
               | Value::Choice(id)                  colors:  Colors   (Phantom-only colors)
               | Value::Color(Option<Rgb>)          spacing: Spacing
          stored in gui.json by key; only a        motion:  Motion   (Follow | On | Off)
          color set by hand is stored              resolved: Resolved (each color setting's value, warnings)
  reads   Resolved, to show each color
          and its warnings
```

Values are per Theme Look (a theme and its settings), per Appearance (ADR 0011), repaired as read. `Resolved` is the only thing flowing back to Settings.

### 4.2 The rule that lets Corners, Motion and Colors be built separately

Each setting group is **one pure function `Values → one slice of `Built`**, with its own keys, and `build` composes them:

| Group | Keys it reads | Slice it writes | Reads from another group |
|---|---|---|---|
| Tone | `tone` | the starting `Kit` | none |
| Corners | `corners` | `Kit.radius` | none |
| Motion | `motion` | `Built.motion` | none |
| Colors | 8 bases + 18 derived | `Kit.c`, `Kit.elevation` (border-colored layers), `Resolved` | `kit.dark` (Tone) |
| Phantom colors | none | `Colors` | the final `Kit.c` (so it must run after Colors) |

Constraints (the actual interface, as tests and review would hold it):
- **Disjoint keys, disjoint fields:** Corners never reads a color key; Colors never writes `radius`. A change to one group can't change another group's tokens, which `every_themes_tokens_are_as_they_were` (a hash of every token for each combination of choices) already pins.
- **Order:** Tone → Corners → Colors → `Colors::of`. `Colors::of` reads the *final* Kit, nothing reads `Colors` before it.
- **A block reads tokens only**, never `Values`; a screen never reads tokens.
- **To add a group (say Density later):** one new key set, one new field of `Built` (or of `Spacing`), one function; the generic sheet shows it with no change (a `Choice` or `Toggle`; sections via `Setting::in_section`).

### 4.3 What it still needs before Corners and Motion are "complete"

- **Corners:** a token for what is neither a corner nor a circle: `Kit.radius` has no "full" and no "icon" (the 0.22 squircle). Add them to Phantom's side (a `Shape`-like struct next to `Spacing`, set by the same `radius(corners)`), and replace the §3.1 item 1 literals. The Kit stays as is.
- **Motion:** no new token if it stays a gate; to be a tempo, add a scale to the springs Phantom passes to `token_motion`. Move `DISABLED` and `group_opacity` behind `Ui` only if a theme has to change them.
- **Colors:** nothing in the interface; its open work is the 13 `Colors` and the defaults (§3.2).

## 5. #417's colors and #470 (P3)

Both use **the same stored value**: `setting.rs` `Rgb` = `Srgb([u8;3])` or `P3(P3)` (stored `[r,g,b]` or `{"display_p3":[r,g,b]}`; one spelling per color), the same `Kind::Color` and the same picker (`ui/color_picker.rs`, Okhsl). #1003 merged storage; **#470 stays open** for drawing, picking and derivation in P3. Today a P3 value draws as each channel clipped to sRGB (`Rgb::srgb`).

| Work in #417's colors | Waits on #470? |
|---|---|
| 8 bases, 18 derived colors, follow / set by hand / Reset | **No.** `colors.rs` takes `Rgb::color()` and `Rgb::of(Color)`, both sRGB, so a P3 base already works (clipped). |
| Popup picker, hex field, the "set by hand" ring | **No** for sRGB. The P3 square, the sRGB edge mark and the sRGB-clip band are #470's. |
| Contrast warnings | **Partly.** They use `oklab::contrast` on the drawn (clipped) colors, correct for what's drawn today. They need P3 maths once Rune draws P3. |
| The 13 `Colors` made settable (§3.2) | **No** (same `Rgb`, same rules). |
| A derived color that is itself P3 (a tint of a P3 accent) | **Yes.** `apply` computes in Rune's sRGB-linear `Color`, and `Rgb::of` returns an sRGB `Rgb`; derivation in an extended range lands with #470. |
| Corners, Motion, Spacing | **No.** They don't touch a color. |

The seam that keeps the two apart: **`colors.rs` never matches on `Rgb`'s variants or reads its bytes**, only `color()`, `of()`, `hex()`/`text()` and `Resolved::set_color`. P3 then lands inside `Rgb`, `oklab`, Rune's color space and the picker, with no change to the rules or the settings. A check for that: a grep in review that `phantom/colors.rs` has no `Rgb::Srgb` / `Rgb::P3` outside its tests (true today).

## 6. What I'd decide next (for the stills step)

1. Corners' loose ends (§3.1 item 1, §4.3): which radii are *shape* (squircle, pill) and so follow Corners, and which don't.
2. **Settled:** the 13 `Colors` get no place in "Every color"; they stay derived only.
3. **Settled:** Motion stays a gate; there's no type, shadow or tempo setting ([ADR 0004](../adr/0004-themes-override-building-blocks.md#settings-a-style-doesnt-have)).
4. The two unwarned Light defaults (faint text 3.8:1, §3.2) stay as they are, or Phantom's defaults change.
