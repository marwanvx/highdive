use crate::Result;
use libloading::Library;
use std::{
    env,
    ffi::{CStr, CString, c_char, c_void},
    path::PathBuf,
    ptr,
};

const VERSION: i32 = 30000;
const TINY_STREAMING: u32 = 3;
const SMALL_STREAMING: u32 = 4;
const MEDIUM_STREAMING: u32 = 5;
const FORCE_UPDATE: u32 = 1;

// core/moonshine-c-api.h v30000. The complete stride matters for multi-line results.
#[repr(C)]
struct Line {
    text: *const c_char,
    audio: *const f32,
    samples: usize,
    start: f32,
    duration: f32,
    id: u64,
    flags: [i8; 5],
    speakers: *const c_void,
    speaker_count: u64,
    latency: u32,
    words: *const c_void,
    word_count: u64,
}
#[repr(C)]
struct Transcript {
    lines: *const Line,
    count: u64,
}

type StreamOp = unsafe extern "C" fn(i32, i32) -> i32;

struct Api {
    create: unsafe extern "C" fn(i32, u32) -> i32,
    start: StreamOp,
    stop: StreamOp,
    free: StreamOp,
    add: unsafe extern "C" fn(i32, i32, *const f32, u64, i32, u32) -> i32,
    update: unsafe extern "C" fn(i32, i32, u32, *mut *mut Transcript) -> i32,
    release: unsafe extern "C" fn(i32),
    error: unsafe extern "C" fn(i32) -> *const c_char,
    _lib: Library,
}

impl Api {
    fn check(&self, status: i32) -> Result<i32> {
        if status >= 0 {
            return Ok(status);
        }
        // Moonshine owns the static error message.
        let msg = unsafe { CStr::from_ptr((self.error)(status)) };
        Err(format!("Moonshine: {}", msg.to_string_lossy()).into())
    }
}

pub struct Moonshine {
    api: Api,
    handle: i32,
}

pub(crate) struct Stream<'a> {
    engine: &'a Moonshine,
    id: i32,
    stopped: bool,
}

fn english_model(name: &str) -> Result<u32> {
    match name {
        "medium" => Ok(MEDIUM_STREAMING),
        "tiny" => Ok(TINY_STREAMING),
        "small" => Ok(SMALL_STREAMING),
        _ => Err("English model must be tiny, small or medium".into()),
    }
}

#[test]
fn selects_streaming_architecture() {
    assert_eq!(english_model("tiny").unwrap(), 3);
    assert_eq!(english_model("small").unwrap(), 4);
    assert_eq!(english_model("medium").unwrap(), 5);
}

#[test]
fn rejects_unknown_model() {
    assert!(english_model("other").is_err());
}

pub(crate) fn paths(arabic: bool, name: &str) -> Result<(PathBuf, PathBuf, u32)> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("missing HOME")?);
    let lib = env::var_os("HIGHDIVE_MOONSHINE_LIB")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            home.join(".local/share/highdive/moonshine/moonshine_voice/libmoonshine.so")
        });
    let models = crate::models::root()?;
    if arabic {
        return Ok((
            lib,
            models.join("tiny-streaming-ar/quantized_26_08_24"),
            TINY_STREAMING,
        ));
    }
    let arch = english_model(name)?;
    let model = models.join(format!("{name}-streaming-en/quantized_26_11_02"));
    Ok((lib, model, arch))
}

impl Moonshine {
    pub fn load(arabic: bool, name: &str) -> Result<Self> {
        let (lib, model, arch) = paths(arabic, name)?;
        if !crate::models::moonshine_ready(&model, arabic, name)? {
            return Err(format!("missing or incomplete model {}", model.display()).into());
        }
        let path = CString::new(model.to_str().ok_or("invalid model path")?)?;
        // Resolve all symbols before allocating handles. Api owns the library
        // until after the last stream and transcriber have been released.
        unsafe {
            let lib = Library::new(lib)?;
            let version = lib.get::<unsafe extern "C" fn() -> i32>(b"moonshine_get_version")?;
            if version() != VERSION {
                return Err("unsupported Moonshine ABI (expected 30000)".into());
            }
            let load = *lib.get::<unsafe extern "C" fn(
                *const c_char,
                u32,
                *const c_void,
                u64,
                i32,
            ) -> i32>(b"moonshine_load_transcriber_from_files")?;
            let api = Api {
                create: *lib.get(b"moonshine_create_stream")?,
                start: *lib.get(b"moonshine_start_stream")?,
                stop: *lib.get(b"moonshine_stop_stream")?,
                free: *lib.get(b"moonshine_free_stream")?,
                add: *lib.get(b"moonshine_transcribe_add_audio_to_stream")?,
                update: *lib.get(b"moonshine_transcribe_stream")?,
                release: *lib.get(b"moonshine_free_transcriber")?,
                error: *lib.get(b"moonshine_error_to_string")?,
                _lib: lib,
            };
            // The default half-second VAD and update windows outlast our pause.
            // Keep streaming the encoder but decode text only for completed lines.
            let rate = if arabic { c"13.0" } else { c"6.5" };
            let terms = crate::keyterms::collect(arabic)?;
            let boost = if arabic { c"6.0" } else { c"2.0" };
            let window = if arabic { c"0.20" } else { c"0.10" };
            let opts = [
                [c"keyterms".as_ptr(), terms.as_ptr()],
                [c"keyterm_boost".as_ptr(), boost.as_ptr()],
                [c"max_tokens_per_second".as_ptr(), rate.as_ptr()],
                [c"vad_window_duration".as_ptr(), window.as_ptr()],
                [c"transcription_interval".as_ptr(), c"0.12".as_ptr()],
                [c"decode_incomplete_lines".as_ptr(), c"false".as_ptr()],
            ];
            let handle = api.check(load(
                path.as_ptr(),
                arch,
                opts.as_ptr().cast(),
                opts.len() as u64,
                VERSION,
            ))?;
            Ok(Self { api, handle })
        }
    }

