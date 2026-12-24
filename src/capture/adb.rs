use super::*;
use image::{DynamicImage, ImageDecoder};
use std::io::Cursor;
use std::process::{Command, ExitStatus, Output};

/// An adb command for the chosen device. An empty serial means the only one.
pub fn command(serial: &str) -> Command {
    let mut cmd = Command::new("adb");
    if !serial.is_empty() {
        cmd.args(["-s", serial]);
    }
    cmd
}
pub fn not_started(err: std::io::Error) -> anyhow::Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        anyhow::anyhow!(
            "adb not found on PATH; install Android platform-tools and ensure adb is on PATH"
        )
    } else {
        anyhow::Error::new(err).context("failed to execute adb")
    }
}
/// Explain a failed device command from its diagnostic.
pub fn failure(serial: &str, tool: &str, detail: &str, status: ExitStatus) -> anyhow::Error {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("more than one device") {
        return anyhow::anyhow!(
            "multiple adb devices attached; pass a serial with --adb <SERIAL> (see `adb devices`)"
        );
    }
    if lower.contains("no devices/emulators found")
        || (lower.contains("device") && lower.contains("not found"))
    {
        if !serial.is_empty() {
            return anyhow::anyhow!("adb device '{serial}' not found; check `adb devices`");
        }
        return anyhow::anyhow!(
            "no adb device connected; connect an Android device or emulator and verify with `adb devices`"
        );
    }
    if detail.is_empty() {
        return anyhow::anyhow!("adb {tool} failed with {status}");
    }
    anyhow::anyhow!("adb {tool} failed: {detail}")
}
/// Take a screenshot, running the adb command with `run`.
pub fn shot(
    serial: &str,
    run: impl FnOnce(&mut Command) -> std::io::Result<Output>,
) -> Result<(RgbaImage, f64)> {
    // exec-out mixes device warnings (e.g. multiple displays) into the PNG.
    // A non-PTY shell keeps stdout binary and routes diagnostics to stderr.
    let output =
        run(command(serial).args(["shell", "-T", "screencap", "-p"])).map_err(not_started)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = match stderr.trim() {
            // A disconnect can leave a partial PNG on stdout. Its signature isn't UTF-8.
            "" => std::str::from_utf8(&output.stdout)
                .unwrap_or_default()
                .trim(),
            message => message,
        };
        return Err(failure(serial, "screencap", detail, output.status));
    }
    ensure!(
        !output.stdout.is_empty(),
        "adb screencap returned empty output"
    );
    let reader = image::ImageReader::new(Cursor::new(&output.stdout)).with_guessed_format()?;
    ensure!(
        reader.format() == Some(image::ImageFormat::Png),
        "adb screencap returned non-PNG output"
    );
    let decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    sized(w, h)?;
    let img = DynamicImage::from_decoder(decoder)?.into_rgba8();
    Ok((img, 1.0))
}
