#!/usr/bin/env bash
# Popups round 1 (src/foundation/text_r4/popups.rs). On the Linux worker through tests/render.rs, as text-r1.sh:
#
#   P5_JOBS='. "$SRC/scripts/popups-r1.sh"; stills; films'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# shot NAME OPTION SCENE SIZE [VAR=VALUE...]
shot() {
  local name=$1 opt=$2 scene=$3 size=$4; shift 4
  env P5_OPT="$opt" P5_SCENE="$scene" P5_WIN="$size" "$@" "$BIN" --snap "$OUT/$name.png" --scene phantom-thieves-text \
    --size "$size" --scale "${SCALE:-2}" --at 1.6 >/dev/null 2>>err.log || { cat err.log; return 1; }
}

palettes() {
  local o
  for o in ${OPTS:-1 2 3}; do
    shot "palette-$o" "$o" palette 960x600 P5_AT=4 &
    shot "palette-$o-typed" "$o" palette 960x600 P5_QUERY=appe &
    shot "palette-$o-nothing" "$o" palette 960x600 P5_QUERY=qwerty &
    shot "palette-$o-720" "$o" palette 720x600 P5_AT=1 &
    wait
  done
}
rest() {
  local o
  for o in ${OPTS:-1 2}; do
    shot "popup-$o" "$o" popup 960x600 P5_OPEN=1 &
    shot "segments-$o" "$o" segments 960x600 &
    shot "rename-$o-file" "$o" rename-file 960x600 &
    shot "rename-$o-name" "$o" rename-name 960x600 &
    wait
    SCALE=3 shot "popup-$o-states" "$o" popup-states 860x100 &
    SCALE=3 shot "segments-$o-states" "$o" segment-states 640x100 &
    wait
  done
}
# before: two of the text round's pictures, which nothing here may change.
before() {
  shot before-main 1 main 960x600 &
  shot before-settings 1 settings 960x600 &
  shot before-icons 1 icons 960x600 &
  wait
}

# frames DIR FPS START DURATION OPTION SCENE [VAR=VALUE...] [-- ARG...]
frames() {
  local dir=$1 fps=$2 start=$3 dur=$4 opt=$5 scene=$6 vars=() args=(); shift 6
  while [ $# -gt 0 ] && [ "$1" != -- ]; do vars+=("$1"); shift; done
  [ $# -gt 0 ] && { shift; args=("$@"); }
  mkdir -p "$dir"
  env P5_OPT="$opt" P5_SCENE="$scene" P5_WIN=960x600 ${vars[@]+"${vars[@]}"} "$BIN" --scene phantom-thieves-text --size 960x600 --scale 2 \
    --out "$dir" --fps "$fps" --start "$start" --duration "$dur" ${args[@]+"${args[@]}"} >/dev/null 2>>err.log || { cat err.log; return 1; }
}
enc() {
  ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow \
    -threads 4 -movflags +faststart "$OUT/$2.mp4"
  rm -rf "$1"
}

palette_films() {
  local o
  for o in ${OPTS:-1 2 3}; do
    { frames "n$o" 60 1.7 4.4 "$o" palette P5_PLAY=keys; enc "n$o" "palette-$o"; } &
    { frames "s$o" 240 1.9 2.45 "$o" palette P5_PLAY=keys; enc "s$o" "palette-$o-4x-slow"; } &
    wait
  done
  frames r 60 1.7 4.4 "${BEST:-3}" palette P5_PLAY=keys -- --prefer reduce-motion; enc r palette-reduced-motion
}
popup_films() {
  local o p="$SRC/scripts/popup.json"
  for o in ${OPTS:-1 2}; do
    { frames "pn$o" 60 1.6 4.3 "$o" popup-motion P5_CURSOR="$p" -- --script "$p" --pointer; enc "pn$o" "popup-$o"; } &
    { frames "ps$o" 240 2.2 2.9 "$o" popup-motion P5_CURSOR="$p" -- --script "$p" --pointer; enc "ps$o" "popup-$o-4x-slow"; } &
    wait
  done
  frames pr 60 1.6 4.3 "${BEST_POP:-2}" popup-motion P5_CURSOR="$p" -- --script "$p" --pointer --prefer reduce-motion; enc pr popup-reduced-motion
}