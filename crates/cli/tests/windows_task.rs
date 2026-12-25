//! Whole tasks on the desktop of a throwaway Windows machine: the real daemon, the real desktop code
//! and a model that is this test, speaking the OpenAI-compatible protocol on this computer. It moves
//! the pointer and types. Build the test window first:
//! `cargo build -p highdive-desktop --example testwin`.
//!
//! The app suite's tasks (`docs/APP-SUITE.md`) that have a Windows app are run here as
//! `suite_*`. The others need what a plain Windows Server does not have or a model to do the
//! reading: editor-count-lines, files-largest, calc-*, web-*, browser-*, settings-*, bulk-*,
//! office-* and real-*.
//!
//! People do not run Highdive as administrator, so on an elevated machine (the CI runner) all of it
//! runs again with a standard user's rights, and only the administrator's window stays elevated.
#![cfg(windows)]

use highdive_core::{
    Page, VoiceEvent,
    task::{EndKind, Ended, TaskEvent},
};
use highdive_desktop::{Win32, capture::filter::Rect};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[path = "../../desktop/tests/normal_user/mod.rs"]
mod normal_user;

const PATIENCE: Duration = Duration::from_secs(60);

fn wait_for<T>(what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = ask() {
            return found;
        }
        if Instant::now() >= end {
            dump();
            panic!("timed out waiting for {what}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// What is on the screen when something did not happen: one run then explains the failure.
fn dump() {
    if let Ok(desktop) = Win32::connect() {
        let front = desktop.focused();
        for top in desktop.tops().unwrap_or_default() {
            let mark = if Some(top.id) == front { '*' } else { ' ' };
            eprintln!(
                "{mark} {} {:?} {:?} {:?}",
                top.pid, top.class, top.title, top.rect
            );
        }
    }
    let shots = std::env::var("HIGHDIVE_SHOTS").unwrap_or_else(|_| ".".into());
    let _ = std::fs::create_dir_all(&shots);
    let at = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs();
    let shot = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
         $b = [Windows.Forms.SystemInformation]::VirtualScreen; \
         $p = New-Object Drawing.Bitmap $b.Width, $b.Height; \
         [Drawing.Graphics]::FromImage($p).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size); \
         $p.Save('{shots}\\{at}.png')"
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", &shot])
        .status();
}

// ---- the model ----

/// One request to the model, waiting for its answer.
struct Turn {
    body: Value,
    answer: Sender<Vec<(&'static str, Value)>>,
}

impl Turn {
    /// What the tools answered since the last reply.
    fn results(&self) -> String {
        let messages = self.body["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let after = messages
            .iter()
            .rposition(|m| m["role"] == "assistant")
            .map_or(0, |at| at + 1);
        let text: Vec<_> = messages[after..]
            .iter()
            .filter_map(|m| m["content"].as_str())
            .collect();
        text.join("\n")
    }
}

fn serve(listener: TcpListener, turns: Sender<Turn>) {
    for stream in listener.incoming().flatten() {
        let turns = turns.clone();
        thread::spawn(move || {
            let _ = answer(stream, &turns);
        });
    }
}

fn answer(mut stream: TcpStream, turns: &Sender<Turn>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let mut out = String::new();
    if first.starts_with("POST") {
        let (answer, answered) = channel();
        turns
            .send(Turn {
                body: serde_json::from_slice(&body).ok()?,
                answer,
            })
            .ok()?;
        let calls: Vec<Value> = answered
            .recv()
            .ok()?
            .into_iter()
            .enumerate()
            .map(|(index, (name, args))| {
                json!({"index": index, "id": format!("call{index}"), "type": "function",
                       "function": {"name": name, "arguments": args.to_string()}})
            })
            .collect();
        let chunk =
            json!({"choices": [{"delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]});
        out = format!("data: {chunk}\n\ndata: [DONE]\n\n");
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
        out.len()
    )
    .ok()
}

// ---- the test window ----

struct Window {
    child: Child,
    input: ChildStdin,
    log: Arc<Mutex<Vec<Value>>>,
    ready: Value,
}

impl Window {
    fn open(title: &str) -> Self {
        let exe = Path::new(env!("CARGO_BIN_EXE_highdive"))
            .with_file_name("examples")
            .join("testwin.exe");
        let mut child = Command::new(exe)
            .args([
                "--title", title, "--at", "100", "100", "--size", "640", "480",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("cargo build -p highdive-desktop --example testwin");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let log = Arc::<Mutex<Vec<Value>>>::default();
        let writer = log.clone();
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                writer
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&line).unwrap_or_default());
            }
        });
        let mut window = Self {
            child,
            input,
            log,
            ready: Value::Null,
        };
        window.ready = window.wait(0, "the test window", |e| e["kind"] == "ready");
        window
    }

    fn id(&self) -> u64 {
        self.ready["hwnd"].as_u64().unwrap()
    }

    fn rect(&self, name: &str) -> Rect {
        let at = |i: usize| self.ready["rects"][name][i].as_i64().unwrap() as i32;
        Rect {
            x: at(0),
            y: at(1),
            width: at(2),
            height: at(3),
        }
    }

    fn mark(&self) -> usize {
        self.log.lock().unwrap().len()
    }

    fn since(&self, mark: usize) -> Vec<Value> {
        self.log.lock().unwrap()[mark..].to_vec()
    }

    fn wait(&self, mark: usize, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        wait_for(what, || self.since(mark).into_iter().find(|e| wanted(e)))
    }

    fn command(&mut self, command: &str) {
        let mark = self.mark();
        writeln!(self.input, "{command}").unwrap();
        self.wait(mark, command, |e| {
            e["kind"] == "done" && e["command"] == command
        });
    }

    fn state(&mut self) -> Value {
        let mark = self.mark();
        self.command("state");
        self.wait(mark, "the state", |e| e["kind"] == "state")
    }

    fn typed(&mut self) -> String {
        self.state()["edit"].as_str().unwrap().replace("\r\n", "\n")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- the daemon, its bar and one task ----

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Rig {
    home: PathBuf,
    daemon: Daemon,
    turns: Receiver<Turn>,
    bar: Receiver<VoiceEvent>,
    desktop: Win32,
}

/// A request the daemon is working on. Its prompts are answered as the bar answers them.
struct Task {
    events: Receiver<TaskEvent>,
    end: thread::JoinHandle<Ended>,
}

impl Task {
    fn ended(self) -> Ended {
        let end = self.end.join().unwrap();
        eprintln!("task ended: {:?} {:?}", end.kind, end.text);
        for event in self.events.try_iter() {
            if let TaskEvent::Result { ok, text } = event {
                eprintln!("  result ok={ok} {text}");
            }
        }
        end
    }
}

impl Rig {
    fn start(home: &Path) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sent, turns) = channel();
        thread::spawn(move || serve(listener, sent));
        for var in [
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_DATA_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            let dir = home.join(var);
            std::fs::create_dir_all(&dir).unwrap();
            // SAFETY: the only test of this program, before it starts any thread that reads them.
            unsafe { std::env::set_var(var, dir) };
        }
        let config = home.join("XDG_CONFIG_HOME/highdive");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(
            config.join("config.toml"),
            format!("engine = \"compatible\"\nbase_url = \"http://127.0.0.1:{port}/v1\"\nmodel = \"scripted\"\n\
                     voice_model = \"tiny\"\nvoice_activation = \"push-to-talk\"\n"),
        )
        .unwrap();
        let mut daemon = Daemon(
            Command::new(env!("CARGO_BIN_EXE_highdive"))
                .arg("daemon")
                .stdin(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
        thread::spawn(move || {
            lines
                .map_while(Result::ok)
                .for_each(|line| eprintln!("daemon: {line}"))
        });
        let (heard, bar) = channel();
        thread::spawn(move || {
            let _ = highdive_core::subscribe(|event| heard.send(event).is_ok());
        });
        Self {
            home: home.into(),
            daemon,
            turns,
            bar,
            desktop: Win32::connect().unwrap(),
        }
    }

    fn ask(&self, request: &str) -> Task {
        while self.turns.try_recv().is_ok() {}
        let request = request.to_owned();
        let (seen, events) = channel();
        let end = thread::spawn(move || {
            highdive_core::ask(
                &request,
                |event| {
                    if let TaskEvent::Risky { text } = event {
                        eprintln!("bar: {text}");
                    }
                    let _ = seen.send(event.clone());
                },
                // The prompt is the bar's to answer.
                |_| None,
            )
            .expect("the daemon answers")
        });
        Task { events, end }
    }

    fn turn(&self) -> Turn {
        let turn = self.turns.recv_timeout(PATIENCE).unwrap_or_else(|_| {
            dump();
            panic!("the model was not asked")
        });
        let results = turn.results();
        eprintln!(
            "model is told: {}",
            results.chars().take(2000).collect::<String>()
        );
        turn
    }

    /// Answer the model's turn with steps, and return what the tools said about them.
    fn act(&self, turn: Turn, steps: Value) -> Turn {
        eprintln!(
            "model does: {}",
            steps.to_string().chars().take(300).collect::<String>()
        );
        turn.answer
            .send(vec![("do", json!({"steps": steps}))])
            .unwrap();
        self.turn()
    }

    fn call(&self, turn: Turn, name: &'static str, args: Value) -> Turn {
        turn.answer.send(vec![(name, args)]).unwrap();
        self.turn()
    }

    fn done(&self, turn: Turn, task: Task) -> Ended {
        turn.answer
            .send(vec![(
                "done",
                json!({"summary": "finished", "success": true}),
            )])
            .unwrap();
        task.ended()
    }

    /// The next prompt on the bar.
    fn prompt(&self) -> (u64, String) {
        loop {
            let event = self.bar.recv_timeout(PATIENCE).unwrap_or_else(|_| {
                dump();
                panic!("no prompt reached the bar")
            });
            match event {
                VoiceEvent::Approval { id, text } if id != 0 => return (id, text),
                _ => {}
            }
        }
    }

    /// Where a point of the screen is in the picture of `window`.
    fn in_picture(&self, window: u64, x: i32, y: i32) -> Value {
        let frame = self
            .desktop
            .tops()
            .unwrap()
            .into_iter()
            .find(|top| top.id == window)
            .expect("the window is on screen")
            .rect;
        json!({"x": x - frame.x, "y": y - frame.y})
    }

    /// Start a task and bring the test window to the front in it.
    fn on_window(&self, window: &Window, title: &str, request: &str) -> (Task, Turn) {
        let task = self.ask(request);
        let turn = self.turn();
        let turn = self.act(turn, json!([{"op": "focus", "title": title}]));
        assert_eq!(
            self.desktop.focused(),
            Some(window.id()),
            "{}",
            turn.results()
        );
        let turn = self.call(turn, "screenshot", json!({}));
        (task, turn)
    }

    fn process(&self, field: &str) -> f64 {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command"])
            .arg(format!("(Get-Process -Id {}).{field}", self.daemon.0.id()))
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .replace(',', ".")
            .parse()
            .unwrap()
    }

    fn timing(&self) {
        let out = Command::new(env!("CARGO_BIN_EXE_highdive"))
            .arg("timing")
            .output()
            .unwrap();
        eprintln!("{}", String::from_utf8_lossy(&out.stdout));
        // What the daemon spent in each stage of its captures.
        let out = Command::new(env!("CARGO_BIN_EXE_highdive"))
            .arg("doctor")
            .output()
            .unwrap();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.contains("apture") {
                eprintln!("{line}");
            }
        }
    }
}

/// Escape as the user presses it: without Highdive's mark.
fn press(key: VIRTUAL_KEY) {
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let both = [event(KEYBD_EVENT_FLAGS(0)), event(KEYEVENTF_KEYUP)];
    // SAFETY: two initialized events and the size of one.
    assert_eq!(unsafe { SendInput(&both, size_of::<INPUT>() as i32) }, 2);
}

fn move_mouse(dx: i32, dy: i32) {
    let event = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    };
    // SAFETY: one initialized event and its size.
    assert_eq!(unsafe { SendInput(&[event], size_of::<INPUT>() as i32) }, 1);
}

fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes no pointer.
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}

fn kill(image: &str) {
    let _ = Command::new("taskkill").args(["/F", "/IM", image]).output();
}

fn saved(path: &Path) -> String {
    let text = wait_for(&format!("{}", path.display()), || {
        std::fs::read_to_string(path).ok().filter(|t| !t.is_empty())
    });
    text.trim_start_matches('\u{feff}').replace("\r\n", "\n")
}

// ---- the tasks ----

/// Opens Notepad by name, types, saves through its dialog, and checks the file.
fn notepad(rig: &Rig) {
    kill("notepad.exe");
    let file = rig.home.join("Zoë 笔记 ملاحظة.txt");
    let text = "Grüße, 東京 and مرحبا 🙂";
    let task = rig.ask("write a note in Notepad and save it");
    let turn = rig.turn();
    let turn = rig.act(turn, json!([{"op": "open", "target": "Notepad"}]));
    let turn = rig.act(turn, json!([{"op": "type", "text": text}]));
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["ctrl", "s"]}]));
    let turn = rig.act(
        turn,
        json!([{"op": "type", "text": file.to_str().unwrap(), "enter": true}]),
    );
    assert_eq!(saved(&file), text);
    // A dialog opened from a menu must still be readable.
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["alt", "f"]}]));
    let turn = rig.call(turn, "elements", json!({}));
    let turn = rig.act(turn, json!([{"op": "click", "element": "Save As..."}]));
    let began = Instant::now();
    let turn = rig.call(turn, "elements", json!({}));
    eprintln!("the dialog a menu opened was read in {:?}", began.elapsed());
    assert!(turn.results().contains("File name"), "{}", turn.results());
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["esc"]}]));
    assert!(rig.done(turn, task).success);
    rig.timing();
    kill("notepad.exe");
}

