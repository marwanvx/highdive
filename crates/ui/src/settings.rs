use cxx_qt::{CxxQtType, Threading};
use highdive_core::{memory::Store, providers, secret};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read},
    process::{Child, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Preferences = super::PreferencesRust;

        /// Open a link with normal rights where Qt would not: in a Highdive restarted as
        /// administrator. False elsewhere, and Qt opens it.
        #[qinvokable]
        #[cxx_name = "openAsUser"]
        fn open_as_user(self: &Preferences, url: QString) -> bool;

        /// The folder of the saved chats, made if need be; empty when it cannot be.
        #[qinvokable]
        #[cxx_name = "chatsFolder"]
        fn chats_folder(self: &Preferences) -> QString;

        /// Delete every saved chat. Empty, or why it could not be.
        #[qinvokable]
        #[cxx_name = "deleteChats"]
        fn delete_chats(self: &Preferences) -> QString;

        /// Every setting from config.toml as JSON `{config, tiers}`, or `{error}`.
        #[qinvokable]
        fn snapshot(self: &Preferences) -> QString;

        /// Whether a server address is on this computer, where nothing is billed.
        #[qinvokable]
        #[cxx_name = "isLoopback"]
        fn is_loopback(self: &Preferences, url: QString) -> bool;

        /// `{"setting": "value", ...}`: saved together or not at all. Empty on success, else why not.
        #[qinvokable]
        fn change(self: &Preferences, changes: QString) -> QString;

        /// `{memories: [{id, text, saved}], problem, file, max_chars}`.
        #[qinvokable]
        fn memories(self: &Preferences) -> QString;

        /// The next three answer empty on success, else why nothing changed.
        #[qinvokable]
        #[cxx_name = "editMemory"]
        fn edit_memory(self: &Preferences, id: i32, text: QString) -> QString;

        #[qinvokable]
        #[cxx_name = "deleteMemory"]
        fn delete_memory(self: &Preferences, id: i32) -> QString;

        #[qinvokable]
        #[cxx_name = "clearMemories"]
        fn clear_memories(self: &Preferences) -> QString;

        /// Put a key in the system keyring (never in config.toml), on a thread of its own.
        /// The request id comes back with `keyState`, so a late answer can be ignored.
        #[qinvokable]
        #[cxx_name = "saveKey"]
        fn save_key(self: Pin<&mut Preferences>, provider: QString, key: QString, request: QString);

        #[qinvokable]
        #[cxx_name = "forgetKey"]
        fn forget_key(self: Pin<&mut Preferences>, provider: QString, request: QString);

        /// Whether the keyring holds a key for this provider; answered by `keyState`.
        #[qinvokable]
        #[cxx_name = "checkKey"]
        fn check_key(self: Pin<&mut Preferences>, provider: QString, request: QString);

        /// The models the chosen engine offers, asked of `highdive models`; answered by `modelsListed`.
        #[qinvokable]
        #[cxx_name = "listModels"]
        fn list_models(self: Pin<&mut Preferences>, request: QString);

        /// The models of the signed-in ChatGPT plan that hear, asked of Codex's model list, which
        /// runs no model; answered by `audioModelsListed`.
        #[qinvokable]
        #[cxx_name = "listAudioModels"]
        fn list_audio_models(self: Pin<&mut Preferences>, request: QString);

        /// One id per line, or why Codex could not be asked.
        #[qsignal]
        #[cxx_name = "audioModelsListed"]
        fn audio_models_listed(
            self: Pin<&mut Preferences>,
            request: QString,
            ids: QString,
            problem: QString,
        );

        /// What each language has locally and what is installed, asked of `highdive setup voice languages`;
        /// answered by `voiceLanguagesListed`.
        #[qinvokable]
        #[cxx_name = "listVoiceLanguages"]
        fn list_voice_languages(self: Pin<&mut Preferences>, request: QString);
        #[qinvokable]
        #[cxx_name = "listFound"]
        fn list_found(self: Pin<&mut Preferences>, request: QString);

        /// Whether a newer release is out, asked of `highdive setup update check`; answered by `updateChecked`.
        #[qinvokable]
        #[cxx_name = "checkUpdate"]
        fn check_update(self: Pin<&mut Preferences>);

        /// The report as JSON, or why there is none.
        #[qsignal]
        #[cxx_name = "updateChecked"]
        fn update_checked(self: Pin<&mut Preferences>, report: QString, problem: QString);

        /// Start the installed Highdive again once this one has ended.
        #[qinvokable]
        fn relaunch(self: &Preferences);

        /// Run `highdive setup <args>` (a JSON array) as a child, reported by `downloadProgress`
        /// and `downloadFinished` under `id`.
        #[qinvokable]
        fn download(self: Pin<&mut Preferences>, id: QString, args: QString);

        /// Stop that download; what arrived stays and is resumed by the next one.
        #[qinvokable]
        #[cxx_name = "cancelDownload"]
        fn cancel_download(self: &Preferences, id: QString);

        #[qsignal]
        #[cxx_name = "downloadProgress"]
        fn download_progress(self: Pin<&mut Preferences>, id: QString, done: f64, total: f64);

        /// Empty `problem`: finished or cancelled.
        #[qsignal]
        #[cxx_name = "downloadFinished"]
        fn download_finished(self: Pin<&mut Preferences>, id: QString, problem: QString);

        #[qinvokable]
        #[cxx_name = "isGnomeWayland"]
        fn is_gnome_wayland(self: &Preferences) -> bool;

        /// A local GNOME check. Does not start the daemon, connect to a provider or open a portal.
        #[qinvokable]
        #[cxx_name = "checkGnomeBridge"]
        fn check_gnome_bridge(self: Pin<&mut Preferences>);

        #[qsignal]
        #[cxx_name = "gnomeBridgeChecked"]
        fn gnome_bridge_checked(self: Pin<&mut Preferences>, report: QString);

        /// Whether apps list their controls (`setup controls`); answered by `controlsChecked`: "on", "off" or empty.
        #[qinvokable]
        #[cxx_name = "checkControls"]
        fn check_controls(self: Pin<&mut Preferences>);

        #[qsignal]
        #[cxx_name = "controlsChecked"]
        fn controls_checked(self: Pin<&mut Preferences>, state: QString);

        /// One id per line and a note about the list, or no ids and why they could not be listed.
        #[qsignal]
        #[cxx_name = "modelsListed"]
        fn models_listed(
            self: Pin<&mut Preferences>,
            request: QString,
            ids: QString,
            problem: QString,
        );

        /// The report as JSON (see `setup voice languages --json`), or why there is none.
        #[qsignal]
        #[cxx_name = "voiceLanguagesListed"]
        fn voice_languages_listed(
            self: Pin<&mut Preferences>,
            request: QString,
            report: QString,
            problem: QString,
        );

        /// The speech models already on this computer as JSON (`setup voice found --json`), or why
        /// there is no list.
        #[qsignal]
        #[cxx_name = "modelsFound"]
        fn models_found(
            self: Pin<&mut Preferences>,
            request: QString,
            report: QString,
            problem: QString,
        );

        #[qsignal]
        #[cxx_name = "keyState"]
        fn key_state(
            self: Pin<&mut Preferences>,
            request: QString,
            provider: QString,
            saved: bool,
            problem: QString,
        );
    }

    impl cxx_qt::Threading for Preferences {}
}

