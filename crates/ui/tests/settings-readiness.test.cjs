// Run with node --test crates/ui/tests/settings-readiness.test.cjs.
// Exercise the actual QML bindings with synthetic inputs, without a display or a provider.
const { readFileSync } = require("node:fs")
const { join } = require("node:path")
const assert = require("node:assert/strict")
const { test } = require("node:test")

// A Windows checkout has CRLF line ends.
const source = name => readFileSync(join(__dirname, "..", name + ".qml"), "utf8").replaceAll("\r\n", "\n")
const settings = source("SettingsPage")
const tr = text => ({ toString: () => text, arg: value => text.replace("%1", value) })

function evaluate(source, declaration, context) {
    const body = source.split("    " + declaration + " {\n")[1]?.split("\n    }")[0]
    assert.ok(body, declaration)
    return Function(...Object.keys(context), body)(...Object.values(context))
}

function setup(engine, modelState, overrides = {}) {
    const usesKey = engine !== "codex"
    // As the page derives them from the core's table: only the user's own server has no default model.
    const custom = engine.startsWith("compatible")
    const context = {
        config: {
            engine,
            base_url: "http://localhost:8080/v1",
            model: "manual",
            daily_spend_cap_cents: 100,
        },
        usesKey,
        custom,
        needsKey: usesKey && !custom,
        needsModel: usesKey && (custom || engine === "openrouter"),
        capped: usesKey,
        chosen: engine !== "",
        wrongModel: undefined,
        modelState,
        keyringKeySaved: true,
        keyStateKind: "saved",
        envKey: "OPENAI_API_KEY",
        environmentKeyInBar: false,
        providerTitle: engine,
        qsTr: tr,
        ...overrides,
    }
    return [
        evaluate(settings, "readonly property bool setupComplete:", context),
        String(evaluate(settings, "readonly property string nextStep:", context)),
    ]
}

test("Codex requires a successful nonempty model list before showing ready", () => {
    for (const modelState of ["blocked", "idle", "loading", "error", "empty"])
        assert.equal(setup("codex", modelState)[0], false, modelState)
    assert.match(setup("codex", "error")[1], /could not list models/i)
    assert.match(setup("codex", "empty")[1], /no model that reads images/i)
    assert.match(setup("codex", "loading")[1], /checking/i)
    assert.equal(setup("codex", "ready")[0], true)
})

test("failed optional discovery does not block a manually configured endpoint", () => {
    for (const modelState of ["loading", "error", "empty"])
        assert.equal(setup("compatible", modelState, { keyringKeySaved: false })[0], true)
})

test("a workspace of the user's own at a listed provider needs its address and then a key", () => {
    const at = { custom: true, needsKey: true, needsModel: false, keyringKeySaved: false, keyStateKind: "missing" }
    const config = { engine: "databricks", base_url: "", model: "", daily_spend_cap_cents: 100 }
    assert.match(setup("databricks", "idle", { ...at, config })[1], /address of your workspace/i)
    const [ready, next] = setup("databricks", "idle", { ...at, config: { ...config, base_url: "https://a.example" } })
    assert.equal(ready, false)
    assert.match(next, /paste your key/i)
})

test("a listed provider without a default model needs a key and then a model", () => {
    const unset = { engine: "openrouter", base_url: "", model: "", daily_spend_cap_cents: 100 }
    assert.match(setup("openrouter", "ready", { config: unset, keyringKeySaved: false, keyStateKind: "missing" })[1], /paste your key/i)
    const [ready, next] = setup("openrouter", "ready", { config: unset })
    assert.equal(ready, false)
    assert.match(next, /choose a model/i)
    assert.equal(setup("openrouter", "ready", { config: { ...unset, model: "a/b" } })[0], true)
})

test("without a chosen provider nothing is ready and the next step is to choose one", () => {
    const [ready, next] = setup("", "blocked")
    assert.equal(ready, false)
    assert.match(next, /^Choose a provider/)
})

test("the spend cap holds back a paid provider and not a server on this computer", () => {
    const zero = { engine: "compatible", base_url: "http://localhost:8080/v1", model: "m", daily_spend_cap_cents: 0 }
    assert.equal(setup("compatible", "ready", { config: zero, capped: true })[0], false)
    assert.equal(setup("compatible", "ready", { config: zero, capped: false })[0], true)
})

