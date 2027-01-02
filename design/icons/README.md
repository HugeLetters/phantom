# Phantom app icons

The app icon design is done. What ships:
- **Picks**: the 14 final icons, with names and ids (below), in `picks/<id>.svg`.
- **Pairs and theme icons**: the designed light/dark pairs and each theme's own icon.
- **`app/`**: an `.icns` per pick and `app-icons.json`, the manifest the app reads.

`overview-picks.png` shows every pick and pair. A design's number (`#`) is from the rounds that led here ([below](#designs-by-number)).

## Picks

A **pick** is a final icon that definitely ships. Every pick is a choice in the app's icon picker,
on its own and as part of any pair it's in. Picks are copied into `picks/` under their id
(`picks/<id>.svg` and `.png`); `overview-picks.png` (rendered by `bun src/picks_sheet.ts`)
shows them all, then the designed pairs. Their sources stay in the round folders and scripts
under their design number, so never change a picked design in place: iterate on a copy under a
new number instead. Numbers stay design history only; the app sees ids and names.

| # | Name | id | Theme | Source | Notes |
|---|---|---|---|---|---|
| 74 | Phantom | `phantom` | Phantom | `round10/74-neutral-soft-35.svg`, `src/r10_neutral.ts` | **Default icon**: a flat `#ededed` arcade-style ghost with oval eyes, a softly rounded hem of three scallops (about 35 px) and rounded corners, on a `#2a2a2c`→`#0a0a0a` gradient |
| 36 | Dark Hour | `dark-hour` | Persona 3 Reload | `round6/36-hour-shadow.svg`, `src/r6_p3.ts` | A dark draped Shadow with a green sheen and a teal oval mask in front of a green moon |
| 37 | Full Moon | `full-moon` | Persona 3 Reload | `round6/37-blue-moon-shadow.svg`, `src/r6_p3.ts` | The same Shadow with a blue sheen in front of a pale blue moon on a night-blue sky |
| 79 | Memento Mori (Dark Hour) | `memento-mori-dark-hour` | Persona 3 Reload | `round11/79-keyart-lime-wedge.svg`, `src/r11_p3.ts` | 40 at the Dark Hour: dark green sky, lime wedge and shards, green sheen |
| 40 | Memento Mori | `memento-mori` | Persona 3 Reload | `round6/40-keyart-shadow.svg`, `src/r6_p3.ts` | Key art: the Shadow on flat azure with a black diagonal wedge and glass shards |
| 80 | Sea of Souls (Dark Hour) | `sea-of-souls-dark-hour` | Persona 3 Reload | `round11/80-water-dark-hour.svg`, `src/r11_p3.ts` | 55 at the Dark Hour: green-black water with lime caustics |
| 55 | Sea of Souls | `sea-of-souls` | Persona 3 Reload | `round7/55-shadow-dark-water.svg`, `src/r7_p3.ts` | The Shadow under water, with caustic light at the surface |
| 46 | Phantom Thief | `phantom-thief` | Persona 5 | `round7/46-mid-mask-stars.svg`, `src/r7_mask.ts` | The white ghost in the black `MASK7` domino mask over a black starburst on the tonal red star pattern |
| 82 | Phantom Thief (Dark) | `phantom-thief-alt` | Persona 5 | `round11/82-mask-stars-deep-red.svg`, `src/r11_p5.ts` | 46 in deep reds, black burst |
| 87 | Phantom Thief (Dark 2) | `phantom-thief-alt-2` | Persona 5 | `round11/87-mask-stars-black-mid-burst.svg`, `src/r11_p5.ts` | 46 on near-black stars with a mid-red burst |
| 51 | Calling Card | `calling-card` | Persona 5 | `round7/51-card-mid-mask-stars.svg`, `src/r7_mask.ts` | A red card printed with the star pattern, the masked white ghost breaking out of it, on black |
| 50 | Calling Card (Alt) | `calling-card-alt` | Persona 5 | `round7/50-card-mid-mask.svg`, `src/r7_mask.ts` | 51 without the star print |
| 84 | Calling Card (Alt 2) | `calling-card-alt-2` | Persona 5 | `round11/84-card-deep-red.svg`, `src/r11_p5.ts` | 51 with a deep-red card and darker print |
| 85 | Calling Card (Light) | `black-mask` | Persona 5 | `round11/85-card-black-on-red.svg`, `src/r11_p5.ts` | 51's colors swapped: a black card with a white edge on red |

