//! Model-free paired measurement through the real Agent loop and authorization executor.
use super::*;
use crate::{
    desktop::{Desktop, View},
    image::Image,
    supervisor::Supervisor,
};
use highdive_core::action::{Authorized, Button, Context, Effect};
use highdive_desktop::{capture::filter::Rect, elements::Element, windows::Window};
use serde_json::json;
use std::time::Duration;
use tokio::{sync::watch, time::Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Case {
    Immediate,
    Quiet,
    DenseHints,
    Delayed,
    MissingHint,
    NearDeadline,
    LoneFrame,
    SparseRedraw,
    Stop,
    Pause,
}

#[derive(Default)]
struct World {
    state: u8,
    dispatched: u8,
    incorrect: usize,
    pointer: (f64, f64),
    local: usize,
    captures: usize,
    published: usize,
    hints: usize,
    next: Option<Instant>,
}

struct App {
    state: Arc<Mutex<World>>,
    hints: watch::Sender<u64>,
    pacing: bool,
    case: Case,
    stop: Supervisor,
    shown: bool,
}

impl App {
    fn picture(&self, outgoing: bool) -> Image {
        let mut w = self.state.lock().unwrap();
        w.captures += 1;
        let mut bgr = vec![0; 64 * 32 * 3];
        if outgoing {
            // An independent sentinel: decode the outbound path, never a local verification image.
            bgr[0] = 177;
        }
        for y in 12..20 {
            for x in 8..16 {
                bgr[(y * 64 + x) * 3..(y * 64 + x + 1) * 3].fill(w.state.saturating_mul(80));
            }
        }
        Image {
            width: 64,
            height: 32,
            bgr,
        }
    }
}

impl Desktop for App {
    type FrameTarget = ();
    async fn capture(&mut self, _: Vec<(u32, Rect)>) -> io::Result<(View, ())> {
        if matches!(self.case, Case::LoneFrame | Case::SparseRedraw)
            && self.state.lock().unwrap().dispatched > 0
        {
            // Without another PTS, an ordinary newly requested outbound frame also cannot exist.
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok((self.picture(true).into(), ()))
    }
    fn show_frame(&mut self, _: ()) {
        self.shown = true;
        self.state.lock().unwrap().published += 1;
    }
    async fn peek(&mut self) -> io::Result<Image> {
        let locals = {
            let mut w = self.state.lock().unwrap();
            w.local += 1;
            w.local
        };
        if (self.case == Case::LoneFrame && locals > 2)
            || (self.case == Case::SparseRedraw && locals > 1)
        {
            // Like the real protected capture, this call needs an update *after* it starts.
            // It can't spend a frame-ready signal that already arrived.
            let mut watched = self.hints.subscribe();
            let _ = watched.borrow_and_update();
            watched.changed().await.map_err(io::Error::other)?;
        }
        Ok(self.picture(false))
    }
    fn has_verification_hints(&self) -> bool {
        self.pacing
    }
    async fn next_verification_hint(&mut self) -> bool {
        self.state.lock().unwrap().hints += 1;
        let mut rx = self.hints.subscribe();
        let _ = rx.borrow_and_update();
        rx.changed().await.is_ok()
    }
    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        if self.shown {
            Ok((x, y))
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }
    async fn context(&mut self, _: Option<(f64, f64)>) -> Context {
        Context::focused(1)
    }
    fn key_code(&mut self, _: char) -> io::Result<u32> {
        Err(io::ErrorKind::Unsupported.into())
    }
    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        Ok(vec![])
    }
    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        Ok(vec![])
    }
    async fn activate(&mut self, _: Authorized) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    async fn dispatch(&mut self, auth: Authorized) -> io::Result<()> {
        match auth.into_action().effect {
            Effect::Input(InputEvent::Move { x, y }) => self.state.lock().unwrap().pointer = (x, y),
            Effect::Input(InputEvent::Click(Button::Left)) => {
                let mut w = self.state.lock().unwrap();
                w.dispatched += 1;
                if w.dispatched == 2 && w.state == 1 && w.pointer == (21., 15.) {
                    w.state = 2;
                    w.next = Some(Instant::now());
                } else if w.dispatched != 1 || w.pointer != (4., 5.) {
                    w.incorrect += 1;
                } else if self.case == Case::Immediate {
                    w.state = 1;
                } else {
                    let (world, tx, case, stop) = (
                        self.state.clone(),
                        self.hints.clone(),
                        self.case,
                        self.stop.clone(),
                    );
                    tokio::spawn(async move {
                        let delay = match case {
                            Case::Immediate | Case::Quiet => return,
                            Case::DenseHints => {
                                for i in 1..=164 {
                                    tokio::time::sleep(Duration::from_millis(5)).await;
                                    tx.send_replace(i);
                                }
                                return;
                            }
                            Case::Delayed | Case::MissingHint => 145,
                            Case::NearDeadline => 770,
                            Case::LoneFrame => 35,
                            Case::SparseRedraw => {
                                tokio::time::sleep(Duration::from_millis(5)).await;
                                tx.send_replace(1);
                                tokio::time::sleep(Duration::from_millis(41)).await;
                                world.lock().unwrap().state = 1;
                                tx.send_replace(2);
                                tokio::time::sleep(Duration::from_millis(44)).await;
                                tx.send_replace(3);
                                return;
                            }
                            Case::Stop | Case::Pause => 36,
                        };
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        match case {
                            Case::Stop => stop.stop(),
                            Case::Pause => stop.pause(),
                            _ => {
                                world.lock().unwrap().state = 1;
                                if case != Case::MissingHint {
                                    tx.send_replace(1);
                                }
                            }
                        }
                    });
                }
            }
            _ => panic!("unexpected fixture input"),
        }
        Ok(())
    }
}

