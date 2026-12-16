#!/bin/bash
# DEMO: renders the deep-folder stills, prints each PNG as one base64 line "PNG name data".
BIN=${BIN:-${CARGO_TARGET_DIR:-target}/debug/phantom-gui}
D=$(mktemp -d)
echo '[{"t":0.5,"type":"wheel","key":"folders-body","dy":-1400},{"t":0.6,"type":"wheel","key":"folders-body","dy":-1400},{"t":0.7,"type":"wheel","key":"folders-body","dy":-1400},{"t":0.8,"type":"wheel","key":"folders-body","dy":-1400},{"t":0.9,"type":"wheel","key":"folders-body","dy":-1400},{"t":1,"type":"wheel","key":"folders-body","dy":-1400},{"t":1.1,"type":"wheel","key":"folders-body","dy":-1400},{"t":1.2000000000000002,"type":"wheel","key":"folders-body","dy":-1400}]' > $D/mid.json
echo '[{"t":0.6,"type":"key","name":"Down"},{"t":0.9,"type":"key","name":"Up"}]' > $D/seen.json
echo '[{"t":0.6,"type":"key","name":"Down"},{"t":0.9,"type":"key","name":"Up"},{"t":1.2,"type":"click","key":"folders-new"}]' > $D/newseen.json
shot(){ # name scene theme size script [env]
  local name=$1 scene=$2 th=$3 size=$4 script=$5 tree=$6
  rm -rf $D/f; mkdir -p $D/f
  local args=(--scene $scene --size $size --scale 2 --theme $th)
  if [ -n "$script" ]; then args+=(--script $D/$script.json --out $D/f --start 1.6 --frames 1); else args+=(--snap $D/f/x.png --at 0.5); fi
  if [ -n "$tree" ]; then export PHANTOM_DEMO_TREE=1; else unset PHANTOM_DEMO_TREE; fi
  PHANTOM_DATA_DIR=$(mktemp -d) PHANTOM_DOWNLOAD_DIR=$(mktemp -d) $BIN "${args[@]}" >$D/log 2>&1 || { echo FAIL $name; tail -3 $D/log; return; }
  echo "PNG $name-$th-$size $(base64 -w0 $(ls $D/f/*.png | head -1))"
}
for th in dark light; do for size in 960x600 640x320; do
  shot a-opened folders-deep $th $size ""
  shot b-middle folders-deep $th $size mid
  shot d2-new-seen folders-deep-chosen $th $size newseen
  shot c-chosen-asopened folders-deep-chosen $th $size ""
  shot c-chosen-seen folders-deep-chosen $th $size seen
  shot d-new-asopened folders-deep-new $th $size ""
  shot v-a-opened folders-deep $th $size "" 1
  shot v-c-chosen folders-deep-chosen $th $size "" 1
  shot v-d-new folders-deep-chosen $th $size newseen 1
done; done
