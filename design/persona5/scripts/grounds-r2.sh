#!/usr/bin/env bash
# Round 2 of the torn poster's stars (src/foundation/star_field.rs): A, B and C. On the Linux worker
# through tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/grounds-r2.sh"; stills'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# snap NAME SCENE [SIZE] [PICTURE'S SIZE]
snap() {
  local size=${3:-960x600}
  P5_SCENE=$2 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "${4:-$size}" --scale 2 --at 1.6 \
    >>out.log 2>>err.log || { cat err.log; return 1; }
}
stills() {
  local d s
  for d in ${DIRS:-A B C}; do
    export P5_GROUND=$d
    for s in ${SCENES:-main settings long empty clash}; do snap "$d-$s" "$s"; done
    for s in main settings; do snap "$d-$s-640" "$s" 640x320; done
  done
  unset P5_GROUND
  P5_GROUND=2 snap compare compare 960x600 1980x878
}
# stars: A's pattern alone, for star-game.png.
stars() { P5_GROUND=A snap stars-A stars 480x640; }
# count: how many shapes the stars take.
count() {
  local d s
  for d in A B C; do for s in 960x600 1920x1200; do P5_COUNT=1 P5_GROUND=$d snap count main "$s"; done; done
  rm "$OUT/count.png"
  sort -u out.log | grep shapes
}
# still: a star keeps its place from run to run and as the window is resized: the right 480 x 640 of
# each picture is the same.
still() {
  local d
  for d in A B C; do
    export P5_GROUND=$d
    snap "still-$d-1" stars 480x640; snap "still-$d-2" stars 480x640; snap "still-$d-3" stars 701x733
  done
}