test("Settings detecting an environment key is not confirmation for the daemon", () => {
    const [ready, next] = setup("openai", "ready", {
        keyringKeySaved: false,
        keyStateKind: "missing",
        environmentKeyInBar: true,
    })
    assert.equal(ready, false)
    assert.match(next, /background process/i)
})

test("changing the Codex executable invalidates the cached list", () => {
    const config = { engine: "codex", base_url: "", codex_path: "/first/codex" }
    const context = { config, usesKey: false, keyStateKind: "idle" }
    const key = () => evaluate(settings, "function currentModelKey()", context)
    const before = key()
    config.codex_path = "/second/codex"
    assert.notEqual(key(), before)
})

test("replacing a saved key discards the previous account's model list", () => {
    const handler = settings.match(/onKeyState: (function\(request, provider, saved, why\) \{[\s\S]*?\n        \})/)[1]
    function settle(keyOp, request = "current", why = "") {
        const page = {
            activeKeyRequest: "current", config: { engine: "openai" }, keyOp, keyStateKind: "saved",
            listedFor: "old-account", visible: true, keySettled() {},
            activeModelRequest: "old-request", invalidateModels() { this.activeModelRequest = "" },
            syncModels() { this.atSync = [this.listedFor, this.activeModelRequest] },
        }
        const livePage = { keyFor: () => null }
        Function("page", "livePage", "return (" + handler + ")")(page, livePage)(request, "openai", true, why)
        return page.atSync
    }
    assert.deepEqual(settle("save"), ["", ""])
    assert.deepEqual(settle("remove"), ["", ""])
    assert.deepEqual(settle("check"), ["old-account", "old-request"])
    assert.equal(settle("save", "stale"), undefined)
    assert.deepEqual(settle("save", "current", "service unavailable"), ["old-account", "old-request"])
})

test("GNOME bridge status waits for an explicit check and clears old evidence", () => {
    const controls = source("ControlsSettings")
    let requests = 0
    const context = {
        root: { gnomeWayland: true, bridgeChecking: false, bridgeReport: "old" },
        desktopCheck: { checkGnomeBridge() { ++requests } },
    }
    assert.doesNotMatch(controls, /Component\.onCompleted:[^\n]*checkBridge/)
    assert.match(controls, /root\.extensionProblem = ""\n\s*root\.checkBridge\(\)/)
    evaluate(controls, "function checkBridge()", context)
    assert.equal(context.root.bridgeChecking, true)
    assert.equal(context.root.bridgeReport, "")
    evaluate(controls, "function checkBridge()", context)
    assert.equal(requests, 1)
    assert.match(controls, /root\.bridgeReport = report\n\s*root\.bridgeChecking = false/)
})

test("the GNOME check is outside the X11 tab order and does not run there", () => {
    const controls = source("ControlsSettings")
    const context = {
        root: { gnomeWayland: false, bridgeChecking: false, bridgeReport: "" },
        desktopCheck: { checkGnomeBridge() { assert.fail("not GNOME Wayland") } },
    }
    assert.match(controls, /visible: root\.gnomeWayland\n\s*title: qsTr\("See your windows"\)/)
    evaluate(controls, "function checkBridge()", context)
    assert.equal(context.root.bridgeChecking, false)
})

test("Astra is offered only for an AI model that hears", () => {
    const hears = (engine, model, planAudio) => evaluate(settings, "function hears(engine, model)",
        { engine, model, planAudio })
    assert.equal(hears("openai", "gpt-6.3-astra", []), true)
    assert.equal(hears("openai", "gpt-6.2-sol", []), false)
    assert.equal(hears("openai", "", []), false)
    assert.equal(hears("codex", "gpt-6.3-astra", []), false)
    assert.equal(hears("codex", "gpt-6.3-astra", ["gpt-6.3-astra"]), true)
    assert.equal(hears("compatible", "gpt-6.3-astra", ["gpt-6.3-astra"]), false)
})