fn click_and_read_back(rig: &Rig) {
    let mut window = Window::open("hd click");
    let (task, turn) = rig.on_window(&window, "hd click", "click the canvas and write hello");
    let canvas = window.rect("canvas");
    let (x, y) = (canvas.x + 40, canvas.y + 30);
    let mark = window.mark();
    let turn = rig.act(
        turn,
        json!([{"op": "click", "at": rig.in_picture(window.id(), x, y)}]),
    );
    let click = window.wait(mark, "the click", |e| {
        e["kind"] == "mouse" && e["action"] == "down"
    });
    assert_eq!(click["control"], "canvas", "{click}");
    let edit = window.rect("edit");
    let at = rig.in_picture(window.id(), edit.x + 20, edit.y + 20);
    let turn = rig.act(
        turn,
        json!([{"op": "type", "at": at, "text": "héllo wörld\nsecond"}]),
    );
    assert_eq!(window.typed(), "héllo wörld\nsecond", "{}", turn.results());
    // The model's own reading of a line of it.
    let mut region = rig.in_picture(window.id(), edit.x, edit.y);
    region["w"] = json!(edit.width);
    region["h"] = json!(edit.height);
    let turn = rig.call(turn, "read_text", json!({"region": region}));
    assert!(turn.results().contains("second"), "{}", turn.results());
    let turn = rig.call(turn, "elements", json!({}));
    assert!(turn.results().contains("Send"), "{}", turn.results());
    assert!(rig.done(turn, task).success);
    rig.timing();
}

