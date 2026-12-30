//! The providers Highdive can send requests to. This table is what the engine, the config, the CLI and
//! the settings page know about them: an ordinary OpenAI-compatible service is one more row.

use crate::Thinking;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Codex,
    /// OpenAI Responses.
    Responses,
    /// OpenAI-compatible chat completions.
    Chat,
    Anthropic,
    /// Gemini generateContent.
    Gemini,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Provider {
    /// The `engine` of config.toml, and the name its key is stored under.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub protocol: Protocol,
    /// The API root, the only place its key goes. Empty: at an address of the user's own (`base_url`).
    pub address: &'static str,
    /// What follows the host of the user's address, whatever else they pasted. Empty: the address is whole.
    pub path: &'static str,
    pub env_key: &'static str,
    /// Empty: the user must pick a model.
    pub model: &'static str,
    /// Its name in the price table; empty: billed by what a reply says it cost.
    pub prices: &'static str,
    pub reports_cost: bool,
    pub key_page: &'static str,
    /// The official mark, if we show one: SVG, or a picture of the bar's.
    pub icon: &'static str,
}

const NONE: Provider = Provider {
    id: "",
    name: "",
    about: "",
    protocol: Protocol::Chat,
    address: "",
    path: "",
    env_key: "",
    model: "",
    prices: "",
    reports_cost: false,
    key_page: "",
    icon: "",
};

/// In the order the settings page lists them.
pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "codex",
        name: "ChatGPT plan",
        about: "No API key. Uses the Codex you are signed in to.",
        protocol: Protocol::Codex,
        key_page: "https://developers.openai.com/codex/cli",
        icon: include_str!("../icons/openai.svg"),
        ..NONE
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        about: "With an API key. You pay for what you use.",
        protocol: Protocol::Responses,
        address: "https://api.openai.com/v1",
        env_key: "OPENAI_API_KEY",
        model: "gpt-6.2-sol",
        prices: "openai",
        key_page: "https://platform.openai.com/api-keys",
        icon: include_str!("../icons/openai.svg"),
        ..NONE
    },
    Provider {
        id: "anthropic",
        name: "Anthropic",
        about: "Claude, with an API key. You pay for what you use.",
        protocol: Protocol::Anthropic,
        address: "https://api.anthropic.com",
        env_key: "ANTHROPIC_API_KEY",
        model: "claude-sonnet-5-6",
        prices: "anthropic",
        key_page: "https://platform.claude.com/settings/keys",
        ..NONE
    },
    Provider {
        id: "gemini",
        name: "Google Gemini",
        about: "With an API key. You pay for what you use.",
        protocol: Protocol::Gemini,
        address: "https://generativelanguage.googleapis.com/v1beta",
        env_key: "GEMINI_API_KEY",
        model: "gemini-helium",
        prices: "google",
        key_page: "https://aistudio.google.com/apikey",
        icon: "gemini.png",
        ..NONE
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        about: "Models of many makers behind one key.",
        address: "https://openrouter.ai/api/v1",
        env_key: "OPENROUTER_API_KEY",
        reports_cost: true,
        key_page: "https://openrouter.ai/settings/keys",
        icon: include_str!("../icons/openrouter.svg"),
        ..NONE
    },
    Provider {
        id: "vercel",
        name: "Vercel AI Gateway",
        about: "Models of many makers, paid with Vercel credits.",
        address: "https://ai-gateway.vercel.sh/v1",
        env_key: "AI_GATEWAY_API_KEY",
        reports_cost: true,
        key_page: "https://vercel.com/d?to=%2F%5Bteam%5D%2F%7E%2Fai%2Fapi-keys",
        icon: include_str!("../icons/vercel.svg"),
        ..NONE
    },
    Provider {
        id: "deepseek",
        name: "DeepSeek",
        about: "DeepSeek's own API. Only some of its models see pictures.",
        address: "https://api.deepseek.com",
        env_key: "DEEPSEEK_API_KEY",
        model: "deepseek-flash",
        prices: "deepseek",
        key_page: "https://platform.deepseek.com/api_keys",
        icon: include_str!("../icons/deepseek.svg"),
        ..NONE
    },
    Provider {
        id: "opencode-go",
        name: "OpenCode Go",
        about: "A subscription to open models, offered for coding agents.",
        address: "https://opencode.ai/inference/go/openai/v1",
        env_key: "OPENCODE_API_KEY",
        key_page: "https://opencode.ai/auth",
        ..NONE
    },
    Provider {
        id: "opencode-zen",
        name: "OpenCode Zen",
        about: "OpenCode's pay-as-you-go models.",
        address: "https://opencode.ai/inference/openai/v1",
        env_key: "OPENCODE_API_KEY",
        key_page: "https://opencode.ai/auth",
        ..NONE
    },
    Provider {
        id: "google-cloud",
        name: "Google Cloud",
        about: "Gemini, with an API key of your Google Cloud account.",
        protocol: Protocol::Gemini,
        address: "https://aiplatform.googleapis.com/v1/publishers/google",
        env_key: "GOOGLE_API_KEY",
        model: "gemini-helium",
        prices: "google",
        key_page: "https://docs.cloud.google.com/gemini/platform/models/start/express-mode",
        icon: "gemini.png",
        ..NONE
    },
    Provider {
        id: "databricks",
        name: "Databricks",
        about: "Models of many makers in your company's workspace.",
        path: "/ai-gateway/mlflow/v1",
        env_key: "DATABRICKS_TOKEN",
        model: "system.ai.claude-sonnet-5-6",
        key_page: "https://docs.databricks.com/aws/en/dev-tools/auth/pat",
        icon: include_str!("../icons/databricks.svg"),
        ..NONE
    },
    Provider {
        id: "compatible",
        name: "Your server, OpenAI API",
        about: "A model on this computer, or any server that accepts OpenAI chat requests.",
        env_key: "HIGHDIVE_COMPATIBLE_API_KEY",
        ..NONE
    },
    Provider {
        id: "compatible-anthropic",
        name: "Your server, Anthropic API",
        about: "A server that accepts Anthropic Messages requests.",
        protocol: Protocol::Anthropic,
        env_key: "HIGHDIVE_ANTHROPIC_COMPATIBLE_API_KEY",
        ..NONE
    },
];

