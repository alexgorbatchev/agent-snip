//! Bounded screen recordings, written as constant frame rate H.264 MP4 files.
use super::*;
use std::{
    fs::File,
    io::{Read, Seek},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};
mod android;
mod ffmpeg;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod mp4;

const POLL: Duration = Duration::from_millis(20);

/// Facts the finished file can't tell.
struct Recorded {
    scale: f64,
    /// Recorded part of the target in source pixels.
    area: [u32; 4],
    /// Frames the recorder could not take in time, when it can tell.
    missed: Option<u64>,
}

/// The rectangle to record inside a target of the given pixel size.
fn select(area: Option<&str>, width: u32, height: u32) -> Result<[u32; 4]> {
    let Some(area) = area else {
        return Ok([0, 0, width, height]);
    };
    let area = numbers(area).context("invalid --box")?;
    ensure!(
        fits(area, width, height),
        "--box {},{},{},{} is outside the {width} × {height} px target",
        area[0],
        area[1],
        area[2],
        area[3]
    );
    Ok(area)
}

/// H.264 stores color for pairs of pixels, so odd sizes grow by one pixel.
fn even(n: u32) -> u32 {
    n.next_multiple_of(2)
}

/// Assigns frames that arrive at irregular times to the slots of a constant
/// frame rate. Each frame stays until the next one replaces it.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), expect(dead_code))]
struct Timeline<T> {
    total: u64,
    pending: Option<(u64, T)>,
}
impl<T> Timeline<T> {
    fn new(total: u64) -> Self {
        Self {
            total,
            pending: None,
        }
    }
    /// Returns the replaced frame and how many slots it covers.
    fn push(&mut self, slot: u64, item: T) -> Option<(T, u64)> {
        let Some((at, old)) = self.pending.take() else {
            self.pending = Some((0, item));
            return None;
        };
        if slot >= self.total {
            self.pending = Some((at, old));
            None
        } else if slot > at {
            self.pending = Some((slot, item));
            Some((old, slot - at))
        } else {
            self.pending = Some((at, item));
            None
        }
    }
    /// Lets the pending frame cover the slots before `until`, so that a long
    /// still period is written as it passes and not all at its end.
    #[cfg(any(target_os = "macos", test))]
    fn hold(&mut self, until: u64) -> Option<(&T, u64)> {
        let (at, item) = self.pending.as_mut()?;
        let count = until.min(self.total).checked_sub(*at).filter(|n| *n > 0)?;
        *at += count;
        Some((item, count))
    }
    fn finish(self) -> Option<(T, u64)> {
        self.pending.map(|(at, item)| (item, self.total - at))
    }
}

/// A child process that never outlives its owner.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Cancellation shared with the recording thread.
#[derive(Default)]
struct Job(AtomicBool);
impl Job {
    fn check(&self) -> Result<()> {
        ensure!(!self.0.load(Ordering::Relaxed), "recording cancelled");
        Ok(())
    }
    fn wait(&self, child: &mut Running) -> Result<ExitStatus> {
        loop {
            if let Some(status) = child.0.try_wait()? {
                return Ok(status);
            }
            self.check()?;
            std::thread::sleep(POLL);
        }
    }
    /// Like `Command::output`, but ends the process when the job is cancelled.
    fn output(&self, command: &mut Command) -> std::io::Result<Output> {
        let (mut stdout, mut stderr) = (tempfile::tempfile()?, tempfile::tempfile()?);
        let mut child = Running(
            command
                .stdin(Stdio::null())
                .stdout(stdout.try_clone()?)
                .stderr(stderr.try_clone()?)
                .spawn()?,
        );
        let status = self.wait(&mut child).map_err(std::io::Error::other)?;
        let read = |file: &mut File| {
            let mut data = vec![];
            file.rewind()?;
            file.read_to_end(&mut data)?;
            std::io::Result::Ok(data)
        };
        Ok(Output {
            status,
            stdout: read(&mut stdout)?,
            stderr: read(&mut stderr)?,
        })
    }
}

