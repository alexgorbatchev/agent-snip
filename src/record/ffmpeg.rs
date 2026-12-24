//! The external encoder for Linux desktops and Android recordings.
use super::*;
use std::{fs::File, process::Stdio};
#[cfg(target_os = "linux")]
use std::{
    io::Write,
    sync::mpsc::{SyncSender, TrySendError},
};

/// Fail before anything is recorded when the encoder is unavailable.
pub fn find() -> Result<()> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-encoders"])
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!(
                    "ffmpeg not found on PATH; install it to record Linux desktops and Android devices"
                )
            } else {
                anyhow::Error::new(err).context("failed to execute ffmpeg")
            }
        })?;
    ensure!(
        String::from_utf8_lossy(&output.stdout).contains(" libx264 "),
        "ffmpeg has no libx264 encoder; install a build that includes it"
    );
    Ok(())
}

/// Crop in RGB, where any pixel is a valid edge, then repeat the last row and
/// column of odd sizes and convert to the color format browsers read.
fn filter(area: Option<[u32; 4]>, width: u32, height: u32) -> String {
    let mut steps = vec![];
    let (right, bottom) = (even(width) - width, even(height) - height);
    if area.is_some() || right + bottom > 0 {
        steps.push("format=gbrp".to_owned());
    }
    if let Some([x, y, w, h]) = area {
        steps.push(format!("crop={w}:{h}:{x}:{y}"));
    }
    if right + bottom > 0 {
        steps.push(format!("pad={}:{}:0:0", even(width), even(height)));
        steps.push(format!(
            "fillborders=right={right}:bottom={bottom}:mode=smear"
        ));
    }
    steps.push("scale=out_color_matrix=bt709:out_range=tv,format=yuv420p".into());
    steps.join(",")
}

/// Encoder settings: a live recording must keep up with the screen, while a
/// finished one can take the time for a smaller file. x264 would otherwise use
/// more threads than cores, which stalls on a busy machine.
#[cfg(target_os = "linux")]
const LIVE: [&str; 6] = ["-preset", "ultrafast", "-crf", "16", "-threads", "8"];
const FINISHED: [&str; 6] = ["-preset", "veryfast", "-crf", "18", "-threads", "8"];

fn start(
    input: &[&str],
    filter: &str,
    quality: &[&str],
    frames: u64,
    output: &Path,
    stdin: Stdio,
) -> Result<Child> {
    let log = File::create(output.with_extension("log"))?;
    Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y"])
        .args(input)
        .args(["-map", "0:v:0", "-vf", filter])
        .args(["-frames:v", &frames.to_string()])
        .args(["-c:v", "libx264"])
        .args(quality)
        .args(["-color_range", "tv", "-colorspace", "bt709"])
        .args(["-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-movflags", "+faststart"])
        .arg(output)
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .context("failed to execute ffmpeg")
}
fn finished(status: ExitStatus, output: &Path) -> Result<()> {
    if status.success() {
        return Ok(());
    }
    let log = std::fs::read_to_string(output.with_extension("log")).unwrap_or_default();
    anyhow::bail!("ffmpeg failed with {status}: {}", log.trim())
}

/// Re-time a recording to a constant frame rate, holding the last frame.
pub fn convert(
    job: &Job,
    source: &Path,
    area: [u32; 4],
    fps: u32,
    frames: u64,
    output: &Path,
) -> Result<()> {
    let filter = format!(
        "setpts=PTS-STARTPTS,fps={fps}:eof_action=pass,tpad=stop=-1:stop_mode=clone,{}",
        filter(Some(area), area[2], area[3])
    );
    let source = source.to_str().context("temporary path is not UTF-8")?;
    let child = start(
        &["-i", source],
        &filter,
        &FINISHED,
        frames,
        output,
        Stdio::null(),
    )?;
    finished(job.wait(&mut Running(child))?, output)
}

/// Encodes raw frames as they are captured.
#[cfg(target_os = "linux")]
pub struct Encoder {
    child: Running,
    frames: SyncSender<(RgbaImage, u64)>,
    output: PathBuf,
}
#[cfg(target_os = "linux")]
impl Encoder {
    pub fn start(width: u32, height: u32, fps: u32, frames: u64, output: &Path) -> Result<Self> {
        let size = format!("{width}x{height}");
        let rate = fps.to_string();
        let mut child = Running(start(
            &[
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                &size,
                "-framerate",
                &rate,
                "-i",
                "pipe:0",
            ],
            &filter(None, width, height),
            &LIVE,
            frames,
            output,
            Stdio::piped(),
        )?);
        let mut stdin = child.0.stdin.take().context("ffmpeg has no input")?;
        // Fewer switches between the processes; a refusal only costs speed.
        let _ = rustix::pipe::fcntl_setpipe_size(&stdin, 1 << 20);
        // Bridge moments when the encoder is slow, within half a gigabyte.
        let size = u64::from(width) * u64::from(height) * 4;
        let waiting = ((512 << 20) / size).clamp(4, 240) as usize;
        let (send, queue) = mpsc::sync_channel::<(RgbaImage, u64)>(waiting);
        // Ends when the queue closes or ffmpeg goes away. A write error needs
        // no report of its own because ffmpeg's exit status explains it.
        std::thread::spawn(move || {
            for (image, count) in queue {
                for _ in 0..count {
                    if stdin.write_all(&image).is_err() {
                        return;
                    }
                }
            }
        });
        Ok(Self {
            child,
            frames: send,
            output: output.into(),
        })
    }
    /// Queue a frame for `count` slots, waiting while the encoder is behind.
    pub fn push(&mut self, job: &Job, image: RgbaImage, count: u64) -> Result<()> {
        let mut frame = (image, count);
        loop {
            match self.frames.try_send(frame) {
                Ok(()) => return Ok(()),
                Err(TrySendError::Full(back)) => frame = back,
                Err(TrySendError::Disconnected(_)) => {
                    finished(job.wait(&mut self.child)?, &self.output)?;
                    anyhow::bail!("ffmpeg stopped before the recording ended");
                }
            }
            job.check()?;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn finish(self, job: &Job) -> Result<()> {
        let Self {
            mut child,
            frames,
            output,
        } = self;
        drop(frames);
        finished(job.wait(&mut child)?, &output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_pads_only_odd_sizes() {
        let convert = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p";
        assert_eq!(filter(None, 64, 48), convert);
        assert_eq!(
            filter(Some([3, 5, 21, 12]), 21, 12),
            format!(
                "format=gbrp,crop=21:12:3:5,pad=22:12:0:0,fillborders=right=1:bottom=0:mode=smear,{convert}"
            )
        );
    }
}
