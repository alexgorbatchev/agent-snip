#!/bin/sh
set -eu
b=/usr/local/bin/agent-snip
im=/fixtures/before.png
$b image info "$im"
$b image fit "$im" --max-edge 128 -o /tmp/fit.png
$b image grid "$im" -o /tmp/grid.png
$b image crop "$im" --box 0,0,10,10 --zoom 3 -o /tmp/crop.png
$b image diff "$im" /fixtures/after.png -o /tmp/diff.png
$b image probe "$im" --at 0,0
$b image mark "$im" --step 10,10 -o /tmp/marked.png
