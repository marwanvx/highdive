use cxx_qt::Threading;
use highdive_core::secret;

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

        /// Every setting from config.toml as JSON `{config, tiers, palette}`, or `{error}`.
        #[qinvokable]
        fn snapshot(self: &Preferences) -> QString;

        /// `{"setting": "value", ...}`: saved together or not at all. Empty on success, else why not.
        #[qinvokable]
        fn change(self: &Preferences, changes: QString) -> QString;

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

        /// What each language has locally and what is installed, asked of `highdive setup voice languages`;
        /// answered by `voiceLanguagesListed`.
        #[qinvokable]
        #[cxx_name = "listVoiceLanguages"]
        fn list_voice_languages(self: Pin<&mut Preferences>, request: QString);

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

        /// One id per line, or why the engine could not list them.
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

        /// A keyring answer: whether a key is saved, and what went wrong when something did.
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
pub struct PreferencesRust;

impl ffi::Preferences {
    fn snapshot(&self) -> ffi::QString {
        match highdive_core::settings_json() {
            Ok(json) => json,
            Err(err) => serde_json::json!({ "error": err.to_string() }).to_string(),
        }
        .as_str()
        .into()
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
            let (saved, problem) = match call(&name) {
                Ok(()) => match secret::has(&name) {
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
            secret::store(name, key.trim())
        });
    }

    fn forget_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString, request: ffi::QString) {
        self.keyring(provider, request, secret::forget);
    }

    fn check_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString, request: ffi::QString) {
        self.keyring(provider, request, |_| Ok(()));
    }

    fn is_gnome_wayland(&self) -> bool {
        highdive_core::DesktopSession::current().gnome_wayland()
    }

    fn check_gnome_bridge(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let report = std::env::current_exe()
                .map(|exe| exe.with_file_name("highdive"))
                .and_then(|exe| {
                    std::process::Command::new(exe)
                        .args(["doctor", "--gnome-bridge"])
                        .output()
                })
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

    /// Model files and what is installed are known to `highdive`, which owns the voice crate.
    fn list_voice_languages(self: std::pin::Pin<&mut Self>, request: ffi::QString) {
        let gui = self.qt_thread();
        let request = request.to_string();
        std::thread::spawn(move || {
            let run = std::env::current_exe()
                .map(|exe| exe.with_file_name("highdive"))
                .and_then(|exe| {
                    std::process::Command::new(exe)
                        .args(["setup", "voice", "languages", "--json"])
                        .output()
                });
            let (report, problem) = match run {
                Ok(out) if out.status.success() => (
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::new(),
                ),
                Ok(out) => (
                    String::new(),
                    String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                ),
                Err(e) => (String::new(), e.to_string()),
            };
            let _ = gui.queue(move |prefs| {
                prefs.voice_languages_listed(
                    request.as_str().into(),
                    report.as_str().into(),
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
            let run = std::env::current_exe()
                .map(|exe| exe.with_file_name("highdive"))
                .and_then(|exe| std::process::Command::new(exe).arg("models").output());
            let (ids, problem) = match run {
                Ok(out) if out.status.success() => (
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::new(),
                ),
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
