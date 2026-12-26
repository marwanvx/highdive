#![cfg(windows)]
//! Pictures of the real desktop of a throwaway Windows machine; see `windows.rs` for how to run these.

mod normal_user;
mod support;

use highdive_desktop::{
    Method, Monitor, Screen, Win32,
    capture::{
        Frame,
        filter::{ModelFrame, Rect},
    },
};
use std::{
    io,
    os::windows::process::CommandExt,
    process::{Child, Command},
    time::{Duration, Instant},
};
use support::{TestWindow, desktop, wait_until};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Gdi::*,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::GetCurrentProcess,
        },
        UI::WindowsAndMessaging::{
            HWND_NOTOPMOST, HWND_TOPMOST, PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowPos, WM_CLOSE,
        },
    },
    core::PCWSTR,
};

const MAGENTA: [u8; 3] = [255, 0, 255];
const GREY: [u8; 3] = [0xE0, 0xE0, 0xE0];
const BLACK: [u8; 3] = [0, 0, 0];
const METHODS: [Method; 2] = [Method::Graphics, Method::Gdi];

fn primary(desktop: &Win32) -> Monitor {
    desktop.monitors().unwrap()[0]
}

fn pid(desktop: &Win32, window: &TestWindow) -> u32 {
    let tops = desktop.tops().unwrap();
    tops.iter().find(|top| top.id == window.id()).unwrap().pid
}

fn rect_of(desktop: &Win32, id: u64) -> Rect {
    let tops = desktop.tops().unwrap();
    tops.iter().find(|top| top.id == id).unwrap().rect
}

fn pixel(frame: &Frame, x: i32, y: i32) -> [u8; 3] {
    let at = (y as usize * frame.width as usize + x as usize) * 4;
    frame.pixels[at..at + 3].try_into().unwrap()
}

/// The pixel of a model frame at a point of the screen, the frame starting at `origin`.
fn at(frame: &ModelFrame, origin: Rect, (x, y): (i32, i32)) -> [u8; 3] {
    let at = ((y - origin.y) as usize * frame.width as usize + (x - origin.x) as usize) * 3;
    frame.bgr[at..at + 3].try_into().unwrap()
}

fn middle(r: Rect) -> (i32, i32) {
    (r.x + r.width / 2, r.y + r.height / 2)
}

fn look(screen: &mut Screen, ours: u32) -> io::Result<ModelFrame> {
    screen
        .capture_for_model(|pid| pid == ours, |_, _| Ok(()))
        .map(|(frame, _)| frame)
}

/// Looks until the answer is the wanted one: a window takes a moment to be drawn.
fn look_until(
    screen: &mut Screen,
    ours: u32,
    what: &str,
    wanted: impl Fn(&ModelFrame) -> bool,
) -> ModelFrame {
    wait_until(what, || look(screen, ours).ok().filter(&wanted))
}