#[derive(Default)]
pub struct PreferencesRust {
    downloads: HashMap<String, Arc<Download>>,
}

struct Download {
    child: Mutex<Child>,
    /// Windows has no signal to tell a cancelled child from a failed one.
    cancelled: AtomicBool,
}

/// The server a key of this provider is kept for: the address set for the user's own server, and
/// none for a listed one, whose address is fixed.
fn server(provider: &str) -> std::io::Result<Option<String>> {
    if !providers::find(provider).is_some_and(providers::Provider::custom) {
        return Ok(None);
    }
    highdive_core::provider_consent()?
        .filter(|chosen| chosen.engine == provider)
        .and_then(|chosen| providers::origin(&chosen.base_url?))
        .map(Some)
        .ok_or_else(|| {
            std::io::Error::other(
                "set the server address first: a key is saved for that server only",
            )
        })
}

fn setup_child(args: &str) -> std::io::Result<Child> {
    let args: Vec<String> = serde_json::from_str(args)?;
    crate::highdive()?
        .arg("setup")
        .args(args)
        .arg("--json-progress")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

/// What `highdive setup <args>` prints, or why it failed.
fn setup_report(args: &[&str]) -> (String, String) {
    match crate::highdive().and_then(|mut command| command.arg("setup").args(args).output()) {
        Ok(out) if out.status.success() => (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::new(),
        ),
        Ok(out) => (
            String::new(),
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ),
        Err(e) => (String::new(), e.to_string()),
    }
}

/// Pass on the progress lines; then why it failed, or nothing when it finished or was cancelled.
fn follow(download: &Download, mut progress: impl FnMut(f64, f64)) -> String {
    let child = &download.child;
    let (out, err) = {
        let mut child = child.lock().unwrap();
        (child.stdout.take(), child.stderr.take())
    };
    for line in out.into_iter().flat_map(|o| BufReader::new(o).lines()) {
        let Ok(line) = line else { break };
        let Ok(at) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if let (Some(done), Some(total)) = (at["done"].as_f64(), at["total"].as_f64()) {
            progress(done, total);
        }
    }
    let mut why = String::new();
    if let Some(mut err) = err {
        let _ = err.read_to_string(&mut why);
    }
    let status = child.lock().unwrap().wait();
    match status {
        Ok(status) if status.success() || download.cancelled.load(Ordering::Relaxed) => {
            String::new()
        }
        Ok(status) => why
            .lines()
            .last()
            .map(|l| l.trim_start_matches("highdive: ").to_owned())
            .unwrap_or_else(|| format!("it stopped unexpectedly: {status}")),
        Err(e) => e.to_string(),
    }
}

fn on_memory(change: impl FnOnce(&Store) -> std::io::Result<()>) -> ffi::QString {
    Store::user()
        .and_then(|store| change(&store))
        .err()
        .map_or_else(Default::default, |e| e.to_string().as_str().into())
}

impl ffi::Preferences {
    fn snapshot(&self) -> ffi::QString {
        match highdive_core::settings_json() {
            Ok(json) => json,
            Err(err) => serde_json::json!({ "error": err.to_string() }).to_string(),
        }
        .as_str()
        .into()
    }

    fn chats_folder(&self) -> ffi::QString {
        highdive_core::chats::open_folder()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default()
            .as_str()
            .into()
    }

    fn delete_chats(&self) -> ffi::QString {
        highdive_core::chats::delete_all()
            .err()
            .map_or_else(Default::default, |e| e.to_string().as_str().into())
    }

    fn is_loopback(&self, url: ffi::QString) -> bool {
        highdive_core::is_loopback(&url.to_string())
    }

    fn open_as_user(&self, url: ffi::QString) -> bool {
        #[cfg(windows)]
        if highdive_core::was_elevated() {
            if let Err(error) = highdive_core::open_unelevated(&url.to_string(), None) {
                eprintln!("open: {error}");
            }
            return true;
        }
        let _ = url;
        false
    }

    fn change(&self, changes: ffi::QString) -> ffi::QString {
        let outcome = serde_json::from_str::<std::collections::BTreeMap<String, String>>(
            &changes.to_string(),
        )
        .map_err(std::io::Error::other)
        .and_then(|map| highdive_core::change_settings(&map.into_iter().collect::<Vec<_>>()));
        outcome
            .err()
            .map_or_else(Default::default, |e| e.to_string().as_str().into())
    }

    fn memories(&self) -> ffi::QString {
        let store = Store::user();
        let file = store
            .as_ref()
            .map(|s| s.path().display().to_string())
            .unwrap_or_default();
        let (memories, problem) = match store.and_then(|s| s.list()) {
            Ok(list) => (list, String::new()),
            Err(e) => (vec![], e.to_string()),
        };
        serde_json::json!({
            "memories": memories,
            "problem": problem,
            "file": file,
            "max_chars": highdive_core::memory::MAX_CHARS,
        })
        .to_string()
        .as_str()
        .into()
    }

    fn edit_memory(&self, id: i32, text: ffi::QString) -> ffi::QString {
        let text = text.to_string();
        on_memory(|store| store.replace(id as u32, &text).map(drop))
    }

    fn delete_memory(&self, id: i32) -> ffi::QString {
        on_memory(|store| store.remove(id as u32))
    }

    fn clear_memories(&self) -> ffi::QString {
        on_memory(Store::clear)
    }

    /// Run a keyring call off the GUI thread and report the state it leaves. A failed call does
    /// not ask the keyring a second question, so a missing service costs one wait, not two.
    fn keyring(
        self: std::pin::Pin<&mut Self>,
        provider: ffi::QString,
        request: ffi::QString,
        call: impl FnOnce(&str) -> std::io::Result<()> + Send + 'static,
    ) {
        let gui = self.qt_thread();
        let name = provider.to_string();
        let request = request.to_string();
        std::thread::spawn(move || {
            // Without a usable address, a custom server has no key that would be sent.
            let saved =
                || server(&name).map_or(Ok(false), |s| providers::key_saved(&name, s.as_deref()));
            let (saved, problem) = match call(&name) {
                Ok(()) => match saved() {
                    Ok(saved) => (saved, String::new()),
                    Err(e) => (false, e.to_string()),
                },
                Err(e) => (false, e.to_string()),
            };
            let _ = gui.queue(move |prefs| {
                prefs.key_state(
                    request.as_str().into(),
                    name.as_str().into(),
                    saved,
                    problem.as_str().into(),
                )
            });
        });
    }

    fn save_key(
        self: std::pin::Pin<&mut Self>,
        provider: ffi::QString,
        key: ffi::QString,
        request: ffi::QString,
    ) {
        let key = key.to_string();
        self.keyring(provider, request, move |name| {
            if key.trim().is_empty() {
                return Err(std::io::Error::other("paste the key first"));
            }
            let server = server(name)?;
            secret::store(name, &providers::stored_key(key.trim(), server.as_deref()))
        });
    }

    fn forget_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString, request: ffi::QString) {
        self.keyring(provider, request, secret::forget);
    }

    fn check_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString, request: ffi::QString) {
        self.keyring(provider, request, |_| Ok(()));
    }

    fn download(mut self: std::pin::Pin<&mut Self>, id: ffi::QString, args: ffi::QString) {
        let key = id.to_string();
        if self.downloads.contains_key(&key) {
            return;
        }
        let child = match setup_child(&args.to_string()) {
            Ok(child) => Arc::new(Download {
                child: Mutex::new(child),
                cancelled: AtomicBool::new(false),
            }),
            Err(e) => {
                let why = e.to_string();
                return self.download_finished(id, why.as_str().into());
            }
        };
        self.as_mut()
            .rust_mut()
            .downloads
            .insert(key.clone(), child.clone());
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let problem = follow(&child, |done, total| {
                let id = key.clone();
                let _ = gui
                    .queue(move |prefs| prefs.download_progress(id.as_str().into(), done, total));
            });
            let _ = gui.queue(move |mut prefs| {
                prefs.as_mut().rust_mut().downloads.remove(&key);
                prefs.download_finished(key.as_str().into(), problem.as_str().into())
            });
        });
    }

    fn cancel_download(&self, id: ffi::QString) {
        if let Some(download) = self.downloads.get(&id.to_string()) {
            download.cancelled.store(true, Ordering::Relaxed);
            let _ = download.child.lock().unwrap().kill();
        }
    }

    fn is_gnome_wayland(&self) -> bool {
        #[cfg(target_os = "linux")]
        return highdive_core::DesktopSession::current().gnome_wayland();
        #[cfg(not(target_os = "linux"))]
        false
    }

    fn check_controls(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let (state, _) = setup_report(&["controls"]);
            let _ = gui.queue(move |prefs| prefs.controls_checked(state.trim().into()));
        });
    }

    fn check_gnome_bridge(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let report = crate::highdive()
                .and_then(|mut command| command.args(["doctor", "--gnome-bridge"]).output())
                .ok()
                // Exit 1 can still be a useful diagnostic result. Never echo subprocess stderr.
                .filter(|out| !out.stdout.is_empty())
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().into())
                .unwrap_or_else(|| {
                    "Could not run the check. Keep highdive and highdive-ui together, then try again."
                        .to_owned()
                });
            let _ = gui.queue(move |prefs| prefs.gnome_bridge_checked(report.as_str().into()));
        });
    }

    fn check_update(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let (report, problem) = setup_report(&["update", "check", "--json"]);
            let _ = gui.queue(move |prefs| {
                prefs.update_checked(report.as_str().into(), problem.as_str().into())
            });
        });
    }

    fn relaunch(&self) {
        let started = crate::highdive().and_then(|mut command| {
            command
                .args(["setup", "update", "relaunch"])
                .stdin(Stdio::null())
                .spawn()
        });
        if let Err(e) = started {
            eprintln!("highdive: could not start again: {e}");
        }
    }

    /// Model files and what is installed are known to `highdive`, which owns the voice crate.
    fn list_voice_languages(self: std::pin::Pin<&mut Self>, request: ffi::QString) {
        let gui = self.qt_thread();
        let request = request.to_string();
        std::thread::spawn(move || {
            let (report, problem) = setup_report(&["voice", "languages", "--json"]);
            let _ = gui.queue(move |prefs| {
                prefs.voice_languages_listed(
                    request.as_str().into(),
                    report.as_str().into(),
                    problem.as_str().into(),
                )
            });
        });
    }

    fn list_found(self: std::pin::Pin<&mut Self>, request: ffi::QString) {
        let gui = self.qt_thread();
        let request = request.to_string();
        std::thread::spawn(move || {
            let (report, problem) = setup_report(&["voice", "found", "--json"]);
            let _ = gui.queue(move |prefs| {
                prefs.models_found(
                    request.as_str().into(),
                    report.as_str().into(),
                    problem.as_str().into(),
                )
            });
        });
    }

    fn list_audio_models(self: std::pin::Pin<&mut Self>, request: ffi::QString) {
        let gui = self.qt_thread();
        let request = request.to_string();
        std::thread::spawn(move || {
            let (ids, problem) = match highdive_core::plan_audio_models() {
                Ok(ids) => (ids.join("\n"), String::new()),
                Err(e) => (String::new(), e.to_string()),
            };
            let _ = gui.queue(move |prefs| {
                prefs.audio_models_listed(
                    request.as_str().into(),
                    ids.as_str().into(),
                    problem.as_str().into(),
                )
            });
        });
    }

    /// The listing needs the engine, the keyring and the network, which live in `highdive`, not here.
    fn list_models(self: std::pin::Pin<&mut Self>, request: ffi::QString) {
        let gui = self.qt_thread();
        let request = request.to_string();
        std::thread::spawn(move || {
            let run = crate::highdive().and_then(|mut command| command.arg("models").output());
            let (ids, problem) = match run {
                Ok(out) if out.status.success() => {
                    let said = String::from_utf8_lossy(&out.stderr);
                    let note = said
                        .lines()
                        .find_map(|line| line.strip_prefix("highdive: models: "));
                    (
                        String::from_utf8_lossy(&out.stdout).into_owned(),
                        note.unwrap_or_default().to_owned(),
                    )
                }
                Ok(out) => {
                    let why = String::from_utf8_lossy(&out.stderr);
                    let why = why.trim().trim_start_matches("highdive: models: ");
                    (String::new(), why.to_owned())
                }
                Err(e) => (String::new(), e.to_string()),
            };
            let _ = gui.queue(move |prefs| {
                prefs.models_listed(
                    request.as_str().into(),
                    ids.as_str().into(),
                    problem.as_str().into(),
                )
            });
        });
    }
}
