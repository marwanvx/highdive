//! The screen as H.264 for GPT-Live, with Cisco's own OpenH264 library. Cisco's patent licence covers
//! only its binary, downloaded to the user's computer apart from the program, so it is never built in
//! or shipped: the first session that needs it fetches the pinned file, and it is loaded at run time.
use crate::{Result, models};
use highdive_core::folders::cache_home;
use openh264::{
    OpenH264API, Timestamp,
    encoder::{Encoder, EncoderConfig, FrameRate, FrameType, RateControlMode, UsageType},
    formats::YUVSlices,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc as thread_mpsc,
    },
    thread,
    time::Instant,
};
use tokio::sync::mpsc;

const ADDRESS: &str = "https://ciscobinary.openh264.org";
/// H.264 level 3.1, the one offered, ends at 1280x720 pixels.
const MOST_PIXELS: u32 = 1280 * 720;
const MOST_SIDE: u32 = 1920;

/// Cisco's 2.7.0 build for this computer: its name, then the download's SHA-256 and size, then the
/// library's.
const LIBRARY: Option<(&str, &str, u64, &str, u64)> =
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "libopenh264-2.7.0-linux64.8.so",
            "44ad0dd2c5af2bac84d26f89f2eb4e268708b8739323d15d33837f7221ce4980",
            628_667,
            "1522f873a482923c5ec018a4415e1866898197528828c50f90fd300c94620df3",
            1_701_040,
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some((
            "libopenh264-2.7.0-linux-arm64.8.so",
            "74c7a1d02003d80daf2b4bc7bbb02f73e5548debd4c158b495e1f83d80ebd136",
            629_040,
            "9ac664b0154fd0868491c2a904397b8a05779874c0603b8b1f16ad15de1ffd82",
            1_505_912,
        ))
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some((
            "openh264-2.7.0-win64.dll",
            "7073fda55e904ac515f787d9728c4bcf9965ec7c91c9f84eae3f260ef9b9b37c",
            456_237,
            "0ef5e7f3b38753b15c13afa0418d4d7805fa228e6adfd3e425bbf758cff1c288",
            975_352,
        ))
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        Some((
            "openh264-2.7.0-win-arm64.dll",
            "ec1b54b99089654cc58e0065ca6c65fc2f422f7956e2aec802c271704fa10e36",
            366_313,
            "2f8f11a40d1450fd5c7afc1c5e38b9f6ba6c95c47582845b16c0bfe154ed75a4",
            795_128,
        ))
    } else {
        None
    };

fn folder() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/openh264"))
}

/// Cisco's library, downloaded first if it is not here, so that nobody has to fetch it by hand. Or
/// the sentence that says why there is none. It blocks.
pub fn fetch() -> std::result::Result<OpenH264API, String> {
    let (name, packed, packed_size, sha256, size) =
        LIBRARY.ok_or("This computer has no video library.")?;
    let path = folder()
        .and_then(|folder| {
            let path = folder.join(name);
            if !models::matches(&path, sha256, size) {
                let download = path.with_extension("bz2");
                let url = format!("{ADDRESS}/{name}.bz2");
                models::fetch_file(&url, &download, packed, packed_size, &mut |_, _, _| {})?;
                unpack(&download, &path, sha256, size)?;
            }
            Ok(path)
        })
        .map_err(|_| "The video library could not be downloaded.")?;
    // It checks the file against the hashes of Cisco's releases before loading it.
    OpenH264API::from_blob_path(path).map_err(|_| "The video library did not load.".into())
}

fn unpack(download: &Path, path: &Path, sha256: &str, size: u64) -> Result<()> {
    let part = path.with_extension("part");
    let mut out = fs::File::create(&part)?;
    let packed = fs::File::open(download)?;
    io::copy(&mut bzip2::read::BzDecoder::new(packed), &mut out)?;
    drop(out);
    if !models::matches(&part, sha256, size) {
        let _ = fs::remove_file(&part);
        return Err("the video library did not unpack to the file Cisco published".into());
    }
    fs::rename(&part, path)?;
    let _ = fs::remove_file(download);
    Ok(())
}

/// The encoder on a thread of its own, so that no picture holds up the sound.
pub struct Screen {
    pictures: thread_mpsc::SyncSender<Option<Vec<u8>>>,
    /// The next frame must stand alone: the other end lost one.
    whole: Arc<AtomicBool>,
    /// Encoded frames, ready to send, and whether each stands alone.
    pub frames: mpsc::Receiver<(Vec<u8>, bool)>,
}

impl Screen {
    pub fn start(api: OpenH264API) -> std::result::Result<Self, String> {
        // One frame a second is far below any line's limit, so no rate control: a constant quality
        // keeps text readable. The two filters are not made for screens.
        let config = EncoderConfig::new()
            .usage_type(UsageType::ScreenContentRealTime)
            .rate_control_mode(RateControlMode::Off)
            .max_frame_rate(FrameRate::from_hz(1.))
            .adaptive_quantization(false)
            .background_detection(false)
            .skip_frames(false)
            .num_threads(1);
        let mut encoder = Encoder::with_api_config(api, config)
            .map_err(|_| "The video encoder did not start.")?;
        let (pictures, told) = thread_mpsc::sync_channel::<Option<Vec<u8>>>(1);
        let (made, frames) = mpsc::channel(1);
        let whole = Arc::new(AtomicBool::new(false));
        let wanted = whole.clone();
        thread::spawn(move || {
            let began = Instant::now();
            let mut last: Option<(Vec<u8>, Vec<u8>, usize, usize)> = None;
            for picture in told {
                // A still screen gives the same JPEG: its planes are kept.
                if let Some(jpeg) = picture
                    && last.as_ref().is_none_or(|l| l.0 != jpeg)
                {
                    let planes =
                        highdive_desktop::capture::jpeg_to_i420(&jpeg, MOST_PIXELS, MOST_SIDE);
                    let Ok((planes, width, height)) = planes else {
                        continue;
                    };
                    last = Some((jpeg, planes, width as usize, height as usize));
                }
                let Some((_, planes, width, height)) = &last else {
                    continue;
                };
                let (width, height) = (*width, *height);
                if wanted.swap(false, Ordering::SeqCst) {
                    encoder.force_intra_frame();
                }
                let (luma, chroma) = planes.split_at(width * height);
                let (blue, red) = chroma.split_at(chroma.len() / 2);
                let source = YUVSlices::new(
                    (luma, blue, red),
                    (width, height),
                    (width, width / 2, width / 2),
                );
                let at = Timestamp::from_millis(began.elapsed().as_millis() as u64);
                let Ok(frame) = encoder.encode_at(&source, at) else {
                    continue;
                };
                let alone = frame.frame_type() == FrameType::IDR;
                let frame = frame.to_vec();
                if !frame.is_empty() && made.blocking_send((frame, alone)).is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            pictures,
            whole,
            frames,
        })
    }

    /// The next picture. One that comes while the last is still being encoded is dropped.
    pub fn show(&self, jpeg: Vec<u8>) {
        let _ = self.pictures.try_send(Some(jpeg));
    }

    /// Send a whole frame again, as the other end asked.
    pub fn repeat(&self) {
        self.whole.store(true, Ordering::SeqCst);
        let _ = self.pictures.try_send(None);
    }
}
