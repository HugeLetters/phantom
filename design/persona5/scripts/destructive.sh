#!/usr/bin/env bash
# Round 2 of the destructive button (src/destructive.rs), headless: the sheets, the clash dialog on
# dialog looks 11 and 16, and the close-up clip of one option at 60 fps and 4x slow.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... CLIP=1 scripts/destructive.sh
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/destructive}
WORK=${WORK:-$(mktemp -d)}
clip=${CLIP:-1}
export P5_FACES=bundled
mkdir -p "$OUT" "$WORK"
lo() { if command -v ionice >/dev/null; then nice -n 19 ionice -c3 "$@"; else nice -n 19 "$@"; fi; }
snap() { lo "$BIN" --snap "$OUT/$1.png" --scene "phantom-thieves-destructive-$2" --size "$3" --scale "$4" --at 1.6 >/dev/null 2>>"$OUT/err.log"; }
snap rest rest 600x470 4
snap states states 900x760 3
snap proof proof 600x480 4
for n in 1 2 3 4; do
  export P5_DESTR=$n
  snap clash-11-$n clash-11 960x600 2
  snap clash-16-$n clash-16 960x600 2
done
# Look 16 with its two slabs' colours swapped, so the grey one lies under Replace.
export P5_DESTR=1
P5_COL="#4a4a4a,#a8000c,#0b0b0b,-,-" snap clash-16-swapped clash-16 960x600 2
export P5_DESTR=$clip
[ "$clip" != 0 ] || exit 0
enc() { lo ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 16 -preset slow -threads 4 -movflags +faststart "$2"; }
f=$WORK/clip
rm -rf "$f" "$f-slow"
mkdir -p "$f" "$f-slow"
run() { lo "$BIN" --scene phantom-thieves-destructive-close --script scripts/destructive.json --size 480x200 --scale 3 --pointer "$@" >/dev/null 2>>"$OUT/err.log"; }
run --out "$f" --fps 60 --duration 4.6
run --out "$f-slow" --fps 240 --start 0.8 --duration 3.3
enc "$f" "$OUT/option-$clip.mp4"
enc "$f-slow" "$OUT/option-$clip-4x-slow.mp4"