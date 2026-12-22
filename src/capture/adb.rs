use super::*;
use image::{DynamicImage, ImageDecoder};
use std::io::Cursor;
use std::process::Command;

pub fn shot(serial: Option<&str>) -> Result<(RgbaImage, f64)> {
    let mut cmd = Command::new("adb");
    if let Some(serial) = serial {
        cmd.args(["-s", serial]);
    }
    // exec-out mixes device warnings (e.g. multiple displays) into the PNG.
    // A non-PTY shell keeps stdout binary and routes diagnostics to stderr.
    cmd.args(["shell", "-T", "screencap", "-p"]);
    let output = cmd.output().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            anyhow::anyhow!(
                "adb not found on PATH; install Android platform-tools and ensure adb is on PATH"
            )
        } else {
            anyhow::Error::new(err).context("failed to execute adb")
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = match stderr.trim() {
            // A disconnect can leave a partial PNG on stdout. Its signature isn't UTF-8.
            "" => std::str::from_utf8(&output.stdout)
                .unwrap_or_default()
                .trim(),
            message => message,
        };
        let lower = detail.to_ascii_lowercase();
        if lower.contains("more than one device") {
            anyhow::bail!(
                "multiple adb devices attached; pass a serial with --adb <SERIAL> (see `adb devices`)"
            );
        }
        if lower.contains("no devices/emulators found")
            || (lower.contains("device") && lower.contains("not found"))
        {
            if let Some(serial) = serial {
                anyhow::bail!("adb device '{serial}' not found; check `adb devices`");
            }
            anyhow::bail!(
                "no adb device connected; connect an Android device or emulator and verify with `adb devices`"
            );
        }
        if detail.is_empty() {
            anyhow::bail!("adb screencap failed with {}", output.status);
        }
        anyhow::bail!("adb screencap failed: {detail}");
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