fn refusal(screen: &mut Screen, ours: u32, words: &str) {
    wait_until(words, || match look(screen, ours) {
        Err(error) if error.to_string().contains(words) => {
            println!("refused: {error}");
            Some(())
        }
        _ => None,
    });
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_model_gets_the_focused_window_exact_to_its_edges() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let window = TestWindow::open(&["--borderless", "--at", "101", "103", "--size", "401", "303"]);
    desktop.focus(window.id()).await.unwrap();
    let client = window.rect("client");
    let (right, bottom) = (client.x + 400, client.y + 302);
    let (mid_x, mid_y) = middle(client);
    // Blue, green, red: top red, bottom green, left blue, right yellow.
    let edges = [
        ((client.x, client.y), [0, 0, 255]),
        ((mid_x, client.y), [0, 0, 255]),
        ((right, client.y), [0, 0, 255]),
        ((mid_x, bottom), [0, 255, 0]),
        ((client.x, mid_y), [255, 0, 0]),
        ((right, mid_y), [0, 255, 255]),
    ];
    let frame = look_until(&mut screen, 0, "the edges", |f| {
        (f.width, f.height) == (401, 303) && edges.iter().all(|&(p, c)| at(f, client, p) == c)
    });
    assert_eq!(frame.bgr.len(), 401 * 303 * 3);
    // Whichever is chosen here, the filter cuts the other's picture at the same pixels.
    for method in METHODS {
        let (scene, monitor) = screen.scene(|_| false).unwrap();
        let picture = screen.grab_with(method, &monitor).unwrap();
        let cut = scene.filter_fitting(&picture).unwrap();
        assert_eq!((cut.width, cut.height), (401, 303), "{method:?}");
        for (point, colour) in edges {
            assert_eq!(at(&cut, client, point), colour, "{method:?} at {point:?}");
        }
    }
    drop(window);

    // With a frame and title: what is drawn of it, not the invisible resize borders.
    let window = TestWindow::open(&["--at", "200", "200"]);
    desktop.focus(window.id()).await.unwrap();
    let client = window.rect("client");
    let (whole, shown) = (rect_of(&desktop, window.id()), middle(client).1);
    let frame = look_until(&mut screen, 0, "the decorated window", |f| {
        at(f, whole, (client.x, shown)) == [255, 0, 0]
    });
    println!("frame bounds {whole:?}, client {client:?}");
    assert_eq!(
        (frame.width as i32, frame.height as i32),
        (whole.width, whole.height)
    );
    assert_eq!(
        at(&frame, whole, (client.x + client.width - 1, shown)),
        [0, 255, 255]
    );
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn what_covers_the_window_is_black_and_its_menu_is_not() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let mut window = TestWindow::open(&["--title", "Highdive target", "--at", "40", "60"]);
    let mut other = TestWindow::open(&[
        "--title",
        "Highdive other",
        "--borderless",
        "--topmost",
        "--at",
        "300",
        "350",
        "--size",
        "200",
        "100",
    ]);
    let bar = TestWindow::open(&[
        "--title",
        "Highdive bar",
        "--borderless",
        "--topmost",
        "--tool",
        "--at",
        "420",
        "200",
        "--size",
        "150",
        "40",
    ]);
    let ours = pid(&desktop, &bar);
    desktop.focus(window.id()).await.unwrap();
    let whole = rect_of(&desktop, window.id());
    let (covering, bar_at) = (other.rect("client"), bar.rect("client"));
    let black = |f: &ModelFrame, r: Rect| {
        [
            (r.x, r.y),
            middle(r),
            (r.x + r.width - 1, r.y + r.height - 1),
        ]
        .iter()
        .all(|&p| at(f, whole, p) == BLACK)
    };
    let beside = (covering.x - 1, covering.y + 50);
    let masked =
        |f: &ModelFrame| black(f, covering) && black(f, bar_at) && at(f, whole, beside) != BLACK;
    look_until(&mut screen, ours, "the covered parts in black", masked);

    // Of one of ours that is cut to a region, only that part is black: the rest shows what is behind.
    let window_of = |w: &TestWindow| HWND(w.id() as *mut _);
    // SAFETY: a window that lives for the test; Windows owns a region it accepts.
    unsafe {
        let part = CreateRectRgn(0, 0, bar_at.width / 2, bar_at.height);
        assert_ne!(SetWindowRgn(window_of(&bar), Some(part), true), 0);
    }
    let half = Rect {
        width: bar_at.width / 2,
        ..bar_at
    };
    look_until(&mut screen, ours, "only the bar's part in black", |f| {
        black(f, half) && at(f, whole, (bar_at.x + bar_at.width - 1, bar_at.y)) != BLACK
    });
    // SAFETY: as above; no region gives the whole window back.
    unsafe { assert_ne!(SetWindowRgn(window_of(&bar), None, true), 0) };
    look_until(&mut screen, ours, "the covered parts in black", masked);

    // Hidden from capture, the covering window would show what is behind it: still black.
    assert!(other.command("hide"));
    let raw = wait_until("it to leave the screen's own picture", || {
        let frame = screen.grab(&primary(&desktop)).unwrap();
        (pixel(&frame, middle(covering).0, middle(covering).1) != GREY).then_some(frame)
    });
    drop(raw);
    look_until(&mut screen, ours, "the hidden cover still black", masked);
    drop(other);

    window.send("menu");
    let menu = wait_until("the menu to open", || {
        desktop
            .tops()
            .unwrap()
            .into_iter()
            .find(|t| t.class == "#32768")
    });
    println!("menu {:?} over window {whole:?}", menu.rect);
    let inside = middle(menu.rect);
    look_until(&mut screen, ours, "the app's own menu kept", |f| {
        at(f, whole, inside) != BLACK && black(f, bar_at)
    });
    window.send("cancel");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_window_that_cannot_be_shown_is_refused_by_name() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let mut window = TestWindow::open(&["--title", "Highdive target"]);
    desktop.focus(window.id()).await.unwrap();
    look(&mut screen, 0).unwrap();

    assert!(window.command("hide"));
    refusal(&mut screen, 0, "hides itself from screen capture");
    assert!(window.command("show"));
    assert!(window.command("fade"));
    refusal(&mut screen, 0, "see-through");
    assert!(window.command("solid"));
    wait_until("a picture again", || look(&mut screen, 0).ok());

    let cover = TestWindow::open(&[
        "--title",
        "Highdive cover",
        "--topmost",
        "--at",
        "0",
        "0",
        "--size",
        "900",
        "700",
    ]);
    desktop.focus(window.id()).await.unwrap();
    refusal(&mut screen, 0, "testwin.exe has a window over the whole");
    drop(cover);

    desktop.focus(window.id()).await.unwrap();
    let ours = pid(&desktop, &window);
    refusal(&mut screen, ours, "Highdive's own window");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_picture_shows_what_was_drawn_just_before() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let client = window.rect("client");
    let probe = (client.x + 4, client.y + client.height / 2);
    let monitor = primary(&desktop);
    wait_until("the window drawn", || {
        let frame = screen.grab(&monitor).unwrap();
        (pixel(&frame, probe.0, probe.1) == GREY).then_some(())
    });
    let mut magenta = false;
    for method in METHODS {
        let mut stale = 0;
        for _ in 0..100 {
            assert!(window.command("paint"));
            magenta = !magenta;
            let frame = screen.grab_with(method, &monitor).unwrap();
            let want = if magenta { MAGENTA } else { GREY };
            stale += usize::from(pixel(&frame, probe.0, probe.1) != want);
        }
        println!("{method:?}: {stale} of 100 pictures missed what was just drawn");
        assert_eq!(stale, 0, "{method:?}");
    }
    // What waiting for the compositor buys.
    let mut stale = 0;
    for _ in 0..100 {
        assert!(window.command("paint"));
        magenta = !magenta;
        let frame = desktop.bitblt(monitor.rect).unwrap();
        let want = if magenta { MAGENTA } else { GREY };
        stale += usize::from(pixel(&frame, probe.0, probe.1) != want);
    }
    println!("without waiting for the compositor: {stale} of 100 missed it");

    // A still screen: no window changes, and a picture still comes, at once.
    let before = screen.grab_with(Method::Gdi, &monitor).unwrap().timestamp;
    std::thread::sleep(Duration::from_secs(3));
    for method in METHODS {
        let start = Instant::now();
        let frame = screen.grab_with(method, &monitor).unwrap();
        println!(
            "{method:?} of a still screen in {:?}, stamped {:?} after one taken 3 s before",
            start.elapsed(),
            frame.timestamp.checked_sub(before)
        );
    }
}

