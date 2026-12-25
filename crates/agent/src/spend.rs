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

/// Nano-USD per token, by token kind. See [`PRICES`] for where each number comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelPrice {
    pub provider: &'static str,
    pub model: &'static str,
    pub input: u64,
    pub cached_input: u64,
    pub output: u64,
}

const fn p(provider: &'static str, model: &'static str, i: u64, c: u64, o: u64) -> ModelPrice {
    ModelPrice {
        provider,
        model,
        input: i,
        cached_input: c,
        output: o,
    }
}

/// Standard (not batch, not priority) rates, text and image input, read on 2026-12-16.
/// Where a model has a long-prompt or dated tier, the dearer one is used so the meter never
/// under-counts; thinking tokens are billed as output.
///
/// - OpenAI: <https://developers.openai.com/api/docs/pricing> (short context is up to 272K tokens)
/// - Anthropic: <https://platform.claude.com/docs/en/about-claude/pricing>
/// - Google: <https://ai.google.dev/gemini-api/docs/pricing> (now <https://aistudio.google.com/docs/pricing>)
/// - DeepSeek, read on 2026-12-25: <https://api-docs.deepseek.com/quick_start/pricing>
///
/// A model that is not listed is metered at its provider's highest listed rates (see [`price`]), so
/// any model works and the cap still holds; its cost is an estimate. The other providers and the user's own server have no
/// rows here: they are billed by the cost a reply reports ([`Billing::Reported`]).
pub const PRICES: &[ModelPrice] = &[
    // $8 in, $0.40 cached, $40 out per million tokens.
    p("openai", "gpt-6.3-astra", 8_000, 400, 40_000),
    // $2, $0.10, $10.
    p("openai", "gpt-6.2-sol", 2_000, 100, 10_000),
    // $1, $0.05, $5.
    p("openai", "gpt-6.1-terra", 1_000, 50, 5_000),
    // $0.10, $0.01, $0.50.
    p("openai", "gpt-6-luna", 100, 10, 500),
    // Claude, read again on 2026-12-22. Ids carry no date from the 4.6 generation on; older models
    // are left out and metered as unlisted.
    p("anthropic", "claude-fable-5-2", 8_000, 200, 40_000),
    p("anthropic", "claude-fable-5-1", 10_000, 250, 50_000),
    p("anthropic", "claude-fable-5", 10_000, 1_000, 50_000),
    p("anthropic", "claude-opus-5-6", 4_000, 200, 20_000),
    p("anthropic", "claude-opus-5-5", 4_000, 200, 20_000),
    p("anthropic", "claude-opus-5", 5_000, 500, 25_000),
    p("anthropic", "claude-opus-4-8", 5_000, 500, 25_000),
    p("anthropic", "claude-opus-4-7", 5_000, 500, 25_000),
    p("anthropic", "claude-opus-4-6", 5_000, 500, 25_000),
    p("anthropic", "claude-sonnet-5-6", 2_000, 100, 10_000),
    p("anthropic", "claude-sonnet-5-5", 2_000, 100, 10_000),
    p("anthropic", "claude-sonnet-5", 2_000, 200, 10_000),
    p("anthropic", "claude-sonnet-4-6", 3_000, 300, 15_000),
    // Prompts over 100K tokens: $0.50, $0.05, $2.50 (up to 100K it is $0.10, $0.01, $0.50).
    p("anthropic", "claude-haiku-5-5", 500, 50, 2_500),
    // Gemini 4, read on 2026-12-25. From 2027-01-12 a cache write costs 1.25x the input rate, which
    // is what input is metered at here: $4, $3, $1.50 and $1.50 in, then cached and out.
    p("google", "gemini-4-carbon", 5_000, 200, 20_000),
    p("google", "gemini-4-neon", 3_750, 150, 15_000),
    p("google", "gemini-helium", 1_875, 75, 7_500),
    p("google", "gemini-4-hydrogen", 1_875, 75, 7_500),
    // From 2027-01-01: $1.50, $0.15, $7.50 (until 2026-12-31 it is $0.75, $0.075, $3.75).
    p("google", "gemini-3.8-flash", 1_500, 150, 7_500),
    // $0.30, $0.03, $2.50.
    p("google", "gemini-3.5-flash-lite", 300, 30, 2_500),
    // DeepSeek's peak rates; off peak they are half. $0.30, $0.006, $1.20.
    p("deepseek", "deepseek-flash", 300, 6, 1_200),
    // $1.32, $0.044, $3.96.
    p("deepseek", "deepseek-v4-pro", 1_320, 44, 3_960),
];

/// The listed rates of the model, else the highest listed rate of each token kind for its
/// provider, marked as an estimate. None only for a provider with no rows.
pub fn price(provider: &str, model: &str) -> Option<(ModelPrice, bool)> {
    let rows = || PRICES.iter().filter(|p| p.provider == provider);
    if let Some(listed) = rows().find(|p| p.model == model) {
        return Some((*listed, false));
    }
    let highest = rows().copied().reduce(|a, b| ModelPrice {
        input: a.input.max(b.input),
        cached_input: a.cached_input.max(b.cached_input),
        output: a.output.max(b.output),
        ..a
    })?;
    Some((highest, true))
}

/// Billed tokens of one request. `input` excludes `cached_input` and `cache_written`: adapters for
/// providers that report them together subtract before they get here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cached_input: u64,
    /// Input the provider stored in its cache, billed above the input rate (Anthropic).
    pub cache_written: u64,
    pub output: u64,
    /// What the endpoint itself charged, in nano-USD (OpenRouter's `usage.cost`), when it says.
    pub reported_nano_usd: Option<u64>,
}

/// How an engine's requests are paid for.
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
                "Daily spend cap reached ({}{} of {}). Nothing was sent. Raise the cap in Settings → Provider, or wait for tomorrow (UTC); stop, pause and the other reflexes still work.",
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
            Some(path) => read_day(path, day)?,
            None => Day {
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
                    // A 5-minute cache write costs 1.25 times the input rate on every Claude model.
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

/// The meter shared by the agent and whatever shows usage.
#[derive(Clone)]
pub struct Spend(Arc<Mutex<Meter>>);

impl Spend {
    pub fn new(meter: Meter) -> Self {
        Self(Arc::new(Mutex::new(meter)))
    }

    /// The configured cap and `highdive/spend.json` under the state folder.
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

    /// For the bar and the settings: what today has cost so far.
    pub fn today(&self) -> Day {
        self.0.lock().unwrap().today.clone()
    }
}

#[cfg(test)]
mod tests;