/// Run a recorder on its own thread, so that neither a signal nor a stuck
/// system call can keep the command from ending.
fn supervise<T: Send + 'static>(
    interrupted: &AtomicBool,
    limit: Duration,
    work: impl FnOnce(&Job) -> Result<T> + Send + 'static,
) -> Result<T> {
    let started = Instant::now();
    let job = Arc::new(Job::default());
    let shared = job.clone();
    let (send, results) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(work(&shared));
    });
    const INTERRUPTED: &str = "recording interrupted; no video was saved";
    let reason = loop {
        match results.recv_timeout(POLL) {
            // Ctrl+C reaches helper processes too, so their failure can come first.
            Ok(Err(_)) if interrupted.load(Ordering::Relaxed) => break INTERRUPTED.to_owned(),
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => anyhow::bail!("the recorder crashed"),
            Err(RecvTimeoutError::Timeout) if interrupted.load(Ordering::Relaxed) => {
                break INTERRUPTED.to_owned();
            }
            Err(RecvTimeoutError::Timeout) if started.elapsed() > limit => {
                break format!(
                    "recording did not finish within {} s; no video was saved",
                    limit.as_secs()
                );
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    job.0.store(true, Ordering::Relaxed);
    // Give the thread time to stop its own recorder and helper processes.
    let _ = results.recv_timeout(Duration::from_secs(3));
    anyhow::bail!(reason)
}

/// Whether the caller, such as `nohup`, asked to ignore hangups.
fn ignores_hangup() -> bool {
    // SAFETY: a null new action only queries; the old one is written in full
    // when the call succeeds, and all-zero bytes are a valid value for it.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGHUP, std::ptr::null(), &mut current) == 0
            && current.sa_sigaction == libc::SIG_IGN
    }
}

fn watch_signals() -> Result<Arc<AtomicBool>> {
    use signal_hook::{
        consts::{SIGHUP, SIGINT, SIGTERM},
        flag,
    };
    let interrupted = Arc::new(AtomicBool::new(false));
    // Later signals change nothing: supervision already ends within seconds, and
    // exiting sooner would leave unfinished files behind.
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        if signal == SIGHUP && ignores_hangup() {
            continue;
        }
        flag::register(signal, interrupted.clone())?;
    }
    Ok(interrupted)
}

pub fn record(args: Record) -> Result<Value> {
    if let Some(path) = &args.output {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mp4")),
            "recordings are MP4 files; use an output path that ends in .mp4"
        );
    }
    ensure!(
        !(args.cursor && args.target.adb.is_some()),
        "--cursor is not supported with --adb recording"
    );
    if let Some(area) = &args.area {
        numbers::<4>(area).context("invalid --box")?;
    }
    let interrupted = watch_signals()?;
    // Reserves the name, and removes the empty file again if recording fails.
    let (path, reserved) = match &args.output {
        Some(path) => (path.clone(), None),
        None => {
            let reserved = temp_output("recording-", ".mp4")?;
            (reserved.to_path_buf(), Some(reserved))
        }
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Everything written before the video is complete stays in here.
    let scratch = tempfile::Builder::new()
        .prefix(".agent-snip-")
        .tempdir_in(parent)
        .with_context(|| format!("cannot write to {}", path_text(parent)))?;
    let video = scratch.path().join("recording.mp4");
    let frames = ((args.duration * f64::from(args.fps)).round() as u64).max(1);
    let limit = Duration::from_secs_f64(60. + args.duration * 5.);
    let output = video.clone();
    let recorded = supervise(&interrupted, limit, move |job| {
        if let Some(serial) = &args.target.adb {
            return android::record(job, serial, &args, frames, &output);
        }
        #[cfg(target_os = "linux")]
        {
            linux::record(job, &args, frames, &output)
        }
        #[cfg(target_os = "macos")]
        {
            macos::record(job, &args, frames, &output)
        }
    })?;
    let facts = mp4::inspect(&video).context("the recorder wrote an unreadable video")?;
    ensure!(facts.duration > 0., "the recorder wrote an empty video");
    let bytes = std::fs::metadata(&video)?.len();
    std::fs::rename(&video, &path).with_context(|| format!("cannot write {}", path_text(&path)))?;
    if let Some(reserved) = reserved {
        reserved.keep()?;
    }
    let [_, _, w, h] = recorded.area;
    Ok(json!({
        "path": path_text(&path),
        "width": facts.width,
        "height": facts.height,
        "bytes": bytes,
        "duration": facts.duration,
        "fps": facts.frames as f64 / facts.duration,
        "frames": facts.frames,
        "missed_frames": recorded.missed,
        "format": "mp4",
        "codec": "h264",
        "scale": recorded.scale,
        "box": recorded.area,
        "padding": [facts.width.saturating_sub(w), facts.height.saturating_sub(h)],
    }))
}