fn private_bytes() -> usize {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: the structure is as long as said.
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut counters).cast(),
            size_of_val(&counters) as u32,
        )
    }
    .unwrap();
    counters.PrivateUsage
}

fn timed(label: &str, count: usize, mut take: impl FnMut() -> io::Result<()>) {
    let mut times: Vec<Duration> = (0..count)
        .map(|_| {
            let start = Instant::now();
            take().unwrap();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "{label}: {count} times, median {:?}, p95 {:?}, worst {:?}",
        times[count / 2],
        times[count * 95 / 100],
        times[count - 1]
    );
}

#[tokio::test]
#[ignore = "takes over the screen"]
// Short enough for every push; raise the counts to choose between the methods again.
async fn capture_speed_and_memory() {
    let desktop = desktop();
    let monitor = primary(&desktop);
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let start = Instant::now();
    let mut screen = Screen::new(desktop);
    println!("set up in {:?}", start.elapsed());
    for method in METHODS {
        let start = Instant::now();
        screen.grab_with(method, &monitor).unwrap();
        println!(
            "{method:?} first picture of {:?}: {:?}",
            monitor.rect,
            start.elapsed()
        );
    }
    for method in METHODS {
        timed(&format!("{method:?}"), 50, || {
            screen.grab_with(method, &monitor).map(drop)
        });
    }
    timed("Graphics through half floats", 50, || {
        screen.grab_hdr(&monitor, 1.0).map(drop)
    });
    timed("BitBlt without waiting for the compositor", 50, || {
        desktop.bitblt(monitor.rect).map(drop)
    });
    timed("the whole model picture", 50, || {
        look(&mut screen, 0).map(drop)
    });

    for method in METHODS {
        for _ in 0..20 {
            screen.grab_with(method, &monitor).unwrap();
        }
        let before = private_bytes();
        for _ in 0..200 {
            screen.grab_with(method, &monitor).unwrap();
        }
        let grown = private_bytes().saturating_sub(before);
        println!("{method:?}: {grown} bytes more after 200 pictures");
        assert!(grown < 32 << 20, "{method:?} keeps memory");
    }

    // The path an HDR screen takes gives the same picture of an ordinary one.
    let plain = screen.grab_with(Method::Graphics, &monitor).unwrap();
    let float = screen.grab_hdr(&monitor, 1.0).unwrap();
    let area = window.rect("client");
    let mut worst = 0;
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            for (a, b) in pixel(&plain, x, y).iter().zip(pixel(&float, x, y)) {
                worst = worst.max(a.abs_diff(b));
            }
        }
    }
    println!("half floats differ by at most {worst}");
    assert!(worst <= 1);
}

