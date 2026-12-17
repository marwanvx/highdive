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

        /// The text box: a typed request goes the way a spoken one does, on a thread of its own.
        #[qinvokable]
        fn submit(self: Pin<&mut Status>, text: QString);

        #[qsignal]
        fn listening(self: Pin<&mut Status>, active: bool);
        #[qsignal]
        fn push(self: Pin<&mut Status>, down: bool);
        #[qsignal]
        fn level(self: Pin<&mut Status>, percent: u8);
        #[qsignal]
        fn partial(self: Pin<&mut Status>, text: QString);
        #[qsignal]
        fn speaking(self: Pin<&mut Status>, active: bool);

        #[qsignal]
        fn heard(self: Pin<&mut Status>, text: QString, done: bool);

        #[qsignal]
        fn retry(self: Pin<&mut Status>, text: QString);

        #[qsignal]
        fn status(self: Pin<&mut Status>, text: QString, state: QString);

        /// The subtitle look from config.toml: colour and background as `#rrggbb`, size in pixels.
        #[qsignal]
        fn style(self: Pin<&mut Status>, color: QString, background: QString, size: u32);

        /// The agent's drawing as JSON shapes; empty shapes clear it.
        #[qsignal]
        fn annotate(self: Pin<&mut Status>, shapes: QString, seconds: u32);

        /// A prompt waits for the user; id 0 means there is none now.
        #[qsignal]
        fn approval(self: Pin<&mut Status>, id: u64, text: QString);

        /// Allow or Deny for the prompt with this id: a late or repeated click is refused by the daemon.
        #[qinvokable]
        fn answer(self: Pin<&mut Status>, id: u64, yes: bool);

        /// Another process asked for a window of the bar: `settings` or `text`.
        #[qsignal]
        fn opened(self: Pin<&mut Status>, page: QString);

        /// The bar's Settings button: asks the daemon, which tells every window of the bar (the page is one).
        #[qinvokable]
        #[cxx_name = "openPage"]
        fn open_page(self: Pin<&mut Status>, page: QString);

        #[qsignal]
        fn disconnected(self: Pin<&mut Status>);
    }

    impl cxx_qt::Threading for Status {}
}

#[derive(Default)]
pub struct StatusRust;

impl ffi::Status {
    fn answer(self: std::pin::Pin<&mut Self>, id: u64, yes: bool) {
        std::thread::spawn(move || match highdive_core::answer(id, yes) {
            Ok(true) => {}
            Ok(false) => eprintln!("that prompt is already over"),
            Err(err) => eprintln!("answer: {err}"),
        });
    }

    fn submit(self: std::pin::Pin<&mut Self>, text: ffi::QString) {
        let text = text.to_string();
        std::thread::spawn(move || {
            // The bar's own subscription shows what the agent does; only a failure is reported here.
            if let Err(err) = highdive_core::say(&text) {
                eprintln!("say: {err}");
            }
        });
    }

    fn open_page(self: std::pin::Pin<&mut Self>, page: ffi::QString) {
        let page = match page.to_string().as_str() {
            "settings" => highdive_core::Page::Settings,
            _ => highdive_core::Page::Text,
        };
        std::thread::spawn(move || match highdive_core::open(page) {
            Ok(true) => {}
            Ok(false) => eprintln!("open: no bar is listening"),
            Err(err) => eprintln!("open: {err}"),
        });
    }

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
            // The style is read again at every status line, so a change by the agent shows on its next reply.
            let show_style = |gui: &cxx_qt::CxxQtThread<ffi::Status>| {
                if let Ok(s) = highdive_core::subtitle_style() {
                    let _ = gui.queue(move |status| {
                        status.style(
                            s.color.as_str().into(),
                            s.background.as_str().into(),
                            s.size,
                        )
                    });
                }
            };
            show_style(&gui);
            if let Err(err) = highdive_core::subscribe(|event| {
                if matches!(event, VoiceEvent::Status { .. }) {
                    show_style(&gui);
                }
                gui.queue(move |status| match event {
                    VoiceEvent::Push { down } => status.push(down),
                    VoiceEvent::Partial { text } => status.partial(text.as_str().into()),
                    VoiceEvent::Level { percent } => status.level(percent),
                    VoiceEvent::Speaking { active } => status.speaking(active),
                    VoiceEvent::Listening => status.listening(true),
                    VoiceEvent::Idle => status.listening(false),
                    VoiceEvent::Heard { text, done } => status.heard(text.as_str().into(), done),
                    VoiceEvent::Retry { text } => status.retry(text.as_str().into()),
                    VoiceEvent::Approval { id, text } => status.approval(id, text.as_str().into()),
                    VoiceEvent::Annotate { shapes, seconds } => {
                        let json = serde_json::to_string(&shapes).unwrap_or_else(|_| "[]".into());
                        status.annotate(json.as_str().into(), seconds)
                    }
                    VoiceEvent::Open { page } => status.opened(
                        match page {
                            highdive_core::Page::Settings => "settings",
                            highdive_core::Page::Text => "text",
                        }
                        .into(),
                    ),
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
