use super::*;
use miniscreenshot_wayland::wayland_client::{
    self as wl, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

pub struct Output {
    pub name: String,
    integer_scale: i32,
    logical_size: Option<(i32, i32)>,
    transform: wl_output::Transform,
}
impl Output {
    pub fn orient(&self, img: RgbaImage) -> RgbaImage {
        use wl_output::Transform;
        let mut upright = match self.transform {
            Transform::_90 | Transform::Flipped90 => imageops::rotate90(&img),
            Transform::_180 | Transform::Flipped180 => imageops::rotate180(&img),
            Transform::_270 | Transform::Flipped270 => imageops::rotate270(&img),
            _ => img,
        };
        if matches!(
            self.transform,
            Transform::Flipped
                | Transform::Flipped90
                | Transform::Flipped180
                | Transform::Flipped270
        ) {
            imageops::flip_horizontal_in_place(&mut upright);
        }
        upright
    }

    pub fn scale(&self, img: &RgbaImage) -> f64 {
        if let Some((w, h)) = self.logical_size
            && w > 0
            && h > 0
        {
            // Logical extents are integral. Round the longer axis to Wayland fractional-scale units.
            let ratio = if w >= h {
                f64::from(img.width()) / f64::from(w)
            } else {
                f64::from(img.height()) / f64::from(h)
            };
            return (ratio * 120.).round().max(1.) / 120.;
        }
        self.integer_scale.into()
    }
}

#[derive(Default)]
struct Outputs(Vec<Output>);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Outputs {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &wl::Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Outputs: ignore zxdg_output_manager_v1::ZxdgOutputManagerV1);
impl Dispatch<wl_output::WlOutput, usize> for Outputs {
    fn event(
        st: &mut Self,
        _: &wl_output::WlOutput,
        e: wl_output::Event,
        i: &usize,
        _: &wl::Connection,
        _: &QueueHandle<Self>,
    ) {
        let output = &mut st.0[*i];
        match e {
            wl_output::Event::Scale { factor } => output.integer_scale = factor,
            wl_output::Event::Name { name } => output.name = name,
            wl_output::Event::Geometry {
                transform: WEnum::Value(t),
                ..
            } => output.transform = t,
            _ => {}
        }
    }
}
impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for Outputs {
    fn event(
        st: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        e: zxdg_output_v1::Event,
        i: &usize,
        _: &wl::Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                st.0[*i].logical_size = Some((width, height))
            }
            zxdg_output_v1::Event::Name { name } => st.0[*i].name = name,
            _ => {}
        }
    }
}
pub fn list() -> Result<Vec<Output>> {
    let conn = wl::Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Outputs>(&conn)?;
    let q = queue.handle();
    let manager = globals
        .bind::<zxdg_output_manager_v1::ZxdgOutputManagerV1, _, _>(&q, 1..=3, ())
        .ok();
    let mut outputs = Outputs::default();
    for g in globals
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_output")
    {
        let index = outputs.0.len();
        let output = globals.registry().bind::<wl_output::WlOutput, _, _>(
            g.name,
            g.version.min(4),
            &q,
            index,
        );
        if let Some(manager) = &manager {
            manager.get_xdg_output(&output, &q, index);
        }
        outputs.0.push(Output {
            name: String::new(),
            integer_scale: 1,
            logical_size: None,
            transform: wl_output::Transform::Normal,
        });
    }
    queue.roundtrip(&mut outputs)?;
    Ok(outputs.0)
}
