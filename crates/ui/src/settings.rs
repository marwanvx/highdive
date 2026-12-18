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
        #[qinvokable]
        #[cxx_name = "saveKey"]
        fn save_key(self: Pin<&mut Preferences>, provider: QString, key: QString);

        #[qinvokable]
        #[cxx_name = "forgetKey"]
        fn forget_key(self: Pin<&mut Preferences>, provider: QString);

        /// Whether the keyring holds a key for this provider; answered by `keyState`.
        #[qinvokable]
        #[cxx_name = "checkKey"]
        fn check_key(self: Pin<&mut Preferences>, provider: QString);

        /// The models the chosen engine offers, asked of `highdive models`; answered by `modelsListed`.
        #[qinvokable]
        #[cxx_name = "listModels"]
        fn list_models(self: Pin<&mut Preferences>);

        /// One id per line, or why the engine could not list them.
        #[qsignal]
        #[cxx_name = "modelsListed"]
        fn models_listed(self: Pin<&mut Preferences>, ids: QString, problem: QString);

        /// A keyring answer: whether a key is saved, and what went wrong when something did.
        #[qsignal]
        #[cxx_name = "keyState"]
        fn key_state(self: Pin<&mut Preferences>, provider: QString, saved: bool, problem: QString);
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

    /// Run a keyring call off the GUI thread and report the state it leaves.
    fn keyring(
        self: std::pin::Pin<&mut Self>,
        provider: ffi::QString,
        call: impl FnOnce(&str) -> std::io::Result<()> + Send + 'static,
    ) {
        let gui = self.qt_thread();
        let name = provider.to_string();
        std::thread::spawn(move || {
            let result = call(&name).and_then(|()| secret::has(&name));
            let (saved, problem) = match result {
                Ok(saved) => (saved, String::new()),
                Err(e) => (secret::has(&name).unwrap_or(false), e.to_string()),
            };
            let _ = gui.queue(move |prefs| {
                prefs.key_state(name.as_str().into(), saved, problem.as_str().into())
            });
        });
    }

    fn save_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString, key: ffi::QString) {
        let key = key.to_string();
        self.keyring(provider, move |name| {
            if key.trim().is_empty() {
                return Err(std::io::Error::other("paste the key first"));
            }
            secret::store(name, key.trim())
        });
    }

    fn forget_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString) {
        self.keyring(provider, secret::forget);
    }

    fn check_key(self: std::pin::Pin<&mut Self>, provider: ffi::QString) {
        self.keyring(provider, |_| Ok(()));
    }

    /// The listing needs the engine, the keyring and the network, which live in `highdive`, not here.
    fn list_models(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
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
                prefs.models_listed(ids.as_str().into(), problem.as_str().into())
            });
        });
    }
}
