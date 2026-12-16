#!/bin/bash
# DEMO: renders the folder-browser stills, prints each PNG as one base64 line "PNG name data".
BIN=${BIN:-${CARGO_TARGET_DIR:-target}/debug/phantom-gui}
D=$(mktemp -d)
shot(){ local name=$1 scene=$2 th=$3 size=$4
  rm -rf $D/f; mkdir -p $D/f
  PHANTOM_DATA_DIR=$(mktemp -d) PHANTOM_DOWNLOAD_DIR=$(mktemp -d) $BIN --scene $scene --size $size --scale 2 --theme $th --snap $D/f/x.png --at 0.5 >$D/log 2>&1 || { echo FAIL $name; tail -3 $D/log; return; }
  echo "PNG $name-$th-$size $(base64 -w0 $D/f/x.png)"
}
for th in dark light; do for size in 960x600 640x320; do
  shot a-root folders-a $th $size
  shot b-three-in folders-b $th $size
  shot c-deep folders-c $th $size
  shot d-new-folder folders-d $th $size
  shot e-empty folders-e $th $size
done; done
