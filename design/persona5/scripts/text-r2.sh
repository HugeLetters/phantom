#!/usr/bin/env bash
# Text round 2 (src/foundation/text_r2.rs): A and B in every window. On the Linux worker through
# tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/text-r2.sh"; stills'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# still NAME SET SCENE [SIZE] [SCALE]
still() {
  local size=${4:-960x600}
  P5_SET=$2 P5_SCENE=$3 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "$size" --scale "${5:-2}" --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

stills() {
  local d s
  for d in ${SETS:-a b}; do
    for s in ${SCENES:-icons folders clash main settings}; do still "$d-$s" "$d" "$s"; done
    [ -n "${QUICK:-}" ] && continue
    still "$d-icons-close" "$d" icons-close 660x366 3
    still "$d-lists-close" "$d" lists 720x600 3
    for s in icons folders clash main; do still "$d-$s-small" "$d" "$s" 640x320; done
  done
  [ -n "${QUICK:-}" ] || still pair a pair 640x230 3
}
