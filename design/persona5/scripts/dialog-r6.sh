#!/usr/bin/env bash
# Round 6 of the Phantom Thieves dialog (src/foundation/titled.rs), headless, in the app's faces.
# On the Linux worker through tests/render.rs, whose P5_JOBS sources this file and calls these.
#
#   P5_JOBS='. "$SRC/scripts/dialog-r6.sh"; still 3 3 P5_SEED=4'
export P5_FACES=bundled P5_FONT_DIR="$SRC/fonts"
lo() { nice -n 19 ionice -c3 "$@"; }

# still NAME STEP [VAR=...]...: the whole window with step 1-3 (or 0: round 5's A), 1.6 s in.
still() {
  local name=$1 step=$2; shift 2
  local opt=$((24 + step)) size=960x600
  [ "$step" = 0 ] && opt=21
  local v; for v in "$@"; do case $v in P5_WIN=*) size=${v#P5_WIN=} ;; esac; done
  env "$@" "$BIN" --snap "$OUT/$name.png" --scene "phantom-thieves-dialog-$opt" --size "$size" --scale 2 --at 1.6 \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}

enc() { lo ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -vf format=yuv420p -c:v libx264 -crf 18 -preset slow -threads 4 -movflags +faststart "$OUT/$2.mp4"; }

# frames DIR STEP FPS START DURATION [VAR=...]...
frames() {
  local dir=$1 step=$2 fps=$3 start=$4 dur=$5; shift 5
  mkdir -p "$dir"
  env "$@" "$BIN" --scene "phantom-thieves-dialog-$((24 + step))" --size 960x600 --scale 2 --out "$dir" --fps "$fps" --start "$start" --duration "$dur" \
    >/dev/null 2>>err.log || { cat err.log; return 1; }
}