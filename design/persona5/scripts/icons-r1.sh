#!/usr/bin/env bash
# Icons and icon buttons, round 1 (src/foundation/icons_r1.rs). On the Linux worker through
# tests/render.rs, as text-r4.sh:
#
#   P5_JOBS='. "$SRC/scripts/icons-r1.sh"; stills NAME...; film 1'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"

# snap NAME SCENE SIZE [SCALE]
snap() {
  P5_SCENE=$2 P5_WIN=$3 "$BIN" --snap "$OUT/$1.png" --scene phantom-thieves-text --size "$3" --scale "${4:-2}" --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

# stills NAME...: `set-1` to `set-3` and `styles`; the rest once per system in $SYSTEMS, one button held
# under the pointer, which $P5_POINT draws.
stills() {
  local s n
  for s in "$@"; do
    case $s in
      set) for n in 1 2 3; do P5_ICONS=$n snap "icons-$n" set 1240x600; done ;;
      styles) snap icons-in-menus styles 1040x596 ;;
      *) for n in ${SYSTEMS:-1 2 3}; do P5_BTN=$n still "$n-$s" "$s"; done ;;
    esac
  done
}
still() {
  case $2 in
    states) snap "$1" states 860x450 3 ;;
    main) P5_HOVER=tog-1 P5_POINT=48,146 snap "$1" main 960x600 ;;
    twenty) P5_HOVER=tog-6 P5_POINT=46,304 snap "$1" twenty 960x800 ;;
    settings) P5_HOVER=zoom-in P5_POINT=755,311 snap "$1" settings 960x600 ;;
    notices) P5_HOVER=dismiss P5_POINT=495,443 snap "$1" notices 960x600 ;;
    clash) P5_HOVER=reveal P5_POINT=714,217 snap "$1" clash 960x600 ;;
    added) P5_HOVER=remove-0 P5_POINT=457,451 snap "$1" added 960x600 ;;
  esac
}

# frames DIR FPS: scripts/icons-r1.json played over the main window, the conflict dialog and Settings.
frames() {
  mkdir -p "$1"
  P5_CURSOR="$SRC/scripts/icons-r1.json" P5_CUTS=$(cat "$SRC/scripts/icons-r1.cuts") P5_SCENE=film P5_WIN=960x600 "$BIN" --scene phantom-thieves-text \
    --size 960x600 --scale 2 --script "$SRC/scripts/icons-r1.json" --pointer --out "$1" --fps "$2" --start 1.5 --duration "${DUR:-10.6}" \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}
enc() {
  nice -n 19 ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow \
    -threads 4 -movflags +faststart "$OUT/$2.mp4"
}
# film SYSTEM: at normal speed, and 4x slower from frames of its own.
film() {
  export P5_BTN=$1
  frames "normal-$1" 60; enc "normal-$1" "$1-pointer"; rm -rf "normal-$1"
  frames "slow-$1" 240; enc "slow-$1" "$1-pointer-4x-slower"; rm -rf "slow-$1"
}