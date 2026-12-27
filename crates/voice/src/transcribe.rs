//! `.gguf` speech models through the C API of transcribe.cpp 0.6.0 (MIT): where its library comes
//! from, and the recognizer that keeps a model loaded. The declarations follow its `transcribe.h`.
//! The library is checked for this exact version, and each struct for its size, before one is passed.
//! It runs on the CPU only: the GPU module is not installed, so no graphics driver code runs.
use crate::{Buffered, Decode, Engine, Result, SpeechError, Utterance, archive, found, models};
use libloading::Library;
use std::{
    env,
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    path::{Path, PathBuf},
    ptr,
    sync::OnceLock,
};

const VERSION: &str = "0.6.0";
const LIBRARY: &str = if cfg!(windows) {
    "transcribe.dll"
} else {
    "libtranscribe.so"
};

/// The official CPU and Vulkan build for a system and CPU architecture: file, SHA-256, size. It
/// picks a CPU backend when it starts, so it also runs without AVX2.
fn build(os: &str, arch: &str) -> Option<(&'static str, &'static str, u64)> {
    match (os, arch) {
        ("linux", "x86_64") => Some((
            "transcribe-native-0.6.0-linux-x86_64-cpu-vulkan.tar.gz",
            "6c5825c73f98f7413c66450fabb31e9c3213434f9491356aa78e09ea8964da6d",
            22_614_272,
        )),
        ("linux", "aarch64") => Some((
            "transcribe-native-0.6.0-linux-aarch64-cpu-vulkan.tar.gz",
            "22f68478b923c78cb3a9bd2e7a014dc3f978397db81cffc379d47c53299184f4",
            18_271_700,
        )),
        ("windows", "x86_64") => Some((
            "transcribe-native-0.6.0-windows-x86_64-cpu-vulkan.tar.gz",
            "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f",
            18_044_508,
        )),
        _ => None,
    }
}

/// Left out of the install: the Vulkan module is 44 MB that is never loaded.
fn skip(name: &str) -> bool {
    name == "licenses" || name.contains("vulkan")
}

fn install_dir() -> Result<PathBuf> {
    Ok(highdive_core::folders::data_home()?
        .join("highdive/transcribe")
        .join(VERSION))
}

/// `HIGHDIVE_TRANSCRIBE_LIB` (an absolute path to a trusted library), else the one setup installed.
fn library() -> Result<PathBuf> {
    let library = match env::var_os("HIGHDIVE_TRANSCRIBE_LIB") {
        Some(path) => PathBuf::from(path),
        None => install_dir()?.join(LIBRARY),
    };
    if library.is_absolute() && library.is_file() {
        // Rebuilt with the system's separator, which Windows needs to search the library's folder.
        Ok(library.components().collect())
    } else {
        Err("the speech engine for this model is not downloaded yet. Choose the model again in Settings → Voice and microphone".into())
    }
}

pub fn installed() -> bool {
    library().is_ok()
}

/// Whether this computer can run `.gguf` models at all, downloaded or not.
pub fn available() -> bool {
    installed() || build(env::consts::OS, env::consts::ARCH).is_some()
}

/// What setup still has to fetch for the library, in bytes.
pub fn size() -> u64 {
    match build(env::consts::OS, env::consts::ARCH) {
        Some((_, _, size)) if !installed() => size,
        _ => 0,
    }
}

/// Fetch the library when it is missing, and with `parakeet` that model.
pub fn download(parakeet: bool, progress: &mut models::Progress) -> Result<usize> {
    let mut items = if parakeet {
        vec![models::parakeet_item()?]
    } else {
        vec![]
    };
    let dir = install_dir()?;
    let mut fetched_archive = None;
    if !installed() {
        let (name, sha256, size) = build(env::consts::OS, env::consts::ARCH).ok_or_else(|| {
            format!(
                "transcribe.cpp publishes no build for {} {}: use a Whisper model",
                env::consts::OS,
                env::consts::ARCH
            )
        })?;
        let dest = dir.with_file_name(name);
        items.push(models::Item {
            name: name.into(),
            url: format!(
                "https://github.com/handy-computer/transcribe.cpp/releases/download/v{VERSION}/{name}"
            ),
            dest: dest.clone(),
            sha256,
            size,
        });
        fetched_archive = Some(dest);
    }
    let fetched = models::fetch_all(items, progress)?;
    if let Some(file) = fetched_archive {
        install(&file, &dir)?;
        let _ = fs::remove_file(file);
    }
    Ok(fetched)
}

