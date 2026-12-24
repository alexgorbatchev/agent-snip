---
name: agent-snip
description: Capture or record visible windows, screens and Android devices, fit and annotate PNGs, and measure visual differences from the terminal.
author: alexgorbatchev
metadata:
  created_on: 2026-12-03 10:00
  status: current
  last_modified: 2026-12-23 17:20
---

Use `AGENT=1` for JSON results and command-tree help; `--json` (bool, default false) on any command
does the same for results. Exit 2 means an error. Image commands are headless.

## Capture

Start with `agent-snip window list`, then capture a visible window with
`agent-snip screen capture --window ID`. Capture regions are display points; image coordinates are
source pixels from the top left. Use the reported sizes and scale factors to map measurements back.

`agent-snip screen capture` targets: `--app` string (owner name of a visible window),
`--window` uint32 (ID from window list), `--screen` uint (zero-based display), `--region` string
(`x,y,width,height` in display points), or `--adb` string (connected Android device or emulator,
optional serial; needs `adb` on `PATH`, excludes desktop targets). `--small` bool, default false,
fits to one pixel per point and a 1568 px edge. `--cursor` bool, default false, composites the
visible pointer cursor on Linux X11 and macOS (exits 2 on Wayland and `--adb`). `--format` string
(`png|jpeg`) sets the output format (inferred from `.jpg`/`.jpeg` output paths, default `png`);
`--quality` uint8, default 85 (1–100), sets JPEG compression quality. `-o`, `--output` path sets
the destination file, or `-` to stream raw binary image bytes to stdout (incompatible with `--json`;
`AGENT=1` keeps stdout strictly binary). If an Android capture is interrupted,
the error reports the diagnostic or exit status and omits partial PNG data.

On macOS, window listing and capture exit 2 without prompting when the caller lacks Screen Recording
permission. Grant it in System Settings > Privacy & Security > Screen & System Audio Recording, then
restart the calling app.

## Record

`agent-snip screen record --duration SECONDS` records motion to a silent H.264 MP4 with a constant
frame rate, then exits. It takes the targets of `screen capture`: `--app` string, `--window` uint32,
`--screen` uint, `--region` string or `--adb` string; the default is the main display.

- `--duration` float64, required, 0.1 to 180 seconds.
- `--fps` uint32, default 60, from 1 to 60.
- `--box` string `x,y,width,height` records only that part of the target, in source pixels from its top
  left. These are the coordinates of a full-size `screen capture` of the same target, so take a still,
  read the box with `image grid`, then record. A box outside the target exits 2 before recording.
- `--cursor` bool, default false, includes the pointer on X11 and macOS (exits 2 on Wayland and `--adb`).
- `-o`, `--output` path must end in `.mp4`; the default is a new file in `agent-snip/` in the system
  temporary directory. An existing file is replaced only by a complete recording.

The command blocks while it records, so start it in the background, trigger the motion after about a
second (two for `--adb`), and wait for it to exit. Allow extra time for encoding.

