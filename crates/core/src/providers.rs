//! The providers Highdive can send requests to, and what is known of their models. This is what the
//! engine, the config, the CLI and the settings page go by.
//!
//! `models.tsv` comes from <https://models.dev> through `update.mjs` and is part of the build, never
//! fetched: it says where keys and pictures go. OpenAI-compatible services come with it; a provider with
//! something of its own has a row here.

use crate::{Thinking, engine::Program};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// The user's own Codex runs the conversation, on their plan.
    Codex,
    /// The user's own Claude Code runs the conversation, on their plan.
    ClaudeCode,
    /// The user's own Antigravity CLI runs the conversation, on their Google plan.
    Antigravity,
    /// OpenAI Responses.
    Responses,
    /// OpenAI-compatible chat completions.
    Chat,
    Anthropic,
    /// Gemini generateContent.
    Gemini,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Its name in `models.tsv`, if it is there.
    pub list: &'static str,
    /// Each reply says what it cost.
    pub reports_cost: bool,
    /// Paid by subscription: a request has no price of its own.
    pub plan: bool,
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
    list: "",
    reports_cost: false,
    plan: false,
    key_page: "",
    icon: "",
};

/// In the order the settings page lists them.
pub static PROVIDERS: LazyLock<Vec<Provider>> = LazyLock::new(|| {
    let listed = LIST.lines().filter_map(|line| {
        let f: Vec<_> = line.strip_prefix('@')?.split('\t').collect();
        let [id, name, address, env_key, key_page, plan, icon] = f[..] else {
            return None;
        };
        Some(Provider {
            id,
            name,
            address,
            env_key,
            key_page,
            plan: !plan.is_empty(),
            // Who gets the key and the pictures, as many of these are little known.
            about: address.split('/').nth(2)?,
            icon,
            list: id,
            ..NONE
        })
    });
    OWN.iter().copied().chain(listed).collect()
});

const OWN: &[Provider] = &[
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
        id: "claude-code",
        name: "Claude plan",
        about: "No API key. Uses the Claude Code you are signed in to.",
        protocol: Protocol::ClaudeCode,
        key_page: "https://code.claude.com/docs/en/setup",
        icon: include_str!("../icons/anthropic.svg"),
        ..NONE
    },
    Provider {
        id: "antigravity",
        name: "Google plan",
        about: "No API key. Uses the Antigravity CLI you are signed in to.",
        protocol: Protocol::Antigravity,
        key_page: "https://antigravity.google/docs/install",
        icon: "gemini.png",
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
        list: "openai",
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
        list: "anthropic",
        key_page: "https://platform.claude.com/settings/keys",
        icon: include_str!("../icons/anthropic.svg"),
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
        list: "google",
        key_page: "https://aistudio.google.com/apikey",
        icon: "gemini.png",
        ..NONE
    },
    Provider {
        id: "openrouter",
        list: "openrouter",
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
        list: "vercel",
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
        list: "deepseek",
        key_page: "https://platform.deepseek.com/api_keys",
        icon: include_str!("../icons/deepseek.svg"),
        ..NONE
    },
    Provider {
        id: "modelbest",
        name: "ModelBest",
        about: "MiniCPM-o 5.5's maker, with an API key. It serves a live model only.",
        protocol: Protocol::Chat,
        address: "https://api.modelbest.ai",
        env_key: "MODELBEST_API_KEY",
        key_page: "https://platform.modelbest.ai",
        ..NONE
    },
    Provider {
        id: "opencode-go",
        list: "opencode-go",
        plan: true,
        name: "OpenCode Go",
        about: "A subscription to open models, offered for coding agents.",
        address: "https://opencode.ai/inference/go/openai/v1",
        env_key: "OPENCODE_API_KEY",
        key_page: "https://opencode.ai/auth",
        ..NONE
    },
    Provider {
        id: "opencode-zen",
        list: "opencode",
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
        list: "google-vertex",
        key_page: "https://docs.cloud.google.com/gemini/platform/models/start/express-mode",
        icon: "gemini.png",
        ..NONE
    },
    Provider {
        id: "databricks",
        list: "databricks",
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
        self.address.is_empty() && self.program().is_none()
    }

    /// The user's own signed-in program that runs the conversation; no key and no address of ours.
    pub fn program(&self) -> Option<Program> {
        match self.protocol {
            Protocol::Codex => Some(Program::Codex),
            Protocol::ClaudeCode => Some(Program::Claude),
            Protocol::Antigravity => Some(Program::Antigravity),
            _ => None,
        }
    }

    /// What is known of one of its models.
    pub fn known(&self, id: &str) -> Option<&'static Model> {
        models(self.list).iter().find(|m| m.id == id)
    }

    /// Whether its requests are counted at the prices of `models.tsv`.
    pub fn priced(&self) -> bool {
        !self.list.is_empty() && !self.reports_cost && !self.plan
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
        (Some(area), Some(path), Some(fill)) => {
            serde_json::json!([area, path, fill, icon.contains("evenodd")])
        }
        _ if icon.ends_with(".png") => icon.into(),
        _ => serde_json::Value::Null,
    }
}

