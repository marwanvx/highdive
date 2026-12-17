use cxx_qt::Threading;
use highdive_core::VoiceEvent;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Status = super::StatusRust;

        #[qinvokable]
        fn subscribe(self: Pin<&mut Status>);

        /// The stop button: the daemon's supervisor, on a thread of its own so a slow daemon cannot freeze the bar.
        #[qinvokable]
        fn stop(self: Pin<&mut Status>);

        #[qsignal]
        fn listening(self: Pin<&mut Status>, active: bool);

        #[qsignal]
        fn heard(self: Pin<&mut Status>, text: QString, done: bool);

        #[qsignal]
        fn status(self: Pin<&mut Status>, text: QString, state: QString);

        #[qsignal]
        fn disconnected(self: Pin<&mut Status>);
    }

    impl cxx_qt::Threading for Status {}
}

#[derive(Default)]
pub struct StatusRust;

impl ffi::Status {
    fn stop(self: std::pin::Pin<&mut Self>) {
        std::thread::spawn(|| {
            if let Err(err) = highdive_core::stop() {
                eprintln!("stop: {err}");
            }
        });
    }

    fn subscribe(self: std::pin::Pin<&mut Self>) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            if let Err(err) = highdive_core::subscribe(|event| {
                gui.queue(move |status| match event {
                    VoiceEvent::Listening => status.listening(true),
                    VoiceEvent::Idle => status.listening(false),
                    VoiceEvent::Heard { text, done } => status.heard(text.as_str().into(), done),
                    VoiceEvent::Status { state, text } => {
                        status.status(text.as_str().into(), state.as_str().into())
                    }
                })
                .is_ok()
            }) {
                eprintln!("status stream: {err}");
            }
            let _ = gui.queue(|status| status.disconnected());
        });
    }
}
