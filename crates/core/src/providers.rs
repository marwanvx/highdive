//! The providers Highdive can send requests to. This table is what the engine, the config, the CLI and
//! the settings page know about them: an ordinary OpenAI-compatible service is one more row.

/// How a provider is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// The Codex program on this computer.
    Codex,
    /// OpenAI Responses.
    Responses,
    /// OpenAI-compatible chat completions.
    Chat,
    /// Anthropic Messages.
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
    /// The API root, the only place its key goes. Empty: the user's own server (`base_url`).
    pub address: &'static str,
    pub env_key: &'static str,
    /// Empty: the user must pick a model.
    pub model: &'static str,
    /// Its name in the price table; empty: billed by what a reply says it cost.
    pub prices: &'static str,
    /// A reply says what it cost.
    pub reports_cost: bool,
    /// Where to read how to get a key.
    pub key_page: &'static str,
    /// The official mark as SVG, where its terms allow this use (see icons/NOTICE.md).
    pub icon: &'static str,
}

const NONE: Provider = Provider {
    id: "",
    name: "",
    about: "",
    protocol: Protocol::Chat,
    address: "",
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
        about: "Through the Codex you signed in to on this computer.",
        protocol: Protocol::Codex,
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
        key_page: "https://developers.openai.com/api/docs/quickstart",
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
        key_page: "https://platform.claude.com/docs/en/manage-claude/api-keys",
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
        key_page: "https://ai.google.dev/gemini-api/docs/api-key",
        ..NONE
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        about: "Models of many makers behind one key.",
        address: "https://openrouter.ai/api/v1",
        env_key: "OPENROUTER_API_KEY",
        reports_cost: true,
        key_page: "https://openrouter.ai/docs/api_reference/authentication",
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
        key_page: "https://vercel.com/docs/ai-gateway/authentication-and-byok",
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
        key_page: "https://api-docs.deepseek.com/",
        icon: include_str!("../icons/deepseek.svg"),
        ..NONE
    },
    Provider {
        id: "opencode-go",
        name: "OpenCode Go",
        about: "A subscription to open models, offered for coding agents.",
        address: "https://opencode.ai/inference/go/openai/v1",
        env_key: "OPENCODE_API_KEY",
        key_page: "https://opencode.ai/docs/console/go/",
        ..NONE
    },
    Provider {
        id: "opencode-zen",
        name: "OpenCode Zen",
        about: "OpenCode's pay-as-you-go models.",
        address: "https://opencode.ai/inference/openai/v1",
        env_key: "OPENCODE_API_KEY",
        key_page: "https://opencode.ai/docs/console/models/",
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

    /// The view box, path and fill of the mark; every icon file is one path.
    pub fn mark(&self) -> Option<[&'static str; 3]> {
        let get = |name: &str| self.icon.split_once(name)?.1.split_once('"').map(|v| v.0);
        Some([get(" viewBox=\"")?, get(" d=\"")?, get(" fill=\"")?])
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