const LIST: &str = include_str!("providers/models.tsv");

/// What `models.tsv` says of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub sees: bool,
    pub calls: bool,
    pub retired: bool,
    /// The thinking levels it takes, in order; empty when it takes none.
    pub levels: &'static [Thinking],
    /// Nano-USD per token: in, cached, out.
    pub price: Option<[u64; 3]>,
    /// The protocol and address this one is served at, where they are not the provider's.
    pub at: Option<(Protocol, &'static str)>,
}

fn model(line: &'static str) -> Option<Model> {
    use Thinking::{High, Low, Medium};
    let f: Vec<_> = line.split('\t').collect();
    let [id, can, levels, input, cached, output, at] = f[..] else {
        return None;
    };
    let price = |text: &str| text.parse().ok();
    Some(Model {
        id,
        sees: can.contains('v'),
        calls: can.contains('t'),
        retired: can.contains('d'),
        levels: match levels {
            "lmh" => &Thinking::ALL,
            "lh" => &[Low, High],
            "lm" => &[Low, Medium],
            "mh" => &[Medium, High],
            "l" => &[Low],
            "m" => &[Medium],
            "h" => &[High],
            _ => &[],
        },
        price: price(input)
            .zip(price(cached))
            .zip(price(output))
            .map(|((input, cached), output)| [input, cached, output]),
        at: at.split_once(' ').and_then(|(protocol, address)| {
            let protocol = match protocol {
                "anthropic" => Protocol::Anthropic,
                "responses" => Protocol::Responses,
                "gemini" => Protocol::Gemini,
                "chat" => Protocol::Chat,
                _ => return None,
            };
            Some((protocol, address))
        }),
    })
}

/// The models of a provider by its name in `models.tsv`, newest first.
pub fn models(list: &str) -> &'static [Model] {
    static MODELS: LazyLock<Vec<(&str, Vec<Model>)>> = LazyLock::new(|| {
        let mut all: Vec<(&str, Vec<Model>)> = vec![];
        for line in LIST.lines() {
            if let Some(provider) = line.strip_prefix('@') {
                all.push((provider.split('\t').next().unwrap_or_default(), vec![]));
            } else if let (Some((_, models)), Some(model)) = (all.last_mut(), model(line)) {
                models.push(model);
            }
        }
        all
    });
    MODELS
        .iter()
        .find(|(id, _)| *id == list)
        .map_or(&[], |(_, models)| models)
}

/// The thinking levels a model takes, in order; empty when it takes none or is not known, because a
/// setting it does not have can be refused.
pub fn thinking(engine: &str, model: &str) -> &'static [Thinking] {
    match find(engine) {
        Some(p) if p.program().is_some() => &Thinking::ALL,
        Some(p) if !p.custom() => p.known(model).map_or(&[], |m| m.levels),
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
