use super::*;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Pixel, Rgba};
use std::io::Read;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

pub fn color(s: &str) -> Result<[u8; 3]> {
    let hex = match s {
        "red" => "e63946",
        "green" => "168348",
        "blue" => "2865db",
        "yellow" => "ffcc00",
        "black" => "000000",
        "white" => "ffffff",
        v => v
            .strip_prefix('#')
            .context("expected a named color or #RRGGBB")?,
    };
    ensure!(hex.len() == 6 && hex.is_ascii(), "invalid color");
    Ok([
        u8::from_str_radix(&hex[..2], 16)?,
        u8::from_str_radix(&hex[2..4], 16)?,
        u8::from_str_radix(&hex[4..], 16)?,
    ])
}
fn glyphs(text: &str, size: f32) -> impl Iterator<Item = ab_glyph::OutlinedGlyph> + '_ {
    let font = FontRef::try_from_slice(include_bytes!("../assets/DejaVuSans.ttf")).unwrap();
    let mut pen = 0.;
    text.chars().filter_map(move |ch| {
        let scaled = font.as_scaled(size);
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(size, point(pen, scaled.ascent()));
        pen += scaled.h_advance(id);
        font.outline_glyph(glyph)
    })
}

const MARK_TEXT_SIZE: f32 = 20.;

fn check_text_position(img: &RgbaImage, x: i64, y: i64, text: &str) -> Result<()> {
    // Include the anchor, even for a label consisting entirely of spaces.
    let (mut left, mut top, mut right, mut bottom) = (0, 0, 1, 1);
    for glyph in glyphs(text, MARK_TEXT_SIZE) {
        let b = glyph.px_bounds();
        left = left.min(b.min.x as i64);
        top = top.min(b.min.y as i64);
        right = right.max(b.max.x as i64);
        bottom = bottom.max(b.max.y as i64);
    }
    let max_x = i64::from(img.width()) - right;
    let max_y = i64::from(img.height()) - bottom;
    ensure!(
        max_x >= -left && max_y >= -top,
        "text at {x},{y} cannot fit anywhere on the {}x{} image; needs at least {}x{} pixels",
        img.width(),
        img.height(),
        right - left,
        bottom - top
    );
    let fit_x = x.clamp(-left, max_x);
    let fit_y = y.clamp(-top, max_y);
    ensure!(
        (x, y) == (fit_x, fit_y),
        "text at {x},{y} is out of bounds on the {}x{} image; suggested coordinates: {fit_x},{fit_y}",
        img.width(),
        img.height()
    );
    Ok(())
}

