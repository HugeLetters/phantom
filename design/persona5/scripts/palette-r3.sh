#!/usr/bin/env bash
# Palette round 3: the shape of option 3's sheet (P5_SHEET, src/foundation/text_r4/popups.rs). On the
# Linux worker through tests/render.rs:
#
#   P5_JOBS='. "$SRC/scripts/palette-r3.sh"; stills; films'
. "$SRC/scripts/popups-r1.sh"

stills() {
  local n
  for n in ${SHEETS:-1 2 3}; do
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
  for n in ${SHEETS:-1 2 3}; do
    { frames "n$n" 60 1.7 5.5 3 palette P5_SHEET="$n" P5_PLAY=keys; enc "n$n" "$n"; } &
    { frames "s$n" 240 1.9 5.2 3 palette P5_SHEET="$n" P5_PLAY=keys; enc "s$n" "$n-4x-slow"; } &
    wait
  done
}

# The notice, whole: the popover sketch's first option, open.
notice() {
  env "$BIN" --snap "$OUT/notice.png" --scene phantom-thieves-popover-1 --script "$SRC/scripts/popover.json" --pointer \
    --size 960x600 --scale 2 --at 1.3 >/dev/null 2>>err.log || { cat err.log; return 1; }
}
