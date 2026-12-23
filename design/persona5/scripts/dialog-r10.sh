#!/usr/bin/env bash
# Round 10 of the Phantom Thieves dialog: the ×'s place on 3b (P5_X), and closing by Rune's own exit
# (P5_CLOSE=rune) beside the approved clip. On top of dialog-r8.sh.
#
#   P5_JOBS='. "$SRC/scripts/dialog-r10.sh"; places; closings'
. "$SRC/scripts/dialog-r8.sh"

PLACES=(${P5_PLACES:-corner rim bar slab})

places() {
  local keep=$OUT p s t small; mkdir -p raw
  for p in "${PLACES[@]}"; do
    export P5_X=$p; [ $p = today ] && unset P5_X
    OUT=$PWD/raw
    small=()
    for t in remove clash long; do
      for s in 4 6 1; do still "$p-$t-$s" 10 P5_KIND=$t P5_SEED=$s; done
    done
    for t in clash long move; do still "$p-small-$t" 10 P5_KIND=$t P5_WIN=640x320 P5_SEED=5; done
    OUT=$keep
    cp raw/$p-clash-4.png "$OUT/x-$p.png"
    lo magick montage raw/$p-{remove,long,clash}-{4,6,1}.png -tile 3x -resize 900 -geometry +8+8 -background white "$OUT/x-$p-shapes.png"
    lo magick montage raw/$p-small-{clash,long,move}.png -tile 3x -resize 900 -geometry +8+8 -background white "$OUT/x-$p-small.png"
  done
  unset P5_X
}

# film DIR FPS START DURATION [VAR=...]...: 3b, Cancel pressed at 1.8 and 3.8 (dialog-pop.json).
film() {
  local dir=$1 fps=$2 start=$3 dur=$4; shift 4
  mkdir -p "$dir"
  env "$@" "$BIN" --scene phantom-thieves-dialog-34 --script "$SRC/scripts/dialog-pop.json" --pointer --size 960x600 --scale 2 \
    --out "$dir" --fps "$fps" --start "$start" --duration "$dur" >/dev/null 2>>err.log || { cat err.log; return 1; }
}

closings() {
  local w i
  for w in rune clip; do
    film n$w 60 0.3 4.2 P5_CLOSE=$w; film s$w 240 1.8 0.4 P5_CLOSE=$w
  done
  LABELS=("A: Rune's own exit" "B: the approved clip")
  pair nrune nclip closing "${LABELS[@]}"
  pair srune sclip closing-4x-slow "${LABELS[@]}"
  # The strip: every 60th of a second from the release at 1.9.
  local cells=()
  for w in rune clip; do
    for i in 24 28 32 36 40 44 48 52 56; do
      lo magick "s$w/$(printf 'frame_%04d.png' $i)" -crop 1500x860+210+180 +repage -resize 460 -font DejaVu-Sans-Bold -pointsize 22 -fill white -undercolor black \
        -gravity northwest -annotate +8+8 " $([ $w = rune ] && echo A || echo B)  $(((i - 24) * 1000 / 240)) ms " "strip-$w-$i.png"
      cells+=("strip-$w-$i.png")
    done
  done
  lo magick montage "${cells[@]}" -tile 9x -geometry +4+4 -background white "$OUT/closing-strip.png"
}

pair() {
  local i=0 l
  for l in "$4" "$5"; do
    lo magick -size 1500x70 xc:'#f4f2ec' -font DejaVu-Sans-Bold -pointsize 38 -fill '#0b0b0b' -gravity west -annotate +20+0 "$l" "label-$i.png"
    i=$((i+1))
  done
  lo ffmpeg -loglevel error -y -threads 4 -framerate 60 -i "$1/frame_%04d.png" -framerate 60 -i "$2/frame_%04d.png" -i label-0.png -i label-1.png \
    -filter_complex "[0:v]crop=1500:860:210:180[a];[1:v]crop=1500:860:210:180[b];[2:v][a]vstack[a2];[3:v][b]vstack,pad=iw+20:ih:20:0:white[b2];[a2][b2]hstack,scale=2100:-2:flags=lanczos,format=yuv420p" \
    -c:v libx264 -crf 18 -preset slow -threads 4 -movflags +faststart "$OUT/$3.mp4"
}