#!/bin/sh
set -eu
bin=/usr/local/bin/agent-snip
export AGENT=1
mkdir -m 700 -p "$XDG_RUNTIME_DIR"
wait_window() {
  for _ in $(seq 1 100); do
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
if [ "$1" = wayland ]; then
  swaymsg output '*' scale 1.5 | jq -e '.[0].success'
  "$bin" screen capture --region 1,1,24,16 | jq -e '.width == 36 and .height == 24 and .scale == 1.5'
  swaymsg output '*' transform 90 | jq -e '.[0].success'
  "$bin" screen capture --screen 0 | jq -e '.width == 720 and .height == 1280 and .scale == 1.5'
fi
