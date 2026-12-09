---
name: agent-snip
description: Capture visible windows and screens, fit and annotate PNGs, and measure visual differences from the terminal.
author: alexgorbatchev
metadata:
  created_on: 2026-12-03 10:00
  status: current
  last_modified: 2026-12-08 19:35
---

Use `AGENT=1` for JSON results and command-tree help. Start with `agent-snip window list`, then pass the visible window ID to `agent-snip screen capture --window ID`. To capture a connected Android device or emulator directly, use `agent-snip screen capture --adb` or `--adb SERIAL` (mutually exclusive with desktop targets; requires `adb` on `PATH` and works with `--small` and `-o`). Capture regions are display points. Image coordinates are source pixels and start at the top left. Use the reported sizes and scale factors when mapping measurements back to the original.

On macOS, window listing and screen capture exit 2 without prompting when the caller lacks Screen Recording permission. Grant access in System Settings > Privacy & Security > Screen & System Audio Recording, then restart the calling app.

Use `agent-snip image info` to read PNG dimensions, byte size, color type, and logical point size at a given `--scale` (default `1`). Single-file calls return a JSON object; multi-file calls return an array. Use `agent-snip image fit` for a smaller copy or viewport tiles, `agent-snip image grid` for coordinates, and `agent-snip image crop` for full-resolution inspection. Grid labels occupy extra space on the bottom and right. Use `agent-snip image probe` to sample a pixel, measure ink spans, calculate contrast, or run a batch `--spec`. Spans are half-open. Box measurements report `background` and `foreground` (the two most frequent RGB colors), their contrast, `ink_box` (`[x, y, w, h]`) and `ink_center` (`[cx, cy]`, or `null` when solid background), and a `palette` array of up to `--colors` (default `8`) distinct opaque RGB colors ordered by frequency, each with `hex`, `rgb`, `pixels`, `share`, and `contrast` against `background`. Use opaque screenshots for display contrast.

Use `agent-snip image diff` to compare two PNGs. When dimensions differ, both inputs are top-left aligned on a shared canvas (`max(width) × max(height)`), the overlap is diffed normally, padded-only strips outside the smaller input are hatched separately in the Diff panel and reported in `analysis.paddedPixels` and `analysis.paddedRegions`, and JSON output includes `before_size`, `after_size`, and `canvas_size`. The result contains changed regions, classifications and pixel counts. The third panel shows changed pixels in color and frames the detected regions with 2-pixel outlines. Use `--pixels-only` to show changes in grayscale levels 155–255 on black (with padded-only space in dark gray), without region outlines. Larger differences are brighter. Pixels detected as antialiasing are excluded from the highlights, regions and pixel count. Exit 1 means the configured pixel budget was exceeded (including padded-only pixels). Exit 2 indicates an error.

Use `--match-moves` to match nearby shifted content on a shared flat background. Clear matches are reported as `moves` with source and destination boxes and offsets. The Diff panel uses cyan outlines for move destinations and red outlines for remaining changes. Analysis and crops describe the remaining changes. `rawDiffCount` and the exit-code pixel budget still count changes at their original coordinates.

## Annotation JSON spec

Use `agent-snip image mark INPUT --spec FILE` or pass `--spec -` to read JSON from stdin. The default result is beside the input as `<stem>.marked.png`.

Supply an array of objects. Each object has exactly two required string fields, `tool` and `value`. Operations run in array order at the position of `--spec` among the command-line flags. Color and step numbering carry across flags and specs. Supply at least one operation overall.

| Tool | Value | Effect |
| --- | --- | --- |
| `box` or `rect` | `x,y,width,height` | Outline a rectangle. |
| `circle` | `x,y,width,height` | Inscribe an ellipse in the rectangle. |
| `arrow` | `x1,y1,x2,y2` | Draw from the first point to an arrowhead at the second. |
| `step` | `x,y` | Center a numbered marker here. The first is 1. |
| `text` | `x,y,label` | Draw a label from its top-left anchor. Everything after the second comma is text. |
| `blur` | `x,y,width,height` | Pixelate the rectangle in blocks up to 12×12 pixels. Shapes may remain recognizable. |
| `color` | `red`, `green`, `blue`, `yellow`, `black`, `white`, or `#RRGGBB` | Set the drawing color for subsequent marks. Starts red. |

Use nonnegative integer coordinates in source pixels, measured from the top left. Points must be inside the image. Rectangles need positive width and height and must fit entirely inside it. If a text label would be clipped, the command exits 2 without writing the output and suggests the nearest fitting x,y. If no position fits, it reports the minimum image dimensions instead. Marks draw at the supplied positions and can overlap.

```json
[{"tool":"color","value":"blue"},{"tool":"arrow","value":"10,30,48,30"},{"tool":"text","value":"60,20,Save, then exit"}]
```

## Probe JSON spec

Use `agent-snip image probe INPUT --spec FILE` or pass `--spec -` to read JSON from stdin.

Supply an object with a non-empty `probes` array and an optional `compare` array:

- Each `probes` entry has a unique non-empty `name` and exactly one of `at` (`[x, y]` or `"x,y"`) or `box` (`[x, y, width, height]` or `"x,y,width,height"`). Box entries may also set positive `colors` to override `--colors`.
- Each `compare` entry names two probes (`a` and `b`) and an optional `name`. It compares their ink boxes (or 1×1 pixel for `at` probes) and returns `dx_center`, `dy_center`, `dx_left`, `dx_right`, `dy_top`, `dy_bottom`, `horizontal_gap`, and `vertical_gap` (negative when overlapping; `null` if either box is solid background).

