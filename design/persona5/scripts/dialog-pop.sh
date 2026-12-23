#!/usr/bin/env bash
# Round 4 of the Phantom Thieves dialog (src/foundation.rs, `dialog_r4`): one way of popping in
# (P5_POP 1-3) on one option, as a clip at normal speed and the open and the close 4x slow.
# On Linux, as foundation.sh; one at a time.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... scripts/dialog-pop.sh OPTION POP
set -euo pipefail
cd "$(dirname "$0")/.."
opt=$1 pop=$2
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/dialog-r4}
WORK=${WORK:-$(mktemp -d)}
name=phantom-thieves-dialog-$opt-pop-$pop
f=$WORK/$name
mkdir -p "$OUT" "$f" "$f-open" "$f-close"
run() {
  P5_POP=$pop nice -n 19 ionice -c3 "$BIN" --scene "phantom-thieves-dialog-$opt" --script scripts/dialog-pop.json \
    --size 960x600 --scale 2 --pointer "$@" >/dev/null 2>>"$OUT/err.log"
}
enc() { nice -n 19 ionice -c3 ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow -threads 4 -movflags +faststart "$2"; }
run --out "$f" --fps 60 --duration 4.6
run --out "$f-open" --fps 240 --start 0.45 --duration 0.6
run --out "$f-close" --fps 240 --start 1.85 --duration 0.35
# The open, then the close, as one run of frames.
n=$(find "$f-open" -name 'frame_*.png' | wc -l)
for p in "$f-close"/frame_*.png; do
  i=${p##*_}; i=$((10#${i%.png}))
  mv "$p" "$f-open/$(printf 'frame_%04d.png' $((n + i)))"
done
enc "$f/frame_%04d.png" "$OUT/$name.mp4"
enc "$f-open/frame_%04d.png" "$OUT/$name-4x-slow.mp4"
