#!/usr/bin/env bash
# The main window's two panes, round 1 (src/foundation/text_r4/panes.rs). On the Linux worker through
# tests/render.rs, as grounds-r3.sh:
#
#   P5_JOBS='. "$SRC/scripts/panes-r1.sh"; stills'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts" P5_GROUND=V1

# snap NAME [SIZE] [PICTURE'S SIZE]: the panes scene, or $SCENE.
snap() {
  local size=${2:-960x600}
  P5_SCENE=${SCENE:-panes} P5_WIN=$size "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "${3:-$size}" --scale 2 \
    --at 1.6 >>out.log 2>>err.log || { cat err.log; return 1; }
}
stills() {
  local v
  for v in A B C; do
    export P5_PANES=$v
    snap $v-main
    snap $v-main-640 640x320
    snap $v-main-720 720x600
    P5_DATA=long snap $v-long
    P5_DATA=long P5_ON=16 snap $v-foot
    P5_DATA=empty snap $v-empty
    P5_DATA=empty snap $v-empty-640 640x320
    P5_DATA=drag P5_PANE=94 snap $v-least
    P5_DATA=drag P5_PANE=310 snap $v-most
    P5_DATA=drag P5_PANE=183 snap $v-between
  done
  P5_PANES=strips snap tried-strips
  SCENE=panes-compare snap compare 960x600 1980x878
}
# gap VERSION: both grips in every state.
gap() {
  local g st
  export P5_PANES=$1 P5_DATA=drag
  for g in plate lips; do for st in rest hover drag; do
    P5_GRIP=$g P5_GAP=$st P5_PANE=200 snap gap-$g-$st
  done
  P5_GRIP=$g P5_GAP=drag P5_PANE=310 snap gap-$g-most
  P5_GRIP=$g P5_GAP=drag P5_PANE=94 snap gap-$g-least
  done
}
# tools SEED: the toolbar in every state, today and in each version, at the three sizes.
tools() {
  local v st size
  export P5_SEED=$1
  for v in today A B C; do for st in rest hover press focus; do for size in 960x600 720x600 640x320; do
    [ $v = B ] || [ $v = today ] || [ $size = 960x600 ] || continue
    P5_PANES=$v P5_TOOL=$st snap tool-$v-$st-$size $size
  done; done; done
}
reach() { P5_REACH=1 "$BIN"; }
# frames DIR FPS
frames() {
  mkdir -p "$1"
  P5_SCENE=panes P5_WIN=960x600 P5_DATA=drag P5_DRAG=1 "$BIN" --scene phantom-thieves-text --size 960x600 --scale 2 --out "$1" --fps "$2" \
    --start 1.6 --duration 4.9 >/dev/null 2>>err.log || { cat err.log; return 1; }
}
# film VERSION GRIP: every frame at 240 a second; every fourth of them is the clip at real speed.
film() {
  local n first name=drag-$1-$2
  P5_PANES=$1 P5_GRIP=$2 frames film 240
  first=$(ls film | sort | head -1 | sed 's/.*frame_0*//; s/\.png//; s/^$/0/')
  n=$(ls film | wc -l)
  echo "FRAMES $name $n from $first"
  enc() { nice -n 19 ffmpeg -loglevel error -y -framerate "$1" -start_number "$first" -i film/frame_%04d.png -vf "$2format=yuv420p" -r 60 \
    -c:v libx264 -crf 14 -preset slow -threads 4 -movflags +faststart "$OUT/$name$3.mp4"; }
  enc 240 "select='not(mod(n,4))',setpts=N/60/TB," ""
  enc 60 "" -4x-slow
  # Frames to compare with stills at the same height, and three to look at.
  local k; for k in 0 230 300 400 560 700 1000 $((n - 1)); do
    cp film/"$(printf 'frame_%04d.png' $((first + k)))" "$OUT/$name-frame-$k.png"
  done
  # What must not move: the poster beside the panes, the list's sides, the details' foot, the list's top. The most any pixel there
  # differs from the first frame, over all of them, of 255.
  local at; for at in 10:1080:0:0 8:1080:1912:0 36:290:0:110 30:290:1890:110 36:36:0:1052 30:36:1890:1052 400:10:600:1108 400:12:600:98; do
    echo "STILL $name $at: $(ffmpeg -loglevel error -loop 1 -i film/"$(printf 'frame_%04d.png' "$first")" -start_number "$first" -i film/frame_%04d.png \
      -filter_complex "[0]crop=$at,format=gray[a];[1]crop=$at,format=gray[b];[a][b]blend=all_mode=difference:shortest=1,signalstats,metadata=print:key=lavfi.signalstats.YMAX:file=-" \
      -f null - | sed -n 's/.*YMAX=//p' | sort -n | tail -1) at most"
  done
  rm -rf film
}
# all: everything round 1 shows. A clip that fails doesn't lose the rest.
all() {
  reach; stills; gap B; tools 3120; films
}
films() {
  unset P5_PANES P5_DATA P5_SEED
  local c; for c in "B plate" "B lips" "A plate" "C plate"; do film $c || echo "FAILED $c"; done
}
