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
    /// The one size every picture must have, in pixels, for a model whose video may not change
    /// resolution during a session; None when any size goes.
    pub frame: Option<(u32, u32)>,
}

/// From the makers' pricing pages, read on 2026-12-28 and 2027-01-02. ModelBest prices in credits
/// and does not publish their value in money; its row takes a note where it assumes one.
pub const MODELS: [Model; 5] = [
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
        frame: None,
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
        frame: None,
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
        frame: None,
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
        frame: None,
    },
    Model {
        id: "minicpm-o-5.5",
        name: "MiniCPM-o 5.5",
        maker: "ModelBest",
        provider: "modelbest",
        env_key: "MODELBEST_API_KEY",
        price: "0.3 credits a minute while the session is open (0.45 with the screen). ModelBest does not publish what a credit costs.",
        // ModelBest bills by the session in credits (0.3 and 0.45 a minute) and does not publish
        // their value in money. One credit is taken here to be one cent, the common credit unit:
        // a guess, to be confirmed with a real account before anyone relies on the daily limit
        // for this model.
        minute: 3_000_000,
        minute_screen: 4_500_000,
        screen: true,
        // Its video is one frame a second at a fixed resolution for the whole session: 640x360,
        // which keeps a 16:9 screen without stretching it. Small text is read with the tools.
        frame: Some((640, 360)),
    },
];

impl Model {
    /// Google's Live Duplex: it sends sound without a break, takes only video and was seen to
    /// call a thing done which was not. MiniCPM-o 5.5 listens while it speaks too, but none of
    /// those were seen of it, so it is not one of these.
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
