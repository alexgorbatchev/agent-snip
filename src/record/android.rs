//! Record a device over adb with Android's own `screenrecord`.
use super::*;
use capture::adb;

/// Android's recorder refuses a longer limit.
const LONGEST: f64 = 180.;

/// `screenrecord` needs a seekable file, so the video is briefly on the device.
/// Once the recorder has opened it, the shell opens it too and deletes its
/// name: the storage is freed when both end, whatever ends them. adbd sends the
/// shell a hangup when the connection drops, which stops the recorder. A
/// recorder that is still starting misses the first request and can create its
/// file late, so the name is deleted only after the recorder has ended.
fn script(token: &str, seconds: u32) -> String {
    format!(
        "f=/data/local/tmp/agent-snip-{token}.mp4
p=
stop() {{
  trap '' HUP INT TERM PIPE
  if [ -n \"$p\" ]; then
    n=0
    while [ $n -lt 20 ] && kill -INT $p 2>/dev/null; do sleep 0.1; n=$((n+1)); done
    kill -KILL $p 2>/dev/null
    wait $p
  fi
  rm -f $f
  exit 1
}}
trap stop HUP INT TERM PIPE
screenrecord --time-limit {seconds} $f >&2 &
p=$!
while [ ! -s $f ] && kill -0 $p 2>/dev/null; do sleep 0.05; done
[ -s $f ] || {{ wait $p; rm -f $f; exit 1; }}
exec 9<$f
rm -f $f
wait $p || exit 1
cat <&9"
    )
}

pub fn record(
    job: &Job,
    serial: &str,
    args: &Record,
    frames: u64,
    output: &Path,
) -> Result<Recorded> {
    ffmpeg::find(job)?;
    // A screenshot gives the size in the current rotation, reports connection
    // problems, and lets a wrong box fail before the recording starts.
    let (image, scale) = adb::shot(serial, |command| job.output(command))?;
    let (width, height) = (image.width() & !1, image.height() & !1);
    let area = select(args.area.as_deref(), width, height)?;
    job.check()?;

    let token: String = output
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    // The limit counts from before the first frame, so leave room to trim.
    let seconds = (args.duration.ceil() + 1.).min(LONGEST) as u32;
    let device = output.with_file_name("device.mp4");
    let log = output.with_file_name("device.log");
    let child = adb::command(serial)
        .args(["shell", "-T", &script(&token, seconds)])
        .stdin(Stdio::null())
        .stdout(File::create(&device)?)
        .stderr(File::create(&log)?)
        .spawn()
        .map_err(adb::not_started)?;
    let status = job.wait(&mut Running(child))?;
    if !status.success() {
        let detail = std::fs::read(&log).unwrap_or_default();
        let detail = String::from_utf8_lossy(&detail);
        return Err(adb::failure(serial, "screenrecord", detail.trim(), status));
    }
    let facts = mp4::inspect(&device).context("adb screenrecord returned an unreadable video")?;
    ensure!(
        (facts.width, facts.height) == (width, height),
        "the device recorded {} × {} px instead of its full {width} × {height} px; its encoder cannot handle that size, or the screen changed as recording started",
        facts.width,
        facts.height
    );
    ffmpeg::convert(job, &device, area, args.fps, frames, output)?;
    Ok(Recorded {
        scale,
        area,
        missed: None,
    })
}