/// A canvas the graphics processor draws, and a video playing what a second canvas shows: green and orange, each
/// 200 by 150.
const PAGE: &str = "<title>HighdiveEdge</title><body style='background:#38a'>Highdive<br>
<canvas id=g width=200 height=150></canvas><canvas id=s width=200 height=150 hidden></canvas>
<video id=v width=200 height=150 autoplay muted></video>
<script>
// Edge's graphics process may restart; the canvas comes back only if the page asks for it.
g.addEventListener('webglcontextlost', e => e.preventDefault());
const gl = g.getContext('webgl'), flat = s.getContext('2d');
v.srcObject = s.captureStream(30);
(function draw() {
  flat.fillStyle = '#f80';
  flat.fillRect(0, 0, 200, 150);
  if (gl) { gl.clearColor(0, 1, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT); }
  document.title = 'HighdiveEdge gl=' + !!gl + ' video=' + v.currentTime.toFixed(0);
  requestAnimationFrame(draw);
})();
</script>";

/// Pixels of about this colour (blue, green, red): video is not exact to the last step.
fn near(frame: &Frame, want: [u8; 3]) -> usize {
    frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p.iter().zip(want).all(|(&a, b)| a.abs_diff(b) <= 12))
        .count()
}

/// A WPF window with its own transparency, as launchers and chat programs have: 200 wide opaque magenta, 100 half
/// transparent green, 100 nothing.
const WPF: &str = "Add-Type -AssemblyName PresentationFramework
$window = New-Object Windows.Window -Property @{ Title = 'HighdiveWpf'; WindowStyle = 'None'; AllowsTransparency = $true;
  Background = 'Transparent'; Left = 100; Top = 100; Width = 400; Height = 300 }
$canvas = New-Object Windows.Controls.Canvas
foreach ($bar in @(@(0, 200, '#FFFF00FF'), @(200, 100, '#8000FF00'))) {
  $shape = New-Object Windows.Shapes.Rectangle -Property @{ Width = $bar[1]; Height = 300; Fill = $bar[2] }
  [Windows.Controls.Canvas]::SetLeft($shape, $bar[0])
  [void]$canvas.Children.Add($shape)
}
$window.Content = $canvas
# A menu over where the window shows nothing.
$menu = New-Object Windows.Controls.ContextMenu -Property @{ PlacementTarget = $window; Placement = 'Relative';
  HorizontalOffset = 310; VerticalOffset = 20; StaysOpen = $true }
