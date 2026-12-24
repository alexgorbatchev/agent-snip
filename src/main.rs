mod capture;
mod cli;
mod compare;
mod measure;
mod moves;
mod paint;
mod record;
use anyhow::{Context, Result, ensure};
use clap::{CommandFactory, FromArgMatches};
use cli::*;
use cli_command_kit::{HelpOptions, Mode, SkillSource};
use image::{
    ImageDecoder, RgbaImage,
    imageops::{self, FilterType},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn numbers<const N: usize>(s: &str) -> Result<[u32; N]> {
    s.split(',')
        .map(|n| Ok(n.trim().parse()?))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected {N} comma-separated coordinates"))
}
fn fits([x, y, w, h]: [u32; 4], width: u32, height: u32) -> bool {
    w > 0
        && h > 0
        && x.checked_add(w).is_some_and(|r| r <= width)
        && y.checked_add(h).is_some_and(|b| b <= height)
}
fn area(s: &str, img: &RgbaImage) -> Result<[u32; 4]> {
    let area = numbers(s)?;
    ensure!(fits(area, img.width(), img.height()), "box outside image");
    Ok(area)
}
fn sized(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 100_000_000,
        "image exceeds 100 megapixels or has zero size"
    );
    Ok(())
}
fn png_info(p: &Path, scale: f64) -> Result<Value> {
    let bytes = std::fs::metadata(p)
        .with_context(|| format!("cannot read {}", p.display()))?
        .len();
    let reader = image::ImageReader::open(p)
        .with_context(|| format!("cannot open {}", p.display()))?
        .with_guessed_format()?;
    ensure!(
        reader.format() == Some(image::ImageFormat::Png),
        "expected a PNG: {}",
        p.display()
    );
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    sized(width, height)?;
    let color_type = format!("{:?}", decoder.color_type());
    Ok(json!({
        "path": path_text(p),
        "width": width,
        "height": height,
        "bytes": bytes,
        "color_type": color_type,
        "scale": scale,
        "logical_width": f64::from(width) / scale,
        "logical_height": f64::from(height) / scale,
    }))
}
fn format_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}")
    }
}
fn format_info_line(entry: &Value) -> Option<String> {
    let path = entry["path"].as_str()?;
    let color_type = entry["color_type"].as_str()?;
    let w = entry["width"].as_u64()?;
    let h = entry["height"].as_u64()?;
    let bytes = entry["bytes"].as_u64()?;
    let scale = entry["scale"].as_f64()?;
    let lw = entry["logical_width"].as_f64()?;
    let lh = entry["logical_height"].as_f64()?;
    Some(format!(
        "{w} × {h} px ({} × {} pt @{}x)  {color_type}  {bytes} B  {path}",
        format_num(lw),
        format_num(lh),
        format_num(scale),
    ))
}
fn read(p: &Path) -> Result<RgbaImage> {
    let decoder = image::ImageReader::open(p)?.with_guessed_format()?;
    ensure!(
        decoder.format() == Some(image::ImageFormat::Png),
        "expected a PNG"
    );
    let (w, h) = image::image_dimensions(p)?;
    sized(w, h)?;
    Ok(decoder.decode()?.into_rgba8())
}
fn sibling(p: &Path, tag: &str) -> PathBuf {
    let mut name = p.file_stem().unwrap_or_default().to_owned();
    name.push(format!(".{tag}.png"));
    p.with_file_name(name)
}
fn path_text(p: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(sub) = p.strip_prefix(home)
    {
        return Path::new("~").join(sub).display().to_string();
    }
    p.display().to_string()
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CaptureFormat {
    Png,
    Jpeg,
}
impl CaptureFormat {
    fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
        }
    }
    fn extension(self) -> &'static str {
        match self {
            Self::Png => ".png",
            Self::Jpeg => ".jpg",
        }
    }
}
fn temp_output(prefix: &str, suffix: &str) -> Result<tempfile::TempPath> {
    let dir = std::env::temp_dir().join("agent-snip");
    std::fs::create_dir_all(&dir)?;
    Ok(tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile_in(dir)?
        .into_temp_path())
}
fn is_stdout_path(p: &Path) -> bool {
    p == Path::new("-")
}
fn resolve_capture_format(explicit: Option<&str>, output: Option<&Path>) -> CaptureFormat {
    match explicit {
        Some("jpeg") => return CaptureFormat::Jpeg,
        Some("png") => return CaptureFormat::Png,
        _ => {}
    }
    if let Some(ext) = output
        .filter(|p| !is_stdout_path(p))
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        && (ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"))
    {
        return CaptureFormat::Jpeg;
    }
    CaptureFormat::Png
}
fn encode_capture(
    img: &RgbaImage,
    format: CaptureFormat,
    quality: u8,
    mut writer: impl std::io::Write,
) -> Result<()> {
    use image::ImageEncoder;
    match format {
        CaptureFormat::Png => {
            image::codecs::png::PngEncoder::new(&mut writer).write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                image::ExtendedColorType::Rgba8,
            )?;
        }
        CaptureFormat::Jpeg => {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality)
                .encode_image(img)?;
        }
    }
    writer.flush()?;
    Ok(())
}
fn save_capture(img: &RgbaImage, path: &Path, format: CaptureFormat, quality: u8) -> Result<Value> {
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    encode_capture(
        img,
        format,
        quality,
        std::io::BufWriter::new(tmp.as_file_mut()),
    )?;
    tmp.persist(path)?;
    Ok(json!({
        "path": path_text(path),
        "width": img.width(),
        "height": img.height(),
        "format": format.as_str(),
    }))
}
fn save(img: &RgbaImage, path: &Path) -> Result<Value> {
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    img.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
    tmp.persist(path)?;
    Ok(json!({"path":path_text(path),"width":img.width(),"height":img.height()}))
}
fn fit(img: RgbaImage, scale: f64, edge: u32) -> Result<RgbaImage> {
    ensure!(
        scale.is_finite() && scale > 0.0 && edge > 0,
        "scale and max-edge must be positive"
    );
    let (w, h) = img.dimensions();
    let limit = if u64::from(h) > 3 * u64::from(w) {
        w
    } else {
        w.max(h)
    };
    let factor = (1.0 / scale)
        .min(1.0)
        .min(f64::from(edge) / f64::from(limit));
    if factor == 1.0 {
        return Ok(img);
    }
    Ok(imageops::resize(
        &img,
        (f64::from(w) * factor).round().max(1.) as u32,
        (f64::from(h) * factor).round().max(1.) as u32,
        FilterType::Lanczos3,
    ))
}
fn transform(op: Image, m: &clap::ArgMatches) -> Result<(Value, bool)> {
    let v = match op {
        Image::Fit {
            file,
            max_edge,
            scale,
            tile_height,
            overlap,
        } => {
            let source = read(&file.input)?;
            let (w, h) = source.dimensions();
            let img = fit(source, scale, max_edge)?;
            let out = file.output.unwrap_or_else(|| sibling(&file.input, "fit"));
            let mut v = if let Some(n) = tile_height {
                ensure!(n > overlap, "tile height must exceed overlap");
                let mut tiles = vec![];
                let mut y = 0;
                loop {
                    let height = n.min(img.height() - y);
                    let tile = imageops::crop_imm(&img, 0, y, img.width(), height).to_image();
                    let mut t = save(
                        &tile,
                        &sibling(&out, &format!("tile-{:03}", tiles.len() + 1)),
                    )?;
                    t["y"] = json!(y);
                    tiles.push(t);
                    if height == img.height() - y {
                        break;
                    }
                    y += n - overlap;
                }
                json!({"tiles":tiles,"width":img.width(),"height":img.height()})
            } else {
                save(&img, &out)?
            };
            v["original"] = json!([w, h]);
            v["scale"] = json!(f64::from(img.width()) / f64::from(w));
            v["scale_y"] = json!(f64::from(img.height()) / f64::from(h));
            v["estimated_tokens"] =
                json!(u64::from(img.width().div_ceil(28)) * u64::from(img.height().div_ceil(28)));
            v
        }
        Image::Crop {
            file,
            area: region,
            zoom,
            filter,
            ..
        } => {
            let img = read(&file.input)?;
            let [x, y, w, h] = area(&region, &img)?;
            let (ow, oh) = (
                w.checked_mul(zoom).context("zoom overflow")?,
                h.checked_mul(zoom).context("zoom overflow")?,
            );
            sized(ow, oh)?;
            let cropped = imageops::crop_imm(&img, x, y, w, h).to_image();
            let result = if zoom == 1 {
                cropped
            } else {
                imageops::resize(
                    &cropped,
                    ow,
                    oh,
                    match filter.as_deref() {
                        Some("triangle") => FilterType::Triangle,
                        Some("lanczos3") => FilterType::Lanczos3,
                        _ => FilterType::Nearest,
                    },
                )
            };
            let mut v = save(
                &result,
                &file.output.unwrap_or_else(|| sibling(&file.input, "crop")),
            )?;
            v["box"] = json!([x, y, w, h]);
            v["scale"] = json!(zoom);
            v
        }
        Image::Grid { file, step } => {
            let mut img = read(&file.input)?;
            paint::grid(&mut img, step)?;
            save(
                &img,
                &file.output.unwrap_or_else(|| sibling(&file.input, "grid")),
            )?
        }
        Image::Mark { file, .. } => {
            let mut img = read(&file.input)?;
            paint::mark(&mut img, m)?;
            save(
                &img,
                &file
                    .output
                    .unwrap_or_else(|| sibling(&file.input, "marked")),
            )?
        }
        Image::Probe {
            input,
            at,
            area,
            contrast,
            spec,
            colors,
        } => measure::probe(input, at, area, contrast, spec, colors)?,
        Image::Diff {
            before,
            after,
            output,
            stack,
            pixels_only,
            match_moves,
            crops_dir,
            threshold,
            max_failed_pixels,
        } => {
            return compare::diff(
                &before,
                &after,
                &output.unwrap_or_else(|| sibling(&before, "diff")),
                compare::DiffLayout {
                    stack,
                    pixels_only,
                    match_moves,
                },
                crops_dir.as_deref(),
                threshold,
                max_failed_pixels,
            );
        }
        Image::Info { inputs, scale } => {
            ensure!(scale.is_finite() && scale > 0.0, "scale must be positive");
            let mut items = Vec::with_capacity(inputs.len());
            for input in &inputs {
                items.push(png_info(input, scale)?);
            }
            if items.len() == 1 {
                items.pop().unwrap()
            } else {
                Value::Array(items)
            }
        }
    };
    Ok((v, false))
}
fn run() -> Result<bool> {
    let mode = Mode::from_env();
    let options = HelpOptions {
        skill: SkillSource::new("alexgorbatchev/agent-snip", "main").ok(),
        ..Default::default()
    };
    let cmd = cli_command_kit::setup(Cli::command(), mode, &options).map_err(anyhow::Error::msg)?;
    let matches = cmd.clone().get_matches();
    let mut out = std::io::stdout();
    if cli_command_kit::write_completion(&cmd, &matches, &mut out)?
        || cli_command_kit::write_skill(&cmd, &matches, &options, &mut out)
            .map_err(anyhow::Error::msg)?
    {
        return Ok(false);
    }
    let args = Cli::from_arg_matches(&matches)?;
    let (v, failed) = match args.command {
        Subject::Window { .. } => (serde_json::to_value(capture::windows()?)?, false),
        Subject::Screen {
            command: Screen::Capture(c),
        } => {
            let to_stdout = c.output.as_deref().is_some_and(is_stdout_path);
            ensure!(
                !(to_stdout && args.json),
                "--json cannot be used when writing binary image data to stdout (-o -)"
            );
            let format = resolve_capture_format(c.format.as_deref(), c.output.as_deref());
            let (img, scale) = capture::shot(&c)?;
            let w = img.width();
            let img = if c.small { fit(img, scale, 1568)? } else { img };
            if to_stdout {
                encode_capture(&img, format, c.quality, std::io::BufWriter::new(out.lock()))?;
                return Ok(false);
            }
            let path = match c.output {
                Some(p) => p,
                None => temp_output("capture-", format.extension())?.keep()?,
            };
            let mut v = save_capture(&img, &path, format, c.quality)?;
            v["scale"] = json!(scale * f64::from(img.width()) / f64::from(w));
            (v, false)
        }
        Subject::Screen {
            command: Screen::Record(r),
        } => (record::record(r)?, false),
        Subject::Image { command } => transform(
            command,
            matches.subcommand().unwrap().1.subcommand().unwrap().1,
        )?,
    };
    use std::io::Write;
    if args.json || mode == Mode::Agent {
        writeln!(out, "{v}")?
    } else if let Some(line) = format_info_line(&v) {
        writeln!(out, "{line}")?
    } else if let Some(arr) = v.as_array()
        && !arr.is_empty()
        && arr.iter().all(|item| item["color_type"].is_string())
    {
        for item in arr {
            if let Some(line) = format_info_line(item) {
                writeln!(out, "{line}")?;
            }
        }
    } else if let Some(line) = record::summary(&v) {
        writeln!(out, "{line}")?
    } else if let Some(path) = v["path"].as_str() {
        writeln!(out, "{} × {} px  {}", v["width"], v["height"], path)?;
        if let Some(summary) = v["analysis"]["summary"].as_str() {
            writeln!(out, "{summary}")?;
        }
        if let Some(moves) = v["moves"].as_array().filter(|moves| !moves.is_empty()) {
            writeln!(out, "Moved regions: {}", moves.len())?;
        }
    } else {
        writeln!(out, "{}", serde_json::to_string_pretty(&v)?)?
    }
    Ok(failed)
}
fn main() {
    match run() {
        Ok(false) => (),
        Ok(true) => std::process::exit(1),
        Err(e) => {
            eprintln!("agent-snip: {e:#}");
            std::process::exit(2)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skill_documents_interface() {
        let options = HelpOptions {
            skill: SkillSource::new("alexgorbatchev/agent-snip", "main").ok(),
            ..Default::default()
        };
        let cmd = cli_command_kit::setup(Cli::command(), Mode::Agent, &options).unwrap();
        let missing = cli_command_kit::skill_omissions(
            &cmd,
            &options,
            include_str!("../skills/agent-snip/SKILL.md"),
        );
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn capture_format_resolution_and_encoding() {
        assert_eq!(resolve_capture_format(None, None), CaptureFormat::Png);
        assert_eq!(
            resolve_capture_format(None, Some(Path::new("-"))),
            CaptureFormat::Png
        );
        assert_eq!(
            resolve_capture_format(None, Some(Path::new("shot.png"))),
            CaptureFormat::Png
        );
        assert_eq!(
            resolve_capture_format(None, Some(Path::new("shot.jpg"))),
            CaptureFormat::Jpeg
        );
        assert_eq!(
            resolve_capture_format(None, Some(Path::new("shot.JPEG"))),
            CaptureFormat::Jpeg
        );
        assert_eq!(
            resolve_capture_format(Some("png"), Some(Path::new("shot.jpg"))),
            CaptureFormat::Png
        );
        assert_eq!(
            resolve_capture_format(Some("jpeg"), Some(Path::new("-"))),
            CaptureFormat::Jpeg
        );

        let img = RgbaImage::from_fn(64, 48, |x, y| {
            image::Rgba([
                ((x * 7 + y * 3) % 256) as u8,
                ((x * 5 + y * 11) % 256) as u8,
                ((x * 13 + y * 2) % 256) as u8,
                255,
            ])
        });
        let mut png = Vec::new();
        encode_capture(&img, CaptureFormat::Png, 85, &mut png).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded_png = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!(decoded_png, img);

        let mut jpg_low = Vec::new();
        let mut jpg_high = Vec::new();
        encode_capture(&img, CaptureFormat::Jpeg, 20, &mut jpg_low).unwrap();
        encode_capture(&img, CaptureFormat::Jpeg, 95, &mut jpg_high).unwrap();
        assert!(jpg_low.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(jpg_high.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(jpg_low.len() < jpg_high.len());
        let decoded_jpg = image::load_from_memory(&jpg_high).unwrap();
        assert_eq!(decoded_jpg.width(), 64);
        assert_eq!(decoded_jpg.height(), 48);
    }
}
