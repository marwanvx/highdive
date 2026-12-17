use super::{Frame, Result, fresh};
use highdive_core::capture_stats::record;
use pipewire::{
    buffer::Buffer,
    spa::{
        buffer::{
            ChunkFlags, DataType,
            meta::{MetaHeader, MetaHeaderFlags},
        },
        param::video::{VideoFlags, VideoInfoRaw},
    },
};
use std::{io, os::fd::RawFd, time::Duration};

pub(super) fn now() -> io::Result<Duration> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time is writable and clock_gettime initializes it on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Duration::new(time.tv_sec as u64, time.tv_nsec as u32))
}

pub(super) fn read(
    buf: &mut Buffer<'_>,
    info: VideoInfoRaw,
    previous: Duration,
) -> Result<Option<Frame>> {
    let Some(header) = buf.find_meta::<MetaHeader>() else {
        record("timestamp_missing", Duration::ZERO);
        return Ok(None);
    };
    let timestamp = Duration::from_nanos(header.pts() as u64);
    let now = now()?;
    if header
        .flags()
        .intersects(MetaHeaderFlags::CORRUPTED | MetaHeaderFlags::GAP)
    {
        record("stream_corrupt", Duration::ZERO);
        return Ok(None);
    }
    if timestamp <= previous || timestamp > now {
        record("timestamp_invalid", Duration::ZERO);
        return Ok(None);
    }
    if !fresh(timestamp, now) {
        record("timestamp_stale", now - timestamp);
        return Ok(None);
    }
    let [data] = buf.datas_mut() else {
        return Err("expected one plane".into());
    };
    let chunk = data.chunk();
    if chunk.flags().contains(ChunkFlags::CORRUPTED) || chunk.size() == 0 {
        return Ok(None);
    }
    let offset = chunk.offset() as usize;
    let size = chunk.size() as usize;
    let stride = usize::try_from(chunk.stride())?;
    let width = info.size().width;
    let height = info.size().height;
    let copy = |bytes: &[u8]| {
        let bytes = bytes
            .get(offset..)
            .and_then(|b| b.get(..size))
            .ok_or("short frame")?;
        pack(bytes, width, height, stride, timestamp)
    };
    match data.type_() {
        DataType::MemFd | DataType::MemPtr => copy(data.data().ok_or("unmapped frame")?),
        DataType::DmaBuf if info.flags().contains(VideoFlags::MODIFIER) && info.modifier() == 0 => {
            dma_read(
                data.fd(),
                data.as_raw().mapoffset,
                data.as_raw().maxsize,
                copy,
            )
        }
        _ => Err("unexpected memory type".into()),
    }
}

fn pack(
    bytes: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    timestamp: Duration,
) -> Result<Option<Frame>> {
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err("invalid dimensions".into());
    }
    let row = width as usize * 4;
    let rows = height as usize;
    if stride < row
        || bytes.len() < row
        || (bytes.len() - row) / stride < rows - 1
        || row * rows > 256 * 1024 * 1024
    {
        return Err("invalid frame layout".into());
    }
    let mut pixels = Vec::with_capacity(row * rows);
    for line in bytes.chunks(stride).take(rows) {
        pixels.extend_from_slice(&line[..row]);
    }
    if pixels.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]) {
        return Ok(None);
    }
    Ok(Some(Frame {
        width,
        height,
        pixels: pixels.into(),
        timestamp,
    }))
}

pub(super) fn dma_read<T>(
    fd: RawFd,
    offset: u32,
    len: u32,
    copy: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    // Linux DMA_BUF_IOCTL_SYNC, DMA_BUF_SYNC_READ and DMA_BUF_SYNC_END.
    const SYNC: libc::Ioctl = libc::_IOW::<u64>(b'b' as _, 0);
    if len == 0 || len as usize > isize::MAX as usize {
        return Err("invalid DMA buffer length".into());
    }
    let len = len as usize;
    // SAFETY: the dequeued plane owns the fd until the synchronous copy ends.
    // Bracket CPU access with cache synchronization and never expose the mapping.
    unsafe {
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd,
            offset.into(),
        );
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error().into());
        }
        let result = if libc::ioctl(fd, SYNC, &1u64) == 0 {
            let frame = copy(std::slice::from_raw_parts(ptr.cast(), len));
            if libc::ioctl(fd, SYNC, &5u64) == 0 {
                frame
            } else {
                Err(io::Error::last_os_error().into())
            }
        } else {
            Err(io::Error::last_os_error().into())
        };
        libc::munmap(ptr, len);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_and_alpha_cannot_hide_black_frames() {
        let mut bytes = [0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        assert!(pack(&bytes, 1, 2, 8, Duration::ZERO).unwrap().is_none());
        bytes[8] = 42;
        let frame = pack(&bytes, 1, 2, 8, Duration::ZERO).unwrap().unwrap();
        assert_eq!(&*frame.pixels, &[0, 0, 0, 255, 42, 0, 0, 255]);
    }

    #[test]
    fn rejects_truncated_and_impossible_layouts() {
        for (w, h, stride) in [
            (0, 1, 4),
            (1, 0, 4),
            (1, 1, 0),
            (2, 1, 4),
            (1, 2, 8),
            (u32::MAX, 1, 4),
        ] {
            assert!(pack(&[1; 8], w, h, stride, Duration::ZERO).is_err());
        }
    }
}
