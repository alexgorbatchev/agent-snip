#!/bin/sh
set -eu
bin=/usr/local/bin/agent-snip
export AGENT=1
mkdir -m 700 -p "$XDG_RUNTIME_DIR"
wait_window() {
  for _ in $(seq 1 300); do
    id=$("$bin" window list 2>/dev/null | jq -r '.[] | select(.title=="SnipFixture") | .id' | head -1)
    [ -z "$id" ] || return 0
    sleep .1
  done
  return 1
}
case "$1" in
x11)
  export DISPLAY=:39
  Xvfb "$DISPLAY" -screen 0 640x480x24 >/tmp/server.log 2>&1 &
  for _ in $(seq 1 50); do xdpyinfo >/dev/null 2>&1 && break; sleep .1; done
  openbox >/tmp/wm.log 2>&1 &
  xmessage -title SnipFixture 'Capture fixture' >/tmp/app.log 2>&1 &
  app=Xmessage
  ;;
wayland)
  export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
  sway --unsupported-gpu -c /dev/null >/tmp/server.log 2>&1 &
  for _ in $(seq 1 100); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep .1; done
  export WAYLAND_DISPLAY=wayland-1
  SWAYSOCK=$(find "$XDG_RUNTIME_DIR" -name 'sway-ipc*.sock' | head -1); export SWAYSOCK
  foot -T SnipFixture sh -c 'echo "Capture fixture"; sleep 120' >/tmp/app.log 2>&1 &
  app=foot
  ;;
esac
wait_window || { cat /tmp/server.log /tmp/app.log; exit 1; }
"$bin" screen capture --screen 0 | jq -e '.width > 32'
"$bin" screen capture --region 1,1,24,16 | jq -e '.width == 24 and .height == 16'
"$bin" screen capture --window "$id" | jq -e '.width > 20'
"$bin" screen capture --app "$app" --small | jq -e '.scale > 0'
"$bin" screen capture --screen 0 -o /tmp/live.jpg | jq -e '.format == "jpeg" and .width > 32'
test "$(od -An -tx1 -N3 /tmp/live.jpg | tr -d ' \n')" = "ffd8ff"
"$bin" screen capture --screen 0 -o - >/tmp/stdout.png
test "$(od -An -tx1 -N8 /tmp/stdout.png | tr -d ' \n')" = "89504e470d0a1a0a"
"$bin" image info /tmp/stdout.png | jq -e '.width > 32'
"$bin" screen capture --screen 0 --format jpeg --quality 75 -o - >/tmp/stdout.jpg
test "$(od -An -tx1 -N3 /tmp/stdout.jpg | tr -d ' \n')" = "ffd8ff"
if "$bin" screen capture --screen 0 -o - --json >/dev/null 2>/tmp/json_err.txt; then
  exit 1
fi
grep -q -- '--json' /tmp/json_err.txt
# Recordings have the still's size, a constant rate and only the box asked for.
"$bin" screen capture --window "$id" -o /tmp/window.png >/dev/null
size=$("$bin" image info /tmp/window.png | jq -c '[0, 0, .width, .height]')
"$bin" screen record --window "$id" --duration 1 --fps 20 -o /tmp/window.mp4 |
  jq -e --argjson size "$size" '.box == $size and .frames == 20 and .fps == 20 and .duration == 1 and .scale == 1'
"$bin" screen record --app "$app" --duration 0.5 --fps 10 --box 3,5,41,21 -o /tmp/box.mp4 |
  jq -e '.width == 42 and .height == 22 and .padding == [1, 1] and .frames == 5'
