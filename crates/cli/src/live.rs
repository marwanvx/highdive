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
};

/// The key for this model, from the environment or the keyring; asks to unlock it, as this is
/// something the user just started.
fn key(model: &Model) -> Result<String> {
    if let Ok(key) = std::env::var(model.env_key)
        && !key.trim().is_empty()
    {
        return Ok(key.trim().into());
    }
    let unreadable = |_| "The keyring could not be read.";
    highdive_core::secret::unlock(model.provider).map_err(unreadable)?;
    let stored = highdive_core::secret::find(model.provider).map_err(unreadable)?;
    stored
        .as_deref()
        .and_then(|s| highdive_core::providers::key_for(s, None).0)
        .map(str::to_owned)
        .ok_or_else(|| {
            format!(
                "No {} key is saved. Paste it in Settings, under Live conversation.",
                model.maker
            )
            .into()
        })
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
    if !text.is_empty() {
        highdive_core::note!("live: {state}: {text}");
    }
    bus.lock().unwrap().send(VoiceEvent::Live {
        state: state.into(),
        text: text.into(),
        screen,
    });
}

/// A session in progress. Dropping `_mic` closes the microphone, which ends it.
struct Talking {
    _mic: devices::Mic,
    over: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

/// The microphone opens first, so that nothing said while connecting is lost.
fn start(bus: &Bus) -> Result<Talking> {
    let Some(LiveSettings { model, screen }) = highdive_core::live_settings()? else {
        return Err("Live conversation is off.".into());
    };
    let spend = Spend::from_config()?;
    let daemon = highdive_core::control_path()?;
    let (mic, heard, speaker) = devices::open()?;
    // GPT-Live's video may yet fail, so nothing says it sees before it is connected.
    tell(bus, "connecting", "", screen && !model.delegates());
    let over = Arc::new(AtomicBool::new(false));
    let (ended, bus) = (over.clone(), bus.clone());
    let thread = thread::spawn(move || {
        let say = {
            let (bus, ended) = (bus.clone(), ended.clone());
            move |state: &str, text: &str, sees: bool| {
                if state == "ended" {
                    ended.store(true, Ordering::SeqCst);
                }
                // Told above, when the microphone opened.
                if state != "connecting" || !text.is_empty() {
                    tell(&bus, state, text, sees);
                }
            }
        };
        let fail = |why: String| {
            ended.store(true, Ordering::SeqCst);
            tell(&bus, "ended", &why, false);
        };
        // The keyring may ask for a password, so this is not on the control thread.
        let key = match key(model) {
            Ok(key) => key,
            Err(e) => return fail(e.to_string()),
        };
        let runtime = match runtime() {
            Ok(runtime) => runtime,
            Err(e) => return fail(e.to_string()),
        };
        runtime.block_on(async {
            let level = {
                let bus = bus.clone();
                move |percent| bus.lock().unwrap().send(VoiceEvent::Level { percent })
            };
            let session = Session {
                model,
                screen,
                daemon,
                mic: heard,
                speaker,
                level: Box::new(level),
                charge: Box::new(charge(spend, model)),
                status: Box::new(say),
                phrases: highdive_core::phrases(),
            };
            let link = live::open(model, key, prompt::setup(model), screen, None);
            session.run(link).await;
        });
    });
    Ok(Talking {
        _mic: mic,
        over,
        thread,
    })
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
    let mut talking: Option<Talking> = None;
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
