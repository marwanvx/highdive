// Run with node --test crates/ui/tests/settings-readiness.test.cjs.
// Exercise the actual QML bindings with synthetic inputs, without a display or a provider.
const { readFileSync } = require("node:fs")
const { join } = require("node:path")
const assert = require("node:assert/strict")
const { test } = require("node:test")

const source = name => readFileSync(join(__dirname, "..", name + ".qml"), "utf8")
const settings = source("SettingsPage")
const provider = source("ProviderSettings")
const tr = text => ({ toString: () => text, arg: value => text.replace("%1", value) })

function evaluate(source, declaration, context) {
    const body = source.split("    " + declaration + " {\n")[1]?.split("\n    }")[0]
    assert.ok(body, declaration)
    return Function(...Object.keys(context), body)(...Object.values(context))
}

function setup(engine, modelState, overrides = {}) {
    const usesKey = engine !== "codex"
    const context = {
        config: {
            engine,
            base_url: "http://localhost:8080/v1",
            model: "manual",
            daily_spend_cap_usd: 100,
        },
        usesKey,
        modelState,
        sharing: true,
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
    assert.match(setup("codex", "empty")[1], /image-capable model/i)
    assert.match(setup("codex", "loading")[1], /checking/i)
    assert.equal(setup("codex", "ready")[0], true)
})

test("failed optional discovery does not block a manually configured endpoint", () => {
    for (const modelState of ["loading", "error", "empty"])
        assert.equal(setup("compatible", modelState, { keyringKeySaved: false })[0], true)
    assert.equal(setup("compatible", "error", { sharing: false })[0], false)
})

test("Settings detecting an environment key is not confirmation for the daemon", () => {
    const [ready, next] = setup("openai", "ready", {
        keyringKeySaved: false,
        keyStateKind: "missing",
        environmentKeyInBar: true,
    })
    assert.equal(ready, false)
    assert.match(next, /background process/i)
    const tone = evaluate(provider, "readonly property string authChipTone:", {
        usesKey: true,
        controller: { keyStateKind: "missing", environmentKeyInBar: true, keyringKeySaved: false },
        cfg: { engine: "openai" },
    })
    assert.notEqual(tone, "success")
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
        Function("page", "return (" + handler + ")")(page)(request, "openai", true, why)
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
    assert.match(controls, /onClicked: root\.checkBridge\(\)/)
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
    assert.match(controls, /visible: root\.gnomeWayland\n\s*title: qsTr\("GNOME Wayland setup"\)/)
    evaluate(controls, "function checkBridge()", context)
    assert.equal(context.root.bridgeChecking, false)
})

test("speech selection is independent of the agent and Flux selects push-to-talk atomically", () => {
    const voice = source("VoiceSettings")
    const select = model => {
        let changes
        evaluate(voice, "function selectModel(model)", {
            model, cfg: { voice_model: "previous" }, controller: { apply: value => { changes = value } },
        })
        return changes
    }
    assert.deepEqual(select("deepgram-flux"), { voice_model: "deepgram-flux", deepgram_consent: "false", voice_activation: "push-to-talk" })
    for (const id of ["", "tiny", "small", "medium", "whisper"])
        assert.deepEqual(select(id), { voice_model: id, deepgram_consent: "false" })
})

test("speech key results never settle an agent request or refresh its model list", () => {
    const handler = settings.match(/onKeyState: (function\(request, provider, saved, why\) \{[\s\S]*?\n        \})/)[1]
    const page = { activeKeyRequest: "key-1", config: { engine: "openai" }, keyOp: "save" }
    const voice = { activeKeyRequest: "key-2", keyOp: "check", keyStateKind: "checking" }
    const settle = Function("page", "voicePage", "return (" + handler + ")")(page, voice)
    settle("key-1", "deepgram", true, "")
    assert.equal(voice.keyStateKind, "checking")
    settle("key-2", "deepgram", true, "")
    assert.equal(voice.keyStateKind, "saved")
    assert.equal(voice.activeKeyRequest, "")
    assert.equal(page.activeKeyRequest, "key-1")
})

test("the language page says what each language has and the command for what is missing", () => {
    const voice = source("VoiceSettings")
    // qsTr strings with a chainable arg(), as Qt gives them.
    const qs = text => Object.assign(new String(text), { arg: value => qs(text.replace(/%\d/, value)) })
    const row = {
        code: "es", name: "Spanish", native: "Español", flux: false, reflexes: true,
        sizes: [{ size: "tiny", installed: true }, { size: "small", installed: false }],
        voice: { published: true, installed: false }, ocr: { id: "spa", pinned: true, installed: false },
    }
    const describe = (r, model = "tiny") =>
        evaluate(voice, "function describeLanguage(row, model)", { row: r, model, qsTr: qs }).map(String)
    const lines = describe(row)
    assert.match(lines[0], /Moonshine tiny installed/)
    assert.equal(lines[1], "Download with: highdive setup voice download small es")
    assert.match(lines.join("\n"), /highdive setup voice download tts es/)
    assert.match(lines.join("\n"), /highdive setup ocr download es/)
    assert.match(lines.join("\n"), /work in Spanish and in English/)
    // A language Moonshine does not publish says so, and so does a missing voice and missing reflexes.
    const korean = { ...row, code: "ko", name: "Korean", sizes: [], reflexes: false, voice: { published: false, installed: false }, ocr: { id: "kor", pinned: false, installed: false } }
    const text = describe(korean).join("\n")
    assert.match(text, /Moonshine publishes no model for Korean/)
    assert.match(text, /no local voice exists for Korean, so replies stay on screen/)
    assert.match(text, /English only for this language/)
    // Cloud speech is English only, whatever the language.
    assert.match(describe(korean, "deepgram-flux")[0], /English only/)
    assert.match(describe({ ...row, code: "en", flux: true }, "deepgram-flux")[0], /hears English\./)
})

test("automatic language says where it comes from and why English was used instead", () => {
    const voice = source("VoiceSettings")
    const qs = text => Object.assign(new String(text), { arg: value => qs(text.replace(/%\d/, value)) })
    const languages = [{ code: "ko", name: "Korean" }, { code: "en", name: "English", sizes: [], voice: {}, ocr: {}, flux: true }]
    const notes = (info, language) => {
        const context = { cfg: { voice_language: language, voice_model: "tiny" }, qsTr: qs, languageInfo: { languages, ...info } }
        context.languageName = code => languages.find(l => l.code === code)?.name ?? code
        context.describeLanguage = () => []
        return evaluate(voice, "function languageNotes()", context).map(String)
    }
    assert.deepEqual(notes({ language: "en", unserved: "ko" }, ""), ["Automatic: your system language (Korean) has no local speech model, so English is used."])
    assert.deepEqual(notes({ language: "en", unserved: null }, ""), ["Automatic: English, from your system language."])
    // A chosen language needs no explanation of where it came from.
    assert.deepEqual(notes({ language: "en", unserved: null }, "en"), [])
})
