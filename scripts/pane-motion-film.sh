#!/usr/bin/env bash
# SKETCH: films the details pane coming and going, for one PANE_MOTION in one look.
#   scripts/pane-motion-film.sh MODE LOOK OUT.mp4 [FPS] [SCRIPT] [SIZE] [SECONDS] [SCALE]
set -euo pipefail
cd "$(dirname "$0")/.."
mode=$1 look=$2 out=$3 fps=${4:-60} script=${5:-scripts/pane-motion.json} size=${6:-960x600} secs=${7:-5.8} scale=${8:-2}
scene=pane-motion; [[ $look == phantom ]] && scene=pane-motion-phantom
export PHANTOM_DATA_DIR=$(mktemp -d) PHANTOM_DOWNLOAD_DIR=$(mktemp -d) PANE_MOTION=$mode
mkdir -p "$(dirname "$out")"
target/debug/phantom-gui --scene $scene --script "$script" --size "$size" --scale "$scale" --theme dark --pointer \
  --fps "$fps" --duration "$secs" --video "${out%.mp4}.raw.mp4" --crf 12 ${EXTRA:-} >/dev/null
# Drawn at FPS, shown at 60.
ffmpeg -loglevel error -y -r 60 -i "${out%.mp4}.raw.mp4" -vf format=yuv420p -c:v libx264 -crf 17 -preset medium -r 60 -movflags +faststart "$out"
rm "${out%.mp4}.raw.mp4"