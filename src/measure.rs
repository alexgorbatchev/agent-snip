use super::*;
use std::collections::BTreeMap;
pub fn luminance(rgb: [u8; 3]) -> f64 {
    let [r, g, b] = rgb.map(|c| {
        let s = f64::from(c) / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
fn ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
pub fn probe(
    input: Option<PathBuf>,
    at: Option<String>,
    region: Option<String>,
    contrast: Vec<String>,
    colors: u32,
) -> Result<Value> {
    ensure!(colors > 0, "colors must be positive");
    if !contrast.is_empty() {
        ensure!(input.is_none(), "color contrast takes no input file");
        return Ok(
            json!({"contrast":ratio(paint::color(&contrast[0])?,paint::color(&contrast[1])?)}),
        );
    }
    let img = read(&input.context("provide an input PNG")?)?;
    if let Some(at) = at {
        let [x, y] = numbers(&at)?;
        let [r, g, b, a] = img
            .get_pixel_checked(x, y)
            .context("point outside image")?
            .0;
        return Ok(json!({"at":[x,y],"rgb":[r,g,b],"alpha":a,"hex":hex([r,g,b])}));
    }
    let rect = area(&region.context("choose --at, --box or --contrast")?, &img)?;
    Ok(probe_box(&img, rect, colors))
}

fn probe_box(img: &RgbaImage, [x, y, w, h]: [u32; 4], colors: u32) -> Value {
    let view = imageops::crop_imm(img, x, y, w, h).to_image();
    let total = u64::from(w) * u64::from(h);
    let mut counts = BTreeMap::new();
    let mut opaque = BTreeMap::new();
    for px in view.pixels() {
        let [r, g, b, a] = px.0;
        *counts.entry([r, g, b]).or_insert(0u32) += 1;
        if a == 255 {
            *opaque.entry([r, g, b]).or_insert(0u32) += 1;
        }
    }
    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let bg = ranked[0].0;
    let fg = ranked.get(1).map_or(bg, |p| p.0);
    let mut opaque_ranked: Vec<_> = opaque.into_iter().collect();
    opaque_ranked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let palette: Vec<Value> = opaque_ranked
        .into_iter()
        .take(colors as usize)
        .map(|(rgb, pixels)| {
            json!({
                "hex": hex(rgb),
                "rgb": rgb,
                "pixels": pixels,
                "share": f64::from(pixels) / total as f64,
                "contrast": ratio(bg, rgb),
            })
        })
        .collect();
    let mut bounds = [w, h, 0, 0];
    for (dx, dy, p) in view.enumerate_pixels() {
        if p.0[..3] != bg {
            bounds = [
                bounds[0].min(dx),
                bounds[1].min(dy),
                bounds[2].max(dx + 1),
                bounds[3].max(dy + 1),
            ]
        }
    }
    json!({
        "box": [x, y, w, h],
        "background": hex(bg),
        "foreground": hex(fg),
        "contrast": ratio(bg, fg),
        "palette": palette,
        "horizontal_span": (fg != bg).then(|| [x + bounds[0], x + bounds[2]]),
        "vertical_span": (fg != bg).then(|| [y + bounds[1], y + bounds[3]]),
    })
}
