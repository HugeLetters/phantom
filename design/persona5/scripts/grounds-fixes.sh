#!/usr/bin/env bash
# The main window with the two agreed differences from round 3's pictures (`P5_FIXES`), before and
# after, at V1. On the Linux worker through tests/render.rs:
#
#   P5_JOBS='. "$SRC/scripts/grounds-fixes.sh"; fixes'
. "$SRC/scripts/grounds-r3.sh"
fixes() {
  export P5_GROUND=V1
  snap before-main main
  snap before-small main 640x320
  P5_FIXES=1 snap main main
  P5_FIXES=1 snap small main 640x320
  P5_FIXES=1 P5_ROWS=28 snap small-app-rows main 640x320
}
