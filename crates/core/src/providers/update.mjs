// Makes models.tsv from https://models.dev: node crates/core/src/providers/update.mjs
// Run it before a release and read the diff: an address in this file is where people's keys and pictures go.
import { existsSync, readFileSync, writeFileSync } from "node:fs"
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net"

// Node gives up on a connection after a quarter of a second, too soon for a slow one.
setDefaultAutoSelectFamilyAttemptTimeout(5000)

const file = new URL("models.tsv", import.meta.url)

// Providers with a row of their own in providers.rs: only their models are taken.
const own = ["openai", "anthropic", "google", "google-vertex", "openrouter", "vercel", "deepseek", "opencode-go", "opencode", "databricks"]

// Every OpenAI-compatible service of the list is taken by itself. What it lacks for some is added here:
// `address` where it names none, `page` where a key is made, `plan` where people pay by subscription.
const extra = {
    alibaba: { name: "Alibaba (Qwen)" },
    baseten: { page: "https://app.baseten.co/settings/api_keys" },
    cerebras: { address: "https://api.cerebras.ai/v1", page: "https://cloud.cerebras.ai/" },
    deepinfra: { address: "https://api.deepinfra.com/v1/openai", page: "https://deepinfra.com/dash/api_keys" },
    "fireworks-ai": { page: "https://app.fireworks.ai/settings/users/api-keys" },
    groq: { address: "https://api.groq.com/openai/v1", page: "https://console.groq.com/keys" },
    huggingface: { page: "https://huggingface.co/settings/tokens" },
    mistral: { address: "https://api.mistral.ai/v1", page: "https://console.mistral.ai/api-keys" },
    moonshotai: { name: "Moonshot AI (Kimi)", page: "https://platform.kimi.ai/console/api-keys" },
    nebius: { page: "https://tokenfactory.nebius.com/" },
    "novita-ai": { page: "https://novita.ai/settings/key-management" },
    nvidia: { name: "NVIDIA", page: "https://build.nvidia.com/settings/api-keys" },
    "ollama-cloud": { page: "https://ollama.com/settings/keys", plan: true },
    poe: { page: "https://poe.com/api/keys", plan: true },
    sambanova: { page: "https://cloud.sambanova.ai/apis" },
    siliconflow: { page: "https://cloud.siliconflow.com/account/ak" },
    togetherai: { address: "https://api.together.ai/v1", page: "https://api.together.ai/settings/api-keys" },
    venice: { address: "https://api.venice.ai/api/v1", page: "https://venice.ai/settings/api" },
    wandb: { page: "https://wandb.ai/authorize" },
    xai: { name: "xAI (Grok)", address: "https://api.x.ai/v1", page: "https://console.x.ai/" },
    zai: { name: "Z.AI (GLM)", page: "https://z.ai/manage-apikey/apikey-list" },
}

// Copilot wants its own sign-in; the others did not answer as an API at their address on 2026-12-30.
const skipped = ["github-copilot", "ainetcafe", "bailing", "bothub", "cedarllm", "concentrate", "daoxe", "infersia",
    "model-oracle-ai", "neosmith", "nova", "perplexity-agent", "qiniu-ai", "refuseless", "runinfra"]

const usable = m => m.tool_call && m.modalities?.input?.includes("image") && m.modalities.output?.includes("text") && m.status !== "deprecated"
const fixed = address => /^https:\/\/[a-z0-9.-]+(\/[a-z0-9./_-]*)?$/i.test(address ?? "")

function taken([id, p]) {
    if (own.includes(id) || skipped.includes(id)) return false
    // Coding plans are sold for coding tools only.
    if (/-plan(-|$)/.test(id)) return false
    return fixed(extra[id]?.address ?? p.api) && Object.values(p.models).some(usable)
        && (extra[id] || (p.env.length === 1 && /openai-compatible$|ai-sdk\/openai$/.test(p.npm)))
}