test("how Highdive hears is one choice that leaves the task model alone", () => {
    const voice = source("VoiceSettings")
    const select = (from, model) => {
        let changes
        evaluate(voice, "function selectModel(model)", {
            model, cfg: { voice_model: from }, controller: { apply: value => { changes = value } },
        })
        return changes
    }
    // One key holds the choice, so picking one engine drops the other, in both directions.
    for (const [from, to] of [["tiny", "astra"], ["astra", "tiny"], ["astra", "deepgram-flux"], ["whisper", ""]])
        assert.deepEqual(select(from, to), { voice_model: to })
    // The local model's rows follow that same key, and a change restarts the listener.
    assert.match(voice, /readonly property bool local: cfg\.voice_model === "whisper" \|\| cfg\.voice_model === "gguf"/)
    assert.match(source("Bar"), /JSON\.stringify\(\[c\.voice_model,.*c\.gguf_model/)
})

test("a local model is saved only after it was tried, and a cancel saves nothing", () => {
    const voice = source("VoiceSettings")
    const choice = { kind: "gguf", model: "/m/parakeet.gguf", download: ["voice", "download", "engine"] }
    const run = (why, { trying = true, id, pending = choice } = {}) => {
        const root = { pending, trying, slow: false, tryProblem: "", used: false, tried: false,
            tryCommand: ["voice", "try", "gguf", "/m/parakeet.gguf"] }
        const context = { ...root, id: id ?? JSON.stringify(trying ? root.tryCommand : choice.download), why }
        // The function assigns to the page's properties, so give it an object to assign to.
        const body = voice.split("    function picked(id, why) {\n")[1].split("\n    }")[0]
        Function("page", "id", "why", "with (page) {" + body + "}")(Object.assign(context, {
            usePending: () => { context.used = true }, tryPending: () => { context.tried = true },
        }), context.id, why)
        return context
    }
    assert.equal(run("").used, true)
    assert.equal(run("This model is slow on this computer: a short sentence took 5 s").slow, true)
    const failed = run("transcribe.cpp: gguf load error")
    assert.deepEqual([failed.used, failed.slow, failed.tryProblem], [false, false, "Transcribe.cpp: gguf load error"])
    // The download is followed by the try; a failed one is not.
    assert.equal(run("", { trying: false }).tried, true)
    assert.equal(run("the disk is full", { trying: false }).tried, false)
    // Cancelled: forgotten before the child ends, which then reports nothing wrong.
    assert.equal(run("", { pending: null }).used, false)
    // Another download ending meanwhile is not this choice's try.
    assert.equal(run("", { id: JSON.stringify(["voice", "download", "tts", "en"]) }).used, false)
})

test("speech key results never settle an agent request or refresh its model list", () => {
    const handler = settings.match(/onKeyState: (function\(request, provider, saved, why\) \{[\s\S]*?\n        \})/)[1]
    const page = { activeKeyRequest: "key-1", config: { engine: "openai" }, keyOp: "save" }
    const voice = { activeKeyRequest: "key-2", keyOp: "check", keyStateKind: "checking" }
    const livePage = { keyFor: () => null }
    const settle = Function("page", "voicePage", "livePage", "return (" + handler + ")")(page, voice, livePage)
    settle("key-1", "deepgram", true, "")
    assert.equal(voice.keyStateKind, "checking")
    settle("key-2", "deepgram", true, "")
    assert.equal(voice.keyStateKind, "saved")
    assert.equal(voice.activeKeyRequest, "")
    assert.equal(page.activeKeyRequest, "key-1")
})

test("the language page says why English is used instead and what a language lacks", () => {
    const voice = source("VoiceSettings")
    const qs = text => Object.assign(new String(text), { arg: value => qs(text.replace(/%\d/, value)) })
    const languages = [{ code: "ko", name: "Korean" }, { code: "en", name: "English" }]
    const notes = (info, language, languageRow, os = "linux") => {
        const context = { Qt: { platform: { os } }, cfg: { voice_language: language, voice_model: "tiny" }, qsTr: qs, languageInfo: { languages, ...info },
            languageRow }
        context.languageName = code => languages.find(l => l.code === code)?.name ?? code
        return evaluate(voice, "function languageNotes()", context).map(String)
    }
    assert.deepEqual(notes({ language: "en", unserved: "eo" }, ""), ["Highdive does not know your system language (eo), so English is used."])
    // Used as it is, the page already shows it beside "Language".
    assert.deepEqual(notes({ language: "en", unserved: null }, ""), [])
    // A chosen language needs no explanation of where it came from.
    assert.deepEqual(notes({ language: "en", unserved: null }, "en"), [])
    // What a language lacks is said plainly.
    const korean = { name: "Korean", reflexes: false, voice: { published: false } }
    const text = notes({ language: "ko" }, "ko", korean).join("\n")
    assert.match(text, /There is no voice for Korean yet/)
    assert.match(text, /say stop, cancel, yes and no in English/)
    // Windows has voices of its own, whatever Highdive publishes.
    assert.doesNotMatch(notes({ language: "ko" }, "ko", korean, "windows").join("\n"), /no voice/)
})

test("a reply's lines run by their first strong character, and words of the other direction stay together", () => {
    const code = source("Bidi")
    const run = (declaration, context) => (...values) => {
        const name = declaration.match(/\((\w+)\)/)[1]
        return evaluate(code, declaration, { ...context, [name]: values[0] })
    }
    const direction = run("function direction(text)", {})
    const paragraphs = run("function paragraphs(all)", { direction })
    const lines = text => paragraphs(text).map(l => [l.rtl, l.words.join("|").replace(/\u200e/g, ">").replace(/\u200f/g, "<")])

    assert.equal(direction("12 📝 €. "), "")
    // English with one Arabic word stays left to right.
    assert.deepEqual(lines("€. The مرحبا total"), [[false, "€.|The|>مرحبا|total"]])
    // Arabic with English in it runs right to left; the English words keep their order, digits after them too.
    assert.deepEqual(lines("تم حفظ Annual Report 2026 الآن."), [[true, "تم|حفظ|<Annual Report 2026|الآن."]])
    // Digits or emoji first say nothing about the direction.
    assert.deepEqual(lines("📝 12 ملفات")[0][0], true)
    assert.deepEqual(lines("12 apps, שלום")[0][0], false)
    // Digits between two words of the other direction go with them.
    assert.deepEqual(lines("Say مرحبا 5 أيام now"), [[false, "Say|>مرحبا 5 أيام|now"]])
    // Each line by itself, and every word counted once, a line break as one.
    assert.deepEqual(paragraphs("one two\n\nשלום").map(p => [p.rtl, p.from]), [[false, 0], [false, 3], [true, 4]])
})

test("a secret field is accepted by Enter only, never by losing focus", () => {
    const field = source("Field")
    assert.match(field, /onAccepted: if \(field\.secret\) field\.accepted\(\)/)
    assert.match(field, /onEditingFinished: if \(!field\.secret\) field\.accepted\(\)/)
})

const qs = text => Object.assign(new String(text), { arg: value => qs(String(text).replace(/%\d/, value)) })

test("the home page's Model row says what to do first, or what is set", () => {
    const text = over => String(evaluate(settings, "readonly property string modelText:", {
        chosen: true, setupComplete: true, config: { model: "", base_url: "" }, working: false, custom: false,
        usesKey: true, needsKey: true, keyringKeySaved: true, environmentKeyInBar: false, needsModel: false, capped: true, qsTr: qs, ...over,
    }))
    assert.equal(text({ chosen: false }), "Choose a provider first")
    assert.equal(text({}), "Recommended")
    assert.equal(text({ config: { model: "m-1", base_url: "" } }), "m-1")
    assert.equal(text({ setupComplete: false, keyringKeySaved: false }), "Needs a key")
})

test("the model page and the provider list go back the way they were opened", () => {
    const above = (of, from) => evaluate(settings, "function above(of)", { of, aiFrom: "", modelFrom: "", providersFrom: "", liveFrom: "", ...from })
    assert.equal(above("model", {}), "")
    assert.equal(above("model", { modelFrom: "ai" }), "ai")
    assert.equal(above("model", { modelFrom: "voice" }), "voice")
    assert.equal(above("providers", { providersFrom: "model" }), "model")
    assert.equal(above("providers", { providersFrom: "ai" }), "ai")
    // The provider page opened from the model page that has no key goes back to it.
    assert.equal(above("ai", { aiFrom: "model" }), "model")
    assert.equal(above("speech", {}), "voice")
    assert.equal(above("keyboard", {}), "")
})

test("a live model saved for typed tasks is not ready and says where it belongs", () => {
    const [ready, next] = setup("compatible", "ready", { wrongModel: { id: "manual" } })
    assert.equal(ready, false)
    assert.match(next, /manual is for live conversation/)
})

test("a key pasted for a live model is saved first and then turns it on, only if it was saved", () => {
    const live = source("LiveSettings")
    for (const [savingFirst, activeKeyRequest, keyStateKind, turned] of [
        [true, "", "saved", 1], [true, "", "unavailable", 0], [true, "key-2", "saved", 0], [false, "", "saved", 0],
    ]) {
        let turns = 0
        evaluate(live, "function keyAnswered()", { choice: { provider: "gemini" }, savingFirst,
            keyOf: () => ({ activeKeyRequest, keyStateKind }), turnOn: () => ++turns })
        assert.equal(turns, turned, `${savingFirst} ${activeKeyRequest} ${keyStateKind}`)
    }
})

test("the screen switch starts on, unless the user switched it off or a model that can see is on without it", () => {
    const expression = source("LiveSettings").match(/property bool screenDefault: ([\s\S]*?)\n    \/\/ /)[1]
    const shown = (live_screen, current, screenRefused = false) =>
        Function("cfg", "current", "screenRefused", "return " + expression)({ live_screen }, current, screenRefused)
    assert.equal(shown(false, undefined), true)
    assert.equal(shown(false, { screen: false }), true)
    assert.equal(shown(false, { screen: true }), false)
    assert.equal(shown(true, { screen: true }), true)
    assert.equal(shown(false, undefined, true), false)
})

test("the home page says what Highdive does with sound", () => {
    const voice = source("VoiceSettings")
    const does = (model, spoken, canSpeak = true, live = "") => String(evaluate(voice, "readonly property string does:",
        { cfg: { voice_model: model, spoken_replies: spoken, live_model: live }, canSpeak, qsTr: qs }))
    assert.equal(does("tiny", true), "It listens, and reads its replies aloud")
    assert.equal(does("tiny", false), "It listens")
    assert.equal(does("", true), "It reads its replies aloud")
    assert.equal(does("", true, false), "Off")
    assert.equal(does("", false, false, "gemini-live-1"), "Live conversation is on")
})

test("Permissions says what is off, never that all is well while something is missing", () => {
    const controls = source("ControlsSettings")
    const summary = (over) => {
        const context = { gnomeWayland: true, bridgeChecking: false, bridgeReport: "INFO  on", ready: true,
            extensionStep: "", controlsListed: "on", controlsAsked: true, qsTr: text => text, ...over }
        return String(evaluate(controls, "readonly property string summary:", context))
    }
    assert.equal(summary({}), "Ready")
    assert.equal(summary({ bridgeReport: "", bridgeChecking: true }), "Checking…")
    assert.equal(summary({ ready: false, extensionStep: "Turn on" }), "Extension is off")
    assert.equal(summary({ ready: false, extensionStep: "Log out…" }), "Log out needed")
    assert.equal(summary({ ready: false, bridgeReport: "FAIL  Screen and input access is not allowed (missing)." }), "Screen access is off")
    assert.equal(summary({ controlsListed: "off" }), "Buttons and text are off")
    assert.equal(summary({ gnomeWayland: false, controlsListed: "", controlsAsked: false }), "Checking…")
    assert.equal(summary({ gnomeWayland: false, controlsListed: "" }), "Could not check")
})

test("Hold to talk is one component on the voice page and on Keyboard shortcuts", () => {
    for (const name of ["VoiceSettings", "ControlsSettings"]) assert.match(source(name), /HoldToTalk \{/, name)
    assert.match(source("HoldToTalk"), /talk_hotkey/)
})