```json
{"probes":[{"name":"icon","box":[16,20,24,24]},{"name":"title","box":[48,22,160,20]}],"compare":[{"name":"row","a":"icon","b":"title"}]}
```

Output is `{"probes": {"<name>": ...}, "compare": [...]}`. Malformed specs, duplicate names, unknown comparison targets, or out-of-bounds coordinates exit 2.

## Command reference

### `agent-snip window list`

```text
usage: agent-snip window list [OPTIONS]
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -h, --help bool: Print help
```

### `agent-snip screen capture`

```text
usage: agent-snip screen capture [OPTIONS]
flags:
  --app string: Owner name of the visible window
  --json bool: Emit machine-readable JSON (default: "false")
  --window uint32: Visible window ID from window list
  --screen uint: Zero-based display index
  --region string: Region in display coordinates (x,y,width,height)
  --adb string: Capture a connected Android device via adb (optional device serial)
  --small bool: Fit to one pixel per point and a 1568 px edge (default: "false")
  -o, --output path: Destination PNG
  -h, --help bool: Print help
```

### `agent-snip image info`

```text
usage: agent-snip image info [OPTIONS] <INPUTS>...
args:
  - <INPUTS>...: One or more PNG files
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  --scale float64: Source pixels per logical point (default: "1")
  -h, --help bool: Print help
```

### `agent-snip image fit`

```text
usage: agent-snip image fit [OPTIONS] <INPUT>
args:
  - <INPUT>
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -o, --output path: Destination PNG
  --max-edge uint32: Maximum fitted edge (width for tall images) (default: "1568")
  --scale float64: Source pixels per logical point (default: "1")
  --tile-height uint32: Tile height in fitted pixels
  --overlap uint32: Shared rows between adjacent tiles (default: "0")
  -h, --help bool: Print help
```

### `agent-snip image grid`

```text
usage: agent-snip image grid [OPTIONS] <INPUT>
args:
  - <INPUT>
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -o, --output path: Destination PNG
  --step uint32: Grid line spacing in pixels (default: "100")
  -h, --help bool: Print help
```

### `agent-snip image crop`

```text
usage: agent-snip image crop [OPTIONS] --box <AREA> <INPUT>
args:
  - <INPUT>
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -o, --output path: Destination PNG
  --box string: Source pixel rectangle x,y,width,height
  --zoom uint32: Integer magnification factor (default: "1")
  --nearest bool: Keep pixel edges sharp (default) (default: "false")
  --filter string: Resampling filter when magnifying (values: nearest,triangle,lanczos3)
  -h, --help bool: Print help
```

### `agent-snip image probe`

```text
usage: agent-snip image probe [OPTIONS] [INPUT]
args:
  - [INPUT]
flags:
  --at string: Pixel position x,y
  --json bool: Emit machine-readable JSON (default: "false")
  --box string: Source pixel rectangle x,y,width,height
  --contrast string: Two #RRGGBB colors
  --spec string: Read a JSON batch probe specification from a path or stdin (-)
  --colors uint32: Maximum palette colors reported for box probes (default: "8")
  -h, --help bool: Print help
```

### `agent-snip image diff`

```text
usage: agent-snip image diff [OPTIONS] <BEFORE> <AFTER>
args:
  - <BEFORE>
  - <AFTER>
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -o, --output path: Destination PNG
  --stack bool: Stack the comparison panels vertically (default: "false")
  --pixels-only bool: Show only changed pixels in the Diff panel (default: "false")
  --match-moves bool: Match nearby moved regions and show remaining pixel changes (default: "false")
  --crops-dir path: Write paired crops of the ten largest regions
  --threshold float32: Color difference tolerance from 0 to 1 (default: "0.1")
  --max-failed-pixels uint32: Exit 1 when more pixels differ
  -h, --help bool: Print help
```

### `agent-snip image mark`

```text
usage: agent-snip image mark [OPTIONS] <INPUT>
args:
  - <INPUT>
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -o, --output path: Destination PNG
  --box string: Outline a rectangle x,y,width,height
  --circle string: Outline an ellipse x,y,width,height
  --arrow string: Draw an arrow x1,y1,x2,y2
  --step string: Place a numbered step at x,y
  --text string: Place a fully visible label x,y,text
  --blur string: Pixelate x,y,width,height
  --color string: Set subsequent mark color
  --spec string: Read an ordered JSON array from a path or stdin (-)
  -h, --help bool: Print help
```

### `agent-snip skill`

```text
usage: agent-snip skill [OPTIONS] [COMMAND]
subcommands:
  - install <dir>: Install the agent skill in a target directory
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -h, --help bool: Print help
```

### `agent-snip skill install`

```text
usage: agent-snip skill install [OPTIONS] <dir>
args:
  - <dir>: Parent directory for the installed skill
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -h, --help bool: Print help (see more with '--help')
```

### `agent-snip completion`

```text
usage: agent-snip completion [OPTIONS] <shell>
args:
  - <shell>: Shell to generate a completion script for
valid_args:
  - bash
  - elvish
  - fish
  - powershell
  - zsh
flags:
  --json bool: Emit machine-readable JSON (default: "false")
  -h, --help bool: Print help
```

Use -V or --version bool (default false) to print the version.