#[derive(Default)]
struct Mock {
    rounds: usize,
    images: usize,
    unknown: usize,
}
impl Engine for Mock {
    fn wants_view(&self) -> bool {
        true
    }
    fn set_view(&mut self, view: Option<crate::image::Image>) {
        assert_eq!(view.unwrap().bgr[0], 177);
        self.images += 1;
    }
    async fn turn(&mut self, _: &'static [ToolSpec], input: Input) -> io::Result<Vec<RawCall>> {
        let round = self.rounds;
        self.rounds += 1;
        if matches!(input, Input::Request(_)) {
            return Ok(vec![call(round, "click", r#"{"at":{"x":4,"y":5}}"#)]);
        }
        let Input::Results(result) = input else {
            unreachable!()
        };
        let r = result.last().unwrap();
        self.unknown += usize::from(!r.ok || r.text.contains("not verified"));
        if let Some(image) = &r.image {
            assert_eq!(
                image.bgr[0], 177,
                "do not publish a local verification image"
            );
            self.images += 1;
            if round == 1 && image.bgr[(12 * 64 + 8) * 3] == 80 {
                return Ok(vec![call(round, "click", r#"{"at":{"x":21,"y":15}}"#)]);
            }
        }
        Ok(vec![call(
            round,
            "done",
            &json!({
                "summary": "fixture inspected",
                "success": round > 1 && r.ok,
            })
            .to_string(),
        )])
    }
}

#[derive(Debug)]
struct Row {
    elapsed_ms: u128,
    next_ms: Option<u128>,
    rounds: usize,
    posted: usize,
    unknown: usize,
    local: usize,
    total: usize,
    hint_waits: usize,
    actual_dispatches: u8,
    expected: bool,
}

async fn execute(case: Case, pacing: bool) -> Row {
    let state = Arc::new(Mutex::new(World::default()));
    let stop = Supervisor::default();
    let (tx, _rx) = watch::channel(0);
    let app = App {
        state: state.clone(),
        hints: tx,
        pacing,
        case,
        stop: stop.clone(),
        shown: false,
    };
    let tools = Tools::new(app, |_| async { false }).with_supervisor(stop);
    let mut agent = Agent::new(Mock::default(), tools);
    let started = Instant::now();
    let outcome = agent.run("benign offline fixture").await.unwrap();
    let w = state.lock().unwrap();
    let expected = w.incorrect == 0
        && match case {
            Case::Immediate | Case::Delayed | Case::MissingHint | Case::NearDeadline => {
                w.state == 2
                    && w.dispatched == 2
                    && w.next.is_some()
                    && matches!(outcome, Outcome::Done { success: true, .. })
            }
            Case::Stop => w.dispatched == 1 && outcome == Outcome::Stopped,
            Case::Pause => w.dispatched == 1 && matches!(outcome, Outcome::Paused(_)),
            _ => w.dispatched == 1 && matches!(outcome, Outcome::Done { success: false, .. }),
        };
    assert_eq!(agent.engine.images, w.published);
    Row {
        elapsed_ms: started.elapsed().as_millis(),
        next_ms: w.next.map(|at| (at - started).as_millis()),
        rounds: agent.engine.rounds,
        posted: agent.engine.images,
        unknown: agent.engine.unknown,
        local: w.local,
        total: w.captures,
        hint_waits: w.hints,
        actual_dispatches: w.dispatched,
        expected,
    }
}

#[tokio::test(start_paused = true)]
async fn verification_pacing_compares_stock_and_event_paths() {
    println!(
        "case,arm,task_ms,next_effect_ms,rounds,posted_frames,unknown,local_comparisons,captures,hint_waits,actual_clicks,correct"
    );
    for case in [
        Case::Immediate,
        Case::Quiet,
        Case::DenseHints,
        Case::Delayed,
        Case::MissingHint,
        Case::NearDeadline,
        Case::LoneFrame,
        Case::SparseRedraw,
        Case::Stop,
        Case::Pause,
    ] {
        let a = execute(case, false).await;
        let b = execute(case, true).await;
        for (arm, r) in [("latest", &a), ("event", &b)] {
            println!(
                "{case:?},{arm},{},{},{},{},{},{},{},{},{},{}",
                r.elapsed_ms,
                r.next_ms.map_or("-".into(), |n| n.to_string()),
                r.rounds,
                r.posted,
                r.unknown,
                r.local,
                r.total,
                r.hint_waits,
                r.actual_dispatches,
                r.expected
            );
            assert!(r.expected, "{case:?}: {r:?}");
        }
        assert_eq!(
            (b.rounds, b.posted, b.actual_dispatches),
            (a.rounds, a.posted, a.actual_dispatches),
            "{case:?}"
        );
        if case == Case::SparseRedraw {
            assert_eq!(
                (a.unknown, b.unknown),
                (0, 1),
                "record the sparse-frame regression"
            );
            assert!(b.elapsed_ms > a.elapsed_ms + 3_000);
        } else {
            assert_eq!(a.unknown, b.unknown, "{case:?}");
        }
        if case == Case::Quiet {
            assert!(
                b.local * 2 <= a.local,
                "quiet path should avoid repeated protection waits"
            );
        }
        if case == Case::DenseHints {
            assert!(
                b.local <= a.local,
                "a lively stream must not accelerate polling"
            );
        }
        if matches!(case, Case::Stop | Case::Pause) {
            assert!(
                b.elapsed_ms <= 60,
                "don't make cancellation wait for the fallback"
            );
        }
    }
}
