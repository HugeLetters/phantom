#!/usr/bin/env bash
# Segments round 2 (src/foundation/text_r4/popups/seg2.rs). On the Linux worker through
# tests/render.rs, as popups-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/segments-r2.sh"; stills; films "1 2 3"'
. "$SRC/scripts/popups-r1.sh"

stills() {
  local o
  for o in 1 2 3; do
    SCALE=3 shot "$o-states" "$o" seg2-states 1560x160 &
    shot "$o" "$o" seg2 960x600 &
  done
  wait
  shot compare 2 seg2-compare 490x300 &
  shot before-segments-2 2 segments 960x600 &
  wait
}

# Rendered at 240 fps: every frame is the 4x slow clip, every fourth the clip. The crop is the
# picker with room round it, out of the 960x600 window at 2x.
CROP=crop=900:660:570:160
film() {
  local o=$1 name=$2 p="$SRC/scripts/segments-r2.json"
  frames "f$o" 240 1.6 7.6 "$o" seg2 P5_CURSOR="$p" P5_KEYS="6.6:f,7.2:1,8.1:0" -- --script "$p" --pointer
  ffmpeg -loglevel error -y -threads 2 -framerate 60 -i "f$o/frame_%04d.png" -vf "$CROP,format=yuv420p" -c:v libx264 -crf 18 -preset medium \
    -threads 2 -movflags +faststart "$OUT/$name-4x-slow.mp4"
  ffmpeg -loglevel error -y -threads 2 -framerate 240 -i "f$o/frame_%04d.png" -vf "select=not(mod(n\,4)),setpts=N/60/TB,$CROP,format=yuv420p" \
    -r 60 -c:v libx264 -crf 18 -preset medium -threads 2 -movflags +faststart "$OUT/$name.mp4"
  rm -rf "f$o"
}
films() {
  local o
  for o in $1; do film "$o" "$o" & done
  wait
}
# Reduced Motion: two frames of each, right after a change.
reduced() {
  local o p="$SRC/scripts/segments-r2.json"
  for o in 1 2 3; do
    frames "r$o" 60 1.6 1.9 "$o" seg2 P5_CURSOR="$p" -- --script "$p" --pointer --prefer reduce-motion
    cp "r$o/frame_0107.png" "$OUT/reduced-$o.png"
    rm -rf "r$o"
  done
}
