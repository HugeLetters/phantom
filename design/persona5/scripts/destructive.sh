#!/usr/bin/env bash
# Renders the destructive button's round (src/destructive.rs) headless: the sheets, each option's
# dialogs, and its close-up clip at 60 fps with the same walk 4× slow. The settled faces (#1304)
# go in P5_FONT_DIR.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... scripts/destructive.sh [stills|clips]
set -euo pipefail
cd "$(dirname "$0")/.."
what=${1:-all}
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/destructive}
WORK=${WORK:-$(mktemp -d)}
mkdir -p "$OUT" "$WORK"
lo() { if command -v ionice >/dev/null; then nice -n 19 ionice -c3 "$@"; else nice -n 19 "$@"; fi; }
snap() { lo "$BIN" --snap "$OUT/$1.png" --scene "$2" --size "$3" --scale "$4" --at 1.6 >/dev/null 2>>"$OUT/err.log"; }
th=phantom-thieves
if [ "$what" != clips ]; then
  snap sheet $th-destructive-sheet 1160x600 2
  snap sheet-zoom $th-destructive-zoom 640x460 4
  for n in 1 2 3 4; do
    snap clash-$n $th-destructive-clash-$n 960x600 2
    snap resume-$n $th-destructive-resume-$n 960x600 2
  done
fi
[ "$what" != stills ] || exit 0
enc() { lo ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 16 -preset slow -threads 4 -movflags +faststart "$2"; }
for n in 1 2 3 4; do
  f=$WORK/$n
  rm -rf "$f" "$f-slow"; mkdir -p "$f" "$f-slow"
  run() { lo "$BIN" --scene $th-destructive-$n --script scripts/destructive.json --size 480x200 --scale 3 --pointer "$@" >/dev/null 2>>"$OUT/err.log"; }
  run --out "$f" --fps 60 --duration 4.6
  run --out "$f-slow" --fps 240 --start 0.5 --duration 3.7
  enc "$f" "$OUT/option-$n.mp4"
  enc "$f-slow" "$OUT/option-$n-4x-slow.mp4"
done
