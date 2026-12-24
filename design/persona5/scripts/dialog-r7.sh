#!/usr/bin/env bash
# Round 7 of the Phantom Thieves dialog: round 6's helpers (dialog-r6.sh), whose steps 4 and 5 are
# round 7's A and B.
#
#   P5_JOBS='. "$SRC/scripts/dialog-r7.sh"; still A 4 P5_SEED=4'
. "$SRC/scripts/dialog-r6.sh"
export P5_DESTR=4

# slow DIR STEP [VAR=...]...: three openings, each with its closing, at 240 fps as one run of frames.
slow() {
  local dir=$1 step=$2 i=1 a p; shift 2
  mkdir -p "$dir"
  # Opened at 0.5, 1.8 and 3.1; closed 0.95 later.
  for a in 0.47,0.36 1.43,0.18 1.77,0.36 2.73,0.18 3.07,0.36 4.03,0.18; do
    rm -rf part
    frames part "$step" 240 "${a%,*}" "${a#*,}" P5_CYCLE=1 "$@"
    for p in part/frame_*.png; do mv "$p" "$(printf '%s/frame_%04d.png' "$dir" $i)"; i=$((i+1)); done
  done
}

# pair LEFT RIGHT NAME LEFT-LABEL RIGHT-LABEL: two frame folders side by side.
pair() {
  local i=0 l
  for l in "$4" "$5"; do
    magick -size 1500x70 xc:'#f4f2ec' -font DejaVu-Sans-Bold -pointsize 38 -fill '#0b0b0b' -gravity west -annotate +20+0 "$l" "label-$i.png"
    i=$((i+1))
  done
  lo ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -framerate 60 -i "$2/frame_%04d.png" -i label-0.png -i label-1.png \
    -filter_complex "[0:v]crop=1500:860:210:180[a];[1:v]crop=1500:860:210:180[b];[2:v][a]vstack[a2];[3:v][b]vstack,pad=iw+20:ih:20:0:white[b2];[a2][b2]hstack,scale=2100:-2:flags=lanczos,format=yuv420p" \
    -c:v libx264 -crf 18 -preset slow -threads 4 -movflags +faststart "$OUT/$3.mp4"
}