// A logo as one path in one color, as Mark.qml draws it; empty when it is more than that.
async function logo(id) {
    const svg = await (await fetch(`https://models.dev/logos/${id}.svg`)).text()
    const area = svg.match(/ viewBox="([^"]+)"/)?.[1].trim().split(/[\s,]+/).join(" ")
    const tags = [...svg.replace(/<title>.*?<\/title>/gs, "").matchAll(/<([a-zA-Z]+)([^>]*)>/g)]
    const paths = tags.filter(t => t[1] === "path").map(t => t[2]).filter(a => !/ fill="none"/.test(a))
    if (!area || svg === noLogo || paths.length === 0 || tags.some(t => !["svg", "path"].includes(t[1]))) return ""
    if (/ (transform|stroke|style|opacity|fill-opacity|class)=/.test(svg)) return ""
    if (new Set(paths.map(a => a.match(/ fill="([^"]+)"/)?.[1])).size > 1) return ""
    const number = "[-+]?(?:\\d+\\.?\\d*|\\.\\d+)(?:e[-+]?\\d+)?"
    // Joined, a path that starts with a relative move would start where the one before it ended.
    const start = new RegExp(`^m\\s*(${number}[\\s,]*${number})[\\s,]*(?=[-+.\\d])`)
    const d = paths.map(a => a.match(/ d="([^"]+)"/)?.[1].trim().replace(/\s+/g, " ").replace(start, "M$1l").replace(/^m/, "M") ?? "").join("")
    const rule = svg.includes("evenodd") ? ' fill-rule="evenodd"' : ""
    return d.length > 4000 || !/^[MmLlHhVvCcSsQqTtAaZz0-9eE+., -]+$/.test(d) ? "" : `<svg viewBox="${area}"><path fill="#cdd2dc"${rule} d="${d}"/></svg>`
}

// Nano-USD per token: in, cached, out. Where the list is below what may be charged, the dearer price is
// kept, so that the daily limit never counts too little.
function price(provider, id, cost) {
    if (!cost || cost.input === undefined) return ["", "", ""]
    // Tiers for prompts a task can reach.
    const all = [cost, ...(cost.tiers ?? []).filter(t => t.tier?.type === "context" && t.tier.size <= 200_000)]
    const top = key => Math.max(...all.map(c => c[key] ?? (key === "cache_read" ? c.input : 0)))
    let [input, cached, output] = [top("input"), top("cache_read"), top("output")]
    // From 2027-01-12 Gemini 4 charges 1.25 times the input rate for what it caches, and does not say how much that was.
    if (provider.startsWith("google") && /^gemini-(4|helium)/.test(id) && !cost.cache_write) input *= 1.25
    // The list has DeepSeek's off-peak rates; at peak times they double.
    if (provider === "deepseek") [input, cached, output] = [input * 2, cached * 2, output * 2]
    return [input, cached, output].map(usd => Math.ceil(+(usd * 1000).toFixed(6)))
}

// Some services have models only in the maker's own protocol, or at another address of theirs.
const protocols = { "@ai-sdk/anthropic": "anthropic", "@ai-sdk/openai": "responses", "@ai-sdk/google": "gemini", "@ai-sdk/openai-compatible": "chat" }
function wire(provider, address, model) {
    if (own.includes(provider) && !provider.startsWith("opencode")) return ""
    const at = (model.provider?.api ?? address).replace(/\/$/, "")
    const kind = model.provider?.shape === "completions" ? "chat" : protocols[model.provider?.npm] ?? "chat"
    const site = url => new URL(url).hostname.split(".").slice(-2).join(".")
    if (!fixed(at) || site(at) !== site(address) || (kind === "chat" && at === address)) return ""
    return `${kind} ${at}`
}

function models(provider, address, all) {
    return Object.entries(all)
        // The characters keyed.rs takes in a model id.
        .filter(([id]) => /^[\w.:/~@+-]+$/.test(id))
        // Of Google Cloud's models, only Gemini is at the address for API keys.
        .filter(([id]) => provider !== "google-vertex" || id.startsWith("gemini-"))
        .sort(([a, x], [b, y]) => (y.release_date ?? "").localeCompare(x.release_date ?? "") || (a < b ? -1 : 1))
        .map(([id, m]) => {
            const can = (m.modalities?.output?.includes("text") && m.modalities.input.includes("image") ? "v" : "")
                + (m.tool_call ? "t" : "") + (m.status === "deprecated" ? "d" : "")
            const effort = m.reasoning_options?.find(o => o.type === "effort")?.values ?? []
            const levels = ["low", "medium", "high"].filter(l => effort.includes(l)).map(l => l[0]).join("")
            return [id, can, levels, ...price(provider, id, m.cost), wire(provider, address, m)].join("\t")
        })
}

const from = process.argv[2]
const list = from ? JSON.parse(readFileSync(from)) : await (await fetch("https://models.dev/api.json")).json()
const noLogo = await (await fetch("https://models.dev/logos/no-such-provider.svg")).text()
const lines = [
    "# From https://models.dev, made by update.mjs. MIT License, Copyright (c) 2025 models.dev.",
    "# @provider, name, address, key variable, key page, plan, logo; or @provider alone when providers.rs has its row.",
    "# model, v sees pictures t uses tools d deprecated, thinking levels, nano-USD per token in, cached, out, other protocol and address.",
]
for (const id of own) lines.push(`@${id}`, ...models(id, list[id].api ?? "https://none.invalid", list[id].models))
const name = ([id, p]) => extra[id]?.name ?? p.name
const services = Object.entries(list).filter(taken).sort((a, b) => name(a).toLowerCase() < name(b).toLowerCase() ? -1 : 1)
for (const id in extra) if (!services.some(s => s[0] === id)) throw new Error(`${id} is gone from the list`)
// One at a time, over one connection.
const logos = []
for (const [id] of services) logos.push(await logo(id))
services.forEach(([id, p], i) => {
    const { address = p.api, page = p.doc, plan } = extra[id] ?? {}
    const root = address.replace(/\/$/, "")
    lines.push(["@" + id, name([id, p]), root, p.env[0], page, plan ? "plan" : "", logos[i]].join("\t"), ...models(id, root, p.models))
})
for (const line of lines) if (/[\r\n]/.test(line)) throw new Error(`line break: ${line}`)

const addresses = text => {
    let provider = ""
    return new Map(text.split("\n").flatMap(l => {
        const f = l.split("\t")
        if (l.startsWith("@")) provider = f[0]
        return l.startsWith("@") ? f[2] ? [[provider, f[2]]] : [] : f[6] ? [[`${provider} ${f[0]}`, f[6]]] : []
    }))
}
const before = existsSync(file) ? addresses(readFileSync(file, "utf8")) : new Map()
const text = lines.join("\n") + "\n"
for (const [id, now] of addresses(text)) if (before.has(id) && before.get(id) !== now) console.log(`CHECK, new address: ${id}: ${before.get(id)} -> ${now}`)
writeFileSync(file, text)
console.log(`${lines.filter(l => l.startsWith("@")).length} providers, ${lines.length} lines`)
