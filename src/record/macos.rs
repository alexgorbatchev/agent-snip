//! Record with ScreenCaptureKit and encode with AVFoundation.
use super::*;
use capture::macos::Source;
use objc2::{Message, rc::Retained, runtime::AnyObject};
use objc2_av_foundation::*;
use objc2_core_media::CMTime;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferPool,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use screencapturekit::{
    cv::CVPixelBuffer as Captured, prelude::*, stream::delegate_trait::StreamCallbacks,
};
use std::ptr::NonNull;

type Buffer = objc2_core_foundation::CFRetained<CVPixelBuffer>;

enum Event {
    Frame(f64, Captured),
    Stopped(String),
}

pub fn record(job: &Job, args: &Record, frames: u64, output: &Path) -> Result<Recorded> {
    let source = Source::open(&args.target)?;
    let [left, top, width, height] = source.region(&args.target)?;
    let area = select(args.area.as_deref(), width, height)?;
    let crop = [left + area[0], top + area[1], area[2], area[3]];
    let mut writer = Writer::start(crop, args.fps, output)?;

    // A limit at exactly the display's rate makes macOS drop frames that come a
    // moment early. The timeline picks the right ones from a faster stream.
    let interval = screencapturekit::cm::CMTime::new(1, args.fps as i32 * 2);
    let config = source
        .configuration(args.cursor)
        .with_pixel_format(PixelFormat::BGRA)
        .with_color_space_name("kCGColorSpaceSRGB")?
        .with_minimum_frame_interval(&interval)
        .with_queue_depth(8);
    let (send, events) = mpsc::channel();
    let stopped = send.clone();
    let delegate = StreamCallbacks::new().on_error(move |error| {
        let _ = stopped.send(Event::Stopped(error.to_string()));
    });
    let mut stream = SCStream::new_with_delegate(&source.filter, &config, delegate)?;
    stream.add_output_handler(
        move |sample: CMSampleBuffer, _: SCStreamOutputType| {
            if sample.frame_status().is_some_and(|s| s.has_content())
                && let Some(time) = sample.presentation_timestamp().as_seconds()
                && let Some(buffer) = sample.pixel_buffer()
            {
                let _ = send.send(Event::Frame(time, buffer));
            }
        },
        SCStreamOutputType::Screen,
    )?;
    stream
        .start_capture()
        .context("could not start recording")?;
    let result = encode(job, &mut writer, &events, frames, args);
    let _ = stream.stop_capture();
    result?;
    writer.finish(frames)?;
    Ok(Recorded {
        scale: source.scale,
        area,
        missed: None,
    })
}

