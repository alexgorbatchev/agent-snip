use super::*;
use x11rb::{
    connection::Connection,
    protocol::{randr::ConnectionExt as _, xproto::*},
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
    let (drawable, x, y, w, h) = if args.app.is_some() || args.window.is_some() {
        let w = xwindows(&c, root)?
            .into_iter()
            .find(|w| matches(args, w))
            .context("no matching visible window")?;
        (w.id, 0, 0, w.frame[2].try_into()?, w.frame[3].try_into()?)
    } else if let Some(region) = &args.region {
        let [x, y, w, h] = numbers(region)?;
        (
            root,
            x.try_into()?,
            y.try_into()?,
            w.try_into()?,
            h.try_into()?,
        )
    } else {
        let monitors = c.randr_get_monitors(root, true)?.reply()?.monitors;
        if monitors.is_empty() {
            ensure!(args.screen.unwrap_or(0) == 0, "unknown display");
            (root, 0, 0, s.width_in_pixels, s.height_in_pixels)
        } else {
            let index = args
                .screen
                .unwrap_or_else(|| monitors.iter().position(|m| m.primary).unwrap_or(0));
            let m = monitors.get(index).context("unknown display")?;
            (root, m.x, m.y, m.width, m.height)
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
    let img = RgbaImage::from_fn(w.into(), h.into(), |x, y| {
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
    Ok((img, 1.))
}
fn wayland_shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    use miniscreenshot_wayland::WaylandCapture;
    let mut backend = WaylandCapture::connect()
        .context("connect to a wlroots compositor with screencopy support")?;
    let mut index = args.screen.unwrap_or(0);
    let mut region = args.region.as_deref().map(numbers::<4>).transpose()?;
    let outputs = super::linux::output_info()?;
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
            .position(|o2| o2.0 == o.name)
            .context("window output unavailable")?;
        region = Some([
            (x - o.rect.x).try_into()?,
            (y - o.rect.y).try_into()?,
            width.try_into()?,
            height.try_into()?,
        ])
    }
    let scale = outputs.get(index).context("unknown Wayland output")?.1;
    let shot = backend.capture_output(index)?;
    let img = RgbaImage::from_raw(shot.width(), shot.height(), shot.data().to_vec())
        .context("invalid Wayland image")?;
    Ok((
        if let Some(r) = region {
            crop(img, r.map(|v| (f64::from(v) * scale).round() as u32))?
        } else {
            img
        },
        scale,
    ))
}
fn output_info() -> Result<Vec<(String, f64)>> {
    use miniscreenshot_wayland::wayland_client::{
        self as wl, Dispatch, QueueHandle,
        protocol::{wl_output, wl_registry},
    };
    #[derive(Default)]
    struct Outputs(Vec<(String, f64)>);
    impl Dispatch<wl_registry::WlRegistry, ()> for Outputs {
        fn event(
            st: &mut Self,
            p: &wl_registry::WlRegistry,
            e: wl_registry::Event,
            _: &(),
            _: &wl::Connection,
            q: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = e
                && interface == "wl_output"
            {
                let i = st.0.len();
                st.0.push((String::new(), 1.));
                p.bind::<wl_output::WlOutput, _, _>(name, version.min(4), q, i);
            }
        }
    }
    impl Dispatch<wl_output::WlOutput, usize> for Outputs {
        fn event(
            st: &mut Self,
            _: &wl_output::WlOutput,
            e: wl_output::Event,
            i: &usize,
            _: &wl::Connection,
            _: &QueueHandle<Self>,
        ) {
            match e {
                wl_output::Event::Scale { factor } => st.0[*i].1 = f64::from(factor),
                wl_output::Event::Name { name } => st.0[*i].0 = name,
                _ => {}
            }
        }
    }
    let conn = wl::Connection::connect_to_env()?;
    let mut queue = conn.new_event_queue();
    let mut outputs = Outputs::default();
    let _registry = conn.display().get_registry(&queue.handle(), ());
    queue.roundtrip(&mut outputs)?;
    queue.roundtrip(&mut outputs)?;
    Ok(outputs.0)
}
