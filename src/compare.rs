use super::*;
use blazediff_shared::Image;
use blazediff_shared::yiq::{MAX_YIQ_DELTA, color_delta};

pub struct DiffLayout {
    pub stack: bool,
    pub pixels_only: bool,
    pub match_moves: bool,
}

fn pad_canvas(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if img.dimensions() == (w, h) {
        return img.clone();
    }
    let mut canvas = RgbaImage::from_fn(w, h, |x, y| {
        if (x + y) % 12 < 6 {
            image::Rgba([34, 42, 58, 255])
        } else {
            image::Rgba([24, 30, 42, 255])
        }
    });
    imageops::replace(&mut canvas, img, 0, 0);
    canvas
}

fn padded_regions(aw: u32, ah: u32, bw: u32, bh: u32) -> Vec<Value> {
    let ow = aw.min(bw);
    let oh = ah.min(bh);
    let mut regions = Vec::new();
    let mut push_strips = |source: &str, iw: u32, ih: u32| {
        if iw > ow {
            let sw = iw - ow;
            regions.push(json!({
                "source": source,
                "box": [ow, 0, sw, oh],
                "pixelCount": u64::from(sw) * u64::from(oh),
            }));
        }
        if ih > oh {
            let sh = ih - oh;
            regions.push(json!({
                "source": source,
                "box": [0, oh, iw, sh],
                "pixelCount": u64::from(iw) * u64::from(sh),
            }));
        }
    };
    push_strips("before", aw, ah);
    push_strips("after", bw, bh);
    regions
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
    let raw_a = read(before)?;
    let raw_b = read(after)?;
    let (aw, ah) = raw_a.dimensions();
    let (bw, bh) = raw_b.dimensions();
    let (w, h) = (aw.max(bw), ah.max(bh));
    let (ow, oh) = (aw.min(bw), ah.min(bh));
    sized(w, h)?;
    let size_mismatch = (aw, ah) != (bw, bh);
    let overlap_a = if size_mismatch {
        imageops::crop_imm(&raw_a, 0, 0, ow, oh).to_image()
    } else {
        raw_a.clone()
    };
    let overlap_b = if size_mismatch {
        imageops::crop_imm(&raw_b, 0, 0, ow, oh).to_image()
    } else {
        raw_b.clone()
    };
    let convert = |img: &RgbaImage| Image {
        width: ow,
        height: oh,
        data: img.as_raw().clone(),
    };
    let (left, right) = (convert(&overlap_a), convert(&overlap_b));
    let mut mask = Image::new(ow, oh);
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
            &overlap_a,
            &overlap_b,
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
            percentage: 100.0 * f64::from(count) / (f64::from(ow) * f64::from(oh)),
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
    let before_only_pixels = u64::from(aw) * u64::from(ah) - u64::from(ow) * u64::from(oh);
    let after_only_pixels = u64::from(bw) * u64::from(bh) - u64::from(ow) * u64::from(oh);
    let padded_pixels = before_only_pixels + after_only_pixels;
    let pad_regions = padded_regions(aw, ah, bw, bh);
    if size_mismatch {
        analysis.summary = format!(
            "{}\nDimensions differ: before {aw}x{ah}, after {bw}x{bh}, canvas {w}x{h} ({padded_pixels} padded-only pixels outside {ow}x{oh} overlap).",
            analysis.summary.trim_end()
        );
    }

    let mut overlap_viz = overlap_b.clone();
    for (index, (pixel, signal)) in overlap_viz
        .pixels_mut()
        .zip(mask.data.as_chunks::<4>().0)
        .enumerate()
    {
        let changed = moves::is_changed(*signal);
        let gray = match (layout.pixels_only, changed) {
            (true, false) => 0,
            (true, true) => {
                let delta = color_delta(
                    u32::from_le_bytes(overlap_a.as_raw().as_chunks::<4>().0[index]),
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
                overlap_viz.put_pixel(x, b.y + inset, color);
                overlap_viz.put_pixel(x, b.y + b.height - 1 - inset, color);
            }
        }
        for inset in 0..2.min(b.width) {
            for y in b.y..b.y + b.height {
                overlap_viz.put_pixel(b.x + inset, y, color);
                overlap_viz.put_pixel(b.x + b.width - 1 - inset, y, color);
            }
        }
    }

    let viz = if size_mismatch {
        let mut canvas = RgbaImage::from_fn(w, h, |x, y| {
            let in_a = x < aw && y < ah;
            let in_b = x < bw && y < bh;
            let stripe = (x + y) % 12 < 6;
            match (layout.pixels_only, in_a, in_b) {
                (true, true, false) | (true, false, true) => {
                    if stripe {
                        image::Rgba([72, 72, 72, 255])
                    } else {
                        image::Rgba([48, 48, 48, 255])
                    }
                }
                (true, _, _) => image::Rgba([0, 0, 0, 255]),
                (false, true, false) => {
                    if stripe {
                        image::Rgba([76, 44, 54, 255])
                    } else {
                        image::Rgba([54, 34, 42, 255])
                    }
                }
                (false, false, true) => {
                    if stripe {
                        image::Rgba([40, 70, 78, 255])
                    } else {
                        image::Rgba([30, 52, 60, 255])
                    }
                }
                (false, _, _) => image::Rgba([31, 38, 52, 255]),
            }
        });
        imageops::replace(&mut canvas, &overlap_viz, 0, 0);
        canvas
    } else {
        overlap_viz
    };

    let before_panel = pad_canvas(&raw_a, w, h);
    let after_panel = pad_canvas(&raw_b, w, h);
    let panel = w.max(64);
    let (cw, ch) = if layout.stack {
        (panel, (h + 28) * 3)
    } else {
        (panel * 3, h + 28)
    };
    sized(cw, ch)?;
    let mut composite = RgbaImage::from_pixel(cw, ch, image::Rgba([31, 38, 52, 255]));
    for (n, (title, img)) in [
        ("Before", &before_panel),
        ("After", &after_panel),
        ("Diff", &viz),
    ]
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
    v["before_size"] = json!([aw, ah]);
    v["after_size"] = json!([bw, bh]);
    v["canvas_size"] = json!([w, h]);
    let mut analysis_json = serde_json::to_value(&analysis)?;
    analysis_json["paddedPixels"] = json!(padded_pixels);
    analysis_json["beforeOnlyPixels"] = json!(before_only_pixels);
    analysis_json["afterOnlyPixels"] = json!(after_only_pixels);
    analysis_json["paddedRegions"] = json!(pad_regions);
    v["analysis"] = analysis_json;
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
            for (name, img) in [("before", &before_panel), ("after", &after_panel)] {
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
    let failed_pixels = u64::from(raw_count) + padded_pixels;
    Ok((v, limit.is_some_and(|n| failed_pixels > u64::from(n))))
}
