`agent-snip` lets people and coding agents inspect a desktop or a PNG from the terminal. Record a window in motion, measure contrast, locate a layout change, or mark the exact pixels someone should look at.

# What It Does

- **Capture** a display, window, application, rectangle, or ADB Android device.
- **Record** the same targets, or a box inside them, as a constant frame rate MP4 that ends by itself.
- **Inspect** PNG metadata, pixels, ink bounds, color palettes, and contrast. Draw a coordinate grid or magnify a crop.
- **Compare** two PNGs with a labeled comparison, changed-region classifications, and paired detail crops.
- **Annotate** a screenshot with shapes, arrows, numbered steps, text, and pixelation. Downsample or tile a long capture for a vision model.

# Screenshots

Run these commands from the repository root using the included sample PNGs.

## Annotate a screenshot

```sh
agent-snip image mark tests/fixtures/before.png \
  --box 18,100,403,40 --blur 29,111,105,16 \
  --color blue --text '24,48,Inspect this path' \
  --circle 258,152,169,66 --step 172,185 --arrow 196,185,243,185 \
  -o docs/screenshots/mark.png
```

![A pixelated output path and a numbered arrow pointing to the circled Apply button](docs/screenshots/mark.png)

## Find pixel coordinates

```sh
agent-snip image grid tests/fixtures/before.png --step 50 -o docs/screenshots/grid.png
```

![A labeled 50-pixel grid over the capture settings](docs/screenshots/grid.png)

## Inspect a crop

```sh
agent-snip image crop tests/fixtures/before.png --box 264,157,162,58 --zoom 3 -o docs/screenshots/crop.png
```

![The Apply button enlarged three times with sharp pixel edges](docs/screenshots/crop.png)

## Compare two screenshots

```sh
agent-snip image diff tests/fixtures/before.png tests/fixtures/after.png \
  -o docs/screenshots/diff.png
```

![Before, after, and diff panels with changed regions outlined](docs/screenshots/diff.png)

# How It Works

- Run `agent-snip window list` to find a window, then capture it by ID. Pass an existing PNG directly to an image command when the desktop is unavailable.
- Use `image grid` to read coordinates and `image crop --zoom 4` to inspect individual pixels. Draw on a separate copy with `image mark`.

- Run `agent-snip screen record` with a duration to capture motion. To record one part, take a still first, read the box from it, and pass that as `--box`.

# How it Really Works

- Image operations run locally with embedded lettering. Coordinates start at the top left. Grid rulers extend the bottom and right edges so measurements retain the source origin.
- Captures land in the system temporary directory under `agent-snip/`. Image commands write beside the source unless given another destination. Use `-o` to choose a path.
- Recordings are silent H.264 MP4 files that browsers and ffmpeg read. The target keeps its full pixel size and time runs at the stated rate: a frame that shows no change, or that a busy machine misses, repeats the one before. H.264 needs even dimensions, so an odd width or height gains one repeated pixel at the right or bottom edge.
- The video appears at its path only when it is complete. After a failure, a timeout or Ctrl+C, no video, helper process or device file remains.
- A window recording leaves out windows that overlap it on macOS and X11, though macOS can include child windows such as sheets. On Wayland it records the visible contents of the rectangle the window had at the start, including anything on top. An Android recording shows the whole screen, notifications included, and content an app protects appears black.
- Use `--json` or set `AGENT=1` for structured output. Errors go to stderr. Diff exits 1 when it exceeds a configured pixel budget, and command errors exit 2.
- Pixelation obscures detail. Use an opaque covering before sharing material that requires irreversible removal of sensitive content.

# Installation

Download the archive for your platform from [GitHub Releases](https://github.com/alexgorbatchev/agent-snip/releases/latest). For Apple Silicon:

```sh
curl -fLO https://github.com/alexgorbatchev/agent-snip/releases/download/v1.3.1/agent-snip_1.3.1_darwin_arm64.tar.gz
tar -xzf agent-snip_1.3.1_darwin_arm64.tar.gz agent-snip
install -m 755 agent-snip /usr/local/bin/agent-snip
```

# Setup

- On macOS 14 or later, grant Screen Recording permission to the terminal that launches the command and restart the terminal.
- On Linux, capture from an X11 session with an EWMH window manager or a Wayland session that exposes the wlroots screencopy protocol. On Wayland, named-window discovery requires Sway IPC and window captures contain the visible screen contents in the window's rectangle. GNOME and KDE portal capture is unsupported.
- To record a Linux desktop or an Android device, install [ffmpeg](https://ffmpeg.org/download.html) with the `libx264` encoder. Recording a Mac's own screen needs no extra software. Window recording on X11 needs the Composite extension.
- To capture or record an Android device, install [Android platform-tools](https://developer.android.com/tools/releases/platform-tools) and connect the device with `adb`.

# Quick Start

```sh
agent-snip screen capture --small -o screen.png
agent-snip image grid screen.png
agent-snip image crop screen.png --box 20,20,100,40 --zoom 4
agent-snip image mark screen.png --color blue --box 20,20,100,40 --step 25,25
agent-snip image diff screen.png screen.marked.png --crops-dir details
agent-snip screen record --region 0,0,640,480 --duration 3 -o clip.mp4
agent-snip screen record --region 0,0,640,480 --box 20,20,100,40 --duration 3 --fps 30 -o part.mp4
agent-snip image probe --contrast '#101820' '#ffffff' --json
```

# Options & Flags

Run `agent-snip --help` for the command tree and append `--help` to a command for its flags, types, and defaults. The [agent skill](skills/agent-snip/SKILL.md) covers coordinate units, ordered annotation specs, and machine output.

# License

[MIT](LICENSE). The bundled DejaVu Sans font carries its [own license](assets/FONT-LICENSE).