[void]$menu.Items.Add('Highdive')
$window.Add_ContentRendered({ $menu.IsOpen = $true })
[void]$window.ShowDialog()";

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_window_with_its_own_transparency_shows_nothing_behind_it() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let _behind = TestWindow::open(&["--title", "Highdive behind", "--at", "20", "60"]);
    let mut ends = Ends(vec![], vec![]);
    ends.1.push(
        Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", WPF])
            .spawn()
            .unwrap(),
    );
    let wpf = wait_until("the WPF window", || {
        desktop
            .windows()
            .unwrap()
            .into_iter()
            .find(|w| w.title == "HighdiveWpf")
    });
    desktop.focus(wpf.id).await.unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let area = rect_of(&desktop, wpf.id);
    let columns = [100, 250, 350].map(|x| (area.x + x, area.y + 150));
    let monitor = primary(&desktop);
    let shown = screen.grab(&monitor).unwrap();
    println!("on screen {:?}", columns.map(|(x, y)| pixel(&shown, x, y)));
    let start = Instant::now();
    let model = look(&mut screen, 0).unwrap();
    let seen = columns.map(|p| at(&model, area, p));
    println!(
        "WPF at {area:?}: a model sees {seen:?} after {:?}",
        start.elapsed()
    );
    assert_eq!(seen[0], MAGENTA);
    assert!(
        seen[1][0] == 0 && seen[1][2] == 0 && seen[1][1].abs_diff(128) <= 2,
        "something behind shows: {:?}",
        seen[1]
    );
    assert_eq!(seen[2], BLACK);
    look_until(&mut screen, 0, "its menu kept", |f| {
        at(f, area, (area.x + 330, area.y + 32)) != BLACK
    });
    // Asking for its drawing leaves the window as it was.
    let after = screen.grab(&monitor).unwrap();
    assert_eq!(
        columns.map(|(x, y)| pixel(&after, x, y)),
        columns.map(|(x, y)| pixel(&shown, x, y))
    );
    drop(ends);

    // The test window's kind: handed to Windows as one bitmap.
    let mut own = TestWindow::open(&[
        "--borderless",
        "--at",
        "100",
        "100",
        "--per-pixel",
        "320",
        "240",
        // Without its controls, which such a window does not show either.
        "--bare",
    ]);
    desktop.focus(own.id()).await.unwrap();
    let area = rect_of(&desktop, own.id());
    let points = [(area.x + 10, area.y + 10), (area.x + 500, area.y + 400)];
    let on_screen = |screen: &mut Screen| {
        std::thread::sleep(Duration::from_secs(1));
        let shown = screen.grab(&monitor).unwrap();
        points.map(|(x, y)| pixel(&shown, x, y))
    };
    let before = on_screen(&mut screen);
    assert_eq!(before[0], MAGENTA);
    look_until(&mut screen, 0, "the per-pixel window", |f| {
        points.map(|p| at(f, area, p)) == [MAGENTA, BLACK]
    });
    assert_eq!(on_screen(&mut screen), before, "looking changed the window");
    // Asking it for its drawing must not wait for it.
    own.command("freeze");
    let start = Instant::now();
    let seen = look(&mut screen, 0);
    println!(
        "frozen per-pixel window: {:?}, {:?}",
        start.elapsed(),
        seen.map(|_| "picture").map_err(|e| e.to_string())
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    own.send("thaw");
}