"$bin" screen record --region 1,1,24,16 --duration 0.5 --fps 10 -o /tmp/region.mp4 | jq -e '.width == 24 and .height == 16'
"$bin" screen record --screen 0 --duration 0.5 --fps 10 -o /tmp/screen.mp4 | jq -e '.width > 32 and .missed_frames != null'
# The first frame of a box holds the same pixels as the still, within the encoder's loss.
"$bin" image crop /tmp/window.png --box 3,5,41,21 -o /tmp/box-still.png >/dev/null
ffmpeg -v error -y -i /tmp/box.mp4 -frames:v 1 -vf crop=41:21:0:0:exact=1,format=rgb24 /tmp/box-frame.png
"$bin" image diff /tmp/box-still.png /tmp/box-frame.png --threshold 0.2 --max-failed-pixels 20 -o /tmp/box-diff.png >/dev/null
if "$bin" screen record --window "$id" --duration 1 --box 0,0,9999,9 -o /tmp/bad.mp4 2>/tmp/box_err.txt; then exit 1; fi
grep -q 'is outside the' /tmp/box_err.txt
mkdir /tmp/interrupted
"$bin" screen record --screen 0 --duration 60 -o /tmp/interrupted/video.mp4 2>/tmp/interrupt_err.txt &
recorder=$!
sleep 2
kill -INT "$recorder" 2>/dev/null
kill -TERM "$recorder" 2>/dev/null || true
code=0; wait "$recorder" || code=$?
test "$code" -eq 2
test -z "$(ls -A /tmp/interrupted)"
if pgrep ffmpeg; then exit 1; fi
if [ "$1" = x11 ]; then
  # A window on top stays out of a window recording and shows in a region recording.
  "$bin" window list >/tmp/windows.json
  region=$(jq -r --argjson id "$id" '.[] | select(.id == $id) | .frame | "\(.[0]),\(.[1]),\(.[2]),\(.[3])"' /tmp/windows.json)
  at=$(echo "$region" | awk -F, '{ print "300x200+" $1 "+" $2 }')
  xmessage -title SnipCover -bg red -geometry "$at" cover >/dev/null 2>&1 &
  cover=$!
  for _ in $(seq 1 100); do "$bin" window list | grep -q SnipCover && break; sleep .1; done
  sleep 1
  red() {
    ffmpeg -v error -y -i "$1" -vf select=eq'(n\,4)' -frames:v 1 /tmp/red.png
    "$bin" image probe /tmp/red.png --box "$2" | jq '[.palette[] | select(.rgb[0] > 200 and .rgb[1] < 60 and .rgb[2] < 60) | .share] | add // 0'
  }
  box=$(jq -r --argjson id "$id" '.[] | select(.id == $id) | .frame | "0,0,\(.[2]),\(.[3])"' /tmp/windows.json)
  "$bin" screen record --region "$region" --duration 0.5 --fps 10 -o /tmp/covered.mp4 >/dev/null
  red /tmp/covered.mp4 "$box" | jq -e '. > 0.3'
  "$bin" screen record --window "$id" --cursor --duration 0.5 --fps 10 -o /tmp/alone.mp4 >/dev/null
  red /tmp/alone.mp4 "$box" | jq -e '. == 0'
  kill "$cover"
  # A window that shrinks keeps the frame size; one that closes ends the recording.
  "$bin" screen record --window "$id" --duration 2 --fps 10 -o /tmp/resized.mp4 >/tmp/resized.json &
  recorder=$!
  sleep 1
  xdotool windowsize "$id" 60 30
  wait "$recorder"
  jq -e --argjson size "$size" '.box == $size and .frames == 20' /tmp/resized.json
  # A window partly off the screen is recorded whole.
  xdotool windowmove "$id" -20 -10
  "$bin" screen record --window "$id" --duration 0.5 --fps 10 -o /tmp/edge.mp4 | jq -e '.frames == 5'
  xdotool windowmove "$id" 10 10
  xmessage -title SnipGone gone >/dev/null 2>&1 &
  gone=$!
  for _ in $(seq 1 100); do
    other=$("$bin" window list | jq -r '.[] | select(.title=="SnipGone") | .id')
    [ -z "$other" ] || break
    sleep .1
  done
  "$bin" screen record --window "$other" --duration 20 -o /tmp/interrupted/video.mp4 2>/tmp/gone_err.txt &
  recorder=$!
  sleep 2
  kill "$gone"
  code=0; wait "$recorder" || code=$?
  test "$code" -eq 2
  grep -q 'closed or hidden' /tmp/gone_err.txt
  test -z "$(ls -A /tmp/interrupted)"

  xdotool mousemove 500 380
  "$bin" screen capture --region 480,360,40,40 -o /tmp/no_cursor.png | jq -e '.width == 40 and .height == 40'
  "$bin" image probe /tmp/no_cursor.png --box 0,0,40,40 | jq -e '.ink_box == null'
  "$bin" screen capture --region 480,360,40,40 --cursor -o /tmp/with_cursor.png | jq -e '.width == 40 and .height == 40'
  "$bin" image probe /tmp/with_cursor.png --box 0,0,40,40 | jq -e '.ink_box != null'
  "$bin" screen capture --screen 0 -o /tmp/full_no_cursor.png >/dev/null
  "$bin" screen capture --screen 0 --cursor -o /tmp/full_with_cursor.png >/dev/null
  "$bin" image diff /tmp/full_no_cursor.png /tmp/full_with_cursor.png -o /tmp/cursor_diff.png | jq -e '.analysis.diffCount > 0'
  "$bin" screen capture --window "$id" --cursor -o /tmp/win_cursor.png | jq -e '.width > 20'
  "$bin" screen capture --screen 0 --cursor --small -o /tmp/small_cursor.png | jq -e '.scale > 0'
fi
if [ "$1" = wayland ]; then
  if "$bin" screen capture --screen 0 --cursor >/dev/null 2>/tmp/wl_cursor_err.txt; then
    exit 1
  fi
  grep -q -- '--cursor' /tmp/wl_cursor_err.txt
  if "$bin" screen record --screen 0 --cursor --duration 1 2>/tmp/wl_cursor_err.txt; then exit 1; fi
  grep -q -- '--cursor' /tmp/wl_cursor_err.txt
  swaymsg output '*' scale 1.5 | jq -e '.[0].success'
  "$bin" screen capture --region 1,1,24,16 | jq -e '.width == 36 and .height == 24 and .scale == 1.5'
  "$bin" screen record --region 1,1,24,16 --box 2,2,20,10 --duration 0.5 --fps 10 -o /tmp/scaled.mp4 | jq -e '.width == 20 and .height == 10 and .scale == 1.5'
  swaymsg output '*' transform 90 | jq -e '.[0].success'
  "$bin" screen capture --screen 0 | jq -e '.width == 720 and .height == 1280 and .scale == 1.5'
fi
