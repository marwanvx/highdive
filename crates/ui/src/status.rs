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

        /// `bar` is true for the bar alone: only it shows the subtitle style and the desktop's look, so only
        /// it reads them (the look costs three `gsettings` processes each time).
        #[qinvokable]
        fn subscribe(self: Pin<&mut Status>, bar: bool);

        /// The stop button: the daemon's supervisor, on a thread of its own so a slow daemon cannot freeze the bar.
        #[qinvokable]
        fn stop(self: Pin<&mut Status>);

        #[qinvokable]
        fn microphone(self: &Status, enabled: bool) -> bool;

        #[qinvokable]
        #[cxx_name = "voiceRunning"]
        fn voice_running(self: &Status) -> bool;

        /// The text box: a typed request goes the way a spoken one does, on a thread of its own.
        #[qinvokable]
        fn submit(self: Pin<&mut Status>, text: QString, prompt: u64);

        /// The text box opened or closed; a running task holds its actions while it is open.
        #[qinvokable]
        fn composing(self: &Status, open: bool);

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
        #[cxx_name = "talkTimedOut"]
        fn talk_timed_out(self: Pin<&mut Status>);

        #[qsignal]
        fn status(self: Pin<&mut Status>, text: QString, state: QString);

        /// The subtitle look from config.toml: colour and background as `#rrggbb`, size in pixels.
        #[qsignal]
        fn style(self: Pin<&mut Status>, color: QString, background: QString, size: u32);

        /// The desktop's text scale, high contrast and animations.
        #[qsignal]
        fn appearance(
            self: Pin<&mut Status>,
            text_scale: f64,
            high_contrast: bool,
            animations: bool,
        );

        /// Where windows may go on the X screen (the desktop's panel and dock excluded), in pixels; all zero
        /// when the session does not say.
        #[qsignal]
        #[cxx_name = "workArea"]
        fn work_area(self: Pin<&mut Status>, x: i32, y: i32, width: i32, height: i32);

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

        #[qsignal]
        fn disconnected(self: Pin<&mut Status>);
    }

    impl cxx_qt::Threading for Status {}
}

#[derive(Default)]
pub struct StatusRust {
    voice: std::sync::Mutex<Option<std::process::Child>>,
}

/// The work area the desktop publishes on the root window (`_NET_WORKAREA` of the current desktop): the
/// screen without the panel and the dock. A bar placed inside it never covers either.
fn work_area() -> Option<(i32, i32, i32, i32)> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt},
    };
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let cardinals = |name: &[u8], count: u32| {
        let reply = conn
            .get_property(false, root, atom(name)?, AtomEnum::CARDINAL, 0, count)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect::<Vec<u32>>())
    };
    let desktop = cardinals(b"_NET_CURRENT_DESKTOP", 1)
        .and_then(|d| d.first().copied())
        .unwrap_or(0) as usize;
    let areas = cardinals(b"_NET_WORKAREA", 4 * 64)?;
    let a = areas.get(desktop * 4..desktop * 4 + 4)?;
    Some((a[0] as i32, a[1] as i32, a[2] as i32, a[3] as i32))
}

impl ffi::Status {
    fn voice_running(&self) -> bool {
        let mut slot = self.voice.lock().unwrap();
        if slot
            .as_mut()
            .is_some_and(|p| matches!(p.try_wait(), Ok(None)))
        {
            return true;
        }
        *slot = None;
        false
    }

    fn microphone(&self, enabled: bool) -> bool {
        use std::process::{Command, Stdio};
        let mut slot = self.voice.lock().unwrap();
        if !enabled {
            if let Some(mut child) = slot.take() {
                drop(child.stdin.take());
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            return false;
        }
        if slot.is_none() {
            *slot = std::env::current_exe()
                .and_then(|exe| {
                    Command::new(exe.with_file_name("highdive"))
                        .args(["listen", "--bar"])
                        .stdin(Stdio::piped())
                        .spawn()
                })
                .ok();
        }
        slot.is_some()
    }

    fn answer(self: std::pin::Pin<&mut Self>, id: u64, yes: bool) {
        std::thread::spawn(move || match highdive_core::answer(id, yes) {
            Ok(true) => {}
            Ok(false) => eprintln!("that prompt is already over"),
            Err(err) => eprintln!("answer: {err}"),
        });
    }

    fn composing(&self, open: bool) {
        std::thread::spawn(move || {
            if let Err(err) = highdive_core::composing(open) {
                eprintln!("composing: {err}");
            }
        });
    }

    fn submit(self: std::pin::Pin<&mut Self>, text: ffi::QString, prompt: u64) {
        let text = text.to_string();
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            // Normal task outcomes already arrive on the subscription.
            let context = highdive_core::InputContext {
                prompt: (prompt != 0).then_some(prompt),
                stops: None,
                typed: true,
            };
            let result = highdive_core::say_from(&text, context);
            if let Ok(highdive_core::Said::Ended(end)) = &result
                && end.admission_refused()
            {
                let message = end.text.clone();
                let _ =
                    gui.queue(move |status| status.status(message.as_str().into(), "busy".into()));
            } else if result.is_err() {
                let _ = gui.queue(|status| {
                    status.status(
                        "Could not reach Highdive. Check the daemon and try again.".into(),
                        "failed".into(),
                    )
                });
            }
        });
    }

    fn stop(self: std::pin::Pin<&mut Self>) {
        std::thread::spawn(|| {
            if let Err(err) = highdive_core::stop() {
                eprintln!("stop: {err}");
            }
        });
    }

    fn subscribe(self: std::pin::Pin<&mut Self>, bar: bool) {
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            // The style is read again at request boundaries, so a change by the agent shows on its next reply.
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
            // Read again when a reply or a new turn starts, so a changed accessibility setting shows
            // without a restart.
            // On a thread of its own: gsettings is a process, and the event stream must not wait for it.
            let show_appearance = |gui: &cxx_qt::CxxQtThread<ffi::Status>| {
                let gui = gui.clone();
                std::thread::spawn(move || {
                    let (x, y, w, h) = work_area().unwrap_or_default();
                    let _ = gui.queue(move |status| status.work_area(x, y, w, h));
                    let look = highdive_core::appearance::read();
                    let _ = gui.queue(move |status| {
                        status.appearance(look.text_scale, look.high_contrast, look.animations)
                    });
                });
            };
            if bar {
                show_style(&gui);
                show_appearance(&gui);
            }
            if let Err(err) = highdive_core::subscribe(|event| {
                if bar
                    && (matches!(
                        event,
                        VoiceEvent::Heard { .. } | VoiceEvent::Push { down: true }
                    ) || matches!(&event, VoiceEvent::Status { state, .. } if matches!(state.as_str(), "done" | "partial" | "failed" | "stopped")))
                {
                    show_style(&gui);
                    show_appearance(&gui);
                }
                gui.queue(move |status| match event {
                    VoiceEvent::Push { down } => status.push(down),
                    VoiceEvent::Partial { text } => status.partial(text.as_str().into()),
                    VoiceEvent::Level { percent } => status.level(percent),
                    VoiceEvent::Speaking { active } => status.speaking(active),
                    VoiceEvent::Listening => status.listening(true),
                    VoiceEvent::Idle => status.listening(false),
                    VoiceEvent::Heard { text, done } => status.heard(text.as_str().into(), done),
                    VoiceEvent::SpeechError { message } => {
                        status.status(message.as_str().into(), "failed".into())
                    }
                    VoiceEvent::Retry { text } => status.retry(text.as_str().into()),
                    VoiceEvent::TalkTimedOut => status.talk_timed_out(),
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