/// Ends the programs a test started, also when it fails.
struct Ends(Vec<&'static str>, Vec<Child>);

impl Drop for Ends {
    fn drop(&mut self) {
        for name in &self.0 {
            let _ = Command::new("taskkill")
                .args(["/f", "/t", "/im", name])
                .output();
        }
        for child in &mut self.1 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn both_methods_show_ordinary_programs() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let folder = std::env::temp_dir().join("Highdive Bilder ünï");
    std::fs::create_dir_all(&folder).unwrap();
    let text = folder.join("HighdiveNote.txt");
    std::fs::write(&text, "Highdive sees this\r\n".repeat(30)).unwrap();
    let page = folder.join("page.html");
    std::fs::write(&page, PAGE).unwrap();
    let mut ends = Ends(vec!["notepad.exe", "msedge.exe"], vec![]);

    ends.1
        .push(Command::new("notepad.exe").arg(&text).spawn().unwrap());
    let edge = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| std::path::Path::new(&root).join("Microsoft/Edge/Application/msedge.exe"))
        .find(|path| path.is_file())
        .expect("Edge");
    ends.1.push(
        Command::new(edge)
            .arg(format!(
                "--user-data-dir={}",
                folder.join("profile").display()
            ))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--new-window",
                // A machine without a graphics card draws WebGL only if told to.
                "--enable-unsafe-swiftshader",
                "--ignore-gpu-blocklist",
            ])
            .arg(&page)
            .spawn()
            .unwrap(),
    );
    // Through `start`, which gives the console its own input: with the test's closed one, cmd would end at once.
    let started = Command::new("cmd.exe")
        .raw_arg(r#"/c start "HighdiveConsole" cmd.exe /k echo Highdive sees this"#)
        .status()
        .unwrap();
    assert!(started.success());
    let test = TestWindow::open(&["--title", "HighdiveTest"]);
    let monitor = primary(&desktop);

    // All of them first: one that opens late takes the keyboard from the one being looked at.
    let found = [
        "HighdiveNote",
        "HighdiveEdge",
        "HighdiveConsole",
        "HighdiveTest",
    ]
    .map(|name| {
        let window = wait_until(name, || {
            desktop
                .windows()
                .unwrap()
                .into_iter()
                .find(|w| w.title.contains(name))
        });
        (name, window)
    });
    std::thread::sleep(Duration::from_secs(3));
    for (name, found) in found {
        desktop.focus(found.id).await.unwrap();
        // Programs draw their contents a while after their window.
        std::thread::sleep(Duration::from_secs(3));
        let area = rect_of(&desktop, found.id);
        let [graphics, gdi] = METHODS.map(|m| screen.grab_with(m, &monitor).unwrap());
        let (mut count, mut dark, mut differ) = (0, [0, 0], 0);
        for y in area.y.max(0)..(area.y + area.height).min(monitor.rect.height) {
            for x in area.x.max(0)..(area.x + area.width).min(monitor.rect.width) {
                let (a, b) = (pixel(&graphics, x, y), pixel(&gdi, x, y));
                count += 1;
                dark[0] += usize::from(a == BLACK);
                dark[1] += usize::from(b == BLACK);
                differ += usize::from(a != b);
            }
        }
        println!(
            "{name} ({}): {count} pixels, black {} by Graphics and {} by GDI, {differ} differ",
            found.app, dark[0], dark[1]
        );
        // What the graphics processor composes on its own: the WebGL canvas and the playing video.
        if name == "HighdiveEdge" {
            let title = desktop.windows().unwrap().into_iter();
            let title = title.map(|w| w.title).find(|t| t.contains(name));
            let seen =
                [("WebGL canvas", [0, 255, 0]), ("video", [0, 136, 255])].map(|(what, want)| {
                    let [by_graphics, by_gdi] = [&graphics, &gdi].map(|frame| near(frame, want));
                    println!("  {what}: {by_graphics} pixels by Graphics, {by_gdi} by GDI");
                    by_gdi
                });
            println!("  page: {title:?}");
            assert!(
                seen.iter().all(|&n| n > 20_000),
                "missing from BitBlt's picture"
            );
        }
        let model = look(&mut screen, 0);
        println!("  model: {:?}", model.as_ref().map(|f| (f.width, f.height)));
        // A console is black by itself.
        if name != "HighdiveConsole" {
            assert!(
                dark[0] < count / 2 && dark[1] < count / 2,
                "{name} is black"
            );
        }
        let model = model.unwrap();
        assert_eq!(
            (model.width as i32, model.height as i32),
            // What of it is on the screen.
            (
                (area.x + area.width).min(monitor.rect.width) - area.x.max(0),
                (area.y + area.height).min(monitor.rect.height) - area.y.max(0),
            ),
            "{name} is the window in the picture"
        );
        if name == "HighdiveConsole" {
            // Its window only: the process that draws it may be a terminal that holds other consoles, the test's
            // own among them.
            // SAFETY: a message with no pointer.
            unsafe {
                PostMessageW(
                    Some(HWND(found.id as usize as *mut _)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                )
            }
            .unwrap();
        }
    }
    drop(test);
    drop(ends);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Changes the primary screen's mode; false when Windows refuses it.
fn set_mode(change: impl FnOnce(&mut DEVMODEW)) -> bool {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: the structure says its own size; a null name is the primary screen.
    unsafe {
        assert!(EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut mode).as_bool());
        change(&mut mode);
        let done = ChangeDisplaySettingsW(Some(&mode), CDS_TYPE(0));
        if done != DISP_CHANGE_SUCCESSFUL {
            println!("Windows refused the mode: {done:?}");
        }
        done == DISP_CHANGE_SUCCESSFUL
    }
}

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        // SAFETY: back to the mode in the registry.
        unsafe { ChangeDisplaySettingsW(None, CDS_TYPE(0)) };
    }
}

#[tokio::test]
#[ignore = "changes the screen"]
async fn a_new_resolution_and_a_turned_screen_are_followed() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let window = TestWindow::open(&["--borderless", "--at", "50", "60", "--size", "300", "200"]);
    desktop.focus(window.id()).await.unwrap();
    let (_, first) = screen.capture_for_model(|_| false, |_, _| Ok(())).unwrap();
    let _restore = Restore;
    assert!(set_mode(|m| {
        (m.dmPelsWidth, m.dmPelsHeight) = (1280, 720);
        m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    }));
    wait_until("the new resolution", || {
        (primary(&desktop).rect.width == 1280).then_some(())
    });
    for method in METHODS {
        let frame = screen.grab_with(method, &primary(&desktop)).unwrap();
        assert_eq!((frame.width, frame.height), (1280, 720), "{method:?}");
    }
    let (_, second) = screen.capture_for_model(|_| false, |_, _| Ok(())).unwrap();
    assert_ne!(
        first.generation, second.generation,
        "old points are refused"
    );

    let turned = set_mode(|m| {
        (m.dmPelsWidth, m.dmPelsHeight) = (720, 1280);
        m.Anonymous1.Anonymous2.dmDisplayOrientation = DMDO_90;
        m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYORIENTATION;
    });
    if !turned {
        println!("this screen cannot be turned: rotation is untested");
        return;
    }
    wait_until("the turned screen", || {
        (primary(&desktop).rect.width == 720).then_some(())
    });
    desktop.focus(window.id()).await.unwrap();
    let client = wait_until("the window", || {
        let r = rect_of(&desktop, window.id());
        (r.width == 300).then_some(r)
    });
    for method in METHODS {
        let frame = screen.grab_with(method, &primary(&desktop)).unwrap();
        assert_eq!((frame.width, frame.height), (720, 1280), "{method:?}");
        let top = pixel(&frame, client.x + 150, client.y);
        assert_eq!(
            top,
            [0, 0, 255],
            "{method:?}: the red top edge is at the top"
        );
    }
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_standard_user_gets_pictures() {
    desktop();
    normal_user::run(
        "pictures_as_a_normal_user",
        &[("HIGHDIVE_TEST_LOWERED", "1".into())],
    );
}

