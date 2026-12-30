//! Price table, usage accounting and the daily cap.
//!
//! Money is counted in nano-USD (10^-9 USD) per token, which is the table's USD per million
//! tokens times 1000, so every price below is a whole number and cost is integer arithmetic.
//! The cap is the config's `daily_spend_cap_cents`. The day is a UTC day.
//! shortcut: the day rolls over at UTC midnight, not local midnight; a timezone database is
//! not worth a dependency until someone asks.
use serde::{Deserialize, Serialize};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Nano-USD per token (1000 is $1 per million), by token kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelPrice {
    pub input: u64,
    pub cached_input: u64,
    pub output: u64,
}

/// The standard rates of the model in `models.tsv` (`update.mjs` keeps the dearer of two), else the
/// highest rate of each token kind for its provider, marked as an estimate: any model works and the cap
/// still holds. None only for a provider with no prices.
pub fn price(provider: &str, model: &str) -> Option<(ModelPrice, bool)> {
    let models = highdive_core::providers::models(provider);
    let rates = |[input, cached_input, output]: [u64; 3]| ModelPrice {
        input,
        cached_input,
        output,
    };
    if let Some(price) = models.iter().find(|m| m.id == model).and_then(|m| m.price) {
        return Some((rates(price), false));
    }
    let highest = models
        .iter()
        .filter_map(|m| m.price)
        .reduce(|a, b| std::array::from_fn(|kind| a[kind].max(b[kind])))?;
    Some((rates(highest), true))
}

/// Billed tokens of one request. `input` excludes `cached_input` and `cache_written`: adapters for
/// providers that report them together subtract before they get here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cached_input: u64,
    /// Input the provider stored in its cache, billed above the input rate (Anthropic, OpenAI).
    pub cache_written: u64,
    pub output: u64,
    /// What the endpoint itself charged, in nano-USD (OpenRouter's `usage.cost`), when it says.
    pub reported_nano_usd: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Billing {
    /// The user's ChatGPT plan through Codex, or a server on this computer: no money moves, so
    /// requests are counted, never priced.
    Plan,
    Paid {
        provider: String,
        model: String,
    },
    /// An endpoint that prices every model its own way (OpenRouter): no price table row exists, so
    /// the cost is what the endpoint reports for each request. One that reports none (a
    /// subscription, free credits, a local model) is counted like a plan turn: the endpoint's own
    /// limits apply, and nothing guesses which endpoints are free.
    Reported {
        model: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    CapReached {
        spent: u64,
        cap_cents: u64,
        /// The model has no listed price, so what was spent is an upper estimate.
        estimate: bool,
    },
    LedgerUnavailable,
    NoPrice {
        provider: String,
        model: String,
    },
}

fn usd(nano: u64) -> String {
    let cents = nano / NANO_PER_CENT;
    format!("${}.{:02}", cents / 100, cents % 100)
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LedgerUnavailable => {
                f.write_str("Daily spend totals could not be read or saved. Nothing was sent.")
            }
            Self::CapReached {
                spent,
                cap_cents,
                estimate,
            } => write!(
                f,
                "Daily spend cap reached ({}{} of {}). Nothing was sent. Raise it or turn it off under Safety in Settings, or wait for tomorrow (UTC); stop, pause and the other reflexes still work.",
                if *estimate { "an estimated " } else { "" },
                usd(*spent),
                usd(cap_cents.saturating_mul(NANO_PER_CENT))
            ),
            Self::NoPrice { provider, model } => write!(
                f,
                "No price is known for {provider}/{model}, so the daily cap cannot be enforced. Nothing was sent."
            ),
        }
    }
}

impl std::error::Error for Refusal {}

const NANO_PER_CENT: u64 = 10_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Day {
    /// Days since 1970-01-01 UTC.
    pub day: u32,
    pub nano_usd: u64,
    pub paid_requests: u64,
    /// Turns sent through the ChatGPT plan: counted, never priced.
    pub plan_turns: u64,
}

impl Day {
    fn add(&mut self, other: &Self) {
        self.nano_usd = self.nano_usd.saturating_add(other.nano_usd);
        self.paid_requests = self.paid_requests.saturating_add(other.paid_requests);
        self.plan_turns = self.plan_turns.saturating_add(other.plan_turns);
    }
}

pub struct Meter {
    /// `u64::MAX` is no limit: then nothing is refused, read or saved.
    cap_cents: u64,
    today: Day,
    // Charges not yet persisted, kept across a busy lock or a write failure.
    pending: Day,
    store: Option<PathBuf>,
}

