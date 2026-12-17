use super::*;
mod adb;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod outputs;
#[cfg(target_os = "linux")]
pub use linux::windows;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::windows;

pub fn shot(args: &Capture) -> Result<(RgbaImage, f64)> {
    if let Some(serial) = &args.adb {
        ensure!(!args.cursor, "--cursor is not supported with --adb capture");
        let serial = (!serial.is_empty()).then_some(serial.as_str());
        return adb::shot(serial);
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
fn matches(c: &Capture, w: &WindowInfo) -> bool {
    Some(w.id) == c.window
        || c.app
            .as_ref()
            .is_some_and(|s| s.eq_ignore_ascii_case(&w.app))
}
fn crop(img: RgbaImage, coords: [u32; 4]) -> Result<RgbaImage> {
    let [x, y, w, h] = coords;
    ensure!(
        w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|n| n <= img.width())
            && y.checked_add(h).is_some_and(|n| n <= img.height()),
        "region outside captured output"
    );
    Ok(imageops::crop_imm(&img, x, y, w, h).to_image())
}
