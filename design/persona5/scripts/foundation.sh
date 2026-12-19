#!/usr/bin/env bash
# Renders the foundation parts' scenes (src/foundation.rs) headless: for each option of a part,
# its walk (scripts/<part>.json) at 240 fps, encoded as a 60 fps clip at normal speed and a 4×
# slow one of its interactions, and stills pulled from the frames. Run on Linux with the stand-in
# fonts in P5_FONT_DIR (the set #1304 uses); never on the Mac.
#
#   P5_FONT_DIR=... BIN=... OUT=... WORK=... scripts/foundation.sh dialog [phantom-thieves|jose-shop] [option...]
set -euo pipefail
cd "$(dirname "$0")/.."
part=$1
themes=${2:-"phantom-thieves jose-shop"}
shift $(( $# >= 2 ? 2 : 1 ))
opts=${*:-}
BIN=${BIN:-target/release/persona5-sketches}
OUT=${OUT:-out/foundation}
WORK=${WORK:-$(mktemp -d)}
mkdir -p "$OUT"
# Per part: the walk's length, the 4× slow window (start, end, in s), the crop (w:h:x:y at 2×),
# and the stills' times.
case $part in
  dialog) dur=7.6 slow="0.3 5.9" crop="1920:1200:0:0" stills="0.62 1.3 2.2 3.8 4.55 5.0" ;;
  menu) dur=9.6 slow="0.3 5.8" crop="1240:820:440:200" stills="0.62 1.2 2.1 4.5 5.2 8.2" ;;
  popover) dur=7.2 slow="0.5 4.2" crop="1120:560:40:640" stills="0.95 1.3 2.4 3.85 5.5" ;;
  tooltip) dur=6.4 slow="0.4 4.6" crop="1920:360:0:60" stills="0.66 1.5 3.0 3.98 4.6 5.8" ;;
  tabs) dur=7.0 slow="0.6 4.0" crop="1920:460:0:680" stills="0.6 1.2 1.5 1.75 2.0 3.3 6.0" ;;
  *) echo "unknown part $part" >&2; exit 2 ;;
esac
read -r s0 s1 <<<"$slow"
enc() { nice -n 10 ffmpeg -loglevel error -y "$@"; }
for th in $themes; do
  n=$(case $part in dialog) echo 4 ;; *) echo 3 ;; esac)
  for o in ${opts:-$(seq 1 "$n")}; do
    scene=$th-$part-$o
    f=$WORK/$scene
    rm -rf "$f"; mkdir -p "$f"
    nice -n 10 "$BIN" --scene "$scene" --script "scripts/$part.json" --out "$f" --fps 240 --duration "$dur" \
      --size 960x600 --scale 2 --pointer >/dev/null 2>>"$OUT/err.log"
    pat=$f/frame_%04d.png
    enc -framerate 240 -i "$pat" -vf "fps=60,crop=$crop,format=yuv420p" -c:v libx264 -crf 18 -preset slow \
      -movflags +faststart "$OUT/$scene.mp4"
    a=$(awk "BEGIN{print int($s0*240)}"); b=$(awk "BEGIN{print int($s1*240)}")
    enc -framerate 60 -i "$pat" -vf "trim=start_frame=$a:end_frame=$b,setpts=PTS-STARTPTS,crop=$crop,format=yuv420p" \
      -c:v libx264 -crf 18 -preset slow -movflags +faststart "$OUT/$scene-4x-slow.mp4"
    for at in $stills; do
      i=$(awk "BEGIN{printf \"%04d\", int($at*240)}")
      cp "$f/frame_$i.png" "$OUT/$scene-at-$at.png"
    done
    rm -rf "$f"
  done
done
