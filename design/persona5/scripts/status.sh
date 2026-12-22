#!/usr/bin/env bash
# Renders the status boards (src/status.rs) headless: for each option of a group, its board at 60
# fps as a clip at normal speed, with stills pulled from its frames, and a short window again at
# 240 fps, as a 60 fps clip 4× slow. On Linux, put the stand-in fonts (the set
# #1304 uses) in P5_FONT_DIR; a Mac has the named faces.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... scripts/status.sh done [phantom-thieves|jose-shop] [option...]
set -euo pipefail
cd "$(dirname "$0")/.."
group=$1
themes=${2:-"phantom-thieves jose-shop"}
shift $(( $# >= 2 ? 2 : 1 ))
opts=${*:-}
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/status}
WORK=${WORK:-$(mktemp -d)}
mkdir -p "$OUT"
# Per group: the board's height, the clip's length, the 4× slow window (start, end, in s), the
# pointer script and the stills' times. The board is 1080 wide; Jose's is 120 taller, for the heap.
case $group in
  done) hh=404 dur=15 slow="7.0 9.0" script=status-done stills="1.5 5.5 8.5 14.5" ;;
  halted) hh=584 dur=15 slow="7.0 9.0" script=empty stills="1.5 5.5 8.5 14.5" ;;
  drive) hh=512 dur=15 slow="0.5 2.5" script=status-drive stills="1.5 2.4 5.5 8.5 14.5" ;;
  move) hh=476 dur=15 slow="7.0 9.0" script=status-move stills="1.5 2.4 5.5 8.5 14.5" ;;
  change) hh=404 dur=10.5 slow="0.9 3.0" script=empty stills="0.5 1.08 1.15 1.25 4.9 9.9" ;;
  space) hh=404 dur=6 slow="0.5 2.0" script=empty stills="1.5" ;;
  *) echo "unknown group $group" >&2; exit 2 ;;
esac
read -r s0 s1 <<<"$slow"
enc() { nice -n 10 ffmpeg -loglevel error -y "$@"; }
for th in $themes; do
  n=$(case $group in change) echo 4 ;; space) [ "$th" = jose-shop ] && echo 2 || echo 3 ;; *) echo 3 ;; esac)
  for o in ${opts:-$(seq 1 "$n")}; do
    scene=$th-status-$group-$o
    f=$WORK/$scene
    rm -rf "$f" "$f-slow"; mkdir -p "$f" "$f-slow"
    tall=$(( hh + $( [ "$th" = jose-shop ] && echo 120 || echo 0 ) ))
    run() { nice -n 10 "$BIN" --scene "$scene" --script "scripts/$script.json" --size "1080x$tall" --scale 2 --pointer "$@" >/dev/null 2>>"$OUT/err.log"; }
    run --out "$f" --fps 60 --duration "$dur"
    run --out "$f-slow" --fps 240 --start "$s0" --duration "$(awk "BEGIN{print $s1-$s0}")"
    enc -framerate 60 -i "$f/frame_%04d.png" -vf "format=yuv420p" -c:v libx264 -crf 18 -preset slow -movflags +faststart "$OUT/$scene.mp4"
    enc -framerate 60 -i "$f-slow/frame_%04d.png" -vf "format=yuv420p" -c:v libx264 -crf 18 -preset slow -movflags +faststart "$OUT/$scene-4x-slow.mp4"
    for at in $stills; do
      i=$(awk "BEGIN{printf \"%04d\", int($at*60+0.5)}")
      cp "$f/frame_$i.png" "$OUT/$scene-at-$at.png"
    done
    rm -rf "$f" "$f-slow"
  done
done
