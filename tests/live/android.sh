#!/bin/sh
# Record a disposable emulator. Its Settings app is opened and scrolled.
set -eu
serial=$1
bin=target/release/agent-snip
dir=$(mktemp -d)
recorder=''
cleanup() {
  if [ -n "$recorder" ]; then kill "$recorder" 2>/dev/null || true; fi
  rm -rf "$dir"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
on_device() { adb -s "$serial" shell "$@" </dev/null; }
clean() {
  test -z "$(on_device 'pidof screenrecord; ls /data/local/tmp | grep agent-snip')"
}
case "$(on_device getprop ro.kernel.qemu; on_device getprop ro.boot.qemu)" in
  *1*) ;;
  *) echo "$serial is not an emulator" >&2; exit 1 ;;
esac
on_device am start -a android.settings.SETTINGS >/dev/null
sleep 2
size=$("$bin" screen capture --adb "$serial" --json -o "$dir/still.png" | jq -c '[.width, .height]')
(sleep 2; on_device input swipe 500 1500 500 500 300) &
"$bin" screen record --adb "$serial" --duration 3 --json -o "$dir/screen.mp4" |
  jq -e --argjson size "$size" '[.width, .height] == $size and .frames == 180 and .fps == 60'
wait
clean
"$bin" screen record --adb "$serial" --duration 1 --fps 30 --box 11,101,301,201 --json -o "$dir/box.mp4" |
  jq -e '.width == 302 and .height == 202 and .frames == 30'
# Cancelled at any point of the start, the device is clean again.
for delay in 0.3 0.6 0.8 1 1.3; do
  "$bin" screen record --adb "$serial" --duration 60 -o "$dir/none.mp4" &
  recorder=$!
  sleep "$delay"
  kill -INT "$recorder"
  wait "$recorder" || true
  recorder=''
  sleep 3
  clean
done
"$bin" screen record --adb "$serial" --duration 60 -o "$dir/none.mp4" &
recorder=$!
sleep 5
test -n "$(on_device pidof screenrecord)"
kill -TERM "$recorder"
code=0; wait "$recorder" || code=$?
recorder=''
test "$code" -eq 2
test ! -e "$dir/none.mp4"
sleep 1
clean