fn install(file: &Path, dir: &Path) -> Result<()> {
    archive::install(file, dir, &[LIBRARY], |_| None, skip)
}

#[repr(C)]
struct LoadParams {
    struct_size: u64,
    backend: c_int,
    device: *const c_void,
    no_mmap: bool,
    metadata_only: bool,
}
#[repr(C)]
struct SessionParams {
    struct_size: u64,
    n_threads: c_int,
    kv_type: c_int,
    n_ctx: i32,
}
#[repr(C)]
struct RunParams {
    struct_size: u64,
    task: c_int,
    timestamps: c_int,
    pnc: c_int,
    itn: c_int,
    diarize: c_int,
    language: *const c_char,
    target_language: *const c_char,
    keep_special_tags: bool,
    family: *const c_void,
    spec_k_drafts: i32,
    vocabulary: *const *const c_char,
    n_vocabulary: i32,
    prompt: *const c_char,
    prefix: *const c_char,
    transcript_style: c_int,
}
#[repr(C)]
struct BackendParams {
    struct_size: u64,
    artifact_dir: *const c_char,
    allowed_backends: u32,
}
/// The front of `transcribe_capabilities`, which is read into a buffer of the library's own size.
#[repr(C)]
struct Capabilities {
    struct_size: u64,
    native_sample_rate: i32,
    n_languages: c_int,
    languages: *const *const c_char,
}

/// `transcribe_abi_struct`
const ABI_STRUCTS: [(c_int, usize); 4] = [
    (0, size_of::<LoadParams>()),
    (1, size_of::<SessionParams>()),
    (2, size_of::<RunParams>()),
    (15, size_of::<BackendParams>()),
];
const ABI_CAPABILITIES: c_int = 4;
const BACKEND_CPU: c_int = 1;
const BACKEND_MASK_CPU: u32 = 1;
const FEATURE_VOCABULARY: c_int = 7;

type Model = c_void;
type Session = c_void;

struct Api {
    abi_size: unsafe extern "C" fn(c_int) -> usize,
    status: unsafe extern "C" fn(c_int) -> *const c_char,
    load_params: unsafe extern "C" fn(*mut LoadParams),
    load: unsafe extern "C" fn(*const c_char, *const LoadParams, *mut *mut Model) -> c_int,
    model_free: unsafe extern "C" fn(*mut Model),
    supports: unsafe extern "C" fn(*const Model, c_int) -> bool,
    capabilities_init: unsafe extern "C" fn(*mut Capabilities),
    capabilities: unsafe extern "C" fn(*const Model, *mut Capabilities) -> c_int,
    session_params: unsafe extern "C" fn(*mut SessionParams),
    session: unsafe extern "C" fn(*mut Model, *const SessionParams, *mut *mut Session) -> c_int,
    session_free: unsafe extern "C" fn(*mut Session),
    run_params: unsafe extern "C" fn(*mut RunParams),
    run: unsafe extern "C" fn(*mut Session, *const f32, c_int, *const RunParams) -> c_int,
    text: unsafe extern "C" fn(*const Session) -> *const c_char,
    // Never unloaded: its backend modules stay registered for the life of the process.
    _library: Library,
}

/// Its own log may quote what was said.
unsafe extern "C" fn quiet(_: c_int, _: *const c_char, _: *mut c_void) {}