/// Runs with a standard user's token, started by the test above.
#[tokio::test]
#[ignore = "takes over the screen"]
async fn pictures_as_a_normal_user() {
    if std::env::var_os("HIGHDIVE_TEST_LOWERED").is_none() {
        return;
    }
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    for method in METHODS {
        screen.grab_with(method, &primary(&desktop)).unwrap();
    }
    look(&mut screen, 0).unwrap();
}

/// Above every window that is not topmost, without giving it the keyboard.
fn raise(window: u64) {
    for band in [HWND_TOPMOST, HWND_NOTOPMOST] {
        // SAFETY: takes no pointer.
        unsafe {
            SetWindowPos(
                HWND(window as usize as *mut _),
                Some(band),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .unwrap();
    }
}

/// What an overlay over the whole screen must do to the picture of the window under it.
enum Effect {
    /// The window shows as it is.
    None,
    /// The overlay's own content shows: it lets clicks through.
    Shown,
    /// Black where the overlay is, the window elsewhere.
    Black(Rect),
    /// No picture, naming the program.
    Refused,
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn overlays_that_take_no_click_do_not_blind_highdive() {
    let desktop = desktop();
    let mut screen = Screen::new(desktop);
    let window = TestWindow::open(&["--title", "Highdive target", "--at", "100", "100"]);
    desktop.focus(window.id()).await.unwrap();
    let client = window.rect("client");
    let whole = rect_of(&desktop, window.id());
    // Plain grey of the window: in the overlays' top-left part, and far from it.
    let near = (client.x + 4, client.y + 4);
    let far = (client.x + 4, client.y + client.height - 20);
    let block = Rect {
        x: 0,
        y: 0,
        width: 320,
        height: 240,
    };
    let cases: &[(&str, bool, &[&str], Effect)] = &[
        (
            "click-through, alpha 0",
            true,
            &["--click-through", "--alpha", "0"],
            Effect::None,
        ),
        (
            "click-through, opaque pixels",
            true,
            &["--click-through", "--per-pixel", "1920", "1080"],
            Effect::Shown,
        ),
        (
            "click-through, composition",
            true,
            &["--click-through", "--composition"],
            Effect::None,
        ),
        ("alpha 0", true, &["--alpha", "0"], Effect::None),
        (
            "per pixel, nothing drawn",
            true,
            &["--per-pixel", "0", "0"],
            Effect::None,
        ),
        (
            "per pixel, a part drawn",
            true,
            &["--per-pixel", "320", "240"],
            Effect::Black(block),
        ),
        ("colour keyed", true, &["--color-key"], Effect::None),
        (
            "shaped",
            true,
            &["--region", "320", "240"],
            Effect::Black(block),
        ),
        (
            "per pixel, all drawn",
            true,
            &["--per-pixel", "1920", "1080"],
            Effect::Refused,
        ),
        (
            "half transparent",
            true,
            &["--alpha", "128"],
            Effect::Refused,
        ),
        ("composition", true, &["--composition"], Effect::Refused),
        (
            "disabled topmost layered, nothing drawn (NVIDIA's second)",
            true,
            &["--per-pixel", "0", "0", "--disabled"],
            Effect::None,
        ),
        (
            "layered, not topmost, nothing drawn (NVIDIA's first)",
            false,
            &["--per-pixel", "0", "0"],
            Effect::None,
        ),
        (
            "disabled, not layered",
            true,
            &["--disabled"],
            Effect::Refused,
        ),
        (
            "disabled, layered, not topmost",
            false,
            &["--per-pixel", "1920", "1080", "--disabled"],
            Effect::Refused,
        ),
    ];
    for (name, topmost, style, effect) in cases {
        let mut args = vec![
            "--title",
            "Highdive overlay",
            "--borderless",
            "--tool",
            "--bare",
            "--no-activate",
            "--at",
            "0",
            "0",
            "--size",
            "1920",
            "1080",
        ];
        args.extend_from_slice(style);
        if *topmost {
            args.push("--topmost");
        }
        let overlay = TestWindow::open(&args);
        wait_until("the overlay listed", || {
            desktop
                .tops()
                .unwrap()
                .iter()
                .any(|t| t.id == overlay.id())
                .then_some(())
        });
        if !topmost {
            raise(overlay.id());
            let tops = desktop.tops().unwrap();
            let height = |id| tops.iter().position(|t| t.id == id);
            assert!(height(overlay.id()) < height(window.id()), "{name}: below");
        }
        // Its picture reaches the compositor a moment after the window exists.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            desktop.focused(),
            Some(window.id()),
            "{name}: the overlay took the keyboard"
        );
        let start = Instant::now();
        let seen = look(&mut screen, 0);
        let took = start.elapsed();
        let over = [near, far].map(|(x, y)| desktop.over(overlay.id(), x, y));
        println!(
            "{name}: {took:?}, in the way {over:?}, {:?}",
            seen.as_ref()
                .map(|_| "picture")
                .map_err(ToString::to_string)
        );
        match effect {
            Effect::None => {
                let seen = seen.unwrap();
                assert_eq!(
                    [near, far].map(|p| at(&seen, whole, p)),
                    [GREY, GREY],
                    "{name}"
                );
                assert_eq!(over, [false, false], "{name}");
            }
            Effect::Shown => {
                let seen = seen.unwrap();
                assert_eq!(
                    [near, far].map(|p| at(&seen, whole, p)),
                    [MAGENTA, MAGENTA],
                    "{name}"
                );
                assert_eq!(over, [false, false], "{name}");
            }
            Effect::Black(part) => {
                let seen = seen.unwrap();
                assert_eq!(
                    [near, far].map(|p| at(&seen, whole, p)),
                    [BLACK, GREY],
                    "{name}"
                );
                // Its last covered pixels, and the window's first well beyond them.
                let (right, bottom) = (part.width - 1, part.height - 1);
                assert_eq!(at(&seen, whole, (right, bottom)), BLACK, "{name}");
                assert_ne!(at(&seen, whole, (part.width + 40, bottom)), BLACK, "{name}");
                assert_eq!(over, [true, false], "{name}");
            }
            Effect::Refused => {
                let error = seen
                    .err()
                    .unwrap_or_else(|| panic!("{name}: a picture"))
                    .to_string();
                assert!(
                    error.starts_with("testwin.exe has a window over"),
                    "{name}: {error}"
                );
                assert_eq!(over, [true, true], "{name}");
            }
        }
        drop(overlay);
        wait_until("the overlay gone", || {
            desktop
                .tops()
                .unwrap()
                .iter()
                .all(|t| t.title != "Highdive overlay")
                .then_some(())
        });
    }

    // What asking point by point costs where it is largest.
    drop(window);
    let large = TestWindow::open(&[
        "--title",
        "Highdive large",
        "--at",
        "0",
        "0",
        "--size",
        "1900",
        "980",
    ]);
    desktop.focus(large.id()).await.unwrap();
    let mut time = |label: &str| {
        let start = Instant::now();
        for _ in 0..10 {
            look(&mut screen, 0).unwrap();
        }
        println!("a large window, {label}: {:?} each", start.elapsed() / 10);
    };
    time("alone");
    let overlay = TestWindow::open(&[
        "--borderless",
        "--topmost",
        "--tool",
        "--bare",
        "--no-activate",
        "--at",
        "0",
        "0",
        "--size",
        "1920",
        "1080",
        "--per-pixel",
        "0",
        "0",
    ]);
    std::thread::sleep(Duration::from_millis(300));
    time("under a layered overlay");
    drop(overlay);

    // A frozen overlay must not hold up the question.
    let mut overlay = TestWindow::open(&[
        "--borderless",
        "--topmost",
        "--tool",
        "--bare",
        "--no-activate",
        "--at",
        "0",
        "0",
        "--size",
        "1920",
        "1080",
        "--per-pixel",
        "320",
        "240",
    ]);
    std::thread::sleep(Duration::from_millis(300));
    overlay.command("freeze");
    // Long enough for Windows to call it hung.
    std::thread::sleep(Duration::from_secs(6));
    let start = Instant::now();
    let seen = look(&mut screen, 0);
    println!(
        "frozen overlay: {:?}, {:?}",
        start.elapsed(),
        seen.as_ref()
            .map(|_| "picture")
            .map_err(ToString::to_string)
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    overlay.send("thaw");
}
