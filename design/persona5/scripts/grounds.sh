#!/usr/bin/env bash
# The window backgrounds (src/foundation/grounds.rs). On the Linux worker through tests/render.rs, as
# text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/grounds.sh"; stills; films'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# snap NAME SCENE [SIZE] [PICTURE'S SIZE]: `P5_GROUND` is the direction, none for text round 5's look.
snap() {
  local size=${3:-960x600}
  P5_SCENE=$2 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "${4:-$size}" --scale 2 --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

# one DIRECTION: its whole set.
one() {
  export P5_GROUND=$1
  local s
  for s in main settings empty long clash; do snap "$1-$s" "$s"; done
  snap "$1-reds" reds 960x600 1400x900
  snap "$1-main-720" main 720x600
  snap "$1-settings-720" settings 720x600
  for s in main settings empty clash; do snap "$1-$s-640" "$s" 640x320; done
}
stills() {
  local d
  for d in ${DIRS:-1 2 3}; do one "$d"; done
  unset P5_GROUND
  snap compare compare 960x600 1980x878
}

# frames DIR FPS [ARG...]
frames() {
  local dir=$1 fps=$2; shift 2
  mkdir -p "$dir"
  P5_SCENE=main P5_WIN=960x600 "$BIN" --scene phantom-thieves-text --size 960x600 --scale 2 --out "$dir" --fps "$fps" \
    --start "${START:-0}" --duration "${DUR:-2}" "$@" >/dev/null 2>>err.log || { cat err.log; return 1; }
}
enc() {
  nice -n 19 ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow \
    -threads 4 -movflags +faststart "$OUT/$2.mp4"
}
# film NAME: the main window at normal speed and 4x slow, both really rendered.
film() {
  frames normal 60; enc normal "$1"; rm -rf normal
  frames slow 240; enc slow "$1-slow"; rm -rf slow
}
# films: the rays as the window opens; the cut as the details pane opens.
films() {
  P5_GROUND=1 START=0 DUR=1.6 film 1-window-opens
  P5_GROUND=3 P5_OPEN=1.5 START=1 DUR=1.5 film 3-pane-opens
}
# reduced: still rays' first frames with Reduced Motion, and the settled picture's, as they are.
reduced() {
  P5_GROUND=1 START=0 DUR=0.1 frames reduced 60 --prefer reduce-motion
  cp reduced/frame_0001.png "$OUT/reduced-1.png"
  P5_GROUND=3 P5_OPEN=1.5 START=1.5 DUR=0.1 frames reduced3 60 --prefer reduce-motion
  cp reduced3/frame_0002.png "$OUT/reduced-3.png"
}
