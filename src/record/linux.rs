//! Record X11 and wlroots desktops by capturing a frame for every slot.
use super::*;
use capture::linux::Source;

pub fn record(job: &Job, args: &Record, frames: u64, output: &Path) -> Result<Recorded> {
    ffmpeg::find(job)?;
    let mut source = Source::open(&args.target, args.cursor)?;
    source.prepare()?;
    let (first, _) = source.grab()?;
    let area = select(args.area.as_deref(), first.width(), first.height())?;
    source.narrow(area);
    let (first, scale) = source.grab()?;
    let size = first.dimensions();
    let mut encoder = ffmpeg::Encoder::start(size.0, size.1, args.fps, frames, output)?;
    let mut timeline = Timeline::new(frames);
    timeline.push(0, first);
    let started = Instant::now();
    let fps = f64::from(args.fps);
    let (mut slot, mut missed) = (0, 0);
    loop {
        // A slow capture skips the slots it overran; the previous frame fills
        // them, so the video keeps real time.
        let next = ((started.elapsed().as_secs_f64() * fps) as u64).max(slot + 1);
        missed += next.min(frames) - slot - 1;
        if next >= frames {
            break;
        }
        slot = next;
        let due = started + Duration::from_secs_f64(slot as f64 / fps);
        while let Some(rest) = due.checked_duration_since(Instant::now()) {
            job.check()?;
            std::thread::sleep(rest.min(POLL));
        }
        job.check()?;
        let (image, _) = source.grab()?;
        ensure!(
            image.dimensions() == size,
            "the display changed size during the recording"
        );
        if let Some((image, count)) = timeline.push(slot, image) {
            encoder.push(job, image, count)?;
        }
    }
    if let Some((image, count)) = timeline.finish() {
        encoder.push(job, image, count)?;
    }
    encoder.finish(job)?;
    Ok(Recorded {
        scale,
        area,
        missed: Some(missed),
    })
}
