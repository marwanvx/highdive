use cxx_qt::Threading;
use highdive_core::VoiceEvent;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qpoint.h");
        type QPoint = cxx_qt_lib::QPoint;
        include!("QtGui/QCursor");
        type QCursor;
        /// Asks the window system where the pointer is now, in the units windows are placed in.
        #[Self = "QCursor"]
        fn pos() -> QPoint;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Status = super::StatusRust;

        /// Live events, the subtitle style and the desktop's look.
        #[qinvokable]
        fn subscribe(self: Pin<&mut Status>);

        /// On a thread of its own, so a slow daemon cannot freeze the bar.
        #[qinvokable]
        fn stop(self: Pin<&mut Status>);

        #[qinvokable]
        /// Start or end the listener, which waits for the talk key with the microphone closed.
        #[qinvokable]
        fn listen(self: &Status, enabled: bool) -> bool;
        /// Where the pointer is on the screens: what a dragged window follows. Its own idea of its place lags while
        /// the window system has yet to move it, so nothing may be added to that.
        #[qinvokable]
        fn pointer(self: &Status) -> QPoint;

        /// The mic button, told to the running listener.
        #[qinvokable]
        fn microphone(self: &Status, enabled: bool) -> bool;

        #[qinvokable]
        #[cxx_name = "voiceRunning"]
        fn voice_running(self: &Status) -> bool;

        /// The text-box shortcut, for as long as the bar runs, whether or not the microphone is on. Again: with the
        /// shortcut the settings hold now.
        #[qinvokable]
        #[cxx_name = "typeKey"]
        fn type_key(self: &Status);

        /// The text box: a typed request goes the way a spoken one does, on a thread of its own.
        #[qinvokable]
        fn submit(self: Pin<&mut Status>, text: QString, prompt: u64);

        /// The text box opened or closed; a running task holds its actions while it is open.
        #[qinvokable]
        fn composing(self: &Status, open: bool);

        /// For the debug log: a bar that is gone while a task runs.
        #[qinvokable]
        fn shown(self: &Status, how: &QString);

        /// Tell the window system which parts of our window `title` are in use: only those take clicks and are
        /// hidden from the agent (`X11::own_windows`, the box around them). `parts` holds x, y, width and height
        /// of each, in pixels; none leaves the whole window. What a resize uncovers is transparent from then
        /// on, not black.
        #[qinvokable]
        fn settle(self: &Status, title: &QString, parts: &QString);

        /// Windows: ask for the work area of the monitor at this screen origin, answered by `workArea`.
        #[qinvokable]
        fn locate(self: Pin<&mut Status>, x: i32, y: i32, scale: f64);

        /// Windows: the height of a title bar in the units of a screen with this scale.
        #[qinvokable]
        #[cxx_name = "titleBar"]
        fn title_bar(self: &Status, scale: f64) -> i32;

        /// Windows: a window of ours that fell under an ordinary one comes back on top.
        #[qinvokable]
        #[cxx_name = "keepOnTop"]
        fn keep_on_top(self: &Status);

        /// Windows: the text box with this title takes the keyboard.
        #[qinvokable]
        #[cxx_name = "takeKeyboard"]
        fn take_keyboard(self: &Status, title: &QString);

        /// Windows: the keyboard returns to the window that had it.
        #[qinvokable]
        #[cxx_name = "giveBack"]
        fn give_back(self: &Status);

        #[qsignal]
        fn listening(self: Pin<&mut Status>, active: bool);
        #[qsignal]
        fn push(self: Pin<&mut Status>, down: bool);
        #[qsignal]
        fn level(self: Pin<&mut Status>, percent: u8);
        #[qsignal]
        fn speaking(self: Pin<&mut Status>, active: bool);
        /// A live model: connecting, listening, speaking, working, ready, waiting or ended.
        #[qsignal]
        #[cxx_name = "liveState"]
        fn live_state(
            self: Pin<&mut Status>,
            state: QString,
            text: QString,
            hears: bool,
            screen: bool,
        );

        /// A typed request is for the live model: hand it to the listener with `tell`.
        #[qsignal]
        #[cxx_name = "forLive"]
        fn for_live(self: Pin<&mut Status>, text: QString);

        /// Give the listener what the user typed; false when it does not run.
        #[qinvokable]
        fn tell(self: &Status, text: &QString) -> bool;

        #[qsignal]
        fn heard(self: Pin<&mut Status>, text: QString, done: bool);

        #[qsignal]
        fn retry(self: Pin<&mut Status>, text: QString);

        #[qsignal]
        #[cxx_name = "talkTimedOut"]
        fn talk_timed_out(self: Pin<&mut Status>);

        #[qsignal]
        fn status(self: Pin<&mut Status>, text: QString, state: QString);

        /// The look of the replies from config.toml: colour and background as `#rrggbb`, size in pixels, and
        /// where the user put them (`reply_place`).
        #[qsignal]
        fn style(
            self: Pin<&mut Status>,
            color: QString,
            background: QString,
            size: u32,
            place: QString,
        );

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

        /// Windows: ask for administrator rights and end once the user has agreed to them.
        #[qinvokable]
        #[cxx_name = "restartAsAdministrator"]
        fn restart_as_administrator(self: Pin<&mut Status>);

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
    keys: std::sync::Mutex<Option<std::process::Child>>,
}

