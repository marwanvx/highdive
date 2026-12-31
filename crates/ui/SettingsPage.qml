pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Settings is a separate window. Every choice is saved through the core, which keeps the comments
// in config.toml; API keys go to the system keyring and never into the file. This window is the
// controller. Its home page lists what there is and what is set now; each row opens one small page, in a QML file of
// its own.
Window {
    id: page
    title: "Highdive settings"
    width: Math.min(Screen.width - 80, Math.round(480 * textScale))
    // Windows: how far down the screen the window's own area starts, at least, so that its title bar clears the
    // Highdive bar. It gets no higher than what is left below that.
    property int clearOfBar: 0
    readonly property int tallest: Qt.platform.os === "windows" ? Screen.desktopAvailableHeight - Math.max(100, clearOfBar + 12) : Screen.height - 100
    height: Math.min(tallest, Math.round(640 * textScale))
    minimumWidth: 400
    // Windows keeps a window at least this high even when the screen is lower.
    minimumHeight: Qt.platform.os === "windows" ? Math.min(420, tallest) : 420
    color: "#07080b"
    visible: false
    // The desktop asked for less motion.
    property bool reduced: false
    property real textScale: 1

    // The page shown: "" is the home page.
    property string view: ""
    readonly property var titles: ({
        ai: qsTr("AI provider and key"), providers: qsTr("Choose a provider"), voice: qsTr("Voice and microphone"),
        languages: qsTr("Spoken language"), model: qsTr("Model"), speech: qsTr("Speech model"), replies: qsTr("Reply text"),
        keyboard: qsTr("Keyboard shortcuts"), pointer: qsTr("Highdive's pointer"), permissions: qsTr("Permissions"),
        instructions: qsTr("Custom instructions"), memory: qsTr("Memory")
    })
    // A live model's session is running: the bar says so.
    property bool talking: false

    // The pages with two ways in go back the way they came. A row to return to is kept by the page it opened.
    property string aiFrom: ""
    property string modelFrom: ""
    property string providersFrom: ""
    property var openers: ({})

    // The first-start guide: the step shown, or "" outside it. A step reuses the settings pages.
    property string guide: ""
    readonly property var guideTitles: ({
        ai: qsTr("Welcome to Highdive"), permissions: qsTr("Allow access")
    })
    // Only GNOME Wayland has something to allow. X11 and Windows have no such step.
    readonly property var guideSteps: controlsPage.gnomeWayland ? ["ai", "permissions"] : ["ai"]
    readonly property int guideAt: guideSteps.indexOf(guide)
    readonly property bool guideDeeper: view === "model" || (view === "providers" && providersFrom === "model")
    // Whether this step needs nothing more, so that going on skips nothing.
    readonly property bool stepDone: guide === "ai" ? setupComplete : controlsPage.ready
    readonly property bool lastStep: guideAt === guideSteps.length - 1
    // Everything is in place, so a first task can run.
    readonly property bool canTry: lastStep && !guideDeeper && stepDone && setupComplete
    signal tried(string task)
    function tryIt() {
        if (!endGuide()) return
        visible = false
        tried(qsTr("Look at my screen, tell me in a sentence or two what you see, and suggest three things you could do for me there. Do not change anything."))
    }

    function goStep(name) {
        go(name === "ai" ? (chosen ? "ai" : "providers") : name, name)
    }
    function next() {
        if (!lastStep) goStep(guideSteps[guideAt + 1])
        else if (endGuide()) visible = false
    }
    // Finished or skipped: it does not come back by itself.
    function endGuide() {
        if (config.show_guide && !apply({ show_guide: "false" })) return false
        go("", "")
        return guide === ""
    }

    // Focus is outlined only for someone who moves it with the keyboard.
    property bool byKeys: false
    property double pressed: 0

    function go(to, step) {
        problem = ""
        const opener = activeFocusItem
        // Leaving a field saves it; if that is refused, stay and show why.
        start.forceActiveFocus()
        if (problem !== "") return
        const from = view, up = from !== "" && above(from) === to, deeper = to !== "" && !up
        if (deeper && from !== "providers") {
            if (to === "ai") aiFrom = from
            if (to === "model") modelFrom = from
            if (to === "providers") providersFrom = from
            openers[to] = opener
        }
        if (step !== undefined) guide = step
        view = to
        scroller.contentY = 0
        // The guide has no Back beside its title: its title takes the focus, and a screen reader says it.
        const header = guide !== "" ? heading : backButton
        let target = up ? openers[from] : to === "" ? null : header
        if (!target || !target.visible) target = to === "" ? from === "" ? null : modelRow : header
        if (target) target.forceActiveFocus()
        if (!reduced && from !== to) { slide.from = deeper ? 28 : -28; arrive.restart() }
    }
    function above(of) {
        return ({ languages: "voice", speech: "voice", ai: aiFrom, model: modelFrom, providers: providersFrom })[of] || ""
    }
    function back() {
        if (view === "") visible = false
        else if (guide === "" || guideDeeper) go(above(view))
        else if (view === "ai") go("providers")
        else if (guideAt > 0) goStep(guideSteps[guideAt - 1])
        else visible = false
    }
    // How high a list may be to fit the page, so that only one of them scrolls.
    readonly property real room: scroller.height - 24 - (welcome.visible ? welcome.height + body.spacing : 0)

    function sizeText(bytes) {
        return bytes >= 1e9 ? qsTr("%1 GB").arg((bytes / 1e9).toFixed(1)) : qsTr("%1 MB").arg(Math.max(1, Math.round(bytes / 1e6)))
    }

    // The ChatGPT plan's models that hear, from Codex's own list; never guessed.
    property var planAudio: []
    // "" · checking · done · failed
    property string planAudioState: ""
    property string planAudioProblem: ""
    property int planAudioRequest: 0
    readonly property bool wantsPlanAudio: visible && config.engine === "codex"
    onWantsPlanAudioChanged: if (wantsPlanAudio) checkPlanAudio()

    function checkPlanAudio() {
        planAudioState = "checking"
        prefs.listAudioModels(String(++planAudioRequest))
    }

    // Whether a model is known to hear. OpenAI documents only one for its API; nothing is assumed
    // of other providers.
    function hears(engine, model) {
        return engine === "openai" ? model === "gpt-6.3-astra" : engine === "codex" && planAudio.includes(model)
    }

    // Until the first read, the config.toml defaults.
    property var config: ({
        engine: "", thinking: "low", model: "", base_url: "", codex_path: "", pointer_speed: "instant",
        voice_activation: "hands-free", voice_model: "", voice_language: "", whisper_model: "base", gguf_model: "",
        live_model: "", live_screen: false,
        talk_hotkey: "Super+Alt+Space", type_hotkey: "Ctrl+Alt+Return",
        approvals: "dangerous", spoken_replies: true, double_escape_ms: 600,
        daily_spend_cap_cents: -1, subtitle_color: "#ffffff", custom_instructions: "", memory: false,
        subtitle_background: "#000000", subtitle_size: 24, show_guide: false, update_automatically: true, debug_log: false, save_chats: true
    })
    property var thinkingLevels: []
    property int maxInstructions: 4000
    property int maxRequest: 8000
    property string debugLogFolder: ""
    // Why the last change was refused, or a field validation message.
    property string problem: ""

    property int keySeq: 0
    property string activeKeyRequest: ""
    property string keyOp: ""
    // idle · checking · saved · missing · unavailable
    property string keyStateKind: "idle"
    property string keyCheckedFor: ""
    property string keyProblem: ""
    readonly property bool keyBusy: keyOp === "save" || keyOp === "remove"

    property int modelSeq: 0
    property string activeModelRequest: ""
    // blocked · idle · loading · ready · empty · error
    property string modelState: "blocked"
    property var models: []
    property string modelsProblem: ""
    // What the list could not say about its models.
    property string modelsNote: ""
    property string listedFor: ""

    // Choosing a provider is what allows requests to go to it.
    readonly property bool chosen: config.engine !== ""
    readonly property bool usesKey: chosen && config.engine !== "codex"
    // The core's table of providers, and the chosen one's row.
    property var providers: []
    property var liveModels: []
    property var deepgramMark: null
    function markOf(engine) { return (providers.find(p => p.id === engine) || {}).mark || null }
    // The chosen model, if it is a live one, which listens and answers aloud.
    readonly property var live: liveModels.find(m => m.id === config.live_model)
    readonly property string modelName: live ? live.name : config.model
    readonly property var provider: providers.find(p => p.id === config.engine) || ({})
    // The user's own server needs an address and may need no key.
    readonly property bool custom: provider.custom === true
    readonly property bool needsKey: usesKey && provider.needs_key === true
    // Without a default model, one has to be picked.
    readonly property bool needsModel: usesKey && !provider.model
    // A server on this computer bills nothing, so the spend cap does not apply to it.
    readonly property bool localEndpoint: custom && prefs.isLoopback(String(config.base_url))
    readonly property bool capped: usesKey && !localEndpoint
    readonly property bool modelsLoading: modelState === "loading"
    readonly property string providerTitle: providerName(config.engine)
    property string envKey: ""
    // The bar can be started separately from the daemon that sends requests.
    property bool environmentKeyInBar: false
    readonly property bool keyringKeySaved: keyStateKind === "saved"

    // What is true right now, before reading the rest of the page.
    readonly property bool setupComplete: {
        if (!chosen) return false
        if (custom && config.base_url.trim() === "") return false
        if (needsKey && !keyringKeySaved) return false
        if (needsModel && config.model.trim() === "") return false
        if (capped && config.daily_spend_cap_cents === 0) return false
        return usesKey || modelState === "ready"
    }
    readonly property string nextStep: {
        if (!chosen)
            return qsTr("Choose a provider to get started. Nothing is sent until you do.")
        if (custom && config.base_url.trim() === "")
            return needsKey ? qsTr("Enter the address of your workspace.") : qsTr("Enter the address of your server.")
        if (needsKey && !keyringKeySaved && !environmentKeyInBar) {
            if (keyStateKind === "checking" || keyStateKind === "idle")
                return qsTr("Checking for a saved key…")
            if (keyStateKind === "unavailable")
                return Qt.platform.os === "windows" ? qsTr("Your saved keys could not be opened. Try again.")
                    : qsTr("Your saved keys could not be opened. Unlock the keyring and try again.")
            if (keyStateKind === "missing")
                return qsTr("Paste your key to connect.")
        }
        if (needsModel && config.model.trim() === "")
            return qsTr("Choose a model that can see pictures and use tools.")
        if (capped && config.daily_spend_cap_cents === 0)
            return qsTr("Requests are blocked while the daily limit is $0. Raise it or turn it off under Safety, on the first page of Settings.")
        if (!usesKey) {
            if (modelState === "error")
                return qsTr("%1 could not list models. Check the error and retry.").arg(providerTitle)
            if (modelState === "empty")
                return qsTr("%1 listed no model that reads images. Check its setup and retry.").arg(providerTitle)
            if (modelState !== "ready")
                return qsTr("Checking which models %1 offers…").arg(providerTitle)
            return qsTr("%1 listed a model. Try a request to check that it works.").arg(providerTitle)
        }
        if (needsKey && !keyringKeySaved && environmentKeyInBar)
            return qsTr("%1 is set for Settings. Make sure the Highdive background process also has it before trying a request.").arg(envKey)
        return qsTr("Settings are in place. Try a request to check that the selected model works.")
    }
    // The same in a word or two, beside the model on the home page.
    readonly property string modelText: {
        if (!chosen) return qsTr("Choose a provider first")
        if (setupComplete) return modelName !== "" ? modelName : qsTr("Recommended")
        if (working) return qsTr("Checking…")
        if (custom && config.base_url.trim() === "") return qsTr("Needs an address")
        if (needsKey && !keyringKeySaved && !environmentKeyInBar) return qsTr("Needs a key")
        if (needsModel && config.model.trim() === "") return qsTr("Choose a model")
        if (capped && config.daily_spend_cap_cents === 0) return qsTr("Daily limit is $0")
        if (usesKey) return modelName !== "" ? modelName : qsTr("Recommended")
        return qsTr("Not connected")
    }

    // What the dots in the corner show, and the word beside them: the last save, work in
    // progress, else rest.
    property bool justSaved: false
    Timer { id: savedFor; interval: 1500; onTriggered: page.justSaved = false }
    function celebrate() { justSaved = true; savedFor.restart() }
    property string lastKeyState: ""
    onKeyStateKindChanged: {
        if (lastKeyState === "missing" && keyStateKind === "saved") celebrate()
        lastKeyState = keyStateKind
    }
    readonly property bool working: modelsLoading || keyBusy || keyStateKind === "checking"
    readonly property string mood: problem !== "" ? "wrong"
        : justSaved ? "done"
        : working ? "think"
        : "idle"
    readonly property string moodText: problem !== "" ? qsTr("Not saved")
        : justSaved ? qsTr("Saved")
        : modelsLoading ? qsTr("Checking models")
        : working ? qsTr("Checking the key")
        : talking && live ? qsTr("%1 is running").arg(live.name)
        : !setupComplete ? qsTr("Needs setup")
        : controlsPage.lacking ? controlsPage.summary
        : voicePage.missing !== "" ? qsTr("Voice is not ready yet") : qsTr("Ready")
    readonly property color moodColor: problem !== "" ? "#ff8f8a"
        : justSaved ? "#7fe0b0"
        : !working && !talking && (!setupComplete || controlsPage.lacking || voicePage.missing !== "") ? "#ffbe6b" : "#8f96a4"

    signal reloaded()
    signal keySettled()

    // Who serves the model: the plan, a vendor, or the host of the endpoint address.
    function providerName(engine) {
        if (engine === "") return qsTr("No provider")
        const known = providers.find(p => p.id === engine)
        if (known && known.custom && !known.needs_key) {
            let host = String(config.base_url).trim()
                .replace(/^[a-z][a-z0-9+.-]*:\/\//i, "")
                .split(/[/?#]/)[0]
            const at = host.lastIndexOf("@")
            if (at >= 0) host = host.slice(at + 1)
            if (host === "") return qsTr("Your endpoint")
            return host.length > 28 ? host.slice(0, 27) + "…" : host
        }
        return known ? known.name : engine
    }

    // Mirrors the compatible-endpoint rule in the engine: https:// anywhere, or plain http for
    // localhost, 127.0.0.1 and [::1], with no whitespace.
    function validEndpoint(value) {
        const base = String(value).trim().replace(/\/+$/, "")
        const local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].some(function(h) {
            return base === h || base.startsWith(h + ":") || base.startsWith(h + "/")
        })
        return (base.startsWith("https://") || local) && !/\s/.test(base)
    }

    function showProblem(text) { problem = text }
    function showKeyProblem(text) { keyProblem = text }
    function clearProblem() { problem = "" }
    function openFolder(path) {
        // A Windows path has a drive letter and backslashes.
        Qt.openUrlExternally("file://" + encodeURI(path.replace(/\\/g, "/").replace(/^(?!\/)/, "/"))
            .replace(/#/g, "%23").replace(/\?/g, "%3F"))
    }
    // "Delete all chats" was pressed and waits for its yes.
    property bool confirmingChats: false

    // Keyboard focus can move to a control below the fold; bring it into the scrolling viewport.
    function insideBody(item) {
        for (let p = item; p; p = p.parent)
            if (p === body) return true
        return false
    }
    function revealFocus() {
        const item = page.activeFocusItem
        if (!item || !insideBody(item)) return
        const top = item.mapToItem(scroller, 0, 0).y
        const bottom = top + Math.max(item.height, 24)
        const padding = 16
        if (top < padding)
            scroller.contentY = Math.max(0, scroller.contentY + top - padding)
        else if (bottom > scroller.height - padding)
            scroller.contentY = Math.min(
                Math.max(0, scroller.contentHeight - scroller.height),
                scroller.contentY + bottom - scroller.height + padding)
    }
    // What a click opened elsewhere on the page is brought into view, its title first.
    function reveal(item) {
        if (!item.visible || !insideBody(item)) return
        const top = item.mapToItem(body, 0, 0).y
        const want = Math.min(top - 16, top + item.height + 16 - scroller.height)
        if (want > scroller.contentY) scroller.contentY = want
        else if (top - 16 < scroller.contentY) scroller.contentY = Math.max(0, top - 16)
    }
    onActiveFocusItemChanged: {
        byKeys = Date.now() - pressed > 400
        revealFocus()
    }

    function openSettings(section) {
        // Asked for again while it is open, it stays where the user is.
        const afresh = !visible || !!section
        if (section) guide = ""
        if (afresh) { view = section || ""; aiFrom = modelFrom = providersFrom = ""; openers = ({}); start.forceActiveFocus(); scroller.contentY = 0 }
        // In the middle, where the logo was: Windows and GNOME would leave a new window in a corner or at a side.
        if (!visible) {
            // On X11 the available height is that of all the screens together.
            const high = Qt.platform.os === "windows" ? Screen.desktopAvailableHeight : Screen.height
            x = Screen.virtualX + Math.round((Screen.width - width) / 2)
            y = Screen.virtualY + Math.max(Math.round((high - height) / 2), clearOfBar)
        }
        problem = ""
        keyProblem = ""
        keyCheckedFor = ""
        listedFor = ""
        // A minimized window is still "visible": bring it back as it was.
        if (visibility === Window.Minimized) visibility = shownAs
        else visible = true
        reload()
        // Closed before it ended, the guide is where it was; after the log-out for the extension, at what comes next.
        if (afresh && !section && problem === "" && (guide !== "" || config.show_guide)) goStep(guide || (chosen && controlsPage.gnomeWayland ? "permissions" : "ai"))
        raise()
        requestActivate()
        brought()
    }
    // Normal or maximized, as the user last had it.
    property int shownAs: Window.Windowed
    onVisibilityChanged: if (visibility === Window.Windowed || visibility === Window.Maximized) shownAs = visibility
    // Windows keeps another program's window in front unless asked the way the text box asks.
    signal brought

    function reload() {
        const snapshot = JSON.parse(prefs.snapshot())
        if (snapshot.error !== undefined) {
            problem = snapshot.error
            return false
        }
        // The table never changes, and a new array would build every row again.
        if (providers.length === 0) {
            providers = snapshot.providers
            deepgramMark = snapshot.deepgram_mark
        }
        liveModels = snapshot.live_models
        config = snapshot.config
        envKey = snapshot.environment_key_name
        environmentKeyInBar = snapshot.environment_key_available
        thinkingLevels = snapshot.thinking_levels
        maxInstructions = snapshot.max_instructions
        maxRequest = snapshot.max_request
        debugLogFolder = snapshot.debug_log_folder
        // Hidden, it asks neither the keyring nor the provider for anything.
        if (visible) {
            syncKeyState()
            syncModels()
        }
        reloaded()
        return true
    }

    // All named keys are written together or not at all.
    function apply(changes) {
        const why = prefs.change(JSON.stringify(changes))
        if (why !== "") {
            problem = why
            return false
        }
        problem = ""
        celebrate()
        return reload()
    }

    // `target` holds the state of the request: this page for the provider's key, the voice page for Deepgram's.
    function requestKey(target, provider, operation, value) {
        const request = "key-" + (++keySeq)
        target.activeKeyRequest = request
        target.keyOp = operation
        target.keyProblem = ""
        if (operation === "check") target.keyStateKind = "checking"
        if (operation === "save") prefs.saveKey(provider, String(value), request)
        else if (operation === "remove") prefs.forgetKey(provider, request)
        else prefs.checkKey(provider, request)
    }

    function syncKeyState() {
        if (!usesKey) {
            if (keyCheckedFor !== "" || keyStateKind !== "idle" || keyOp !== "") {
                ++keySeq
                activeKeyRequest = ""
                keyOp = ""
                keyStateKind = "idle"
                keyCheckedFor = ""
                keyProblem = ""
            }
            return
        }
        // A key of the user's own server is for its address, so another address has another answer.
        const want = custom ? config.engine + " " + config.base_url : config.engine
        if (keyCheckedFor !== want) {
            keyCheckedFor = want
            requestKey(page, config.engine, "check", "")
        }
    }

    function currentModelKey() {
        return usesKey
            ? JSON.stringify([config.engine, String(config.base_url).trim(), keyStateKind])
            : JSON.stringify([config.engine, config.codex_path])
    }

    function invalidateModels() {
        if (activeModelRequest !== "") {
            ++modelSeq
            activeModelRequest = ""
        }
    }

    function syncModels() {
        if (!chosen) {
            invalidateModels()
            listedFor = ""
            models = []
            modelsProblem = ""
            modelState = "blocked"
            return
        }
        if (usesKey && keyStateKind === "checking") {
            invalidateModels()
            listedFor = ""
            models = []
            modelsProblem = ""
            modelState = "idle"
            return
        }
        const key = currentModelKey()
        if (key === listedFor) return
        refreshModels(key)
    }

    function refreshModels(key) {
        listedFor = key
        ++modelSeq
        activeModelRequest = "models-" + modelSeq
        modelState = "loading"
        modelsProblem = ""
        modelsNote = ""
        models = []
        prefs.listModels(activeModelRequest)
    }

    function checkModels() {
        if (!chosen || modelsLoading) return
        if (usesKey && keyStateKind === "checking") return
        refreshModels(currentModelKey())
    }

    function chooseEngine(engine) {
        // The core keeps each provider's own model and address.
        return engine === config.engine || apply({ engine: engine })
    }

    function saveKey(text) {
        if (!usesKey) return
        if (String(text).trim() === "") {
            showKeyProblem(qsTr("Paste an API key first."))
            return
        }
        requestKey(page, config.engine, "save", text)
    }

    function forgetKey() {
        if (!usesKey) return
        requestKey(page, config.engine, "remove", "")
    }

    function commitCap() {
        const raw = capField.text.trim()
        if (!/^\d+(\.\d{1,2})?$/.test(raw)) {
            showProblem(qsTr("The daily spend cap must be dollars and cents, such as 25 or 12.50."))
            return
        }
        const cents = Math.round(Number(raw) * 100)
        if (!isFinite(cents) || cents < 0 || cents > 9007199254740991) {
            showProblem(qsTr("The daily spend cap is too large."))
            return
        }
        if (cents === config.daily_spend_cap_cents) {
            capField.text = (cents / 100).toFixed(2)
            return
        }
        apply({ daily_spend_cap_cents: String(cents) })
    }
    onReloaded: capField.text = (Math.max(0, config.daily_spend_cap_cents) / 100).toFixed(2)

    // A user close hides just this page. A daemon disconnect must let Qt exit.
    property bool shuttingDown: false
    // Qt gives up quitting when a window refuses to close, as this one otherwise does.
    function leave() {
        shuttingDown = true
        Qt.quit()
    }
    signal updateReady(string version)
    onClosing: function(close) {
        close.accepted = shuttingDown
        visible = false
    }

    Component.onCompleted: {
        // This window is always dark, so its title bar is too, also while Windows is in light mode. Qt leaves
        // the title bar to the system under high contrast. Set before the window exists, so it never flashes.
        if (Qt.platform.os === "windows") Qt.styleHints.colorScheme = Qt.ColorScheme.Dark
        reload()
        // Once an AI is chosen this is no longer the first start, only an unfinished guide.
        if (config.show_guide && config.engine === "") {
            controlsPage.listControls()
            firstStart()
        } else if (config.show_guide || Qt.application.arguments.includes("--setup")) openSettings()
    }
    // Nobody has used Highdive here yet: something may be shown before the guide.
    signal firstStart
    // A guide opened by hand ends with its window; a new install's waits until it is finished or skipped.
    onVisibleChanged: {
        confirmingChats = false
        if (!visible && !config.show_guide) guide = ""
    }

    Shortcut {
        sequence: "Escape"
        onActivated: page.back()
    }

    Preferences {
        id: prefs
        onKeyState: function(request, provider, saved, why) {
            const target = provider === "deepgram" ? voicePage : page
            if (request !== target.activeKeyRequest || (target === page && provider !== page.config.engine)) return
            const changed = target.keyOp === "save" || target.keyOp === "remove"
            target.activeKeyRequest = ""
            target.keyOp = ""
            target.keyStateKind = why !== "" ? "unavailable" : saved ? "saved" : "missing"
            target.keyProblem = why
            if (target !== page) return
            if (why === "" && changed) {
                page.invalidateModels()
                page.listedFor = ""
            }
            page.keySettled()
            if (page.visible) page.syncModels()
        }
        onAudioModelsListed: function(request, ids, why) {
            if (request !== String(page.planAudioRequest)) return
            page.planAudio = String(ids).split("\n").filter(function(id) { return id !== "" })
            page.planAudioProblem = why
            page.planAudioState = why !== "" ? "failed" : "done"
        }
        onModelsListed: function(request, ids, why) {
            if (request !== page.activeModelRequest) return
            page.activeModelRequest = ""
            const list = String(ids).split("\n")
                .map(function(id) { return id.trim() })
                .filter(function(id) { return id !== "" })
            // Beside a list, the words are a note about it.
            page.modelsNote = list.length > 0 ? why : ""
            if (why !== "" && list.length === 0) {
                page.models = []
                page.modelsProblem = why
                page.modelState = "error"
                return
            }
            page.models = list
            page.modelsProblem = ""
            page.modelState = list.length === 0 ? "empty" : "ready"
        }
    }

    // The dots and one word about how things are, or the way back; below it the page.
    Item {
        // The desktop's text size makes all of it bigger, not only the words.
        width: page.width / page.textScale
        height: page.height / page.textScale
        scale: page.textScale
        transformOrigin: Item.TopLeft

        Item {
            id: start
            focus: true
        }

        // Qt's software renderer (no graphics card) does not clip icons to the list. The first covers the ones over
        // the title. The second clears what stays behind after a page changes: as in Pill.qml, it is too faint to see,
        // but each change of it draws the whole window again.
        Rectangle {
            z: 1
            width: parent.width
            height: scroller.y
            color: page.color
        }
        Rectangle {
            z: 1
            y: scroller.y + scroller.height
            width: parent.width
            height: parent.height - y
            color: page.color
        }
        Rectangle {
            // Above the covers, which would otherwise keep what is behind it from being drawn again.
            z: 3
            visible: GraphicsInfo.api === GraphicsInfo.Software
            anchors.fill: parent
            color: Qt.rgba(0.05 * ((Math.round(scroller.contentY) + page.view.length) % 8), 0, 0, 0.005)
        }

        // Sees every press and takes none.
        Item {
            anchors.fill: parent
            z: 9
            PointHandler { onActiveChanged: { page.pressed = Date.now(); if (active) page.byKeys = false } }
        }

        Item {
            id: header
            z: 2
            x: 20
            y: 16
            width: parent.width - 40
            height: 48

            Row {
                visible: page.view === ""
                anchors.verticalCenter: parent.verticalCenter
                spacing: 12

                Mind {
                    width: 48
                    height: 48
                    shape: page.mood
                    busy: page.working
                    reduced: page.reduced
                    light: page.mood === "done" || page.mood === "wrong" ? page.moodColor : "#a9d2ff"
                }
                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    Text {
                        text: "Highdive"
                        color: "#f2f4f8"
                        font.pixelSize: 17
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                    }
                    Text {
                        text: page.moodText
                        color: page.moodColor
                        font.pixelSize: 13
                        textFormat: Text.PlainText
                        Accessible.role: Accessible.StaticText
                        Accessible.name: text
                    }
                }
            }

            SettingsButton {
                id: backButton
                visible: page.view !== "" && page.guide === ""
                x: -2
                width: 36
                anchors.verticalCenter: parent.verticalCenter
                glyph: "back"
                kind: "ghost"
                Accessible.name: qsTr("Back")
                onClicked: page.back()
            }
            Text {
                id: heading
                visible: page.view !== ""
                x: page.guide === "" ? 44 : 4
                anchors.verticalCenter: parent.verticalCenter
                text: page.guide !== "" && !page.guideDeeper ? page.guideTitles[page.guide] : page.titles[page.view] || ""
                // A long title in large text shrinks rather than run under the words on the right.
                width: parent.width - x - 100
                fontSizeMode: Text.HorizontalFit
                minimumPixelSize: 12
                color: "#f2f4f8"
                font.pixelSize: 17
                font.weight: Font.DemiBold
                textFormat: Text.PlainText
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }
            Text {
                readonly property bool mood: page.justSaved || page.working || page.problem !== ""
                visible: page.view !== "" && (mood || page.guide !== "")
                x: parent.width - width - 16
                anchors.verticalCenter: parent.verticalCenter
                text: mood ? page.moodText : page.guideSteps.length === 1 ? "" : qsTr("Step %1 of %2").arg(page.guideAt + 1).arg(page.guideSteps.length)
                color: mood ? page.moodColor : "#8f96a4"
                font.pixelSize: 13
                textFormat: Text.PlainText
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
        }

        Notice {
            id: refusal
            z: 2
            visible: page.problem !== ""
            x: 20
            y: header.y + header.height + 12
            width: parent.width - 40
            tone: "danger"
            title: qsTr("Not saved")
            text: page.problem
        }

        Flickable {
            id: scroller
            x: 20
            y: refusal.visible ? refusal.y + refusal.height + 12 : header.y + header.height + 12
            width: parent.width - 40
            height: parent.height - y - (footer.visible ? footer.height + 24 : 0)
            contentWidth: width
            contentHeight: body.implicitHeight + 24
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.VerticalFlick
            Wheel { area: scroller; reduced: page.reduced }

            Column {
                id: body
                width: scroller.width
                spacing: 22

                GuideNote {
                    id: welcome
                    visible: page.guide === "ai" && page.view === "providers"
                    text: qsTr("Highdive does what you ask in your apps. Choose the AI that plans the steps. It receives your requests and pictures of the window you work in. Nothing is sent before you choose.")
                }

                Column {
                    visible: page.view === ""
                    width: parent.width
                    spacing: 14

                    SettingsSection {
                        width: parent.width
                        title: qsTr("AI")

                        NavRow {
                            id: modelRow
                            glyph: "spark"
                            title: qsTr("Model")
                            value: page.modelText
                                + (page.setupComplete && !page.live && page.hears(page.config.engine, page.config.model) ? qsTr(" · Audio") : "")
                            wanting: !page.setupComplete && !page.working
                            onOpened: page.go(page.chosen ? "model" : "providers")
                        }
                        NavRow {
                            id: aiRow
                            glyph: "key"
                            mark: page.markOf(page.config.engine)
                            title: qsTr("AI provider and key")
                            value: page.chosen ? page.providerTitle : qsTr("Not chosen")
                            wanting: !page.chosen || (page.custom && page.config.base_url.trim() === "")
                                || (page.needsKey && !page.environmentKeyInBar && ["missing", "unavailable"].includes(page.keyStateKind))
                            onOpened: page.go(page.chosen ? "ai" : "providers")
                        }
                    }

                    SettingsSection {
                        width: parent.width
                        title: qsTr("Talking")

                        NavRow {
                            glyph: "mic"
                            title: qsTr("Voice and microphone")
                            value: voicePage.missing !== "" ? voicePage.missing : voicePage.languageTitle
                            hint: voicePage.does
                            wanting: voicePage.missing !== ""
                            onOpened: page.go("voice")
                        }
                        NavRow {
                            glyph: "bubble"
                            title: qsTr("Reply text")
                            value: replyPage.summary
                            onOpened: page.go("replies")
                        }
                    }

                    SettingsSection {
                        width: parent.width
                        title: qsTr("Controls")

                        NavRow {
                            glyph: "keyboard"
                            title: qsTr("Keyboard shortcuts")
                            hint: qsTr("Talk, type and stop")
                            onOpened: page.go("keyboard")
                        }
                        NavRow {
                            glyph: "pointer"
                            title: qsTr("Highdive's pointer")
                            value: controlsPage.speedName
                            onOpened: page.go("pointer")
                        }
                        NavRow {
                            visible: controlsPage.linux
                            glyph: "shield"
                            title: qsTr("Permissions")
                            value: controlsPage.summary
                            wanting: controlsPage.lacking
                            onOpened: page.go("permissions")
                        }
                    }

                    SettingsSection {
                        width: parent.width
                        title: qsTr("About you")

                        NavRow {
                            glyph: "pencil"
                            title: qsTr("Custom instructions")
                            hint: qsTr("How it should work and answer")
                            value: instructionsPage.changed ? qsTr("Not saved yet") : page.config.custom_instructions.trim() !== "" ? qsTr("Set") : qsTr("None")
                            wanting: instructionsPage.changed
                            onOpened: page.go("instructions")
                        }
                        NavRow {
                            glyph: "bookmark"
                            title: qsTr("Memory")
                            value: page.config.memory ? qsTr("On") : qsTr("Off")
                            onOpened: page.go("memory")
                        }
                    }

                    SettingsSection {
                        width: parent.width
                        title: qsTr("Safety")

                        SwitchRow {
                            readonly property bool asks: page.config.approvals === "dangerous"
                            title: qsTr("Ask before risky actions")
                            hint: asks ? qsTr("Sending, deleting and buying wait for your yes.")
                                : qsTr("Off: it sends, deletes, buys and types into hidden password fields without asking.")
                            hintColor: asks ? "#8f96a4" : "#ffbe6b"
                            checked: asks
                            onToggled: page.apply({ approvals: asks ? "never" : "dangerous" })
                        }
                        SwitchRow {
                            visible: page.capped
                            title: qsTr("Limit daily spending")
                            hint: checked ? "" : qsTr("Off: Highdive never stops you. Your provider bills what you use.")
                            checked: page.config.daily_spend_cap_cents >= 0
                            onToggled: page.apply({ daily_spend_cap_cents: checked ? "-1" : "500" })
                        }
                        SettingRow {
                            visible: page.capped && page.config.daily_spend_cap_cents >= 0
                            title: qsTr("Daily limit")
                            hint: page.config.daily_spend_cap_cents === 0 ? qsTr("$0 blocks every request.")
                                : page.provider.counted ? qsTr("Highdive stops for the day at this amount.")
                                : qsTr("Counts only requests whose cost %1 reports.").arg(page.providerTitle)
                            hintColor: page.config.daily_spend_cap_cents === 0 ? "#ffbe6b" : "#8f96a4"

                            Field {
                                id: capField
                                implicitWidth: 104
                                prefix: "$"
                                label: qsTr("Daily limit in US dollars")
                                placeholder: "5.00"
                                invalid: page.config.daily_spend_cap_cents === 0
                                onAccepted: page.commitCap()
                            }
                        }
                    }

                    UpdateSection {
                        controller: page
                        onReady: version => page.updateReady(version)
                    }

                    SettingsSection {
                        width: parent.width

                        SwitchRow {
                            title: qsTr("Save chats")
                            hint: checked ? qsTr("Your words, the AI's words and what it did, in files on this computer. Never pictures or sound.")
                                : qsTr("Off: nothing new is saved. Chats already there stay until you delete them.")
                            checked: page.config.save_chats
                            onToggled: page.apply({ save_chats: checked ? "false" : "true" })
                        }
                        SettingRow {
                            visible: !page.confirmingChats
                            title: qsTr("Saved chats")

                            Row {
                                spacing: 8
                                SettingsButton {
                                    label: qsTr("Open folder")
                                    Accessible.name: qsTr("Open the saved chats folder")
                                    kind: "secondary"
                                    onClicked: {
                                        const path = prefs.chatsFolder()
                                        if (path !== "") page.openFolder(path)
                                    }
                                }
                                SettingsButton {
                                    label: qsTr("Delete all chats")
                                    kind: "danger"
                                    onClicked: page.confirmingChats = true
                                }
                            }
                        }
                        ConfirmRow {
                            visible: page.confirmingChats
                            title: qsTr("Delete all saved chats?")
                            hint: qsTr("This cannot be undone.")
                            action: qsTr("Delete them all")
                            onCancelled: page.confirmingChats = false
                            onConfirmed: {
                                page.confirmingChats = false
                                const why = prefs.deleteChats()
                                if (why === "") page.celebrate()
                                else page.showProblem(why)
                            }
                        }
                    }

                    SettingsSection {
                        width: parent.width

                        SwitchRow {
                            title: qsTr("Record problems")
                            hint: checked ? qsTr("Do again what went wrong, then send the newest file to the person helping you.")
                                : qsTr("Notes what Highdive did, never your words or your screen. Nothing is sent.")
                            checked: page.config.debug_log
                            onToggled: page.apply({ debug_log: checked ? "false" : "true" })
                        }
                        SettingRow {
                            visible: page.config.debug_log && page.debugLogFolder !== ""
                            title: qsTr("The file to send")

                            SettingsButton {
                                label: qsTr("Open folder")
                                kind: "secondary"
                                onClicked: page.openFolder(page.debugLogFolder)
                            }
                        }
                    }

                    SettingsButton {
                        anchors.horizontalCenter: parent.horizontalCenter
                        kind: "ghost"
                        label: qsTr("Setup guide")
                        onClicked: page.goStep("ai")
                    }
                }

                ProviderSettings {
                    id: aiPage
                    width: parent.width
                    controller: page
                }
                VoiceSettings {
                    id: voicePage
                    width: parent.width
                    controller: page
                }
                AppearanceSettings {
                    id: replyPage
                    width: parent.width
                    controller: page
                }
                ControlsSettings {
                    id: controlsPage
                    width: parent.width
                    controller: page
                }
                InstructionsSettings {
                    id: instructionsPage
                    width: parent.width
                    controller: page
                }
                MemorySettings {
                    width: parent.width
                    controller: page
                }

                GuideNote {
                    visible: page.canTry
                    text: qsTr("All set. Try it now: Highdive looks at your screen and says what it could do there, without changing anything. Later, press %1 or click the bar to ask for something, and set up voice in Settings.")
                        .arg(Qt.platform.os === "windows" ? page.config.type_hotkey.replace("Super", "Win").replace("Return", "Enter") : page.config.type_hotkey)
                }
                GuideNote {
                    visible: page.guide === "permissions" && !page.setupComplete
                    color: "#ffbe6b"
                    text: page.nextStep
                }

                // Windows has no terminal or session to end it from: the bar leaving ends the daemon too.
                SettingsButton {
                    visible: Qt.platform.os === "windows" && (page.view === "" || page.guide !== "")
                    anchors.horizontalCenter: parent.horizontalCenter
                    kind: "danger"
                    label: qsTr("Quit Highdive")
                    onClicked: page.leave()
                }
            }

            // A page comes from the side it lies on.
            ParallelAnimation {
                id: arrive
                NumberAnimation { id: slide; target: body; property: "x"; to: 0; duration: 200; easing.type: Easing.OutCubic }
                NumberAnimation { target: body; property: "opacity"; from: 0; to: 1; duration: 160 }
            }
        }

        // What scrolls away fades out instead of being cut.
        Rectangle {
            x: scroller.x
            y: scroller.y
            width: scroller.width
            height: 18
            opacity: Math.min(1, scroller.contentY / 18)
            gradient: Gradient {
                GradientStop { position: 0; color: "#07080b" }
                GradientStop { position: 1; color: "#0007080b" }
            }
        }

        Item {
            id: footer
            z: 2
            visible: page.guide !== ""
            x: 20
            y: parent.height - height - 16
            width: parent.width - 40
            height: 36

            SettingsButton {
                visible: page.view !== "providers" || page.guideAt > 0 || page.guideDeeper
                kind: "ghost"
                label: qsTr("Back")
                onClicked: page.back()
            }
            SettingsButton {
                anchors.horizontalCenter: parent.horizontalCenter
                kind: "ghost"
                label: page.canTry ? qsTr("Finish") : qsTr("Skip setup")
                onClicked: page.canTry ? page.next() : page.endGuide()
            }
            SettingsButton {
                anchors.right: parent.right
                // On the last step there is only the first task to go on to.
                visible: !page.guideDeeper && (!page.lastStep || page.canTry)
                kind: page.stepDone ? "primary" : "secondary"
                label: page.canTry ? qsTr("Try it now") : page.stepDone ? qsTr("Next") : qsTr("Skip")
                onClicked: page.canTry ? page.tryIt() : page.next()
            }
        }
    }

    component GuideNote: Text {
        x: 4
        width: parent ? parent.width - 8 : 300
        color: "#cdd2dc"
        font.pixelSize: 14
        lineHeight: 1.2
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        Accessible.role: Accessible.StaticText
        Accessible.name: text
    }
}
