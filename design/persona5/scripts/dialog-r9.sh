#!/usr/bin/env bash
# Round 9 of the Phantom Thieves dialog: round 8's option 3, the game's uneven rim, with its black
# band (3a, scene 32) and without it (3b, scene 34). Same seeds, so the same shapes and rims.
# On top of dialog-r8.sh. Leaves whole windows and clips; the sheets are cut from them afterwards.
#
#   P5_JOBS='. "$SRC/scripts/dialog-r9.sh"; shots; films'
. "$SRC/scripts/dialog-r8.sh"

shots() {
  local v step s
  for v in a b; do
    step=8; [ $v = b ] && step=10
    still "3$v" $step
    for s in 5 7 9 12; do still "3$v-s$s" $step P5_SEED=$s; done
    for s in 4 5 7; do still "3$v-move$s" $step P5_KIND=move P5_SEED=$s; done
    still "3$v-small" $step P5_WIN=640x320
    still "3$v-tall" $step P5_KIND=move P5_WIN=640x320 P5_SEED=5
  done
}

# sheets: the whole windows, and 3a beside 3b over what's behind the rim.
sheets() {
  local keep=$OUT; mkdir -p raw
  OUT=$PWD/raw shots
  local v p all=() hard=() shapes=() small=()
  local -A label=([a]="3a: with the black band" [b]="3b: off-white rim only")
  for v in a b; do cp raw/3$v.png "$OUT/3$v.png"; all+=("raw/3$v.png" "${label[$v]}"); done
  sheet side 2 1100 "${all[@]}"
  # name, picture, crop (in the still's pixels: 2 per point)
  for p in "red 3 960x440+800+180 over the red selected row" \
    "light 3:-move4 960x440+900+40 over the off-white list header" \
    "black 3 960x440+960+640 over the black list"; do
    read -r name pic crop words <<<"$p"
    for v in a b; do
      local file=3$v; [[ $pic == *:* ]] && file=3$v${pic#*:}
      lo magick raw/$file.png -crop "$crop" +repage $name$v.png
      hard+=($name$v.png "${label[$v]}, $words")
    done
  done
  sheet hard 2 960 "${hard[@]}"
  for p in 5 7 9 12; do
    for v in a b; do lo magick raw/3$v-s$p.png -crop 1500x800+210+200 +repage s$v$p.png; shapes+=(s$v$p.png "${label[$v]}"); done
  done
  sheet shapes 2 1100 "${shapes[@]}"
  for p in small tall; do
    for v in a b; do small+=(raw/3$v-$p.png "${label[$v]}"); done
  done
  sheet 640x320 2 1100 "${small[@]}"
}

films() {
  local v step
  for v in a b; do
    step=8; [ $v = b ] && step=10
    frames n$v $step 60 0.3 4.1 P5_CYCLE=1; enc n$v "3$v"
    frames s$v $step 240 0.4 1.35 P5_CYCLE=1; enc s$v "3$v-4x-slow"
    rm -rf n$v s$v
  done
}
