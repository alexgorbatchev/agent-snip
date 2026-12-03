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
target/release/agent-snip screen capture --window "$(cat "$dir/id")" --json -o "$dir/window.png"
test -s "$dir/window.png"
