#!/usr/bin/env bash
# Text round 1 (src/foundation/text_r1.rs): the stills of every direction and window.
# On the Linux worker through tests/render.rs:
#
#   P5_JOBS='. "$SRC/scripts/text-r1.sh"; stills'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# still NAME DIRECTION SCENE [SIZE] [SCALE]
still() {
  local size=${4:-960x600}
  P5_DIR=$2 P5_SCENE=$3 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "$size" --scale "${5:-2}" --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

stills() {
  local d s
  for d in ${DIRS:-1 2 3}; do
    for s in ${SCENES:-icons folders clash main settings}; do still "$d-$s" "$d" "$s"; done
    [ -n "${QUICK:-}" ] && continue
    still "$d-icons-close" "$d" icons-close 620x340 3
    still "$d-folders-close" "$d" folders-close 560x270 3
    for s in icons folders clash; do still "$d-$s-small" "$d" "$s" 640x320; done
  done
  [ -n "${QUICK:-}" ] || still roles 1 roles 960x760
}