fn open_library(path: &Path) -> Result<Library> {
    // SAFETY: the file is the pinned build setup installed, or one the user vouched for.
    #[cfg(not(windows))]
    let library = unsafe { Library::new(path)? };
    // Its own folder comes first, so that its ggml libraries are the ones that load.
    #[cfg(windows)]
    let library: Library = unsafe {
        use libloading::os::windows as dll;
        dll::Library::load_with_flags(
            path,
            dll::LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | dll::LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
        .map_err(|_| SpeechError::Runtime)?
        .into()
    };
    Ok(library)
}

impl Api {
    fn load(path: &Path) -> Result<Self> {
        let library = open_library(path)?;
        let folder = path
            .parent()
            .and_then(Path::to_str)
            .ok_or(SpeechError::ModelPath)?;
        let folder = CString::new(folder)?;
        // SAFETY: each symbol has the signature `transcribe.h` of `VERSION` gives it, which the
        // version check below makes sure of before any is called with a struct.
        unsafe {
            let version =
                library.get::<unsafe extern "C" fn() -> *const c_char>(b"transcribe_version")?;
            let version = CStr::from_ptr(version()).to_string_lossy().into_owned();
            if version != VERSION {
                return Err(format!(
                    "this transcribe.cpp library is version {version}; Highdive needs {VERSION}"
                )
                .into());
            }
            let api = Self {
                abi_size: *library.get(b"transcribe_abi_struct_size")?,
                status: *library.get(b"transcribe_status_string")?,
                load_params: *library.get(b"transcribe_model_load_params_init")?,
                load: *library.get(b"transcribe_model_load_file")?,
                model_free: *library.get(b"transcribe_model_free")?,
                supports: *library.get(b"transcribe_model_supports")?,
                capabilities_init: *library.get(b"transcribe_capabilities_init")?,
                capabilities: *library.get(b"transcribe_model_get_capabilities")?,
                session_params: *library.get(b"transcribe_session_params_init")?,
                session: *library.get(b"transcribe_session_init")?,
                session_free: *library.get(b"transcribe_session_free")?,
                run_params: *library.get(b"transcribe_run_params_init")?,
                run: *library.get(b"transcribe_run")?,
                text: *library.get(b"transcribe_full_text")?,
                _library: library,
            };
            if ABI_STRUCTS
                .iter()
                .any(|&(which, size)| (api.abi_size)(which) != size)
                || (api.abi_size)(ABI_CAPABILITIES) < size_of::<Capabilities>()
            {
                return Err("this transcribe.cpp library has another layout than 0.6.0".into());
            }
            type Log = unsafe extern "C" fn(c_int, *const c_char, *mut c_void);
            let log = api
                ._library
                .get::<unsafe extern "C" fn(Log, *mut c_void)>(b"transcribe_log_set")?;
            log(quiet, ptr::null_mut());
            let params_init = api
                ._library
                .get::<unsafe extern "C" fn(*mut BackendParams)>(
                    b"transcribe_backend_init_params_init",
                )?;
            let init = api
                ._library
                .get::<unsafe extern "C" fn(*const BackendParams) -> c_int>(
                    b"transcribe_init_backends_ex",
                )?;
            let mut params: BackendParams = std::mem::zeroed();
            params_init(&mut params);
            params.artifact_dir = folder.as_ptr();
            params.allowed_backends = BACKEND_MASK_CPU;
            api.check(init(&params))?;
            Ok(api)
        }
    }

    fn check(&self, status: c_int) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        // SAFETY: the library owns the static message.
        let why = unsafe { CStr::from_ptr((self.status)(status)) };
        Err(format!("transcribe.cpp: {}", why.to_string_lossy()).into())
    }
}

fn api() -> Result<&'static Api> {
    static API: OnceLock<Api> = OnceLock::new();
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let api = Api::load(&library()?)?;
    Ok(API.get_or_init(|| api))
}

/// A model in memory and the one session on it.
struct Loaded {
    api: &'static Api,
    model: *mut Model,
    session: *mut Session,
    /// None: the model lists no languages, or takes no hint.
    language: Option<CString>,
    /// Whether it boosts the words it is given.
    vocabulary: bool,
}

// SAFETY: a session may move between threads; only the decoder thread uses this one.
unsafe impl Send for Loaded {}

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: both are null or what the library gave; the session goes first.
        unsafe {
            if !self.session.is_null() {
                (self.api.session_free)(self.session);
            }
            if !self.model.is_null() {
                (self.api.model_free)(self.model);
            }
        }
    }
}

