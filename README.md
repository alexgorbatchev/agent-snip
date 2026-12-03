`agent-snip` lets people and coding agents inspect a desktop or a PNG from the terminal. Measure contrast, locate a layout change, or mark the exact pixels someone should look at.

# What It Does

- **Capture** a display, window, application, or rectangle.
- **Inspect** pixels, ink bounds, and text contrast. Draw a coordinate grid or magnify a crop.
- **Compare** two PNGs with a labeled comparison, changed-region classifications, and paired detail crops.
- **Annotate** a screenshot with shapes, arrows, numbered steps, text, and pixelation. Downsample or tile a long capture for a vision model.

# How It Works

- Run `agent-snip window list` to find a window, then capture it by ID. Pass an existing PNG directly to an image command when the desktop is unavailable.
- Use `image grid` to read coordinates and `image crop --zoom 4` to inspect individual pixels. Draw on a separate copy with `image mark`.

# How it Really Works

- Image operations run locally with embedded lettering. Coordinates start at the top left. Grid rulers extend the bottom and right edges so measurements retain the source origin.
- Captures land in the system temporary directory under `agent-snip/`. Image commands write beside the source unless given another destination. Use `-o` to choose a path.
- Use `--json` or set `AGENT=1` for structured output. Errors go to stderr. Diff exits 1 when it exceeds a configured pixel budget, and command errors exit 2.
- Pixelation obscures detail. Use an opaque covering before sharing material that requires irreversible removal of sensitive content.

# Installation

Download the archive for your platform from [GitHub Releases](https://github.com/alexgorbatchev/agent-snip/releases/latest). For Apple Silicon:

```sh
curl -fLO https://github.com/alexgorbatchev/agent-snip/releases/download/v0.1.0/agent-snip_0.1.0_darwin_arm64.tar.gz
tar -xzf agent-snip_0.1.0_darwin_arm64.tar.gz agent-snip
install -m 755 agent-snip /usr/local/bin/agent-snip
```

# Setup

- On macOS 14 or later, grant Screen Recording permission to the terminal that launches the command and restart the terminal.
- On Linux, capture from an X11 session with an EWMH window manager or a Wayland session that exposes the wlroots screencopy protocol. On Wayland, named-window discovery requires Sway IPC and window captures contain the visible screen contents in the window's rectangle. GNOME and KDE portal capture is unsupported.

# Quick Start

```sh
agent-snip screen capture --small -o screen.png
agent-snip image grid screen.png
agent-snip image crop screen.png --box 20,20,100,40 --zoom 4
agent-snip image mark screen.png --color blue --box 20,20,100,40 --step 25,25
agent-snip image diff screen.png screen.marked.png --crops-dir details
agent-snip image probe --contrast '#101820' '#ffffff' --json
```

# Options & Flags

Run `agent-snip --help` for the command tree and append `--help` to a command for its flags, types, and defaults. The [agent skill](skills/agent-snip/SKILL.md) covers coordinate units, ordered annotation specs, and machine output.

# License

[MIT](LICENSE). The bundled DejaVu Sans font carries its [own license](assets/FONT-LICENSE).