pub fn label(img: &mut RgbaImage, x: i32, y: i32, s: &str, ink: [u8; 3], size: f32) {
    for glyph in glyphs(s, size) {
        let bounds = glyph.px_bounds();
        glyph.draw(|dx, dy, a| {
            let px = i64::from(x) + bounds.min.x as i64 + i64::from(dx);
            let py = i64::from(y) + bounds.min.y as i64 + i64::from(dy);
            if let (Ok(px), Ok(py)) = (u32::try_from(px), u32::try_from(py))
                && let Some(pixel) = img.get_pixel_mut_checked(px, py)
            {
                pixel.blend(&Rgba([ink[0], ink[1], ink[2], (a * 255.) as u8]))
            }
        });
    }
}
fn badge(img: &mut RgbaImage, x: u32, y: u32, s: &str) {
    let w = (s.len() as u32).saturating_mul(9).saturating_add(8);
    for j in y..y.saturating_add(19).min(img.height()) {
        for i in x..x.saturating_add(w).min(img.width()) {
            img.put_pixel(i, j, Rgba([24, 31, 43, 255]))
        }
    }
    label(img, x as i32 + 3, y as i32 + 1, s, [255; 3], 15.);
}
pub fn grid(img: &mut RgbaImage, step: u32) -> Result<()> {
    ensure!(step > 0, "grid step must be positive");
    let (w, h) = img.dimensions();
    let line = Rgba([41, 109, 212, 200]);
    for x in (0..w).step_by(step as usize) {
        for y in 0..h {
            img.get_pixel_mut(x, y).blend(&line)
        }
    }
    for y in (0..h).step_by(step as usize) {
        for x in 0..w {
            img.get_pixel_mut(x, y).blend(&line)
        }
    }
    let gutter = h.to_string().len() as u32 * 9 + 8;
    sized(w + gutter, h + 19)?;
    let mut ruled = RgbaImage::from_pixel(w + gutter, h + 19, Rgba([24, 31, 43, 255]));
    imageops::replace(&mut ruled, img, 0, 0);
    let spacing = u64::from(step) * u64::from(64u32.div_ceil(step));
    for x in (0..w).step_by(spacing as usize) {
        badge(&mut ruled, x, h, &x.to_string())
    }
    for y in (0..h).step_by(spacing as usize) {
        badge(&mut ruled, w, y, &y.to_string())
    }
    *img = ruled;
    Ok(())
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    tool: String,
    value: String,
}
pub fn mark(img: &mut RgbaImage, m: &clap::ArgMatches) -> Result<()> {
    let mut order = vec![];
    for key in [
        "rect", "circle", "arrow", "step", "text", "blur", "color", "spec",
    ] {
        if let (Some(ids), Some(values)) = (m.indices_of(key), m.get_many::<String>(key)) {
            order.extend(ids.zip(values).map(|(i, v)| (i, key, v)));
        }
    }
    order.sort_by_key(|m| m.0);
    let mut ops = vec![];
    for (_, key, v) in order {
        if key == "spec" {
            let mut body = String::new();
            if v == "-" {
                std::io::stdin().read_to_string(&mut body)?;
            } else {
                body = std::fs::read_to_string(v)?
            }
            ops.extend(serde_json::from_str::<Vec<Mark>>(&body)?)
        } else {
            ops.push(Mark {
                tool: key.into(),
                value: v.clone(),
            })
        }
    }
    ensure!(!ops.is_empty(), "provide at least one annotation");
    let mut ink = color("red")?;
    let mut count = 0;
    for Mark { tool, value } in ops {
        let v = &value;
        match tool.as_str() {
            "color" => ink = color(v)?,
            "blur" => {
                let [x, y, w, h] = area(v, img)?;
                for dy in (0..h).step_by(12) {
                    for dx in (0..w).step_by(12) {
                        let (bw, bh) = ((w - dx).min(12), (h - dy).min(12));
                        let mut sum = [0u32; 4];
                        for j in 0..bh {
                            for i in 0..bw {
                                for (s, c) in sum.iter_mut().zip(img[(x + dx + i, y + dy + j)].0) {
                                    *s += u32::from(c)
                                }
                            }
                        }
                        let px = Rgba(sum.map(|s| (s / (bw * bh)) as u8));
                        for j in 0..bh {
                            for i in 0..bw {
                                img.put_pixel(x + dx + i, y + dy + j, px)
                            }
                        }
                    }
                }
            }
            "text" => {
                let mut fields = v.splitn(3, ',');
                let x = fields.next().unwrap().parse::<i64>()?;
                let y = fields.next().context("missing y")?.parse::<i64>()?;
                let text = fields.next().context("missing label")?;
                check_text_position(img, x, y, text)?;
                label(img, x as i32, y as i32, text, ink, MARK_TEXT_SIZE);
            }
            kind => {
                let mut pix =
                    Pixmap::new(img.width(), img.height()).context("overlay too large")?;
                let mut p = Paint::default();
                p.set_color_rgba8(ink[0], ink[1], ink[2], 255);
                p.anti_alias = true;
                let mut path = PathBuilder::new();
                let mut marker = None;
                match kind {
                    "box" | "rect" | "circle" => {
                        let [x, y, w, h] = area(v, img)?;
                        let r = Rect::from_xywh(x as f32, y as f32, w as f32, h as f32)
                            .context("invalid rectangle")?;
                        if kind == "circle" {
                            path.push_oval(r)
                        } else {
                            path.push_rect(r)
                        }
                    }
                    "step" => {
                        let [x, y] = numbers(v)?;
                        ensure!(x < img.width() && y < img.height(), "step outside image");
                        count += 1;
                        marker = Some((x, y));
                        path.push_circle(x as f32, y as f32, 13.)
                    }
                    "arrow" => {
                        let [x, y, a, b] = numbers(v)?;
                        ensure!(
                            x < img.width()
                                && a < img.width()
                                && y < img.height()
                                && b < img.height(),
                            "arrow outside image"
                        );
                        let [x, y, a, b] = [x, y, a, b].map(|n| n as f32);
                        let angle = (b - y).atan2(a - x);
                        path.move_to(x, y);
                        path.line_to(a, b);
                        for delta in [-0.5, 0.5] {
                            path.move_to(a, b);
                            path.line_to(
                                a - 12. * (angle + delta).cos(),
                                b - 12. * (angle + delta).sin(),
                            )
                        }
                    }
                    _ => anyhow::bail!("unknown mark {kind}"),
                }
                let path = path.finish().context("empty path")?;
                if marker.is_some() {
                    pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None)
                } else {
                    pix.stroke_path(
                        &path,
                        &p,
                        &Stroke {
                            width: 3.,
                            ..Default::default()
                        },
                        Transform::identity(),
                        None,
                    )
                }
                for (dst, src) in img.pixels_mut().zip(pix.pixels()) {
                    if src.alpha() > 0 {
                        dst.blend(&Rgba([ink[0], ink[1], ink[2], src.alpha()]))
                    }
                }
                if let Some((x, y)) = marker {
                    label(
                        img,
                        x as i32 - 5,
                        y as i32 - 10,
                        &count.to_string(),
                        if super::measure::luminance(ink) > 0.32 {
                            [0; 3]
                        } else {
                            [255; 3]
                        },
                        20.,
                    )
                }
            }
        }
    }
    Ok(())
}
