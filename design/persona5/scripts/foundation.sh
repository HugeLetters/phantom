#!/usr/bin/env bash
# Renders the foundation parts' scenes (src/foundation.rs) headless: for each option of a part,
# its walk (scripts/<part>.json) at 60 fps as a clip at normal speed, with stills pulled from its
# frames, and its main interaction again at 240 fps, as a 60 fps clip 4× slow. Run on Linux with the stand-in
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
  dialog) dur=7.6 slow="0.3 5.9" crop="1920:1200:0:0" stills="0.6 1.3 2.2 3.8 4.55 5.0" ;;
  menu) dur=9.6 slow="3.4 6.6" crop="1240:820:440:200" stills="0.6 1.2 2.1 4.5 5.2 8.2" ;;
  popover) dur=7.2 slow="3.4 5.6" crop="1120:560:40:640" stills="0.95 1.3 2.4 3.85 5.5" ;;
  tooltip) dur=6.4 slow="2.8 5.9" crop="1920:360:0:60" stills="0.65 1.5 3.0 4.0 4.6 5.8" ;;
  tabs) dur=7.0 slow="0.7 3.8" crop="1920:460:0:680" stills="0.6 1.2 1.5 1.75 2.0 3.3 6.0" ;;
  *) echo "unknown part $part" >&2; exit 2 ;;
esac
read -r s0 s1 <<<"$slow"
# The laptop is shared: lowest CPU and I/O priority, ffmpeg on 4 threads, and one job at a time
# (never run several of these in parallel).
enc() { nice -n 19 ionice -c3 ffmpeg -loglevel error -y -threads 4 -filter_threads 4 "${@:1:$#-1}" -threads 4 "${@: -1}"; }
for th in $themes; do
  n=$(case $part:$th in dialog:jose-shop) echo 8 ;; dialog:*) echo 11 ;; *) echo 3 ;; esac)
  for o in ${opts:-$(seq 1 "$n")}; do
    scene=$th-$part-$o
    f=$WORK/$scene
    rm -rf "$f" "$f-slow"; mkdir -p "$f" "$f-slow"
    run() { nice -n 19 ionice -c3 "$BIN" --scene "$scene" --script "scripts/$part.json" --size 960x600 --scale 2 --pointer "$@" >/dev/null 2>>"$OUT/err.log"; }
    run --out "$f" --fps 60 --duration "$dur"
    run --out "$f-slow" --fps 240 --start "$s0" --duration "$(awk "BEGIN{print $s1-$s0}")"
    enc -framerate 60 -i "$f/frame_%04d.png" -vf "crop=$crop,format=yuv420p" -c:v libx264 -crf 18 -preset slow \
      -movflags +faststart "$OUT/$scene.mp4"
    enc -framerate 60 -i "$f-slow/frame_%04d.png" -vf "crop=$crop,format=yuv420p" \
      -c:v libx264 -crf 18 -preset slow -movflags +faststart "$OUT/$scene-4x-slow.mp4"
    for at in $stills; do
      i=$(awk "BEGIN{printf \"%04d\", int($at*60+0.5)}")
      cp "$f/frame_$i.png" "$OUT/$scene-at-$at.png"
    done
    rm -rf "$f" "$f-slow"
  done
done
