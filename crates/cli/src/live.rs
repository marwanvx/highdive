//! The listener for a live model: the mic button or a typed request starts a session, the daily limit
//! pays for it, and the bar hears its states. `setup live-check` is the check before first use.
use highdive_agent::spend::{Billing, Spend, Tokens};
use highdive_core::{LiveSettings, VoiceEvent, live::Model};
use highdive_voice::{
    Control, Result,
    live::{
        self, devices, prompt, protocol,
        session::{Session, Speaker},
        socket, video,
    },
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// The whole start of a talk has this long, the keyring's question included.
const START: Duration = Duration::from_secs(45);
const TOO_LONG: &str = "The model did not answer in time. Try again.";
/// A talk older than this is not told to the next session.
const FORGETS: Duration = Duration::from_secs(30 * 60);

/// The key for this model, saved in Settings or else from the environment, as for typed tasks. Asks to
/// unlock the keyring, as this is something the user just started.
fn key(model: &Model) -> Result<String> {
    let stored = highdive_core::secret::unlock(model.provider)
        .and_then(|_| highdive_core::secret::find(model.provider));
    let saved = stored
        .as_ref()
        .ok()
        .and_then(|s| s.as_deref())
        .and_then(|s| highdive_core::providers::key_for(s, None).0)
        .map(str::to_owned);
    let set = || std::env::var(model.env_key).ok();
    if let Some(key) = saved.or_else(set).filter(|key| !key.trim().is_empty()) {
        return Ok(key.trim().into());
    }
    stored.map_err(|_| "The keyring could not be read.")?;
    Err(format!(
        "No {} key is saved. Paste it in Settings, under AI provider and key.",
        model.maker
    )
    .into())
}

/// Adds what was spent and says whether more may be.
fn charge(
    spend: Spend,
    model: &Model,
) -> impl FnMut(u64) -> std::result::Result<(), String> + use<> {
    let billing = Billing::Reported {
        model: model.id.into(),
    };
    move |nano| {
        if nano > 0 {
            let used = Tokens {
                reported_nano_usd: Some(nano),
                ..Tokens::default()
            };
            spend
                .record(&billing, used)
                .map_err(|_| "Spending could not be saved, so the talk stopped.")?;
        }
        spend.admit(&billing).map_err(|why| why.to_string())
    }
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

pub fn check() -> Result<()> {
    let Some(LiveSettings { model, screen }) = highdive_core::live_settings()? else {
        return Err("Choose a live model first.".into());
    };
    // Fetched now so that the first talk with the screen shared does not wait for it.
    if model.screen
        && model.delegates()
        && let Err(why) = video::fetch()
    {
        eprintln!("highdive: {why}");
    }
    let mut charge = charge(Spend::from_config()?, model);
    charge(0)?;
    let adapter = protocol(model, key(model)?, setup(model)?, screen, None);
    let cost = runtime()?
        .block_on(socket::check(adapter))
        .map_err(|why| why.sentence(model.maker))?;
    // The session is over either way; a reached limit shows at the next one.
    let _ = charge(cost);
    println!("Ready");
    Ok(())
}

fn setup(model: &Model) -> Result<live::Setup> {
    let (about, tools) = highdive_agent::live::for_live_model(prompt::steps(model))?;
    Ok(prompt::setup(model, &about, tools))
}

type Bus = Arc<Mutex<highdive_core::Feedback>>;

fn tell(bus: &Bus, hears: bool, state: &str, text: &str, screen: bool) {
    // What the model said stays out of the journal.
    if !text.is_empty() && state != "said" {
        highdive_core::note!("live: {state}: {text}");
    }
    bus.lock().unwrap().send(VoiceEvent::Live {
        state: state.into(),
        text: text.into(),
        hears,
        screen,
    });
}

fn record(what: &'static str) {
    highdive_core::debuglog::record(highdive_core::debuglog::Entry::Live {
        what,
        why: None,
        error: None,
        code: None,
        last: None,
        request: None,
    });
}

/// What a talk tells the bar.
type Tell = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

/// A session in progress, or starting. Dropping it closes the microphone, which ends it.
struct Talking<M> {
    mic: Arc<Mutex<Option<M>>>,
    over: Arc<AtomicBool>,
    /// The bar hears no more of it.
    late: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

impl<M> Drop for Talking<M> {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        self.mic.lock().unwrap().take();
    }
}

/// What a talk's thread shares with the one that may end it.
struct Held<M> {
    mic: Arc<Mutex<Option<M>>>,
    over: Arc<AtomicBool>,
}

impl<M> Held<M> {
    fn over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    /// Keep the microphone open; false when the talk has ended meanwhile, and then it closes.
    fn keep(&self, mic: M) -> bool {
        let mut slot = self.mic.lock().unwrap();
        let wanted = !self.over();
        if wanted {
            *slot = Some(mic);
        }
        wanted
    }
}

/// Runs a talk on a thread of its own. Whatever its start waits for (the microphone, the spending
/// file, the keyring, the network), it is given up after `limit` unless the bar has by then been told
/// more than "connecting": the bar must never stay on that.
fn begin<M: Send + 'static>(
    tell: Tell,
    limit: Duration,
    talk: impl FnOnce(Tell, Held<M>) + Send + 'static,
) -> Talking<M> {
    let mic = Arc::new(Mutex::new(None));
    let over = Arc::new(AtomicBool::new(false));
    // A talk that was given up has nothing more to say, if it ever goes on.
    let late = Arc::new(AtomicBool::new(false));
    let (started, start) = channel();
    let quiet = late.clone();
    let say: Tell = {
        let (tell, over, late) = (tell.clone(), over.clone(), late.clone());
        Arc::new(move |state, text, sees| {
            if late.load(Ordering::SeqCst) {
                return;
            }
            if state == "ended" {
                over.store(true, Ordering::SeqCst);
            }
            if state != "connecting" {
                let _ = started.send(());
            }
            tell(state, text, sees);
        })
    };
    let (slot, ended) = (mic.clone(), over.clone());
    thread::spawn(move || {
        // Also given up if the talk's thread died without a word.
        if start.recv_timeout(limit).is_err() && !ended.swap(true, Ordering::SeqCst) {
            quiet.store(true, Ordering::SeqCst);
            record("start_timeout");
            slot.lock().unwrap().take();
            tell("ended", TOO_LONG, false);
        }
    });
    let held = Held {
        mic: mic.clone(),
        over: over.clone(),
    };
    let thread = thread::spawn(move || talk(say, held));
    Talking {
        mic,
        over,
        late,
        thread,
    }
}

/// Where the voice goes when the user types: its words are read.
struct Mute;

impl Speaker for Mute {
    fn play(&mut self, _: &[i16], _: u32) {}
    fn hold(&mut self, _: bool) {}
    fn cut(&mut self) {}
    fn playing(&self) -> bool {
        false
    }
}

/// What keeps a session going: the microphone, or for typed requests its silent stand-in.
type Mic = Box<dyn std::any::Any + Send>;

/// What every session of this listener shares.
#[derive(Clone)]
struct Shared {
    bus: Bus,
    /// The end of the talk so far.
    talk: Arc<Mutex<String>>,
}

fn talk(
    LiveSettings { model, screen }: LiveSettings,
    hears: bool,
    typed: UnboundedReceiver<String>,
    Shared { bus, talk }: Shared,
    say: &Tell,
    held: &Held<Mic>,
) -> Result<()> {
    // The microphone opens first, so that nothing said while connecting is lost.
    let (mic, heard, speaker): (Mic, _, Box<dyn Speaker>) = if hears {
        let (mic, heard, speaker) = devices::open()?;
        (Box::new(mic), heard, speaker)
    } else {
        let (mic, heard) = tokio::sync::mpsc::channel(1);
        (Box::new(mic), heard, Box::new(Mute))
    };
    if !held.keep(mic) {
        return Ok(());
    }
    // GPT-Live's video may yet fail, so nothing says it sees before it is connected.
    say("connecting", "", screen && !model.delegates());
    let spend = Spend::from_config()?;
    let daemon = highdive_core::control_path()?;
    // The keyring may ask for a password, so this is not on the control thread.
    let key = key(model)?;
    record("key_read");
    let aloud = highdive_core::voice_settings()?.spoken_replies;
    let runtime = runtime()?;
    if held.over() {
        return Ok(());
    }
    let setup = setup(model)?;
    let words = {
        let bus = bus.clone();
        move |ai, mut text: &str| {
            // A frame holds only so much.
            while !text.is_empty() {
                let part = highdive_core::task::clip(text);
                text = &text[part.len()..];
                let words = VoiceEvent::Words { ai, text: part };
                bus.lock().unwrap().send(words);
            }
        }
    };
    let level = {
        let over = held.over.clone();
        move |percent| {
            if !over.load(Ordering::SeqCst) {
                bus.lock().unwrap().send(VoiceEvent::Level { percent });
            }
        }
    };
    let status = {
        let say = say.clone();
        move |state: &str, text: &str, sees: bool| {
            // Told above, when the microphone opened.
            if state != "connecting" || !text.is_empty() {
                say(state, text, sees);
            }
        }
    };
    runtime.block_on(async {
        let session = Session {
            model,
            screen,
            daemon,
            mic: heard,
            hears,
            typed,
            talk,
            speaker,
            aloud,
            level: Box::new(level),
            charge: Box::new(charge(spend, model)),
            status: Box::new(status),
            words: Box::new(words),
            phrases: highdive_core::phrases(),
        };
        let link = live::open(model, key, setup, screen, None);
        session.run(link).await;
    });
    Ok(())
}

/// A session, whether its microphone is open, and where typed requests go.
struct Current {
    talking: Talking<Mic>,
    hears: bool,
    typed: UnboundedSender<String>,
}

fn start(shared: &Shared, hears: bool) -> Result<Current> {
    let Some(settings) = highdive_core::live_settings()? else {
        return Err("No live model is chosen.".into());
    };
    let tell: Tell = {
        let bus = shared.bus.clone();
        Arc::new(move |state, text, sees| tell(&bus, hears, state, text, sees))
    };
    let shared = shared.clone();
    let (typed, texts) = unbounded_channel();
    let talking = begin(tell, START, move |say, held| {
        if let Err(why) = talk(settings, hears, texts, shared, &say, &held) {
            say("ended", &why.to_string(), false);
        }
    });
    Ok(Current {
        talking,
        hears,
        typed,
    })
}

enum Order {
    Control(Control),
    Type(String),
}

/// The listener while a live model is chosen. The mic button opens and closes a session; the talk
/// key, pressed, does the same. A typed request joins the session, or starts one with no microphone.
pub fn listen(bar: bool) -> Result<()> {
    let bus: Bus = Arc::new(Mutex::new(highdive_core::Feedback::default()));
    let hotkey = highdive_core::voice_settings()?.talk_hotkey;
    let (tx, orders) = channel();
    let types = tx.clone();
    let refused = bus.clone();
    let shared = Shared {
        bus,
        talk: Arc::default(),
    };
    crate::commands::controls(
        move || crate::talk_keys(hotkey),
        bar.then(|| std::io::BufReader::new(std::io::stdin())),
        move |message| tell(&refused, false, "ended", &message, false),
        || std::process::exit(0),
        move |control| {
            let _ = tx.send(Order::Control(control));
        },
        move |text| {
            let _ = types.send(Order::Type(text));
        },
    );
    let mut current: Option<Current> = None;
    let mut used = Instant::now();
    for order in orders {
        let running = (current.as_ref()).is_some_and(|c| {
            !c.talking.over.load(Ordering::SeqCst) && !c.talking.thread.is_finished()
        });
        let hears = running && current.as_ref().is_some_and(|c| c.hears);
        let (wanted, text) = match order {
            Order::Type(text) => (true, Some(text)),
            Order::Control(Control::Open(on)) => (on, None),
            Order::Control(Control::Key(true)) => (!hears, None),
            Order::Control(Control::Key(false) | Control::Lost) => continue,
        };
        if used.elapsed() > FORGETS && !running {
            shared.talk.lock().unwrap().clear();
        }
        used = Instant::now();
        if !wanted {
            // A run still going is waited for by the old session's thread.
            current = None;
        } else if !running || text.is_none() && !hears {
            // One for typed requests gives way to the microphone, and must not end that in the bar.
            if let Some(old) = current.take() {
                old.talking.late.store(true, Ordering::SeqCst);
            }
            current = match start(&shared, text.is_none()) {
                Ok(new) => Some(new),
                Err(e) => {
                    tell(&shared.bus, false, "ended", &e.to_string(), false);
                    None
                }
            };
        }
        if let (Some(text), Some(current)) = (text, &current) {
            let _ = current.typed.send(text);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_agent::spend::Meter;

    #[test]
    fn a_start_that_hangs_is_given_up_and_its_microphone_closed() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell: Tell = {
            let told = told.clone();
            Arc::new(move |state, text, _| {
                told.lock()
                    .unwrap()
                    .push((state.to_owned(), text.to_owned()));
            })
        };
        let wait = |ms| thread::sleep(Duration::from_millis(ms));
        // The microphone, by a mark that says when it is closed.
        let open = Arc::new(());
        let mic = open.clone();
        let hung = begin(
            tell.clone(),
            Duration::from_millis(100),
            move |say, held| {
                assert!(held.keep(mic));
                say("connecting", "", false);
                // Such as a keyring that does not answer.
                wait(400);
                assert!(held.over());
                say("listening", "", false);
            },
        );
        wait(250);
        assert!(hung.over.load(Ordering::SeqCst));
        assert_eq!(Arc::strong_count(&open), 1, "the microphone is still open");
        while !hung.thread.is_finished() {
            wait(10);
        }
        let ended = |text: &str| ("ended".to_owned(), text.to_owned());
        let connecting = ("connecting".to_owned(), String::new());
        assert_eq!(
            std::mem::take(&mut *told.lock().unwrap()),
            [connecting, ended(TOO_LONG)]
        );
        // One that starts in time is left alone, and one that dies is not left connecting.
        let fine = begin::<()>(tell.clone(), Duration::from_millis(100), |say, _| {
            say("listening", "", false);
            thread::sleep(Duration::from_millis(250));
        });
        wait(200);
        assert!(!fine.over.load(Ordering::SeqCst));
        assert_eq!(told.lock().unwrap().len(), 1);
        told.lock().unwrap().clear();
        let _died = begin::<()>(tell, Duration::from_secs(30), |say, _| {
            say("connecting", "", false);
            panic!("made up");
        });
        wait(200);
        assert_eq!(told.lock().unwrap().last(), Some(&ended(TOO_LONG)));
    }

    #[test]
    fn the_daily_limit_counts_live_seconds_and_ends_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let day = (std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() / 86_400) as u32;
        let ledger = dir.path().join("spend.json");
        // Ten cents, at five cents a minute.
        let meter = Meter::open(Some(ledger), 10, day).unwrap();
        let model = highdive_core::live::model("gpt-live-1.2").unwrap();
        let mut charge = charge(Spend::new(meter), model);
        charge(0).unwrap();
        let second = model.minute / 60;
        let allowed = (0..1000).take_while(|_| charge(second).is_ok()).count();
        assert!((119..=121).contains(&allowed), "{allowed}");
        assert!(charge(0).unwrap_err().contains("Daily spend cap"));
    }
}
