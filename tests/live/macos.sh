#!/bin/sh
set -eu
dir=$(mktemp -d)
pid=''
cleanup() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$dir"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
swiftc tests/live/window.swift -o "$dir/fixture"
"$dir/fixture" "$dir/id" &
pid=$!
for _ in $(seq 1 100); do [ -s "$dir/id" ] && break; sleep .1; done
test -s "$dir/id"
id=$(cat "$dir/id")
# The window server lists the window as on screen a moment after the fixture
# writes its number.
for _ in $(seq 1 100); do
  target/release/agent-snip window list --json | grep -q "\"id\":$id[,}]" && break
  sleep .1
done
shot=$(target/release/agent-snip screen capture --window "$id" --json -o "$dir/window.png")
# The fixture window is 320 points wide; the capture is that at the display's scale.
scale=$(echo "$shot" | sed -n 's/.*"scale":\([0-9.]*\).*/\1/p')
width=$(awk "BEGIN { print int(320 * $scale) }")
echo "$shot" | grep -q "\"width\":$width[,}]"
