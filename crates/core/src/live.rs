//! The live models: who makes them, what they cost and where their key is saved.

#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    /// The provider whose saved key is used, and the variable that stands in for it.
    pub provider: &'static str,
    pub env_key: &'static str,
    /// Shown before the first start.
    pub price: &'static str,
    /// What a minute costs at least or about, in nano-USD: charged by the clock, so that a
    /// session counts towards the daily limit even if its usage never arrives.
    pub minute: u64,
    /// The same with the screen shared.
    pub minute_screen: u64,
    /// Whether it takes pictures, so the screen can be shared.
    pub screen: bool,
}

/// From the makers' pricing pages, read on 2026-12-28 (USD).
pub const MODELS: [Model; 4] = [
    Model {
        id: "gemini-live-1",
        name: "Gemini Live",
        maker: "Google",
        provider: "gemini",
        env_key: "GEMINI_API_KEY",
        price: "About $0.02 a minute of talk, more in long talks; more with the screen. Billed by Google per token.",
        // $0.005 in and $0.018 out: each minute heard and spoken.
        minute: 23_000_000,
        minute_screen: 38_000_000,
        screen: true,
    },
    Model {
        id: "gemini-4-live",
        name: "Gemini 4 Live",
        maker: "Google",
        provider: "gemini",
        env_key: "GEMINI_API_KEY",
        price: "About $0.02 a minute of talk, more in long talks; more with the screen. Billed by Google per token.",
        minute: 23_000_000,
        minute_screen: 38_000_000,
        screen: true,
    },
    Model {
        id: "gpt-live-1.2",
        name: "GPT-Live",
        maker: "OpenAI",
        provider: "openai",
        env_key: "OPENAI_API_KEY",
        price: "$0.05 a minute while the session is open ($0.07 with the screen). Billed by OpenAI per second.",
        minute: 50_000_000,
        minute_screen: 70_000_000,
        screen: true,
    },
    Model {
        id: "gemini-live-duplex-1",
        name: "Gemini Live Duplex",
        maker: "Google",
        provider: "gemini",
        env_key: "GEMINI_API_KEY",
        price: "$0.09 a minute while the session is open ($0.105 with the screen), plus thinking. Billed by Google.",
        minute: 90_000_000,
        minute_screen: 105_000_000,
        screen: true,
    },
];

impl Model {
    /// Google's Live Duplex: it sends sound without a break, takes only video and was seen to
    /// call a thing done which was not.
    pub fn duplex(&self) -> bool {
        self.id.contains("duplex")
    }

    /// Whether what the user types can be sent to it. Else the maker's usual model does it.
    pub fn reads(&self) -> bool {
        !self.duplex() && !self.delegates()
    }

    /// Whether it hands work over instead of calling the tools.
    pub fn delegates(&self) -> bool {
        self.provider == "openai"
    }
}

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}
