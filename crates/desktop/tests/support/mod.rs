//! Helpers for tests on a real Windows desktop: the test window (`examples/testwin`), waiting for conditions and a
//! screenshot when a test fails. Build the window first: `cargo build -p highdive-desktop --example testwin`.
#![allow(dead_code)] // Not every test file uses every helper.

use highdive_desktop::{Win32, capture::filter::Rect};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Condvar, Mutex, Once},
    time::{Duration, Instant},
};

/// Far above what anything here takes, so that only a real failure reaches it.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// The desktop, refused unless the machine is declared throwaway: these tests move the pointer and type.
pub fn desktop() -> Win32 {
    assert_eq!(
        std::env::var("HIGHDIVE_TEST_DESKTOP").as_deref(),
        Ok("1"),
        "these tests take over the screen; set HIGHDIVE_TEST_DESKTOP=1 only on a throwaway machine"
    );
    screenshot_failures();
    Win32::connect().unwrap()
}

/// Asks until the answer is there. For states no event announces.
pub fn wait_until<T>(what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = ask() {
            return found;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// On a panic, saves the whole screen under `HIGHDIVE_SHOTS`, when that is set.
fn screenshot_failures() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            report(panic);
            if let Some(folder) = std::env::var_os("HIGHDIVE_SHOTS") {
                let name = std::thread::current()
                    .name()
                    .unwrap_or("test")
                    .replace(':', "_");
                let path = PathBuf::from(folder).join(format!("{name}.png"));
                match screenshot(&path) {
                    Ok(()) => eprintln!("screen saved to {}", path.display()),
                    Err(e) => eprintln!("no screenshot: {e}"),
                }
            }
        }));
    });
}

pub fn screenshot(path: &Path) -> std::io::Result<()> {
    let desktop = Win32::connect()?;
    let monitors = desktop.monitors()?;
    let left = monitors.iter().map(|m| m.rect.x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.rect.y).min().unwrap_or(0);
    let right = monitors
        .iter()
        .map(|m| m.rect.x + m.rect.width)
        .max()
        .unwrap_or(0);
    let bottom = monitors
        .iter()
        .map(|m| m.rect.y + m.rect.height)
        .max()
        .unwrap_or(0);
    let frame = desktop.bitblt(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })?;
    let rgb: Vec<u8> = frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut png = png::Encoder::new(std::fs::File::create(path)?, frame.width, frame.height);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

/// Where cargo puts the test window: `examples` in the profile's folder, above wherever the test program itself is.
pub fn testwin() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    test.ancestors()
        .map(|folder| folder.join("examples/testwin.exe"))
        .find(|path| path.is_file())
        .expect("build the test window first: cargo build -p highdive-desktop --example testwin")
}

type Log = Arc<(Mutex<(Vec<Value>, bool)>, Condvar)>;

/// One running test window, ended when dropped.
pub struct TestWindow {
    child: Child,
    input: ChildStdin,
    log: Log,
    ready: Value,
}

impl TestWindow {
    /// `args` are the window's own options, listed in `examples/testwin`.
    pub fn open(args: &[&str]) -> Self {
        Self::start(&testwin(), args)
    }

    /// As [`open`](Self::open), running a copy of the window program.
    pub fn start(program: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let log = Log::default();
        let writer = log.clone();
        std::thread::spawn(move || {
            let (events, changed) = &*writer;
            for line in output.lines().map_while(Result::ok) {
                let event = serde_json::from_str(&line).expect("the test window writes JSON");
                events.lock().unwrap().0.push(event);
                changed.notify_all();
            }
            events.lock().unwrap().1 = true;
            changed.notify_all();
        });
        let mut window = Self {
            child,
            input,
            log,
            ready: Value::Null,
        };
        window.ready = window.wait(0, "the test window to open", |e| e["kind"] == "ready");
        window
    }

    pub fn id(&self) -> u64 {
        self.ready["hwnd"].as_u64().unwrap()
    }

    /// `client`, `edit`, `password`, `send`, `list` or `canvas`, on the screen in physical pixels, as it opened.
    pub fn rect(&self, name: &str) -> Rect {
        let r = &self.ready["rects"][name];
        let at = |i: usize| r[i].as_i64().expect("no such control") as i32;
        Rect {
            x: at(0),
            y: at(1),
            width: at(2),
            height: at(3),
        }
    }

    pub fn center(&self, name: &str) -> (f64, f64) {
        let r = self.rect(name);
        (f64::from(r.x + r.width / 2), f64::from(r.y + r.height / 2))
    }

    /// How many events have arrived: pass it to [`wait`](Self::wait) to look only at later ones.
    pub fn mark(&self) -> usize {
        self.log.0.lock().unwrap().0.len()
    }

    pub fn events(&self, since: usize) -> Vec<Value> {
        self.log.0.lock().unwrap().0[since..].to_vec()
    }

    /// The first event from `since` on that `wanted` accepts, waiting for it to arrive.
    pub fn wait(&self, since: usize, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let (events, changed) = &*self.log;
        let end = Instant::now() + PATIENCE;
        let mut guard = events.lock().unwrap();
        let mut seen = since;
        loop {
            if let Some(found) = guard.0[seen..].iter().find(|e| wanted(e)) {
                return found.clone();
            }
            seen = guard.0.len();
            let left = end.saturating_duration_since(Instant::now());
            assert!(!guard.1, "the test window ended while waiting for {what}");
            if left.is_zero() {
                drop(guard);
                panic!("timed out waiting for {what}\n{}", self.recent());
            }
            guard = changed.wait_timeout(guard, left).unwrap().0;
        }
    }

    /// Waits until the events from `since` on, taken together, satisfy `wanted`.
    pub fn until_events(&self, since: usize, what: &str, wanted: impl Fn(&[Value]) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !wanted(&self.events(since)) {
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}\n{}",
                self.recent()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The last input events, to say what did arrive when what was waited for did not.
    fn recent(&self) -> String {
        let events = self.log.0.lock().unwrap();
        let mut last: Vec<String> = events
            .0
            .iter()
            .filter(|e| e["kind"] != "message" && e["kind"] != "state" && e["action"] != "move")
            .rev()
            .take(20)
            .map(Value::to_string)
            .collect();
        last.reverse();
        format!("last input it got:\n{}", last.join("\n"))
    }

    /// Sends a command without waiting for it.
    pub fn send(&mut self, command: &str) {
        writeln!(self.input, "{command}").unwrap();
    }

    /// Sends a command and waits until the window has done it; false when it could not.
    pub fn command(&mut self, command: &str) -> bool {
        let since = self.mark();
        self.send(command);
        let done = self.wait(since, command, |e| {
            e["kind"] == "done" && e["command"] == command
        });
        done["ok"] == true
    }

    /// The fields and list as they are now: `edit`, `password`, `top`, `selected`, `foreground`.
    pub fn state(&mut self) -> Value {
        let since = self.mark();
        self.command("state");
        self.wait(since, "the state", |e| e["kind"] == "state")
    }

    /// Waits until the window's state satisfies `wanted`.
    pub fn until_state(&mut self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + PATIENCE;
        loop {
            let state = self.state();
            if wanted(&state) {
                return state;
            }
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}: {state}\n{}",
                self.recent()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
