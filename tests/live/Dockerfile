FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends xvfb openbox x11-utils xdotool foot sway dbus-daemon fonts-dejavu-core jq ffmpeg && rm -rf /var/lib/apt/lists/*
USER ubuntu
WORKDIR /tmp
ENV XDG_RUNTIME_DIR=/tmp/agent-snip-runtime