The ghost is never red in the Persona 5 icons. The one red ghost is not one of them: the Phantom ghost with its
Tile on Follow theme takes it in Phantom Thieves' Dark half (the user's choice, 2026-12-27;
[SPEC](../persona5/SPEC.md#the-phantom-ghost-on-follow-theme)).

**A Persona 5 icon's reds are shades of one color** a person can change or have follow the theme (#1701). So a new red in one of
them goes on the list in `gui/src/style/icon/persona5.rs` (a test checks that none is missing), written `fill="#rrggbb"`.

**A Persona 3 icon's blues and greens are shades of one color** in the same way (#12): `#5a7af6`, Full Moon's own primary color, in the
blue icons and `#309c5c`, Dark Hour's, in the green ones. The sky, the water, the moon, the light and shards on them, the
figure's sheen and its shaded side follow; black, the figure's dark and its mask stay. A shade keeps its light and takes the hue
([how](../persona3/SPEC.md#the-app-icons-on-follow-theme)), so the figure and the moon are as clear in any color. A new blue or
green goes on the list in `gui/src/style/icon/persona3.rs`, and a new color that stays on its test's (which checks that none is
missing), written `#rrggbb` in small letters.

**The drawing is a full square.** Every `picks/<id>.svg` is drawn to the edges of its 1024 canvas. The round corners and
the margin are the Mac's form of an icon, added by one clip (`#sq`, 824 with corners of 185) and, on Phantom's, a hem
along it. A style that frames an icon itself shows the square, made from the same file by
`gui/src/style/icon/square.rs`, which has a list of the picks. So a new pick has to fill its corners, and write the clip as
the others do (a test checks both).

## Pairs and theme icons

A **designed pair** is a dark icon and a light icon that swap with the system Appearance; the
picker shows it as one choice under a short name of its own (the names of its two icons are in
its hover). It's stored exactly like a custom pair the user makes: just its two ids.

| Pair | Dark / light icons | # |
|---|---|---|
| Dark Hour | Dark Hour / Full Moon | 36 / 37 |
| Memento Mori | Memento Mori (Dark Hour) / Memento Mori | 79 / 40 |
| Sea of Souls | Sea of Souls (Dark Hour) / Sea of Souls | 80 / 55 |
| Phantom Thief | Phantom Thief (Dark) / Phantom Thief | 82 / 46 |
| Phantom Thief (Alt) | Phantom Thief (Dark 2) / Phantom Thief | 87 / 46 |
| Calling Card | Calling Card / Calling Card (Light) | 51 / 85 |

Each theme's own icon, which "Follow theme" uses, is the style's to say (`AppStyle::app_icon`
in `gui/src/style/`):

| Theme | Icon |
|---|---|
| Phantom (`phantom`) | Phantom |
| Persona 5: Phantom Thieves (`phantom-thieves`) | the pair Phantom Thief (82 / 46) |
| Persona 3: Full Moon (`full-moon`) | Full Moon (37), in both halves |
| Persona 3: Dark Hour (`dark-hour`) | Dark Hour (36), in both halves |

Phantom (74) is the only icon compiled into the bundle, so it's the only one macOS 26 restyles
for its dark and tinted looks; it ships as one icon with no light partner.

## App icons (`app/`)

What the app ships, all generated by `bun src/app_icons.ts` from the table at its top (ids,
names, themes, pairs):

- `app/<id>.icns`, one per pick: every iconset size (16, 32, 128, 256 and 512 px, each also at
  @2x, so up to 1024 px) rendered from `picks/<id>.svg`, packed with `iconutil -c icns`.
- `app/app-icons.json`, the manifest the app reads:

```json
{
  "default": "phantom",
  "icons": [
    { "id": "phantom", "name": "Phantom", "theme": "phantom", "file": "phantom.icns" },
    …
  ],
  "pairs": [
    { "name": "Dark Hour", "dark": "dark-hour", "light": "full-moon" },
    …
  ]
}
```

  `default` is the bundle's own icon (the app touches nothing when it's chosen). `icons` is in
  picker order; `file` is relative to `app/`.
- `src/iter/app-check.png` (not committed) unpacks each `.icns` again and shows its 16 and 32 px
  images on light and dark, so the check is of what ships. All fourteen hold at 32 px; at 16 px
  the Persona 3 masks shrink to a teal dot and 84's dark card nearly vanishes, but the figure and
  the colors still read.

To change the set, edit the table in `app_icons.ts` (and copy any new pick into `picks/<id>.*`),
then rerun it and `picks_sheet.ts`.

## Brief

- The name comes from the "phantom thieves" idea, so Persona 5's style is the main inspiration, and Persona 3 Reload's the
  second. Ghosts and phantoms in general fit too.
- **Designs are original.** Take only general style cues from the games: Persona 5's red (`#e60012`), black and white, high
  contrast, jagged cut-out shapes, halftone dots, slanted angles, thief motifs. Don't reproduce its emblem, calling card,
  characters, masks or title lettering. The references in `refs/` are for looking at only ([what each is](refs/README.md)).
- Phantom's own ghost is deliberately not Pac-Man's: one color, no zigzag hem, no white eyes with pupils.
- Follow the macOS icon grid: an 824 px rounded square with corners of about 185 px, centred on a 1024 px canvas and
  transparent outside it, with one simple symbol that still reads at 32 px.

## Designs by number

Designs were drawn in 11 rounds, each with a number (rounds 1 to 4: `NN-name.svg` in this folder; from round 5, where
the numbers start again at 01: `roundN/`). `overview*.png` shows each round. What each round was told and what came of it is in this file's history:
`git log -p -- design/icons/README.md`.

**Turned down, and why:**

| What | Why |
|---|---|
| A top hat and mask over halftone (03) | too close to the game's emblem, and weak when small |
| A letter P (05); a ghost of linked peers (06) | a letter isn't an idea; a blob when small (it might do as a picture inside the app) |
| A ghost that ends in a download arrow (round 1 to 4's 04, then 11–13, 31, 32) | the arrowhead looks empty, and whatever fills it looks like a knight's visor |
| A ghost as a keyhole (round 1 to 4's 08, then 14–16, 33–35, 52–54, 61–64) | liked, but its eyes stay too small. 63 and 64 came closest |
| Gold, "royal" (41–45) | didn't land |
| Eyes that burn (round 5's 07 and 08, then 28, 29, 35, 48, 49, 59 and round 9) | flames drawn by code read as a hand, a glove or a fin, and outside image generators did no better. **Worth another look** with a hand sketch to trace |
| A rounded mask; one with many cuts; a blindfold band | the mask is angular but simple; the band reads as a censor bar |
| Bigger halftone dots, rings, ink splats as the ground | the star pattern was the best of them |
| The Persona 5 ghost in Persona 3's colors (round 2's 07d to round 3's 07h, then 17–19, 24) | it still looks like Persona 5: the draped Shadow is Persona 3's |
| Flames under water (19, 20, 22); glowing veins (39); a moon behind window bars (07g) | makes no sense; no; looks like an old web game |
| A ghost falling head first; one with a black fringe over an eye (round 2) | reads as a comet; as a penguin's cap, and too close to Persona 3's hero |
| The Shadow in white (38, 56, 58) | the dark one was preferred each time (37, 40, 55) |
| A black wedge on the Dark Hour's sky (78); a mid-red burst on black-red stars (88) | the wedge vanishes; too close to 82 |
| A bright red burst on near-black stars (81, 83); a deep red one (86) | too loud; gone at 32 px. 87's is between the two |
| Phantom's ghost in outline (67), softly lit (66), or with a hem rounded evenly (75–77) | the user preferred 74's hem |
| Phantom Thief with Calling Card as a pair (46, 51) | each has a dark partner of its own |

## Regenerating and editing

The designs are drawn by the [Bun](https://bun.sh) scripts in `src/`: `cNN*.ts` for rounds 1 to 4, `rN_*.ts` from round 5,
`overview*.ts` for the sheets, `lib.ts` for what they share. A small Rust program of its own (`src/render/`, around `resvg`) renders
them. Run unchanged, they reproduce every committed SVG exactly.

```sh
cd design/icons/src
(cd render && cargo build --release)   # once
bun c02.ts                             # writes iter/02-calling-card*, at 1024, 64 and 32 px
```

Output goes to `src/iter/`, which git ignores. To change a design, edit its script, rerun it, look at the renders, then
copy the final `.svg` and `.png` beside the others of its round.
