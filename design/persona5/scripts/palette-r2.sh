#!/usr/bin/env bash
# Palette round 2: the shape of option 3's sheet (P5_SHEET, src/foundation/text_r4/popups.rs). On the
# Linux worker through tests/render.rs:
#
#   P5_JOBS='. "$SRC/scripts/palette-r2.sh"; stills'
. "$SRC/scripts/popups-r1.sh"

stills() {
  local n
  shot round1 3 palette 960x600 P5_AT=4
  for n in ${SHEETS:-A B C}; do
    shot "$n" 3 palette 960x600 P5_SHEET="$n" P5_AT=4 &
    shot "$n-typed" 3 palette 960x600 P5_SHEET="$n" P5_QUERY=appe &
    shot "$n-nothing" 3 palette 960x600 P5_SHEET="$n" P5_QUERY=qwerty &
    shot "$n-720" 3 palette 720x600 P5_SHEET="$n" P5_AT=1 &
    shot "$n-640" 3 palette 640x320 P5_SHEET="$n" P5_AT=1 &
    wait
  done
}

films() {
  local n
  for n in ${SHEETS:-A B C}; do
    { frames "n$n" 60 1.7 5.5 3 palette P5_SHEET="$n" P5_PLAY=keys; enc "n$n" "$n"; } &
    { frames "s$n" 240 1.9 5.2 3 palette P5_SHEET="$n" P5_PLAY=keys; enc "s$n" "$n-4x-slow"; } &
    wait
  done
}
