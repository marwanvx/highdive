//! Live conversation from the listener: the mic button starts and ends a session, the daily limit
//! pays for it, and the bar hears its states. `setup live-check` is the check before first use.
use highdive_agent::spend::{Billing, Spend, Tokens};
use highdive_core::{LiveSettings, VoiceEvent, live::Model};
use highdive_voice::{
    Control, Result,
    live::{self, devices, prompt, protocol, session::Session, socket, video},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::Duration,
};

/// The whole start of a talk has this long, the keyring's question included.
const START: Duration = Duration::from_secs(45);
const TOO_LONG: &str =
    "The live conversation did not start in time. Press the microphone to try again.";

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
        "No {} key is saved. Paste it in Settings, under Live conversation.",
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
                .map_err(|_| "Spending could not be saved, so live conversation stopped.")?;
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
    let Some(LiveSettings { model, .. }) = highdive_core::live_settings()? else {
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
    let adapter = protocol(model, key(model)?, prompt::setup(model), None);
    let cost = runtime()?
        .block_on(socket::check(adapter))
        .map_err(|why| why.sentence(model.maker))?;
    // The session is over either way; a reached limit shows at the next one.
    let _ = charge(cost);
    println!("Ready");
    Ok(())
}

type Bus = Arc<Mutex<highdive_core::Feedback>>;

fn tell(bus: &Bus, state: &str, text: &str, screen: bool) {
    // What the model said stays out of the journal.
    if !text.is_empty() && state != "said" {
        highdive_core::note!("live: {state}: {text}");
    }
    bus.lock().unwrap().send(VoiceEvent::Live {
        state: state.into(),
        text: text.into(),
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
    });
}

/// What a talk tells the bar.
type Tell = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

/// A session in progress, or starting. Dropping it closes the microphone, which ends it.
struct Talking<M> {
    mic: Arc<Mutex<Option<M>>>,
    over: Arc<AtomicBool>,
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
            late.store(true, Ordering::SeqCst);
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
    Talking { mic, over, thread }
}

fn talk(
    model: &'static Model,
    screen: bool,
    bus: &Bus,
    say: &Tell,
    held: &Held<devices::Mic>,
) -> Result<()> {
    // The microphone opens first, so that nothing said while connecting is lost.
    let (mic, heard, speaker) = devices::open()?;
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
    let level = {
        let (bus, over) = (bus.clone(), held.over.clone());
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
            speaker,
            aloud,
            level: Box::new(level),
            charge: Box::new(charge(spend, model)),
            status: Box::new(status),
            phrases: highdive_core::phrases(),
        };
        let link = live::open(model, key, prompt::setup(model), screen, None);
        session.run(link).await;
    });
    Ok(())
}

fn start(bus: &Bus) -> Result<Talking<devices::Mic>> {
    let Some(LiveSettings { model, screen }) = highdive_core::live_settings()? else {
        return Err("Live conversation is off.".into());
    };
    let tell: Tell = {
        let bus = bus.clone();
        Arc::new(move |state, text, sees| tell(&bus, state, text, sees))
    };
    let bus = bus.clone();
    Ok(begin(tell, START, move |say, held| {
        if let Err(why) = talk(model, screen, &bus, &say, &held) {
            say("ended", &why.to_string(), false);
        }
    }))
}

/// The listener while a live model is chosen. The mic button opens and closes a session; the talk
/// key, pressed, does the same.
pub fn listen(bar: bool) -> Result<()> {
    let bus: Bus = Arc::new(Mutex::new(highdive_core::Feedback::default()));
    let hotkey = highdive_core::voice_settings()?.talk_hotkey;
    let (tx, controls) = channel();
    let refused = bus.clone();
    crate::commands::controls(
        move || crate::talk_keys(hotkey),
        bar.then(|| std::io::BufReader::new(std::io::stdin())),
        move |message| tell(&refused, "ended", &message, false),
        || std::process::exit(0),
        move |control| {
            let _ = tx.send(control);
        },
    );
    let mut talking: Option<Talking<devices::Mic>> = None;
    for control in controls {
        let running = talking
            .as_ref()
            .is_some_and(|t| !t.over.load(Ordering::SeqCst) && !t.thread.is_finished());
        let wanted = match control {
            Control::Open(on) => on,
            Control::Key(true) => !running,
            Control::Key(false) | Control::Lost => continue,
        };
        if !wanted {
            // A run still going is waited for by the old session's thread.
            talking = None;
        } else if !running {
            talking = match start(&bus) {
                Ok(new) => Some(new),
                Err(e) => {
                    tell(&bus, "ended", &e.to_string(), false);
                    None
                }
            };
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