    pub(crate) fn start(&mut self) -> Result<Stream<'_>> {
        let id = self
            .api
            .check(unsafe { (self.api.create)(self.handle, 0) })?;
        let stream = Stream {
            engine: self,
            id,
            stopped: false,
        };
        self.api
            .check(unsafe { (self.api.start)(self.handle, id) })?;
        Ok(stream)
    }
}

impl crate::Engine for Moonshine {
    fn begin(&mut self) -> Result<Box<dyn crate::Utterance + '_>> {
        Ok(Box::new(self.start()?))
    }
}

impl crate::Utterance for Stream<'_> {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        let Moonshine { api, handle } = self.engine;
        api.check(unsafe {
            (api.add)(
                *handle,
                self.id,
                audio.as_ptr(),
                audio.len() as u64,
                16000,
                0,
            )
        })?;
        Ok(())
    }

    fn update(&mut self) -> Result<String> {
        let out = self.decode(0)?;
        // Borrowed from the stream until the next call: copied before anything else runs.
        unsafe { text_of(out.as_ref()) }
    }

    fn finish(mut self: Box<Self>) -> Result<String> {
        self.final_text()
    }
}

impl Stream<'_> {
    fn decode(&mut self, flags: u32) -> Result<*mut Transcript> {
        let Moonshine { api, handle } = self.engine;
        let mut out = ptr::null_mut();
        api.check(unsafe { (api.update)(*handle, self.id, flags, &mut out) })?;
        Ok(out)
    }

    fn final_text(&mut self) -> Result<String> {
        let Moonshine { api, handle } = self.engine;
        api.check(unsafe { (api.stop)(*handle, self.id) })?;
        self.stopped = true;
        // Copy borrowed strings before freeing or mutating the stream.
        unsafe { text_of(self.decode(FORCE_UPDATE)?.as_ref()) }
    }
}

/// The text of every line of a transcript Moonshine returned.
unsafe fn text_of(result: Option<&Transcript>) -> Result<String> {
    let result = result.ok_or("missing transcript")?;
    let mut text = Vec::new();
    for i in 0..result.count {
        let p = unsafe { (*result.lines.add(i as usize)).text };
        if !p.is_null() {
            // A stray byte in one line must not fail the utterance.
            text.push(
                unsafe { CStr::from_ptr(p) }
                    .to_string_lossy()
                    .trim()
                    .to_owned(),
            )
        }
    }
    Ok(text.join(" "))
}

impl Drop for Stream<'_> {
    fn drop(&mut self) {
        unsafe {
            // A discarded utterance never reached final_text.
            if !self.stopped {
                (self.engine.api.stop)(self.engine.handle, self.id);
            }
            (self.engine.api.free)(self.engine.handle, self.id);
        }
    }
}
impl Drop for Moonshine {
    fn drop(&mut self) {
        unsafe {
            (self.api.release)(self.handle);
        }
    }
}

#[test]
fn a_transcript_with_a_stray_byte_is_still_text() {
    let bad = CString::new(vec![b'o', b'p', 0xff, b'n']).unwrap();
    let line = Line {
        text: bad.as_ptr(),
        audio: ptr::null(),
        samples: 0,
        start: 0.,
        duration: 0.,
        id: 0,
        flags: [0; 5],
        speakers: ptr::null(),
        speaker_count: 0,
        latency: 0,
        words: ptr::null(),
        word_count: 0,
    };
    let transcript = Transcript {
        lines: &line,
        count: 1,
    };
    assert_eq!(
        unsafe { text_of(Some(&transcript)) }.unwrap(),
        "op\u{fffd}n"
    );
}