fn encode(
    job: &Job,
    writer: &mut Writer,
    events: &mpsc::Receiver<Event>,
    frames: u64,
    args: &Record,
) -> Result<()> {
    let mut timeline = Timeline::<Buffer>::new(frames);
    // The first frame's display time, and when it arrived here.
    let mut origin: Option<(f64, Instant)> = None;
    let opened = Instant::now();
    loop {
        job.check()?;
        if let Some((_, arrived)) = origin {
            // Unchanged content sends no frames, so the clock moves the video on.
            // The margin lets frames that were shown in time still arrive.
            let passed = arrived.elapsed().as_secs_f64() - 0.1;
            let until = (passed * f64::from(args.fps)).max(0.) as u64;
            if let Some((buffer, count)) = timeline.hold(until) {
                writer.append(job, buffer, count)?;
            }
        } else {
            ensure!(
                opened.elapsed() < Duration::from_secs(10),
                "macOS delivered no picture of the target"
            );
        }
        match events.recv_timeout(POLL) {
            Ok(Event::Frame(time, captured)) => {
                let (start, _) = *origin.get_or_insert((time, Instant::now()));
                let slot = ((time - start) * f64::from(args.fps)).round().max(0.) as u64;
                if slot >= frames {
                    break;
                }
                if let Some((buffer, count)) = timeline.push(slot, writer.copy(&captured)?) {
                    writer.append(job, &buffer, count)?;
                }
            }
            Ok(Event::Stopped(error)) => anyhow::bail!("macOS stopped the recording: {error}"),
            Err(RecvTimeoutError::Timeout) => {
                // Every frame that arrived in time is handled by now.
                if origin.is_some_and(|(_, arrived)| {
                    arrived.elapsed().as_secs_f64() > args.duration + 0.1
                }) {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => anyhow::bail!("the recording stream ended"),
        }
    }
    if let Some((buffer, count)) = timeline.finish() {
        writer.append(job, &buffer, count)?;
    }
    Ok(())
}

struct Writer {
    writer: Retained<AVAssetWriter>,
    input: Retained<AVAssetWriterInput>,
    adaptor: Retained<AVAssetWriterInputPixelBufferAdaptor>,
    crop: [usize; 4],
    fps: i32,
    written: i64,
}

fn number(n: u32) -> Retained<AnyObject> {
    Retained::into_super(Retained::into_super(Retained::into_super(
        NSNumber::new_u32(n),
    )))
}
fn dictionary(
    entries: &[(Option<&NSString>, Retained<AnyObject>)],
) -> Result<Retained<NSDictionary<NSString, AnyObject>>> {
    let keys = entries
        .iter()
        .map(|(key, _)| key.context("AVFoundation setting unavailable"))
        .collect::<Result<Vec<_>>>()?;
    let values: Vec<&AnyObject> = entries.iter().map(|(_, value)| &**value).collect();
    Ok(NSDictionary::from_slices(&keys, &values))
}
fn text(value: Option<&NSString>) -> Result<Retained<AnyObject>> {
    let value = value.context("AVFoundation setting unavailable")?;
    Ok(Retained::into_super(Retained::into_super(value.retain())))
}

impl Writer {
    fn start([x, y, w, h]: [u32; 4], fps: u32, output: &Path) -> Result<Self> {
        let (width, height) = (even(w), even(h));
        let path = output.to_str().context("temporary path is not UTF-8")?;
        // Enough for sharp text in motion; still content uses far less.
        let bits = (u64::from(width) * u64::from(height) * u64::from(fps) * 3 / 20)
            .clamp(4_000_000, 120_000_000) as u32;
        // SAFETY: the settings hold the documented value type for every key, and
        // the objects are used from this thread only.
        unsafe {
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(
                &NSURL::fileURLWithPath(&NSString::from_str(path)),
                AVFileTypeMPEG4.context("MPEG-4 writing unavailable")?,
            )
            .map_err(|e| anyhow::anyhow!("could not create the video: {e}"))?;
            writer.setShouldOptimizeForNetworkUse(true);
            let color = dictionary(&[
                (
                    AVVideoColorPrimariesKey,
                    text(AVVideoColorPrimaries_ITU_R_709_2)?,
                ),
                (
                    AVVideoTransferFunctionKey,
                    text(AVVideoTransferFunction_ITU_R_709_2)?,
                ),
                (AVVideoYCbCrMatrixKey, text(AVVideoYCbCrMatrix_ITU_R_709_2)?),
            ])?;
            let compression = dictionary(&[
                (AVVideoAverageBitRateKey, number(bits)),
                (AVVideoMaxKeyFrameIntervalKey, number(fps * 2)),
                (AVVideoAllowFrameReorderingKey, number(0)),
                (AVVideoExpectedSourceFrameRateKey, number(fps)),
            ])?;
            let settings = dictionary(&[
                (AVVideoCodecKey, text(AVVideoCodecTypeH264)?),
                (AVVideoWidthKey, number(width)),
                (AVVideoHeightKey, number(height)),
                (
                    AVVideoColorPropertiesKey,
                    Retained::into_super(Retained::into_super(color)),
                ),
                (
                    AVVideoCompressionPropertiesKey,
                    Retained::into_super(Retained::into_super(compression)),
                ),
            ])?;
            let media = AVMediaTypeVideo.context("video writing unavailable")?;
            ensure!(
                writer.canApplyOutputSettings_forMediaType(Some(&settings), media),
                "this Mac cannot encode {width} × {height} px video; record a part of the target with --box"
            );
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(
                media,
                Some(&settings),
            );
            input.setExpectsMediaDataInRealTime(true);
            input.setMediaTimeScale(fps as i32 * 1000);
            let key = |k: &objc2_core_foundation::CFString| NSString::from_str(&k.to_string());
            let (format, wide, high) = (
                key(kCVPixelBufferPixelFormatTypeKey),
                key(kCVPixelBufferWidthKey),
                key(kCVPixelBufferHeightKey),
            );
            let attributes = dictionary(&[
                (Some(&format), number(kCVPixelFormatType_32BGRA)),
                (Some(&wide), number(width)),
                (Some(&high), number(height)),
            ])?;
            let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, Some(&attributes));
            writer.addInput(&input);
            let this = Self {
                writer,
                input,
                adaptor,
                crop: [x, y, w, h].map(|n| n as usize),
                fps: fps as i32,
                written: 0,
            };
            ensure!(this.writer.startWriting(), this.failure());
            this.writer
                .startSessionAtSourceTime(CMTime::new(0, this.fps));
            Ok(this)
        }
    }
    fn failure(&self) -> String {
        // SAFETY: a read-only query on the thread that owns the writer.
        match unsafe { self.writer.error() } {
            Some(error) => format!("could not encode the video: {error}"),
            None => "could not encode the video".into(),
        }
    }
    /// Copy the recorded part, so the system gets its own buffer back at once.
    fn copy(&self, captured: &Captured) -> Result<Buffer> {
        let [x, y, w, h] = self.crop;
        let from = captured
            .lock_read_only()
            .map_err(|code| anyhow::anyhow!("could not read a frame ({code})"))?;
        ensure!(
            x + w <= from.width() && y + h <= from.height(),
            "macOS delivered a frame of the wrong size"
        );
        let from_stride = from.bytes_per_row();
        // SAFETY: the pool belongs to a started writer and hands out a retained
        // buffer. Both buffers stay locked while their rows are copied, and each
        // copy stays inside the checked width and height.
        unsafe {
            let pool = self
                .adaptor
                .pixelBufferPool()
                .with_context(|| self.failure())?;
            let mut buffer = std::ptr::null_mut();
            let code =
                CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut buffer));
            let buffer =
                NonNull::new(buffer).with_context(|| format!("no memory for a frame ({code})"))?;
            let buffer = Buffer::from_raw(buffer);
            let code = CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
            ensure!(code == 0, "could not write a frame ({code})");
            let to = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
            let to_stride = CVPixelBufferGetBytesPerRow(&buffer);
            let (wide, high) = (even(w as u32) as usize, even(h as u32) as usize);
            for row in 0..high {
                let source = from
                    .base_address()
                    .add((y + row.min(h - 1)) * from_stride + x * 4);
                let target = to.add(row * to_stride);
                std::ptr::copy_nonoverlapping(source, target, w * 4);
                if wide > w {
                    std::ptr::copy_nonoverlapping(source.add((w - 1) * 4), target.add(w * 4), 4);
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
            Ok(buffer)
        }
    }
    fn append(&mut self, job: &Job, buffer: &CVPixelBuffer, count: u64) -> Result<()> {
        for _ in 0..count {
            // SAFETY: the writer is started and its input accepts this format.
            unsafe {
                while !self.input.isReadyForMoreMediaData() {
                    job.check()?;
                    ensure!(self.writer.error().is_none(), self.failure());
                    std::thread::sleep(Duration::from_millis(1));
                }
                let time = CMTime::new(self.written, self.fps);
                ensure!(
                    self.adaptor
                        .appendPixelBuffer_withPresentationTime(buffer, time),
                    self.failure()
                );
            }
            self.written += 1;
        }
        Ok(())
    }
    fn finish(self, frames: u64) -> Result<()> {
        // SAFETY: every frame was appended, and nothing uses the writer after.
        unsafe {
            self.input.markAsFinished();
            self.writer
                .endSessionAtSourceTime(CMTime::new(frames as i64, self.fps));
            // The recorder has its own thread, so waiting here is the point.
            #[expect(deprecated)]
            let done = self.writer.finishWriting();
            ensure!(done, self.failure());
        }
        Ok(())
    }
}
