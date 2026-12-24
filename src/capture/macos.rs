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
/// What to capture, at its full pixel size.
pub struct Source {
    pub filter: SCContentFilter,
    pub scale: f64,
    pub width: u32,
    pub height: u32,
}
impl Source {
    pub fn open(target: &Target) -> Result<Self> {
        let c = content()?;
        let filter = if target.app.is_some() || target.window.is_some() {
            let w = c
                .windows()
                .into_iter()
                .find(|w| w.is_on_screen() && matches(target, &info(w)))
                .context("no matching visible window")?;
            // A window filter asks the window server which displays the window
            // spans, which aborts in a process that never connected to it. Any
            // Core Graphics display query opens that connection.
            // SAFETY: a read-only query with no arguments.
            unsafe { CGMainDisplayID() };
            SCContentFilter::create().with_window(&w).build()?
        } else {
            let displays = c.displays();
            let index = target.screen.unwrap_or_else(|| {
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
        let info =
            SCShareableContentInfo::for_filter(&filter).context("missing content dimensions")?;
        let (width, height) = info.pixel_size();
        Ok(Self {
            filter,
            scale: f64::from(info.point_pixel_scale()),
            width,
            height,
        })
    }
    /// The requested display region in pixels, or the whole picture.
    pub fn region(&self, target: &Target) -> Result<[u32; 4]> {
        let Some(region) = &target.region else {
            return Ok([0, 0, self.width, self.height]);
        };
        let region = numbers::<4>(region)?.map(|v| (f64::from(v) * self.scale).round() as u32);
        ensure!(
            fits(region, self.width, self.height),
            "region outside captured output"
        );
        Ok(region)
    }
    pub fn configuration(&self, cursor: bool) -> SCStreamConfiguration {
        SCStreamConfiguration::new()
            .with_width(self.width)
            .with_height(self.height)
            .with_shows_cursor(cursor)
    }
}
pub fn shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    let source = Source::open(&args.target)?;
    let region = source.region(&args.target)?;
    let cg = SCScreenshotManager::capture_image(&source.filter, &source.configuration(args.cursor))
        .context("could not capture screenshot")?;
    let img = RgbaImage::from_raw(
        cg.width().try_into()?,
        cg.height().try_into()?,
        cg.rgba_data()?,
    )
    .context("invalid captured image")?;
    Ok((crop(img, region)?, source.scale))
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