/// A `highdive` that lives as long as the pipe to it: it ends with the bar, even if Qt crashes.
fn helper(args: &[&str]) -> Option<std::process::Child> {
    use std::process::Stdio;
    crate::highdive()
        .ok()?
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
        .ok()
}

fn end(child: Option<std::process::Child>) {
    if let Some(mut child) = child {
        drop(child.stdin.take());
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// The work area the desktop publishes on the root window (`_NET_WORKAREA` of the current desktop): the
/// screen without the panel and the dock. A bar placed inside it never covers either.
#[cfg(target_os = "linux")]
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

/// Our mapped or unmapped window with this title: another program may use the same one.
#[cfg(target_os = "linux")]
fn own_window(
    conn: &x11rb::rust_connection::RustConnection,
    root: u32,
    title: &str,
) -> Option<u32> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let (name, pid, any) = (atom(b"_NET_WM_NAME")?, atom(b"_NET_WM_PID")?, AtomEnum::ANY);
    // A window manager may have put it in a frame, so it is not always a child of the root.
    let clients = conn
        .get_property(
            false,
            root,
            atom(b"_NET_CLIENT_LIST")?,
            AtomEnum::WINDOW,
            0,
            4096,
        )
        .ok()?
        .reply()
        .ok()?;
    let children = conn.query_tree(root).ok()?.reply().ok()?.children;
    let asked: Vec<_> = clients
        .value32()
        .into_iter()
        .flatten()
        .chain(children)
        .filter_map(|w| {
            Some((
                w,
                conn.get_property(false, w, name, any, 0, 64).ok()?,
                conn.get_property(false, w, pid, any, 0, 1).ok()?,
            ))
        })
        .collect();
    asked.into_iter().find_map(|(w, name, pid)| {
        let ours = pid.reply().ok()?.value32()?.next()? == std::process::id();
        (ours && name.reply().ok()?.value == title.as_bytes()).then_some(w)
    })
}

/// See `Status::settle`.
#[cfg(target_os = "linux")]
fn settle(title: &str, areas: &[x11rb::protocol::xproto::Rectangle]) -> Option<()> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::{
        shape::{ConnectionExt as _, SK, SO},
        xproto::{ChangeWindowAttributesAux, ClipOrdering, ConnectionExt as _},
    };
    let (conn, screen) = x11rb::connect(None).ok()?;
    let window = own_window(&conn, conn.setup().roots[screen].root, title)?;
    let clear = ChangeWindowAttributesAux::new().background_pixel(0);
    conn.change_window_attributes(window, &clear).ok()?;
    if !areas.is_empty() {
        let name = format!("_NET_WM_CM_S{screen}");
        let compositor = conn
            .intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?;
        let owner = conn
            .get_selection_owner(compositor.atom)
            .ok()?
            .reply()
            .ok()?;
        // Without a compositor what is transparent shows black, so there the rest is cut off.
        let kinds: &[SK] = if owner.owner == 0 {
            &[SK::INPUT, SK::BOUNDING]
        } else {
            &[SK::INPUT]
        };
        for &kind in kinds {
            conn.shape_rectangles(SO::SET, kind, ClipOrdering::UNSORTED, window, 0, 0, areas)
                .ok()?;
        }
    }
    // Before the next frame is drawn, not some time after it.
    conn.get_input_focus().ok()?.reply().ok()?;
    Some(())
}