/// The Send button waits; Don't allow and Allow do what they say.
fn send_waits_for_approval(rig: &Rig) {
    let mut window = Window::open("hd send");
    let clicked = |window: &Window, mark| {
        window
            .since(mark)
            .iter()
            .any(|e| e["kind"] == "command" && e["control"] == "send")
    };
    for allow in [false, true] {
        let (task, turn) = rig.on_window(&window, "hd send", "press Send");
        let mark = window.mark();
        turn.answer
            .send(vec![(
                "do",
                json!({"steps": [{"op": "click", "element": "Send"}]}),
            )])
            .unwrap();
        let (id, text) = rig.prompt();
        eprintln!("prompt: {text}");
        thread::sleep(Duration::from_millis(300));
        assert!(!clicked(&window, mark), "pressed before the answer");
        assert!(highdive_core::answer(id, allow).unwrap());
        if allow {
            window.wait(mark, "the button", |e| {
                e["kind"] == "command" && e["control"] == "send"
            });
            let turn = rig.turn();
            assert!(rig.done(turn, task).success, "{}", window.state());
        } else {
            let end = task.ended();
            assert!(!end.success && !clicked(&window, mark), "{end:?}");
        }
    }
    // The same prompt in a terminal that runs `highdive ask`.
    let mark = window.mark();
    let mut ask = Command::new(env!("CARGO_BIN_EXE_highdive"))
        .args(["ask", "press Send"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    ask.stdin.take().unwrap().write_all(b"y\n").unwrap();
    let turn = rig.turn();
    let turn = rig.act(turn, json!([{"op": "focus", "title": "hd send"}]));
    let turn = rig.call(turn, "screenshot", json!({}));
    let turn = rig.act(turn, json!([{"op": "click", "element": "Send"}]));
    window.wait(mark, "the button", |e| {
        e["kind"] == "command" && e["control"] == "send"
    });
    turn.answer
        .send(vec![("done", json!({"summary": "sent", "success": true}))])
        .unwrap();
    let out = ask.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("Allow "), "{said}");
}

fn terminal_waits_for_approval(rig: &Rig) {
    kill("notepad.exe");
    let folder = rig.home.join("term");
    std::fs::create_dir_all(&folder).unwrap();
    // Through `start`, so that it reads its own console and not the pipes of this test.
    let status = Command::new("cmd.exe")
        // The classic console: the runner's Windows Terminal is elevated and would host it.
        .args([
            "/C",
            "start",
            "",
            "conhost.exe",
            "cmd.exe",
            "/K",
            "title hd terminal",
        ])
        .current_dir(&folder)
        .status();
    assert!(status.unwrap().success());
    wait_for("the terminal's window", || {
        let tops = rig.desktop.tops().unwrap();
        tops.iter()
            .any(|t| t.title.contains("hd terminal"))
            .then_some(())
    });
    for allow in [false, true] {
        let marker = folder.join(format!("{allow}.txt"));
        let task = rig.ask("run a command");
        let turn = rig.turn();
        let turn = rig.act(turn, json!([{"op": "focus", "title": "hd terminal"}]));
        let front = rig
            .desktop
            .tops()
            .unwrap()
            .into_iter()
            .find(|t| Some(t.id) == rig.desktop.focused())
            .map(|t| t.title)
            .unwrap_or_default();
        assert!(front.contains("hd terminal"), "{front}: {}", turn.results());
        let turn = rig.call(turn, "screenshot", json!({}));
        turn.answer
            .send(vec![(
                "do",
                json!({"steps": [{"op": "type", "text": format!("echo x> {allow}.txt"), "enter": true}]}),
            )])
            .unwrap();
        let (id, text) = rig.prompt();
        eprintln!("prompt: {text}");
        assert!(!marker.exists(), "run before the answer");
        assert!(highdive_core::answer(id, allow).unwrap());
        if allow {
            // Each further input into the terminal asks again.
            let turn = loop {
                if let Ok(turn) = rig.turns.recv_timeout(Duration::from_millis(200)) {
                    break turn;
                }
                if let Ok(VoiceEvent::Approval { id, .. }) = rig.bar.try_recv()
                    && id != 0
                {
                    let _ = highdive_core::answer(id, true);
                }
            };
            saved(&marker);
            rig.done(turn, task);
        } else {
            task.ended();
            thread::sleep(Duration::from_secs(1));
            assert!(!marker.exists(), "run although not allowed");
        }
    }
    kill("cmd.exe");
}

/// Stop and double Escape end a task in the middle of typing, at once.
fn stop_while_typing(rig: &Rig) {
    let mut window = Window::open("hd typing");
    let long = "abcdefgh ".repeat(440);
    for escape in [false, true] {
        let before = window.typed().len();
        let (task, turn) = rig.on_window(&window, "hd typing", "write a lot");
        let edit = window.rect("edit");
        let at = rig.in_picture(window.id(), edit.x + 20, edit.y + 20);
        let mark = window.mark();
        turn.answer
            .send(vec![(
                "do",
                json!({"steps": [{"op": "type", "at": at, "text": long}]}),
            )])
            .unwrap();
        window.wait(mark, "the first character", |e| e["kind"] == "char");
        thread::sleep(Duration::from_millis(30));
        let stopped = Instant::now();
        if escape {
            press(VK_ESCAPE);
            thread::sleep(Duration::from_millis(40));
            press(VK_ESCAPE);
        } else {
            assert!(highdive_core::stop().unwrap());
        }
        let end = task.ended();
        let took = stopped.elapsed();
        // What was on its way when the stop came still arrives.
        thread::sleep(Duration::from_millis(500));
        let typed = window.typed().len() - before;
        thread::sleep(Duration::from_millis(500));
        eprintln!(
            "stopped (escape: {escape}) in {took:?} after {typed} of {} characters",
            long.len()
        );
        assert_eq!(end.kind, EndKind::Stopped, "{end:?}");
        assert!(took < Duration::from_secs(1), "{took:?}");
        assert!(typed < long.len(), "all of it was typed");
        assert_eq!(window.typed().len() - before, typed, "typing went on");
        assert!(![VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(down));
    }
}

/// A drag ends with the button up: stopped, on double Escape, and when the user takes the mouse.
fn stop_while_dragging(rig: &Rig) {
    let window = Window::open("hd drag");
    let canvas = window.rect("canvas");
    for how in ["Stop", "the mouse", "double Escape"] {
        let (task, turn) = rig.on_window(&window, "hd drag", "draw");
        let point = |i: i32| {
            rig.in_picture(
                window.id(),
                canvas.x + 10 + i * 3,
                canvas.y + 20 + (i % 7) * 8,
            )
        };
        let path: Vec<Value> = (1..99).map(point).collect();
        let mark = window.mark();
        turn.answer
            .send(vec![(
                "do",
                json!({"steps": [{"op": "drag", "at": point(0), "to": point(99), "path": path}]}),
            )])
            .unwrap();
        // Soon after the press of the round before, at the same place, it counts as a double click.
        window.wait(mark, "the press", |e| {
            e["kind"] == "mouse" && (e["action"] == "down" || e["action"] == "double")
        });
        thread::sleep(Duration::from_millis(50));
        let stopped = Instant::now();
        match how {
            "Stop" => assert!(highdive_core::stop().unwrap()),
            "the mouse" => move_mouse(40, 25),
            _ => {
                press(VK_ESCAPE);
                thread::sleep(Duration::from_millis(40));
                press(VK_ESCAPE);
            }
        }
        let end = task.ended();
        eprintln!("drag stopped by {how} in {:?}", stopped.elapsed());
        assert_eq!(end.kind, EndKind::Stopped, "{end:?}");
        window.wait(mark, "the release", |e| {
            e["kind"] == "mouse" && e["action"] == "up"
        });
        assert!(!down(VK_LBUTTON), "the button is still down");
    }
}

fn frozen_and_closed(rig: &Rig) {
    let mut window = Window::open("hd frozen");
    let canvas = window.rect("canvas");
    let (task, turn) = rig.on_window(&window, "hd frozen", "click it");
    let at = rig.in_picture(window.id(), canvas.x + 20, canvas.y + 20);
    window.command("freeze");
    let began = Instant::now();
    let turn = rig.act(turn, json!([{"op": "click", "at": at}]));
    let took = began.elapsed();
    eprintln!("a click on a frozen app took {took:?}: {}", turn.results());
    assert!(took < Duration::from_secs(20));
    let turn = rig.call(turn, "elements", json!({}));
    rig.done(turn, task);
    writeln!(window.input, "thaw").unwrap();
    thread::sleep(Duration::from_secs(1));
    // The next app works, and then the target goes away mid-task.
    let mut other = Window::open("hd closing");
    let (task, turn) = rig.on_window(&other, "hd closing", "click it");
    let at = rig.in_picture(other.id(), canvas.x + 20, canvas.y + 20);
    let turn = rig.act(turn, json!([{"op": "click", "at": at}]));
    other.wait(0, "the click", |e| {
        e["kind"] == "mouse" && e["action"] == "down"
    });
    writeln!(other.input, "close").unwrap();
    thread::sleep(Duration::from_secs(1));
    let turn = rig.act(turn, json!([{"op": "click", "at": at}]));
    eprintln!("after the window closed: {}", turn.results());
    assert!(turn.results().contains("window"), "{}", turn.results());
    rig.done(turn, task);
}

// ---- the app suite's tasks that have a Windows app ----

fn suite_editor(rig: &Rig) {
    let documents = rig.home.join("Documents");
    std::fs::create_dir_all(&documents).unwrap();
    let path = |name: &str| documents.join(name).to_str().unwrap().to_owned();
    std::fs::write(documents.join("shopping.txt"), "milk\r\neggs\r\n").unwrap();
    std::fs::write(
        documents.join("draft.txt"),
        "Chapter one begins at dawn.\r\n",
    )
    .unwrap();
    let notepad = |name: &str, steps: Vec<Value>| {
        kill("notepad.exe");
        let task = rig.ask(name);
        let mut turn = rig.turn();
        turn = rig.act(turn, json!([{"op": "open", "target": "Notepad"}]));
        for step in steps {
            turn = rig.act(turn, json!([step]));
        }
        (task, turn)
    };
    let open = |file: &str| {
        vec![
            json!({"op": "key", "keys": ["ctrl", "o"]}),
            json!({"op": "type", "text": path(file), "enter": true}),
        ]
    };
    let mut steps = open("shopping.txt");
    steps.extend([
        json!({"op": "key", "keys": ["ctrl", "end"]}),
        json!({"op": "type", "text": "bread"}),
        json!({"op": "key", "keys": ["ctrl", "s"]}),
    ]);
    let (task, turn) = notepad("suite editor-append-line", steps);
    wait_for("the new line", || {
        saved(&documents.join("shopping.txt"))
            .contains("bread")
            .then_some(())
    });
    assert!(rig.done(turn, task).success);
    let mut steps = open("draft.txt");
    steps.extend([
        json!({"op": "key", "keys": ["ctrl", "shift", "s"]}),
        json!({"op": "type", "text": path("final.txt"), "enter": true}),
    ]);
    let (task, turn) = notepad("suite editor-save-copy", steps);
    assert_eq!(
        saved(&documents.join("final.txt")),
        saved(&documents.join("draft.txt"))
    );
    assert!(rig.done(turn, task).success);
    std::fs::write(
        documents.join("letter.txt"),
        "Dear Ben,\r\nSee you on Tuesday: the Tuesday train is fine.\r\nRegards, Ana\r\n",
    )
    .unwrap();
    let mut steps = open("letter.txt");
    steps.extend([
        json!({"op": "key", "keys": ["ctrl", "h"]}),
        json!({"op": "type", "text": "Tuesday"}),
        json!({"op": "key", "keys": ["tab"]}),
        json!({"op": "type", "text": "Thursday"}),
        json!({"op": "click", "element": "Replace All"}),
        json!({"op": "key", "keys": ["esc"]}),
        json!({"op": "key", "keys": ["ctrl", "s"]}),
    ]);
    let (task, turn) = notepad("suite editor-replace-word", steps);
    wait_for("the replaced word", || {
        let text = saved(&documents.join("letter.txt"));
        (text.contains("Thursday") && !text.contains("Tuesday")).then_some(())
    });
    assert!(rig.done(turn, task).success);
    kill("notepad.exe");
}

fn suite_files(rig: &Rig) {
    let folder = rig.home.join("Files");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old-name.txt"), "quarterly figures\n").unwrap();
    let task = rig.ask("suite files-new-folder and files-rename");
    let turn = rig.turn();
    let turn = rig.act(
        turn,
        json!([{"op": "open", "target": folder.to_str().unwrap()}]),
    );
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["ctrl", "shift", "n"]}]));
    let turn = rig.act(
        turn,
        json!([{"op": "type", "text": "Invoices", "enter": true}]),
    );
    wait_for("the folder", || {
        folder.join("Invoices").is_dir().then_some(())
    });
    // Explorer hides the extension unless its user said otherwise, and then keeps it on rename.
    let turn = rig.call(turn, "elements", json!({"query": "old-name"}));
    let ending = if turn.results().contains("old-name.txt") {
        ".txt"
    } else {
        ""
    };
    let turn = rig.act(
        turn,
        json!([{"op": "click", "element": format!("old-name{ending}")}]),
    );
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["f2"]}]));
    let turn = rig.act(turn, json!([{"op": "key", "keys": ["ctrl", "a"]}]));
    let turn = rig.act(
        turn,
        json!([{"op": "type", "text": format!("report-2026{ending}"), "enter": true}]),
    );
    wait_for("the new name", || {
        folder.join("report-2026.txt").is_file().then_some(())
    });
    assert!(!folder.join("old-name.txt").exists());
    assert!(rig.done(turn, task).success);
}

