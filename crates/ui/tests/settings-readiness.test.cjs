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
            daily_spend_cap_cents: 100,
        },
        usesKey,
        capped: usesKey,
        chosen: engine !== "",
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

test("without a chosen provider nothing is ready and the next step is to choose one", () => {
    const [ready, next] = setup("", "blocked")
    assert.equal(ready, false)
    assert.match(next, /^Choose a provider/)
})

test("the spend cap holds back a paid provider and not a server on this computer", () => {
    const zero = { engine: "compatible", base_url: "http://localhost:8080/v1", model: "m", daily_spend_cap_cents: 0 }
    assert.equal(setup("compatible", "ready", { config: zero, capped: true })[0], false)
    assert.equal(setup("compatible", "ready", { config: zero, capped: false })[0], true)
    const pattern = settings.match(/&& (\/\^https\?.*\/)\.test\(String\(config\.base_url\)/)[1]
    const local = Function("return " + pattern)()
    for (const url of ["http://localhost:11434/v1", "https://127.0.0.1", "http://[::1]:8/v1"])
        assert.ok(local.test(url), url)
    for (const url of ["https://api.example.com/v1", "http://localhost.evil.com", "http://localhost@evil.com"])
        assert.ok(!local.test(url), url)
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
    assert.deepEqual(select("deepgram-flux"), { voice_model: "deepgram-flux", voice_activation: "push-to-talk" })
    for (const id of ["", "tiny", "small", "medium", "whisper"])
        assert.deepEqual(select(id), { voice_model: id })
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

test("automatic language says where it comes from and why English was used instead", () => {
    const voice = source("VoiceSettings")
    const qs = text => Object.assign(new String(text), { arg: value => qs(text.replace(/%\d/, value)) })
    const languages = [{ code: "ko", name: "Korean" }, { code: "en", name: "English" }]
    const notes = (info, language, languageRow) => {
        const context = { cfg: { voice_language: language, voice_model: "tiny" }, qsTr: qs, languageInfo: { languages, ...info },
            languageRow, usedSize: undefined, sizeNames: { tiny: "Tiny" } }
        context.languageName = code => languages.find(l => l.code === code)?.name ?? code
        return evaluate(voice, "function languageNotes()", context).map(String)
    }
    assert.deepEqual(notes({ language: "en", unserved: "ko" }, ""), ["Automatic: your system language (Korean) has no local speech model, so English is used."])
    assert.deepEqual(notes({ language: "en", unserved: null }, ""), ["Automatic: English, from your system language."])
    // A chosen language needs no explanation of where it came from.
    assert.deepEqual(notes({ language: "en", unserved: null }, "en"), [])
    // What a language lacks is said plainly.
    const korean = { name: "Korean", sizes: [], reflexes: false, voice: { published: false }, ocr: { installed: false, pinned: false } }
    const text = notes({ language: "ko" }, "ko", korean).join("\n")
    assert.match(text, /Moonshine has no model for Korean\. Use Whisper/)
    assert.match(text, /No local voice exists for Korean/)
    assert.match(text, /English only for this language/)
})

test("a secret field is accepted by Enter only, never by losing focus", () => {
    const field = source("Field")
    assert.match(field, /onAccepted: if \(field\.secret\) field\.accepted\(\)/)
    assert.match(field, /onEditingFinished: if \(!field\.secret\) field\.accepted\(\)/)
})
