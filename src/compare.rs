use super::*;
use blazediff_shared::Image;
use blazediff_shared::yiq::{MAX_YIQ_DELTA, color_delta};

pub struct DiffLayout {
    pub stack: bool,
    pub pixels_only: bool,
    pub match_moves: bool,
}

pub fn diff(
    before: &Path,
    after: &Path,
    out: &Path,
    layout: DiffLayout,
    dir: Option<&Path>,
    threshold: f32,
    limit: Option<u32>,
) -> Result<(Value, bool)> {
    ensure!(
        (0.0..=1.0).contains(&threshold),
        "threshold must be between 0 and 1"
    );
    let a = read(before)?;
    let b = read(after)?;
    let (w, h) = a.dimensions();
    ensure!(b.dimensions() == (w, h), "image dimensions must match");
    let convert = |img: &RgbaImage| Image {
        width: w,
        height: h,
        data: img.as_raw().clone(),
    };
    let (left, right) = (convert(&a), convert(&b));
    let mut mask = Image::new(w, h);
    let mut opt = blazediff_interpret::mask_options(&blazediff::DiffOptions {
        threshold: threshold.into(),
        ..Default::default()
    });
    // The interpreter treats non-grayscale mask pixels as changed.
    opt.render.aa_color = [0; 3];
    let result = blazediff::diff(&left, &right, Some(&mut mask), &opt)?;
    let mut analysis = blazediff_interpret::interpret(
        &left,
        &right,
        blazediff_interpret::ChangeSource::Diff {
            result: &result,
            output: &mask,
        },
    )?;
    let raw_count = analysis.diff_count;
    let movements = if layout.match_moves && raw_count > 0 {
        moves::remove_matches(
            &a,
            &b,
            mask.data.as_chunks_mut::<4>().0,
            &analysis.regions,
            threshold,
        )
    } else {
        Vec::new()
    };
    if !movements.is_empty() {
        let count = mask
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&signal| moves::is_changed(signal))
            .count() as u32;
        let residual = blazediff::DiffResult::Compared {
            count,
            percentage: 100.0 * f64::from(count) / (f64::from(w) * f64::from(h)),
            identical: count == 0,
            window: None,
        };
        analysis = blazediff_interpret::interpret(
            &left,
            &right,
            blazediff_interpret::ChangeSource::Diff {
                result: &residual,
                output: &mask,
            },
        )?;
        if count == 0 {
            analysis.summary = "All detected pixel changes are explained by movement".into();
        }
    }
    let mut viz = b.clone();
    for (index, (pixel, signal)) in viz
        .pixels_mut()
        .zip(mask.data.as_chunks::<4>().0)
        .enumerate()
    {
        let changed = moves::is_changed(*signal);
        let gray = match (layout.pixels_only, changed) {
            (true, false) => 0,
            (true, true) => {
                let delta = color_delta(
                    u32::from_le_bytes(a.as_raw().as_chunks::<4>().0[index]),
                    u32::from_le_bytes(pixel.0),
                    index,
                );
                let magnitude = (delta.abs() / MAX_YIQ_DELTA).sqrt().min(1.0);
                155 + (magnitude * 100.0).round() as u8
            }
            (false, false) => {
                let mean = (u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])) / 3;
                mean as u8 / 2 + 120
            }
            (false, true) => continue,
        };
        *pixel = image::Rgba([gray, gray, gray, 255]);
    }
    let outlines = analysis
        .regions
        .iter()
        .map(|r| (r.bbox, [187, 48, 73, 255]))
        .chain(
            movements
                .iter()
                .map(|movement| (movement.to, [52, 196, 235, 255])),
        );
    for (b, color) in outlines.filter(|_| !layout.pixels_only) {
        let color = image::Rgba(color);
        for inset in 0..2.min(b.height) {
            for x in b.x..b.x + b.width {
                viz.put_pixel(x, b.y + inset, color);
                viz.put_pixel(x, b.y + b.height - 1 - inset, color);
            }
        }
        for inset in 0..2.min(b.width) {
            for y in b.y..b.y + b.height {
                viz.put_pixel(b.x + inset, y, color);
                viz.put_pixel(b.x + b.width - 1 - inset, y, color);
            }
        }
    }
    let panel = w.max(64);
    let (cw, ch) = if layout.stack {
        (panel, (h + 28) * 3)
    } else {
        (panel * 3, h + 28)
    };
    sized(cw, ch)?;
    let mut composite = RgbaImage::from_pixel(cw, ch, image::Rgba([31, 38, 52, 255]));
    for (n, (title, img)) in [("Before", &a), ("After", &b), ("Diff", &viz)]
        .into_iter()
        .enumerate()
    {
        let (x, y) = if layout.stack {
            (0, n as u32 * (h + 28))
        } else {
            (n as u32 * panel, 0)
        };
        paint::label(
            &mut composite,
            x as i32 + 6,
            y as i32 + 4,
            title,
            [255; 3],
            18.,
        );
        imageops::replace(&mut composite, img, x.into(), (y + 28).into())
    }
    let mut v = save(&composite, out)?;
    v["analysis"] = serde_json::to_value(&analysis)?;
    if layout.match_moves {
        v["moves"] = serde_json::to_value(&movements)?;
        v["rawDiffCount"] = raw_count.into();
    }
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir)?;
        let mut pairs = vec![];
        let mut regions = analysis.regions.iter().collect::<Vec<_>>();
        regions.sort_by_key(|r| std::cmp::Reverse(r.pixel_count));
        for (n, r) in regions.into_iter().take(10).enumerate() {
            let mut pair = json!({});
            for (name, img) in [("before", &a), ("after", &b)] {
                let b = r.bbox;
                let x = b.x.saturating_sub(96);
                let y = b.y.saturating_sub(12);
                let right = (b.x + b.width + 96).min(w);
                let bottom = (b.y + b.height + 12).min(h);
                let crop = imageops::crop_imm(img, x, y, right - x, bottom - y).to_image();
                pair["box"] = json!([x, y, right - x, bottom - y]);
                pair[name] = save(&crop, &dir.join(format!("region-{}-{name}.png", n + 1)))?;
            }
            pairs.push(pair)
        }
        v["crops"] = json!(pairs)
    }
    Ok((v, limit.is_some_and(|n| raw_count > n)))
}