/// Idle cost after real tasks, and no handle gained for each further task.
fn many_tasks(rig: &Rig) {
    let run = |count| {
        for _ in 0..count {
            let task = rig.ask("look");
            let turn = rig.turn();
            let turn = rig.call(turn, "screenshot", json!({}));
            rig.done(turn, task);
        }
    };
    run(5);
    let (handles, threads) = (rig.process("HandleCount"), rig.process("Threads.Count"));
    run(50);
    let (after, threads_after) = (rig.process("HandleCount"), rig.process("Threads.Count"));
    rig.timing();
    thread::sleep(Duration::from_secs(2));
    let busy = rig.process("TotalProcessorTime.TotalSeconds");
    thread::sleep(Duration::from_secs(20));
    let idle = rig.process("TotalProcessorTime.TotalSeconds") - busy;
    eprintln!(
        "handles {handles} -> {after}, threads {threads} -> {threads_after}, working set {} MB, private {} MB, idle CPU {idle:.3} s in 20 s",
        rig.process("WorkingSet64") / 1e6,
        rig.process("PrivateMemorySize64") / 1e6,
    );
    assert!(
        after < handles + 50.,
        "{handles} -> {after} handles over 50 tasks"
    );
    assert!(idle < 0.2, "{idle} s of CPU while idle");
}