/// Read again when a reply or a new turn starts, so a changed accessibility setting shows without a restart.
/// On a thread of its own: gsettings is a process, and the event stream must not wait for it.
#[cfg(target_os = "linux")]
fn show_appearance(gui: &cxx_qt::CxxQtThread<ffi::Status>) {
    let gui = gui.clone();
    std::thread::spawn(move || {
        let (x, y, w, h) = work_area().unwrap_or_default();
        let _ = gui.queue(move |status| status.work_area(x, y, w, h));
        let look = highdive_core::appearance::read();
        let _ = gui.queue(move |status| {
            status.appearance(look.text_scale, look.high_contrast, look.animations)
        });
    });
}

/// The work area is asked for by `locate`.
#[cfg(windows)]
fn show_appearance(gui: &cxx_qt::CxxQtThread<ffi::Status>) {
    let _ = gui.queue(|status| {
        let look = crate::windows::appearance();
        status.appearance(look.text_scale, look.high_contrast, look.animations)
    });
}

/// The numbers of `Status::settle`, four to a part.
fn parts(numbers: &str) -> Vec<[i32; 4]> {
    let numbers: Vec<i32> = numbers
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    numbers.as_chunks().0.to_vec()
}

impl ffi::Status {
    #[cfg(windows)]
    fn settle(&self, title: &ffi::QString, areas: &ffi::QString) {
        crate::windows::settle(&title.to_string(), &parts(&areas.to_string()));
    }

    #[cfg(target_os = "linux")]
    fn settle(&self, title: &ffi::QString, areas: &ffi::QString) {
        let areas: Vec<_> = parts(&areas.to_string())
            .into_iter()
            .map(|[x, y, width, height]| x11rb::protocol::xproto::Rectangle {
                x: x as i16,
                y: y as i16,
                width: width as u16,
                height: height as u16,
            })
            .collect();
        settle(&title.to_string(), &areas);
    }