impl Provider {
    /// The user says where it is.
    pub fn custom(&self) -> bool {
        self.address.is_empty() && self.protocol != Protocol::Codex
    }

    /// Only a server of the user's own may do without a key.
    pub fn needs_key(&self) -> bool {
        !self.custom() || !self.path.is_empty()
    }
}

/// Hears, but is no provider of tasks.
pub const DEEPGRAM_ICON: &str = include_str!("../icons/deepgram.svg");

/// The view box, path and fill of an SVG mark, each file being one path, or the name of a picture.
pub fn mark(icon: &str) -> serde_json::Value {
    let get = |name: &str| icon.split_once(name)?.1.split_once('"').map(|v| v.0);
    match (get(" viewBox=\""), get(" d=\""), get(" fill=\"")) {
        (Some(area), Some(path), Some(fill)) => serde_json::json!([area, path, fill]),
        _ if icon.ends_with(".png") => icon.into(),
        _ => serde_json::Value::Null,
    }
}

/// The thinking levels a model takes, in order; empty when it takes none or is not known, because a
/// setting it does not have can be refused. Read on the makers' pages: a new model needs a line here.
/// openai: developers.openai.com/api/docs/models, anthropic: platform.claude.com effort,
/// gemini: ai.google.dev/gemini-api/docs/generate-content/thinking, deepseek: api-docs.deepseek.com.
pub fn thinking(engine: &str, model: &str) -> &'static [Thinking] {
    use Thinking::{High, Low};
    // The gateways name a model after its maker, some with dots where the maker has dashes.
    let (maker, model) = match engine {
        "openrouter" | "vercel" => model.split_once('/').unwrap_or_default(),
        _ => (engine, model),
    };
    match (maker, model.replace('.', "-").as_str()) {
        ("codex", _)
        | (
            "openai",
            "gpt-6-luna" | "gpt-6-1-terra" | "gpt-6-1-sol" | "gpt-6-2-sol" | "gpt-6-3-astra",
        )
        | (
            "anthropic",
            "claude-fable-5-2"
            | "claude-mythos-5-2"
            | "claude-fable-5-1"
            | "claude-mythos-5-1"
            | "claude-fable-5"
            | "claude-mythos-5"
            | "claude-mythos-preview"
            | "claude-opus-5-6"
            | "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-opus-4-8"
            | "claude-opus-4-7"
            | "claude-opus-4-6"
            | "claude-opus-4-5"
            | "claude-opus-4-5-20251101"
            | "claude-sonnet-5-6"
            | "claude-sonnet-5-5"
            | "claude-sonnet-5"
            | "claude-sonnet-4-6"
            | "claude-haiku-5-5",
        )
        | (
            "gemini" | "google" | "google-cloud",
            "gemini-helium"
            | "gemini-4-carbon"
            | "gemini-4-neon"
            | "gemini-4-hydrogen"
            | "gemini-3-8-flash"
            | "gemini-3-6-flash"
            | "gemini-3-5-flash-lite"
            | "gemini-3-1-flash-lite"
            | "gemini-3-1-pro-preview"
            | "gemini-3-flash-preview"
            | "gemini-robotics-er-2-preview",
        ) => &Thinking::ALL,
        // DeepSeek reads medium as high.
        ("gemini" | "google" | "google-cloud", "gemini-3-pro-preview") | ("deepseek", _) => {
            &[Low, High]
        }
        _ => &[],
    }
}