impl Loaded {
    fn open(api: &'static Api, path: &Path, language: &str) -> Result<Self> {
        let path = CString::new(path.to_str().ok_or(SpeechError::ModelPath)?)?;
        let mut loaded = Loaded {
            api,
            model: ptr::null_mut(),
            session: ptr::null_mut(),
            language: None,
            vocabulary: false,
        };
        // SAFETY: the structs match the library's sizes and are filled by its own init functions;
        // every pointer passed lives through its call.
        unsafe {
            let mut params: LoadParams = std::mem::zeroed();
            (api.load_params)(&mut params);
            params.backend = BACKEND_CPU;
            api.check((api.load)(path.as_ptr(), &params, &mut loaded.model))?;
            let mut buffer = vec![0u64; (api.abi_size)(ABI_CAPABILITIES).div_ceil(8)];
            let capabilities = buffer.as_mut_ptr().cast::<Capabilities>();
            (api.capabilities_init)(capabilities);
            api.check((api.capabilities)(loaded.model, capabilities))?;
            let Capabilities {
                n_languages,
                languages,
                ..
            } = capabilities.read();
            if n_languages > 0 && !languages.is_null() {
                let listed = (0..n_languages as usize)
                    .any(|i| CStr::from_ptr(*languages.add(i)).to_bytes() == language.as_bytes());
                if !listed {
                    let name = highdive_core::language::find(language).map_or(language, |l| l.name);
                    return Err(format!(
                        "this model does not know {name}. Choose another in Settings → Voice and microphone"
                    )
                    .into());
                }
                loaded.language = Some(CString::new(language)?);
            }
            loaded.vocabulary = (api.supports)(loaded.model, FEATURE_VOCABULARY);
            let mut params: SessionParams = std::mem::zeroed();
            (api.session_params)(&mut params);
            params.n_threads =
                std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) as c_int;
            api.check((api.session)(loaded.model, &params, &mut loaded.session))?;
        }
        Ok(loaded)
    }

    fn run(&mut self, samples: &[f32], terms: &[CString]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let terms: Vec<_> = terms.iter().map(|t| t.as_ptr()).collect();
        // SAFETY: as in `open`; the text is copied before the session is used again.
        unsafe {
            let mut params: RunParams = std::mem::zeroed();
            (self.api.run_params)(&mut params);
            params.language = self.language.as_ref().map_or(ptr::null(), |l| l.as_ptr());
            if self.vocabulary && !terms.is_empty() {
                params.vocabulary = terms.as_ptr();
                params.n_vocabulary = terms.len() as i32;
            }
            // A cut-short transcript is an error status, so half a command never acts.
            self.api.check((self.api.run)(
                self.session,
                samples.as_ptr(),
                c_int::try_from(samples.len())?,
                &params,
            ))?;
            let text = (self.api.text)(self.session);
            if text.is_null() {
                return Err("transcribe.cpp: missing transcript".into());
            }
            Ok(CStr::from_ptr(text).to_string_lossy().trim().to_owned())
        }
    }
}

/// What `gguf_model` names, checked without loading it.
pub fn check_model(path: &Path) -> Result<found::Header> {
    let shown = path.display();
    if !path.exists() {
        return Err(format!("the speech model file is gone: {shown}. Choose a model again in Settings → Voice and microphone").into());
    }
    match found::identify(path) {
        Some(header) if header.gguf => Ok(header),
        _ => Err(format!("{shown} is not a speech model that Highdive can load").into()),
    }
}

pub(super) struct Gguf {
    path: PathBuf,
    language: String,
    /// Command words and app names, for models that boost them.
    terms: Vec<CString>,
    /// Freed when the microphone has long been closed, and loaded again at the next words.
    loaded: Option<Loaded>,
}

impl Gguf {
    pub fn load(path: &Path, language: &str) -> Result<Self> {
        if path.as_os_str().is_empty() {
            return Err("choose a speech model in Settings → Voice and microphone".into());
        }
        check_model(path)?;
        Ok(Self {
            path: path.into(),
            language: language.to_owned(),
            terms: crate::keyterms::collect(language),
            loaded: Some(Loaded::open(api()?, path, language)?),
        })
    }
}