    #[cfg_attr(not(windows), allow(unused_variables, unused_mut))]
    fn locate(mut self: std::pin::Pin<&mut Self>, x: i32, y: i32, scale: f64) {
        #[cfg(windows)]
        if let Some((x, y, w, h)) = crate::windows::work_area(x, y, scale) {
            self.as_mut().work_area(x, y, w, h);
        }
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    fn title_bar(&self, scale: f64) -> i32 {
        #[cfg(windows)]
        return crate::windows::title_bar(scale);
        #[cfg(not(windows))]
        0
    }

    fn keep_on_top(&self) {
        #[cfg(windows)]
        crate::windows::keep_on_top();
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    fn take_keyboard(&self, title: &ffi::QString) {
        #[cfg(windows)]
        crate::windows::take_keyboard(&title.to_string());
    }

    fn give_back(&self) {
        #[cfg(windows)]
        crate::windows::give_back();
    }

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

    fn listen(&self, enabled: bool) -> bool {
        let mut slot = self.voice.lock().unwrap();
        end(slot.take());
        if enabled {
            *slot = helper(&["listen", "--bar"]);
        }
        slot.is_some()
    }

    fn pointer(&self) -> ffi::QPoint {
        ffi::QCursor::pos()
    }

    fn microphone(&self, enabled: bool) -> bool {
        self.write(if enabled { "open" } else { "close" })
    }

    fn tell(&self, text: &ffi::QString) -> bool {
        self.write(&serde_json::Value::from(text.to_string()).to_string())
    }

    fn write(&self, line: &str) -> bool {
        let mut slot = self.voice.lock().unwrap();
        let pipe = slot.as_mut().and_then(|child| child.stdin.as_mut());
        pipe.is_some_and(|pipe| {
            std::io::Write::write_all(pipe, format!("{line}\n").as_bytes()).is_ok()
        })
    }

    fn type_key(&self) {
        let mut slot = self.keys.lock().unwrap();
        end(slot.take());
        *slot = helper(&["type-key"]);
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
            } else if let Ok(highdive_core::Said::Live) = result {
                let _ = gui.queue(move |status| status.for_live(text.as_str().into()));
            } else if let Ok(highdive_core::Said::Answered(false)) = result {
                // A typed yes or no answers only the question that was open when the box opened.
                let _ = gui.queue(|status| {
                    status.status(
                        "That answer did not count: the question had changed. Use its buttons."
                            .into(),
                        "busy".into(),
                    )
                });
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

    fn restart_as_administrator(self: std::pin::Pin<&mut Self>) {
        #[cfg(windows)]
        {
            let gui = self.qt_thread();
            // The bar never takes the foreground by itself, and Windows only flashes a taskbar
            // button for a question asked from behind.
            crate::windows::take_keyboard("Highdive");
            // On a thread of its own: the call lasts as long as Windows's question.
            std::thread::spawn(move || {
                let start =
                    std::env::current_exe().map(|bar| bar.with_file_name("Start Highdive.exe"));
                match start.and_then(|start| highdive_core::run_elevated(&start, "--restart")) {
                    // The bar ends, and the daemon with it, as when the daemon goes.
                    Ok(true) => {
                        let _ = gui.queue(|status| status.disconnected());
                    }
                    Ok(false) => {
                        let _ = gui.queue(|_| crate::windows::give_back());
                    }
                    Err(error) => {
                        let why = format!("Could not restart as administrator: {error}");
                        let _ = gui.queue(move |status| {
                            crate::windows::give_back();
                            status.status(why.as_str().into(), "busy".into())
                        });
                    }
                }
            });
        }
    }

    fn shown(&self, how: &ffi::QString) {
        use highdive_core::debuglog::{Entry, record};
        record(Entry::Bar {
            state: match how.to_string().as_str() {
                "hidden" => "hidden",
                "minimized" => "minimized",
                "closed" => "closed",
                _ => "shown",
            },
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
        // Windows says when a setting changes.
        #[cfg(windows)]
        {
            show_appearance(&gui);
            let gui = gui.clone();
            crate::windows::on_settings_change(move || show_appearance(&gui));
        }
        #[cfg(feature = "test-driver")]
        if std::env::var_os("HIGHDIVE_UI_DRIVER").is_some() {
            return;
        }
        std::thread::spawn(move || {
            // The style is read again at request boundaries, so a change by the agent shows on its next reply.
            let show_style = |gui: &cxx_qt::CxxQtThread<ffi::Status>| {
                if let Ok(s) = highdive_core::subtitle_style() {
                    let place = highdive_core::reply_place().unwrap_or_default();
                    let _ = gui.queue(move |status| {
                        status.style(
                            s.color.as_str().into(),
                            s.background.as_str().into(),
                            s.size,
                            place.as_str().into(),
                        )
                    });
                }
            };
            show_style(&gui);
            show_appearance(&gui);
            if let Err(err) = highdive_core::subscribe(|event| {
                if matches!(
                    event,
                    VoiceEvent::Heard { .. } | VoiceEvent::Push { down: true }
                ) || matches!(&event, VoiceEvent::Status { state, .. } if matches!(state.as_str(), "done" | "partial" | "failed" | "stopped"))
                {
                    show_style(&gui);
                    show_appearance(&gui);
                }
                gui.queue(move |status| match event {
                    VoiceEvent::Push { down } => status.push(down),
                    VoiceEvent::Level { percent } => status.level(percent),
                    VoiceEvent::Speaking { active } => status.speaking(active),
                    VoiceEvent::Live {
                        state,
                        text,
                        hears,
                        screen,
                    } => status.live_state(
                        state.as_str().into(),
                        text.as_str().into(),
                        hears,
                        screen,
                    ),
                    VoiceEvent::Listening => status.listening(true),
                    // The daemon keeps these for itself.
                    VoiceEvent::Words { .. } => {}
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
                    // The overlay takes both: an object is the pointer, a list is the drawing.
                    VoiceEvent::Pointer { cue } => {
                        let json = serde_json::to_string(&cue).unwrap_or_else(|_| "{}".into());
                        status.annotate(json.as_str().into(), 0)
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
