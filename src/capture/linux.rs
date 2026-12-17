use super::*;
use x11rb::{
    connection::Connection,
    protocol::{randr::ConnectionExt as _, xfixes::ConnectionExt as _, xproto::*},
    rust_connection::RustConnection,
};
fn connect() -> Result<(RustConnection, usize)> {
    x11rb::connect(None).context("connect to an X11 desktop with DISPLAY and XAUTHORITY, or set WAYLAND_DISPLAY for a wlroots desktop")
}
fn prop(c: &RustConnection, w: u32, name: &[u8]) -> Result<GetPropertyReply> {
    let atom = c.intern_atom(true, name)?.reply()?.atom;
    ensure!(atom != 0, "property absent");
    Ok(c.get_property(false, w, atom, AtomEnum::ANY, 0, 65536)?
        .reply()?)
}
fn xwindows(c: &RustConnection, root: u32) -> Result<Vec<WindowInfo>> {
    let list = prop(c, root, b"_NET_CLIENT_LIST_STACKING")
        .or_else(|_| prop(c, root, b"_NET_CLIENT_LIST"))
        .context("window manager must support EWMH")?;
    let mut wins = vec![];
    for id in list.value32().context("invalid window list")? {
        if let Ok(attr) = c.get_window_attributes(id)?.reply()
            && attr.map_state == MapState::VIEWABLE
            && let Ok(g) = c.get_geometry(id)?.reply()
            && let Ok(pos) = c.translate_coordinates(id, root, 0, 0)?.reply()
        {
            let class = prop(c, id, b"WM_CLASS")
                .map(|p| p.value)
                .unwrap_or_default();
            let app = class
                .split(|&b| b == 0)
                .rfind(|v| !v.is_empty())
                .unwrap_or_default();
            let title = prop(c, id, b"_NET_WM_NAME")
                .ok()
                .filter(|p| !p.value.is_empty())
                .or_else(|| prop(c, id, b"WM_NAME").ok())
                .map(|p| String::from_utf8_lossy(&p.value).into_owned())
                .unwrap_or_default();
            wins.push(WindowInfo {
                id,
                app: String::from_utf8_lossy(app).into_owned(),
                title,
                frame: [
                    pos.dst_x.into(),
                    pos.dst_y.into(),
                    g.width.into(),
                    g.height.into(),
                ],
            })
        }
    }
    wins.reverse();
    Ok(wins)
}
fn sway_windows() -> Result<Vec<WindowInfo>> {
    fn walk(n: swayipc::Node, wins: &mut Vec<WindowInfo>) {
        if n.visible != Some(false)
            && n.pid.is_some()
            && let Ok(id) = u32::try_from(n.id)
        {
            let r = n.rect;
            wins.push(WindowInfo {
                id,
                app: n
                    .app_id
                    .or_else(|| n.window_properties.and_then(|p| p.class))
                    .unwrap_or_default(),
                title: n.name.unwrap_or_default(),
                frame: [r.x, r.y, r.width, r.height],
            })
        }
        for child in n.nodes.into_iter().chain(n.floating_nodes) {
            walk(child, wins)
        }
    }
    let mut wins = vec![];
    walk(
        swayipc::Connection::new()
            .context("Wayland window discovery requires Sway IPC (SWAYSOCK)")?
            .get_tree()?,
        &mut wins,
    );
    Ok(wins)
}
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}
pub fn windows() -> Result<Vec<WindowInfo>> {
    if wayland() {
        sway_windows()
    } else {
        let (c, n) = connect()?;
        xwindows(&c, c.setup().roots[n].root)
    }
}
pub fn shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    if wayland() {
        return wayland_shot(args);
    }
    let (c, n) = connect()?;
    let s = &c.setup().roots[n];
    let root = s.root;
    let (drawable, x, y, w, h, root_x, root_y) = if args.app.is_some() || args.window.is_some() {
        let w = xwindows(&c, root)?
            .into_iter()
            .find(|w| matches(args, w))
            .context("no matching visible window")?;
        (
            w.id,
            0,
            0,
            w.frame[2].try_into()?,
            w.frame[3].try_into()?,
            w.frame[0],
            w.frame[1],
        )
    } else if let Some(region) = &args.region {
        let [x, y, w, h] = numbers(region)?;
        let rx: i16 = x.try_into()?;
        let ry: i16 = y.try_into()?;
        (
            root,
            rx,
            ry,
            w.try_into()?,
            h.try_into()?,
            i32::from(rx),
            i32::from(ry),
        )
    } else {
        let monitors = c.randr_get_monitors(root, true)?.reply()?.monitors;
        if monitors.is_empty() {
            ensure!(args.screen.unwrap_or(0) == 0, "unknown display");
            (root, 0, 0, s.width_in_pixels, s.height_in_pixels, 0, 0)
        } else {
            let index = args
                .screen
                .unwrap_or_else(|| monitors.iter().position(|m| m.primary).unwrap_or(0));
            let m = monitors.get(index).context("unknown display")?;
            (
                root,
                m.x,
                m.y,
                m.width,
                m.height,
                i32::from(m.x),
                i32::from(m.y),
            )
        }
    };
    sized(w.into(), h.into())?;
    let reply = c
        .get_image(ImageFormat::Z_PIXMAP, drawable, x, y, w, h, u32::MAX)?
        .reply()?;
    let fmt = c
        .setup()
        .pixmap_formats
        .iter()
        .find(|f| f.depth == reply.depth)
        .context("unknown X11 pixel depth")?;
    let visual = s
        .allowed_depths
        .iter()
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == reply.visual)
        .context("unknown X11 visual")?;
    let bytes = usize::from(fmt.bits_per_pixel).div_ceil(8);
    ensure!((2..=4).contains(&bytes), "unsupported indexed visual");
    let stride = reply.data.len() / usize::from(h);
    ensure!(stride >= usize::from(w) * bytes, "short X11 image");
    let masks = [visual.red_mask, visual.green_mask, visual.blue_mask];
    ensure!(masks.iter().all(|m| *m != 0), "indexed visual");
    let mut img = RgbaImage::from_fn(w.into(), h.into(), |x, y| {
        let offset = y as usize * stride + x as usize * bytes;
        let mut val = 0;
        for (n, b) in reply.data[offset..offset + bytes].iter().enumerate() {
            let shift = if c.setup().image_byte_order == ImageOrder::LSB_FIRST {
                n
            } else {
                bytes - 1 - n
            };
            val |= u32::from(*b) << (8 * shift)
        }
        let [r, g, b] = masks
            .map(|m| (((val & m) >> m.trailing_zeros()) * 255 / (m >> m.trailing_zeros())) as u8);
        image::Rgba([r, g, b, 255])
    });
    if args.cursor {
        composite_x11_cursor(&c, &mut img, (root_x, root_y))?;
    }
    Ok((img, 1.))
}
struct CursorSprite<'a> {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    xhot: i32,
    yhot: i32,
    argb: &'a [u32],
}
fn composite_x11_cursor(
    c: &RustConnection,
    img: &mut RgbaImage,
    capture_origin: (i32, i32),
) -> Result<()> {
    let ver = c
        .xfixes_query_version(4, 0)
        .context("XFixes extension unavailable for --cursor capture")?
        .reply()
        .context("XFixes extension unavailable for --cursor capture")?;
    ensure!(
        ver.major_version >= 2,
        "XFixes version 2 or newer is required for --cursor capture"
    );
    let reply = c
        .xfixes_get_cursor_image()
        .context("could not query X11 cursor image")?
        .reply()
        .context("could not read X11 cursor image")?;
    let sprite = CursorSprite {
        x: i32::from(reply.x),
        y: i32::from(reply.y),
        width: u32::from(reply.width),
        height: u32::from(reply.height),
        xhot: i32::from(reply.xhot),
        yhot: i32::from(reply.yhot),
        argb: &reply.cursor_image,
    };
    composite_cursor(img, capture_origin, &sprite)
}
fn composite_cursor(
    img: &mut RgbaImage,
    capture_origin: (i32, i32),
    cursor: &CursorSprite<'_>,
) -> Result<()> {
    if cursor.width == 0 || cursor.height == 0 {
        return Ok(());
    }
    let expected = usize::try_from(cursor.width)
        .ok()
        .and_then(|w| {
            usize::try_from(cursor.height)
                .ok()
                .and_then(|h| w.checked_mul(h))
        })
        .context("cursor image dimensions overflow")?;
    ensure!(cursor.argb.len() >= expected, "short X11 cursor image");

    let dst_left = i64::from(cursor.x) - i64::from(cursor.xhot) - i64::from(capture_origin.0);
    let dst_top = i64::from(cursor.y) - i64::from(cursor.yhot) - i64::from(capture_origin.1);
    let img_w = i64::from(img.width());
    let img_h = i64::from(img.height());
    let cur_w = i64::from(cursor.width);
    let cur_h = i64::from(cursor.height);

    let x_start = 0.max(-dst_left);
    let y_start = 0.max(-dst_top);
    let x_end = cur_w.min(img_w - dst_left);
    let y_end = cur_h.min(img_h - dst_top);
    if x_start >= x_end || y_start >= y_end {
        return Ok(());
    }

    let stride = cursor.width as usize;
    for sy in y_start..y_end {
        let dy = (dst_top + sy) as u32;
        let row = sy as usize * stride;
        for sx in x_start..x_end {
            let px = cursor.argb[row + sx as usize];
            let a = (px >> 24) as u8;
            if a == 0 {
                continue;
            }
            let sr = ((px >> 16) & 0xff) as u8;
            let sg = ((px >> 8) & 0xff) as u8;
            let sb = (px & 0xff) as u8;
            let dx = (dst_left + sx) as u32;
            let dst = img.get_pixel_mut(dx, dy);
            if a == 255 {
                dst.0 = [sr, sg, sb, 255];
            } else {
                let inv_a = u16::from(255 - a);
                dst.0[0] =
                    (u16::from(sr) + (u16::from(dst.0[0]) * inv_a + 127) / 255).min(255) as u8;
                dst.0[1] =
                    (u16::from(sg) + (u16::from(dst.0[1]) * inv_a + 127) / 255).min(255) as u8;
                dst.0[2] =
                    (u16::from(sb) + (u16::from(dst.0[2]) * inv_a + 127) / 255).min(255) as u8;
                dst.0[3] = 255;
            }
        }
    }
    Ok(())
}
fn wayland_shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    ensure!(!args.cursor, "--cursor is not supported on Wayland capture");
    use miniscreenshot_wayland::WaylandCapture;
    let mut backend = WaylandCapture::connect()
        .context("connect to a wlroots compositor with screencopy support")?;
    let mut index = args.screen.unwrap_or(0);
    let mut region = args.region.as_deref().map(numbers::<4>).transpose()?;
    let outputs = super::outputs::list()?;
    if args.app.is_some() || args.window.is_some() {
        let w = sway_windows()?
            .into_iter()
            .find(|w| matches(args, w))
            .context("no matching visible window")?;
        let [x, y, width, height] = w.frame;
        let o = swayipc::Connection::new()?
            .get_outputs()?
            .into_iter()
            .find(|o| {
                let r = o.rect;
                x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height
            })
            .context("window outside output")?;
        index = outputs
            .iter()
            .position(|o2| o2.name == o.name)
            .context("window output unavailable")?;
        region = Some([
            (x - o.rect.x).try_into()?,
            (y - o.rect.y).try_into()?,
            width.try_into()?,
            height.try_into()?,
        ])
    }
    let output = outputs.get(index).context("unknown Wayland output")?;
    let shot = backend.capture_output(index)?;
    let img = RgbaImage::from_raw(shot.width(), shot.height(), shot.data().to_vec())
        .context("invalid Wayland image")?;
    let img = output.orient(img);
    let scale = output.scale(&img);
    Ok((
        if let Some(r) = region {
            crop(img, r.map(|v| (f64::from(v) * scale).round() as u32))?
        } else {
            img
        },
        scale,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_cursor_applies_hotspot_alpha_origin_and_clipping() {
        // 2x2 premultiplied ARGB sprite:
        // (0,0): transparent
        // (1,0): opaque red
        // (0,1): 50% alpha premultiplied white (a=128, r=128, g=128, b=128)
        // (1,1): 50% alpha black (a=128, r=0, g=0, b=0)
        let argb = [0x0000_0000, 0xffff_0000, 0x8080_8080, 0x8000_0000];
        let mut img = RgbaImage::from_pixel(10, 10, image::Rgba([20, 100, 200, 255]));
        // Root cursor at (105, 55) with hotspot (1, 1) -> sprite top-left at root (104, 54).
        // Capture origin at (100, 50) -> sprite lands at image (4, 4).
        let sprite = CursorSprite {
            x: 105,
            y: 55,
            width: 2,
            height: 2,
            xhot: 1,
            yhot: 1,
            argb: &argb,
        };
        composite_cursor(&mut img, (100, 50), &sprite).unwrap();
        assert_eq!(img[(4, 4)], image::Rgba([20, 100, 200, 255]));
        assert_eq!(img[(5, 4)], image::Rgba([255, 0, 0, 255]));
        // 128 + round(dst * 127 / 255)
        assert_eq!(img[(4, 5)], image::Rgba([138, 178, 228, 255]));
        assert_eq!(img[(5, 5)], image::Rgba([10, 50, 100, 255]));

        // Clipping on top-left and bottom-right edges.
        let mut edge = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let top_left = CursorSprite {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            xhot: 1,
            yhot: 1,
            argb: &[0xffff_ffff; 4],
        };
        composite_cursor(&mut edge, (0, 0), &top_left).unwrap();
        assert_eq!(edge[(0, 0)], image::Rgba([255, 255, 255, 255]));
        assert_eq!(edge[(1, 0)], image::Rgba([0, 0, 0, 255]));

        let bottom_right = CursorSprite {
            x: 3,
            y: 3,
            width: 2,
            height: 2,
            xhot: 0,
            yhot: 0,
            argb: &[0xff00_ff00; 4],
        };
        composite_cursor(&mut edge, (0, 0), &bottom_right).unwrap();
        assert_eq!(edge[(3, 3)], image::Rgba([0, 255, 0, 255]));

        // Outside bounds and zero-sized sprites leave image unchanged.
        let before = edge.clone();
        let outside = CursorSprite {
            x: 20,
            y: 20,
            width: 2,
            height: 2,
            xhot: 0,
            yhot: 0,
            argb: &[0xffff_ffff; 4],
        };
        composite_cursor(&mut edge, (0, 0), &outside).unwrap();
        assert_eq!(edge, before);

        let empty = CursorSprite {
            x: 1,
            y: 1,
            width: 0,
            height: 0,
            xhot: 0,
            yhot: 0,
            argb: &[],
        };
        composite_cursor(&mut edge, (0, 0), &empty).unwrap();
        assert_eq!(edge, before);

        // Short cursor pixel buffer fails cleanly.
        let short = CursorSprite {
            x: 1,
            y: 1,
            width: 4,
            height: 4,
            xhot: 0,
            yhot: 0,
            argb: &[0; 2],
        };
        assert!(composite_cursor(&mut edge, (0, 0), &short).is_err());
    }
}