impl Engine for Gguf {
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        if self.loaded.is_none() {
            check_model(&self.path)?;
            self.loaded = Some(Loaded::open(api()?, &self.path, &self.language)?);
        }
        Ok(Box::new(Buffered::new(self)))
    }

    fn release(&mut self) {
        self.loaded = None;
    }
}

impl Decode for Gguf {
    fn decode(&mut self, samples: &[f32]) -> Result<String> {
        self.loaded
            .as_mut()
            .ok_or("no speech model")?
            .run(samples, &self.terms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_system_has_a_pinned_build() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
        ] {
            let (name, sha256, size) = build(os, arch).unwrap();
            assert!(name.contains(VERSION) && name.ends_with("cpu-vulkan.tar.gz"));
            assert!(sha256.len() == 64 && size > 10_000_000);
        }
        assert!(build("windows", "aarch64").is_none() && build("linux", "riscv64").is_none());
        assert!(skip("libggml-vulkan.so") && skip("ggml-vulkan.dll") && skip("licenses"));
        assert!(!skip("libggml-cpu-sandybridge.so") && !skip(LIBRARY));
    }

    /// The stub stands for the library; its declarations are those of `transcribe.h`.
    #[cfg(target_os = "linux")]
    fn stub(dir: &Path, version: &str) -> &'static Api {
        let library = dir.join(format!("libstub-{version}.so"));
        let built = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-Wall", "-Werror"])
            .arg(format!("-DVERSION=\"{version}\""))
            .arg("-o")
            .arg(&library)
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/transcribe_stub.c"
            ))
            .status()
            .expect("a C compiler");
        assert!(built.success());
        Box::leak(Box::new(Api::load(&library).unwrap()))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_binding_passes_what_the_header_says_and_refuses_another_version() {
        let dir = tempfile::tempdir().unwrap();
        let api = stub(dir.path(), VERSION);
        let model = dir.path().join("m.gguf");
        std::fs::write(&model, b"GGUF").unwrap();
        let mut loaded = Loaded::open(api, &model, "en").unwrap();
        let terms = [c"Files".to_owned(), c"stop".to_owned()];
        // The stub answers with what it was given: the backend, threads, language and words.
        let heard = loaded.run(&[0.5; 160], &terms).unwrap();
        assert_eq!(heard, "cpu en Files stop");
        assert_eq!(loaded.run(&[], &terms).unwrap(), "");
        // Too long a transcript is incomplete, so it is no command.
        let cut = loaded.run(&[1.0; 16], &terms).unwrap_err().to_string();
        assert!(cut.contains("truncated"), "{cut}");
        let korean = Loaded::open(api, &model, "ko").err().unwrap().to_string();
        assert!(korean.contains("does not know Korean"), "{korean}");
        let missing = Loaded::open(api, &dir.path().join("none"), "en");
        assert!(missing.err().unwrap().to_string().contains("not found"));

        let other = dir.path().join("libstub-0.7.0.so");
        let built = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-DVERSION=\"0.7.0\"", "-o"])
            .arg(&other)
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/transcribe_stub.c"
            ))
            .status()
            .unwrap();
        assert!(built.success());
        let refused = Api::load(&other).err().unwrap().to_string();
        assert!(
            refused.contains("0.7.0") && refused.contains(VERSION),
            "{refused}"
        );
    }

    /// Against the real library, with no model: run with `HIGHDIVE_TRANSCRIBE_ARCHIVE` set to the
    /// downloaded release archive for this system.
    #[test]
    #[ignore = "needs the official transcribe.cpp archive"]
    fn the_official_build_installs_loads_and_agrees_on_every_struct() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("installed");
        let file = env::var_os("HIGHDIVE_TRANSCRIBE_ARCHIVE").expect("the archive");
        install(Path::new(&file), &to).unwrap();
        let api: &'static Api = Box::leak(Box::new(Api::load(&to.join(LIBRARY)).unwrap()));
        let model = dir.path().join("broken.gguf");
        std::fs::write(&model, b"GGUF, and nothing else").unwrap();
        let error = Loaded::open(api, &model, "en").err().unwrap().to_string();
        assert!(error.starts_with("transcribe.cpp: "), "{error}");
        eprintln!("a broken model: {error}");
    }
}
