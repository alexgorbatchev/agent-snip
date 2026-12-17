use super::*;
use screencapturekit::{
    prelude::*,
    screenshot_manager::{CGImageExt, SCScreenshotManager},
    shareable_content::SCShareableContentInfo,
};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGMainDisplayID() -> u32;
}

fn content() -> Result<SCShareableContent> {
    // SAFETY: Core Graphics exposes a read-only permission query with no arguments.
    let allowed = unsafe { CGPreflightScreenCaptureAccess() };
    ensure!(
        allowed,
        "Screen Recording permission is required. On an interactive Mac, grant access in System Settings > Privacy & Security > Screen & System Audio Recording, then restart the calling app."
    );
    SCShareableContent::get().context("could not list shareable windows and displays")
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
        // A window filter asks the window server which displays the window
        // spans, which aborts in a process that never connected to it. Any
        // Core Graphics display query opens that connection.
        // SAFETY: a read-only query with no arguments.
        unsafe { CGMainDisplayID() };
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
    let config = SCStreamConfiguration::new()
        .with_width(w)
        .with_height(h)
        .with_shows_cursor(args.cursor);
    let cg = SCScreenshotManager::capture_image(&filter, &config)
        .context("could not capture screenshot")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_listing_reports_missing_screen_recording_permission() {
        // SAFETY: The permission query takes no arguments and does not prompt.
        if unsafe { CGPreflightScreenCaptureAccess() } {
            return;
        }
        let error = windows().err().expect("window listing should fail");
        assert!(
            error
                .to_string()
                .starts_with("Screen Recording permission is required.")
        );
    }
}