Results: `path`, `width`, `height`, `bytes`, `duration`, `fps`, `frames`, `format`, `codec`, `scale`
(pixels per point), `box` (recorded source pixels), `padding` (`[right, bottom]`; an odd size gains
one repeated pixel, because H.264 needs even sizes) and `missed_frames` (slots that repeat the previous
frame because a busy Linux machine was late; `null` on macOS and Android, which don't report it). If it
is high, lower `--fps` or record a smaller `--box`.

Exit 2 also covers interruption (SIGINT, SIGTERM, SIGHUP), a window that closes on macOS or X11, and a recording that
cannot finish in time; none leaves a video, helper process or device file.

- Linux desktops and `--adb` need `ffmpeg` with `libx264` on `PATH`. The Mac's own screen does not.
- Window recordings leave out overlapping windows on macOS and X11 (Composite extension required).
  macOS can include child windows. On Wayland (wlroots only) they show the visible contents of the
  window's starting rectangle, overlaps included, even after the window closes; keep it on top and still.
- The frame size is fixed at the start. Keep the window's size and the device's rotation unchanged.
- `--adb` records the whole device screen, notifications included; protected content is black.

To crop a video that already exists, use `ffmpeg -i in.mp4 -vf crop=W:H:X:Y out.mp4`.

## Image commands

All take `-o`, `--output` path for the destination PNG where they write one.

- `agent-snip image info <INPUTS>...` reports PNG dimensions, byte size, color type and logical point
  size at `--scale` float64, default 1. One file returns an object, several an array.
- `agent-snip image fit <INPUT>` makes a smaller copy or viewport tiles:
  `--max-edge` uint32, default 1568 (width for tall images); `--scale` float64, default 1; `--tile-height` uint32 in fitted pixels;
  `--overlap` uint32, default 0, shared rows between tiles.
- `agent-snip image grid <INPUT>` draws coordinates every `--step` uint32 pixels, default 100; labels
  add space on the bottom and right.
- `agent-snip image crop --box <AREA> <INPUT>` crops at full resolution: `--box` string
  `x,y,width,height`; `--zoom` uint32, default 1; `--nearest` bool, default false, keeps pixel edges
  sharp (the default behavior); `--filter` string `nearest|triangle|lanczos3` when magnifying.
- `agent-snip image probe [INPUT]` samples `--at` string `x,y`, measures `--box` string
  `x,y,width,height`, computes `--contrast` string from two `#RRGGBB` colors given as two arguments or joined by a comma, or runs a batch `--spec`
  string (path or `-` for stdin). `--colors` uint32, default 8, caps the box palette.
- `agent-snip image diff <BEFORE> <AFTER>` compares two PNGs: `--stack` bool, default false, stacks
  panels vertically; `--pixels-only` bool, default false; `--match-moves` bool, default false;
  `--crops-dir` path writes paired crops of the ten largest regions;
  `--threshold` float32, default 0.1, is the color tolerance from 0 to 1; `--max-failed-pixels` uint32 makes larger diffs exit 1.
- `agent-snip image mark <INPUT>` annotates with string options taking the spec table's values:
  `--box` string, `--circle` string, `--arrow` string, `--step` string, `--text` string,
  `--blur` string, `--color` string, and `--spec` string (path or `-`). Output defaults to
  `<stem>.marked.png` beside the input.

### Probe results

Spans are half-open. A box measurement reports `background` and `foreground` (the two most frequent
RGB colors) with their contrast, `ink_box` (`[x, y, w, h]`), `ink_center` (`[cx, cy]`, `null` for
solid background) and a `palette` of up to `--colors` opaque colors by frequency, each with `hex`,
`rgb`, `pixels`, `share` and `contrast` against `background`. Use opaque screenshots for display
contrast.

A probe spec is an object with a non-empty `probes` array and optional `compare` array. Each probe
has a unique `name` and exactly one of `at` (`[x, y]` or `"x,y"`) or `box` (`[x, y, width, height]`
or `"x,y,width,height"`, optionally with its own positive `colors`). Each compare entry names probes
`a` and `b` (optional `name`) and returns `dx_center`, `dy_center`, `dx_left`, `dx_right`, `dy_top`,
`dy_bottom`, `horizontal_gap` and `vertical_gap` (negative when overlapping; `null` if either box is
solid background). Output is `{"probes": {"<name>": ...}, "compare": [...]}`. Malformed specs,
duplicate names, unknown targets or out-of-bounds coordinates exit 2.

```json
{"probes":[{"name":"icon","box":[16,20,24,24]},{"name":"title","box":[48,22,160,20]}],"compare":[{"name":"row","a":"icon","b":"title"}]}
```

### Diff results

Exit 1 means the pixel budget was exceeded. Inputs of different sizes are top-left aligned on a
`max(width) × max(height)` canvas; padded-only strips are hatched, counted against the budget, and
reported in `analysis.paddedPixels` and `analysis.paddedRegions`, with `before_size`, `after_size`
and `canvas_size` in JSON. Results list changed regions, classifications and pixel counts;
antialiasing pixels are excluded. The third panel shows changed pixels with 2-pixel region outlines;
`--pixels-only` shows grayscale change intensity on black without outlines.

`--match-moves` matches nearby shifted content on a shared flat background and reports `moves` with
source and destination boxes and offsets (cyan outlines; remaining changes red). Analysis and crops
describe the remaining changes, but `rawDiffCount` and the budget still count moved pixels.

### Annotation spec

Supply an array of objects with string `tool` and `value`. Operations run in order at the position of
`--spec` among the flags; color and step numbering carry across flags and specs.

| Tool | Value | Effect |
| --- | --- | --- |
| `box` or `rect` | `x,y,width,height` | Outline a rectangle. |
| `circle` | `x,y,width,height` | Inscribe an ellipse in the rectangle. |
| `arrow` | `x1,y1,x2,y2` | Arrowhead at the second point. |
| `step` | `x,y` | Numbered marker centered here, starting at 1. |
| `text` | `x,y,label` | Label from its top-left anchor; everything after the second comma is text. |
| `blur` | `x,y,width,height` | Pixelate in blocks up to 12×12; shapes may remain recognizable. |
| `color` | `red`, `green`, `blue`, `yellow`, `black`, `white`, or `#RRGGBB` | Color for later marks; starts red. |

Coordinates are nonnegative integer source pixels; points must be inside the image and rectangles
must fit entirely. A clipped text label exits 2 without writing and suggests the nearest fitting
x,y (or the minimum image size if none fits).

```json
[{"tool":"color","value":"blue"},{"tool":"arrow","value":"10,30,48,30"},{"tool":"text","value":"60,20,Save, then exit"}]
```

## Generated commands

`agent-snip skill` prints the Skills CLI install command and skill URL;
`agent-snip skill install <dir>` fetches this skill with Git into `<dir>/agent-snip`.
`agent-snip help` prints command help, `agent-snip completion <shell>` prints a completion script,
`-h`, `--help` bool prints help and `-V`, `--version` bool (default false) prints the version.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/agent-snip> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
