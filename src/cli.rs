use clap::{ArgAction, Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about, disable_help_subcommand = true)]
pub struct Cli {
    /// Emit machine-readable JSON
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Subject,
}
#[derive(Subcommand)]
pub enum Subject {
    /// Find visible windows
    Window {
        #[command(subcommand)]
        command: Window,
    },
    /// Capture or record the desktop or an Android device
    Screen {
        #[command(subcommand)]
        command: Screen,
    },
    /// Inspect or transform PNG files
    Image {
        #[command(subcommand)]
        command: Image,
    },
}
#[derive(Subcommand)]
pub enum Window {
    /// List window IDs, owners, titles and frames
    List,
}
#[derive(Subcommand)]
pub enum Screen {
    /// Capture the main display or a specific target
    Capture(Capture),
    /// Record the main display or a specific target to an MP4 video
    Record(Record),
}
#[derive(Args)]
pub struct Target {
    /// Owner name of the visible window
    #[arg(long, group = "target")]
    pub app: Option<String>,
    /// Visible window ID from window list
    #[arg(long, group = "target")]
    pub window: Option<u32>,
    /// Zero-based display index
    #[arg(long, group = "target")]
    pub screen: Option<usize>,
    /// Region in display coordinates (x,y,width,height)
    #[arg(long, group = "target", value_name = "X,Y,W,H")]
    pub region: Option<String>,
    /// Connected Android device via adb (optional device serial)
    #[arg(
        long,
        group = "target",
        value_name = "SERIAL",
        num_args = 0..=1,
        default_missing_value = ""
    )]
    pub adb: Option<String>,
}
#[derive(Args)]
pub struct Capture {
    #[command(flatten)]
    pub target: Target,
    /// Fit to one pixel per point and a 1568 px edge
    #[arg(long)]
    pub small: bool,
    /// Include the pointer cursor in the capture
    #[arg(long)]
    pub cursor: bool,
    /// Output image format (inferred from .jpg/.jpeg output path, default png)
    #[arg(long, value_parser = ["png", "jpeg"])]
    pub format: Option<String>,
    /// JPEG compression quality from 1 to 100
    #[arg(long, default_value_t = 85, value_parser = clap::value_parser!(u8).range(1..=100))]
    pub quality: u8,
    /// Destination image path or - for raw binary stdout
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}
#[derive(Args)]
pub struct Record {
    #[command(flatten)]
    pub target: Target,
    /// Seconds to record, from 0.1 to 180
    #[arg(long, value_name = "SECONDS", value_parser = seconds)]
    pub duration: f64,
    /// Constant frame rate of the video, from 1 to 60
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..=60))]
    pub fps: u32,
    /// Record only this part of the target, in its source pixels x,y,width,height
    #[arg(long = "box", value_name = "X,Y,W,H")]
    pub area: Option<String>,
    /// Include the pointer cursor in the recording
    #[arg(long)]
    pub cursor: bool,
    /// Destination .mp4 path
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}
fn seconds(s: &str) -> Result<f64, String> {
    s.parse()
        .ok()
        .filter(|n| (0.1..=180.).contains(n))
        .ok_or_else(|| "expected seconds from 0.1 to 180".into())
}
#[derive(Args)]
pub struct FileArgs {
    pub input: PathBuf,
    /// Destination PNG
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}
#[derive(Subcommand)]
pub enum Image {
    /// Downsample a screenshot or save overlapping viewport tiles
    Fit {
        #[command(flatten)]
        file: FileArgs,
        /// Maximum fitted edge (width for tall images)
        #[arg(long, default_value = "1568")]
        max_edge: u32,
        /// Source pixels per logical point
        #[arg(long, visible_alias = "dpi-scale", default_value = "1")]
        scale: f64,
        /// Tile height in fitted pixels
        #[arg(long)]
        tile_height: Option<u32>,
        /// Shared rows between adjacent tiles
        #[arg(long, requires = "tile_height", default_value = "0")]
        overlap: u32,
    },
    /// Overlay labeled pixel coordinates
    Grid {
        #[command(flatten)]
        file: FileArgs,
        /// Grid line spacing in pixels
        #[arg(long, default_value = "100")]
        step: u32,
    },
    /// Crop and optionally magnify an image region
    Crop {
        #[command(flatten)]
        file: FileArgs,
        /// Source pixel rectangle x,y,width,height
        #[arg(long = "box")]
        area: String,
        /// Integer magnification factor
        #[arg(long, default_value = "1")]
        zoom: u32,
        /// Keep pixel edges sharp (default)
        #[arg(long, conflicts_with = "filter")]
        nearest: bool,
        /// Resampling filter when magnifying
        #[arg(long,value_parser=["nearest","triangle","lanczos3"])]
        filter: Option<String>,
    },
    /// Compare two screenshots and classify changed regions
    Diff {
        before: PathBuf,
        after: PathBuf,
        /// Destination PNG
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Stack the comparison panels vertically
        #[arg(long)]
        stack: bool,
        /// Show only changed pixels in the Diff panel
        #[arg(long)]
        pixels_only: bool,
        /// Match nearby moved regions and show remaining pixel changes
        #[arg(long)]
        match_moves: bool,
        /// Write paired crops of the ten largest regions
        #[arg(long)]
        crops_dir: Option<PathBuf>,
        /// Color difference tolerance from 0 to 1
        #[arg(long, default_value = "0.1")]
        threshold: f32,
        /// Exit 1 when more pixels differ
        #[arg(long)]
        max_failed_pixels: Option<u32>,
    },
    /// Sample an image or calculate contrast between two colors
    Probe {
        input: Option<PathBuf>,
        /// Pixel position x,y
        #[arg(long, group = "measurement")]
        at: Option<String>,
        /// Source pixel rectangle x,y,width,height
        #[arg(long = "box", group = "measurement")]
        area: Option<String>,
        /// Two #RRGGBB colors, as two arguments or joined by a comma
        #[arg(long, num_args = 1..=2, value_delimiter = ',', group = "measurement")]
        contrast: Vec<String>,
        /// Read a JSON batch probe specification from a path or stdin (-)
        #[arg(long, group = "measurement")]
        spec: Option<String>,
        /// Maximum palette colors reported for box probes
        #[arg(long, default_value = "8")]
        colors: u32,
    },
    /// Draw marks in argument order or load a JSON specification
    Mark {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        marks: Marks,
    },
    /// Report PNG dimensions, file size, color type, and logical size
    Info {
        /// One or more PNG files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Source pixels per logical point
        #[arg(long, visible_alias = "dpi-scale", default_value = "1")]
        scale: f64,
    },
}
#[derive(Args)]
pub struct Marks {
    /// Outline a rectangle x,y,width,height
    #[arg(long="box",action=ArgAction::Append)]
    pub rect: Vec<String>,
    /// Outline an ellipse x,y,width,height
    #[arg(long)]
    pub circle: Vec<String>,
    /// Draw an arrow x1,y1,x2,y2
    #[arg(long)]
    pub arrow: Vec<String>,
    /// Place a numbered step at x,y
    #[arg(long)]
    pub step: Vec<String>,
    /// Place a fully visible label x,y,text
    #[arg(long, allow_hyphen_values = true)]
    pub text: Vec<String>,
    /// Pixelate x,y,width,height
    #[arg(long)]
    pub blur: Vec<String>,
    /// Set subsequent mark color
    #[arg(long)]
    pub color: Vec<String>,
    /// Read an ordered JSON array from a path or stdin (-)
    #[arg(long)]
    pub spec: Vec<String>,
}
