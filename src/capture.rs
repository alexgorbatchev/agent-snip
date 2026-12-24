use super::*;
pub mod adb;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
mod outputs;
#[cfg(target_os = "linux")]
pub use linux::windows;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::windows;

pub fn shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    if let Some(serial) = &args.target.adb {
        ensure!(!args.cursor, "--cursor is not supported with --adb capture");
        return adb::shot(serial, |command| command.output());
    }
    #[cfg(target_os = "linux")]
    {
        linux::shot(args)
    }
    #[cfg(target_os = "macos")]
    {
        macos::shot(args)
    }
}
#[derive(serde::Serialize)]
pub struct WindowInfo {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub frame: [i32; 4],
}
fn matches(c: &Target, w: &WindowInfo) -> bool {
    Some(w.id) == c.window
        || c.app
            .as_ref()
            .is_some_and(|s| s.eq_ignore_ascii_case(&w.app))
}
fn crop(img: RgbaImage, coords: [u32; 4]) -> Result<RgbaImage> {
    ensure!(
        fits(coords, img.width(), img.height()),
        "region outside captured output"
    );
    let [x, y, w, h] = coords;
    Ok(imageops::crop_imm(&img, x, y, w, h).to_image())
}
