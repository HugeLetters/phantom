#!/usr/bin/env bash
# The status bar's ghost in every state, round 1 (src/foundation/text_r4/ghost.rs). On the Linux worker through
# tests/render.rs, as panes-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/ghost-r1.sh"; stills; films'
# Drawn by the CPU: the worker's GPU runs its user's desktop, and renders have hung it.
if [ "$(uname)" = Linux ]; then
  export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json LIBGL_ALWAYS_SOFTWARE=1
  [ -r "$VK_DRIVER_FILES" ] || { echo "no software Vulkan driver: not drawing"; exit 1; }
fi
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts" P5_GROUND=V1 P5_WIN=960x600

# snap NAME SCENE SIZE [MORE...]
snap() {
  local name=$1 scene=$2 size=$3
  shift 3
  P5_SCENE=$scene "$BIN" --snap "$OUT/$name.png" --scene phantom-thieves-text --size "$size" --scale 2 --at 1.6 "$@" \
    >>out.log 2>>err.log || { cat err.log; return 1; }
}
stills() {
  local v
  for v in A B; do
    P5_GHOST=$v snap $v-states ghost-sheet 1080x810
  done
  P5_GHOST=A snap compare ghost-compare 1120x900
}
# windows: the whole window, as approved and in both directions.
windows() {
  local v k
  export P5_PANES=2
  snap today-window panes 960x600
  for v in A B; do for k in ${P5_STATES:-0 1 2 5}; do
    P5_GHOST=$v P5_STATE=$k snap $v-window-$k panes 960x600
  done; done
}
# film NAME SECONDS: every frame at 240 a second; every fourth of them is the clip at real speed.
film() {
  local first n
  mkdir -p film
  P5_SCENE=ghost-film "$BIN" --scene phantom-thieves-text --size 960x260 --scale 2 --out film --fps 240 --start 1.6 --duration "$2" \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
  first=$(ls film | sort | head -1 | sed 's/.*frame_0*//; s/\.png//; s/^$/0/')
  n=$(ls film | wc -l)
  echo "FRAMES $1 $n from $first"
  enc() { nice -n 19 ffmpeg -nostdin -loglevel error -y -framerate "$1" -start_number "$first" -i film/frame_%04d.png -vf "$2format=yuv420p" -r 60 \
    -c:v libx264 -crf 14 -preset slow -threads 4 -movflags +faststart "$OUT/$name$3.mp4"; }
  local name=$1
  enc 240 "select='not(mod(n,4))',setpts=N/60/TB," ""
  enc 60 "" -4x-slow
  rm -rf film
}
films() {
  local v
  for v in A B; do export P5_GHOST=$v; film $v-clip 8.1; done
  P5_FILM=peers P5_GHOST=B film B-peers-clip 3.2
}
