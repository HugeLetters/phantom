#!/usr/bin/env bash
# Round 3 of the torn poster's stars (src/foundation/star_field.rs): B's stars in four brightnesses (V1, V2),
# moving. On the Linux worker through tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/grounds-r3.sh"; stills; films V1'
#
# In a clip only the stars move: the rest stands as it is 1.6 s in (`P5_HOLD`), so the clip loops.
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# snap NAME SCENE [SIZE] [PICTURE'S SIZE]
snap() {
  local size=${3:-960x600}
  P5_SCENE=$2 P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "${4:-$size}" --scale 2 --at 1.6 \
    >>out.log 2>>err.log || { cat err.log; return 1; }
}
stills() {
  local v
  for v in B V1 V2; do
    P5_GROUND=$v snap "$v-main" main
    P5_GROUND=$v snap "$v-settings" settings
  done
  P5_GROUND=V1 snap V1-long long
  P5_GROUND=V1 snap V1-main-640 main 640x320
  P5_GROUND=2 snap compare compare 960x600 1980x878
  # The spread's proof.
  P5_GROUND=V1 P5_STARS_SHOW=brightness snap spread-brightness stars
  P5_GROUND=V1 P5_STARS_SHOW=direction snap spread-direction stars
}
# agree: the shader and the paths draw the same picture, at the start and in motion; Reduced Motion is V1's.
agree() {
  local by at
  for by in paths shader; do for at in 1.6 2.35 3.9; do
    P5_HOLD=1 P5_STARS=game P5_STARS_BY=$by P5_GROUND=V1 P5_SCENE=stars P5_WIN=960x600 "$BIN" --snap "$OUT/agree-$by-$at.png" \
      --scene phantom-thieves-text --size 960x600 --scale 2 --at "$at" >/dev/null 2>>err.log || { cat err.log; return 1; }
  done; done
  P5_STARS=game P5_GROUND=V1 P5_SCENE=settings P5_WIN=960x600 "$BIN" --snap "$OUT/reduced.png" --scene phantom-thieves-text \
    --size 960x600 --scale 2 --at 3.9 --prefer reduce-motion >/dev/null 2>>err.log || { cat err.log; return 1; }
}
# frames DIR FPS SECONDS SCENE SIZE SCALE: from the start of the stars' clock.
frames() {
  mkdir -p "$1"
  P5_HOLD=1 P5_SCENE=$4 P5_WIN=$5 "$BIN" --scene phantom-thieves-text --size "$5" --scale "$6" --out "$1" --fps "$2" \
    --start 1.6 --duration "$3" >/dev/null 2>>err.log || { cat err.log; return 1; }
}
first() { find "$1" -name 'frame_*.png' | sort | head -1 | sed 's/.*frame_0*//; s/\.png//; s/^$/0/'; }
# enc DIR NAME FRAMES TIMES: the first FRAMES of DIR, TIMES over.
enc() {
  nice -n 19 ffmpeg -loglevel error -y -framerate 60 -start_number "$(first "$1")" -i "$1/frame_%04d.png" -frames:v "$3" \
    -vf "format=yuv420p,loop=$(($4 - 1)):$3:0" -frames:v $(($3 * $4)) -c:v libx264 -crf 12 -preset slow -threads 4 \
    -movflags +faststart "$OUT/$2.mp4"
}
# ends DIR NAME FRAMES: the loop's first frame, and the one it goes on to, which must be the same.
ends() {
  local n; n=$(first "$1")
  cp "$1/$(printf 'frame_%04d.png' "$n")" "$OUT/$2-first.png"
  cp "$1/$(printf 'frame_%04d.png' $((n + $3)))" "$OUT/$2-after-last.png"
}
# film NAME SCENE FPS SPEED FRAMES TIMES
film() {
  P5_STARS=$4 frames film "$3" "$(awk "BEGIN { print ($5 + 2) / $3 }")" "$2" 960x600 2
  enc film "$1" "$5" "$6"; ends film "$1" "$5"; rm -rf film
}
films() {
  export P5_GROUND=$1
  film move-game-main main 60 game 178 3
  film move-game-settings settings 60 game 178 3
  film move-slow-main main 60 slow 534 1
  film move-slow-settings settings 60 slow 534 1
  film move-game-settings-4x-slow settings 240 game 712 1
}
# beside: the pattern alone for star-game-beside.mp4, at 1.5 pixels a point and at 2.7 times that.
beside() {
  export P5_GROUND=$1 P5_STARS=game
  frames near 240 1.2 stars 120x268 4
  frames true 240 1.2 stars 320x720 1.5
  tar -cf "$OUT/beside.tar" near true
}
# bench: the CPU's time per frame, each way.
bench() {
  grep -m1 'model name' /proc/cpuinfo
  local size by scene
  for scene in ground main; do for size in 960x600 1920x1200; do for by in paths shader slot; do
    P5_BENCH=1 P5_GROUND=V1 P5_STARS=game P5_STARS_BY=$by P5_SCENE=$scene P5_WIN=$size "$BIN" 2>>err.log || { cat err.log; return 1; }
  done; done; done
}
