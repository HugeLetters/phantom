#!/usr/bin/env bash
# The main window's two panes, round 2: the palette's and the notice's paper at three strengths
# (src/paper.rs, src/foundation/text_r4/panes.rs). On the Linux worker through tests/render.rs:
#
#   P5_JOBS='. "$SRC/scripts/panes-r2.sh"; all'
. "$SRC/scripts/panes-r1.sh"

stills() {
  local v
  for v in 1 2 3 B; do
    export P5_PANES=$v
    snap $v-main
    P5_DATA=long P5_ON=18 P5_SCROLL=48 snap $v-foot
    P5_TOOL=hover P5_SEED=3120 snap $v-hover
    [ $v = B ] && continue
    snap $v-main-640 640x320
    snap $v-main-720 720x600
    P5_DATA=long snap $v-long
    P5_DATA=long P5_ON=1 P5_SCROLL=42 snap $v-top
    P5_DATA=empty snap $v-empty
    P5_DATA=empty snap $v-empty-640 640x320
    P5_DATA=drag P5_PANE=94 snap $v-least
    P5_DATA=drag P5_PANE=310 snap $v-most
    P5_OVER=palette snap $v-palette
    P5_OVER=notice snap $v-notice
    P5_TOOL=press P5_SEED=3120 snap $v-press
    P5_TOOL=focus P5_SEED=3120 snap $v-focus
  done
  export P5_PANES=2 P5_DATA=drag P5_PANE=200
  P5_GAP=hover snap 2-gap-hover
  P5_GAP=drag snap 2-gap-drag
  unset P5_PANES P5_DATA P5_PANE
}
# ship: what's in $OUT so far, printed as render.rs does at its end, so the stills don't wait for the clips.
ship() { echo; echo P5-TAR-BEGIN; tar -C "$OUT" -c . | base64; echo P5-TAR-END; rm -f "$OUT"/*; }
# resize VERSION: the window resized by its corner, at real speed and 4 times slower.
resize() {
  local first n name=resize-$1
  mkdir -p film
  P5_PANES=$1 P5_SCENE=panes-resize P5_DATA=drag P5_PANE=200 "$BIN" --scene phantom-thieves-text --size 1120x720 --scale 2 --out film --fps 240 \
    --start 1.6 --duration 5 >/dev/null 2>>err.log || { cat err.log; return 1; }
  first=$(ls film | sort | head -1 | sed 's/.*frame_0*//; s/\.png//; s/^$/0/')
  n=$(ls film | wc -l)
  echo "FRAMES $name $n from $first"
  enc() { nice -n 19 ffmpeg -loglevel error -y -framerate "$1" -start_number "$first" -i film/frame_%04d.png -vf "$2format=yuv420p" -r 60 \
    -c:v libx264 -crf 16 -preset slow -threads 4 -movflags +faststart "$OUT/$name$3.mp4"; }
  enc 240 "select='not(mod(n,4))',setpts=N/60/TB," ""
  enc 60 "" -4x-slow
  local k; for k in 0 200 280 281 400 600 700 900 $((n - 1)); do
    cp film/"$(printf 'frame_%04d.png' $((first + k)))" "$OUT/$name-frame-$k.png"
  done
  rm -rf film
}
all() {
  reach; stills; ship
  film 2 plate || echo "FAILED drag"
  resize 2 || echo "FAILED resize"
}