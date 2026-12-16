use super::*;
use std::collections::BTreeMap;
use std::io::Read;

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

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Coord2 {
    Array([u32; 2]),
    Text(String),
}
impl Coord2 {
    fn parse(self) -> Result<[u32; 2]> {
        match self {
            Self::Array(v) => Ok(v),
            Self::Text(s) => numbers(&s),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Coord4 {
    Array([u32; 4]),
    Text(String),
}
impl Coord4 {
    fn parse(self) -> Result<[u32; 4]> {
        match self {
            Self::Array(v) => Ok(v),
            Self::Text(s) => numbers(&s),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeSpec {
    probes: Vec<ProbeEntry>,
    #[serde(default)]
    compare: Vec<CompareEntry>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeEntry {
    name: String,
    at: Option<Coord2>,
    #[serde(rename = "box")]
    area: Option<Coord4>,
    colors: Option<u32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareEntry {
    name: Option<String>,
    a: String,
    b: String,
}

fn check_rect([x, y, w, h]: [u32; 4], img: &RgbaImage) -> Result<[u32; 4]> {
    ensure!(
        w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|r| r <= img.width())
            && y.checked_add(h).is_some_and(|b| b <= img.height()),
        "box outside image"
    );
    Ok([x, y, w, h])
}

fn probe_at(img: &RgbaImage, [x, y]: [u32; 2]) -> Result<(Value, Option<[u32; 4]>)> {
    let [r, g, b, a] = img
        .get_pixel_checked(x, y)
        .context("point outside image")?
        .0;
    Ok((
        json!({"at": [x, y], "rgb": [r, g, b], "alpha": a, "hex": hex([r, g, b])}),
        Some([x, y, 1, 1]),
    ))
}

fn probe_box(img: &RgbaImage, [x, y, w, h]: [u32; 4], colors: u32) -> (Value, Option<[u32; 4]>) {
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
    let ink_box = (fg != bg).then(|| {
        [
            x + bounds[0],
            y + bounds[1],
            bounds[2] - bounds[0],
            bounds[3] - bounds[1],
        ]
    });
    let ink_center = ink_box.map(|[ix, iy, iw, ih]| {
        [
            f64::from(ix) + f64::from(iw) / 2.0,
            f64::from(iy) + f64::from(ih) / 2.0,
        ]
    });
    let value = json!({
        "box": [x, y, w, h],
        "background": hex(bg),
        "foreground": hex(fg),
        "contrast": ratio(bg, fg),
        "palette": palette,
        "horizontal_span": (fg != bg).then(|| [x + bounds[0], x + bounds[2]]),
        "vertical_span": (fg != bg).then(|| [y + bounds[1], y + bounds[3]]),
        "ink_box": ink_box,
        "ink_center": ink_center,
    });
    (value, ink_box)
}

fn compare_rects(entry: &CompareEntry, a: Option<[u32; 4]>, b: Option<[u32; 4]>) -> Value {
    let mut obj = match (a, b) {
        (Some([ax, ay, aw, ah]), Some([bx, by, bw, bh])) => {
            let (al, ar) = (i64::from(ax), i64::from(ax) + i64::from(aw));
            let (at, ab) = (i64::from(ay), i64::from(ay) + i64::from(ah));
            let (bl, br) = (i64::from(bx), i64::from(bx) + i64::from(bw));
            let (bt, bb) = (i64::from(by), i64::from(by) + i64::from(bh));
            let acx = f64::from(ax) + f64::from(aw) / 2.0;
            let acy = f64::from(ay) + f64::from(ah) / 2.0;
            let bcx = f64::from(bx) + f64::from(bw) / 2.0;
            let bcy = f64::from(by) + f64::from(bh) / 2.0;
            json!({
                "a": entry.a,
                "b": entry.b,
                "dx_center": bcx - acx,
                "dy_center": bcy - acy,
                "dx_left": bl - al,
                "dx_right": br - ar,
                "dy_top": bt - at,
                "dy_bottom": bb - ab,
                "horizontal_gap": al.max(bl) - ar.min(br),
                "vertical_gap": at.max(bt) - ab.min(bb),
            })
        }
        _ => json!({
            "a": entry.a,
            "b": entry.b,
            "dx_center": null,
            "dy_center": null,
            "dx_left": null,
            "dx_right": null,
            "dy_top": null,
            "dy_bottom": null,
            "horizontal_gap": null,
            "vertical_gap": null,
        }),
    };
    if let Some(name) = &entry.name {
        obj["name"] = json!(name);
    }
    obj
}

fn probe_spec(img: &RgbaImage, source: &str, default_colors: u32) -> Result<Value> {
    let mut body = String::new();
    if source == "-" {
        std::io::stdin().read_to_string(&mut body)?;
    } else {
        body = std::fs::read_to_string(source)?;
    }
    let spec: ProbeSpec = serde_json::from_str(&body).context("invalid probe spec JSON")?;
    ensure!(
        !spec.probes.is_empty(),
        "probe spec must contain at least one probe"
    );
    let mut results = serde_json::Map::new();
    let mut rects = BTreeMap::new();
    for entry in spec.probes {
        ensure!(
            !entry.name.trim().is_empty(),
            "probe name must not be empty"
        );
        ensure!(
            !rects.contains_key(&entry.name),
            "duplicate probe name '{}'",
            entry.name
        );
        let (val, rect) = match (entry.at, entry.area) {
            (Some(pt), None) => {
                ensure!(
                    entry.colors.is_none(),
                    "colors applies only to box probes ('{}')",
                    entry.name
                );
                let coords = pt
                    .parse()
                    .with_context(|| format!("invalid 'at' in probe '{}'", entry.name))?;
                probe_at(img, coords).with_context(|| format!("probe '{}' failed", entry.name))?
            }
            (None, Some(bx)) => {
                let colors = entry.colors.unwrap_or(default_colors);
                ensure!(
                    colors > 0,
                    "colors must be positive in probe '{}'",
                    entry.name
                );
                let coords = bx
                    .parse()
                    .with_context(|| format!("invalid 'box' in probe '{}'", entry.name))?;
                let rect = check_rect(coords, img)
                    .with_context(|| format!("probe '{}' failed", entry.name))?;
                probe_box(img, rect, colors)
            }
            _ => anyhow::bail!(
                "probe '{}' must specify exactly one of 'at' or 'box'",
                entry.name
            ),
        };
        rects.insert(entry.name.clone(), rect);
        results.insert(entry.name, val);
    }
    let mut comparisons = Vec::with_capacity(spec.compare.len());
    for entry in &spec.compare {
        let a = *rects
            .get(&entry.a)
            .with_context(|| format!("unknown probe '{}' in compare", entry.a))?;
        let b = *rects
            .get(&entry.b)
            .with_context(|| format!("unknown probe '{}' in compare", entry.b))?;
        comparisons.push(compare_rects(entry, a, b));
    }
    Ok(json!({
        "probes": results,
        "compare": comparisons,
    }))
}

pub fn probe(
    input: Option<PathBuf>,
    at: Option<String>,
    region: Option<String>,
    contrast: Vec<String>,
    spec: Option<String>,
    colors: u32,
) -> Result<Value> {
    ensure!(colors > 0, "colors must be positive");
    if !contrast.is_empty() {
        ensure!(input.is_none(), "color contrast takes no input file");
        ensure!(
            contrast.len() == 2,
            "--contrast takes exactly two #RRGGBB colors, as two arguments or joined by a comma"
        );
        return Ok(
            json!({"contrast":ratio(paint::color(&contrast[0])?,paint::color(&contrast[1])?)}),
        );
    }
    let img = read(&input.context("provide an input PNG")?)?;
    if let Some(spec) = spec {
        return probe_spec(&img, &spec, colors);
    }
    if let Some(at) = at {
        let coords = numbers(&at)?;
        return Ok(probe_at(&img, coords)?.0);
    }
    let rect = area(
        &region.context("choose --at, --box, --spec or --contrast")?,
        &img,
    )?;
    Ok(probe_box(&img, rect, colors).0)
}
