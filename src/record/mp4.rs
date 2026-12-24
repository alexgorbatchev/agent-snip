//! Read what a finished MP4 file really contains.
use super::*;
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug, PartialEq)]
pub struct Facts {
    pub width: u32,
    pub height: u32,
    /// Zero when the only frame has no successor.
    pub duration: f64,
    pub frames: u64,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}
/// The content of each box of one kind, directly inside `data`.
fn boxes<'a>(mut data: &'a [u8], kind: &'a [u8; 4]) -> impl Iterator<Item = &'a [u8]> {
    std::iter::from_fn(move || {
        while let Some(size) = u32_at(data, 0) {
            let (body, end) = match size {
                0 => (8, data.len()),
                1 => (16, u64_at(data, 8)?.try_into().ok()?),
                n => (8, n as usize),
            };
            let content = data.get(body..end)?;
            let found = &data[4..8] == kind;
            data = &data[end..];
            if found {
                return Some(content);
            }
        }
        None
    })
}
fn video(track: &[u8]) -> Option<Facts> {
    let media = boxes(track, b"mdia").next()?;
    if boxes(media, b"hdlr").next()?.get(8..12)? != b"vide" {
        return None;
    }
    let header = boxes(media, b"mdhd").next()?;
    let (timescale, length) = if header.first()? == &1 {
        (u32_at(header, 20)?, u64_at(header, 24)?)
    } else {
        (u32_at(header, 12)?, u32_at(header, 16)?.into())
    };
    let table = boxes(media, b"minf")
        .next()
        .and_then(|info| boxes(info, b"stbl").next())?;
    // The first sample entry starts after the version and entry count.
    let size = u32_at(boxes(table, b"stsd").next()?, 8 + 32)?;
    let times = boxes(table, b"stts").next()?;
    let frames = times
        .get(8..)?
        .as_chunks::<8>()
        .0
        .iter()
        .filter_map(|entry| u32_at(entry, 0))
        .map(u64::from)
        .sum();
    (timescale > 0 && frames > 0).then(|| Facts {
        width: size >> 16,
        height: size & 0xffff,
        duration: length as f64 / f64::from(timescale),
        frames,
    })
}
pub fn inspect(path: &Path) -> Result<Facts> {
    let mut file = std::fs::File::open(path)?;
    let end = file.metadata()?.len();
    let mut at = 0;
    while at < end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        let read = file.by_ref().take(16).read(&mut head)?;
        ensure!(read >= 8, "truncated MP4");
        let (body, size) = match u32_at(&head, 0).unwrap_or_default() {
            0 => (8, end - at),
            1 => (16, u64_at(&head, 8).unwrap_or_default()),
            n => (8, n.into()),
        };
        ensure!(size >= body && size <= end - at, "truncated MP4");
        if &head[4..8] == b"moov" {
            ensure!(size < 1 << 28, "MP4 index too large");
            let mut index = vec![0; (size - body) as usize];
            file.seek(SeekFrom::Start(at + body))?;
            file.read_exact(&mut index)?;
            return boxes(&index, b"trak")
                .find_map(video)
                .context("MP4 has no video");
        }
        at += size;
    }
    anyhow::bail!("MP4 has no index")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "tests/fixtures/motion.mp4";

    #[test]
    fn inspects_size_duration_and_frames() {
        assert_eq!(
            inspect(Path::new(SAMPLE)).unwrap(),
            Facts {
                width: 64,
                height: 48,
                duration: 1.,
                frames: 30,
            }
        );
    }

    #[test]
    fn accepts_a_still_screen_recorded_as_one_frame() {
        let mut bytes = std::fs::read(SAMPLE).unwrap();
        let header = bytes.windows(4).position(|w| w == b"mdhd").unwrap() + 4;
        bytes[header + 16..header + 20].fill(0);
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), &bytes).unwrap();
        assert_eq!(inspect(file.path()).unwrap().duration, 0.);
    }

    #[test]
    fn rejects_damaged_files_without_panicking() {
        let bytes = std::fs::read(SAMPLE).unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        // The index comes first in this file; any cut before its end must fail.
        let moov = bytes.windows(4).position(|w| w == b"moov").unwrap() - 4;
        let index = moov + u32_at(&bytes, moov).unwrap() as usize;
        for end in (0..index).step_by(7) {
            std::fs::write(file.path(), &bytes[..end]).unwrap();
            assert!(inspect(file.path()).is_err(), "{end}");
        }
    }
}
