#!/usr/bin/env bash
# Renders the progress bars' final round (src/status.rs) headless, per theme: the board of every
# status at rest (and again with every row selected), its progress column close up, the status-change board as a clip at 60 fps and 4×
# slow, and the frames from the middle of each change side by side. Run on Linux, never on the Mac.
#
# P5_FONT_DIR holds Phantom Thieves' three faces (gui/src/style/thieves/fonts/*.ttf) and, for
# Jose's shop, a stand-in for SF Compact Rounded renamed to that family.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... scripts/bars.sh [phantom-thieves|jose-shop]...
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/bars}
WORK=${WORK:-$(mktemp -d)}
mkdir -p "$OUT" "$WORK"
themes=("$@")
[ ${#themes[@]} -gt 0 ] || themes=(phantom-thieves jose-shop)
low() { nice -n 19 ionice -c3 "$@"; }
enc() { low ffmpeg -loglevel error -y -threads 4 "$@"; }
mp4=(-c:v libx264 -crf 18 -preset slow -movflags +faststart -threads 4)
for th in "${themes[@]}"; do
  # Jose's boards are 120 taller, for the heap of moons.
  extra=$([ "$th" = jose-shop ] && echo 120 || echo 0)
  run() { low "$BIN" --scene "$th-status-$1" --size "1080x$2" "${@:3}" >/dev/null 2>>"$OUT/err.log"; }

  run final $((620 + extra)) --snap "$OUT/$th-board.png" --scale 2 --at 2.0
  run selected $((620 + extra)) --snap "$OUT/$th-board-selected.png" --scale 2 --at 2.0
  run final $((620 + extra)) --snap "$WORK/$th-x3.png" --scale 3 --at 2.0
  # The progress column with the status words beside it and the names' ends before it.
  enc -i "$WORK/$th-x3.png" -vf "crop=1260:1680:820:150" -frames:v 1 "$OUT/$th-zoom.png"

  f=$WORK/$th-change
  rm -rf "$f" "$f-slow"; mkdir -p "$f" "$f-slow"
  run change $((404 + extra)) --script scripts/empty.json --out "$f" --scale 2 --fps 60 --duration 10.5
  run change $((404 + extra)) --script scripts/empty.json --out "$f-slow" --scale 2 --fps 240 --start 0.9 --duration 4.1
  enc -framerate 60 -i "$f/frame_%04d.png" -vf format=yuv420p "${mp4[@]}" "$OUT/$th-change.mp4"
  enc -framerate 60 -i "$f-slow/frame_%04d.png" -vf format=yuv420p "${mp4[@]}" "$OUT/$th-change-4x-slow.mp4"

  # One line per change (its row, at 1 s and every 0.5 s after): before, three times on the way,
  # after.
  rows=() labels=""
  for i in 0 1 2 3 4 5 6 7; do
    cells=() k=0
    for d in -1 5 8 12 22; do
      n=$(printf %04d $((60 + 30 * i + d)))
      enc -i "$f/frame_$n.png" -vf "crop=720:72:660:$((168 + 72 * i)),pad=iw+8:ih:0:0:white" -frames:v 1 "$WORK/c$k.png"
      cells+=(-i "$WORK/c$k.png"); k=$((k + 1))
    done
    enc "${cells[@]}" -filter_complex "hstack=inputs=5,pad=iw:ih+8:0:0:white" -frames:v 1 "$WORK/r$i.png"
    rows+=(-i "$WORK/r$i.png")
  done
  enc "${rows[@]}" -filter_complex "vstack=inputs=8" -frames:v 1 "$OUT/$th-mid.png"
  rm -rf "$f" "$f-slow"
done
ls -la "$OUT"
