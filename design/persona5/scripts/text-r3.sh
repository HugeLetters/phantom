#!/usr/bin/env bash
# Text round 3 (src/foundation/text_r3.rs). On the Linux worker through tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/text-r3.sh"; stills NAME...'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# still NAME VERSION SCENE [SIZE] [SCALE]
still() {
  local size=${4:-960x600}
  P5_T=$2 P5_SCENE=$3 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "$size" --scale "${5:-2}" --at ${AT:-1.6} \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

stills() {
  local s
  for s in "$@"; do
    case $s in
      roles) still roles "${T:-1}" roles 1180x510 ;;
      counts) still counts 1 counts 1320x500 ;;
      titles) still titles 1 titles 1500x390 ;;
      lists) still "lists-${T:-1}" "${T:-1}" lists 720x600 ;;
      icons-close) still icons-close "${T:-1}" icons-close 660x366 3 ;;
      settings-end) P5_SCROLL=${SCROLL:-52} still settings-end "${T:-1}" settings 640x320 ;;
      *-small) still "${T:-1}-$s" "${T:-1}" "${s%-small}" 640x320 ;;
      *) still "${T:-1}-$s" "${T:-1}" "$s" ;;
    esac
  done
}
