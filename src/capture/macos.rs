use super::*;
use screencapturekit::{
    prelude::*,
    screenshot_manager::{CGImageExt, SCScreenshotManager},
    shareable_content::SCShareableContentInfo,
};
fn content() -> Result<SCShareableContent> {
    SCShareableContent::get().context("allow your terminal in System Settings > Privacy & Security > Screen Recording, then restart it")
}
fn info(w: &SCWindow) -> WindowInfo {
    let r = w.frame();
    WindowInfo {
        id: w.window_id(),
        app: w
            .owning_application()
            .map(|a| a.application_name())
            .unwrap_or_default(),
        title: w.title().unwrap_or_default(),
        frame: [
            r.origin.x as i32,
            r.origin.y as i32,
            r.size.width as i32,
            r.size.height as i32,
        ],
    }
}
pub fn windows() -> Result<Vec<WindowInfo>> {
    Ok(content()?
        .windows()
        .iter()
        .filter(|w| w.is_on_screen())
        .map(info)
        .collect())
}
pub fn shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    let c = content()?;
    let filter = if args.app.is_some() || args.window.is_some() {
        let w = c
            .windows()
            .into_iter()
            .find(|w| w.is_on_screen() && matches(args, &info(w)))
            .context("no matching visible window")?;
        SCContentFilter::create().with_window(&w).build()?
    } else {
        let displays = c.displays();
        let index = args.screen.unwrap_or_else(|| {
            displays
                .iter()
                .position(|d| d.frame().origin.x == 0. && d.frame().origin.y == 0.)
                .unwrap_or(0)
        });
        SCContentFilter::create()
            .with_display(displays.get(index).context("unknown display")?)
            .with_excluding_windows(&[])
            .build()?
    };
    let info = SCShareableContentInfo::for_filter(&filter).context("missing content dimensions")?;
    let scale = f64::from(info.point_pixel_scale());
    let (w, h) = info.pixel_size();
    let config = SCStreamConfiguration::new().with_width(w).with_height(h);
    let cg = SCScreenshotManager::capture_image(&filter, &config)
        .context("allow Screen Recording and restart the terminal")?;
    let img = RgbaImage::from_raw(
        cg.width().try_into()?,
        cg.height().try_into()?,
        cg.rgba_data()?,
    )
    .context("invalid captured image")?;
    Ok((
        if let Some(s) = &args.region {
            crop(
                img,
                numbers::<4>(s)?.map(|v| (f64::from(v) * scale).round() as u32),
            )?
        } else {
            img
        },
        scale,
    ))
}
