#!/usr/bin/env bash
# Text round 4 (src/foundation/text_r4.rs). On the Linux worker through tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/text-r4.sh"; stills NAME...; films'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# still NAME SCENE [SIZE] [SCALE]
still() {
  local size=${3:-960x600}
  P5_SCENE=$2 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "$size" --scale "${4:-2}" --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

stills() {
  local s
  for s in "$@"; do
    case $s in
      roles) still roles roles 1180x626 ;;
      titles) still titles titles 1500x390 ;;
      pair) still pair pairs 1100x272 3 ;;
      app-states) still app-states app-states 960x366 ;;
      app-states-small) still app-states-small app-states 640x366 ;;
      long-names) still long-names lists 720x600 ;;
      settings-small-end) P5_SCROLL=52 still settings-small-end settings 640x320 ;;
      *-small) still "$s" "${s%-small}" 640x320 ;;
      *) still "$s" "$s" ;;
    esac
  done
}

# frames DIR FPS [ARG...]: scripts/pair.json played in the App icon window.
frames() {
  local dir=$1 fps=$2; shift 2
  mkdir -p "$dir"
  P5_CURSOR="$SRC/scripts/pair.json" P5_SCENE=icons P5_WIN=960x600 "$BIN" --scene phantom-thieves-text --size 960x600 --scale 2 --script "$SRC/scripts/pair.json" --pointer \
    --out "$dir" --fps "$fps" --start 1.5 --duration "${DUR:-5}" "$@" >/dev/null 2>>err.log || { cat err.log; return 1; }
}
enc() {
  nice -n 19 ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow \
    -threads 4 -movflags +faststart "$OUT/$2.mp4"
}

# films: the pair rows under the pointer, at normal speed and 4x slow.
films() {
  frames normal 60; enc normal pair; rm -rf normal
  frames slow 240; enc slow pair-slow; rm -rf slow
}
# reduced: the first second with Reduced Motion, its frames as they are.
reduced() {
  DUR=1 frames reduced 60 --prefer reduce-motion
  mkdir -p "$OUT/reduced"; cp reduced/*.png "$OUT/reduced/"
}