fn read_day(path: &Path, day: u32) -> io::Result<Day> {
    match highdive_core::while_held(|| fs::read(path)) {
        Ok(bytes) => {
            let saved: Day = serde_json::from_slice(&bytes)
                .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
            if saved.day >= day {
                return Ok(saved);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(Day {
        day,
        ..Day::default()
    })
}

impl Meter {
    /// A damaged ledger never resets the cap to zero.
    pub fn open(store: Option<PathBuf>, cap_cents: u64, day: u32) -> io::Result<Self> {
        let today = match &store {
            Some(path) if cap_cents != u64::MAX => read_day(path, day)?,
            _ => Day {
                day,
                ..Day::default()
            },
        };
        Ok(Self {
            cap_cents,
            today,
            pending: Day::default(),
            store,
        })
    }

    pub fn today(&self) -> &Day {
        &self.today
    }

    fn roll(&mut self, day: u32) {
        if self.today.day < day {
            self.pending = Day::default();
            self.today = Day {
                day,
                ..Day::default()
            };
        }
    }

    /// Whether a request may go out. A plan turn costs no money and is always allowed; a paid
    /// one needs a price and room under the cap (a cap of 0 allows none).
    pub fn admit(&mut self, billing: &Billing, day: u32) -> Result<(), Refusal> {
        self.roll(day);
        if self.cap_cents == u64::MAX {
            return Ok(());
        }
        match billing {
            Billing::Plan => return Ok(()),
            Billing::Paid { provider, model } if price(provider, model).is_none() => {
                return Err(Refusal::NoPrice {
                    provider: provider.clone(),
                    model: model.clone(),
                });
            }
            Billing::Paid { .. } | Billing::Reported { .. } => {}
        }
        if let Some(path) = &self.store {
            if self.pending != Day::default() {
                self.save().map_err(|_| Refusal::LedgerUnavailable)?;
            } else {
                self.today = read_day(path, day).map_err(|_| Refusal::LedgerUnavailable)?;
            }
        }
        if self.today.day > day {
            return Err(Refusal::LedgerUnavailable);
        }
        if self.today.nano_usd >= self.cap_cents.saturating_mul(NANO_PER_CENT) {
            return Err(Refusal::CapReached {
                spent: self.today.nano_usd,
                cap_cents: self.cap_cents,
                estimate: matches!(billing, Billing::Paid { provider, model }
                    if price(provider, model).is_some_and(|(_, estimate)| estimate)),
            });
        }
        Ok(())
    }

    /// Counts a finished request. The last request may overshoot the cap; the next is refused.
    pub fn record(&mut self, billing: &Billing, used: Tokens, day: u32) -> io::Result<()> {
        self.roll(day);
        if self.cap_cents == u64::MAX {
            return Ok(());
        }
        if self.today.day > day {
            return Ok(()); // This ledger retains only the newest UTC day.
        }
        let mut delta = Day::default();
        match billing {
            Billing::Plan => delta.plan_turns = 1,
            Billing::Reported { .. } => match used.reported_nano_usd {
                Some(cost) => {
                    delta.nano_usd = cost;
                    delta.paid_requests = 1;
                }
                None => delta.plan_turns = 1,
            },
            Billing::Paid { provider, model } => {
                let (price, _) = price(provider, model)
                    .ok_or_else(|| io::Error::other("usage for a model without a price"))?;
                delta.nano_usd = used
                    .input
                    .saturating_mul(price.input)
                    .saturating_add(used.cached_input.saturating_mul(price.cached_input))
                    // A 5-minute cache write costs 1.25 times the input rate on every Claude model, and any
                    // cache write does on OpenAI.
                    .saturating_add(
                        used.cache_written
                            .saturating_mul(price.input + price.input / 4),
                    )
                    .saturating_add(used.output.saturating_mul(price.output));
                delta.paid_requests = 1;
            }
        }
        self.today.add(&delta);
        if self.store.is_some() {
            self.pending.add(&delta);
            self.save()?;
        }
        Ok(())
    }

    fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.store else {
            return Ok(());
        };
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("spend file has no folder"))?;
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(dir)?;
        // The daemon and benchmark can both settle charges. Lock a separate inode:
        // the atomic rename replaces the ledger inode and readers don't need a lock.
        let mut options = fs::File::options();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let lock = options.open(path.with_added_extension("lock"))?;
        if !lock.metadata()?.is_file() {
            return Err(io::Error::other("expected a regular spend lock file"));
        }
        let until = Instant::now() + Duration::from_millis(50);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) => return Err(e.into()),
            }
        }
        let mut total = read_day(path, self.today.day)?;
        if total.day > self.today.day {
            // A writer that woke up after midnight must not replace the newer day.
            self.today = total;
            self.pending = Day::default();
            return Ok(());
        }
        total.add(&self.pending);
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &total)?;
        highdive_core::put_in_place(file, path)?;
        self.today = total;
        self.pending = Day::default();
        Ok(())
    }
}

fn utc_day() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86_400) as u32
}

#[derive(Clone)]
pub struct Spend(Arc<Mutex<Meter>>);

impl Spend {
    pub fn new(meter: Meter) -> Self {
        Self(Arc::new(Mutex::new(meter)))
    }

    pub fn from_config() -> io::Result<Self> {
        let state = highdive_core::folders::state_home()?;
        let cap = highdive_core::daily_spend_cap_cents()?;
        let path = state.join("highdive/spend.json");
        Ok(Self::new(Meter::open(Some(path), cap, utc_day())?))
    }

    pub fn admit(&self, billing: &Billing) -> Result<(), Refusal> {
        self.0.lock().unwrap().admit(billing, utc_day())
    }

    pub fn record(&self, billing: &Billing, used: Tokens) -> io::Result<()> {
        self.0.lock().unwrap().record(billing, used, utc_day())
    }

    pub(crate) fn set_cap_cents(&self, cap_cents: u64) {
        self.0.lock().unwrap().cap_cents = cap_cents;
    }

    pub fn today(&self) -> Day {
        self.0.lock().unwrap().today.clone()
    }
}

#[cfg(test)]
mod tests;