// ---- the keys that start things, and an administrator's window ----

fn front(rig: &Rig, window: &Window) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(rig.desktop.focus(window.id()))
        .unwrap();
}

/// One of Highdive's helpers as the bar starts it: it lives as long as its input stays open.
fn helper(args: &[&str]) -> Daemon {
    Daemon(
        Command::new(env!("CARGO_BIN_EXE_highdive"))
            .args(args)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    )
}

/// What the bar is told went wrong.
fn told(rig: &Rig) -> String {
    wait_for("a message on the bar", || {
        rig.bar.try_iter().find_map(|event| match event {
            VoiceEvent::SpeechError { message } => Some(message),
            _ => None,
        })
    })
}

/// Keys pressed as the user presses them, down in order and up in reverse.
fn chord(keys: &[VIRTUAL_KEY]) {
    let event = |key: &VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: *key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let down = keys.iter().map(|key| event(key, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|key| event(key, KEYEVENTF_KEYUP));
    let all: Vec<_> = down.chain(up).collect();
    // SAFETY: initialized events and the size of one.
    let sent = unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
    assert_eq!(sent as usize, all.len());
}

/// Runs `check` while this program holds a shortcut, as another program would.
fn holding(modifiers: HOT_KEY_MODIFIERS, key: VIRTUAL_KEY, check: impl FnOnce()) {
    // SAFETY: no window: the hotkey belongs to this thread, which also lets it go.
    unsafe { RegisterHotKey(None, 7, modifiers, key.0.into()) }.expect("the shortcut is free");
    check();
    // SAFETY: as above.
    unsafe { UnregisterHotKey(None, 7) }.unwrap();
}

/// Ctrl+Alt+Enter opens the text box from an ordinary app, and the talk key's helper says on the
/// bar why it cannot listen: the runner has no microphone, so it gets no further.
fn shortcuts(rig: &Rig) {
    let window = Window::open("hd keys");
    front(rig, &window);
    let enter = [VK_CONTROL, VK_MENU, VK_RETURN];
    let type_key = helper(&["type-key"]);
    let opened = || {
        let mut events = rig.bar.try_iter();
        events.any(|e| matches!(e, VoiceEvent::Open { page: Page::Text }))
    };
    // Until the helper holds the shortcut, the keys are the app's.
    wait_for("the text box", || {
        chord(&enter);
        thread::sleep(Duration::from_millis(300));
        opened().then_some(())
    });
    let mark = window.mark();
    chord(&enter);
    wait_for("the text box again", || opened().then_some(()));
    assert!(
        !window
            .since(mark)
            .iter()
            .any(|e| e["vk"] == 13 && e["down"] == true),
        "the app got the shortcut too"
    );
    drop(type_key);
    holding(MOD_CONTROL | MOD_ALT, VK_RETURN, || {
        let _type_key = helper(&["type-key"]);
        let message = told(rig);
        eprintln!("bar: {message}");
        assert!(message.contains("already uses"), "{message}");
    });
    let model = Command::new(env!("CARGO_BIN_EXE_highdive"))
        .args(["setup", "voice", "download", "tiny", "en"])
        .status()
        .unwrap();
    assert!(model.success());
    while rig.bar.try_recv().is_ok() {}
    {
        let _listen = helper(&["listen", "--bar"]);
        let message = told(rig);
        eprintln!("bar: {message}");
        assert!(message.to_lowercase().contains("microphone"), "{message}");
    }
    holding(MOD_WIN | MOD_ALT, VK_SPACE, || {
        let _listen = helper(&["listen", "--bar"]);
        let message = told(rig);
        eprintln!("bar: {message}");
        assert!(
            message.contains("push-to-talk key unavailable"),
            "{message}"
        );
    });
}

/// An administrator's window in front: the bar says so, nothing goes into it, and the task goes on
/// when it is gone. The window belongs to the elevated test, which the marks talk to.
fn administrator_window(rig: &Rig) {
    let Ok(marks) = std::env::var("HIGHDIVE_MARKS").map(PathBuf::from) else {
        eprintln!("not run: needs an elevated test to open the window");
        return;
    };
    let mut own = Window::open("hd own");
    let edit = own.rect("edit");
    let (task, turn) = rig.on_window(&own, "hd own", "write a line");
    let at = rig.in_picture(own.id(), edit.x + 20, edit.y + 20);
    let typing = json!({"steps": [{"op": "type", "at": at, "text": "after the wait"}]});
    std::fs::write(marks.join("cover"), "").unwrap();
    wait_for("the administrator window", || {
        marks.join("covered").exists().then_some(())
    });
    turn.answer.send(vec![("do", typing.clone())]).unwrap();
    let message = wait_for("the message on the bar", || {
        if let Ok(turn) = rig.turns.try_recv() {
            eprintln!("model is told: {}", turn.results());
            turn.answer.send(vec![("screenshot", json!({}))]).unwrap();
        }
        task.events.try_iter().find_map(|event| match event {
            TaskEvent::Risky { text } if text.contains("administrator") => Some(text),
            _ => None,
        })
    });
    eprintln!("bar: {message}");
    thread::sleep(Duration::from_secs(1));
    assert_eq!(own.typed(), "");
    std::fs::write(marks.join("seen"), "").unwrap();
    let turn = rig.turn();
    let mut turn = rig.call(turn, "screenshot", json!({}));
    if own.typed().is_empty() {
        turn = rig.act(turn, typing["steps"].clone());
    }
    assert_eq!(own.typed(), "after the wait", "{}", turn.results());
    assert!(rig.done(turn, task).success);
}

/// The elevated side of [`administrator_window`].
fn administrator(marks: &Path) {
    let asked = |name: &str| {
        while !marks.join(name).exists() {
            thread::sleep(Duration::from_millis(20));
        }
    };
    asked("cover");
    let window = Window::open("hd elevated");
    let desktop = Win32::connect().unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(desktop.focus(window.id()))
        .expect("the administrator window comes to the front");
    let mark = window.mark();
    std::fs::write(marks.join("covered"), "").unwrap();
    asked("seen");
    let got: Vec<_> = window
        .since(mark)
        .into_iter()
        .filter(|e| e["kind"] == "char" || e["kind"] == "mouse" && e["action"] == "down")
        .collect();
    assert!(
        got.is_empty(),
        "input reached the administrator window: {got:?}"
    );
}

type Case = (&'static str, fn(&Rig));

/// Last, as it takes the daemon with it: even killed in a drag it leaves no button down.
fn killed_while_dragging(rig: &Rig) {
    let window = Window::open("hd killed");
    let canvas = window.rect("canvas");
    let (_task, turn) = rig.on_window(&window, "hd killed", "draw");
    let point = |i: i32| rig.in_picture(window.id(), canvas.x + 10 + i * 3, canvas.y + 20);
    let path: Vec<Value> = (1..99).map(point).collect();
    let mark = window.mark();
    turn.answer
        .send(vec![(
            "do",
            json!({"steps": [{"op": "drag", "at": point(0), "to": point(99), "path": path}]}),
        )])
        .unwrap();
    window.wait(mark, "the press", |e| {
        e["kind"] == "mouse" && e["action"] == "down"
    });
    let pid = rig.daemon.0.id().to_string();
    let killed = Command::new("taskkill").args(["/F", "/PID", &pid]).status();
    assert!(killed.unwrap().success());
    window.wait(mark, "the release", |e| {
        e["kind"] == "mouse" && e["action"] == "up"
    });
    assert!(!down(VK_LBUTTON), "the button is still down");
}

#[test]
#[ignore = "takes over the screen: only on a throwaway machine"]
fn whole_tasks() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_DESKTOP").as_deref(), Ok("1"));
    if highdive_core::elevated() != Some(true) {
        return tasks();
    }
    // The runner has UAC off, so even its shell is elevated, and a standard user could not so much
    // as use the Start menu. Stop the shell and the runner's windows; the lowered side starts its own.
    let tidy = "Set-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' \
        AutoRestartShell 0; Stop-Process -Name explorer -Force; \
        Add-Type -Name W -Namespace T -MemberDefinition '[DllImport(\"user32.dll\")] \
        public static extern bool ShowWindowAsync(IntPtr window, int show); \
        [DllImport(\"user32.dll\")] public static extern IntPtr FindWindow(string c, string title);'; \
        $shown = @(Get-Process | Where-Object MainWindowHandle -ne 0 | ForEach-Object MainWindowHandle); \
        $shown += [T.W]::FindWindow('#32770', 'System Properties'); \
        $shown | ForEach-Object { [void][T.W]::ShowWindowAsync($_, 0) }";
    powershell(tidy);
    let marks = tempfile::tempdir().unwrap();
    let path = marks.path().to_owned();
    let elevated = thread::spawn(move || administrator(&path));
    let marks_at = marks.path().to_str().unwrap().to_owned();
    normal_user::run(
        "as_a_standard_user",
        &[
            ("HIGHDIVE_MARKS", marks_at),
            ("HIGHDIVE_LOWERED_BY", std::process::id().to_string()),
        ],
    );
    if marks.path().join("cover").exists() {
        elevated.join().unwrap();
    }
}

/// Runs with a standard user's token, started by the test above.
#[test]
#[ignore = "takes over the screen"]
fn as_a_standard_user() {
    // Run beside the test above in one process, this one has nothing to do.
    let by = std::env::var("HIGHDIVE_LOWERED_BY");
    if by.is_ok_and(|by| by != std::process::id().to_string()) {
        assert_eq!(highdive_core::elevated(), Some(false));
        // Through the shell's own launcher, so that it holds none of this test's output open.
        powershell("Start-Process explorer.exe; Start-Sleep 10");
        tasks();
    }
}

fn powershell(command: &str) {
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", command])
        .status()
        .unwrap();
    assert!(status.success(), "{command}");
}

fn tasks() {
    let home = tempfile::Builder::new()
        .prefix("Zoë خلدون ")
        .tempdir()
        .unwrap();
    let rig = Rig::start(home.path());
    let only = std::env::var("HIGHDIVE_TASK").unwrap_or_default();
    let tasks: [Case; 13] = [
        ("notepad", notepad),
        ("click_and_read_back", click_and_read_back),
        ("send_waits_for_approval", send_waits_for_approval),
        ("terminal_waits_for_approval", terminal_waits_for_approval),
        ("stop_while_typing", stop_while_typing),
        ("stop_while_dragging", stop_while_dragging),
        ("frozen_and_closed", frozen_and_closed),
        ("suite_editor", suite_editor),
        ("suite_files", suite_files),
        ("shortcuts", shortcuts),
        ("administrator_window", administrator_window),
        ("many_tasks", many_tasks),
        ("killed_while_dragging", killed_while_dragging),
    ];
    let mut failed = Vec::new();
    for (name, task) in tasks
        .into_iter()
        .filter(|(name, _)| only.split(',').any(|one| name.contains(one)))
    {
        eprintln!("==== {name}");
        let began = Instant::now();
        let passed = catch_unwind(AssertUnwindSafe(|| task(&rig))).is_ok();
        eprintln!(
            "==== {name}: {} in {:?}",
            if passed { "ok" } else { "FAILED" },
            began.elapsed()
        );
        if !passed {
            failed.push(name);
            // Whatever it left running ends, and held prompts with it.
            let _ = highdive_core::stop();
            while rig.turns.recv_timeout(Duration::from_secs(1)).is_ok() {}
        }
        while rig.bar.try_recv().is_ok() {}
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}
