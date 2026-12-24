#!/bin/sh
set -eu
dir=$(mktemp -d)
bin=target/release/agent-snip
pid=''
cleanup() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  # Keep the pictures when a directory for them is given.
  if [ -n "${LIVE_OUTPUT:-}" ]; then mkdir -p "$LIVE_OUTPUT"; cp "$dir"/*.mp4 "$dir"/*.png "$LIVE_OUTPUT" || true; fi
  rm -rf "$dir"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
swiftc tests/live/window.swift -o "$dir/fixture"
swiftc tests/live/frames.swift -o "$dir/frames"
"$dir/fixture" "$dir/id" &
pid=$!
for _ in $(seq 1 100); do [ -s "$dir/id" ] && break; sleep .1; done
test -s "$dir/id"
id=$(cat "$dir/id")
# The window server lists the window as on screen a moment after the fixture
# writes its number.
for _ in $(seq 1 100); do
  "$bin" window list --json | grep -q "\"id\":$id[,}]" && break
  sleep .1
done
shot=$("$bin" screen capture --window "$id" --json -o "$dir/window.png")
# The fixture window is 320 points wide; the capture is that at the display's scale.
scale=$(echo "$shot" | sed -n 's/.*"scale":\([0-9.]*\).*/\1/p')
width=$(awk "BEGIN { print int(320 * $scale) }")
echo "$shot" | grep -q "\"width\":$width[,}]"

# A window recording runs at the full size and rate and leaves out the window on top.
video=$("$bin" screen record --window "$id" --duration 2 --json -o "$dir/window.mp4")
echo "$video"
echo "$video" | grep -q "\"width\":$width[,}]"
echo "$video" | grep -q '"frames":120[,}]'
echo "$video" | grep -q '"fps":60.0[,}]'
counted=$("$dir/frames" "$dir/window.mp4" "$scale")
echo "$counted"
echo "$counted" | grep -q '^frames=120 .* backward=0$'
# Hosted runners compose fewer than 60 pictures a second.
distinct=$(echo "$counted" | sed -n 's/.*distinct=\([0-9]*\).*/\1/p')
test "$distinct" -ge "${LIVE_MIN_DISTINCT:-110}"

# A box keeps its pixels; odd sizes grow by one.
video=$("$bin" screen record --window "$id" --duration 0.5 --fps 30 --box 11,13,101,51 --json -o "$dir/box.mp4")
echo "$video"
echo "$video" | grep -q '"box":\[11,13,101,51\]'
echo "$video" | grep -q '"width":102[,}]'
echo "$video" | grep -q '"height":52[,}]'
echo "$video" | grep -q '"frames":15[,}]'
"$bin" screen record --region 64,64,40,30 --duration 0.5 --json -o "$dir/region.mp4" |
  grep -q "\"width\":$(awk "BEGIN { print int(40 * $scale) }")[,}]"
if "$bin" screen record --window "$id" --duration 1 --box 0,0,99999,10 -o "$dir/bad.mp4" 2>"$dir/error"; then exit 1; fi
grep -q 'is outside the' "$dir/error"

# An interrupted recording ends at once and leaves nothing.
mkdir "$dir/interrupted"
"$bin" screen record --window "$id" --duration 60 -o "$dir/interrupted/video.mp4" 2>"$dir/error" &
recorder=$!
sleep 2
kill -TERM "$recorder"
code=0; wait "$recorder" || code=$?
test "$code" -eq 2
grep -q 'interrupted' "$dir/error"
test -z "$(ls -A "$dir/interrupted")"

# So does one whose window closes.
"$bin" screen record --window "$id" --duration 20 -o "$dir/interrupted/video.mp4" 2>"$dir/error" &
recorder=$!
sleep 2
kill "$pid"; wait "$pid" 2>/dev/null || true; pid=''
code=0; wait "$recorder" || code=$?
cat "$dir/error"
test "$code" -eq 2
test -z "$(ls -A "$dir/interrupted")"