pub fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// The listed provider whose server an address of the user's points at, for that server's quirks.
pub fn at(url: &str) -> Option<&'static Provider> {
    let here = origin(url)?;
    PROVIDERS
        .iter()
        .find(|p| origin(p.address).as_ref() == Some(&here))
}

/// `scheme://host[:port]` of an address a key may be sent to: https, or plain http on this computer.
pub fn origin(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next()?;
    let allowed = scheme == "https" || (scheme == "http" && crate::is_loopback(url));
    if !allowed
        || authority.is_empty()
        || authority.contains(['@', '\\'])
        || url.contains(char::is_whitespace)
    {
        return None;
    }
    let authority = authority.to_ascii_lowercase();
    let port = if scheme == "https" { ":443" } else { ":80" };
    Some(format!(
        "{scheme}://{}",
        authority.strip_suffix(port).unwrap_or(&authority)
    ))
}

/// What the keyring holds: a key of the user's own server is kept with the server it is for.
pub fn stored_key(key: &str, server: Option<&str>) -> String {
    server.map_or_else(|| key.to_owned(), |server| format!("{key}\n{server}"))
}

/// The key in a stored value, if it may go to `server` (None: a listed provider), and whether it was
/// saved without a server, by an older release, and must now be stored with this one.
pub fn key_for<'a>(stored: &'a str, server: Option<&str>) -> (Option<&'a str>, bool) {
    // A key stored by hand may end in a line break.
    let stored = stored.trim();
    match (stored.split_once('\n'), server) {
        (None, server) => (Some(stored), server.is_some()),
        (Some((key, saved)), Some(server)) if saved == server => (Some(key), false),
        _ => (None, false),
    }
}

/// Whether a key is saved that may be used: for `server` when the provider is the user's own.
pub fn key_saved(id: &str, server: Option<&str>) -> std::io::Result<bool> {
    if server.is_none() {
        return crate::secret::has(id);
    }
    let Some(stored) = crate::secret::find(id)? else {
        return Ok(false);
    };
    let (key, adopt) = key_for(&stored, server);
    if let Some(key) = key.filter(|_| adopt) {
        crate::secret::store(id, &stored_key(key, server))?;
    }
    Ok(key.is_some())
}

#[cfg(test)]
mod tests;