pub fn summary(v: &Value) -> Option<String> {
    Some(format!(
        "{} × {} px  {} s  {} fps  {} B  {}",
        v["width"],
        v["height"],
        format_num(v["duration"].as_f64()?),
        format_num(v["fps"].as_f64()?),
        v["bytes"],
        v["path"].as_str()?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_fills_gaps_and_keeps_the_latest_frame_of_a_slot() {
        let mut t = Timeline::new(10);
        assert_eq!(t.push(3, "a"), None); // The first frame starts the video.
        assert_eq!(t.push(1, "b"), Some(("a", 1)));
        assert_eq!(t.push(1, "c"), None);
        assert_eq!(t.push(4, "d"), Some(("c", 3)));
        assert_eq!(t.push(10, "late"), None);
        assert_eq!(t.finish(), Some(("d", 6)));
        assert_eq!(Timeline::<u8>::new(3).finish(), None);
    }

    #[test]
    fn timeline_writes_a_still_period_as_it_passes() {
        let mut t = Timeline::new(10);
        assert_eq!(t.hold(4), None);
        t.push(0, "a");
        assert_eq!(t.hold(4), Some((&"a", 4)));
        assert_eq!(t.hold(4), None);
        // A frame for a slot that is already written shows from the next one.
        assert_eq!(t.push(3, "b"), None);
        assert_eq!(t.push(6, "c"), Some(("b", 2)));
        assert_eq!(t.hold(99), Some((&"c", 4)));
        assert_eq!(t.finish(), Some(("c", 0)));
    }

    #[test]
    fn select_defaults_to_the_target_and_rejects_boxes_outside_it() {
        assert_eq!(select(None, 30, 20).unwrap(), [0, 0, 30, 20]);
        assert_eq!(select(Some("5,6,25,14"), 30, 20).unwrap(), [5, 6, 25, 14]);
        for area in ["5,6,26,14", "0,0,0,5", "4294967295,0,2,2"] {
            let error = select(Some(area), 30, 20).unwrap_err().to_string();
            assert!(error.contains("outside the 30 × 20 px target"), "{error}");
        }
    }

    #[test]
    fn supervision_ends_stuck_interrupted_and_crashed_recorders() {
        let never = AtomicBool::new(false);
        let wait = |job: &Job| -> Result<()> {
            let mut child = Running(Command::new("sleep").arg("60").spawn()?);
            job.wait(&mut child).map(drop)
        };
        let started = Instant::now();
        let error = supervise(&never, Duration::from_millis(50), wait).unwrap_err();
        assert!(error.to_string().contains("did not finish within"));
        let error = supervise(&AtomicBool::new(true), Duration::from_secs(60), wait).unwrap_err();
        assert!(error.to_string().contains("interrupted"));
        assert!(started.elapsed() < Duration::from_secs(10));
        let crash = |_: &Job| -> Result<()> { std::panic::resume_unwind(Box::new(())) };
        let error = supervise(&never, Duration::from_secs(60), crash).unwrap_err();
        assert!(error.to_string().contains("crashed"));
        assert_eq!(
            supervise(&never, Duration::from_secs(60), |_| Ok(7)).unwrap(),
            7
        );
    }
}
