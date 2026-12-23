#!/usr/bin/env bash
# Round 8 of the Phantom Thieves dialog: what edges round 7's A. On top of dialog-r6.sh, whose
# step 4 is A bare; options 1-4 here are its steps 6-9 (scenes 30-33).
#
#   P5_JOBS='. "$SRC/scripts/dialog-r8.sh"; stills'
. "$SRC/scripts/dialog-r6.sh"
export P5_DESTR=4 P5_SEED=4
NAMES=("Today's A" "1: black shadows" "2: the buttons' frame" "3: the game's uneven rim" "4: red copy")

# sheet NAME COLUMNS WIDTH PICTURE LABEL...: labelled pictures in a grid, each WIDTH wide.
sheet() {
  local name=$1 cols=$2 width=$3 i=0 all=(); shift 3
  while [ $# -gt 0 ]; do
    lo magick "$1" -resize "$width" \( -size "${width}x54" xc:'#f4f2ec' -font DejaVu-Sans-Bold -pointsize 28 -fill '#0b0b0b' -gravity west -annotate +16+0 "$2" \) \
      +swap -append "cell-$i.png"
    all+=("cell-$i.png"); i=$((i+1)); shift 2
  done
  lo magick montage "${all[@]}" -tile "${cols}x" -geometry +8+8 -gravity north -background white "$OUT/$name.png"
}

stills() {
  local o s keep=$OUT; mkdir -p raw
  OUT=$PWD/raw
  for o in 0 1 2 3 4; do
    local step=$((o + 5)); [ $o = 0 ] && step=4
    still "o$o" $step
    [ $o = 0 ] && continue
    for s in 5 7 9 12; do still "s$o-$s" $step P5_SEED=$s; done
    still "short$o" $step P5_KIND=remove P5_SEED=7
    still "long$o" $step P5_KIND=long P5_SEED=9
    still "small$o" $step P5_WIN=640x320
    still "tall$o" $step P5_KIND=move P5_WIN=640x320 P5_SEED=5
  done
  OUT=$keep
  cp raw/o0.png "$OUT/today.png"
  local side=() short=() long=() small=()
  for o in 0 1 2 3 4; do
    lo magick raw/o$o.png -crop 1500x800+210+200 +repage crop$o.png
    side+=(crop$o.png "${NAMES[$o]}")
    [ $o = 0 ] && continue
    cp raw/o$o.png "$OUT/$o.png"
    local four=()
    for s in 5 7 9 12; do lo magick raw/s$o-$s.png -crop 1500x800+210+200 +repage four$s.png; four+=(four$s.png "${NAMES[$o]}"); done
    sheet "$o-shapes" 2 1100 "${four[@]}"
    for s in short long; do lo magick raw/$s$o.png -crop 1500x800+210+200 +repage $s$o.png; done
    short+=(short$o.png "${NAMES[$o]}"); long+=(long$o.png "${NAMES[$o]}")
    small+=(raw/small$o.png "${NAMES[$o]}" raw/tall$o.png "${NAMES[$o]}, tall dialog")
  done
  sheet all 2 1100 "${side[@]}"
  sheet short 2 1100 "${short[@]}"
  sheet long 2 1100 "${long[@]}"
  sheet 640x320 2 1100 "${small[@]}"
}

# clips OPTION: three openings at normal speed, and the first one 4x slow. It opens at 0.5, 1.8
# and 3.1 and closes 0.95 later.
clips() {
  frames n$1 $(($1 + 5)) 60 0.3 4.1 P5_CYCLE=1; enc n$1 "$1"
  frames s$1 $(($1 + 5)) 240 0.4 1.35 P5_CYCLE=1; enc s$1 "$1-4x-slow"
  rm -rf n$1 s$1
}
